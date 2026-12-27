//! Whether the weapon proficiencies written on a sheet cover a weapon (see
//! `docs/engine.md` section 3.10).
//!
//! The sheet holds them as text, so this reads what the 2014 books print and
//! says "assumed" for everything it cannot settle.

use localtt_core::types::{WeaponCategory, WeaponProperties};

/// Whether an attack counts the proficiency bonus, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponProficiency {
    /// The sheet names the weapon or its category; the bonus counts.
    Proficient,
    /// Nothing on the sheet settles it; the bonus counts.
    Assumed,
    /// The sheet lists proficiencies and none covers the weapon; the bonus
    /// does not count.
    Missing,
}

impl WeaponProficiency {
    /// The part of the proficiency bonus an attack counts.
    #[must_use]
    #[inline]
    pub const fn counted(self, bonus: i32) -> i32 {
        match self {
            Self::Proficient | Self::Assumed => bonus,
            Self::Missing => 0,
        }
    }
}

/// The weapons of the 2014 table, one word per name that tells them apart.
const TABLE: &[&str] = &[
    "battleaxe",
    "blowgun",
    "club",
    "crossbow",
    "dagger",
    "dart",
    "flail",
    "glaive",
    "greataxe",
    "greatclub",
    "greatsword",
    "halberd",
    "handaxe",
    "javelin",
    "lance",
    "longbow",
    "longsword",
    "mace",
    "maul",
    "morningstar",
    "net",
    "pike",
    "quarterstaff",
    "rapier",
    "scimitar",
    "shortbow",
    "shortsword",
    "sickle",
    "sling",
    "spear",
    "trident",
    "warhammer",
    "whip",
];

/// What one written proficiency says about a weapon.
enum Verdict {
    Covers,
    /// It is about something else.
    Other,
    /// It names single weapons, and this one is not among them.
    OtherWeapon,
    /// It may cover the weapon.
    Unclear,
}

/// Compares the written proficiencies with a weapon called `name`.
pub(super) fn read(written: &str, name: &str, weapon: &WeaponProperties) -> WeaponProficiency {
    let name = words(name);
    let mut listed = false;
    let mut unclear = false;
    for part in parts(written) {
        listed = true;
        match verdict(&part, &name, weapon.category) {
            Verdict::Covers => return WeaponProficiency::Proficient,
            Verdict::Other => {}
            Verdict::OtherWeapon => unclear |= !is_in_table(&name),
            Verdict::Unclear => unclear = true,
        }
    }
    if listed && !unclear {
        WeaponProficiency::Missing
    } else {
        WeaponProficiency::Assumed
    }
}

fn verdict(part: &[String], name: &[String], category: Option<WeaponCategory>) -> Verdict {
    let named = |word: &str| part.iter().any(|part| part == word);
    let written = match (named("simple"), named("martial")) {
        (true, false) => Some(WeaponCategory::Simple),
        (false, true) => Some(WeaponCategory::Martial),
        _ => None,
    };
    if let Some(written) = written {
        let plain = part
            .iter()
            .all(|word| matches!(word.as_str(), "simple" | "martial" | "weapon" | "all"));
        return match category {
            Some(category) if category != written => Verdict::Other,
            Some(_) if plain => Verdict::Covers,
            _ => Verdict::Unclear,
        };
    }
    if part.iter().all(|word| name.contains(word)) {
        return Verdict::Covers;
    }
    if named("none") || named("improvised") {
        return Verdict::Other;
    }
    if named("weapon") {
        return if part.iter().all(|word| word == "weapon" || word == "all") {
            Verdict::Covers
        } else {
            Verdict::Unclear
        };
    }
    if is_in_table(part) {
        Verdict::OtherWeapon
    } else {
        Verdict::Unclear
    }
}

fn is_in_table(name: &[String]) -> bool {
    name.iter().any(|word| TABLE.contains(&word.as_str()))
        || (name.iter().any(|word| word == "war") && name.iter().any(|word| word == "pick"))
        || (name.iter().any(|word| word == "light") && name.iter().any(|word| word == "hammer"))
}

/// The written proficiencies, each as its words.
fn parts(written: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    written
        .split([',', ';', '\n', '/', '&', '.'])
        .flat_map(|part| part.split(" and "))
        .map(words)
        .filter(|words| !words.is_empty())
}

/// The words of a name in lower case and in the singular.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let word = word.to_lowercase();
            if let Some(stem) = word.strip_suffix("staves") {
                return format!("{stem}staff");
            }
            match word.strip_suffix('s') {
                Some(stem) if stem.len() > 2 && !stem.ends_with('s') => stem.to_owned(),
                _ => word,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weapon(category: Option<WeaponCategory>) -> WeaponProperties {
        WeaponProperties {
            category,
            damage: None,
            damage_type: None,
            range_ft: None,
            versatile_damage: None,
            tags: Vec::new(),
            bonus: 0,
        }
    }

    const SIMPLE: Option<WeaponCategory> = Some(WeaponCategory::Simple);
    const MARTIAL: Option<WeaponCategory> = Some(WeaponCategory::Martial);

    #[test]
    fn the_written_text_settles_what_it_can() {
        use WeaponProficiency::{Assumed, Missing, Proficient};

        let wizard = "Daggers, darts, slings, quarterstaffs, light crossbows";
        let rogue = "Simple weapons, hand crossbows, longswords, rapiers, shortswords";
        for (written, name, category, expected) in [
            (
                "Simple weapons, martial weapons",
                "Longsword",
                MARTIAL,
                Proficient,
            ),
            (
                "simple and martial weapons",
                "Longsword",
                MARTIAL,
                Proficient,
            ),
            ("Simple, martial", "Net", MARTIAL, Proficient),
            ("All weapons", "Net", MARTIAL, Proficient),
            (wizard, "Dagger", SIMPLE, Proficient),
            (wizard, "Quarterstaff", SIMPLE, Proficient),
            ("Quarterstaves", "Quarterstaff", SIMPLE, Proficient),
            (wizard, "Crossbow, light", SIMPLE, Proficient),
            (rogue, "Longsword +1", MARTIAL, Proficient),
            (rogue, "Crossbow, hand", MARTIAL, Proficient),
            ("Longswords", "Longsword", None, Proficient),
            (wizard, "Longsword", MARTIAL, Missing),
            (wizard, "Mace", SIMPLE, Missing),
            (wizard, "Longsword +1", MARTIAL, Missing),
            (rogue, "Crossbow, heavy", MARTIAL, Missing),
            (rogue, "War pick", MARTIAL, Missing),
            ("Simple weapons", "Frostbrand", MARTIAL, Missing),
            (
                "Simple weapons, improvised weapons",
                "Longsword",
                MARTIAL,
                Missing,
            ),
            ("None", "Club", SIMPLE, Missing),
            ("", "Longsword", MARTIAL, Assumed),
            (" , ", "Longsword", MARTIAL, Assumed),
            ("Simple weapons", "Frostbrand", None, Assumed),
            (rogue, "Frostbrand", MARTIAL, Assumed),
            ("Elf Weapon Training", "Longsword", MARTIAL, Assumed),
            (
                "Martial weapons without heavy",
                "Longsword",
                MARTIAL,
                Assumed,
            ),
            ("Firearms", "Longsword", MARTIAL, Assumed),
        ] {
            assert_eq!(
                read(written, name, &weapon(category)),
                expected,
                "{written:?} and {name}"
            );
        }
    }

    #[test]
    fn only_a_missing_proficiency_drops_the_bonus() {
        assert_eq!(WeaponProficiency::Proficient.counted(3), 3);
        assert_eq!(WeaponProficiency::Assumed.counted(3), 3);
        assert_eq!(WeaponProficiency::Missing.counted(3), 0);
    }
}
