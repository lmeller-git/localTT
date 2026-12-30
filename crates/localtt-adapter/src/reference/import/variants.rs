//! The variants of magic items: a `Belt of Cloud Giant Strength`, a
//! `Longsword (+1)`.
//!
//! The pinned dataset has one entry for each group of them. A later revision of
//! Open5e lists every variant of the same document in `MagicItem.json` and says
//! which weapon or armor it is made from.

use std::path::Path;

use localtt_core::types::{InlineItem, ItemKind, ItemProperties};
use localtt_engine::content::{ContentData, ContentEntry, MAGIC_ITEM};
use serde_json::{Value, json};

use crate::reference::import::{
    ImportError,
    open5e::{corrupt, read_records, slugify},
};

/// The file with the variants.
pub(super) const FILE: &str = "MagicItem.json";

/// The group of every variant. Without one a weapon that has no bonus, such as
/// a `Vicious Weapon`, would count as "any simple weapon" for a new character.
pub(super) const GROUP: &str = MAGIC_ITEM;

/// One variant on its way into the catalog.
#[derive(Debug, PartialEq)]
pub(super) struct Variant {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) kind: ItemKind,
    pub(super) requires_attunement: bool,
    pub(super) weight_oz: Option<i32>,
    pub(super) properties: Option<ItemProperties>,
    /// The source fields that are kept as they are.
    pub(super) source: Value,
}

/// Reads the magic items in `dir` that are not among `entries`.
///
/// Whatever is made from a weapon or an armor gets what that one has.
pub(super) fn read_variants(
    dir: &Path,
    entries: &[ContentEntry],
) -> Result<Vec<Variant>, ImportError> {
    let items: Vec<(String, &InlineItem)> = entries
        .iter()
        .filter_map(|entry| match &entry.data {
            ContentData::Item(item) => Some((slugify(&entry.name), item)),
            _ => None,
        })
        .collect();
    let find = |slug: &str| {
        let found = items.iter().find(|(known, _)| known == slug);
        found.map(|(_, item)| *item)
    };
    let mut variants = Vec::new();
    for record in &read_records(dir, "MagicItem")? {
        let fields = &record["fields"];
        let name = fields["name"]
            .as_str()
            .ok_or_else(|| corrupt(FILE, "a magic item has no name".to_owned()))?;
        if find(&slugify(name)).is_some() {
            continue;
        }
        let base = match base_of(fields) {
            None => None,
            Some(key) => Some(find(&key).ok_or_else(|| {
                corrupt(FILE, format!("{name} is made from the unknown item {key}"))
            })?),
        };
        variants.push(variant(name, fields, base));
    }
    Ok(variants)
}

/// The slug of the weapon or armor that an item is made from.
fn base_of(fields: &Value) -> Option<String> {
    let key = fields["weapon"]
        .as_str()
        .or_else(|| fields["armor"].as_str())?;
    let slug = key.split_once('_').map_or(key, |(_, slug)| slug);
    // The pinned dataset calls it as the table of armor does not.
    Some(if slug == "plate" { "plate-mail" } else { slug }.to_owned())
}

fn variant(name: &str, fields: &Value, base: Option<&InlineItem>) -> Variant {
    let text = fields["desc"].as_str().unwrap_or_default();
    let text = text.replace("\r\n", "\n").trim().to_owned();
    let plus = name
        .rsplit_once(" (+")
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .and_then(|bonus| bonus.parse::<i32>().ok());
    let name = match (base, name.rsplit_once(" (")) {
        (Some(base), Some(_)) if plus.is_some() => {
            format!("{} (+{})", base.name, plus.unwrap_or_default())
        }
        (Some(base), Some((group, _))) => format!("{group} ({})", base.name),
        _ => name.to_owned(),
    };
    let description = match plus {
        Some(bonus) => plus_text(&text, bonus),
        None => text,
    };
    let bonus = plus.or_else(|| written_bonus(&description)).unwrap_or(0);
    let category = fields["category"].as_str().unwrap_or_default();
    Variant {
        kind: base.map_or(ItemKind::Wondrous, |base| base.kind),
        requires_attunement: fields["requires_attunement"].as_bool().unwrap_or_default(),
        weight_oz: base.and_then(|base| base.weight_oz),
        properties: base.and_then(|base| enchanted(base, bonus, &description)),
        source: json!({ "category": category, "rarity": fields["rarity"] }),
        name,
        description,
    }
}

/// The text that all three bonuses share, for one of them.
fn plus_text(text: &str, bonus: i32) -> String {
    text.replace(
        "You have a bonus to",
        &format!("You have a +{bonus} bonus to"),
    )
    .replace(" The bonus is determined by the weapon's rarity.", "")
}

/// The bonus of a weapon such as the `Holy Avenger`, whose text says it.
fn written_bonus(text: &str) -> Option<i32> {
    let (before, _) =
        text.split_once(" bonus to attack and damage rolls made with this magic weapon")?;
    let (_, bonus) = before.rsplit_once('+')?;
    bonus.parse().ok()
}

/// What the item it is made from can do, with the magic added.
fn enchanted(base: &InlineItem, bonus: i32, text: &str) -> Option<ItemProperties> {
    let mut properties = base.properties.clone()?;
    match &mut properties {
        ItemProperties::Weapon(weapon) => weapon.bonus = bonus,
        ItemProperties::Armor(armor)
            if text.contains("the mithral version of the armor doesn't") =>
        {
            armor.stealth_disadvantage = false;
            armor.strength_requirement = None;
        }
        ItemProperties::Armor(_) | ItemProperties::Shield(_) => {}
    }
    Some(properties)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use localtt_core::types::{ArmorProperties, WeaponProperties};
    use tempfile::TempDir;

    use super::*;
    use crate::reference::import::supplies::tests::entries;

    /// The entry `name`, made of `properties`.
    fn base(name: &str, kind: ItemKind, properties: ItemProperties) -> ContentEntry {
        let mut entry = entries(&[(name, "")]).remove(0);
        let ContentData::Item(item) = &mut entry.data else {
            panic!("the entry is an item");
        };
        item.kind = kind;
        item.weight_oz = Some(48);
        item.properties = Some(properties);
        entry
    }

    fn known() -> Vec<ContentEntry> {
        let sword = WeaponProperties {
            category: None,
            damage: None,
            damage_type: None,
            range_ft: None,
            versatile_damage: None,
            tags: Vec::new(),
            bonus: 0,
        };
        let plate = ArmorProperties {
            base_ac: 18,
            max_dex_bonus: Some(0),
            stealth_disadvantage: true,
            strength_requirement: Some(15),
        };
        let mut known = entries(&[("Belt of Giant Strength", "")]);
        known.push(base(
            "Crossbow, hand",
            ItemKind::Weapon,
            ItemProperties::Weapon(sword),
        ));
        known.push(base(
            "Plate Mail",
            ItemKind::Armor,
            ItemProperties::Armor(plate),
        ));
        known
    }

    fn read(name: &str, made_from: (&str, &str), text: &str) -> Result<Vec<Variant>, ImportError> {
        let mut fields = json!({
            "name": name,
            "desc": text,
            "category": "wondrous-item",
            "rarity": "rare",
            "requires_attunement": true,
            "weapon": null,
            "armor": null,
        });
        if !made_from.1.is_empty() {
            fields[made_from.0] = json!(made_from.1);
        }
        let dir = TempDir::new().expect("a temporary directory");
        let rows = json!([{ "pk": "x", "fields": fields }]);
        fs::write(dir.path().join(FILE), rows.to_string()).expect("the file writes");
        read_variants(dir.path(), &known())
    }

    fn one(name: &str, made_from: (&str, &str), text: &str) -> Variant {
        let mut found = read(name, made_from, text).expect("the file is fine");
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    fn bonus(variant: &Variant) -> i32 {
        match &variant.properties {
            Some(ItemProperties::Weapon(weapon)) => weapon.bonus,
            other => panic!("expected a weapon, got {other:?}"),
        }
    }

    #[test]
    fn a_weapon_with_a_bonus_is_the_weapon_and_the_bonus() {
        let bow = one(
            "Crossbow-Hand (+2)",
            ("weapon", "srd_crossbow-hand"),
            "You have a bonus to attack and damage rolls made with this magic weapon. The bonus is determined by the weapon's rarity.",
        );

        assert_eq!(bow.name, "Crossbow, hand (+2)");
        assert_eq!(
            bow.description,
            "You have a +2 bonus to attack and damage rolls made with this magic weapon."
        );
        assert_eq!((bow.kind, bow.weight_oz), (ItemKind::Weapon, Some(48)));
        assert_eq!(bonus(&bow), 2);
    }

    #[test]
    fn a_named_weapon_has_the_bonus_of_its_text() {
        let made = ("weapon", "srd_crossbow-hand");
        let text = "You gain a +3 bonus to attack and damage rolls made with this magic weapon.";
        let avenger = one("Holy Avenger (Crossbow-Hand)", made, text);
        assert_eq!(avenger.name, "Holy Avenger (Crossbow, hand)");
        assert_eq!(bonus(&avenger), 3);

        let vicious = one("Vicious Weapon (Crossbow-Hand)", made, "A 20 hurts more.");
        assert_eq!(bonus(&vicious), 0);
    }

    #[test]
    fn mithral_is_quiet_and_light() {
        let armor = |text: &str| {
            let made = one("Fine Armor (Plate)", ("armor", "srd_plate"), text);
            assert_eq!(made.name, "Fine Armor (Plate Mail)");
            match made.properties {
                Some(ItemProperties::Armor(armor)) => {
                    (armor.stealth_disadvantage, armor.strength_requirement)
                }
                other => panic!("expected an armor, got {other:?}"),
            }
        };
        assert_eq!(armor("Very hard."), (true, Some(15)));
        let mithral = "If it is loud, the mithral version of the armor doesn't.";
        assert_eq!(armor(mithral), (false, None));
    }

    #[test]
    fn a_variant_of_nothing_else_keeps_its_name_and_text() {
        let belt = one(
            "Belt of Hill Giant Strength",
            ("weapon", ""),
            "Strong.\r\nVery.",
        );
        assert_eq!(belt.name, "Belt of Hill Giant Strength");
        assert_eq!(belt.description, "Strong.\nVery.");
        assert!(belt.requires_attunement && belt.properties.is_none());
        assert_eq!(belt.kind, ItemKind::Wondrous);

        let known = read("Belt of Giant Strength", ("armor", ""), "");
        assert_eq!(known.expect("the file is fine"), []);
    }

    #[test]
    fn a_variant_of_an_unknown_weapon_is_a_broken_file() {
        let broken = read("Sun Blade (Laser)", ("weapon", "srd_laser"), "");
        assert!(matches!(broken, Err(ImportError::Corrupt { .. })));
    }
}
