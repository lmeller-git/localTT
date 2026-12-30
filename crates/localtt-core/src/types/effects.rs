//! Effects on targets: spells, attacks, marches and the like that wait for rolls or for
//! the DM.
//!
//! Targets are a list of creatures. Who is in reach is decided by whoever fills
//! the list in; no place and no shape is stored.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::types::{
    Ability,
    AttackKind,
    AttackQuality,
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
    /// What it is, for creatures that resist only some attacks.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub qualities: BTreeSet<AttackQuality>,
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
    /// The levels of exhaustion for whoever it reaches.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exhaustion: u8,
    /// Whether it follows for those too that the step before it did not reach,
    /// like the next hour of a march.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub everybody: bool,
}

impl EffectStep {
    /// A step that changes hit points, for those that the one before reached.
    #[must_use]
    #[inline]
    pub const fn new(check: EffectCheck, amounts: Vec<EffectAmount>) -> Self {
        Self {
            check,
            amounts,
            exhaustion: 0,
            everybody: false,
        }
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
const fn is_zero(levels: &u8) -> bool {
    *levels == 0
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
    /// What it is, for creatures that resist only some attacks.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub qualities: BTreeSet<AttackQuality>,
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{builders::literal::dice_pool, types::Uuid};

    fn storm() -> PendingEffect {
        let id = Uuid::from_u128;
        PendingEffect {
            id: EffectId::from_uuid(id(1)),
            by: PlayerId::from_uuid(id(2)),
            entity: None,
            name: "Ice Knife".to_owned(),
            qualities: BTreeSet::new(),
            audience: Audience::Public,
            step: EffectStep {
                check: EffectCheck::Attack {
                    kind: AttackKind::Spell,
                    bonus: 5,
                    ammunition: None,
                },
                amounts: vec![EffectAmount {
                    kind: AmountKind::Damage,
                    damage_type: Some(DamageType::Piercing),
                    dice: dice_pool(1, 10),
                }],
                exhaustion: 0,
                everybody: false,
            },
            further: vec![EffectStep {
                check: EffectCheck::Save {
                    ability: Ability::Dexterity,
                    dc: 13,
                    half: false,
                },
                amounts: Vec::new(),
                exhaustion: 0,
                everybody: false,
            }],
            shared: None,
            targets: vec![EffectTarget {
                id: EffectTargetId::from_uuid(id(3)),
                entity: EntityId::from_uuid(id(4)),
                roll: Some(D20Result {
                    total: 17,
                    natural: Some(12),
                }),
                landed: Some(true),
                amounts: Some(vec![RolledAmount {
                    kind: AmountKind::TempHp,
                    damage_type: None,
                    total: 3,
                }]),
            }],
        }
    }

    #[test]
    fn a_waiting_effect_round_trips() {
        let effect = storm();

        let written = serde_json::to_value(&effect).expect("it serializes");
        let read: PendingEffect = serde_json::from_value(written.clone()).expect("it parses");

        assert_eq!(read, effect);
        assert_eq!(
            written["step"]["check"],
            json!({"type": "attack", "kind": "spell", "bonus": 5})
        );
        assert_eq!(written["further"][0]["check"]["type"], "save");
        assert_eq!(written["targets"][0]["amounts"][0]["kind"], "temp_hp");
    }

    #[test]
    fn what_is_open_is_not_written() {
        let mut effect = storm();
        effect.further.clear();
        effect.targets[0].roll = None;
        effect.targets[0].landed = None;
        effect.targets[0].amounts = None;

        let written = serde_json::to_value(&effect).expect("it serializes");

        assert_eq!(written.get("shared"), None);
        assert_eq!(written.get("further"), None);
        let Value::Object(target) = &written["targets"][0] else {
            panic!("a target is an object");
        };
        assert_eq!(target.len(), 2, "{target:?}");
        let read: PendingEffect = serde_json::from_value(written).expect("it parses");
        assert_eq!(read, effect);
    }
}
