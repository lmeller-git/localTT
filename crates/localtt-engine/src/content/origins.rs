//! What a race, a background and a first class give a new character.

use std::collections::BTreeMap;

use localtt_core::types::{Ability, Coins, Size, Skill};
use serde::{Deserialize, Serialize};

use crate::content::{SkillChoice, Supply};

/// Proficiencies and languages, fixed ones and those the player chooses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Training {
    /// Skills.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<Skill>,
    /// Skills to choose. A class keeps them in its own field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_choice: Option<SkillChoice>,
    /// Armor, as the sheet writes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub armor: Vec<String>,
    /// Weapons.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<String>,
    /// Tools.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// Languages.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    /// Tools and languages to choose.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<TrainingChoice>,
}

impl Training {
    /// Whether it gives nothing.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Tools or languages of the player's choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingChoice {
    /// What is chosen.
    pub kind: TrainingKind,
    /// How many.
    pub choose: u8,
    /// The names to choose from; a group of items, such as `musical
    /// instrument`, stands for all of them. Empty for any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
}

/// What a [`TrainingChoice`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrainingKind {
    /// Tools.
    Tool,
    /// Languages.
    Language,
    /// Either of them, as for a background of the player's own.
    ToolOrLanguage,
}

/// The parts of a race or subrace the rules compute with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RaceData {
    /// The race this is a kind of; what that one gives counts as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// Points added to ability scores.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub abilities: BTreeMap<Ability, u8>,
    /// How many other scores of the player's choice get one point.
    #[serde(skip_serializing_if = "is_zero")]
    pub free_abilities: u8,
    /// The size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// The walking speed in feet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_ft: Option<i32>,
    /// Senses, as the sheet writes them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub senses: String,
    /// The traits, which are also the headings of their texts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub traits: Vec<String>,
    /// Traits with options, of which the player takes one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<TraitOptions>,
    /// Proficiencies and languages.
    #[serde(skip_serializing_if = "Training::is_empty")]
    pub training: Training,
    /// Cantrips.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cantrips: Vec<RaceCantrip>,
    /// Hit points added at every level.
    #[serde(skip_serializing_if = "is_zero")]
    pub hit_points: u8,
    /// Whether the player takes a feat.
    #[serde(skip_serializing_if = "is_false")]
    pub feat: bool,
}

/// A trait with options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraitOptions {
    /// The trait, such as `Draconic Ancestry`.
    pub name: String,
    /// The options.
    pub from: Vec<String>,
}

/// A cantrip that a race knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaceCantrip {
    /// The cantrip; `None` for one of the player's choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The class whose list the player chooses from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// The ability it is cast with.
    pub ability: Ability,
}

/// The parts of a background the rules compute with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundData {
    /// Skills, tools and languages.
    #[serde(skip_serializing_if = "Training::is_empty")]
    pub training: Training,
    /// The feature, which is also the heading of its text.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub feature: String,
    /// The equipment.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub equipment: Vec<EquipmentLine>,
    /// The coins in the pouch.
    pub coins: Coins,
    /// Suggestions for the boxes about the person.
    #[serde(skip_serializing_if = "Characteristics::is_empty")]
    pub characteristics: Characteristics,
}

/// Suggestions of a background for the person behind the numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Characteristics {
    /// Personality traits.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub personality: Vec<String>,
    /// Ideals.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ideals: Vec<String>,
    /// Bonds.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonds: Vec<String>,
    /// Flaws.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flaws: Vec<String>,
}

impl Characteristics {
    /// Whether nothing is suggested.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// One line of starting equipment: a choice between options, or the only one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentLine {
    /// The options, of which the player takes one.
    pub options: Vec<EquipmentOption>,
}

/// One option of an [`EquipmentLine`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentOption {
    /// What it brings.
    pub items: Vec<Supply>,
    /// Whether it is only for somebody who is proficient with it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub if_proficient: bool,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference to skip_serializing_if"
)]
const fn is_zero(value: &u8) -> bool {
    *value == 0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference to skip_serializing_if"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_race_does_not_give_is_not_written() {
        let race = RaceData {
            of: Some("Dwarf".to_owned()),
            abilities: BTreeMap::from([(Ability::Wisdom, 1)]),
            hit_points: 1,
            ..RaceData::default()
        };
        let raw = serde_json::to_string(&race).expect("a race serializes");

        assert_eq!(
            raw,
            r#"{"of":"Dwarf","abilities":{"wis":1},"hit_points":1}"#
        );
        assert_eq!(
            serde_json::from_str::<RaceData>(&raw).expect("it reads back"),
            race
        );
    }

    #[test]
    fn a_background_reads_back_with_its_equipment() {
        let background = BackgroundData {
            feature: "Shelter of the Faithful".to_owned(),
            equipment: vec![EquipmentLine {
                options: vec![EquipmentOption {
                    items: Vec::new(),
                    if_proficient: true,
                }],
            }],
            ..BackgroundData::default()
        };
        let raw = serde_json::to_string(&background).expect("a background serializes");

        assert!(raw.contains(r#""if_proficient":true"#), "{raw}");
        assert!(!raw.contains("training"), "{raw}");
        assert_eq!(
            serde_json::from_str::<BackgroundData>(&raw).expect("it reads back"),
            background
        );
        assert!(Training::default().is_empty());
        assert!(Characteristics::default().is_empty());
    }
}
