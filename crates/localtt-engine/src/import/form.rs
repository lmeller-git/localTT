//! The fields of the official form, under the names its makers gave them.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};

use localtt_core::types::Ability;

/// A lone number up to this is a modifier and not a score.
pub(super) const HIGHEST_LONE_MODIFIER: i32 = 5;

/// The boxes of one ability.
#[derive(Clone, Copy)]
pub(super) struct AbilityRow {
    pub(super) ability: Ability,
    pub(super) score: &'static str,
    pub(super) modifier: &'static str,
    pub(super) save: &'static str,
    pub(super) save_circle: &'static str,
}

const fn ability(ability: Ability, fields: [&'static str; 4]) -> AbilityRow {
    let [score, modifier, save, save_circle] = fields;
    AbilityRow {
        ability,
        score,
        modifier,
        save,
        save_circle,
    }
}

pub(super) const ABILITIES: [AbilityRow; 6] = [
    ability(
        Ability::Strength,
        ["STR", "STRmod", "ST Strength", "Check Box 11"],
    ),
    ability(
        Ability::Dexterity,
        ["DEX", "DEXmod", "ST Dexterity", "Check Box 18"],
    ),
    ability(
        Ability::Constitution,
        ["CON", "CONmod", "ST Constitution", "Check Box 19"],
    ),
    ability(
        Ability::Intelligence,
        ["INT", "INTmod", "ST Intelligence", "Check Box 20"],
    ),
    ability(
        Ability::Wisdom,
        ["WIS", "WISmod", "ST Wisdom", "Check Box 21"],
    ),
    ability(
        Ability::Charisma,
        ["CHA", "CHamod", "ST Charisma", "Check Box 22"],
    ),
];

/// The skill boxes in alphabetical order.
pub(super) const SKILL_FIELDS: [&str; 18] = [
    "Acrobatics",
    "Animal",
    "Arcana",
    "Athletics",
    "Deception",
    "History",
    "Insight",
    "Intimidation",
    "Investigation",
    "Medicine",
    "Nature",
    "Perception",
    "Performance",
    "Persuasion",
    "Religion",
    "SleightofHand",
    "Stealth",
    "Survival",
];

/// The circle beside the skill at `index` of [`SKILL_FIELDS`].
pub(super) fn skill_circle(index: usize) -> String {
    format!("Check Box {}", 23 + index)
}

pub(super) const DEATH_SUCCESSES: [&str; 3] = ["Check Box 12", "Check Box 13", "Check Box 14"];
pub(super) const DEATH_FAILURES: [&str; 3] = ["Check Box 15", "Check Box 16", "Check Box 17"];

/// The boxes of one line of the attack table.
#[derive(Clone, Copy)]
pub(super) struct WeaponRow {
    pub(super) name: &'static str,
    pub(super) bonus: &'static str,
    pub(super) damage: &'static str,
}

pub(super) const WEAPONS: [WeaponRow; 3] = [
    WeaponRow {
        name: "Wpn Name",
        bonus: "Wpn1 AtkBonus",
        damage: "Wpn1 Damage",
    },
    WeaponRow {
        name: "Wpn Name 2",
        bonus: "Wpn2 AtkBonus",
        damage: "Wpn2 Damage",
    },
    WeaponRow {
        name: "Wpn Name 3",
        bonus: "Wpn3 AtkBonus",
        damage: "Wpn3 Damage",
    },
];

/// The box for the slots of `level`, 1 to 9.
pub(super) fn slot_field(name: &str, level: u8) -> String {
    format!("{name} {}", 18 + level)
}

/// The numbers of the spell lines and of the circles beside them, from the top
/// of the page down. Index 0 holds the cantrips, which have no circles.
type SpellLines = (&'static [Numbers], &'static [Numbers]);
type Numbers = RangeInclusive<u32>;

const SPELL_LINES: [SpellLines; 10] = [
    (&[1014..=1014, 1016..=1022], &[]),
    (
        &[1015..=1015, 1023..=1033],
        &[251..=251, 309..=309, 3010..=3019],
    ),
    (
        &[1046..=1046, 1034..=1045],
        &[313..=313, 310..=310, 3020..=3030],
    ),
    (
        &[1048..=1048, 1047..=1047, 1049..=1059],
        &[315..=315, 314..=314, 3031..=3041],
    ),
    (
        &[1061..=1061, 1060..=1060, 1062..=1072],
        &[317..=317, 316..=316, 3042..=3052],
    ),
    (
        &[1074..=1074, 1073..=1073, 1075..=1081],
        &[319..=319, 318..=318, 3053..=3059],
    ),
    (
        &[1083..=1083, 1082..=1082, 1084..=1090],
        &[321..=321, 320..=320, 3060..=3066],
    ),
    (
        &[1092..=1092, 1091..=1091, 1093..=1099],
        &[323..=323, 322..=322, 3067..=3073],
    ),
    (
        &[10101..=10101, 10100..=10100, 10102..=10106],
        &[325..=325, 324..=324, 3074..=3078],
    ),
    (
        &[
            10108..=10108,
            10107..=10107,
            10109..=10109,
            101_010..=101_013,
        ],
        &[327..=327, 326..=326, 3079..=3083],
    ),
];

/// What is filled in on a form: its text boxes and its ticked circles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormFields {
    text: BTreeMap<String, String>,
    checked: BTreeSet<String>,
}

impl FormFields {
    /// Adds a text box, empty or not. Spaces in `name` are not significant: the
    /// official form has stray ones.
    #[inline]
    pub fn set_text(&mut self, name: &str, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.text.insert(field_name(name), text.trim().to_owned());
    }

    /// Adds a ticked circle.
    #[inline]
    pub fn check(&mut self, name: &str) {
        self.checked.insert(field_name(name));
    }

    /// Whether these are the fields of the official 2014 sheet.
    pub(super) fn is_official_sheet(&self) -> bool {
        [
            "CharacterName",
            "ClassLevel",
            "CHamod",
            "ProficienciesLang",
            "SpellSaveDC 2",
        ]
        .iter()
        .all(|field| self.text.contains_key(*field))
    }

    /// Takes the text out of a box; empty when there is none.
    pub(super) fn take(&mut self, name: &str) -> String {
        self.text.remove(name).unwrap_or_default()
    }

    pub(super) fn is_empty(&self, name: &str) -> bool {
        self.text.get(name).is_none_or(String::is_empty)
    }

    /// Takes out what is left in the filled boxes.
    pub(super) fn drain(&mut self) -> impl Iterator<Item = (String, String)> + use<> {
        std::mem::take(&mut self.text)
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
    }

    pub(super) fn checked(&self, name: &str) -> bool {
        self.checked.contains(name)
    }

    pub(super) fn count_checked(&self, names: [&str; 3]) -> u8 {
        names
            .into_iter()
            .map(|name| u8::from(self.checked(name)))
            .sum()
    }

    /// Whether any save or skill is ticked.
    pub(super) fn any_proficiency(&self) -> bool {
        let saves = ABILITIES.iter().any(|row| self.checked(row.save_circle));
        saves || (0..SKILL_FIELDS.len()).any(|index| self.checked(&skill_circle(index)))
    }

    /// Takes out the spells: level, name, and whether the circle is ticked.
    pub(super) fn take_spells(&mut self) -> Vec<(u8, String, bool)> {
        let mut spells = Vec::new();
        for (level, (lines, circles)) in (0_u8..).zip(SPELL_LINES) {
            let mut circles = circles.iter().cloned().flatten();
            for line in lines.iter().cloned().flatten() {
                let circle = circles.next();
                let name = self.take(&format!("Spells {line}"));
                if !name.is_empty() {
                    let ticked =
                        circle.is_some_and(|circle| self.checked(&format!("Check Box {circle}")));
                    spells.push((level, name, ticked));
                }
            }
        }
        spells
    }
}

fn field_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spell_line_above_the_cantrips_has_a_circle() {
        let mut lines = BTreeSet::new();
        let mut circles = BTreeSet::new();
        for (level, (names, ticks)) in SPELL_LINES.into_iter().enumerate() {
            let names: Vec<_> = names.iter().cloned().flatten().collect();
            let ticks: Vec<_> = ticks.iter().cloned().flatten().collect();
            assert_eq!(names.len(), [8, 12, 13, 13, 13, 9, 9, 9, 7, 7][level]);
            if level > 0 {
                assert_eq!(names.len(), ticks.len(), "level {level}");
            }
            lines.extend(names);
            circles.extend(ticks);
        }
        assert_eq!(lines.len(), 100, "no line is listed twice");
        assert_eq!(circles.len(), 92, "no circle is listed twice");
    }

    #[test]
    fn stray_spaces_and_line_ends_do_not_matter() {
        let mut fields = FormFields::default();
        fields.set_text("SpellSaveDC  2 ", " one\r\ntwo\rthree \n");
        assert_eq!(fields.take("SpellSaveDC 2"), "one\ntwo\nthree");
        assert_eq!(fields.take("SpellSaveDC 2"), "", "a box is taken once");
    }
}
