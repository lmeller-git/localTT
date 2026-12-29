//! Drafts of items.

use toml::Value;

use crate::reference::import::draft::{
    Facts,
    lines::{Layout, Part, read},
    markdown,
};

const LAYOUT: Layout = Layout {
    labels: &["Weight:", "Cost:", "Price:"],
    has_kind: true,
};

/// The words a book calls magic items by that are neither weapon nor armor.
const WONDROUS: [&str; 7] = [
    "wondrous", "ring", "rod", "staff", "wand", "scroll", "potion",
];

pub(super) fn item(text: &str) -> (Facts, String) {
    let mut paste = read(text, &LAYOUT);
    let lower = paste.kind.to_lowercase();
    let kind = item_kind(&lower);
    if kind.is_none() && !paste.kind.is_empty() {
        paste.parts.insert(0, Part::Text(paste.kind.clone()));
    }

    let mut facts = Facts::named(&paste.name);
    facts.text("kind", kind.unwrap_or_default(), "\"gear\"");
    if lower.contains("requires attunement") {
        facts.set("attunement", Some(Value::from(true)), "");
    }
    let weight = paste.fact(&["Weight:"]).unwrap_or_default();
    facts.text(
        "weight",
        &weight.replace("lbs", "lb").replace("lb.", "lb"),
        "\"3 lb\"",
    );
    facts.text(
        "cost",
        paste.fact(&["Cost:", "Price:"]).unwrap_or_default(),
        "\"15 gp\"",
    );
    match kind {
        Some("weapon") => facts.table(
            "weapon",
            &[],
            &[
                "category = \"martial\"",
                "damage = \"1d8\"",
                "type = \"slashing\"",
                "bonus = 1",
            ],
        ),
        Some("armor") => facts.table("armor", &[], &["ac = 14", "max_dex = 2"]),
        Some("shield") => facts.table("shield", &[], &["ac = 2"]),
        _ => {}
    }
    facts.table(
        "[bonus]",
        &[],
        &[
            "to = \"ac\"",
            "add = 1",
            "when = [\"attuned\", \"equipped\"]",
        ],
    );

    let mut text = markdown(&paste.parts, &[]);
    if kind.is_some() {
        text.insert_str(0, &format!("*{}*\n\n", paste.kind));
    }
    (facts, text)
}

/// Reads `Weapon (longsword), rare` and `Armor (shield), uncommon`.
fn item_kind(line: &str) -> Option<&'static str> {
    let first = line.split([' ', ',', '(']).next().unwrap_or_default();
    match first {
        "weapon" => Some("weapon"),
        "armor" | "shield" if line.contains("shield") => Some("shield"),
        "armor" => Some("armor"),
        _ if WONDROUS.contains(&first) => Some("wondrous"),
        "adventuring" => Some("gear"),
        _ => None,
    }
}
