//! Gear, tools and equipment packs.
//!
//! The pinned dataset has neither. A later revision of Open5e lists the gear of
//! the same document in `Item.json` and its groups in `ItemSet.json`; what is in
//! a pack stands in the rule `Equipment Packs`.

use std::{collections::BTreeMap, path::Path};

use localtt_core::types::{Coins, ItemKind};
use localtt_engine::content::{ItemFacts, Supply};
use serde_json::{Value, json};

use crate::reference::{
    import::{ImportError, open5e::read_records, supplies::Names},
    measures::cost,
};

/// The categories that are gear, with whether a weight of zero says that there
/// is none rather than that nobody wrote it down.
const CATEGORIES: [(&str, bool); 10] = [
    ("adventuring-gear", true),
    ("ammunition", true),
    ("land-vehicle", true),
    ("poison", true),
    ("ring", true),
    ("rod", true),
    ("staff", true),
    ("tools", true),
    ("wand", true),
    ("waterborne-vehicle", false),
];

/// The sets that the rules ask for as a group, with the name they use.
const GROUPS: [(&str, &str); 6] = [
    ("arcane-focuses", "arcane focus"),
    ("artisans-tools", "artisan's tools"),
    ("druidic-focuses", "druidic focus"),
    ("gaming-sets", "gaming set"),
    ("holy-symbols", "holy symbol"),
    ("musical-instruments", "musical instrument"),
];

/// One piece of gear on its way into the catalog.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Gear {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) kind: ItemKind,
    pub(super) weight_oz: Option<i32>,
    pub(super) value: Option<Coins>,
    pub(super) facts: ItemFacts,
    /// The source fields that are kept as they are.
    pub(super) source: Value,
}

/// Reads the gear in `dir`.
pub(super) fn read_gear(dir: &Path) -> Result<Vec<Gear>, ImportError> {
    let sets = read_records(dir, "ItemSet")?;
    let mut groups = BTreeMap::new();
    for (set, group) in GROUPS {
        let members = sets
            .iter()
            .filter(|record| record["pk"] == set)
            .filter_map(|record| record["fields"]["items"].as_array())
            .flatten()
            .filter_map(Value::as_str)
            // The source counts two kits among the tools of artisans.
            .filter(|key| !key.ends_with("-kit"));
        groups.extend(members.map(|key| (key.to_owned(), group)));
    }
    let records = read_records(dir, "Item")?;
    let names: Vec<&str> = records
        .iter()
        .filter_map(|record| record["fields"]["name"].as_str())
        .collect();
    let gear = records.iter().filter_map(|record| {
        let fields = &record["fields"];
        let name = fields["name"].as_str()?;
        let category = fields["category"].as_str()?;
        let (_, weighed) = CATEGORIES.iter().find(|(known, _)| *known == category)?;
        // "Acid" stands beside "Acid (vial)", with the same text.
        let shorter = format!("{name} (");
        if names.iter().any(|other| other.starts_with(&shorter)) {
            return None;
        }
        let number = |key: &str| fields[key].as_str().and_then(thousandths);
        let weight = number("weight").filter(|weight| *weighed || *weight > 0);
        let group = record["pk"].as_str().and_then(|key| groups.get(key));
        Some(Gear {
            name: name.to_owned(),
            description: fields["desc"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            kind: ItemKind::Gear,
            weight_oz: weight.map(|weight| (weight * 16 + 500) / 1000),
            value: number("cost").map(|gold| coins(gold / 10)),
            facts: ItemFacts {
                group: group.map(|group| (*group).to_owned()).unwrap_or_default(),
                contents: Vec::new(),
            },
            source: json!({ "category": category }),
        })
    });
    Ok(gear.collect())
}

/// Reads the packs out of the rule that lists them, a paragraph for each:
/// `Explorer's Pack (10 gp). Includes a backpack, ...`.
pub(super) fn packs(rule: &str, names: &Names) -> Vec<Gear> {
    rule.lines()
        .filter_map(|line| {
            let line = line.replace('*', "");
            let (name, rest) = line.split_once(" (")?;
            let (price, text) = rest.split_once("). ")?;
            let list = text.strip_prefix("Includes ")?;
            let (inside, outside) = list.split_once(". ").unwrap_or((list, ""));
            let strapped = outside
                .strip_prefix("The pack also has ")
                .and_then(|text| text.split_once(" strapped"))
                .map(|(rope, _)| rope);
            let contents: Vec<Supply> = names
                .list(inside)
                .into_iter()
                .chain(strapped.iter().flat_map(|rope| names.list(rope)))
                .collect();
            Some(Gear {
                name: name.trim().to_owned(),
                description: text.trim().to_owned(),
                kind: ItemKind::Gear,
                weight_oz: None,
                value: cost(price),
                facts: ItemFacts {
                    group: "equipment pack".to_owned(),
                    contents,
                },
                source: json!({ "category": "equipment-pack" }),
            })
        })
        .collect()
}

/// Reads `0.075` as 75.
fn thousandths(raw: &str) -> Option<i32> {
    let (whole, part) = raw.split_once('.').unwrap_or((raw, ""));
    let part = format!("{part:0<3}");
    let whole: i32 = whole.parse().ok()?;
    let part: i32 = part.get(..3)?.parse().ok()?;
    whole.checked_mul(1000)?.checked_add(part)
}

/// A price in copper as the coins people write: gold, then silver, then copper.
fn coins(copper: i32) -> Coins {
    Coins {
        gp: copper / 100,
        sp: copper % 100 / 10,
        cp: copper % 10,
        ..Coins::default()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::reference::import::supplies::tests::entries;

    fn item(key: &str, name: &str, category: &str, measures: (&str, &str)) -> Value {
        json!({
            "pk": key,
            "fields": {
                "name": name,
                "category": category,
                "desc": format!("{name}.\n"),
                "cost": measures.0,
                "weight": measures.1,
            },
        })
    }

    fn gear(items: &Value) -> Vec<Gear> {
        let dir = TempDir::new().expect("a temp dir");
        let sets = json!([
            { "pk": "artisans-tools", "fields": { "items": ["a_smiths-tools", "a_forgery-kit"] } },
            { "pk": "light-armor", "fields": { "items": ["a_torch"] } },
        ]);
        for (name, value) in [("Item", items), ("ItemSet", &sets)] {
            let path = dir.path().join(format!("{name}.json"));
            fs::write(path, value.to_string()).expect("a dataset file");
        }
        read_gear(dir.path()).expect("the gear reads")
    }

    #[test]
    fn gear_keeps_its_price_weight_and_group() {
        let gear = gear(&json!([
            item(
                "a_smiths-tools",
                "Smith's Tools",
                "tools",
                ("20.00", "8.000")
            ),
            item("a_forgery-kit", "Forgery Kit", "tools", ("15.00", "5.000")),
            item("a_torch", "Torch", "adventuring-gear", ("0.01", "1.000")),
            item("a_arrow", "Arrow", "ammunition", ("0.05", "0.050")),
            item("a_lamp", "Lamp", "adventuring-gear", ("1.50", "0.000")),
            item(
                "a_ship",
                "Rowboat",
                "waterborne-vehicle",
                ("50.00", "0.000")
            ),
        ]));

        let [tools, kit, torch, arrow, lamp, ship] = &gear[..] else {
            panic!("six items, got {gear:?}");
        };
        assert_eq!(tools.facts.group, "artisan's tools");
        assert_eq!((tools.weight_oz, tools.value), (Some(128), cost("20 gp")));
        assert_eq!(tools.description, "Smith's Tools.");
        assert_eq!(kit.facts.group, "");
        assert_eq!((torch.weight_oz, torch.value), (Some(16), cost("1 cp")));
        assert_eq!((arrow.weight_oz, arrow.value), (Some(1), cost("5 cp")));
        let price = Coins {
            gp: 1,
            sp: 5,
            ..Coins::default()
        };
        assert_eq!((lamp.weight_oz, lamp.value), (Some(0), Some(price)));
        assert_eq!(ship.weight_oz, None);
    }

    #[test]
    fn other_categories_and_doubles_stay_out() {
        let gear = gear(&json!([
            item("a_acid", "Acid", "adventuring-gear", ("25.00", "1.000")),
            item(
                "a_acid-vial",
                "Acid (vial)",
                "adventuring-gear",
                ("25.00", "1.000")
            ),
            item("a_cow", "Cow", "trade-good", ("10.00", "1000.000")),
            item("a_club", "Club", "weapon", ("0.10", "2.000")),
        ]));

        let names: Vec<&str> = gear.iter().map(|gear| gear.name.as_str()).collect();
        assert_eq!(names, ["Acid (vial)"]);
    }

    #[test]
    fn a_pack_lists_its_contents_and_the_rope_outside() {
        let names = Names::new(&entries(&[
            ("Backpack", ""),
            ("Rope, Hempen (50 feet)", ""),
            ("Torch", ""),
        ]));
        let packs = packs(
            "The contents of these packs are listed here.\n\n\
             *Explorer's Pack (10 gp).* Includes a backpack, 10 torches, and a sock. The pack \
             also has 50 feet of hempen rope strapped to the side of it.\n",
            &names,
        );

        let [pack] = &packs[..] else {
            panic!("one pack, got {packs:?}");
        };
        assert_eq!(pack.name, "Explorer's Pack");
        assert_eq!(pack.value, cost("10 gp"));
        assert!(pack.description.starts_with("Includes a backpack"));
        let contents: Vec<(&str, u16)> = pack
            .facts
            .contents
            .iter()
            .map(|supply| (supply.name.as_str(), supply.count))
            .collect();
        assert_eq!(
            contents,
            [
                ("Backpack", 1),
                ("Torch", 10),
                ("Sock", 1),
                ("Rope, Hempen (50 feet)", 1),
            ]
        );
    }

    #[test]
    fn odd_numbers_are_unknown() {
        assert_eq!(thousandths("1"), Some(1000));
        assert_eq!(thousandths("0.075"), Some(75));
        assert_eq!(thousandths("many"), None);
    }
}
