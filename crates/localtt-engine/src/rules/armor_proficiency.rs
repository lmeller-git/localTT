//! Whether the armor proficiencies written on a sheet cover what is worn (see
//! `docs/engine.md` section 3.5).

use localtt_core::types::{ArmorProperties, ItemProperties, Proficiencies};

use super::written::{parts, words};

/// What a proficiency can cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Light,
    Medium,
    Heavy,
    Shield,
}

impl Kind {
    const fn of(item: &ItemProperties) -> Option<Self> {
        match item {
            ItemProperties::Armor(armor) => Some(Self::of_armor(armor)),
            ItemProperties::Shield(_) => Some(Self::Shield),
            ItemProperties::Weapon(_) => None,
        }
    }

    /// Light armor adds all of Dexterity, medium a part and heavy none.
    const fn of_armor(armor: &ArmorProperties) -> Self {
        match armor.max_dex_bonus {
            None => Self::Light,
            Some(0) => Self::Heavy,
            Some(_) => Self::Medium,
        }
    }

    const fn word(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
            Self::Shield => "shield",
        }
    }
}

/// The words for kinds of armor; a part with one of them says nothing about
/// the other kinds.
const KINDS: [&str; 4] = ["light", "medium", "heavy", "shield"];

/// Words that say that there is no proficiency.
const NONE: [&str; 2] = ["none", "no"];

/// The armor of the 2014 table, one word per name that tells it apart.
const TABLE: [&str; 11] = [
    "breastplate",
    "chain",
    "hide",
    "leather",
    "padded",
    "plate",
    "ring",
    "scale",
    "splint",
    "studded",
    "mail",
];

/// Whether the sheet lists proficiencies and none covers `item`, worn as `name`.
///
/// An empty armor box counts as "none" once the weapon box is filled. Whatever
/// the text does not settle counts as proficient.
pub(super) fn is_missing(written: &Proficiencies, name: &str, item: &ItemProperties) -> bool {
    let Some(kind) = Kind::of(item) else {
        return false;
    };
    if parts(&written.armor).next().is_none() {
        return parts(&written.weapons).next().is_some();
    }
    let name = words(name);
    parts(&written.armor).all(|part| speaks_of_something_else(&part, &name, kind))
}

fn speaks_of_something_else(part: &[String], name: &[String], kind: Kind) -> bool {
    let has_any = |words: &[&str]| part.iter().any(|word| words.contains(&word.as_str()));
    let is_armor = |word: &str| matches!(word, "armor" | "armour");
    let general = |word: &String| is_armor(word) || matches!(word.as_str(), "all" | "any");
    if part.iter().all(general) {
        return kind == Kind::Shield && part.iter().any(|word| is_armor(word));
    }
    let names_it = part
        .iter()
        .all(|word| is_armor(word) || name.contains(word));
    let covers = names_it || has_any(&[kind.word()]);
    !covers && (has_any(&KINDS) || has_any(&NONE) || has_any(&TABLE))
}

#[cfg(test)]
mod tests {
    use localtt_core::types::ShieldProperties;

    use super::*;

    fn armor(max_dex_bonus: Option<i32>) -> ItemProperties {
        ItemProperties::Armor(ArmorProperties {
            base_ac: 14,
            max_dex_bonus,
            stealth_disadvantage: false,
            strength_requirement: None,
        })
    }

    /// What of leather, a breastplate, plate and a shield the text leaves out.
    fn missing(armor_text: &str, weapons: &str) -> Vec<&'static str> {
        let written = Proficiencies {
            armor: armor_text.to_owned(),
            weapons: weapons.to_owned(),
            ..Proficiencies::default()
        };
        let shield = ItemProperties::Shield(ShieldProperties { ac_bonus: 2 });
        [
            ("Leather", armor(None)),
            ("Breastplate", armor(Some(2))),
            ("Plate Mail", armor(Some(0))),
            ("Shield", shield),
        ]
        .into_iter()
        .filter(|(name, item)| is_missing(&written, name, item))
        .map(|(name, _)| name)
        .collect()
    }

    #[test]
    fn the_books_wordings_cover_their_armor() {
        let everything: [&str; 0] = [];

        assert_eq!(missing("All armor, shields", ""), everything);
        assert_eq!(
            missing("light, medium, and heavy armor; shields", ""),
            everything
        );
        assert_eq!(
            missing("Light Armor, Medium Armor, Shields", ""),
            ["Plate Mail"]
        );
        assert_eq!(
            missing("medium armor (nonmetal)", ""),
            ["Leather", "Plate Mail", "Shield"]
        );
        assert_eq!(missing("all armors", ""), ["Shield"]);
    }

    #[test]
    fn a_single_armor_covers_itself() {
        assert_eq!(
            missing("breastplate", ""),
            ["Leather", "Plate Mail", "Shield"]
        );
        assert_eq!(
            missing("leather armor", ""),
            ["Breastplate", "Plate Mail", "Shield"]
        );
    }

    #[test]
    fn an_empty_box_means_none_only_beside_a_filled_one() {
        let nothing: [&str; 0] = [];

        assert_eq!(missing("", ""), nothing);
        assert_eq!(missing("", "daggers, slings").len(), 4);
        assert_eq!(missing("none", "").len(), 4);
    }

    #[test]
    fn what_the_text_does_not_settle_counts_as_proficient() {
        let nothing: [&str; 0] = [];

        assert_eq!(missing("whatever my mentor wore", ""), nothing);
    }

    #[test]
    fn a_weapon_is_no_armor() {
        let written = Proficiencies {
            armor: "none".to_owned(),
            ..Proficiencies::default()
        };
        let weapon = ItemProperties::Weapon(localtt_core::types::WeaponProperties {
            category: None,
            damage: None,
            damage_type: None,
            range_ft: None,
            versatile_damage: None,
            tags: Vec::new(),
            bonus: 0,
        });

        assert!(!is_missing(&written, "Club", &weapon));
    }
}
