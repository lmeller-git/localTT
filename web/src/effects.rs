//! Effects on targets: whom one can pick, the rolls somebody owes, and what the
//! DM applies.
//!
//! Pure like [`crate::combat`]: DTOs in, texts and commands out.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use localtt_core::types::{
    Ability,
    AmountKind,
    AttackKind,
    AttackQuality,
    D20Result,
    DamageType,
    Defence,
    DiceExpr,
    Effect,
    EffectAmount,
    EffectCheck,
    EffectStep,
    EffectTargetId,
    EntityId,
    PlayerId,
    RolledAmount,
    damage_taken,
};
use localtt_protocol::{
    AmountRollDto,
    CampaignViewDto,
    CheckRollDto,
    CommandDto,
    EffectAnswerDto,
    EffectTargetViewDto,
    EffectViewDto,
    EntityViewDto,
    HpResultDto,
    RollHintDto,
    RollViewDto,
    SpellRollKindDto,
    VerdictDto,
    parse_dice,
};

use crate::{
    cast::SpellEffect,
    check::ability_name,
    combat::{leading_dice, written_damage},
    format,
};

/// Which rolls the browser leaves to the server without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rolls {
    /// None: every number is asked for.
    #[default]
    Ask,
    /// Those of the DM's creatures that somebody else waits for: saves and the
    /// initiative.
    Monsters,
    /// Everything this person would be asked for.
    Everything,
}

impl Rolls {
    /// The choice after this one. Only a DM has monsters.
    #[must_use]
    pub const fn next(self, is_dm: bool) -> Self {
        match self {
            Self::Ask if is_dm => Self::Monsters,
            Self::Ask | Self::Monsters => Self::Everything,
            Self::Everything => Self::Ask,
        }
    }

    /// The button label that names the choice. A browser can remember the
    /// monsters from another campaign, where this person was the DM.
    #[must_use]
    pub const fn label(self, is_dm: bool) -> &'static str {
        match self {
            Self::Ask => "Rolls: ask me",
            Self::Monsters if !is_dm => "Rolls: ask me",
            Self::Monsters => "Rolls: monsters by themselves",
            Self::Everything => "Rolls: all by themselves",
        }
    }

    /// Whether the DM's creatures roll by themselves.
    #[must_use]
    pub const fn for_monsters(self) -> bool {
        match self {
            Self::Ask => false,
            Self::Monsters | Self::Everything => true,
        }
    }

    /// The word a browser remembers it by.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Monsters => "monsters",
            Self::Everything => "everything",
        }
    }

    /// Reads a remembered word; anything else asks.
    #[must_use]
    pub fn read(value: Option<&str>) -> Self {
        match value {
            Some("monsters") => Self::Monsters,
            Some("everything") => Self::Everything,
            _ => Self::Ask,
        }
    }
}

// ---------------------------------------------------------------------------
// Whom and with what
// ---------------------------------------------------------------------------

/// Whom one can pick: the battle in its order, or without one every creature in
/// sight.
#[must_use]
pub fn candidates(
    campaign: &CampaignViewDto,
    entities: &[EntityViewDto],
) -> Vec<(EntityId, String)> {
    let order = &campaign.initiative.entries;
    if !order.is_empty() {
        let rows = order.iter();
        return rows.map(|row| (row.entity, row.name.clone())).collect();
    }
    let creatures = entities.iter().filter(|entity| entity.kind.is_creature());
    creatures
        .map(|entity| (entity.id, format::entity_name(entity)))
        .collect()
}

/// Whether a creature can be picked more than once, because every entry has a
/// roll of its own.
#[must_use]
pub const fn repeats(step: &EffectStep) -> bool {
    match step.check {
        EffectCheck::None { each } => each,
        EffectCheck::Attack { .. } => true,
        EffectCheck::Save { .. } => false,
    }
}

/// A spell that is paid for as an effect on targets. `None` when it does
/// nothing to anybody that the table rolls for.
///
/// A spell with an attack and a save has two steps, such as Ice Knife: the first
/// roll belongs to the attack, the others to the save.
#[must_use]
pub fn spell(name: &str, spell: &SpellEffect, ability: Option<Ability>) -> Option<Effect> {
    let mut amounts = spell.rolls.iter().filter_map(|roll| {
        let kind = match roll.kind {
            SpellRollKindDto::Damage => AmountKind::Damage,
            SpellRollKindDto::Healing => AmountKind::Healing,
            SpellRollKindDto::TempHp => AmountKind::TempHp,
            SpellRollKindDto::Affected => return None,
        };
        let one = <[DamageType; 1]>::try_from(roll.types.clone()).ok();
        Some(EffectAmount {
            kind,
            damage_type: one.map(|[kind]| kind),
            dice: roll.dice.clone(),
        })
    });
    let save = spell.save.as_ref().and_then(|save| {
        let ability = ability.filter(|ability| save.abilities.contains(ability));
        Some(EffectCheck::Save {
            ability: ability.or(save.abilities.first().copied())?,
            dc: save.dc,
            half: save.half,
        })
    });
    let mut steps = Vec::new();
    if let Some(attack) = spell.attack {
        let check = EffectCheck::Attack {
            kind: AttackKind::Spell,
            bonus: attack.bonus,
            ammunition: None,
        };
        steps.push(EffectStep {
            check,
            amounts: if save.is_some() {
                amounts.next().into_iter().collect()
            } else {
                amounts.by_ref().collect()
            },
            exhaustion: 0,
            everybody: false,
        });
    }
    let amounts: Vec<_> = amounts.collect();
    if let Some(check) = save {
        steps.push(EffectStep::new(check, amounts));
    } else if !amounts.is_empty() {
        let each = spell.rolls.iter().any(|roll| roll.count > 1);
        let check = EffectCheck::None { each };
        steps.push(EffectStep::new(check, amounts));
    }
    (!steps.is_empty()).then(|| Effect {
        name: name.to_owned(),
        qualities: BTreeSet::from([AttackQuality::Magical]),
        steps,
    })
}

/// An attack line as an effect on targets.
#[must_use]
pub fn attack(
    name: String,
    check: EffectCheck,
    amounts: Vec<EffectAmount>,
    qualities: BTreeSet<AttackQuality>,
) -> Effect {
    Effect {
        name,
        qualities,
        steps: vec![EffectStep::new(check, amounts)],
    }
}

/// What a weapon is, such as `magical, silvered`; empty for plain steel.
#[must_use]
pub fn qualities_text(qualities: &BTreeSet<AttackQuality>) -> String {
    let words: Vec<_> = qualities.iter().map(|quality| quality.as_str()).collect();
    words.join(", ")
}

/// What the weapon of an effect is. Nothing for a spell, which is always
/// magical.
#[must_use]
pub fn weapon_text(effect: &EffectViewDto) -> Option<String> {
    let weapon = matches!(
        effect.step.check,
        EffectCheck::Attack {
            kind: AttackKind::Melee | AttackKind::Ranged,
            ..
        }
    );
    (weapon && !effect.qualities.is_empty()).then(|| qualities_text(&effect.qualities))
}

/// The amounts of a written damage line such as `1d8+3 slashing plus 2d6 fire`.
/// Empty when not all of it reads, so that nobody rolls only half.
#[must_use]
pub fn written_amounts(line: &str) -> Vec<EffectAmount> {
    if written_damage(line).is_none() {
        return Vec::new();
    }
    let parts = line.split(" plus ").filter_map(leading_dice);
    parts
        .map(|(dice, rest)| damage_of(dice, damage_type(&rest)))
        .collect()
}

/// Damage of one type.
#[must_use]
pub fn damage_of(dice: DiceExpr, damage_type: Option<DamageType>) -> EffectAmount {
    EffectAmount {
        kind: AmountKind::Damage,
        damage_type,
        dice,
    }
}

/// The first damage type that a text names.
fn damage_type(text: &str) -> Option<DamageType> {
    let words = text.split(|c: char| !c.is_ascii_alphabetic());
    words
        .map(str::to_ascii_lowercase)
        .find_map(|word| serde_json::from_value(word.into()).ok())
}

/// Starts `effect` on `targets`.
#[must_use]
pub fn propose(entity: EntityId, effect: Effect, targets: Vec<EntityId>) -> CommandDto {
    CommandDto::ProposeEffect {
        entity: Some(entity),
        effect,
        targets,
        audience: None,
    }
}

/// What somebody types to let a further step follow, such as the poison of a
/// bite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepDraft {
    /// The save against it; `None` when it just happens.
    pub save: Option<Ability>,
    /// The DC of the save.
    pub dc: String,
    /// Whether a success halves the damage.
    pub half: bool,
    /// The damage line; can be empty when there is a save.
    pub damage: String,
}

impl Default for StepDraft {
    fn default() -> Self {
        Self {
            save: Some(Ability::Constitution),
            dc: String::new(),
            half: false,
            damage: String::new(),
        }
    }
}

impl StepDraft {
    /// The step, for the DTO.
    ///
    /// # Errors
    ///
    /// A display message when a number is missing or the damage does not read.
    pub fn step(&self) -> Result<EffectStep, String> {
        let line = self.damage.trim();
        let amounts = written_amounts(line);
        if amounts.is_empty() && !line.is_empty() {
            return Err("write the damage as dice, such as 2d6 poison".to_owned());
        }
        let check = match self.save {
            Some(ability) => EffectCheck::Save {
                ability,
                dc: self
                    .dc
                    .trim()
                    .parse()
                    .map_err(|_| "a save needs a DC".to_owned())?,
                half: self.half,
            },
            None if amounts.is_empty() => return Err("write what it does".to_owned()),
            None => EffectCheck::None { each: false },
        };
        Ok(EffectStep::new(check, amounts))
    }
}

// ---------------------------------------------------------------------------
// Who rolls what
// ---------------------------------------------------------------------------

/// Whose rolls to look for.
pub struct Roller<'a> {
    /// The person.
    pub id: PlayerId,
    /// Whether they are the DM.
    pub is_dm: bool,
    /// Whether they roll for a creature: their own ones.
    pub plays: &'a dyn Fn(EntityId) -> bool,
}

/// A roll that is still open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    /// What is rolled.
    pub what: OwedWhat,
    /// What it says, such as `Aria: Dexterity save, DC 15`.
    pub text: String,
    /// Whether this person rolls it. The DM also sees the rolls of others and
    /// can give them.
    pub mine: bool,
}

/// What an [`Owed`] roll is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwedWhat {
    /// An attack.
    Attack(EffectTargetId),
    /// A save.
    Save(EffectTargetId),
    /// Amounts, for one entry or for everybody.
    Amounts {
        /// The entry of the targets.
        target: Option<EffectTargetId>,
        /// The dice.
        dice: Vec<EffectAmount>,
    },
}

/// Names one open roll of an effect, for lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OwedKey {
    /// The attack or the save of an entry.
    Check(EffectTargetId),
    /// The amounts of an entry, or of everybody.
    Amounts(Option<EffectTargetId>),
}

impl OwedKey {
    /// The entry it belongs to; `None` when all targets share it.
    #[must_use]
    pub const fn target(self) -> Option<EffectTargetId> {
        match self {
            Self::Check(target) => Some(target),
            Self::Amounts(target) => target,
        }
    }
}

impl Owed {
    /// What names this roll within its effect.
    #[must_use]
    pub const fn key(&self) -> OwedKey {
        match &self.what {
            OwedWhat::Attack(target) | OwedWhat::Save(target) => OwedKey::Check(*target),
            OwedWhat::Amounts { target, .. } => OwedKey::Amounts(*target),
        }
    }

    /// Leaves the roll to the server.
    #[must_use]
    pub fn by_engine(
        &self,
        mode: Option<RollHintDto>,
        extra: Vec<EffectAmount>,
    ) -> EffectAnswerDto {
        match &self.what {
            OwedWhat::Attack(target) | OwedWhat::Save(target) => EffectAnswerDto::Check {
                target: *target,
                roll: CheckRollDto::Engine { mode },
            },
            OwedWhat::Amounts { target, .. } => EffectAnswerDto::Amounts {
                target: *target,
                roll: AmountRollDto::Engine { extra },
            },
        }
    }

    /// Gives what was rolled at the table: one total for a check, otherwise one
    /// for each amount. `natural_20` says that the die of an attack showed it.
    ///
    /// # Errors
    ///
    /// A display message when a number is missing or below zero for an amount.
    pub fn by_hand(&self, numbers: &[String], natural_20: bool) -> Result<EffectAnswerDto, String> {
        let number = |text: &String| {
            text.trim()
                .parse::<i32>()
                .map_err(|_| "type what the dice show".to_owned())
        };
        match &self.what {
            OwedWhat::Attack(target) | OwedWhat::Save(target) => Ok(EffectAnswerDto::Check {
                target: *target,
                roll: CheckRollDto::Person(D20Result {
                    total: numbers
                        .first()
                        .map_or_else(|| number(&String::new()), number)?,
                    natural: natural_20.then_some(20),
                }),
            }),
            OwedWhat::Amounts { target, dice } => {
                let blank = String::new();
                let typed = numbers.iter().chain(std::iter::repeat(&blank));
                let amounts = dice.iter().zip(typed).map(|(amount, text)| {
                    let total = number(text)?;
                    if total < 0 {
                        return Err("an amount is not below 0".to_owned());
                    }
                    Ok(RolledAmount {
                        kind: amount.kind,
                        damage_type: amount.damage_type,
                        total,
                    })
                });
                Ok(EffectAnswerDto::Amounts {
                    target: *target,
                    roll: AmountRollDto::Person {
                        amounts: amounts.collect::<Result<_, _>>()?,
                    },
                })
            }
        }
    }

    /// One label for each number that [`Self::by_hand`] takes.
    #[must_use]
    pub fn number_labels(&self) -> Vec<String> {
        match &self.what {
            OwedWhat::Attack(_) | OwedWhat::Save(_) => vec!["Total".to_owned()],
            OwedWhat::Amounts { dice, .. } => dice.iter().map(amount_text).collect(),
        }
    }
}

/// The rolls of an effect that are open, as far as this person can give them:
/// attacks and saves first, then amounts.
#[must_use]
pub fn owed(effect: &EffectViewDto, roller: &Roller<'_>) -> Vec<Owed> {
    let author = effect.by == roller.id;
    let open = effect
        .targets
        .iter()
        .filter(|target| target.roll == Some(RollViewDto::Open));
    let checks = open.filter_map(|target| {
        let name = &target.name;
        Some(match effect.step.check {
            EffectCheck::None { .. } => return None,
            EffectCheck::Attack { bonus, .. } => Owed {
                what: OwedWhat::Attack(target.id),
                text: format!("{name}: {} to hit", format::signed(bonus)),
                mine: author,
            },
            EffectCheck::Save { ability, dc, .. } => Owed {
                what: OwedWhat::Save(target.id),
                text: format!("{name}: {} save, DC {dc}", ability_name(ability)),
                mine: (roller.plays)(target.entity),
            },
        })
    });
    let amounts = effect.asks.iter().map(|ask| {
        let mut targets = effect.targets.iter();
        let whom = ask
            .target
            .and_then(|id| targets.find(|target| target.id == id))
            .map_or("For all", |target| &target.name);
        Owed {
            what: OwedWhat::Amounts {
                target: ask.target,
                dice: ask.dice.clone(),
            },
            text: format!("{whom}: {}", amounts_text(&ask.dice)),
            mine: author,
        }
    });
    checks
        .chain(amounts)
        .filter(|owed| owed.mine || roller.is_dm)
        .collect()
}

/// The rolls that `rolls` leaves to the server, as the answers to send.
#[must_use]
pub fn automatic(
    effect: &EffectViewDto,
    roller: &Roller<'_>,
    rolls: Rolls,
) -> Vec<EffectAnswerDto> {
    let by_itself = |owed: &Owed| match rolls {
        Rolls::Ask => false,
        Rolls::Monsters => owed.mine && roller.is_dm && matches!(owed.what, OwedWhat::Save(_)),
        Rolls::Everything => owed.mine,
    };
    let mine = owed(effect, roller).into_iter().filter(by_itself);
    mine.map(|owed| owed.by_engine(None, Vec::new())).collect()
}

/// Dice and what they are for, such as `8d6 fire`.
#[must_use]
pub fn amount_text(amount: &EffectAmount) -> String {
    let dice = format::dice_expr(&amount.dice);
    format!("{dice} {}", kind_text(amount.kind, amount.damage_type))
}

fn amounts_text(amounts: &[EffectAmount]) -> String {
    let texts: Vec<_> = amounts.iter().map(amount_text).collect();
    texts.join(" and ")
}

/// The word for an amount, such as `fire` or `healing`.
#[must_use]
pub const fn kind_text(kind: AmountKind, damage_type: Option<DamageType>) -> &'static str {
    match (kind, damage_type) {
        (AmountKind::Damage, Some(kind)) => kind.as_str(),
        (AmountKind::Damage, None) => "damage",
        (AmountKind::Healing, _) => "healing",
        (AmountKind::TempHp, _) => "temporary hit points",
    }
}

/// Levels of exhaustion, such as `1 level of exhaustion`.
#[must_use]
pub fn exhaustion_text(levels: u8) -> String {
    let word = if levels == 1 { "level" } else { "levels" };
    format!("{levels} {word} of exhaustion")
}

/// What a step does, such as `Dexterity save, DC 15: 8d6 fire, half on a success`.
#[must_use]
pub fn step_text(step: &EffectStep) -> String {
    let dice = amounts_text(&step.amounts);
    let levels = (step.exhaustion > 0).then(|| exhaustion_text(step.exhaustion));
    let parts = (!dice.is_empty()).then_some(dice).into_iter().chain(levels);
    let dice = parts.collect::<Vec<_>>().join(" and ");
    let with = |check: String| {
        if dice.is_empty() {
            check
        } else {
            format!("{check}: {dice}")
        }
    };
    match step.check {
        EffectCheck::None { .. } => dice,
        EffectCheck::Attack { bonus, .. } => with(format!("{} to hit", format::signed(bonus))),
        EffectCheck::Save { ability, dc, half } => {
            let text = with(format!("{} save, DC {dc}", ability_name(ability)));
            if half && !step.amounts.is_empty() {
                format!("{text}, half on a success")
            } else {
                text
            }
        }
    }
}

// ---------------------------------------------------------------------------
// What the DM makes of it
// ---------------------------------------------------------------------------

/// The label of the switch for a defence.
#[must_use]
pub const fn defence_label(defence: Defence) -> &'static str {
    match defence {
        Defence::Immune => "Immune",
        Defence::Resistant => "Resistant",
        Defence::Vulnerable => "Vulnerable",
    }
}

/// What the DM decided about an effect beyond hits and saves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// What the DM said against the sheet of a creature. It counts for every hit
    /// and every step.
    defences: BTreeMap<(EntityId, Option<DamageType>), BTreeSet<Defence>>,
    typed: HashMap<(EffectTargetId, AmountKind), i32>,
}

impl Choices {
    /// What a target's creature has against a damage type: what the DM said,
    /// otherwise what its sheet says.
    #[must_use]
    pub fn defences(
        &self,
        target: &EffectTargetViewDto,
        kind: Option<DamageType>,
    ) -> BTreeSet<Defence> {
        let said = self.defences.get(&(target.entity, kind));
        let mut written = target.defences.iter();
        let written = written.find(|known| known.damage_type == kind);
        said.or(written.map(|known| &known.defences))
            .cloned()
            .unwrap_or_default()
    }

    /// Gives a target's creature a defence, or takes it away if it has it.
    /// Numbers that were typed for `targets`, which are all of the effect, no
    /// longer count for this creature.
    pub fn toggle(
        &mut self,
        target: &EffectTargetViewDto,
        kind: Option<DamageType>,
        defence: Defence,
        targets: &[EffectTargetViewDto],
    ) {
        let mut defences = self.defences(target, kind);
        if !defences.remove(&defence) {
            defences.insert(defence);
        }
        self.defences.insert((target.entity, kind), defences);
        let hits = targets.iter().filter(|hit| hit.entity == target.entity);
        for hit in hits {
            self.typed.remove(&(hit.id, AmountKind::Damage));
        }
    }

    fn overrules(&self, entity: EntityId) -> bool {
        self.defences.keys().any(|(known, _)| *known == entity)
    }

    /// Sets a number for a target, whatever the rules say.
    pub fn write(&mut self, target: EffectTargetId, kind: AmountKind, total: i32) {
        self.typed.insert((target, kind), total);
    }

    /// Forgets the numbers of a target, such as after another verdict.
    pub fn forget(&mut self, target: EffectTargetId) {
        self.typed.retain(|(typed, _), _| *typed != target);
    }
}

/// Whether the step reaches a target, as the DM said or as the rolls suggest.
#[must_use]
pub fn reached(target: &EffectTargetViewDto) -> Option<bool> {
    target.landed.or(target.suggested)
}

/// What happens to one target. `None` while it is open.
#[must_use]
pub fn outcome(
    step: &EffectStep,
    target: &EffectTargetViewDto,
    choices: &Choices,
) -> Option<HpResultDto> {
    let known = target.result.map(|result| HpResultDto {
        damage: damage_after(step, target, choices).unwrap_or(result.damage),
        ..result
    });
    let typed = |kind| choices.typed.get(&(target.id, kind)).copied();
    let [damage, healing, temp_hp] =
        [AmountKind::Damage, AmountKind::Healing, AmountKind::TempHp].map(typed);
    if known.is_none() && damage.or(healing).or(temp_hp).is_none() {
        return None;
    }
    let known = known.unwrap_or(HpResultDto {
        entity: target.entity,
        damage: 0,
        healing: 0,
        temp_hp: 0,
        exhaustion: 0,
    });
    Some(HpResultDto {
        entity: target.entity,
        damage: damage.unwrap_or(known.damage),
        healing: healing.unwrap_or(known.healing),
        temp_hp: temp_hp.unwrap_or(known.temp_hp),
        exhaustion: known.exhaustion,
    })
}

/// The damage with the defences that the DM changed. `None` when the sheet of
/// the creature counts, so the number of the server does too.
fn damage_after(step: &EffectStep, target: &EffectTargetViewDto, choices: &Choices) -> Option<i32> {
    if !choices.overrules(target.entity) {
        return None;
    }
    let half = matches!(step.check, EffectCheck::Save { half: true, .. });
    let lands = reached(target) == Some(true);
    if !lands && !half {
        return Some(0);
    }
    let parts: Vec<_> = damage_by_type(target)
        .into_iter()
        .map(|(kind, total)| (total, choices.defences(target, kind)))
        .collect();
    let parts = parts
        .iter()
        .map(|(total, defences)| (*total, Some(defences)));
    Some(damage_taken(parts, !lands))
}

/// What the sheet of a target says about this damage: what counts, then what is
/// left to the DM.
#[must_use]
pub fn defence_notes(target: &EffectTargetViewDto) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    for because in target.defences.iter().flat_map(|known| &known.because) {
        if !notes.contains(because) {
            notes.push(because.clone());
        }
    }
    let remarks = target.remarks.iter();
    notes.extend(remarks.map(|remark| format!("{remark} (yours to judge)")));
    notes
}

/// The damage that was rolled for a target, one total for each type in the
/// order of the dice.
#[must_use]
pub fn damage_by_type(target: &EffectTargetViewDto) -> Vec<(Option<DamageType>, i32)> {
    let mut totals: Vec<(Option<DamageType>, i32)> = Vec::new();
    let damage = target
        .amounts
        .iter()
        .filter(|amount| amount.kind == AmountKind::Damage);
    for amount in damage {
        match totals
            .iter_mut()
            .find(|(kind, _)| *kind == amount.damage_type)
        {
            Some((_, total)) => *total = total.saturating_add(amount.total),
            None => totals.push((amount.damage_type, amount.total)),
        }
    }
    totals
}

/// The kinds of amounts that a target can get, for the number boxes: those of
/// the step, or damage when it has none and does not exhaust either.
#[must_use]
pub fn kinds(step: &EffectStep) -> Vec<AmountKind> {
    let every = [AmountKind::Damage, AmountKind::Healing, AmountKind::TempHp];
    let has = |kind: &AmountKind| step.amounts.iter().any(|amount| amount.kind == *kind);
    let kinds: Vec<_> = every.into_iter().filter(has).collect();
    if kinds.is_empty() && step.exhaustion == 0 {
        vec![AmountKind::Damage]
    } else {
        kinds
    }
}

/// The part of a result that a number box shows.
#[must_use]
pub const fn part(result: &HpResultDto, kind: AmountKind) -> i32 {
    match kind {
        AmountKind::Damage => result.damage,
        AmountKind::Healing => result.healing,
        AmountKind::TempHp => result.temp_hp,
    }
}

/// What was rolled for a target, such as `11 slashing and 5 fire`.
#[must_use]
pub fn rolled_text(amounts: &[RolledAmount]) -> String {
    let texts: Vec<_> = amounts
        .iter()
        .map(|amount| {
            let kind = kind_text(amount.kind, amount.damage_type);
            format!("{} {kind}", amount.total)
        })
        .collect();
    texts.join(" and ")
}

/// The targets that nothing is known about yet.
#[must_use]
pub fn undecided(effect: &EffectViewDto, choices: &Choices) -> usize {
    let targets = effect.targets.iter();
    targets
        .filter(|target| outcome(&effect.step, target, choices).is_none())
        .count()
}

/// The creatures of an effect, each one once, with their names.
#[must_use]
pub fn creatures(effect: &EffectViewDto) -> Vec<(EntityId, String)> {
    let mut seen = BTreeSet::new();
    let targets = effect.targets.iter();
    targets
        .filter(|target| seen.insert(target.entity))
        .map(|target| (target.entity, target.name.clone()))
        .collect()
}

/// Whether the further step goes to a creature unless the DM says otherwise: it
/// does when one of its entries was reached, or when the step is for everybody.
#[must_use]
pub fn goes_on(effect: &EffectViewDto, entity: EntityId) -> bool {
    if effect.further.first().is_some_and(|step| step.everybody) {
        return true;
    }
    let mut entries = effect.targets.iter();
    entries.any(|target| target.entity == entity && reached(target) == Some(true))
}

/// The suggested verdicts for every target that has a roll and none yet. The DM
/// accepts them with one press.
#[must_use]
pub fn as_rolled(effect: &EffectViewDto) -> Vec<VerdictDto> {
    let open = effect
        .targets
        .iter()
        .filter(|target| target.landed.is_none());
    open.filter_map(|target| {
        Some(VerdictDto {
            target: target.id,
            landed: target.suggested?,
        })
    })
    .collect()
}

/// Applies what is known of every target and goes on with `next`.
#[must_use]
pub fn settle(effect: &EffectViewDto, choices: &Choices, next: Vec<EntityId>) -> CommandDto {
    let targets = effect.targets.iter();
    CommandDto::SettleEffect {
        effect: effect.id,
        results: targets
            .filter_map(|target| outcome(&effect.step, target, choices))
            .collect(),
        next,
    }
}

/// Extra dice that somebody types, such as `2d8 radiant`. Nothing when the box
/// is empty.
///
/// # Errors
///
/// A display message when they do not read.
pub fn extra_dice(line: &str) -> Result<Vec<EffectAmount>, String> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(Vec::new());
    }
    let amounts = written_amounts(line);
    if !amounts.is_empty() {
        return Ok(amounts);
    }
    parse_dice(line).map(|dice| vec![damage_of(dice, None)])
}

#[cfg(test)]
mod tests {
    use localtt_core::types::EffectId;
    use localtt_protocol::{
        AmountAskDto,
        CastAttackDto,
        CastRollDto,
        CastSaveDto,
        DamageDefenceDto,
    };

    use super::*;

    fn dice(count: i32, sides: i32) -> DiceExpr {
        DiceExpr::Roll {
            count,
            sides,
            keep: None,
        }
    }

    fn fire(count: i32) -> EffectAmount {
        damage_of(dice(count, 6), Some(DamageType::Fire))
    }

    fn burnt(total: i32) -> RolledAmount {
        RolledAmount {
            kind: AmountKind::Damage,
            damage_type: Some(DamageType::Fire),
            total,
        }
    }

    const ATTACK: EffectCheck = EffectCheck::Attack {
        kind: AttackKind::Melee,
        bonus: 5,
        ammunition: None,
    };

    const SAVE: EffectCheck = EffectCheck::Save {
        ability: Ability::Dexterity,
        dc: 15,
        half: true,
    };

    fn target(name: &str) -> EffectTargetViewDto {
        EffectTargetViewDto {
            id: EffectTargetId::new(),
            entity: EntityId::new(),
            name: name.to_owned(),
            roll: Some(RollViewDto::Open),
            suggested: None,
            landed: None,
            amounts: Vec::new(),
            defences: Vec::new(),
            remarks: Vec::new(),
            result: None,
        }
    }

    fn waiting(check: EffectCheck, targets: Vec<EffectTargetViewDto>) -> EffectViewDto {
        EffectViewDto {
            id: EffectId::new(),
            by: PlayerId::new(),
            entity: None,
            name: "Fireball".to_owned(),
            qualities: BTreeSet::new(),
            step: EffectStep {
                check,
                amounts: vec![fire(8)],
                exhaustion: 0,
                everybody: false,
            },
            further: Vec::new(),
            asks: Vec::new(),
            targets,
        }
    }

    fn hit(entity: EntityId, damage: i32) -> HpResultDto {
        HpResultDto {
            entity,
            damage,
            healing: 0,
            temp_hp: 0,
            exhaustion: 0,
        }
    }

    #[test]
    fn a_browser_remembers_what_it_rolls() {
        for (rolls, dm, player) in [
            (Rolls::Ask, Rolls::Monsters, Rolls::Everything),
            (Rolls::Monsters, Rolls::Everything, Rolls::Everything),
            (Rolls::Everything, Rolls::Ask, Rolls::Ask),
        ] {
            assert_eq!(rolls.next(true), dm);
            assert_eq!(rolls.next(false), player);
            assert_eq!(Rolls::read(Some(rolls.value())), rolls);
            assert!(rolls.label(true).starts_with("Rolls: "));
            assert_eq!(rolls.for_monsters(), rolls != Rolls::Ask);
        }
        assert_eq!(Rolls::read(None), Rolls::Ask);
        assert_eq!(Rolls::Monsters.label(false), Rolls::Ask.label(false));
    }

    #[test]
    fn a_spell_becomes_steps() {
        // Arrange
        let roll = |kind, types: Vec<DamageType>, count| CastRollDto {
            kind,
            types,
            dice: dice(2, 6),
            count,
        };
        let one = |rolls| SpellEffect {
            rolls,
            ..SpellEffect::default()
        };
        let save = CastSaveDto {
            abilities: vec![Ability::Strength, Ability::Dexterity],
            dc: 13,
            half: false,
        };
        let damage = |types, count| roll(SpellRollKindDto::Damage, types, count);
        let steps = |effect: &SpellEffect, ability| {
            let effect = spell("Test", effect, ability).expect("it does something");
            let steps = effect.steps.iter().map(step_text);
            (repeats(&effect.steps[0]), steps.collect::<Vec<_>>())
        };

        // Act and assert
        let knife = SpellEffect {
            attack: Some(CastAttackDto {
                ranged: true,
                bonus: 5,
            }),
            save: Some(save.clone()),
            rolls: vec![
                damage(vec![DamageType::Piercing], 1),
                damage(vec![DamageType::Cold], 1),
            ],
            higher: None,
        };
        let expected = ["+5 to hit: 2d6 piercing", "Dexterity save, DC 13: 2d6 cold"];
        assert_eq!(
            steps(&knife, Some(Ability::Dexterity)),
            (true, expected.map(str::to_owned).to_vec())
        );
        let rays = SpellEffect {
            save: None,
            ..knife.clone()
        };
        assert_eq!(
            steps(&rays, None).1,
            ["+5 to hit: 2d6 piercing and 2d6 cold"]
        );
        let hold = SpellEffect {
            save: Some(save),
            ..SpellEffect::default()
        };
        assert_eq!(
            steps(&hold, Some(Ability::Wisdom)),
            (false, vec!["Strength save, DC 13".to_owned()])
        );
        let choice = vec![DamageType::Cold, DamageType::Fire];
        let missiles = one(vec![damage(choice, 3)]);
        assert_eq!(
            steps(&missiles, None),
            (true, vec!["2d6 damage".to_owned()])
        );
        let cure = one(vec![
            roll(SpellRollKindDto::Healing, Vec::new(), 1),
            roll(SpellRollKindDto::TempHp, Vec::new(), 1),
        ]);
        assert_eq!(
            steps(&cure, None),
            (
                false,
                vec!["2d6 healing and 2d6 temporary hit points".to_owned()]
            )
        );
        let sleep = one(vec![roll(SpellRollKindDto::Affected, Vec::new(), 1)]);
        assert_eq!(spell("Sleep", &sleep, None), None);
    }

    #[test]
    fn a_damage_line_is_read_by_type_or_not_at_all() {
        let read = |line: &str| {
            let amounts = written_amounts(line);
            amounts.iter().map(amount_text).collect::<Vec<_>>()
        };
        assert_eq!(
            read("1d8+3 Slashing damage plus 2d6 (fire)"),
            ["1d8+3 slashing", "2d6 fire"]
        );
        assert_eq!(read("1d4"), ["1d4 damage"]);
        assert!(read("see the text").is_empty());
        assert!(read("1d8 plus half of 2d6").is_empty());

        assert_eq!(extra_dice(" "), Ok(Vec::new()));
        let smite = extra_dice("2d8 radiant").expect("it reads");
        assert_eq!(smite[0].damage_type, Some(DamageType::Radiant));
        let flat = extra_dice("5").expect("a number reads");
        assert_eq!(flat[0].dice, DiceExpr::Const { value: 5 });
        assert!(extra_dice("much").is_err());
    }

    #[test]
    fn a_further_step_is_typed() {
        let mut draft = StepDraft {
            damage: "3d6 poison".to_owned(),
            ..StepDraft::default()
        };
        assert!(draft.step().is_err(), "there is no DC yet");
        draft.dc = " 11 ".to_owned();
        draft.half = true;
        let text = |draft: &StepDraft| draft.step().map(|step| step_text(&step));
        assert_eq!(
            text(&draft).as_deref(),
            Ok("Constitution save, DC 11: 3d6 poison, half on a success")
        );
        draft.damage.clear();
        assert_eq!(text(&draft).as_deref(), Ok("Constitution save, DC 11"));
        draft.save = None;
        assert!(text(&draft).is_err(), "it does nothing");
        draft.damage = "2d8 cold".to_owned();
        assert_eq!(text(&draft).as_deref(), Ok("2d8 cold"));
        draft.damage = "lots".to_owned();
        assert!(text(&draft).is_err());
    }

    #[test]
    fn everybody_is_asked_for_their_own_rolls() {
        // Arrange: a fireball that hits the author and a goblin.
        let (aria, goblin) = (target("Aria"), target("Goblin"));
        let hers = aria.entity;
        let mut effect = waiting(SAVE, vec![aria, goblin.clone()]);
        effect.asks = vec![AmountAskDto {
            target: None,
            dice: vec![fire(8)],
        }];
        let player = Roller {
            id: effect.by,
            is_dm: false,
            plays: &|entity| entity == hers,
        };
        let dm = Roller {
            id: PlayerId::new(),
            is_dm: true,
            plays: &|entity| entity == goblin.entity,
        };
        let texts = |roller: &Roller<'_>, mine| {
            let owed = owed(&effect, roller).into_iter();
            let texts = owed.filter(|owed| owed.mine == mine).map(|owed| owed.text);
            texts.collect::<Vec<_>>()
        };

        // Act and assert
        assert_eq!(
            texts(&player, true),
            ["Aria: Dexterity save, DC 15", "For all: 8d6 fire"]
        );
        assert!(texts(&player, false).is_empty());
        assert_eq!(texts(&dm, true), ["Goblin: Dexterity save, DC 15"]);
        assert_eq!(
            texts(&dm, false),
            ["Aria: Dexterity save, DC 15", "For all: 8d6 fire"]
        );
        for (roller, rolls, count) in [
            (&player, Rolls::Ask, 0),
            (&player, Rolls::Monsters, 0),
            (&player, Rolls::Everything, 2),
            (&dm, Rolls::Monsters, 1),
            (&dm, Rolls::Everything, 1),
        ] {
            let sent = automatic(&effect, roller, rolls);
            assert_eq!(sent.len(), count, "{rolls:?}");
        }
    }

    #[test]
    fn an_attack_and_its_damage_are_asked_for_one_after_the_other() {
        // Arrange
        let (one, two) = (target("Goblin 1"), target("Goblin 2"));
        let hit = one.id;
        let mut effect = waiting(ATTACK, vec![one, two]);
        effect.targets[0].roll = Some(RollViewDto::Rolled(D20Result {
            total: 20,
            natural: None,
        }));
        effect.asks = vec![AmountAskDto {
            target: Some(hit),
            dice: vec![fire(1), damage_of(dice(1, 4), None)],
        }];
        let author = Roller {
            id: effect.by,
            is_dm: false,
            plays: &|_| false,
        };

        // Act
        let owed = owed(&effect, &author);

        // Assert
        let texts: Vec<_> = owed.iter().map(|owed| owed.text.as_str()).collect();
        assert_eq!(
            texts,
            ["Goblin 2: +5 to hit", "Goblin 1: 1d6 fire and 1d4 damage"]
        );
        assert_eq!(owed[1].key(), OwedKey::Amounts(Some(hit)));
        assert_eq!(owed[1].key().target(), Some(hit));
        assert_eq!(owed[0].key().target(), Some(effect.targets[1].id));
        assert_eq!(OwedKey::Amounts(None).target(), None);
        assert_eq!(owed[1].number_labels(), ["1d6 fire", "1d4 damage"]);
        assert_eq!(owed[0].number_labels(), ["Total"]);
        let nothing = waiting(EffectCheck::None { each: false }, vec![target("Goblin")]);
        assert!(super::owed(&nothing, &author).is_empty());
    }

    #[test]
    fn a_roll_is_typed_or_left_to_the_server() {
        // Arrange
        let entry = EffectTargetId::new();
        let attack = Owed {
            what: OwedWhat::Attack(entry),
            text: String::new(),
            mine: true,
        };
        let damage = Owed {
            what: OwedWhat::Amounts {
                target: Some(entry),
                dice: vec![fire(1), fire(2)],
            },
            text: String::new(),
            mine: true,
        };
        let typed = |numbers: &[&str]| -> Vec<String> {
            numbers.iter().map(|number| (*number).to_owned()).collect()
        };

        // Act and assert
        assert_eq!(attack.key(), OwedKey::Check(entry));
        assert_eq!(
            attack.by_hand(&typed(&[" 25 "]), true),
            Ok(EffectAnswerDto::Check {
                target: entry,
                roll: CheckRollDto::Person(D20Result {
                    total: 25,
                    natural: Some(20),
                }),
            })
        );
        assert!(attack.by_hand(&[], false).is_err());
        assert_eq!(
            damage.by_hand(&typed(&["4", "7"]), false),
            Ok(EffectAnswerDto::Amounts {
                target: Some(entry),
                roll: AmountRollDto::Person {
                    amounts: vec![burnt(4), burnt(7)],
                },
            })
        );
        assert!(damage.by_hand(&typed(&["4"]), false).is_err());
        assert!(damage.by_hand(&typed(&["4", "-7"]), false).is_err());
        let mode = Some(RollHintDto::Advantage);
        assert_eq!(
            attack.by_engine(mode, Vec::new()),
            EffectAnswerDto::Check {
                target: entry,
                roll: CheckRollDto::Engine { mode },
            }
        );
        assert_eq!(
            damage.by_engine(None, vec![fire(3)]),
            EffectAnswerDto::Amounts {
                target: Some(entry),
                roll: AmountRollDto::Engine {
                    extra: vec![fire(3)],
                },
            }
        );
    }

    #[test]
    fn a_defence_changes_only_its_damage_type_and_after_the_save() {
        // Arrange: 11 slashing, 7 and 6 fire, and the goblin fails its save.
        let slashing = RolledAmount {
            kind: AmountKind::Damage,
            damage_type: Some(DamageType::Slashing),
            total: 11,
        };
        let mut goblin = target("Goblin");
        goblin.suggested = Some(true);
        goblin.amounts = vec![slashing, burnt(7), burnt(6)];
        goblin.result = Some(hit(goblin.entity, 24));
        let mut effect = waiting(SAVE, vec![goblin]);
        let id = effect.targets[0].entity;
        let fire = Some(DamageType::Fire);
        let mut choices = Choices::default();
        let damage = |effect: &EffectViewDto, choices: &Choices| {
            let result = outcome(&effect.step, &effect.targets[0], choices);
            result.expect("it is rolled").damage
        };
        let mut press = |defence, effect: &EffectViewDto| {
            choices.toggle(&effect.targets[0], fire, defence, &effect.targets);
            damage(effect, &choices)
        };

        // Act and assert
        let kinds = [(Some(DamageType::Slashing), 11), (fire, 13)];
        assert_eq!(damage_by_type(&effect.targets[0]), kinds);
        for (defence, taken) in Defence::EVERY.into_iter().zip([11, 11 + 6, 11 + 26]) {
            assert_eq!(press(defence, &effect), taken);
            assert_eq!(press(defence, &effect), 24, "pressed again");
        }
        press(Defence::Vulnerable, &effect);
        assert_eq!(press(Defence::Resistant, &effect), 11 + 12, "both count");
        press(Defence::Vulnerable, &effect);

        // A save halves first, so a resisted type is halved twice.
        effect.targets[0].suggested = Some(false);
        effect.targets[0].result = Some(hit(id, 12));
        assert_eq!(damage(&effect, &choices), 5 + 3);
        effect.targets[0].landed = Some(true);
        assert_eq!(damage(&effect, &choices), 11 + 6, "the DM says it failed");
        effect.step.check = ATTACK;
        effect.targets[0].landed = Some(false);
        effect.targets[0].result = Some(hit(id, 0));
        assert_eq!(damage(&effect, &choices), 0, "a miss stays a miss");
        assert!(choices.defences(&effect.targets[0], None).is_empty());
        let labels = Defence::EVERY.map(defence_label);
        assert_eq!(labels, ["Immune", "Resistant", "Vulnerable"]);
    }

    #[test]
    fn the_sheet_says_what_counts_until_the_dm_says_otherwise() {
        // Arrange: a devil that shrugs off fire, and the server knows it.
        let fire = Some(DamageType::Fire);
        let mut devil = target("Devil");
        devil.suggested = Some(true);
        devil.amounts = vec![burnt(10)];
        devil.defences = vec![DamageDefenceDto {
            damage_type: fire,
            defences: BTreeSet::from([Defence::Immune]),
            because: vec!["Damage immunities: fire".to_owned()],
        }];
        devil.remarks = vec!["Damage resistances: moonlight".to_owned()];
        devil.result = Some(hit(devil.entity, 0));
        let effect = waiting(SAVE, vec![devil]);
        let devil = &effect.targets[0];
        let damage = |choices: &Choices| outcome(&effect.step, devil, choices).map(|it| it.damage);
        let mut choices = Choices::default();

        // Act and assert
        assert_eq!(choices.defences(devil, fire), [Defence::Immune].into());
        assert_eq!(damage(&choices), Some(0));
        choices.toggle(devil, fire, Defence::Immune, &effect.targets);
        assert!(choices.defences(devil, fire).is_empty());
        assert_eq!(damage(&choices), Some(10));
        assert_eq!(
            defence_notes(devil),
            [
                "Damage immunities: fire",
                "Damage resistances: moonlight (yours to judge)",
            ]
        );
    }

    #[test]
    fn a_weapon_says_what_it_is_and_a_spell_need_not() {
        let mut effect = waiting(ATTACK, vec![target("Orc")]);
        assert_eq!(weapon_text(&effect), None);
        effect.qualities = [AttackQuality::Silvered, AttackQuality::Magical].into();
        assert_eq!(weapon_text(&effect).as_deref(), Some("magical, silvered"));
        effect.step.check = SAVE;
        assert_eq!(weapon_text(&effect), None);
    }

    #[test]
    fn a_typed_number_beats_the_rules_until_something_else_is_said() {
        // Arrange: two hits on the same goblin.
        let mut goblin = target("Goblin");
        goblin.suggested = Some(true);
        goblin.landed = Some(true);
        goblin.amounts = vec![burnt(10)];
        goblin.result = Some(hit(goblin.entity, 10));
        let mut second = goblin.clone();
        second.id = EffectTargetId::new();
        let effect = waiting(ATTACK, vec![goblin, second]);
        let first = effect.targets[0].id;
        let damage = |choices: &Choices| {
            let results = effect.targets.iter();
            let results = results.map(|target| outcome(&effect.step, target, choices));
            results
                .map(|result| result.expect("it is rolled").damage)
                .collect::<Vec<_>>()
        };
        let mut choices = Choices::default();

        // Act and assert
        choices.write(first, AmountKind::Damage, 3);
        assert_eq!(damage(&choices), [3, 10]);
        let fire = Some(DamageType::Fire);
        choices.toggle(
            &effect.targets[0],
            fire,
            Defence::Resistant,
            &effect.targets,
        );
        assert_eq!(damage(&choices), [5, 5], "it resists every hit");
        choices.write(first, AmountKind::Damage, 4);
        choices.forget(first);
        assert_eq!(damage(&choices), [5, 5]);
    }

    #[test]
    fn a_target_that_is_open_can_get_a_number() {
        let mut effect = waiting(SAVE, vec![target("Orc")]);
        let id = effect.targets[0].id;
        let mut choices = Choices::default();
        assert_eq!(outcome(&effect.step, &effect.targets[0], &choices), None);
        choices.write(id, AmountKind::Healing, 4);
        let result = outcome(&effect.step, &effect.targets[0], &choices).expect("it is typed");
        let every = [AmountKind::Damage, AmountKind::Healing, AmountKind::TempHp];
        assert_eq!(every.map(|kind| part(&result, kind)), [0, 4, 0]);

        assert_eq!(kinds(&effect.step), [AmountKind::Damage]);
        effect.step.amounts[0].kind = AmountKind::TempHp;
        assert_eq!(kinds(&effect.step), [AmountKind::TempHp]);
        effect.step.amounts.clear();
        assert_eq!(kinds(&effect.step), [AmountKind::Damage]);
    }

    #[test]
    fn applying_sends_what_is_known() {
        // Arrange: one is burnt, one is open, and one is decided by hand.
        let mut effect = waiting(SAVE, vec![target("A"), target("B"), target("C")]);
        effect.targets[0].result = Some(hit(effect.targets[0].entity, 21));
        effect.targets[0].suggested = Some(true);
        let c = effect.targets[2].clone();
        let mut choices = Choices::default();
        assert_eq!(undecided(&effect, &choices), 2);
        choices.write(c.id, AmountKind::Damage, 0);

        // Act
        let command = settle(&effect, &choices, vec![c.entity]);

        // Assert
        assert_eq!(undecided(&effect, &choices), 1);
        assert_eq!(
            command,
            CommandDto::SettleEffect {
                effect: effect.id,
                results: vec![hit(effect.targets[0].entity, 21), hit(c.entity, 0)],
                next: vec![c.entity],
            }
        );
    }

    #[test]
    fn a_march_exhausts_and_goes_on_for_everybody() {
        // Arrange
        let save = EffectCheck::Save {
            ability: Ability::Constitution,
            dc: 11,
            half: false,
        };
        let hour = EffectStep {
            exhaustion: 1,
            everybody: true,
            ..EffectStep::new(save, Vec::new())
        };
        let mut rested = target("Aria");
        rested.suggested = Some(false);
        rested.result = Some(hit(rested.entity, 0));
        let mut tired = target("Bo");
        tired.suggested = Some(true);
        tired.result = Some(HpResultDto {
            exhaustion: 1,
            ..hit(tired.entity, 0)
        });
        let walkers = [rested.entity, tired.entity];
        let mut effect = waiting(save, vec![rested, tired]);
        effect.step = hour.clone();
        effect.further = vec![hour];

        // Act
        let command = settle(&effect, &Choices::default(), walkers.to_vec());

        // Assert
        assert_eq!(
            step_text(&effect.step),
            "Constitution save, DC 11: 1 level of exhaustion"
        );
        assert_eq!(kinds(&effect.step), []);
        assert!(walkers.iter().all(|walker| goes_on(&effect, *walker)));
        let CommandDto::SettleEffect { results, next, .. } = command else {
            panic!("it is applied");
        };
        let levels: Vec<_> = results.iter().map(|result| result.exhaustion).collect();
        assert_eq!(levels, [0, 1]);
        assert_eq!(next, walkers);
        effect.step.exhaustion = 2;
        effect.step.amounts = vec![fire(1)];
        assert_eq!(
            step_text(&effect.step),
            "Constitution save, DC 11: 1d6 fire and 2 levels of exhaustion"
        );
    }

    #[test]
    fn a_further_step_goes_to_those_who_were_reached() {
        // Arrange: two attacks on one creature, one of them hits.
        let mut effect = waiting(ATTACK, vec![target("A"), target("A"), target("B")]);
        let a = effect.targets[0].entity;
        effect.targets[1].entity = a;
        effect.targets[0].suggested = Some(true);
        effect.targets[0].landed = Some(false);
        effect.targets[1].suggested = Some(true);
        effect.targets[2].suggested = Some(false);
        let b = effect.targets[2].entity;

        // Act and assert
        let named = [(a, "A".to_owned()), (b, "B".to_owned())];
        assert_eq!(creatures(&effect), named);
        assert!(goes_on(&effect, a));
        assert!(!goes_on(&effect, b));
        let verdicts = as_rolled(&effect).into_iter();
        let verdicts: Vec<_> = verdicts.map(|one| (one.target, one.landed)).collect();
        assert_eq!(
            verdicts,
            [(effect.targets[1].id, true), (effect.targets[2].id, false)]
        );
    }

    #[test]
    fn amounts_say_what_they_are() {
        let healing = RolledAmount {
            kind: AmountKind::Healing,
            damage_type: None,
            total: 7,
        };
        assert_eq!(rolled_text(&[burnt(11), healing]), "11 fire and 7 healing");
    }
}
