//! Drafts of spells.

use toml::Value;

use crate::reference::import::draft::{
    Facts,
    lines::{Layout, Part, read, run_in},
    markdown,
    names,
    number_in,
};

const LAYOUT: Layout = Layout {
    labels: &[
        "Casting Time:",
        "Range:",
        "Components:",
        "Duration:",
        "Classes:",
    ],
    has_kind: true,
};

const SCHOOLS: [&str; 8] = [
    "Abjuration",
    "Conjuration",
    "Divination",
    "Enchantment",
    "Evocation",
    "Illusion",
    "Necromancy",
    "Transmutation",
];

/// What the line under the name of a spell says.
#[derive(Debug, PartialEq, Eq)]
struct Kind {
    level: Option<i64>,
    school: &'static str,
    classes: Vec<String>,
}

pub(super) fn spell(text: &str) -> (Facts, String) {
    let mut paste = read(text, &LAYOUT);
    let kind = kind(&paste.kind);
    if kind.is_none() && !paste.kind.is_empty() {
        paste.parts.insert(0, Part::Text(paste.kind.clone()));
    }
    let mut classes = kind
        .as_ref()
        .map_or_else(Vec::new, |kind| kind.classes.clone());
    if let Some(listed) = paste.fact(&["Classes:"]) {
        classes = names(listed);
    }
    paste.parts.retain(|part| match part {
        Part::Text(text) => match run_in(text) {
            Some(("Spell Lists" | "Spell List" | "Classes", listed)) => {
                classes = names(listed);
                false
            }
            _ => true,
        },
        Part::Heading(_) | Part::Fact(..) => true,
    });
    let time = paste.fact(&["Casting Time:"]).unwrap_or_default();
    let ritual = [&paste.kind, time]
        .iter()
        .any(|text| text.to_lowercase().contains("ritual"));

    let mut facts = Facts::named(&paste.name);
    let level = kind.as_ref().and_then(|kind| kind.level);
    facts.set("level", level.map(Value::from), "1");
    facts.text(
        "school",
        kind.map_or("", |kind| kind.school),
        "\"Evocation\"",
    );
    facts.list("classes", &classes, "[\"Sorcerer\", \"Wizard\"]");
    if ritual {
        facts.set("ritual", Some(Value::from(true)), "");
    }
    facts.text("casting_time", without_ritual(time), "\"1 action\"");
    for (key, label, example) in [
        ("range", "Range:", "\"60 feet\""),
        ("components", "Components:", "\"V, S, M (a pinch of ash)\""),
        ("duration", "Duration:", "\"Concentration, up to 1 minute\""),
    ] {
        facts.text(key, paste.fact(&[label]).unwrap_or_default(), example);
    }
    (facts, markdown(&paste.parts, &[]))
}

/// Reads `3rd-level evocation (ritual)`, `Evocation cantrip` and `Level 3 Evocation
/// (Sorcerer, Wizard)`.
fn kind(line: &str) -> Option<Kind> {
    let lower = line.to_lowercase();
    let school = SCHOOLS
        .into_iter()
        .find(|school| lower.contains(&school.to_lowercase()))?;
    let level = if lower.contains("cantrip") {
        Some(0)
    } else {
        number_in(line)
    };
    let classes = line
        .split_once('(')
        .map_or_else(Vec::new, |(_, listed)| names(listed.trim_end_matches(')')));
    Some(Kind {
        level,
        school,
        classes: classes
            .into_iter()
            .filter(|name| !name.eq_ignore_ascii_case("ritual"))
            .collect(),
    })
}

fn without_ritual(time: &str) -> &str {
    let end = time.to_lowercase().find(" or ritual");
    end.and_then(|end| time.get(..end)).unwrap_or(time)
}
