//! Effects on targets: the rolls that are owed, and what they come to
//! (`docs/engine.md`, section 4.11).
//!
//! The commands that change an effect are in [`crate::commands`]; the views come
//! from [`crate::services::effects`]. Both share the arithmetic here, so the DM
//! cannot be shown something else than the rules say.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    AmountKind,
    AnyEntity,
    AttackQuality,
    D20Result,
    DamageType,
    Defence,
    DiceExpr,
    EffectAmount,
    EffectCheck,
    EffectId,
    EffectStep,
    EffectTarget,
    EffectTargetId,
    EntityId,
    KnownStat,
    OverrideValue,
    PendingEffect,
    PlayerId,
    RolledAmount,
    StatKey,
    damage_taken,
};

use crate::{
    authz,
    content::{ReferenceSource, materialize_content},
    error::EngineError,
    rules::{self, DerivedDefence, RollHint, RulesContext},
    services,
    state::WorkingSet,
};

/// One roll that somebody gives for an effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectAnswer {
    /// The attack on one target, or its save.
    Check {
        /// The entry of the targets.
        target: EffectTargetId,
        /// The roll.
        roll: CheckRoll,
    },
    /// What the step deals or gives.
    Amounts {
        /// The entry of the targets; `None` for the amounts that everybody
        /// shares.
        target: Option<EffectTargetId>,
        /// The roll.
        roll: AmountRoll,
    },
}

/// How an attack or a save is rolled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckRoll {
    /// A person rolled it. Replaces an earlier number.
    Typed(D20Result),
    /// The engine rolls it, unless there is a number already.
    Engine {
        /// Advantage or disadvantage; `None` takes what the sheet gives.
        mode: Option<RollHint>,
        /// What is rolled on top of this roll alone, such as a d4 that somebody
        /// gives. What the sheet adds counts by itself.
        extra: Option<DiceExpr>,
    },
}

/// How amounts are rolled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AmountRoll {
    /// A person rolled them. Replaces earlier numbers.
    Typed(Vec<RolledAmount>),
    /// The engine rolls them, unless there are numbers already.
    Engine {
        /// What is rolled on top, such as a smite on this hit alone.
        extra: Vec<EffectAmount>,
    },
}

/// Whether a step reaches one target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The entry of the targets.
    pub target: EffectTargetId,
    /// Whether the attack hits or the save fails.
    pub landed: bool,
}

/// What one hit does to one creature. None of the numbers is negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HpResult {
    /// The creature.
    pub entity: EntityId,
    /// The hit points it loses.
    pub damage: i32,
    /// The hit points it gets back.
    pub healing: i32,
    /// The temporary hit points it gets.
    pub temp_hp: i32,
    /// The levels of exhaustion it gets.
    pub exhaustion: u8,
}

/// An effect that waits, as one viewer may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectView {
    /// The id of the step.
    pub id: EffectId,
    /// Who started it.
    pub by: PlayerId,
    /// The creature it comes from.
    pub entity: Option<EntityId>,
    /// Display name.
    pub name: String,
    /// Whether it is magical, silvered or adamantine, for the author and the DM.
    pub qualities: BTreeSet<AttackQuality>,
    /// The step that waits.
    pub step: EffectStep,
    /// The steps after it, for the author and the DM.
    pub further: Vec<EffectStep>,
    /// The amounts that can be rolled now, for the author and the DM.
    pub asks: Vec<AmountAsk>,
    /// The targets that the viewer may know of.
    pub targets: Vec<EffectTargetView>,
}

/// Amounts that somebody has to roll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmountAsk {
    /// The entry of the targets; `None` when everybody shares them.
    pub target: Option<EffectTargetId>,
    /// The dice. Those of a critical hit are doubled already.
    pub dice: Vec<EffectAmount>,
}

/// One target, as one viewer may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectTargetView {
    /// The entry of the targets.
    pub id: EffectTargetId,
    /// The creature.
    pub entity: EntityId,
    /// The name of the creature.
    pub name: String,
    /// The attack on it or its save; `None` when the step has no check.
    pub roll: Option<RollView>,
    /// Whether the rolls say that the step reaches it. Only for the DM.
    pub suggested: Option<bool>,
    /// What the DM said about that.
    pub landed: Option<bool>,
    /// What was rolled for it, before a save.
    pub amounts: Vec<RolledAmount>,
    /// What the creature has against the damage of the step, as far as its sheet
    /// says. Only for the DM.
    pub defences: Vec<DamageDefence>,
    /// What its sheet says about damage that the rules cannot judge, such as
    /// `"damage from spells"`. Only for the DM.
    pub remarks: Vec<String>,
    /// What the rules make of it, with the defences. Only for the DM, and `None`
    /// while a roll or a verdict is open.
    pub result: Option<HpResult>,
}

/// What a creature has against the damage of one type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageDefence {
    /// The damage type; `None` for damage without one.
    pub damage_type: Option<DamageType>,
    /// What counts; never empty.
    pub defences: BTreeSet<Defence>,
    /// Why, such as `"Damage resistances: fire (Ring of Warmth)"`.
    pub because: Vec<String>,
}

/// An attack or a save, as one viewer may know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollView {
    /// Somebody still has to roll it.
    Open,
    /// The roll.
    Rolled(D20Result),
    /// It is a matter of the DM or of another player.
    Secret,
}

/// Every effect that concerns `viewer`, oldest first.
pub(crate) fn views(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    viewer: PlayerId,
) -> Result<Vec<EffectView>, EngineError> {
    let sight = Sight::of(state, viewer)?;
    let mut views = Vec::new();
    for effect in &state.campaign().effects {
        let view = if sight.is_dm {
            Some(dm_view(state, reference, effect, &sight)?)
        } else if effect.by == viewer {
            Some(author_view(effect, &sight)?)
        } else {
            target_view(effect, &sight)?
        };
        views.extend(view);
    }
    Ok(views)
}

/// One effect as the DM `viewer` sees it; `None` when it is over.
pub(crate) fn dm_view_of(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    effect: EffectId,
    viewer: PlayerId,
) -> Result<Option<EffectView>, EngineError> {
    let mut waiting = state.campaign().effects.iter();
    let Some(effect) = waiting.find(|waiting| waiting.id == effect) else {
        return Ok(None);
    };
    dm_view(state, reference, effect, &Sight::of(state, viewer)?).map(Some)
}

/// Everything there is to know.
fn dm_view(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    effect: &PendingEffect,
    sight: &Sight<'_>,
) -> Result<EffectView, EngineError> {
    let attacks = matches!(effect.step.check, EffectCheck::Attack { .. });
    let looks = attacks || deals_damage(effect) || effect.step.exhaustion > 0;
    let mut sheets = BTreeMap::new();
    let mut targets = Vec::with_capacity(effect.targets.len());
    for target in &effect.targets {
        let Some(name) = sight.name(target.entity)? else {
            continue;
        };
        if looks && !sheets.contains_key(&target.entity) {
            let sheet = Toughness::of(state, reference, target.entity)?;
            sheets.insert(target.entity, sheet);
        }
        let sheet = sheets.get(&target.entity);
        let class = sheet.and_then(|sheet| sheet.armor_class);
        let defences = sheet.map_or_else(Vec::new, |sheet| sheet.against(effect, target));
        let mut result = result(effect, target, &defences);
        if let Some(result) = &mut result
            && sheet.is_some_and(Toughness::never_tires)
        {
            result.exhaustion = 0;
        }
        targets.push(EffectTargetView {
            id: target.id,
            entity: target.entity,
            name,
            roll: roll_view(&effect.step, target),
            suggested: suggested(&effect.step, target, class),
            landed: target.landed,
            amounts: amounts_for(effect, target).unwrap_or_default().to_vec(),
            result,
            defences,
            remarks: sheet.map_or_else(Vec::new, Toughness::remarks),
        });
    }
    Ok(EffectView {
        targets,
        ..shell(effect, asks(effect))
    })
}

/// What the person knows who started it: their own rolls, and whom they hit.
fn author_view(effect: &PendingEffect, sight: &Sight<'_>) -> Result<EffectView, EngineError> {
    let saves = matches!(effect.step.check, EffectCheck::Save { .. });
    let mut targets = Vec::with_capacity(effect.targets.len());
    for target in &effect.targets {
        let Some(name) = sight.name(target.entity)? else {
            continue;
        };
        let roll = if saves && !sight.writes(target.entity)? {
            Some(RollView::Secret)
        } else {
            roll_view(&effect.step, target)
        };
        targets.push(EffectTargetView {
            id: target.id,
            entity: target.entity,
            name,
            roll,
            suggested: None,
            landed: target.landed.filter(|_| !saves),
            amounts: amounts_for(effect, target).unwrap_or_default().to_vec(),
            defences: Vec::new(),
            remarks: Vec::new(),
            result: None,
        });
    }
    // An entry that is left out here is one that the DM rolls for.
    let known = |ask: &AmountAsk| {
        ask.target
            .is_none_or(|id| targets.iter().any(|target| target.id == id))
    };
    let asks = asks(effect).into_iter().filter(known).collect();
    Ok(EffectView {
        targets,
        ..shell(effect, asks)
    })
}

/// What somebody knows who has to save; `None` when it does not concern them.
fn target_view(
    effect: &PendingEffect,
    sight: &Sight<'_>,
) -> Result<Option<EffectView>, EngineError> {
    if !matches!(effect.step.check, EffectCheck::Save { .. }) {
        return Ok(None);
    }
    let mut targets = Vec::new();
    for target in &effect.targets {
        if !sight.writes(target.entity)? {
            continue;
        }
        let Some(name) = sight.name(target.entity)? else {
            continue;
        };
        targets.push(EffectTargetView {
            id: target.id,
            entity: target.entity,
            name,
            roll: roll_view(&effect.step, target),
            suggested: None,
            landed: None,
            amounts: Vec::new(),
            defences: Vec::new(),
            remarks: Vec::new(),
            result: None,
        });
    }
    if targets.is_empty() {
        return Ok(None);
    }
    let source = match effect.entity {
        Some(entity) => sight.name(entity)?.and(Some(entity)),
        None => None,
    };
    Ok(Some(EffectView {
        entity: source,
        qualities: BTreeSet::new(),
        step: EffectStep {
            check: effect.step.check,
            amounts: Vec::new(),
            exhaustion: 0,
            everybody: false,
        },
        further: Vec::new(),
        targets,
        ..shell(effect, Vec::new())
    }))
}

/// The view of an effect without its targets.
fn shell(effect: &PendingEffect, asks: Vec<AmountAsk>) -> EffectView {
    EffectView {
        id: effect.id,
        by: effect.by,
        entity: effect.entity,
        name: effect.name.clone(),
        qualities: effect.qualities.clone(),
        step: effect.step.clone(),
        further: effect.further.clone(),
        asks,
        targets: Vec::new(),
    }
}

/// The roll on `target`, for somebody who may see it.
fn roll_view(step: &EffectStep, target: &EffectTarget) -> Option<RollView> {
    match step.check {
        EffectCheck::None { .. } => None,
        EffectCheck::Attack { .. } | EffectCheck::Save { .. } => {
            Some(target.roll.map_or(RollView::Open, RollView::Rolled))
        }
    }
}

/// What the sheet of a target says about being hit.
#[derive(Default)]
struct Toughness {
    /// `None` when it is not a number.
    armor_class: Option<i32>,
    defences: Vec<DerivedDefence>,
}

impl Toughness {
    fn of(
        state: &dyn WorkingSet,
        reference: &dyn ReferenceSource,
        entity: EntityId,
    ) -> Result<Self, EngineError> {
        let Some(AnyEntity::Statblock(statblock)) = state.entity(entity)? else {
            return Ok(Self::default());
        };
        let content = materialize_content(&statblock, reference)?;
        let context = RulesContext {
            now: state.campaign().time_of(entity),
            content: &content,
        };
        let sheet = rules::derive(&statblock, &context);
        let value = sheet.values.get(&StatKey::Known(KnownStat::Ac));
        Ok(Self {
            armor_class: match value.and_then(|value| value.effective.as_ref()) {
                Some(OverrideValue::Int(class)) => Some(*class),
                Some(OverrideValue::Bool(_) | OverrideValue::Text(_)) | None => None,
            },
            defences: sheet.defences,
        })
    }

    /// What counts against the damage types of the step and of what was rolled
    /// for `target`.
    fn against(&self, effect: &PendingEffect, target: &EffectTarget) -> Vec<DamageDefence> {
        let step = effect.step.amounts.iter();
        let step = step.map(|amount| (amount.kind, amount.damage_type));
        let rolled = amounts_for(effect, target).unwrap_or_default().iter();
        let rolled = rolled.map(|amount| (amount.kind, amount.damage_type));
        let types: BTreeSet<_> = step
            .chain(rolled)
            .filter(|(kind, _)| *kind == AmountKind::Damage)
            .map(|(_, damage_type)| damage_type)
            .collect();
        let found = types.into_iter().map(|damage_type| {
            let lines = self.defences.iter().filter_map(|line| {
                let defence = line.against(damage_type, &effect.qualities)?;
                Some((defence, said(line)))
            });
            let (defences, because): (Vec<_>, Vec<_>) = lines.unzip();
            DamageDefence {
                damage_type,
                defences: defences.into_iter().collect(),
                because,
            }
        });
        found.filter(|found| !found.defences.is_empty()).collect()
    }

    /// Whether it is immune to exhaustion.
    fn never_tires(&self) -> bool {
        self.defences
            .iter()
            .any(|line| line.wards_off("exhaustion"))
    }

    fn remarks(&self) -> Vec<String> {
        let unread = self.defences.iter().flat_map(|line| {
            let texts = line.unread().into_iter();
            texts.map(|text| format!("{}: {text}", line.kind.label()))
        });
        unread.collect()
    }
}

/// A line about defences for people, such as `"Damage resistances: fire (Ring of
/// Warmth)"`.
fn said(line: &DerivedDefence) -> String {
    let source = line.label.as_ref();
    let source = source.map_or_else(String::new, |label| format!(" ({label})"));
    format!("{}: {}{source}", line.kind.label(), line.text)
}

/// Whether the step, or what was rolled for it, takes hit points.
fn deals_damage(effect: &PendingEffect) -> bool {
    let planned = effect.step.amounts.iter().map(|amount| amount.kind);
    let rolled = effect.shared.iter().flatten().map(|amount| amount.kind);
    let mut kinds = planned.chain(rolled);
    kinds.any(|kind| kind == AmountKind::Damage)
}

/// Whether all targets share the amounts of a step.
pub(crate) fn shares_amounts(check: EffectCheck) -> bool {
    match check {
        EffectCheck::None { each } => !each,
        EffectCheck::Attack { .. } => false,
        EffectCheck::Save { .. } => true,
    }
}

/// Whether the rolls say that the step reaches `target`. `None` while the roll
/// is open, or when nobody knows the armor class.
fn suggested(step: &EffectStep, target: &EffectTarget, armor_class: Option<i32>) -> Option<bool> {
    match step.check {
        EffectCheck::None { .. } => Some(true),
        EffectCheck::Attack { .. } => {
            let roll = target.roll?;
            match roll.natural {
                Some(20) => Some(true),
                Some(1) => Some(false),
                Some(_) | None => armor_class.map(|class| roll.total >= class),
            }
        }
        EffectCheck::Save { dc, .. } => target.roll.map(|roll| roll.total < dc),
    }
}

/// Whether the step reaches `target`, as far as that is decided: an attack needs
/// the word of the DM, a save speaks for itself.
pub(crate) fn landed(step: &EffectStep, target: &EffectTarget) -> Option<bool> {
    target.landed.or_else(|| match step.check {
        EffectCheck::Attack { .. } => None,
        EffectCheck::None { .. } | EffectCheck::Save { .. } => suggested(step, target, None),
    })
}

/// The amounts that were rolled for `target`; `None` while they are open.
fn amounts_for<'a>(
    effect: &'a PendingEffect,
    target: &'a EffectTarget,
) -> Option<&'a [RolledAmount]> {
    let rolled = if shares_amounts(effect.step.check) {
        &effect.shared
    } else {
        &target.amounts
    };
    match rolled {
        Some(rolled) => Some(rolled),
        None => effect.step.amounts.is_empty().then_some(&[]),
    }
}

/// What the step does to `target` with these defences; `None` while a roll or a
/// verdict is open.
fn result(
    effect: &PendingEffect,
    target: &EffectTarget,
    defences: &[DamageDefence],
) -> Option<HpResult> {
    let mut result = HpResult {
        entity: target.entity,
        damage: 0,
        healing: 0,
        temp_hp: 0,
        exhaustion: 0,
    };
    let landed = landed(&effect.step, target)?;
    let half = matches!(effect.step.check, EffectCheck::Save { half: true, .. });
    if !landed && !half {
        return Some(result);
    }
    let mut damage: BTreeMap<Option<DamageType>, i32> = BTreeMap::new();
    for amount in amounts_for(effect, target)? {
        let sum = match amount.kind {
            AmountKind::Damage => damage.entry(amount.damage_type).or_default(),
            AmountKind::Healing => &mut result.healing,
            AmountKind::TempHp => &mut result.temp_hp,
        };
        *sum = sum.saturating_add(amount.total);
    }
    let parts = damage.into_iter().map(|(damage_type, total)| {
        let mut known = defences.iter();
        let known = known.find(|defence| defence.damage_type == damage_type);
        (total, known.map(|known| &known.defences))
    });
    result.damage = damage_taken(parts, !landed);
    if landed {
        result.exhaustion = effect.step.exhaustion;
    } else {
        result.healing = 0;
        result.temp_hp = 0;
    }
    Some(result)
}

/// The amounts that can be rolled now.
pub(crate) fn asks(effect: &PendingEffect) -> Vec<AmountAsk> {
    let step = &effect.step;
    if step.amounts.is_empty() {
        return Vec::new();
    }
    if shares_amounts(step.check) {
        let open = effect.shared.is_none().then(|| AmountAsk {
            target: None,
            dice: step.amounts.clone(),
        });
        return open.into_iter().collect();
    }
    let open =
        |target: &&EffectTarget| target.amounts.is_none() && landed(step, target) == Some(true);
    let ask = |target: &EffectTarget| AmountAsk {
        target: Some(target.id),
        dice: dice_for(step, target),
    };
    effect.targets.iter().filter(open).map(ask).collect()
}

/// The dice of a step for one entry: a critical hit rolls those of its damage
/// twice.
fn dice_for(step: &EffectStep, target: &EffectTarget) -> Vec<EffectAmount> {
    let critical = is_critical(step, target);
    let mut dice = step.amounts.clone();
    if critical {
        dice.iter_mut().for_each(double);
    }
    dice
}

/// Whether the attack on `target` is a critical hit.
pub(crate) fn is_critical(step: &EffectStep, target: &EffectTarget) -> bool {
    matches!(step.check, EffectCheck::Attack { .. })
        && target.roll.and_then(|roll| roll.natural) == Some(20)
}

/// Doubles the dice of damage.
pub(crate) fn double(amount: &mut EffectAmount) {
    if amount.kind == AmountKind::Damage {
        amount.dice = amount.dice.critical();
    }
}

/// The key under which the feed names an amount, such as `damage.fire`.
pub(crate) fn amount_key(kind: AmountKind, damage_type: Option<DamageType>) -> StatKey {
    let key = match kind {
        AmountKind::Damage => {
            let kind = damage_type.map_or("roll", DamageType::as_str);
            format!("damage.{kind}")
        }
        AmountKind::Healing => "healing".to_owned(),
        AmountKind::TempHp => "temp_hp".to_owned(),
    };
    StatKey::parse(&key).expect("the key is made of lowercase words")
}

/// What one viewer can see: the rows of their battle and what they may read.
pub(crate) struct Sight<'a> {
    state: &'a dyn WorkingSet,
    viewer: PlayerId,
    is_dm: bool,
    rows: BTreeMap<EntityId, String>,
}

impl<'a> Sight<'a> {
    /// Looks at the campaign as `viewer`; a non-member is unauthorized.
    pub(crate) fn of(state: &'a dyn WorkingSet, viewer: PlayerId) -> Result<Self, EngineError> {
        let battle = services::campaign_view(state, viewer)?.initiative;
        let rows = battle.entries.into_iter();
        Ok(Self {
            state,
            viewer,
            is_dm: authz::dm(state.campaign(), viewer),
            rows: rows.map(|row| (row.entity, row.name)).collect(),
        })
    }

    /// The name of a creature; `None` when the viewer cannot see it, or when it
    /// does not exist.
    pub(crate) fn name(&self, entity: EntityId) -> Result<Option<String>, EngineError> {
        let Some(document) = self.state.entity(entity)? else {
            return Ok(None);
        };
        let campaign = self.state.campaign();
        if authz::can_read(campaign, &document, self.viewer) {
            let name = authz::view_of(campaign, &document, self.viewer).name;
            let row = self.rows.get(&entity).cloned();
            return Ok(Some(name.or(row).unwrap_or_else(|| "Somebody".to_owned())));
        }
        Ok(self.rows.get(&entity).cloned())
    }

    /// Whether the viewer may change a creature, and so rolls for it.
    pub(crate) fn writes(&self, entity: EntityId) -> Result<bool, EngineError> {
        let document = self.state.entity(entity)?;
        let campaign = self.state.campaign();
        Ok(document.is_some_and(|document| authz::can_write(campaign, &document, self.viewer)))
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::literal::dice_pool,
        types::{Ability, AttackKind, Audience},
    };

    use super::*;

    const ATTACK: EffectCheck = EffectCheck::Attack {
        kind: AttackKind::Melee,
        bonus: 5,
        ammunition: None,
    };

    fn save(half: bool) -> EffectCheck {
        EffectCheck::Save {
            ability: Ability::Wisdom,
            dc: 13,
            half,
        }
    }

    fn rolled(kind: AmountKind, total: i32) -> RolledAmount {
        RolledAmount {
            kind,
            damage_type: None,
            total,
        }
    }

    /// An effect with 2d6 damage and one target, which rolled `roll`.
    fn waiting(check: EffectCheck, roll: Option<(i32, Option<i32>)>) -> PendingEffect {
        let damage = EffectAmount {
            kind: AmountKind::Damage,
            damage_type: None,
            dice: dice_pool(2, 6),
        };
        PendingEffect {
            id: EffectId::new(),
            by: PlayerId::new(),
            entity: None,
            name: "A test".to_owned(),
            qualities: BTreeSet::new(),
            audience: Audience::Public,
            step: EffectStep {
                check,
                amounts: vec![damage],
                exhaustion: 0,
                everybody: false,
            },
            further: Vec::new(),
            shared: None,
            targets: vec![EffectTarget {
                id: EffectTargetId::new(),
                entity: EntityId::new(),
                roll: roll.map(|(total, natural)| D20Result { total, natural }),
                landed: None,
                amounts: None,
            }],
        }
    }

    #[test]
    fn a_roll_is_compared_with_its_number() {
        let attack = |total, natural| {
            let effect = waiting(ATTACK, Some((total, natural)));
            suggested(&effect.step, &effect.targets[0], Some(15))
        };
        assert_eq!(attack(15, None), Some(true), "a tie hits");
        assert_eq!(attack(14, Some(9)), Some(false));
        assert_eq!(attack(9, Some(20)), Some(true));
        assert_eq!(attack(30, Some(1)), Some(false));

        let save = |total| {
            let effect = waiting(save(true), Some((total, None)));
            suggested(&effect.step, &effect.targets[0], None)
        };
        assert_eq!(save(12), Some(true));
        assert_eq!(save(13), Some(false), "a tie saves");

        let open = waiting(ATTACK, None);
        assert_eq!(suggested(&open.step, &open.targets[0], Some(15)), None);
        let unknown = waiting(ATTACK, Some((15, Some(10))));
        assert_eq!(suggested(&unknown.step, &unknown.targets[0], None), None);
    }

    #[test]
    fn half_is_rounded_down_over_all_the_damage_and_gives_nothing_else() {
        // Arrange
        let mut effect = waiting(save(true), Some((13, None)));
        effect.shared = Some(vec![
            rolled(AmountKind::Damage, 7),
            rolled(AmountKind::Damage, 6),
            rolled(AmountKind::Healing, 4),
            rolled(AmountKind::TempHp, 5),
        ]);
        let of = |effect: &PendingEffect| {
            let result = result(effect, &effect.targets[0], &[]).expect("nothing is open");
            (result.damage, result.healing, result.temp_hp)
        };

        // Act and assert
        assert_eq!(of(&effect), (6, 0, 0));
        effect.targets[0].landed = Some(true);
        assert_eq!(of(&effect), (13, 4, 5), "the verdict beats the roll");
        effect.targets[0].landed = Some(false);
        effect.step.check = save(false);
        assert_eq!(of(&effect), (0, 0, 0));
    }

    #[test]
    fn an_attack_waits_for_the_verdict_and_then_for_its_damage() {
        // Arrange
        let mut effect = waiting(ATTACK, Some((25, Some(20))));
        assert!(asks(&effect).is_empty());
        assert_eq!(result(&effect, &effect.targets[0], &[]), None);

        // Act
        effect.targets[0].landed = Some(true);

        // Assert
        let asked = asks(&effect);
        assert_eq!(asked[0].target, Some(effect.targets[0].id));
        assert_eq!(asked[0].dice[0].dice, dice_pool(4, 6));
        assert_eq!(result(&effect, &effect.targets[0], &[]), None);
        effect.targets[0].amounts = Some(vec![rolled(AmountKind::Damage, 14)]);
        assert!(asks(&effect).is_empty());
        let result = result(&effect, &effect.targets[0], &[]).expect("all is known");
        assert_eq!(result.damage, 14);
    }

    #[test]
    fn a_step_without_amounts_asks_for_none_and_does_nothing() {
        let mut effect = waiting(save(false), Some((3, None)));
        effect.step.amounts.clear();

        assert!(asks(&effect).is_empty());
        let result = result(&effect, &effect.targets[0], &[]).expect("the save is known");
        assert_eq!(result.damage, 0);
    }

    #[test]
    fn a_critical_hit_doubles_damage_and_no_healing() {
        let mut amount = EffectAmount {
            kind: AmountKind::Healing,
            damage_type: None,
            dice: dice_pool(1, 8),
        };
        double(&mut amount);
        assert_eq!(amount.dice, dice_pool(1, 8));

        amount.kind = AmountKind::Damage;
        double(&mut amount);
        assert_eq!(amount.dice, dice_pool(2, 8));
    }

    #[test]
    fn the_feed_names_every_amount() {
        let key = |kind, damage_type| amount_key(kind, damage_type).to_string();
        assert_eq!(
            key(AmountKind::Damage, Some(DamageType::Fire)),
            "damage.fire"
        );
        assert_eq!(key(AmountKind::Damage, None), "damage.roll");
        assert_eq!(key(AmountKind::Healing, None), "healing");
        assert_eq!(key(AmountKind::TempHp, None), "temp_hp");
    }
}
