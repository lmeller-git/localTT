//! Drafts of the edit forms and the commands that turn one into the next.
//!
//! A form keeps the draft it started from. Only fields the person changed
//! become commands, so saving a sheet never writes back a value that changed
//! elsewhere in the meantime.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    ClassLevel,
    EntityId,
    OverrideValue,
    Skill,
    SkillProficiency,
    Speed,
    StatKey,
};
use localtt_protocol::{CommandDto, StatblockEditDto, StatblockViewDto};

/// The six abilities with their sheet labels, in sheet order.
pub const ABILITIES: [(Ability, &str); 6] = [
    (Ability::Strength, "STR"),
    (Ability::Dexterity, "DEX"),
    (Ability::Constitution, "CON"),
    (Ability::Intelligence, "INT"),
    (Ability::Wisdom, "WIS"),
    (Ability::Charisma, "CHA"),
];

/// The eighteen skills with their sheet labels, in alphabetical order.
pub const SKILLS: [(Skill, &str); 18] = [
    (Skill::Acrobatics, "Acrobatics"),
    (Skill::AnimalHandling, "Animal Handling"),
    (Skill::Arcana, "Arcana"),
    (Skill::Athletics, "Athletics"),
    (Skill::Deception, "Deception"),
    (Skill::History, "History"),
    (Skill::Insight, "Insight"),
    (Skill::Intimidation, "Intimidation"),
    (Skill::Investigation, "Investigation"),
    (Skill::Medicine, "Medicine"),
    (Skill::Nature, "Nature"),
    (Skill::Perception, "Perception"),
    (Skill::Performance, "Performance"),
    (Skill::Persuasion, "Persuasion"),
    (Skill::Religion, "Religion"),
    (Skill::SleightOfHand, "Sleight of Hand"),
    (Skill::Stealth, "Stealth"),
    (Skill::Survival, "Survival"),
];

/// One class line of the sheet form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelDraft {
    /// The stored class line.
    pub stored: ClassLevel,
    /// The level as entered.
    pub level: String,
}

/// The sheet form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetDraft {
    /// Name on the sheet.
    pub name: String,
    /// Armor class override as entered; empty means computed.
    pub ac: String,
    /// Passive Perception override as entered; empty means computed.
    pub passive: String,
    /// Maximum hit points as entered.
    pub max_hp: String,
    /// Walking speed in feet as entered.
    pub walk: String,
    /// Ability scores as entered, in [`ABILITIES`] order.
    pub abilities: [String; 6],
    /// One line per class.
    pub levels: Vec<LevelDraft>,
    /// Save proficiencies.
    pub saves: BTreeSet<Ability>,
    /// Skill proficiencies.
    pub skills: BTreeMap<Skill, SkillProficiency>,
    /// Exhaustion level as entered.
    pub exhaustion: String,
    /// Whether the character has inspiration.
    pub inspiration: bool,
    /// Senses, free text.
    pub senses: String,
    /// Session notes.
    pub notes: String,
    /// The stored speeds; the form only changes the walking speed.
    speed: Speed,
}

impl SheetDraft {
    /// Reads the form's starting values from a sheet. A field the viewer may
    /// not see starts empty and is only written once they fill it in.
    #[must_use]
    pub fn new(name: &str, stats: &StatblockViewDto) -> Self {
        let written = |key: &str| {
            let key = StatKey::parse(key).ok()?;
            match stats.overrides.as_ref()?.get(&key)? {
                OverrideValue::Int(value) => Some(value.to_string()),
                OverrideValue::Bool(_) | OverrideValue::Text(_) => None,
            }
        };
        let proficiencies = stats.proficiencies.as_ref();
        Self {
            name: name.to_owned(),
            ac: written("ac").unwrap_or_default(),
            passive: written("passive.perception").unwrap_or_default(),
            max_hp: stats.hp.map(|hp| hp.max.to_string()).unwrap_or_default(),
            walk: stats
                .speed
                .map(|speed| speed.walk_ft.to_string())
                .unwrap_or_default(),
            abilities: stats
                .abilities
                .map(|scores| ABILITIES.map(|(ability, _)| score(&scores, ability).to_string()))
                .unwrap_or_default(),
            levels: stats
                .levels
                .iter()
                .flatten()
                .map(|stored| LevelDraft {
                    level: stored.level.to_string(),
                    stored: stored.clone(),
                })
                .collect(),
            saves: proficiencies
                .and_then(|proficiencies| proficiencies.saves.clone())
                .unwrap_or_default(),
            skills: proficiencies
                .and_then(|proficiencies| proficiencies.skills.clone())
                .unwrap_or_default(),
            exhaustion: stats.exhaustion.to_string(),
            inspiration: stats.inspiration,
            senses: stats.senses.clone().unwrap_or_default(),
            notes: stats.notes.clone().unwrap_or_default(),
            speed: stats.speed.unwrap_or_default(),
        }
    }

    /// The commands that turn `original` into this draft; empty when nothing
    /// changed.
    ///
    /// # Errors
    ///
    /// A display message when a changed field is not valid.
    pub fn commands(&self, original: &Self, entity: EntityId) -> Result<Vec<CommandDto>, String> {
        let mut commands = Vec::new();
        if self.name != original.name {
            commands.push(rename(entity, &self.name)?);
        }
        let edit = self.edit(original)?;
        if edit != StatblockEditDto::default() {
            commands.push(CommandDto::EditStatblock {
                entity,
                edit: Box::new(edit),
                expected_rev: None,
            });
        }
        for (key, value, before) in [
            ("ac", &self.ac, &original.ac),
            ("passive.perception", &self.passive, &original.passive),
        ] {
            if value != before {
                commands.push(override_command(entity, key, value)?);
            }
        }
        if self.notes != original.notes {
            commands.push(CommandDto::EditText {
                entity,
                text: self.notes.clone(),
                expected_rev: None,
            });
        }
        Ok(commands)
    }

    fn edit(&self, original: &Self) -> Result<StatblockEditDto, String> {
        let mut edit = StatblockEditDto::default();
        if self.abilities != original.abilities {
            edit.abilities = Some(self.scores()?);
        }
        if self.max_hp != original.max_hp {
            edit.hp_max = Some(number(&self.max_hp, "max HP", 1, 100_000)?);
        }
        if self.walk != original.walk {
            edit.speed = Some(Speed {
                walk_ft: number(&self.walk, "speed", 0, 10_000)?,
                ..self.speed
            });
        }
        if self.levels != original.levels {
            let levels = self.levels.iter().map(|line| {
                Ok::<_, String>(ClassLevel {
                    level: number(&line.level, "a class level", 1, 20)?,
                    ..line.stored.clone()
                })
            });
            edit.levels = Some(levels.collect::<Result<_, _>>()?);
        }
        if self.saves != original.saves {
            edit.saves = Some(self.saves.clone());
        }
        if self.skills != original.skills {
            edit.skills = Some(self.skills.clone());
        }
        if self.exhaustion != original.exhaustion {
            let level = number(&self.exhaustion, "exhaustion", 0, 6)?;
            edit.exhaustion = u8::try_from(level).ok();
        }
        if self.inspiration != original.inspiration {
            edit.inspiration = Some(self.inspiration);
        }
        if self.senses != original.senses {
            edit.senses = Some(self.senses.clone());
        }
        Ok(edit)
    }

    fn scores(&self) -> Result<Abilities, String> {
        let [
            strength,
            dexterity,
            constitution,
            intelligence,
            wisdom,
            charisma,
        ] = &self.abilities;
        let read = |raw: &str, label: &str| number(raw, label, 1, 30);
        Ok(Abilities {
            strength: read(strength, "STR")?,
            dexterity: read(dexterity, "DEX")?,
            constitution: read(constitution, "CON")?,
            intelligence: read(intelligence, "INT")?,
            wisdom: read(wisdom, "WIS")?,
            charisma: read(charisma, "CHA")?,
        })
    }
}

/// The form of a note or handout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDraft {
    /// Title.
    pub name: String,
    /// The text; `None` for a handout that holds an item.
    pub text: Option<String>,
    /// The revision the draft was started from.
    pub rev: u64,
}

impl PageDraft {
    /// The commands that turn the stored page into this draft, checked
    /// against `known`, the newest revision the person has been shown.
    ///
    /// # Errors
    ///
    /// A display message when the title is empty.
    pub fn commands(
        &self,
        stored: &Self,
        entity: EntityId,
        known: u64,
    ) -> Result<Vec<CommandDto>, String> {
        let mut commands = Vec::new();
        // The text goes first: it is the part worth protecting, and a rename
        // before it would move the revision.
        if let Some(text) = &self.text
            && self.text != stored.text
        {
            commands.push(CommandDto::EditText {
                entity,
                text: text.clone(),
                expected_rev: Some(known),
            });
        }
        if self.name != stored.name {
            commands.push(rename(entity, &self.name)?);
        }
        Ok(commands)
    }
}

/// Reads an override field: a whole number, or empty for the computed value.
///
/// # Errors
///
/// A display message when the stat or the number is not valid.
pub fn override_command(entity: EntityId, key: &str, raw: &str) -> Result<CommandDto, String> {
    let stat = StatKey::parse(key).map_err(|_| format!("{key} is not a stat"))?;
    let value = if raw.trim().is_empty() {
        None
    } else {
        Some(OverrideValue::Int(number(raw, key, -999, 999)?))
    };
    Ok(CommandDto::SetOverride {
        entity,
        stat,
        value,
        expected_rev: None,
    })
}

fn rename(entity: EntityId, name: &str) -> Result<CommandDto, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the name is empty".to_owned());
    }
    Ok(CommandDto::RenameEntity {
        entity,
        name: name.to_owned(),
        expected_rev: None,
    })
}

fn score(scores: &Abilities, ability: Ability) -> i32 {
    match ability {
        Ability::Strength => scores.strength,
        Ability::Dexterity => scores.dexterity,
        Ability::Constitution => scores.constitution,
        Ability::Intelligence => scores.intelligence,
        Ability::Wisdom => scores.wisdom,
        Ability::Charisma => scores.charisma,
    }
}

fn number(raw: &str, label: &str, min: i32, max: i32) -> Result<i32, String> {
    raw.trim()
        .parse::<i32>()
        .ok()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| format!("{label} must be a whole number from {min} to {max}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> StatblockViewDto {
        serde_json::from_value(serde_json::json!({
            "levels": [{
                "id": EntityId::new(),
                "class": "Wizard",
                "level": 5,
            }],
            "abilities": {
                "str": 8, "dex": 14, "con": 14, "int": 18, "wis": 12, "cha": 10,
            },
            "proficiencies": { "saves": ["int"], "skills": { "arcana": "proficient" } },
            "hp": { "max": 27, "current": 20, "temp": 0 },
            "speed": { "walk_ft": 30, "fly_ft": 60, "hover": true },
            "overrides": { "ac": 17 },
            "senses": "darkvision",
            "notes": "Owes Borin 5 gp",
            "exhaustion": 0,
            "inspiration": false,
        }))
        .expect("the statblock parses")
    }

    fn draft() -> SheetDraft {
        SheetDraft::new("Aria", &stats())
    }

    fn only_edit(commands: Vec<CommandDto>) -> StatblockEditDto {
        match commands.as_slice() {
            [CommandDto::EditStatblock { edit, .. }] => edit.as_ref().clone(),
            other => panic!("expected one statblock edit, got {other:?}"),
        }
    }

    #[test]
    fn an_untouched_sheet_sends_nothing() {
        let original = draft();
        assert_eq!(original.ac, "17");
        assert_eq!(original.passive, "");
        assert_eq!(original.abilities[3], "18");
        assert_eq!(
            original.commands(&original, EntityId::new()),
            Ok(Vec::new())
        );
    }

    #[test]
    fn only_changed_fields_are_sent() {
        let original = draft();
        let mut changed = original.clone();
        changed.max_hp = "33".to_owned();
        changed.levels[0].level = "6".to_owned();
        changed.walk = "25".to_owned();

        let edit = only_edit(
            changed
                .commands(&original, EntityId::new())
                .expect("the draft is valid"),
        );

        assert_eq!(edit.hp_max, Some(33));
        assert_eq!(edit.levels.expect("levels changed")[0].level, 6);
        let speed = edit.speed.expect("the speed changed");
        assert_eq!((speed.walk_ft, speed.fly_ft), (25, Some(60)));
        assert_eq!(edit.abilities, None);
        assert_eq!(edit.saves, None);
    }

    #[test]
    fn an_emptied_armor_class_goes_back_to_the_computed_value() {
        let original = draft();
        let mut changed = original.clone();
        changed.ac = " ".to_owned();
        changed.passive = "14".to_owned();

        let commands = changed
            .commands(&original, EntityId::new())
            .expect("the draft is valid");

        assert!(matches!(
            commands.as_slice(),
            [
                CommandDto::SetOverride { value: None, .. },
                CommandDto::SetOverride {
                    value: Some(OverrideValue::Int(14)),
                    ..
                },
            ]
        ));
    }

    #[test]
    fn a_bad_field_names_itself() {
        let original = draft();
        for (change, label) in [
            (
                (|draft| draft.max_hp = "0".to_owned()) as fn(&mut SheetDraft),
                "max HP",
            ),
            (|draft| draft.abilities[1] = "x".to_owned(), "DEX"),
            (|draft| draft.exhaustion = "7".to_owned(), "exhaustion"),
            (|draft| draft.name = " ".to_owned(), "name"),
            (|draft| draft.ac = "high".to_owned(), "ac"),
        ] {
            let mut changed = original.clone();
            change(&mut changed);
            let message = changed
                .commands(&original, EntityId::new())
                .expect_err("the draft is not valid");
            assert!(message.contains(label), "{message}");
        }
    }

    #[test]
    fn a_page_checks_its_text_against_the_shown_revision() {
        let stored = PageDraft {
            name: "Plot".to_owned(),
            text: Some("old".to_owned()),
            rev: 3,
        };
        let changed = PageDraft {
            name: "Plot twist".to_owned(),
            text: Some("new".to_owned()),
            rev: 3,
        };

        let commands = changed
            .commands(&stored, EntityId::new(), 5)
            .expect("the draft is valid");

        assert!(matches!(
            commands.as_slice(),
            [
                CommandDto::EditText {
                    expected_rev: Some(5),
                    ..
                },
                CommandDto::RenameEntity { .. },
            ]
        ));
        assert_eq!(stored.commands(&stored, EntityId::new(), 5), Ok(Vec::new()));
    }
}
