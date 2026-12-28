//! One more level for a character: the choices and what they change.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    ClassLevelId,
    RefId,
    RefOrText,
    ResourceKind,
    Skill,
    SpellEntryId,
    StatKey,
};
use serde::{Deserialize, Serialize};

use crate::{ChoiceOptionDto, ContentSummaryDto, NewSpellDto, SkillChoiceDto};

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
    /// Skills that count the proficiency bonus twice from now on.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub expertise: BTreeSet<Skill>,
    /// Options of class features, such as a fighting style.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<OptionPickDto>,
    /// Spells learned with this level.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<NewSpellDto>,
    /// A spell that is traded for one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forget: Option<SpellEntryId>,
    /// Overridden values that go back to the calculated number.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub release: BTreeSet<StatKey>,
}

/// One chosen option of a class feature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionPickDto {
    /// The feature, such as `Fighting Style`.
    pub feature: String,
    /// The option; one that the source does not list is fine.
    pub name: String,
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
    /// Armor, weapons, tools and languages that a new class or subclass gives.
    pub proficiencies: Vec<String>,
    /// What multiclassing asks for; empty without a new class.
    pub requirements: Vec<RequirementDto>,
    /// The choices this level offers, made or not.
    pub offers: OffersDto,
    /// The spells of the class, when it casts.
    pub spells: Option<SpellOfferDto>,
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
    /// What the race and the subclass add, such as for a hill dwarf.
    #[serde(default)]
    pub traits: i32,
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
    /// The feats that are known, when there is one to take.
    pub feats: Vec<ContentSummaryDto>,
    /// Skills to choose.
    pub skills: Option<SkillChoiceDto>,
    /// How many skills to count the proficiency bonus twice for.
    pub expertise: usize,
    /// Options of class features that are open, without those chosen now.
    pub options: Vec<OptionPoolDto>,
}

/// A choice of named options that the classes on a sheet give.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionPoolDto {
    /// The feature it belongs to, such as `Fighting Style`.
    pub feature: String,
    /// The class or subclass whose text describes the options.
    pub source: RefId,
    /// How many the class levels give in all.
    pub total: usize,
    /// Those on the sheet.
    pub chosen: Vec<String>,
    /// The others that the class levels allow.
    pub open: Vec<ChoiceOptionDto>,
}

/// The choice of a subclass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubclassOfferDto {
    /// What the class calls it, such as `Martial Archetype`.
    pub name: String,
    /// The subclasses that are known.
    pub known: Vec<ContentSummaryDto>,
}

/// The spells a class has at its new level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellOfferDto {
    /// The spellcasting ability.
    pub ability: Ability,
    /// The class whose spell list counts, by its name in the reference.
    pub class: String,
    /// Names of spells that the subclass adds to that list.
    pub also: Vec<String>,
    /// The highest spell level of the class; 0 before it has any.
    pub highest_level: u8,
    /// The cantrips.
    pub cantrips: SpellPoolDto,
    /// The spells from level 1 on.
    pub spells: SpellPoolDto,
    /// What the class does with them.
    pub learns: LearnsDto,
    /// How many can be ready at once, for a class that prepares them.
    pub prepared: Option<usize>,
    /// How many of the new ones may come from the list of another class.
    pub any_class: usize,
    /// Names of the spells that the subclass adds to the sheet with this level.
    pub always: Vec<String>,
    /// Whether the class may trade a spell it knows for another one.
    pub trade: bool,
}

/// How many spells there are, and how many there can be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellPoolDto {
    /// How many are on the sheet, with those chosen now.
    pub have: usize,
    /// How many the class has at the new level.
    pub total: usize,
}

/// What a class does with its spells from level 1 on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearnsDto {
    /// It knows them for good.
    Known,
    /// It writes them into a book, and prepares some of them each day.
    Spellbook,
    /// It prepares them each day from its whole list.
    Prepared,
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
    /// Spells to learn, or to write into the spellbook.
    Spells {
        /// How many.
        count: usize,
    },
    /// Spells to prepare.
    Prepared {
        /// How many.
        count: usize,
    },
    /// Skills to choose for expertise.
    Expertise {
        /// How many.
        count: usize,
    },
    /// Options of a class feature.
    Options {
        /// The feature, such as `Fighting Style`.
        feature: String,
        /// How many are open.
        count: usize,
    },
}
