//! What the reference says about a spell.

use localtt_core::types::{Ability, DamageType, DiceExpr};
use serde::{Deserialize, Serialize};

/// The spell payload.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellData {
    /// Spell level; 0 for cantrips.
    pub level: u8,
    /// School of magic, e.g. `"Evocation"`.
    pub school: String,
    /// Whether the spell requires concentration.
    pub concentration: bool,
    /// Whether the spell can be cast as a ritual.
    pub ritual: bool,
    /// The names of the classes that have it on their spell list. A class that
    /// gets it only through a subclass is not among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// What casting it takes; `None` when the source does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<SpellComponents>,
    /// How long casting takes, such as `1 action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub casting_time: Option<String>,
    /// How far it reaches, such as `150 feet`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// How long it lasts, without the word for concentration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    /// What a higher slot changes, as the source says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub higher_levels: Option<String>,
    /// What there is to roll; `None` when that is nothing or nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<SpellEffect>,
}

/// What a spell makes the table roll.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellEffect {
    /// The spell attack it takes to hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack: Option<SpellAttack>,
    /// The saves against it, in the order of the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saves: Vec<Ability>,
    /// Whether half the damage is left after a save.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub half_on_save: bool,
    /// The damage, healing and the like, in the order of the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rolls: Vec<SpellRoll>,
}

/// How a spell attack is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpellAttack {
    /// Within reach.
    Melee,
    /// From afar.
    Ranged,
}

/// One amount that a spell deals or gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellRoll {
    /// What it is.
    pub kind: SpellRollKind,
    /// The damage types. Several are a choice; empty when the text names none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<DamageType>,
    /// The dice at the spell's own level.
    pub dice: DiceExpr,
    /// Whether the spellcasting ability modifier is added.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub add_ability: bool,
    /// How many of them there are, such as three darts.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub count: u8,
    /// What a higher level adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth: Option<SpellGrowth>,
}

impl SpellRoll {
    /// What is rolled `steps` steps above the level of the spell, and how many
    /// times. `modifier` is that of the spellcasting ability.
    #[must_use]
    #[inline]
    pub fn after(&self, steps: u8, modifier: i32) -> (DiceExpr, u8) {
        let mut dice = self.dice.clone();
        let mut count = self.count;
        if let Some(growth) = &self.growth {
            count = count.saturating_add(growth.count.saturating_mul(steps));
            if let Some(more) = &growth.dice {
                dice = (0..steps).fold(dice, |dice, _| plus(dice, more));
            }
        }
        if self.add_ability && modifier != 0 {
            dice = plus(dice, &DiceExpr::Const { value: modifier });
        }
        (dice, count)
    }
}

impl SpellGrowth {
    /// How many steps a slot of `slot` is above a spell of `level`.
    #[must_use]
    #[inline]
    pub fn steps(&self, level: u8, slot: u8) -> u8 {
        slot.saturating_sub(level) / self.every.max(1)
    }
}

/// How many steps a cantrip has grown at a character level.
#[must_use]
#[inline]
pub fn cantrip_steps(character_level: i32) -> u8 {
    [5, 11, 17]
        .into_iter()
        .map(|level| u8::from(character_level >= level))
        .sum()
}

/// Adds dice or a number: `8d6` and `1d6` make `9d6`, `1d4+1` and `1` make `1d4+2`.
fn plus(dice: DiceExpr, more: &DiceExpr) -> DiceExpr {
    match (dice, more) {
        (DiceExpr::Const { value }, DiceExpr::Const { value: more }) => DiceExpr::Const {
            value: value.saturating_add(*more),
        },
        (
            DiceExpr::Roll {
                count,
                sides,
                keep: None,
            },
            DiceExpr::Roll {
                count: more,
                sides: same,
                keep: None,
            },
        ) if sides == *same => DiceExpr::Roll {
            count: count.saturating_add(*more),
            sides,
            keep: None,
        },
        (DiceExpr::Add { lhs, rhs }, more) if matches!(*rhs, DiceExpr::Const { .. }) => {
            if matches!(more, DiceExpr::Const { .. }) {
                DiceExpr::Add {
                    lhs,
                    rhs: Box::new(plus(*rhs, more)),
                }
            } else {
                DiceExpr::Add {
                    lhs: Box::new(plus(*lhs, more)),
                    rhs,
                }
            }
        }
        (dice, more) => DiceExpr::Add {
            lhs: Box::new(dice),
            rhs: Box::new(more.clone()),
        },
    }
}

/// What an amount of a spell is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpellRollKind {
    /// Damage.
    Damage,
    /// Hit points that come back.
    Healing,
    /// Temporary hit points.
    TempHp,
    /// How many hit points of creatures the spell affects.
    Affected,
}

/// What each step above the level of a spell adds: every so many slot levels, or
/// for a cantrip the character levels 5, 11 and 17.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellGrowth {
    /// More dice, or a fixed amount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dice: Option<DiceExpr>,
    /// More of them, such as one more dart.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub count: u8,
    /// How many slot levels one step is; a cantrip ignores it.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub every: u8,
}

const fn one() -> u8 {
    1
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls the skip test with a reference"
)]
const fn is_one(value: &u8) -> bool {
    *value == 1
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls the skip test with a reference"
)]
const fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// What a caster needs for a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellComponents {
    /// Whether it is spoken (V).
    pub verbal: bool,
    /// Whether it takes gestures (S).
    pub somatic: bool,
    /// The material (M).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<SpellMaterial>,
}

/// The material component of a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellMaterial {
    /// What the source says, such as `a bit of fleece`; empty if it says nothing.
    pub text: String,
    /// The first price in the text, in gold pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_gp: Option<u32>,
    /// Whether the spell uses it up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub consumed: bool,
}

impl SpellMaterial {
    /// Whether the caster needs the thing itself. A component pouch or a focus
    /// stands in for everything without a price that is not used up.
    #[must_use]
    #[inline]
    pub const fn needs_item(&self) -> bool {
        self.price_gp.is_some() || self.consumed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dice(count: i32, sides: i32) -> DiceExpr {
        DiceExpr::Roll {
            count,
            sides,
            keep: None,
        }
    }

    fn with(dice: DiceExpr, value: i32) -> DiceExpr {
        DiceExpr::Add {
            lhs: Box::new(dice),
            rhs: Box::new(DiceExpr::Const { value }),
        }
    }

    fn roll(dice: DiceExpr, more: Option<DiceExpr>, darts: u8) -> SpellRoll {
        SpellRoll {
            kind: SpellRollKind::Damage,
            types: Vec::new(),
            dice,
            add_ability: false,
            count: 1,
            growth: Some(SpellGrowth {
                dice: more,
                count: darts,
                every: 1,
            }),
        }
    }

    #[test]
    fn every_step_adds_to_what_is_like_it() {
        let six = |count| dice(count, 6);
        let five = DiceExpr::Const { value: 5 };
        for (base, more, expected) in [
            (six(8), six(1), six(10)),
            (with(six(10), 40), six(3), with(six(16), 40)),
            (with(dice(1, 4), 4), five.clone(), with(dice(1, 4), 14)),
            (
                DiceExpr::Const { value: 70 },
                five,
                DiceExpr::Const { value: 80 },
            ),
            (
                six(1),
                dice(1, 8),
                DiceExpr::Add {
                    lhs: Box::new(DiceExpr::Add {
                        lhs: Box::new(six(1)),
                        rhs: Box::new(dice(1, 8)),
                    }),
                    rhs: Box::new(dice(1, 8)),
                },
            ),
        ] {
            assert_eq!(roll(base, Some(more), 0).after(2, 3), (expected, 1));
        }
        assert_eq!(roll(six(2), None, 1).after(2, 3), (six(2), 3));
    }

    #[test]
    fn the_ability_modifier_is_added_once() {
        let mut healing = roll(dice(1, 8), Some(dice(1, 8)), 0);
        healing.add_ability = true;

        assert_eq!(healing.after(1, 3).0, with(dice(2, 8), 3));
        assert_eq!(healing.after(1, 0).0, dice(2, 8));
        healing.growth = None;
        assert_eq!(healing.after(4, -1).0, with(dice(1, 8), -1));
    }

    #[test]
    fn steps_are_slot_levels_or_the_levels_of_a_character() {
        let mut growth = SpellGrowth {
            dice: None,
            count: 1,
            every: 1,
        };
        assert_eq!((growth.steps(3, 5), growth.steps(3, 1)), (2, 0));
        growth.every = 2;
        assert_eq!((growth.steps(2, 3), growth.steps(2, 6)), (0, 2));

        let steps: Vec<_> = [0, 4, 5, 10, 11, 17, 20].map(cantrip_steps).to_vec();
        assert_eq!(steps, [0, 0, 1, 1, 2, 3, 3]);
    }

    #[test]
    fn a_roll_is_stored_without_what_is_usual() {
        let mut bolt = roll(dice(1, 10), Some(dice(1, 10)), 0);
        bolt.types = vec![DamageType::Fire];

        let json = serde_json::to_value(&bolt).expect("it serializes");

        let die = serde_json::json!({"type": "roll", "count": 1, "sides": 10});
        assert_eq!(
            json,
            serde_json::json!({
                "kind": "damage", "types": ["fire"], "dice": die, "growth": {"dice": die},
            })
        );
        let read: SpellRoll = serde_json::from_value(json).expect("it deserializes");
        assert_eq!(read, bolt);
    }
}
