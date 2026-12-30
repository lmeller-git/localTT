//! Effects on targets: whom one can pick, the rolls somebody owes, and what the
//! DM applies.
//!
//! Pure like [`crate::combat`]: DTOs in, texts and commands out.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    AmountKind,
    AttackKind,
    D20Result,
    DamageType,
    DiceExpr,
    Effect,
    EffectAmount,
    EffectCheck,
    EffectStep,
    EffectTargetId,
    EntityId,
    InventoryEntryId,
    PlayerId,
    RolledAmount,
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
    /// The saves of the DM's creatures.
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
            Self::Monsters => "Rolls: monsters save by themselves",
            Self::Everything => "Rolls: all by themselves",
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
pub fn repeats(effect: &Effect) -> bool {
    effect.steps.first().is_some_and(|step| match step.check {
        EffectCheck::None { each } => each,
        EffectCheck::Attack { .. } => true,
        EffectCheck::Save { .. } => false,
    })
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
        });
    }
    let amounts: Vec<_> = amounts.collect();
    if let Some(check) = save {
        steps.push(EffectStep { check, amounts });
    } else if !amounts.is_empty() {
        let each = spell.rolls.iter().any(|roll| roll.count > 1);
        let check = EffectCheck::None { each };
        steps.push(EffectStep { check, amounts });
    }
    let name = name.to_owned();
    (!steps.is_empty()).then_some(Effect { name, steps })
}

/// An attack line as an effect on targets.
#[must_use]
pub fn attack(
    name: String,
    kind: AttackKind,
    bonus: i32,
    ammunition: Option<InventoryEntryId>,
    amounts: Vec<EffectAmount>,
) -> Effect {
    let check = EffectCheck::Attack {
        kind,
        bonus,
        ammunition,
    };
    let steps = vec![EffectStep { check, amounts }];
    Effect { name, steps }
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
        Ok(EffectStep { check, amounts })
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

const fn kind_text(kind: AmountKind, damage_type: Option<DamageType>) -> &'static str {
    match (kind, damage_type) {
        (AmountKind::Damage, Some(kind)) => kind.as_str(),
        (AmountKind::Damage, None) => "damage",
        (AmountKind::Healing, _) => "healing",
        (AmountKind::TempHp, _) => "temporary hit points",
    }
}

/// What a step does, such as `Dexterity save, DC 15: 8d6 fire, half on a success`.
#[must_use]
pub fn step_text(step: &EffectStep) -> String {
    let dice = amounts_text(&step.amounts);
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

/// The part of the amounts that a creature gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    /// Nothing, such as an immune creature.
    None,
    /// Half, rounded down.
    Half,
    /// Everything.
    All,
    /// Twice as much, such as a vulnerable creature.
    Double,
}

impl Share {
    /// Every share, from the least to the most.
    pub const EVERY: [Self; 4] = [Self::None, Self::Half, Self::All, Self::Double];

    /// The button label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Half => "Half",
            Self::All => "All",
            Self::Double => "Double",
        }
    }

    const fn of(self, total: i32) -> i32 {
        match self {
            Self::None => 0,
            Self::Half => total / 2,
            Self::All => total,
            Self::Double => total.saturating_mul(2),
        }
    }
}

/// What the DM chose for one target instead of what the rules say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A part of everything that was rolled.
    Share(Share),
    /// This much damage.
    Damage(i32),
}

/// What each target gets that the DM decided about.
pub type Choices = BTreeMap<EffectTargetId, Choice>;

/// Whether the step reaches a target, as the DM said or as the rolls suggest.
#[must_use]
pub fn reached(target: &EffectTargetViewDto) -> Option<bool> {
    target.landed.or(target.suggested)
}

/// What happens to one target. `None` while it is open.
#[must_use]
pub fn outcome(target: &EffectTargetViewDto, choice: Option<Choice>) -> Option<HpResultDto> {
    let nothing = HpResultDto {
        entity: target.entity,
        damage: 0,
        healing: 0,
        temp_hp: 0,
    };
    match choice {
        None => target.result,
        Some(Choice::Damage(damage)) => Some(HpResultDto {
            damage,
            ..target.result.unwrap_or(nothing)
        }),
        Some(Choice::Share(share)) => {
            let sum = |kind| {
                let amounts = target.amounts.iter().filter(|amount| amount.kind == kind);
                let total = amounts.fold(0_i32, |sum, amount| sum.saturating_add(amount.total));
                share.of(total)
            };
            let known = !target.amounts.is_empty() || share == Share::None;
            known.then(|| HpResultDto {
                damage: sum(AmountKind::Damage),
                healing: sum(AmountKind::Healing),
                temp_hp: sum(AmountKind::TempHp),
                ..nothing
            })
        }
    }
}

/// The share that a result is, to mark its button.
#[must_use]
pub fn share_of(target: &EffectTargetViewDto, result: &HpResultDto) -> Option<Share> {
    if target.amounts.is_empty() {
        return None;
    }
    // From the most to the least, so that one point halved is nothing, not half.
    let shares = [Share::All, Share::None, Share::Half, Share::Double];
    shares
        .into_iter()
        .find(|share| outcome(target, Some(Choice::Share(*share))).as_ref() == Some(result))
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

/// Healing and temporary hit points of a result. The damage has a box of its
/// own.
#[must_use]
pub fn relief_text(result: &HpResultDto) -> Option<String> {
    let healing = (result.healing > 0).then(|| format!("{} healing", result.healing));
    let temp = (result.temp_hp > 0).then(|| format!("{} temporary", result.temp_hp));
    let texts: Vec<_> = healing.into_iter().chain(temp).collect();
    (!texts.is_empty()).then(|| texts.join(" and "))
}

/// The targets that nothing is known about yet.
#[must_use]
pub fn undecided(effect: &EffectViewDto, choices: &Choices) -> usize {
    let targets = effect.targets.iter();
    targets
        .filter(|target| outcome(target, choices.get(&target.id).copied()).is_none())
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
/// does when one of its entries was reached.
#[must_use]
pub fn goes_on(effect: &EffectViewDto, entity: EntityId) -> bool {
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
            .filter_map(|target| outcome(target, choices.get(&target.id).copied()))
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
    use localtt_protocol::{AmountAskDto, CastAttackDto, CastRollDto, CastSaveDto};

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
            result: None,
        }
    }

    fn waiting(check: EffectCheck, targets: Vec<EffectTargetViewDto>) -> EffectViewDto {
        EffectViewDto {
            id: EffectId::new(),
            by: PlayerId::new(),
            entity: None,
            name: "Fireball".to_owned(),
            step: EffectStep {
                check,
                amounts: vec![fire(8)],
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
            (repeats(&effect), steps.collect::<Vec<_>>())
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
    fn the_dm_takes_what_the_rules_say_or_something_else() {
        // Arrange: a save for half of 21.
        let mut goblin = target("Goblin");
        goblin.suggested = Some(false);
        goblin.amounts = vec![burnt(21)];
        goblin.result = Some(hit(goblin.entity, 10));
        let share = |share| outcome(&goblin, Some(Choice::Share(share)));

        // Act and assert
        assert_eq!(outcome(&goblin, None), goblin.result);
        let damage = Share::EVERY.map(|part| share(part).expect("it is rolled").damage);
        assert_eq!(damage, [0, 10, 21, 42]);
        for part in Share::EVERY {
            let result = share(part).expect("it is rolled");
            assert_eq!(share_of(&goblin, &result), Some(part), "{}", part.label());
        }
        let typed = outcome(&goblin, Some(Choice::Damage(13))).expect("typed");
        assert_eq!(typed.damage, 13);
        assert_eq!(share_of(&goblin, &typed), None);

        let open = target("Orc");
        assert_eq!(outcome(&open, None), None);
        assert_eq!(outcome(&open, Some(Choice::Share(Share::All))), None);
        let spared = outcome(&open, Some(Choice::Share(Share::None)));
        assert_eq!(spared, Some(hit(open.entity, 0)));
        assert_eq!(share_of(&open, &hit(open.entity, 0)), None);
    }

    #[test]
    fn applying_sends_what_is_known() {
        // Arrange: one is burnt, one is open, and one is decided by hand.
        let mut effect = waiting(SAVE, vec![target("A"), target("B"), target("C")]);
        effect.targets[0].result = Some(hit(effect.targets[0].entity, 21));
        effect.targets[0].suggested = Some(true);
        let c = effect.targets[2].clone();
        let mut choices = Choices::new();
        assert_eq!(undecided(&effect, &choices), 2);
        choices.insert(c.id, Choice::Share(Share::None));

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
    fn results_say_what_they_are() {
        let healing = RolledAmount {
            kind: AmountKind::Healing,
            damage_type: None,
            total: 7,
        };
        assert_eq!(rolled_text(&[burnt(11), healing]), "11 fire and 7 healing");
        let mut result = hit(EntityId::new(), 5);
        assert_eq!(relief_text(&result), None);
        result.healing = 7;
        result.temp_hp = 3;
        assert_eq!(
            relief_text(&result).as_deref(),
            Some("7 healing and 3 temporary")
        );
    }
}
