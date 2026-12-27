//! Races, backgrounds and feats of a pack, and what a class starts with.

use std::collections::BTreeMap;

use localtt_core::types::{Ability, Size, Skill};
use localtt_engine::content::{
    BackgroundData,
    Characteristics,
    ContentData,
    EquipmentLine,
    EquipmentOption,
    RaceCantrip,
    RaceData,
    Training,
    TrainingChoice,
    TrainingKind,
    TraitOptions,
};
use serde::Deserialize;

use crate::reference::{
    measures::cost,
    pack::{Common, SkillFacts, common, measure, skill_choice, supplies},
};

/// Proficiencies and languages.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(super) struct TrainingFacts {
    skills: Vec<Skill>,
    choose_skills: Option<SkillFacts>,
    armor: Vec<String>,
    weapons: Vec<String>,
    tools: Vec<String>,
    languages: Vec<String>,
    choose: Vec<ChoiceFacts>,
}

/// Tools or languages to choose.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceFacts {
    kind: TrainingKind,
    #[serde(default = "one")]
    count: u8,
    #[serde(default)]
    from: Vec<String>,
}

const fn one() -> u8 {
    1
}

impl From<TrainingFacts> for Training {
    #[inline]
    fn from(facts: TrainingFacts) -> Self {
        Self {
            skills: facts.skills,
            skill_choice: facts.choose_skills.map(skill_choice),
            armor: facts.armor,
            weapons: facts.weapons,
            tools: facts.tools,
            languages: facts.languages,
            choices: facts
                .choose
                .into_iter()
                .map(|choice| TrainingChoice {
                    kind: choice.kind,
                    choose: choice.count,
                    from: choice.from,
                })
                .collect(),
        }
    }
}

/// The facts of a race file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RaceFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    /// The name of the race this is a kind of.
    race: Option<String>,
    #[serde(default)]
    abilities: BTreeMap<Ability, u8>,
    /// How many other scores the player raises by one.
    #[serde(default)]
    free_abilities: u8,
    size: Option<Size>,
    speed: Option<i32>,
    #[serde(default)]
    senses: String,
    #[serde(default)]
    traits: Vec<String>,
    /// Options by the trait they belong to.
    #[serde(default)]
    choices: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    training: TrainingFacts,
    #[serde(default)]
    cantrips: Vec<RaceCantrip>,
    /// Hit points for every level.
    #[serde(default)]
    hit_points: u8,
    #[serde(default)]
    feat: bool,
}

/// The facts of a background file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BackgroundFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    #[serde(default)]
    training: TrainingFacts,
    #[serde(default)]
    feature: String,
    #[serde(default)]
    equipment: Vec<Vec<String>>,
    coins: Option<String>,
    #[serde(default)]
    personality: Vec<String>,
    #[serde(default)]
    ideals: Vec<String>,
    #[serde(default)]
    bonds: Vec<String>,
    #[serde(default)]
    flaws: Vec<String>,
}

/// The facts of a feat file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeatFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
}

pub(super) fn race(facts: &str) -> Result<(Common, ContentData), String> {
    let facts: RaceFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    if let Some((name, _)) = facts.choices.iter().find(|(_, from)| from.is_empty()) {
        return Err(format!("choices.{name}: there is nothing to choose from"));
    }
    if facts
        .cantrips
        .iter()
        .any(|cantrip| cantrip.name.is_none() && cantrip.class.is_none())
    {
        return Err("cantrips: each needs a name, or the class whose list it is from".to_owned());
    }
    let data = ContentData::Race(RaceData {
        of: facts.race,
        abilities: facts.abilities,
        free_abilities: facts.free_abilities,
        size: facts.size,
        speed_ft: facts.speed,
        senses: facts.senses,
        traits: facts.traits,
        options: facts
            .choices
            .into_iter()
            .map(|(name, from)| TraitOptions { name, from })
            .collect(),
        training: facts.training.into(),
        cantrips: facts.cantrips,
        hit_points: facts.hit_points,
        feat: facts.feat,
    });
    Ok((common(facts.name, facts.replaces, facts.dm_only)?, data))
}

pub(super) fn background(facts: &str) -> Result<(Common, ContentData), String> {
    let facts: BackgroundFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    let coins = measure("coins", facts.coins, "\"15 gp\"", cost)?;
    let data = ContentData::Background(BackgroundData {
        training: facts.training.into(),
        feature: facts.feature,
        equipment: equipment(&facts.equipment)?,
        coins: coins.unwrap_or_default(),
        characteristics: Characteristics {
            personality: facts.personality,
            ideals: facts.ideals,
            bonds: facts.bonds,
            flaws: facts.flaws,
        },
    });
    Ok((common(facts.name, facts.replaces, facts.dm_only)?, data))
}

pub(super) fn feat(facts: &str) -> Result<(Common, ContentData), String> {
    let facts: FeatFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    Ok((
        common(facts.name, facts.replaces, facts.dm_only)?,
        ContentData::Text,
    ))
}

/// Reads starting equipment: a list for each choice, and for each option its
/// items with a plus between them, such as `leather armor + 20 arrows`.
pub(super) fn equipment(lines: &[Vec<String>]) -> Result<Vec<EquipmentLine>, String> {
    lines
        .iter()
        .map(|options| {
            let options = options
                .iter()
                .map(|option| {
                    let items: Vec<String> = option.split(" + ").map(str::to_owned).collect();
                    Ok(EquipmentOption {
                        items: supplies("equipment", &items)?,
                        if_proficient: false,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            if options.is_empty() {
                return Err("equipment: a choice has no options".to_owned());
            }
            Ok(EquipmentLine { options })
        })
        .collect()
}
