//! A new character: the choices, and what is left to choose.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{Abilities, Ability, Coins, RefOrText, Skill, StatblockEntity};
use serde::{Deserialize, Serialize};

use crate::{
    ContentSummaryDto,
    DerivedSheetDto,
    LevelUpDto,
    LevelUpPlanDto,
    NewSpellDto,
    OptionPickDto,
    SkillChoiceDto,
};

/// What the player decided for a new character. Everything but the scores can
/// stay open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCharacterDto {
    /// The name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The ability scores, without what the race adds.
    pub scores: Abilities,
    /// The race or subrace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub race: Option<RefOrText>,
    /// The scores that get the points the race leaves free.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub race_abilities: BTreeSet<Ability>,
    /// Options of traits, such as a draconic ancestry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub race_options: Vec<OptionPickDto>,
    /// Cantrips of the player's choice that the race gives.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub race_cantrips: Vec<NewSpellDto>,
    /// The feat that some races give.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feat: Option<RefOrText>,
    /// The first level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<LevelUpDto>,
    /// The background; one without data is the player's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<RefOrText>,
    /// The feature of a background without data.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub background_feature: String,
    /// Skills that the race and the background leave to choose.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub skills: BTreeSet<Skill>,
    /// Tools to be proficient with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<TrainingPickDto>,
    /// Languages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<TrainingPickDto>,
    /// Equipment.
    #[serde(default)]
    pub equipment: StartingEquipmentDto,
    /// The person behind the numbers.
    #[serde(default)]
    pub person: PersonDto,
}

/// What gives something to a new character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginDto {
    /// The race.
    Race,
    /// The class.
    Class,
    /// The background.
    Background,
}

/// One tool or language of the player's choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingPickDto {
    /// What gives it.
    pub origin: OriginDto,
    /// Its name; one that is not on a list is fine.
    pub name: String,
}

/// How the character gets its equipment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StartingEquipmentDto {
    /// What class and background give.
    Items {
        /// The choices.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        picks: Vec<EquipmentPickDto>,
    },
    /// Coins to buy it with.
    Coins {
        /// How many.
        coins: Coins,
    },
}

impl Default for StartingEquipmentDto {
    #[inline]
    fn default() -> Self {
        Self::Items { picks: Vec::new() }
    }
}

/// The choice for one line of starting equipment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentPickDto {
    /// The class or the background.
    pub origin: OriginDto,
    /// Which of its lines, from 0.
    pub line: usize,
    /// Which option of the line, from 0. A line with only one takes that.
    pub option: usize,
    /// What the player takes where the option leaves it open, in the order of
    /// the option.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Option<RefOrText>>,
}

/// The boxes about the person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonDto {
    /// Alignment.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub alignment: String,
    /// Personality traits.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub personality: String,
    /// Ideals.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ideals: String,
    /// Bonds.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bonds: String,
    /// Flaws.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub flaws: String,
}

/// A new character. It is not in the campaign until its sheet is sent back in a
/// `CreateEntity` command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterDraftDto {
    /// The character with everything chosen so far.
    pub sheet: Box<StatblockEntity>,
    /// Its calculated numbers.
    pub derived: DerivedSheetDto,
    /// What there is to choose, and what is still open.
    pub plan: CreationPlanDto,
}

/// The choices for a new character.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreationPlanDto {
    /// The races that are known.
    pub races: Vec<KnownRaceDto>,
    /// The classes that are known.
    pub classes: Vec<ContentSummaryDto>,
    /// The backgrounds that are known.
    pub backgrounds: Vec<ContentSummaryDto>,
    /// What the race gives.
    pub race: RaceOfferDto,
    /// What the first level gives.
    pub class: Option<LevelUpPlanDto>,
    /// What the background gives.
    pub background: BackgroundOfferDto,
    /// The scores from the one the class needs most, as a suggestion.
    pub score_order: Vec<Ability>,
    /// The skills that race and background give without a choice.
    pub fixed_skills: BTreeSet<Skill>,
    /// Skills that race and background leave to choose.
    pub skills: Option<SkillChoiceDto>,
    /// Tools and languages to choose.
    pub training: Vec<TrainingOfferDto>,
    /// The lines of starting equipment.
    pub equipment: Vec<EquipmentOfferDto>,
    /// The items of each group that the equipment leaves open.
    pub groups: BTreeMap<String, Vec<ContentSummaryDto>>,
    /// What is still open besides the choices of the class.
    pub missing: Vec<UndecidedDto>,
}

/// A race to choose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownRaceDto {
    /// The race.
    pub entry: ContentSummaryDto,
    /// The race it is a kind of.
    pub of: Option<String>,
}

/// What a race gives and leaves to choose. Empty for one without data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaceOfferDto {
    /// The entries that describe it: a race, and its subrace.
    pub entries: Vec<ContentSummaryDto>,
    /// Points added to ability scores, without the free ones.
    pub abilities: BTreeMap<Ability, u8>,
    /// How many scores of the player's choice get one point.
    pub free_abilities: u8,
    /// The traits.
    pub traits: Vec<String>,
    /// Traits with options.
    pub options: Vec<TraitOptionsDto>,
    /// Cantrips.
    pub cantrips: Vec<RaceCantripDto>,
    /// The feats that are known, when there is one to take.
    pub feats: Vec<ContentSummaryDto>,
}

/// A trait with options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraitOptionsDto {
    /// The trait, such as `Draconic Ancestry`.
    pub name: String,
    /// The options.
    pub from: Vec<String>,
}

/// A cantrip that a race knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaceCantripDto {
    /// The cantrip; `None` for one of the player's choice.
    pub name: Option<String>,
    /// The class whose list the player chooses from.
    pub class: Option<String>,
    /// The ability it is cast with.
    pub ability: Ability,
}

/// What a background gives. Empty for one without data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundOfferDto {
    /// The entry that describes it.
    pub entry: Option<ContentSummaryDto>,
    /// Its feature.
    pub feature: String,
    /// The coins it brings.
    pub coins: Coins,
    /// Suggestions for the personality traits.
    pub personality: Vec<String>,
    /// Suggestions for the ideals.
    pub ideals: Vec<String>,
    /// Suggestions for the bonds.
    pub bonds: Vec<String>,
    /// Suggestions for the flaws.
    pub flaws: Vec<String>,
}

/// Tools or languages to choose. The lists are suggestions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingOfferDto {
    /// What gives them.
    pub origin: OriginDto,
    /// What there is to choose.
    pub kind: TrainingKindDto,
    /// How many; 0 when nobody knows.
    pub choose: u8,
    /// The tools to choose from.
    pub tools: Vec<String>,
    /// The languages to choose from.
    pub languages: Vec<String>,
}

/// What a [`TrainingOfferDto`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrainingKindDto {
    /// Tools.
    Tool,
    /// Languages.
    Language,
    /// Either of them.
    ToolOrLanguage,
}

/// One line of starting equipment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentOfferDto {
    /// The class or the background.
    pub origin: OriginDto,
    /// Which of its lines, from 0.
    pub line: usize,
    /// The options.
    pub options: Vec<EquipmentOptionDto>,
    /// The one that counts.
    pub chosen: Option<usize>,
}

/// One option of an [`EquipmentOfferDto`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentOptionDto {
    /// What it brings.
    pub items: Vec<SupplyDto>,
    /// Whether it is only for somebody who is proficient with it.
    pub if_proficient: bool,
}

/// So many of one item, or of any item of a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplyDto {
    /// The name of the item, or of the group.
    pub name: String,
    /// How many.
    pub count: u16,
    /// Whether `name` is a group and the player picks the item.
    pub any: bool,
}

/// Something a new character needs that was not chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UndecidedDto {
    /// The name.
    Name,
    /// The race.
    Race,
    /// Which kind of a race.
    Subrace {
        /// The race.
        race: String,
    },
    /// Scores that get a point from the race.
    Abilities {
        /// How many.
        count: usize,
    },
    /// The option of a trait.
    TraitOption {
        /// The trait.
        name: String,
    },
    /// Cantrips from the race.
    RaceCantrips {
        /// How many.
        count: usize,
    },
    /// The feat from the race.
    Feat,
    /// The class.
    Class,
    /// The background.
    Background,
    /// The feature of a background without data.
    BackgroundFeature,
    /// Skills from race and background.
    Skills {
        /// How many.
        count: usize,
    },
    /// Tools or languages.
    Training {
        /// What gives them.
        origin: OriginDto,
        /// What there is to choose.
        kind: TrainingKindDto,
        /// How many.
        count: usize,
    },
    /// One line of equipment.
    Equipment {
        /// The class or the background.
        origin: OriginDto,
        /// Which of its lines, from 0.
        line: usize,
    },
    /// Items of a group.
    Item {
        /// The group, such as `martial weapon`.
        group: String,
        /// How many.
        count: usize,
    },
}
