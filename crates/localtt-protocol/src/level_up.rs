//! One more level for a character: the choices and what they change.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{Ability, ClassLevelId, RefOrText, ResourceKind, Skill, StatKey};
use serde::{Deserialize, Serialize};

use crate::{ContentSummaryDto, NewSpellDto, SkillChoiceDto};

/// What the player decided for a new level. Everything but the class can stay
/// open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelUpDto {
    /// The class that gets the level.
    pub class: LevelInDto,
    /// What the hit die shows; absent for the average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_die_roll: Option<u8>,
    /// The subclass chosen with this level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subclass: Option<RefOrText>,
    /// Points added to ability scores, at most two together.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub abilities: BTreeMap<Ability, u8>,
    /// The feat taken with this level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feat: Option<RefOrText>,
    /// Skills the character becomes proficient in.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub skills: BTreeSet<Skill>,
    /// Spells learned with this level.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<NewSpellDto>,
    /// Overridden values that go back to the calculated number.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub release: BTreeSet<StatKey>,
}

/// The class that gets a level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LevelInDto {
    /// A class line of the sheet.
    Line {
        /// The line.
        id: ClassLevelId,
    },
    /// A class by name. One that is on the sheet already gets the level there.
    Class {
        /// The class.
        class: RefOrText,
        /// Hit-die sides, for a class without data.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hit_die: Option<u8>,
    },
}

/// What a level changes, and what is still to choose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelUpPlanDto {
    /// The class that gets the level.
    pub class: String,
    /// The new level in that class.
    pub class_level: i32,
    /// The new level of the character.
    pub total_level: i32,
    /// The hit points it adds.
    pub hit_points: HitPointGainDto,
    /// Calculated numbers that change.
    pub numbers: Vec<NumberChangeDto>,
    /// Numbers that would change but were written by hand.
    pub kept: Vec<KeptNumberDto>,
    /// Slots and hit dice that change.
    pub trackers: Vec<TrackerChangeDto>,
    /// The level of the pact slots, when it changes.
    pub pact_level: Option<u8>,
    /// Names of the features that are added to the sheet.
    pub features: Vec<String>,
    /// Features that get better.
    pub improvements: Vec<String>,
    /// Armor, weapons and tools that a second class adds.
    pub proficiencies: Vec<String>,
    /// What multiclassing asks for; empty without a new class.
    pub requirements: Vec<RequirementDto>,
    /// The choices this level offers, made or not.
    pub offers: OffersDto,
    /// How many spells the class has, when it casts.
    pub spells: Option<SpellCountsDto>,
    /// What is still to choose or to write.
    pub missing: Vec<MissingDto>,
}

/// The hit points of one level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HitPointGainDto {
    /// Sides of the hit die, when it is known.
    pub die: Option<u8>,
    /// Whether this is the first level, which takes the whole die.
    pub first: bool,
    /// The Constitution modifier that is added to the die.
    pub constitution: i32,
    /// What a higher Constitution adds for the levels before.
    pub earlier_levels: i32,
    /// What the die counts without a roll.
    pub average: Option<i32>,
    /// What the die counts now; absent when the die is not known.
    pub rolled: Option<i32>,
    /// All hit points the level adds.
    pub gained: i32,
    /// The new maximum.
    pub maximum: i32,
}

/// One calculated number that changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberChangeDto {
    /// The stat.
    pub stat: StatKey,
    /// The number before.
    pub before: i32,
    /// The number after.
    pub after: i32,
}

/// One number that was written by hand and so does not change with the level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptNumberDto {
    /// The stat.
    pub stat: StatKey,
    /// The number on the sheet.
    pub written: i32,
    /// What the rules give with the new level.
    pub calculated: i32,
}

/// One kind of slots or hit dice whose number changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerChangeDto {
    /// Which slots or dice.
    pub kind: ResourceKind,
    /// How many there were.
    pub before: i32,
    /// How many there are.
    pub after: i32,
}

/// One score that multiclassing asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementDto {
    /// The class that asks for it.
    pub class: String,
    /// The abilities of which one has to reach the minimum.
    pub any_of: Vec<Ability>,
    /// The lowest score that will do.
    pub minimum: i32,
    /// The best score the character has in one of them.
    pub score: i32,
    /// Whether that is enough.
    pub met: bool,
}

/// The choices a level offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersDto {
    /// The choice of a subclass.
    pub subclass: Option<SubclassOfferDto>,
    /// How many points to put on ability scores, or to give up for a feat.
    pub ability_points: u8,
    /// Skills to choose.
    pub skills: Option<SkillChoiceDto>,
}

/// The choice of a subclass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubclassOfferDto {
    /// What the class calls it, such as `Martial Archetype`.
    pub name: String,
    /// The subclasses that are known.
    pub known: Vec<ContentSummaryDto>,
}

/// How many spells a class has at its new level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellCountsDto {
    /// The spellcasting ability.
    pub ability: Ability,
    /// Cantrips to learn with this level.
    pub cantrips: usize,
    /// Spells to learn with this level.
    pub learned: usize,
    /// How many spells can be prepared, for a class that prepares them.
    pub prepared: Option<usize>,
    /// The highest spell level of the class; 0 before it has any.
    pub highest_level: u8,
}

/// Something a level needs that was not chosen or cannot be calculated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MissingDto {
    /// The hit die of the class is not known, so the hit points are not either.
    HitPoints,
    /// The subclass.
    Subclass {
        /// What the class calls the choice.
        name: String,
    },
    /// What a subclass without data brings, to be written by hand.
    SubclassFeature {
        /// What the class table calls it.
        name: String,
    },
    /// Points for ability scores, or a feat.
    AbilityPoints {
        /// How many points.
        count: u8,
    },
    /// Skills to choose.
    Skills {
        /// How many.
        count: usize,
    },
    /// Cantrips to learn.
    Cantrips {
        /// How many.
        count: usize,
    },
    /// Spells to learn.
    Spells {
        /// How many.
        count: usize,
    },
}
