//! Effects on targets: the rolls people give, and what each of them sees
//! (`docs/engine.md`).

use std::collections::BTreeSet;

use localtt_core::types::{
    AttackQuality,
    D20Result,
    DamageType,
    Defence,
    DiceExpr,
    EffectAmount,
    EffectId,
    EffectStep,
    EffectTargetId,
    EntityId,
    PlayerId,
    RolledAmount,
};
use serde::{Deserialize, Serialize};

use crate::RollHintDto;

/// One roll that somebody gives for an effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectAnswerDto {
    /// The attack on one target, or its save.
    Check {
        /// The entry of the targets.
        target: EffectTargetId,
        /// The roll.
        roll: CheckRollDto,
    },
    /// What the step deals or gives.
    Amounts {
        /// The entry of the targets; absent for the amounts that everybody
        /// shares.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<EffectTargetId>,
        /// The roll.
        roll: AmountRollDto,
    },
}

/// How an attack or a save is rolled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum CheckRollDto {
    /// A person rolled it. Replaces an earlier number.
    Person(D20Result),
    /// The engine rolls it, unless there is a number already.
    Engine {
        /// Advantage or disadvantage; absent for what the sheet gives.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<RollHintDto>,
        /// What is rolled on top of this roll alone, such as a d4.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        extra: Option<DiceExpr>,
    },
}

/// How amounts are rolled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum AmountRollDto {
    /// A person rolled them. Replaces earlier numbers.
    Person {
        /// The totals.
        amounts: Vec<RolledAmount>,
    },
    /// The engine rolls them, unless there are numbers already.
    Engine {
        /// What is rolled on top, such as a smite on this hit alone.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        extra: Vec<EffectAmount>,
    },
}

/// Whether a step reaches one target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictDto {
    /// The entry of the targets.
    pub target: EffectTargetId,
    /// Whether the attack hits or the save fails.
    pub landed: bool,
}

/// What one hit does to one creature. None of the numbers may be negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HpResultDto {
    /// The creature.
    pub entity: EntityId,
    /// The hit points it loses.
    #[serde(default)]
    pub damage: i32,
    /// The hit points it gets back.
    #[serde(default)]
    pub healing: i32,
    /// The temporary hit points it gets.
    #[serde(default)]
    pub temp_hp: i32,
    /// The levels of exhaustion it gets.
    #[serde(default)]
    pub exhaustion: u8,
}

/// An effect that waits, as one viewer may know it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectViewDto {
    /// The id of the step.
    pub id: EffectId,
    /// Who started it.
    pub by: PlayerId,
    /// The creature it comes from, if there is one that the viewer may know of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<EntityId>,
    /// Display name.
    pub name: String,
    /// Whether it is magical, silvered or adamantine, for the author and the DM.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub qualities: BTreeSet<AttackQuality>,
    /// The step that waits.
    pub step: EffectStep,
    /// The steps after it, for the author and the DM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub further: Vec<EffectStep>,
    /// The amounts that can be rolled now, for the author and the DM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<AmountAskDto>,
    /// The targets that the viewer may know of.
    pub targets: Vec<EffectTargetViewDto>,
}

/// Amounts that somebody has to roll.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmountAskDto {
    /// The entry of the targets; absent when everybody shares them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<EffectTargetId>,
    /// The dice. Those of a critical hit are doubled already.
    pub dice: Vec<EffectAmount>,
}

/// One target, as one viewer may know it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectTargetViewDto {
    /// The entry of the targets.
    pub id: EffectTargetId,
    /// The creature.
    pub entity: EntityId,
    /// The name of the creature.
    pub name: String,
    /// The attack on it or its save; absent when the step has no check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<RollViewDto>,
    /// Whether the rolls say that the step reaches it. Only for the DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested: Option<bool>,
    /// What the DM said about that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<bool>,
    /// What was rolled for it, before a save.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amounts: Vec<RolledAmount>,
    /// What the creature has against the damage of the step, as far as its sheet
    /// says. Only for the DM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defences: Vec<DamageDefenceDto>,
    /// What its sheet says about damage that the rules cannot judge. Only for
    /// the DM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remarks: Vec<String>,
    /// What the rules make of it, with the defences. Only for the DM, and absent
    /// while a roll or a verdict is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<HpResultDto>,
}

/// What a creature has against the damage of one type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageDefenceDto {
    /// The damage type; absent for damage without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_type: Option<DamageType>,
    /// What counts.
    pub defences: BTreeSet<Defence>,
    /// Why, such as `"Damage resistances: fire (Ring of Warmth)"`.
    pub because: Vec<String>,
}

/// An attack or a save, as one viewer may know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RollViewDto {
    /// Somebody still has to roll it.
    Open,
    /// The roll.
    Rolled(D20Result),
    /// It is a matter of the DM or of another player.
    Secret,
}
