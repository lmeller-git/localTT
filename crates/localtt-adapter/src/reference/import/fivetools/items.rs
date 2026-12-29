//! Items, and the variants that turn an ordinary one into a magic one.

use localtt_core::types::{
    ArmorProperties,
    Coins,
    DamageType,
    Ext,
    InlineItem,
    ItemKind,
    ItemProperties,
    ShieldProperties,
    WeaponCategory,
    WeaponProperties,
    WeaponTag,
};
use localtt_engine::{
    content::{ContentData, ContentKind, ItemFacts, Supply},
    dice,
};
use serde_json::Value;

use crate::reference::import::{
    fivetools::{
        library::{Library, field},
        spells::capitalized,
        tags::plain,
        text::{Writer, joined},
    },
    open5e::Mapped,
};

/// What the letters for the type of an item mean, and the group by which the
/// rules ask for such an item.
const TYPES: [(&str, &str, &str); 25] = [
    ("$", "Treasure", ""),
    ("$A", "Art object", ""),
    ("$C", "Coins", ""),
    ("$G", "Gemstone", ""),
    ("A", "Ammunition", ""),
    ("AF", "Ammunition", ""),
    ("AT", "Artisan's tools", "artisan's tools"),
    ("EXP", "Explosive", ""),
    ("FD", "Food and drink", ""),
    ("G", "Adventuring gear", ""),
    ("GS", "Gaming set", "gaming set"),
    ("HA", "Heavy armor", "heavy armor"),
    ("INS", "Instrument", "musical instrument"),
    ("LA", "Light armor", "light armor"),
    ("M", "Melee weapon", ""),
    ("MA", "Medium armor", "medium armor"),
    ("MNT", "Mount", ""),
    ("P", "Potion", ""),
    ("R", "Ranged weapon", ""),
    ("RD", "Rod", ""),
    ("RG", "Ring", ""),
    ("S", "Shield", "shield"),
    ("SC", "Scroll", ""),
    ("SCF", "Spellcasting focus", ""),
    ("T", "Tools", ""),
];

const DAMAGE_TYPES: [(&str, DamageType); 13] = [
    ("A", DamageType::Acid),
    ("B", DamageType::Bludgeoning),
    ("C", DamageType::Cold),
    ("F", DamageType::Fire),
    ("I", DamageType::Poison),
    ("L", DamageType::Lightning),
    ("N", DamageType::Necrotic),
    ("O", DamageType::Force),
    ("P", DamageType::Piercing),
    ("R", DamageType::Radiant),
    ("S", DamageType::Slashing),
    ("T", DamageType::Thunder),
    ("Y", DamageType::Psychic),
];

const TAGS: [(&str, WeaponTag); 11] = [
    ("2H", WeaponTag::TwoHanded),
    ("A", WeaponTag::Ammunition),
    ("AF", WeaponTag::Ammunition),
    ("F", WeaponTag::Finesse),
    ("H", WeaponTag::Heavy),
    ("L", WeaponTag::Light),
    ("LD", WeaponTag::Loading),
    ("R", WeaponTag::Reach),
    ("S", WeaponTag::Special),
    ("T", WeaponTag::Thrown),
    ("V", WeaponTag::Versatile),
];

/// The code without the source that it can have, as in `L|XPHB`.
fn code(value: &Value) -> &str {
    let text = value.as_str().unwrap_or(field(value, "uid"));
    text.split('|').next().unwrap_or_default()
}

/// An item.
pub(super) fn item(library: &Library, record: &Value) -> Mapped {
    let writer = Writer::new(library);
    let mut notes = Vec::new();
    let kind_code = code(&record["type"]);
    let known = TYPES.iter().find(|(letters, ..)| *letters == kind_code);
    let is_weapon = record["weapon"] == true || matches!(kind_code, "M" | "R");
    let is_armor = record["armor"] == true || matches!(kind_code, "LA" | "MA" | "HA");
    let rarity = field(record, "rarity");
    let is_magic = record["wondrous"] == true || !matches!(rarity, "" | "none" | "unknown");
    let kind = match (is_weapon, is_armor, kind_code) {
        (true, ..) => ItemKind::Weapon,
        (_, true, _) => ItemKind::Armor,
        (_, _, "S") => ItemKind::Shield,
        _ if is_magic => ItemKind::Wondrous,
        _ => ItemKind::Gear,
    };
    let properties = match kind {
        ItemKind::Weapon => Some(ItemProperties::Weapon(weapon(record, &mut notes))),
        ItemKind::Armor => armor(record, kind_code, &mut notes),
        ItemKind::Shield => Some(ItemProperties::Shield(ShieldProperties {
            ac_bonus: whole(&record["ac"]).unwrap_or(2) + bonus(&record["bonusAc"]),
        })),
        ItemKind::Wondrous | ItemKind::Gear | ItemKind::Other => None,
    };
    let special = special_properties(library, record);
    let text = [
        head(library, record, known.map(|(_, name, _)| *name)),
        filled(&writer.text(&record["entries"], 4), record),
        special,
    ];
    let group = known.map_or("", |(_, _, group)| group);
    let facts = ItemFacts {
        group: if is_magic {
            String::new()
        } else {
            group.to_owned()
        },
        contents: contents(&record["packContents"]),
    };
    let description = joined(text.into_iter(), "\n\n");
    let name = field(record, "name").to_owned();
    Mapped {
        kind: ContentKind::Item,
        description: description.clone(),
        data: ContentData::Item(InlineItem {
            name: name.clone(),
            description,
            kind,
            requires_attunement: is_attuned(&record["reqAttune"]),
            weight_oz: weight(&record["weight"]),
            value: record["value"].as_u64().map(coins),
            properties,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::default(),
        }),
        name,
        item: facts,
        notes,
    }
}

/// A variant such as a weapon of a certain metal: one entry that says which
/// items it is for, because these are in other books.
pub(super) fn variant(library: &Library, record: &Value) -> Mapped {
    let mut merged = record.clone();
    let inherits = record["inherits"].as_object();
    if let Some(merged) = merged.as_object_mut() {
        for (key, value) in inherits.into_iter().flatten() {
            merged.entry(key.clone()).or_insert_with(|| value.clone());
        }
        // The type only says that it is a variant.
        merged.remove("type");
    }
    let requires = record["requires"].as_array().into_iter().flatten();
    let kinds: Vec<String> = requires
        .filter_map(Value::as_object)
        .flat_map(|needs| needs.iter().map(|(key, value)| base(key, value)))
        .filter(|kind| !kind.is_empty())
        .collect();
    let has = |words: &[&str]| {
        let mut kinds = kinds.iter();
        kinds.any(|kind| words.iter().any(|word| kind.contains(word)))
    };
    let kind = if has(&["weapon", "sword", "axe", "bow"]) {
        ItemKind::Weapon
    } else if has(&["armor"]) {
        ItemKind::Armor
    } else if has(&["shield"]) {
        ItemKind::Shield
    } else {
        ItemKind::Wondrous
    };
    let mut entry = item(library, &merged);
    let mut kinds = kinds;
    kinds.dedup();
    if !kinds.is_empty() {
        let text = format!("*A variant of: {}*\n\n", kinds.join(", "));
        entry.description.insert_str(0, &text);
    }
    if let ContentData::Item(item) = &mut entry.data {
        item.kind = kind;
        item.properties = None;
        item.description.clone_from(&entry.description);
    }
    entry
}

/// The kind of item that a variant asks for.
fn base(key: &str, value: &Value) -> String {
    match (key, value) {
        ("type", _) => {
            let known = TYPES.iter().find(|(letters, ..)| *letters == code(value));
            known.map_or_else(String::new, |(_, name, _)| name.to_lowercase())
        }
        ("name", _) => value.as_str().unwrap_or_default().to_lowercase(),
        ("weaponCategory", Value::String(kind)) => format!("{kind} weapon"),
        (kind, Value::Bool(true)) => kind.to_owned(),
        _ => String::new(),
    }
}

fn whole(value: &Value) -> Option<i32> {
    let number = value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())?;
    i32::try_from(number).ok()
}

/// The number in `+1`; zero without one.
fn bonus(value: &Value) -> i32 {
    whole(value).unwrap_or(0)
}

fn weapon(record: &Value, notes: &mut Vec<String>) -> WeaponProperties {
    let mut dice_in = |key: &str| {
        let written = plain(field(record, key));
        if written.is_empty() {
            return None;
        }
        let read = dice::parse(&written).ok();
        if read.is_none() {
            notes.push(format!("its damage {written:?} did not read"));
        }
        read
    };
    let damage = dice_in("dmg1");
    let versatile_damage = dice_in("dmg2");
    let codes = record["property"].as_array().into_iter().flatten();
    let mut tags: Vec<WeaponTag> = Vec::new();
    for wanted in codes.map(code) {
        let known = TAGS.iter().find(|(letters, _)| *letters == wanted);
        if let Some((_, tag)) = known.filter(|(_, tag)| !tags.contains(tag)) {
            tags.push(*tag);
        }
    }
    let range_ft = field(record, "range")
        .split_once('/')
        .and_then(|(near, far)| Some((near.trim().parse().ok()?, far.trim().parse().ok()?)));
    let damage_type = field(record, "dmgType");
    WeaponProperties {
        category: match field(record, "weaponCategory") {
            "simple" => Some(WeaponCategory::Simple),
            "martial" => Some(WeaponCategory::Martial),
            _ => None,
        },
        damage,
        damage_type: DAMAGE_TYPES
            .iter()
            .find(|(letter, _)| *letter == damage_type)
            .map(|(_, damage)| *damage),
        range_ft,
        versatile_damage,
        tags,
        bonus: bonus(&record["bonusWeapon"]),
    }
}

fn armor(record: &Value, code: &str, notes: &mut Vec<String>) -> Option<ItemProperties> {
    let Some(base_ac) = whole(&record["ac"]) else {
        notes.push("it has no armor class of its own".to_owned());
        return None;
    };
    Some(ItemProperties::Armor(ArmorProperties {
        base_ac: base_ac + bonus(&record["bonusAc"]),
        max_dex_bonus: match code {
            "LA" => None,
            "HA" => Some(0),
            _ => Some(2),
        },
        stealth_disadvantage: record["stealth"] == true,
        strength_requirement: whole(&record["strength"]),
    }))
}

/// `*Melee weapon (longsword), rare (requires attunement by a bard)*`.
fn head(library: &Library, record: &Value, kind: Option<&str>) -> String {
    let own_type = || {
        let types = library.all("itemType").iter();
        let mut own = types.filter(|kind| field(kind, "abbreviation") == code(&record["type"]));
        own.find_map(|kind| kind["name"].as_str())
    };
    let kind = kind
        .or_else(own_type)
        .or((record["wondrous"] == true).then_some("Wondrous item"));
    let base = field(record, "baseItem").split('|').next().unwrap_or("");
    let kind = kind.unwrap_or_default();
    let kind = match (kind.is_empty(), base.is_empty()) {
        (_, true) => kind.to_owned(),
        (true, false) => capitalized(base),
        (false, false) => format!("{kind} ({})", base.to_lowercase()),
    };
    let rarity = match field(record, "rarity") {
        "none" => "",
        "unknown" => "unknown rarity",
        rarity => rarity,
    };
    let attunement = match &record["reqAttune"] {
        Value::Bool(true) => "(requires attunement)".to_owned(),
        Value::String(by) if by == "optional" => "(attunement optional)".to_owned(),
        Value::String(by) => format!("(requires attunement {})", plain(by)),
        _ => String::new(),
    };
    let head = joined([kind, rarity.to_owned()].into_iter(), ", ");
    let head = joined([head, attunement].into_iter(), " ");
    if head.is_empty() {
        return head;
    }
    format!("*{}*", capitalized(&head))
}

/// The text with the numbers of the item in place of `{=bonusWeapon}`.
fn filled(text: &str, record: &Value) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{=") {
        let Some((key, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        // What follows a stroke only says how to write it.
        let key = key.split('/').next().unwrap_or_default();
        match &record[key] {
            Value::String(value) => out.push_str(value),
            Value::Number(value) => out.push_str(&value.to_string()),
            _ => out.push_str("..."),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn is_attuned(value: &Value) -> bool {
    match value {
        Value::Bool(needed) => *needed,
        Value::String(by) => by != "optional",
        _ => false,
    }
}

/// The texts of the weapon properties that only this file has.
fn special_properties(library: &Library, record: &Value) -> String {
    let codes = record["property"].as_array().into_iter().flatten();
    let texts = codes.filter_map(|value| {
        let wanted = code(value);
        let mut all = library.all("itemProperty").iter();
        let own = all.find(|one| field(one, "abbreviation") == wanted)?;
        Some(Writer::new(library).text(&own["entries"], 7))
    });
    joined(texts, "\n\n")
}

/// Pounds, with a fraction, as ounces.
fn weight(value: &Value) -> Option<i32> {
    let ounces = (value.as_f64()? * 16.0).round();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the range is checked before"
    )]
    (0.0..=1_000_000.0)
        .contains(&ounces)
        .then_some(ounces as i32)
}

/// An amount in copper pieces as gold, silver and copper.
pub(super) fn coins(copper: u64) -> Coins {
    let part = |amount: u64| i32::try_from(amount).unwrap_or(i32::MAX);
    Coins {
        cp: part(copper % 10),
        sp: part(copper / 10 % 10),
        ep: 0,
        gp: part(copper / 100),
        pp: 0,
    }
}

/// What is in an equipment pack.
fn contents(list: &Value) -> Vec<Supply> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|one| {
        let written = one.as_str().unwrap_or(match field(one, "item") {
            "" => field(one, "special"),
            item => item,
        });
        let name = written.split('|').next().unwrap_or_default();
        let count = one["quantity"].as_u64().unwrap_or(1);
        (!name.is_empty()).then(|| Supply {
            name: capitalized(name),
            count: u16::try_from(count).unwrap_or(u16::MAX),
            any: false,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn library() -> Library {
        let file = json!({
            "itemProperty": [{ "abbreviation": "Hk", "entries": [
                { "name": "Hooked", "entries": ["It pulls."] },
            ] }],
            "itemType": [{ "abbreviation": "SD", "name": "Seed" }],
        });
        let mut library = Library::default();
        library.add(file.as_object().expect("a file").clone());
        library
    }

    fn read(record: Value) -> (InlineItem, Mapped) {
        let entry = item(&library(), &record);
        let ContentData::Item(item) = &entry.data else {
            panic!("{:?} is no item", entry.data);
        };
        (item.clone(), entry)
    }

    #[test]
    fn a_weapon_has_its_numbers() {
        let (item, entry) = read(json!({
            "name": "Ash Blade", "type": "M|XPHB", "rarity": "rare", "baseItem": "longsword|phb",
            "reqAttune": "by a bard", "weight": 3.5, "value": 1525,
            "weaponCategory": "martial", "dmg1": "1d8", "dmg2": "1d10", "dmgType": "S",
            "property": ["V|XPHB", "T", "Hk", { "uid": "V", "note": "x" }],
            "range": "20/60", "bonusWeapon": "+1", "entries": ["It burns."],
        }));

        assert_eq!(item.kind, ItemKind::Weapon);
        assert!(item.requires_attunement);
        assert_eq!(item.weight_oz, Some(56));
        let value = item.value.expect("a value");
        assert_eq!((value.gp, value.sp, value.cp), (15, 2, 5));
        let Some(ItemProperties::Weapon(weapon)) = item.properties else {
            panic!("no weapon");
        };
        assert_eq!(weapon.tags, [WeaponTag::Versatile, WeaponTag::Thrown]);
        assert_eq!(weapon.range_ft, Some((20, 60)));
        assert_eq!(
            (weapon.bonus, weapon.damage_type),
            (1, Some(DamageType::Slashing))
        );
        assert!(weapon.versatile_damage.is_some());
        assert_eq!(
            entry.description,
            "*Melee weapon (longsword), rare (requires attunement by a bard)*\n\nIt burns.\n\n\
             **Hooked.** It pulls."
        );
        assert_eq!(item.description, entry.description);
        assert!(entry.item.is_empty() && entry.notes.is_empty());
    }

    #[test]
    fn a_text_has_the_numbers_of_its_item() {
        let record = json!({ "bonusWeapon": "+2", "charges": 3 });

        assert_eq!(
            filled(
                "{=bonusWeapon} to hit, {=charges/v} charges, {=none}",
                &record
            ),
            "+2 to hit, 3 charges, ..."
        );
        assert_eq!(filled("a {=broken", &record), "a {=broken");
    }

    #[test]
    fn armor_and_shields_protect() {
        let (plate, entry) = read(json!({
            "name": "Plate", "type": "HA", "rarity": "none", "ac": 18, "strength": "15", "stealth": true,
        }));
        let (vest, _) = read(json!({ "name": "Vest", "type": "LA", "ac": 11, "bonusAc": "+1" }));
        let (coat, _) = read(json!({ "name": "Coat", "type": "MA", "ac": 14 }));
        let (shield, _) = read(json!({ "name": "Wall", "type": "S", "ac": 2, "bonusAc": "+2" }));
        let (odd, notes) = read(json!({ "name": "Odd", "type": "MA" }));

        let limits = |item: &InlineItem| match &item.properties {
            Some(ItemProperties::Armor(armor)) => (armor.base_ac, armor.max_dex_bonus),
            other => panic!("{other:?} is no armor"),
        };
        assert_eq!(limits(&plate), (18, Some(0)));
        assert_eq!(limits(&vest), (12, None));
        assert_eq!(limits(&coat), (14, Some(2)));
        assert_eq!(entry.item.group, "heavy armor");
        assert_eq!(entry.description, "*Heavy armor*");
        assert_eq!(
            shield.properties,
            Some(ItemProperties::Shield(ShieldProperties { ac_bonus: 4 }))
        );
        assert_eq!(odd.properties, None);
        assert_eq!(notes.notes.len(), 1);
    }

    #[test]
    fn other_things_are_gear_or_wondrous() {
        let (seed, entry) = read(json!({ "name": "Seed", "type": "SD", "rarity": "none" }));
        let (cloak, wondrous) = read(json!({
            "name": "Cloak", "wondrous": true, "rarity": "unknown", "reqAttune": "optional",
        }));
        let (_, pack) = read(json!({ "name": "Pack", "type": "G", "packContents": [
            "rope|phb", { "item": "torch|phb", "quantity": 10 }, { "special": "a note" }, {},
        ] }));
        let (_, plain) = read(json!({ "name": "Thing" }));
        let (club, wrong) =
            read(json!({ "name": "Club", "type": "M", "dmg1": "lots", "weight": -1 }));

        assert_eq!((seed.kind, &*entry.description), (ItemKind::Gear, "*Seed*"));
        assert_eq!(cloak.kind, ItemKind::Wondrous);
        assert!(!cloak.requires_attunement);
        assert_eq!(
            wondrous.description,
            "*Wondrous item, unknown rarity (attunement optional)*"
        );
        let contents: Vec<(&str, u16)> = pack
            .item
            .contents
            .iter()
            .map(|supply| (&*supply.name, supply.count))
            .collect();
        assert_eq!(contents, [("Rope", 1), ("Torch", 10), ("A note", 1)]);
        assert_eq!(plain.description, "");
        assert_eq!((club.weight_oz, wrong.notes.len()), (None, 1));
    }

    #[test]
    fn a_variant_says_what_it_is_for() {
        let make = |requires: Value| {
            let record = json!({
                "name": "Of Ash", "type": "GV|DMG", "requires": requires,
                "inherits": { "rarity": "rare", "reqAttune": true, "entries": ["Ashen."] },
            });
            let entry = variant(&library(), &record);
            let ContentData::Item(item) = entry.data else {
                panic!("no item");
            };
            (item.kind, item.requires_attunement, entry.description)
        };

        assert_eq!(
            make(json!([{ "type": "HA" }, { "type": "MA" }])),
            (
                ItemKind::Armor,
                true,
                "*A variant of: heavy armor, medium armor*\n\n*Rare (requires attunement)*\n\nAshen."
                    .to_owned()
            )
        );
        assert_eq!(
            make(json!([{ "weaponCategory": "martial" }])).0,
            ItemKind::Weapon
        );
        assert_eq!(make(json!([{ "sword": true }])).0, ItemKind::Weapon);
        assert_eq!(make(json!([{ "name": "Shield" }])).0, ItemKind::Shield);
        assert_eq!(make(json!([{ "age": 5 }])).0, ItemKind::Wondrous);
    }
}
