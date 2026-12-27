//! A new character from race, class, background and equipment
//! (docs/decisions.md ENG-87).
//!
//! The same choices make the sheet and say what is still open. Nothing is
//! refused for being unusual. A choice that is not offered, such as one left
//! over from another race, does not count.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{Abilities, Ability, Coins, PlayerId, RefOrText, Skill, StatblockEntity};

use crate::{
    commands::NewSpell,
    content::{
        Characteristics,
        ContentSummary,
        EquipmentOption,
        RaceCantrip,
        ReferenceSource,
        SkillChoice,
        TrainingKind,
        TraitOptions,
    },
    error::EngineError,
    level_up::{LevelIn, LevelUp, LevelUpPlan, OptionPick, check_choice, malformed},
    rules::DerivedSheet,
};

mod equipment;
mod maker;
mod training;

use maker::{Maker, Origins, blank};
pub use training::TrainingOffer;

/// The scores a sheet can hold.
const SCORES: std::ops::RangeInclusive<i32> = 1..=30;

/// What the player decided for a new character. Everything can stay open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCharacter {
    /// The name.
    pub name: String,
    /// The ability scores, without what the race adds.
    pub scores: Abilities,
    /// The race or subrace.
    pub race: Option<RefOrText>,
    /// The scores that get the points the race leaves free.
    pub race_abilities: BTreeSet<Ability>,
    /// Options of traits, such as a draconic ancestry.
    pub race_options: Vec<OptionPick>,
    /// Cantrips of the player's choice that the race gives.
    pub race_cantrips: Vec<NewSpell>,
    /// The feat that some races give.
    pub feat: Option<RefOrText>,
    /// The first level.
    pub class: Option<LevelUp>,
    /// The background; one without data is the player's own.
    pub background: Option<RefOrText>,
    /// The feature of a background without data.
    pub background_feature: String,
    /// Skills that the race and the background leave to choose.
    pub skills: BTreeSet<Skill>,
    /// Tools to be proficient with.
    pub tools: Vec<TrainingPick>,
    /// Languages.
    pub languages: Vec<TrainingPick>,
    /// Equipment.
    pub equipment: StartingEquipment,
    /// The person behind the numbers.
    pub person: Person,
}

impl Default for NewCharacter {
    #[inline]
    fn default() -> Self {
        Self {
            name: String::new(),
            scores: Abilities::all(10),
            race: None,
            race_abilities: BTreeSet::new(),
            race_options: Vec::new(),
            race_cantrips: Vec::new(),
            feat: None,
            class: None,
            background: None,
            background_feature: String::new(),
            skills: BTreeSet::new(),
            tools: Vec::new(),
            languages: Vec::new(),
            equipment: StartingEquipment::default(),
            person: Person::default(),
        }
    }
}

/// What gives something to a new character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// The race.
    Race,
    /// The class.
    Class,
    /// The background.
    Background,
}

/// One tool or language of the player's choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainingPick {
    /// What gives it.
    pub origin: Origin,
    /// Its name; one that is not on a list is fine.
    pub name: String,
}

/// How the character gets its equipment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartingEquipment {
    /// What class and background give.
    Items(Vec<EquipmentPick>),
    /// Coins to buy it with.
    Coins(Coins),
}

impl Default for StartingEquipment {
    #[inline]
    fn default() -> Self {
        Self::Items(Vec::new())
    }
}

/// The choice for one line of starting equipment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentPick {
    /// The class or the background.
    pub origin: Origin,
    /// Which of its lines, from 0.
    pub line: usize,
    /// Which option of the line, from 0. A line with only one takes that.
    pub option: usize,
    /// What the player takes where the option leaves it open, such as for `any
    /// martial weapon`; in the order of the option.
    pub items: Vec<Option<RefOrText>>,
}

/// The boxes about the person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    /// Alignment.
    pub alignment: String,
    /// Personality traits.
    pub personality: String,
    /// Ideals.
    pub ideals: String,
    /// Bonds.
    pub bonds: String,
    /// Flaws.
    pub flaws: String,
}

/// A new character that is not in the campaign yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterDraft {
    /// The character with everything chosen so far.
    pub sheet: StatblockEntity,
    /// Its calculated numbers.
    pub derived: DerivedSheet,
    /// What there is to choose, and what is still open.
    pub plan: CreationPlan,
}

/// The choices for a new character.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreationPlan {
    /// The races that are known.
    pub races: Vec<KnownRace>,
    /// The classes that are known.
    pub classes: Vec<ContentSummary>,
    /// The backgrounds that are known.
    pub backgrounds: Vec<ContentSummary>,
    /// What the race gives.
    pub race: RaceOffer,
    /// What the first level gives.
    pub class: Option<LevelUpPlan>,
    /// What the background gives.
    pub background: BackgroundOffer,
    /// The scores from the one the class needs most, as a suggestion.
    pub score_order: Vec<Ability>,
    /// The skills that race and background give without a choice.
    pub fixed_skills: BTreeSet<Skill>,
    /// Skills that race and background leave to choose.
    pub skills: Option<SkillChoice>,
    /// Tools and languages to choose.
    pub training: Vec<TrainingOffer>,
    /// The lines of starting equipment.
    pub equipment: Vec<EquipmentOffer>,
    /// The items of each group that the equipment leaves open.
    pub groups: BTreeMap<String, Vec<ContentSummary>>,
    /// What is still open besides the choices of the class.
    pub missing: Vec<Undecided>,
}

/// A race to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownRace {
    /// The race.
    pub entry: ContentSummary,
    /// The race it is a kind of.
    pub of: Option<String>,
}

/// What a race gives and leaves to choose. Empty for one without data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RaceOffer {
    /// The entries that describe it: a race, and its subrace.
    pub entries: Vec<ContentSummary>,
    /// Points added to ability scores, without the free ones.
    pub abilities: BTreeMap<Ability, u8>,
    /// How many scores of the player's choice get one point.
    pub free_abilities: u8,
    /// The traits.
    pub traits: Vec<String>,
    /// Traits with options.
    pub options: Vec<TraitOptions>,
    /// Cantrips.
    pub cantrips: Vec<RaceCantrip>,
    /// The feats that are known, when there is one to take.
    pub feats: Vec<ContentSummary>,
}

/// What a background gives. Empty for one without data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackgroundOffer {
    /// The entry that describes it.
    pub entry: Option<ContentSummary>,
    /// Its feature.
    pub feature: String,
    /// The coins it brings.
    pub coins: Coins,
    /// Suggestions for the boxes about the person.
    pub characteristics: Characteristics,
}

/// One line of starting equipment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentOffer {
    /// The class or the background.
    pub origin: Origin,
    /// Which of its lines, from 0.
    pub line: usize,
    /// The options.
    pub options: Vec<EquipmentOption>,
    /// The one that counts.
    pub chosen: Option<usize>,
}

/// Something a new character needs that was not chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undecided {
    /// The name.
    Name,
    /// The race.
    Race,
    /// Which kind of this race.
    Subrace(String),
    /// Scores that get a point from the race.
    Abilities(usize),
    /// The option of a trait.
    TraitOption(String),
    /// Cantrips from the race.
    RaceCantrips(usize),
    /// The feat from the race.
    Feat,
    /// The class.
    Class,
    /// The background.
    Background,
    /// The feature of a background without data.
    BackgroundFeature,
    /// Skills from race and background.
    Skills(usize),
    /// Tools or languages.
    Training {
        /// What gives them.
        origin: Origin,
        /// What there is to choose.
        kind: TrainingKind,
        /// How many.
        count: usize,
    },
    /// One line of equipment.
    Equipment {
        /// The class or the background.
        origin: Origin,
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

/// Makes the sheet of a new character and says what is still open.
///
/// The sheet belongs to `owner`. With `dm`, entries that only the DM may look up
/// are offered too.
///
/// # Errors
///
/// [`EngineError::Malformed`] for a score that no sheet can hold, a link to the
/// wrong kind of entry or a choice that no first level can offer, and
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn create(
    choices: &NewCharacter,
    owner: PlayerId,
    dm: bool,
    reference: &dyn ReferenceSource,
) -> Result<CharacterDraft, EngineError> {
    validate(choices)?;
    let origins = Origins::find(choices, reference).map_err(EngineError::Content)?;
    let maker = Maker {
        choices,
        origins: &origins,
        reference,
        dm,
        sheet: blank(choices, owner),
        plan: CreationPlan::default(),
    };
    maker.make()
}

fn validate(choices: &NewCharacter) -> Result<(), EngineError> {
    let scores = &choices.scores;
    for score in [
        scores.strength,
        scores.dexterity,
        scores.constitution,
        scores.intelligence,
        scores.wisdom,
        scores.charisma,
    ] {
        if !SCORES.contains(&score) {
            return Err(malformed(format!(
                "an ability score goes from {} to {}, got {score}",
                SCORES.start(),
                SCORES.end()
            )));
        }
    }
    let level = choices.class.as_ref();
    if level.is_some_and(|level| matches!(level.class, LevelIn::Line(_))) {
        return Err(malformed("a new character has no class yet"));
    }
    for (what, choice) in [
        ("race", &choices.race),
        ("background", &choices.background),
        ("feat", &choices.feat),
    ] {
        check_choice(what, choice.as_ref())?;
    }
    if let StartingEquipment::Items(picks) = &choices.equipment {
        for item in picks.iter().flat_map(|pick| &pick.items) {
            check_choice("item", item.as_ref())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
