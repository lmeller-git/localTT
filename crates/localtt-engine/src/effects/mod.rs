//! Effects on targets: the rolls that are owed, and what they come to
//! (RFC-0007).
//!
//! The commands that change an effect are in [`crate::commands`]; the views come
//! from [`crate::services::effects`]. Both share the arithmetic here, so the DM
//! cannot be shown something else than the rules say.

use localtt_core::types::{
    Campaign,
    D20Result,
    EffectAmount,
    EffectId,
    EffectStep,
    EffectTarget,
    EffectTargetId,
    EntityId,
    PendingEffect,
    PlayerId,
    RolledAmount,
};

use crate::{content::ReferenceSource, error::EngineError, rules::RollHint, state::WorkingSet};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckRoll {
    /// A person rolled it. Replaces an earlier number.
    Typed(D20Result),
    /// The engine rolls it, unless there is a number already.
    Engine {
        /// Advantage or disadvantage; `None` takes what the sheet gives.
        mode: Option<RollHint>,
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
    /// What the rules make of it. Only for the DM, and `None` while a roll or a
    /// verdict is open.
    pub result: Option<HpResult>,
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
    _state: &dyn WorkingSet,
    _reference: &dyn ReferenceSource,
    _viewer: PlayerId,
) -> Result<Vec<EffectView>, EngineError> {
    todo!()
}

/// Whether the rolls say that the step reaches `target`, whose armor class is
/// `armor_class`. `None` while the roll is open.
fn suggested(_step: &EffectStep, _target: &EffectTarget, _armor_class: i32) -> Option<bool> {
    todo!()
}

/// What the step does to `target`; `None` while a roll or a verdict is open.
fn result(_effect: &PendingEffect, _target: &EffectTarget, _armor_class: i32) -> Option<HpResult> {
    todo!()
}

/// The amounts that can be rolled now.
pub(crate) fn asks(_effect: &PendingEffect) -> Vec<AmountAsk> {
    todo!()
}

/// Whether `viewer` knows that `entity` exists: from a row of their battle, or
/// because they can read it.
pub(crate) fn knows(
    _state: &dyn WorkingSet,
    _campaign: &Campaign,
    _entity: EntityId,
    _viewer: PlayerId,
) -> Result<bool, EngineError> {
    todo!()
}
