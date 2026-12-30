//! Effects on targets: spells, attacks and the like that wait for rolls or for
//! the DM.
//!
//! Targets are a list of creatures. Who is in reach is decided by whoever fills
//! the list in; no place and no shape is stored.

use serde::{Deserialize, Serialize};

use crate::types::{
    Ability,
    AttackKind,
    Audience,
    DamageType,
    DiceExpr,
    EffectId,
    EffectTargetId,
    EntityId,
    InventoryEntryId,
    PlayerId,
};

/// What hits somebody, such as a fireball or a bite.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effect {
    /// Display name.
    pub name: String,
    /// One after the other. A bite with poison has two: the attack, then the
    /// save.
    pub steps: Vec<EffectStep>,
}

/// One part of an effect: a check, and what happens to those it reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectStep {
    /// What decides whether it reaches a target.
    pub check: EffectCheck,
    /// What there is to roll. All of them apply together, such as bludgeoning
    /// and cold damage of the same storm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amounts: Vec<EffectAmount>,
}

/// What decides whether a step reaches a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectCheck {
    /// It just happens.
    None {
        /// Whether every entry of the targets has amounts of its own, like
        /// darts, and not the same ones.
        each: bool,
    },
    /// One attack and its own amounts for every entry of the targets.
    Attack {
        /// How the attack is made.
        kind: AttackKind,
        /// The bonus to hit.
        bonus: i32,
        /// The inventory line that every attack takes one from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ammunition: Option<InventoryEntryId>,
    },
    /// The same amounts for everybody, and a save for each target.
    Save {
        /// The ability that saves.
        ability: Ability,
        /// The number to reach.
        dc: i32,
        /// Whether half the damage is left after a save.
        half: bool,
    },
}

/// One amount that a step deals or gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectAmount {
    /// What it is.
    pub kind: AmountKind,
    /// The damage type, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_type: Option<DamageType>,
    /// The dice.
    pub dice: DiceExpr,
}

/// What an amount does to hit points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmountKind {
    /// Takes them away.
    Damage,
    /// Gives them back.
    Healing,
    /// Gives temporary ones.
    TempHp,
}

/// One step of an effect that waits for rolls or for the DM.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingEffect {
    /// The id of this step. A later step of the same effect has another one.
    pub id: EffectId,
    /// Who started the effect.
    pub by: PlayerId,
    /// The creature it comes from; `None` for a trap and the like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<EntityId>,
    /// Display name.
    pub name: String,
    /// Who sees the rolls that the engine makes for it.
    pub audience: Audience,
    /// The step that waits.
    pub step: EffectStep,
    /// The steps after it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub further: Vec<EffectStep>,
    /// The amounts that everybody shares, once they are rolled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Vec<RolledAmount>>,
    /// Whom it is aimed at. A creature can be in it more than once.
    pub targets: Vec<EffectTarget>,
}

/// One entry of the targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectTarget {
    /// Element id.
    pub id: EffectTargetId,
    /// The creature.
    pub entity: EntityId,
    /// The attack on it, or its save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<D20Result>,
    /// Whether the step reaches it, once the DM said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<bool>,
    /// The amounts of this entry alone, once they are rolled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amounts: Option<Vec<RolledAmount>>,
}

/// The result of an attack or a save.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct D20Result {
    /// The total.
    pub total: i32,
    /// The number on the die; `None` when only the total is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natural: Option<i32>,
}

/// An amount with its dice rolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolledAmount {
    /// What it is.
    pub kind: AmountKind,
    /// The damage type, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_type: Option<DamageType>,
    /// The total.
    pub total: i32,
}
