//! Pure rules of the battle tracker and the DM's quick-create forms.
//!
//! Like [`crate::commands`], these build transport DTOs from form input and
//! stay free of browser types, so they are tested natively.

use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        AnyEntity,
        AttackKind,
        Audience,
        Body,
        CampaignTime,
        ChallengeRating,
        DamageType,
        DeathSaves,
        DiceExpr,
        Entity,
        EntityId,
        EntityKind,
        FeedPayload,
        Formula,
        InventoryEntryId,
        Keep,
        KnownStat,
        Modifier,
        OverrideValue,
        PlayerId,
        RestKind,
        Roll,
        RollKind,
        RulesetId,
        SECONDS_PER_ROUND,
        StatKey,
        StatblockBody,
        Status,
        StatusDuration,
        StatusId,
        StatusKind,
    },
};
use localtt_protocol::{
    CommandDto,
    ContentDataDto,
    ContentEntryDto,
    FeedEntryViewDto,
    InitiativeEntryViewDto,
    InitiativeViewDto,
    MonsterAttackDto,
    RollSpecDto,
    StatusSpecDto,
    parse_dice,
};

use crate::{commands::parse_amount, format::damage_type_label};

/// The conditions offered while typing a status name.
pub const CONDITIONS: [&str; 14] = [
    "Blinded",
    "Charmed",
    "Deafened",
    "Frightened",
    "Grappled",
    "Incapacitated",
    "Invisible",
    "Paralyzed",
    "Petrified",
    "Poisoned",
    "Prone",
    "Restrained",
    "Stunned",
    "Unconscious",
];

/// The most copies of one creature a single form creates.
const MAX_COPIES: usize = 20;

/// The longest status duration the tracker accepts, one day in rounds.
const MAX_ROUNDS: i64 = 14_400;

/// One status as the tracker shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusMark {
    /// The status id, for ending it.
    pub id: StatusId,
    /// Display name.
    pub name: String,
    /// Whether the creature concentrates on it.
    pub concentration: bool,
    /// The remaining time, when the status is timed or ends at a rest.
    pub left: Option<String>,
    /// Whether the time ran out; the engine keeps such a status on the sheet.
    pub ended: bool,
}

/// Reads statuses as tracker marks at the campaign instant `now`.
#[must_use]
pub fn status_marks(statuses: &[Status], now: CampaignTime) -> Vec<StatusMark> {
    statuses
        .iter()
        .map(|status| StatusMark {
            id: status.id,
            name: status.name.clone(),
            concentration: status.kind == StatusKind::Concentration,
            left: time_left(&status.duration, now),
            ended: is_over(&status.duration, now),
        })
        .collect()
}

fn is_over(duration: &StatusDuration, now: CampaignTime) -> bool {
    matches!(duration, StatusDuration::Timed { expires_at } if now >= *expires_at)
}

fn time_left(duration: &StatusDuration, now: CampaignTime) -> Option<String> {
    match duration {
        StatusDuration::Timed { expires_at } => {
            let seconds = expires_at.seconds().saturating_sub(now.seconds());
            Some(match seconds {
                ..=0 => "ended".to_owned(),
                1..=600 => format!("{} rd", ceil_div(seconds, SECONDS_PER_ROUND)),
                601..=7_200 => format!("{} min", ceil_div(seconds, 60)),
                _ => format!("{} h", ceil_div(seconds, 3_600)),
            })
        }
        StatusDuration::UntilRest { .. } => Some("until rest".to_owned()),
        StatusDuration::Indefinite => None,
        StatusDuration::Manual { text } => (!text.is_empty()).then(|| text.clone()),
    }
}

const fn ceil_div(value: i64, unit: i64) -> i64 {
    (value + unit - 1) / unit
}

/// Whether any status is an unexpired concentration.
#[must_use]
pub fn is_concentrating(statuses: &[Status], now: CampaignTime) -> bool {
    statuses
        .iter()
        .any(|status| status.kind == StatusKind::Concentration && !is_over(&status.duration, now))
}

/// The Constitution save DC that keeps concentration after `damage`.
#[must_use]
#[inline]
pub fn concentration_dc(damage: i32) -> i32 {
    (damage / 2).max(10)
}

/// Builds the Constitution save that keeps concentration.
///
/// # Errors
///
/// A display message when the stat key is not accepted by the core model.
pub fn concentration_save_command(entity: EntityId, dc: i32) -> Result<CommandDto, String> {
    check_command(entity, "save.con", Some(dc))
}

/// Builds an initiative roll; only the DM reads the roll of a `hidden` creature.
#[must_use]
pub fn roll_initiative_command(entity: EntityId, hidden: bool) -> CommandDto {
    check(
        entity,
        StatKey::Known(KnownStat::Initiative),
        hidden.then_some(Audience::RollerAndDm),
    )
}

fn check_command(
    entity: EntityId,
    stat: &str,
    target_dc: Option<i32>,
) -> Result<CommandDto, String> {
    Ok(CommandDto::Roll {
        entity: Some(entity),
        spec: RollSpecDto::Check {
            stat: stat_key(stat)?,
            target_dc,
            bonus: None,
        },
        audience: None,
        ammunition: None,
    })
}

/// Builds the roll of one save, check or other stat of the sheet.
#[must_use]
pub fn check(entity: EntityId, stat: StatKey, audience: Option<Audience>) -> CommandDto {
    CommandDto::Roll {
        entity: Some(entity),
        spec: RollSpecDto::Check {
            stat,
            target_dc: None,
            bonus: None,
        },
        audience,
        ammunition: None,
    }
}

/// Builds a roll to hit with the bonus an attack line shows; a shot takes one
/// from the entry `ammunition`.
#[must_use]
pub fn attack(
    entity: EntityId,
    kind: AttackKind,
    bonus: i32,
    audience: Option<Audience>,
    ammunition: Option<InventoryEntryId>,
) -> CommandDto {
    CommandDto::Roll {
        entity: Some(entity),
        spec: RollSpecDto::Check {
            stat: StatKey::Known(KnownStat::Attack(kind)),
            target_dc: None,
            bonus: Some(bonus),
        },
        audience,
        ammunition,
    }
}

/// Builds a damage roll.
///
/// # Errors
///
/// A display message when the stat key is not accepted by the core model.
pub fn damage(
    entity: EntityId,
    expr: DiceExpr,
    kind: Option<DamageType>,
    audience: Option<Audience>,
) -> Result<CommandDto, String> {
    let kind = kind.map_or("roll", damage_type_label);
    amount(entity, expr, &format!("damage.{kind}"), audience)
}

/// Builds a roll of dice for `what`, such as `healing`, which the feed names.
///
/// # Errors
///
/// A display message when the stat key is not accepted by the core model.
pub fn amount(
    entity: EntityId,
    expr: DiceExpr,
    what: &str,
    audience: Option<Audience>,
) -> Result<CommandDto, String> {
    Ok(CommandDto::Roll {
        entity: Some(entity),
        spec: RollSpecDto::Expression {
            expr,
            target: Some(stat_key(what)?),
        },
        audience,
        ammunition: None,
    })
}

/// The damage of a critical hit: every die is rolled twice, and what is added
/// counts once.
#[must_use]
pub fn critical(damage: &DiceExpr) -> DiceExpr {
    let twice = |expr: &DiceExpr| Box::new(critical(expr));
    match damage {
        DiceExpr::Const { value } => DiceExpr::Const { value: *value },
        DiceExpr::Roll { count, sides, keep } => DiceExpr::Roll {
            count: count.saturating_mul(2),
            sides: *sides,
            keep: keep.map(|keep| match keep {
                Keep::Highest { count } => Keep::Highest {
                    count: count.saturating_mul(2),
                },
                Keep::Lowest { count } => Keep::Lowest {
                    count: count.saturating_mul(2),
                },
            }),
        },
        DiceExpr::Advantage { inner } => DiceExpr::Advantage {
            inner: twice(inner),
        },
        DiceExpr::Disadvantage { inner } => DiceExpr::Disadvantage {
            inner: twice(inner),
        },
        DiceExpr::Add { lhs, rhs } => DiceExpr::Add {
            lhs: twice(lhs),
            rhs: twice(rhs),
        },
        DiceExpr::Sub { lhs, rhs } => DiceExpr::Sub {
            lhs: twice(lhs),
            rhs: twice(rhs),
        },
        DiceExpr::Mul { lhs, rhs } => DiceExpr::Mul {
            lhs: twice(lhs),
            rhs: twice(rhs),
        },
    }
}

/// Adds a flat bonus to damage dice.
#[must_use]
pub fn with_bonus(dice: DiceExpr, bonus: i32) -> DiceExpr {
    if bonus == 0 {
        return dice;
    }
    DiceExpr::Add {
        lhs: Box::new(dice),
        rhs: Box::new(DiceExpr::Const { value: bonus }),
    }
}

/// The dice of a written damage line such as `1d8+3 slashing plus 2d6 fire`,
/// added up.
///
/// `None` when the line does not start with a number of dice, or when it has
/// dice that do not read: a button that rolled only half would mislead.
#[must_use]
pub fn written_damage(line: &str) -> Option<DiceExpr> {
    let mut parts = line.split(" plus ");
    let (mut sum, rest) = leading_dice(parts.next()?)?;
    let mut unread = vec![rest];
    for part in parts {
        match leading_dice(part) {
            Some((more, rest)) => {
                sum = DiceExpr::Add {
                    lhs: Box::new(sum),
                    rhs: Box::new(more),
                };
                unread.push(rest);
            }
            None => unread.push(part.to_owned()),
        }
    }
    let complete = !unread.iter().any(|rest| mentions_dice(rest));
    (complete && has_dice(&sum)).then_some(sum)
}

/// The longest start of `text` that is dice or a number, and what follows it.
fn leading_dice(text: &str) -> Option<(DiceExpr, String)> {
    let words = text.split_whitespace().collect::<Vec<_>>();
    (1..=words.len()).rev().find_map(|end| {
        let expr = parse_dice(&words[..end].join(" ")).ok()?;
        Some((expr, words[end..].join(" ")))
    })
}

fn mentions_dice(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        word.contains(['d', 'D'])
            && word.starts_with(|c: char| c.is_ascii_digit() || c == 'd')
            && word.ends_with(|c: char| c.is_ascii_digit())
    })
}

fn has_dice(expr: &DiceExpr) -> bool {
    match expr {
        DiceExpr::Const { .. } => false,
        DiceExpr::Roll { .. } => true,
        DiceExpr::Advantage { inner } | DiceExpr::Disadvantage { inner } => has_dice(inner),
        DiceExpr::Add { lhs, rhs } | DiceExpr::Sub { lhs, rhs } | DiceExpr::Mul { lhs, rhs } => {
            has_dice(lhs) || has_dice(rhs)
        }
    }
}

/// What the d20 of an attack roll shows; `None` for any other roll.
#[must_use]
pub fn natural(roll: &Roll) -> Option<i32> {
    let context = roll.context.as_ref()?;
    if context.kind != RollKind::Attack {
        return None;
    }
    let first = roll.result.terms.first()?;
    first.dice.iter().find(|die| die.kept).map(|die| die.value)
}

/// The first roll in a command's feed entries.
#[must_use]
pub fn first_roll(feed: &[FeedEntryViewDto]) -> Option<&Roll> {
    feed.iter().find_map(|entry| match &entry.payload {
        FeedPayload::Roll { roll } => Some(roll),
        _ => None,
    })
}

fn stat_key(raw: &str) -> Result<StatKey, String> {
    StatKey::parse(raw).map_err(|error| format!("invalid stat {raw}: {error}"))
}

/// The total of the first roll `entity` made in a command's feed entries.
#[must_use]
pub fn roll_total(feed: &[FeedEntryViewDto], entity: EntityId) -> Option<i32> {
    feed.iter().find_map(|entry| match &entry.payload {
        FeedPayload::Roll { roll } if roll.entity == Some(entity) => Some(roll.result.total),
        _ => None,
    })
}

/// Reads the hit-point box of a tracker row.
///
/// A plain or negative number is damage and a number with a plus heals, which
/// is how the change would be written on paper.
///
/// # Errors
///
/// A display message when the text is not a whole number in range.
pub fn hp_entry_command(entity: EntityId, raw: &str) -> Result<CommandDto, String> {
    let raw = raw.trim();
    if let Some(healing) = raw.strip_prefix('+') {
        return Ok(CommandDto::Heal {
            entity,
            amount: parse_amount(healing)?,
            expected_rev: None,
        });
    }
    Ok(CommandDto::ApplyDamage {
        entity,
        amount: parse_amount(raw.strip_prefix('-').unwrap_or(raw))?,
        expected_rev: None,
    })
}

/// How one amount changes the hit points of several creatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HpChange {
    /// Damage; creatures that saved take half, rounded down.
    Damage,
    /// Healing.
    Heal,
    /// Temporary hit points.
    Temp,
    /// Less of the hit point maximum until a long rest; a save prevents it.
    LowerMaximum,
}

impl HpChange {
    /// Builds the command for one creature; `None` when nothing happens to it.
    #[must_use]
    pub fn command(self, entity: EntityId, amount: i32, saved: bool) -> Option<CommandDto> {
        Some(match self {
            Self::Damage => CommandDto::ApplyDamage {
                entity,
                amount: if saved { amount / 2 } else { amount },
                expected_rev: None,
            },
            Self::Heal => CommandDto::Heal {
                entity,
                amount,
                expected_rev: None,
            },
            Self::Temp => CommandDto::SetTempHp {
                entity,
                amount,
                expected_rev: None,
            },
            Self::LowerMaximum if saved || amount == 0 => return None,
            Self::LowerMaximum => CommandDto::AddStatus {
                entity,
                status: StatusSpecDto {
                    kind: StatusKind::Effect,
                    name: format!("Max HP -{amount}"),
                    reference: None,
                    text: None,
                    duration: StatusDuration::UntilRest {
                        rest: RestKind::Long,
                    },
                    source: None,
                    modifiers: vec![changed_maximum(-amount)],
                },
                expected_rev: None,
            },
        })
    }
}

/// A modifier that adds `value` to the hit point maximum.
fn changed_maximum(value: i32) -> Modifier {
    Modifier::add(StatKey::Known(KnownStat::HpMax), Formula::Const(value))
}

/// The status form of the tracker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusDraft {
    /// Status name as entered.
    pub name: String,
    /// Duration in rounds as entered; empty lasts until it is removed.
    pub rounds: String,
    /// Whether the creature concentrates on it.
    pub concentration: bool,
    /// What it adds to the hit point maximum as entered, such as `-10`; empty
    /// for nothing.
    pub maximum: String,
}

impl StatusDraft {
    /// Builds the command that puts the status on one creature.
    ///
    /// # Errors
    ///
    /// A display message when the name is empty, or the rounds or the change of
    /// the maximum are not a whole number in range.
    pub fn command(&self, entity: EntityId, now: CampaignTime) -> Result<CommandDto, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("the status needs a name".to_owned());
        }
        let kind = if self.concentration {
            StatusKind::Concentration
        } else if CONDITIONS
            .iter()
            .any(|condition| condition.eq_ignore_ascii_case(name))
        {
            StatusKind::Condition
        } else {
            StatusKind::Effect
        };
        let status = StatusSpecDto {
            kind,
            name: name.to_owned(),
            reference: None,
            text: None,
            duration: self.duration(now)?,
            source: None,
            modifiers: self.modifiers()?,
        };
        Ok(if self.concentration {
            CommandDto::BeginConcentration {
                entity,
                status,
                expected_rev: None,
            }
        } else {
            CommandDto::AddStatus {
                entity,
                status,
                expected_rev: None,
            }
        })
    }

    fn modifiers(&self) -> Result<Vec<Modifier>, String> {
        let raw = self.maximum.trim();
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let value = number(raw, "max HP", -100_000, 100_000)?;
        Ok(vec![changed_maximum(value)])
    }

    fn duration(&self, now: CampaignTime) -> Result<StatusDuration, String> {
        let raw = self.rounds.trim();
        if raw.is_empty() {
            return Ok(StatusDuration::Indefinite);
        }
        let rounds = raw
            .parse::<i64>()
            .ok()
            .filter(|rounds| (1..=MAX_ROUNDS).contains(rounds))
            .ok_or_else(|| format!("rounds must be between 1 and {MAX_ROUNDS}"))?;
        Ok(StatusDuration::Timed {
            expires_at: CampaignTime::from_seconds(
                now.seconds().saturating_add(rounds * SECONDS_PER_ROUND),
            ),
        })
    }
}

/// Ticks a death-save box: a filled box empties back to it, an empty one fills.
#[must_use]
pub fn toggle_death_save(saves: DeathSaves, success: bool, index: u8) -> DeathSaves {
    let toggle = |count: u8| if count > index { index } else { index + 1 };
    if success {
        DeathSaves {
            successes: toggle(saves.successes),
            ..saves
        }
    } else {
        DeathSaves {
            failures: toggle(saves.failures),
            ..saves
        }
    }
}

/// Who creates a document, and under which ruleset.
#[derive(Clone, Copy, Debug)]
pub struct Seat<'a> {
    /// The acting player, who becomes the owner.
    pub actor: PlayerId,
    /// The campaign's default ruleset.
    pub ruleset: &'a RulesetId,
}

/// The quick form for a player who keeps their sheet on paper.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickPlayerDraft {
    /// Character name.
    pub name: String,
    /// Armor class as entered.
    pub ac: String,
    /// Maximum hit points as entered.
    pub max_hp: String,
    /// Passive Perception as entered; may stay empty.
    pub passive: String,
}

impl QuickPlayerDraft {
    /// Builds the creation command.
    ///
    /// # Errors
    ///
    /// A display message when a field is missing or out of range.
    pub fn command(&self, seat: Seat<'_>) -> Result<CommandDto, String> {
        let hp = number(&self.max_hp, "max hp", 1, 100_000)?;
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(hp, hp);
        builder.override_stat(
            stat_key("ac")?,
            OverrideValue::Int(number(&self.ac, "AC", 0, 99)?),
        );
        if !self.passive.trim().is_empty() {
            builder.override_stat(
                stat_key("passive.perception")?,
                OverrideValue::Int(number(&self.passive, "passive Perception", 0, 99)?),
            );
        }
        let name = document_name(&self.name)?;
        let body = build(builder)?;
        create(body, EntityKind::Pc, name, seat, EntityId::new())
    }
}

/// The creature form, filled by hand or from a reference entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatureDraft {
    /// Creature name; copies are numbered.
    pub name: String,
    /// Armor class as entered.
    pub ac: String,
    /// Maximum hit points as entered.
    pub max_hp: String,
    /// How many copies to create, as entered.
    pub count: String,
    /// Whether these are named characters instead of monsters.
    pub npc: bool,
    /// Ability scores; ten each until a reference entry fills them.
    pub abilities: Abilities,
    /// Challenge rating of the reference entry.
    pub cr: Option<ChallengeRating>,
    /// The reference text, kept on the sheet as its notes.
    pub text: String,
    /// The attacks of the reference entry, written on the sheet.
    pub attacks: Vec<MonsterAttackDto>,
}

impl Default for CreatureDraft {
    #[inline]
    fn default() -> Self {
        Self {
            name: String::new(),
            ac: "12".to_owned(),
            max_hp: "10".to_owned(),
            count: "1".to_owned(),
            npc: false,
            abilities: Abilities::all(10),
            cr: None,
            text: String::new(),
            attacks: Vec::new(),
        }
    }
}

impl CreatureDraft {
    /// Fills the form from a creature entry, keeping the count and kind.
    ///
    /// Any other entry leaves the form alone and returns `false`.
    pub fn fill_from(&mut self, entry: &ContentEntryDto) -> bool {
        let ContentDataDto::Monster(data) = &entry.data else {
            return false;
        };
        self.name = entry.name.clone();
        self.ac = data.armor_class.to_string();
        self.max_hp = data.hit_points.to_string();
        self.abilities = data.abilities;
        self.cr = Some(data.challenge_rating);
        self.text = entry.description.clone();
        self.attacks = data.attacks.clone();
        true
    }

    /// Builds one creation command per copy, with the id each will have.
    ///
    /// `taken` holds the names in use, so later copies continue the numbering.
    ///
    /// # Errors
    ///
    /// A display message when a field is missing or out of range.
    pub fn commands(
        &self,
        seat: Seat<'_>,
        taken: &[String],
    ) -> Result<Vec<(EntityId, CommandDto)>, String> {
        let base = document_name(&self.name)?;
        let ac = number(&self.ac, "AC", 0, 99)?;
        let hp = number(&self.max_hp, "max hp", 1, 100_000)?;
        let count = self
            .count
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|count| (1..=MAX_COPIES).contains(count))
            .ok_or_else(|| format!("the count must be between 1 and {MAX_COPIES}"))?;
        let cr = match self.cr {
            Some(cr) => cr,
            None => ChallengeRating::from_eighths(0).map_err(|error| error.to_string())?,
        };
        let kind = if self.npc {
            EntityKind::Npc
        } else {
            EntityKind::Monster
        };
        let mut builder = StatblockBuilder::creature(cr);
        builder.abilities(self.abilities).hp(hp, hp);
        builder.override_stat(stat_key("ac")?, OverrideValue::Int(ac));
        builder.notes(self.text.clone());
        for attack in &self.attacks {
            builder.attack(&attack.name, Some(attack.bonus), &attack.damage, None);
        }
        let body = build(builder)?;
        copy_names(base, count, taken)
            .iter()
            .map(|name| {
                let id = EntityId::new();
                create(body.clone(), kind, name, seat, id).map(|command| (id, command))
            })
            .collect()
    }
}

/// Names for `count` copies of `base` that do not repeat one in `taken`.
///
/// A single creature keeps the plain name while it is free.
#[must_use]
pub fn copy_names(base: &str, count: usize, taken: &[String]) -> Vec<String> {
    if count == 1 && !taken.iter().any(|name| name == base) {
        return vec![base.to_owned()];
    }
    (1usize..)
        .map(|number| format!("{base} {number}"))
        .filter(|name| !taken.contains(name))
        .take(count)
        .collect()
}

/// Whose turn it is, as one line. `me` is the player reading it, if any.
#[must_use]
pub fn turn_line(order: &InitiativeViewDto, me: Option<PlayerId>) -> String {
    if order.round == 0 {
        return "The battle is about to start".to_owned();
    }
    let place = order
        .entries
        .iter()
        .position(|entry| Some(entry.entity) == order.current);
    let Some(place) = place else {
        return "Between turns".to_owned();
    };
    let now = &order.entries[place];
    let mine = |entry: &InitiativeEntryViewDto| Some(entry.owner) == me;
    if mine(now) {
        return format!("Your turn: {}", now.name);
    }
    let next = &order.entries[(place + 1) % order.entries.len()];
    if next.entity == now.entity {
        format!("{}'s turn", now.name)
    } else if mine(next) {
        format!("{}'s turn, you are next", now.name)
    } else {
        format!("{}'s turn, then {}", now.name, next.name)
    }
}

fn build(builder: StatblockBuilder) -> Result<StatblockBody, String> {
    builder
        .build()
        .map_err(|error| format!("could not build the sheet: {error}"))
}

/// Wraps a body in a new document owned by the acting player.
fn create<B>(
    body: B,
    kind: EntityKind,
    name: &str,
    seat: Seat<'_>,
    id: EntityId,
) -> Result<CommandDto, String>
where
    B: Body,
    AnyEntity: From<Entity<B>>,
{
    let mut entity = Entity::builder(kind, id, name, seat.actor, body)
        .build()
        .map_err(|error| format!("could not build {name}: {error}"))?;
    entity.ruleset = seat.ruleset.clone();
    Ok(CommandDto::CreateEntity {
        entity: Box::new(AnyEntity::from(entity)),
    })
}

fn document_name(raw: &str) -> Result<&str, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("name is required".to_owned());
    }
    if name.chars().count() > 110 {
        return Err("name must be at most 110 characters".to_owned());
    }
    Ok(name)
}

fn number(raw: &str, label: &str, min: i32, max: i32) -> Result<i32, String> {
    raw.trim()
        .parse::<i32>()
        .ok()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| format!("{label} must be between {min} and {max}"))
}

#[cfg(test)]
mod tests {
    use localtt_core::types::RestKind;

    use super::*;

    const NOW: i64 = 600;

    fn at(seconds: i64) -> CampaignTime {
        CampaignTime::from_seconds(seconds)
    }

    fn status(kind: StatusKind, duration: StatusDuration) -> Status {
        Status {
            id: StatusId::new(),
            kind,
            name: "Bless".to_owned(),
            reference: None,
            text: None,
            started_at: at(0),
            duration,
            source: None,
            modifiers: Vec::new(),
        }
    }

    fn timed(seconds: i64) -> StatusDuration {
        StatusDuration::Timed {
            expires_at: at(NOW + seconds),
        }
    }

    fn ruleset() -> RulesetId {
        RulesetId::parse(RulesetId::DND5E_2014).expect("the ruleset parses")
    }

    fn created(command: &CommandDto) -> &Entity<StatblockBody> {
        match command {
            CommandDto::CreateEntity { entity } => match entity.as_ref() {
                AnyEntity::Statblock(entity) => entity,
                other => panic!("expected a statblock, got {other:?}"),
            },
            other => panic!("expected a creation, got {other:?}"),
        }
    }

    #[test]
    fn a_critical_hit_rolls_every_die_twice() {
        let twice = |line: &str| {
            let dice = written_damage(line).expect("the line starts with dice");
            crate::format::dice_expr(&critical(&dice))
        };

        assert_eq!(twice("1d8+3 slashing"), "2d8+3");
        assert_eq!(twice("2d6+1d4-1 fire"), "4d6+2d4-1");
        assert_eq!(twice("3d6kh2"), "6d6kh4");
        assert_eq!(twice("3d6kl1"), "6d6kl2");
        assert_eq!(twice("2*1d6"), "2*2d6");
    }

    #[test]
    fn only_an_attack_has_a_natural_number() {
        let roll = |kind: serde_json::Value| -> Roll {
            serde_json::from_value(serde_json::json!({
                "id": EntityId::new(),
                "roller": EntityId::new(),
                "ts": 0,
                "expr": { "type": "const", "value": 0 },
                "result": {
                    "terms": [{
                        "dice": [
                            { "value": 3, "kept": false },
                            { "value": 20, "kept": true },
                        ],
                        "total": 20,
                    }],
                    "total": 20,
                },
                "context": kind,
                "audience": "public",
            }))
            .expect("the roll parses")
        };

        assert_eq!(
            natural(&roll(serde_json::json!({ "kind": "attack" }))),
            Some(20)
        );
        assert_eq!(
            natural(&roll(serde_json::json!({ "kind": "damage" }))),
            None
        );
        assert_eq!(natural(&roll(serde_json::Value::Null)), None);
    }

    #[test]
    fn the_turn_line_names_who_acts_and_warns_the_next_player() {
        let me = PlayerId::new();
        let entry = |name: &str, owner| InitiativeEntryViewDto {
            entity: EntityId::new(),
            name: name.to_owned(),
            owner,
            value: 10,
            hidden: false,
        };
        let mut order = InitiativeViewDto {
            entries: vec![
                entry("Goblin", PlayerId::new()),
                entry("Orc", PlayerId::new()),
                entry("Aria", me),
            ],
            current: None,
            round: 0,
        };
        assert_eq!(turn_line(&order, Some(me)), "The battle is about to start");
        order.round = 1;
        assert_eq!(turn_line(&order, Some(me)), "Between turns");
        for (current, line) in [
            (0, "Goblin's turn, then Orc"),
            (1, "Orc's turn, you are next"),
            (2, "Your turn: Aria"),
        ] {
            order.current = Some(order.entries[current].entity);
            assert_eq!(turn_line(&order, Some(me)), line);
        }
        assert_eq!(turn_line(&order, None), "Aria's turn, then Goblin");
        order.entries.drain(..2);
        assert_eq!(turn_line(&order, None), "Aria's turn");
    }

    #[test]
    fn written_damage_reads_the_leading_dice() {
        let dice = |line: &str| written_damage(line).map(|expr| crate::format::dice_expr(&expr));
        assert_eq!(dice("1d8+3 slashing").as_deref(), Some("1d8+3"));
        assert_eq!(dice("2d6 + 1 fire").as_deref(), Some("2d6+1"));
        assert_eq!(
            dice("1d8 + 2 slashing plus 2d6 fire").as_deref(),
            Some("1d8+2+2d6")
        );
        assert_eq!(dice("1d8 slashing plus 3 fire").as_deref(), Some("1d8+3"));
        assert_eq!(dice("1 slashing plus 1d4 fire").as_deref(), Some("1+1d4"));
        assert_eq!(dice("1d8 slashing plus Strength").as_deref(), Some("1d8"));
        assert_eq!(dice("1d8 slashing, or 1d10 with two hands"), None);
        assert_eq!(dice("1d8 slashing plus up to 2d6 fire"), None);
        assert_eq!(dice("5 piercing"), None, "nothing to roll");
        assert_eq!(dice("see text"), None);
        assert_eq!(dice(""), None);
    }

    #[test]
    fn an_attack_rolls_with_its_own_bonus() {
        let arrows = Some(InventoryEntryId::new());
        let CommandDto::Roll {
            spec, ammunition, ..
        } = attack(EntityId::new(), AttackKind::Ranged, 7, None, arrows)
        else {
            panic!("a roll command");
        };
        assert_eq!(ammunition, arrows);
        assert_eq!(
            spec,
            RollSpecDto::Check {
                stat: StatKey::Known(KnownStat::Attack(AttackKind::Ranged)),
                target_dc: None,
                bonus: Some(7),
            }
        );
        assert!(
            damage(
                EntityId::new(),
                DiceExpr::Const { value: 1 },
                Some(DamageType::Slashing),
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn marks_count_the_rounds_that_are_left() {
        let left = |duration| {
            status_marks(&[status(StatusKind::Effect, duration)], at(NOW))[0]
                .left
                .clone()
        };

        assert_eq!(left(timed(18)).as_deref(), Some("3 rd"));
        assert_eq!(left(timed(13)).as_deref(), Some("3 rd"));
        assert_eq!(left(timed(3_600)).as_deref(), Some("60 min"));
        assert_eq!(left(timed(28_800)).as_deref(), Some("8 h"));
        assert_eq!(left(timed(0)).as_deref(), Some("ended"));
        assert_eq!(left(StatusDuration::Indefinite), None);
        assert_eq!(
            left(StatusDuration::UntilRest {
                rest: RestKind::Short
            })
            .as_deref(),
            Some("until rest")
        );
    }

    #[test]
    fn an_expired_concentration_no_longer_counts() {
        let running = status(StatusKind::Concentration, timed(6));
        let over = status(StatusKind::Concentration, timed(0));

        assert!(is_concentrating(&[running], at(NOW)));
        assert!(!is_concentrating(std::slice::from_ref(&over), at(NOW)));
        assert!(status_marks(&[over], at(NOW))[0].ended);
    }

    #[test]
    fn an_amount_is_rolled_for_what_it_is() {
        let entity = EntityId::new();
        let dice = DiceExpr::Const { value: 5 };
        let target = |command: Result<CommandDto, String>| match command {
            Ok(CommandDto::Roll {
                spec:
                    RollSpecDto::Expression {
                        target: Some(target),
                        ..
                    },
                ..
            }) => target.to_string(),
            other => panic!("expected a roll with a target, got {other:?}"),
        };

        let healing = amount(entity, dice.clone(), "healing", None);
        let fire = damage(entity, dice, Some(DamageType::Fire), None);

        assert_eq!(target(healing), "healing");
        assert_eq!(target(fire), "damage.fire");
    }

    #[test]
    fn the_concentration_dc_is_half_the_damage_but_at_least_ten() {
        assert_eq!(concentration_dc(3), 10);
        assert_eq!(concentration_dc(21), 10);
        assert_eq!(concentration_dc(22), 11);
    }

    #[test]
    fn the_hp_box_reads_damage_and_healing() {
        let id = EntityId::new();
        let damage = CommandDto::ApplyDamage {
            entity: id,
            amount: 8,
            expected_rev: None,
        };

        assert_eq!(hp_entry_command(id, " 8 "), Ok(damage.clone()));
        assert_eq!(hp_entry_command(id, "-8"), Ok(damage));
        assert_eq!(
            hp_entry_command(id, "+5"),
            Ok(CommandDto::Heal {
                entity: id,
                amount: 5,
                expected_rev: None,
            })
        );
        assert!(hp_entry_command(id, "").is_err());
        assert!(hp_entry_command(id, "+-5").is_err());
    }

    #[test]
    fn a_save_halves_damage_and_nothing_else() {
        let id = EntityId::new();
        let amount = |command| match command {
            Some(CommandDto::ApplyDamage { amount, .. } | CommandDto::Heal { amount, .. }) => {
                amount
            }
            other => panic!("unexpected command {other:?}"),
        };

        assert_eq!(amount(HpChange::Damage.command(id, 27, true)), 13);
        assert_eq!(amount(HpChange::Damage.command(id, 27, false)), 27);
        assert_eq!(amount(HpChange::Heal.command(id, 27, true)), 27);
    }

    #[test]
    fn a_status_lasts_the_entered_rounds() {
        let draft = StatusDraft {
            name: " prone ".to_owned(),
            rounds: "2".to_owned(),
            ..StatusDraft::default()
        };

        let command = draft
            .command(EntityId::new(), at(NOW))
            .expect("the draft is valid");

        let CommandDto::AddStatus { status, .. } = command else {
            panic!("expected a plain status");
        };
        assert_eq!(status.kind, StatusKind::Condition);
        assert_eq!(status.name, "prone");
        assert_eq!(status.duration, timed(12));
    }

    #[test]
    fn a_status_can_change_the_hit_point_maximum() {
        let maximum_of = |maximum: &str| -> Result<Vec<Modifier>, String> {
            let draft = StatusDraft {
                name: "Aid".to_owned(),
                maximum: maximum.to_owned(),
                ..StatusDraft::default()
            };
            match draft.command(EntityId::new(), at(NOW))? {
                CommandDto::AddStatus { status, .. } => Ok(status.modifiers),
                other => panic!("expected a plain status, got {other:?}"),
            }
        };

        assert_eq!(maximum_of(""), Ok(Vec::new()));
        assert_eq!(maximum_of("5"), Ok(vec![changed_maximum(5)]));
        assert_eq!(maximum_of("-10"), Ok(vec![changed_maximum(-10)]));
        assert!(maximum_of("half").is_err());
    }

    #[test]
    fn a_lowered_maximum_lasts_until_a_long_rest_unless_saved() {
        let entity = EntityId::new();

        let lowered = HpChange::LowerMaximum.command(entity, 7, false);

        let Some(CommandDto::AddStatus { status, .. }) = lowered else {
            panic!("expected a status, got {lowered:?}");
        };
        assert_eq!(status.name, "Max HP -7");
        assert_eq!(status.modifiers, [changed_maximum(-7)]);
        let rest = RestKind::Long;
        assert_eq!(status.duration, StatusDuration::UntilRest { rest });
        assert_eq!(HpChange::LowerMaximum.command(entity, 7, true), None);
        assert_eq!(HpChange::LowerMaximum.command(entity, 0, false), None);
    }

    #[test]
    fn a_concentration_status_replaces_the_old_one() {
        let draft = StatusDraft {
            name: "Hold Person".to_owned(),
            concentration: true,
            ..StatusDraft::default()
        };

        let command = draft
            .command(EntityId::new(), at(NOW))
            .expect("the draft is valid");

        let CommandDto::BeginConcentration { status, .. } = command else {
            panic!("expected concentration");
        };
        assert_eq!(status.kind, StatusKind::Concentration);
        assert_eq!(status.duration, StatusDuration::Indefinite);
    }

    #[test]
    fn a_status_needs_a_name_and_sane_rounds() {
        let draft = |name: &str, rounds: &str| StatusDraft {
            name: name.to_owned(),
            rounds: rounds.to_owned(),
            ..StatusDraft::default()
        };

        assert!(draft(" ", "1").command(EntityId::new(), at(NOW)).is_err());
        assert!(
            draft("Prone", "0")
                .command(EntityId::new(), at(NOW))
                .is_err()
        );
        assert!(
            draft("Prone", "soon")
                .command(EntityId::new(), at(NOW))
                .is_err()
        );
    }

    #[test]
    fn death_save_boxes_fill_and_empty() {
        let none = DeathSaves::default();

        let two = toggle_death_save(none, false, 1);
        assert_eq!((two.successes, two.failures), (0, 2));
        assert_eq!(toggle_death_save(two, false, 1).failures, 1);
        assert_eq!(toggle_death_save(two, true, 0).successes, 1);
    }

    #[test]
    fn copies_continue_the_numbering() {
        let taken = ["Goblin".to_owned(), "Goblin 2".to_owned()];

        assert_eq!(copy_names("Goblin", 1, &[]), ["Goblin"]);
        assert_eq!(copy_names("Goblin", 1, &taken), ["Goblin 1"]);
        assert_eq!(copy_names("Goblin", 2, &taken), ["Goblin 1", "Goblin 3"]);
    }

    #[test]
    fn a_quick_player_carries_the_paper_values() {
        let draft = QuickPlayerDraft {
            name: "Borin".to_owned(),
            ac: "18".to_owned(),
            max_hp: "31".to_owned(),
            passive: "13".to_owned(),
        };
        let ruleset = ruleset();
        let actor = PlayerId::new();

        let command = draft
            .command(Seat {
                actor,
                ruleset: &ruleset,
            })
            .expect("the draft is valid");

        let entity = created(&command);
        assert_eq!(entity.kind(), EntityKind::Pc);
        assert_eq!(entity.owner, actor);
        assert_eq!(entity.body.hp.current, 31);
        let value = |key| {
            entity
                .body
                .overrides
                .get(&stat_key(key).expect("the key parses"))
        };
        assert_eq!(value("ac"), Some(&OverrideValue::Int(18)));
        assert_eq!(value("passive.perception"), Some(&OverrideValue::Int(13)));
    }

    #[test]
    fn a_creature_from_the_reference_brings_its_attacks() {
        let entry: ContentEntryDto = serde_json::from_value(serde_json::json!({
            "id": "srd2014:monster/goblin",
            "kind": "monster",
            "name": "Goblin",
            "description": "**Scimitar.** A cut.",
            "data": {
                "type": "monster",
                "abilities": Abilities::all(10),
                "challenge_rating": "1/4",
                "armor_class": 15,
                "hit_points": 7,
                "attacks": [{ "name": "Scimitar", "bonus": 4, "damage": "1d6 + 2 slashing" }],
            },
            "provenance": {
                "namespace": "srd2014",
                "source": "SRD",
                "source_revision": "1",
                "license": "CC",
                "attribution": "SRD",
            },
            "needs_review": false,
            "review_notes": [],
            "ext": {},
        }))
        .expect("the entry parses");
        let mut draft = CreatureDraft::default();

        assert!(draft.fill_from(&entry));

        let ruleset = ruleset();
        let seat = Seat {
            actor: PlayerId::new(),
            ruleset: &ruleset,
        };
        let commands = draft.commands(seat, &[]).expect("the draft is complete");
        let goblin = &created(&commands[0].1).body;
        assert_eq!(goblin.attacks.len(), 1);
        assert_eq!(goblin.attacks[0].name, "Scimitar");
        assert_eq!(goblin.attacks[0].bonus, Some(4));
        assert_eq!(goblin.attacks[0].damage_text, "1d6 + 2 slashing");
    }

    #[test]
    fn creature_copies_get_their_own_ids_and_names() {
        let ruleset = ruleset();
        let seat = Seat {
            actor: PlayerId::new(),
            ruleset: &ruleset,
        };
        let draft = CreatureDraft {
            name: "Goblin".to_owned(),
            ac: "15".to_owned(),
            max_hp: "7".to_owned(),
            count: "3".to_owned(),
            ..CreatureDraft::default()
        };

        let commands = draft.commands(seat, &[]).expect("the draft is valid");

        assert_eq!(commands.len(), 3);
        for (index, (id, command)) in commands.iter().enumerate() {
            let entity = created(command);
            assert_eq!(entity.id, *id);
            assert_eq!(entity.name, format!("Goblin {}", index + 1));
            assert_eq!(entity.kind(), EntityKind::Monster);
        }
        assert_ne!(commands[0].0, commands[1].0);

        let too_many = CreatureDraft {
            count: "21".to_owned(),
            ..draft
        };
        assert!(too_many.commands(seat, &[]).is_err());
    }
}
