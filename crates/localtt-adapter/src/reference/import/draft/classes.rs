//! Drafts of classes and subclasses.

use serde_json::json;
use toml::Value;

use crate::reference::{
    class_table::named_level,
    import::{
        draft::{
            Facts,
            lines::{Layout, Part, Paste, read},
            markdown,
            names,
            number_in,
            origins::{abilities, sections, skill_names, training},
            quoted,
            under_headings,
        },
        open5e::class_skills,
        origins::{class_training, subclass_hit_points, subclass_training},
    },
};

const CLASS: Layout = Layout {
    labels: &[
        "Hit Dice:",
        "Hit Die:",
        "Hit Points at 1st Level:",
        "Hit Points at Higher Levels:",
        "Armor:",
        "Weapons:",
        "Tools:",
        "Saving Throws:",
        "Skills:",
    ],
    has_kind: false,
};

const SUBCLASS: Layout = Layout {
    labels: &[],
    has_kind: false,
};

/// The classes a subclass can belong to.
const CLASSES: [&str; 13] = [
    "Artificer",
    "Barbarian",
    "Bard",
    "Cleric",
    "Druid",
    "Fighter",
    "Monk",
    "Paladin",
    "Ranger",
    "Rogue",
    "Sorcerer",
    "Warlock",
    "Wizard",
];

pub(super) fn class(text: &str) -> (Facts, String) {
    let mut paste = read(text, &CLASS);
    under_headings(&mut paste, &[]);
    let levels = levels(&mut paste, 1);
    let fact = |labels: &[&str]| paste.fact(labels).unwrap_or_default();
    let die = fact(&["Hit Dice:", "Hit Die:"]).to_lowercase();
    let die = die.split_once('d').and_then(|(_, sides)| number_in(sides));
    let saves = abilities(fact(&["Saving Throws:"]));
    let skills = class_skills(
        &json!({ "prof-skills": fact(&["Skills:"]) }),
        &mut Vec::new(),
    );
    let trained = class_training(&json!({
        "prof-armor": fact(&["Armor:"]),
        "prof-weapons": fact(&["Weapons:"]),
        "prof-tools": fact(&["Tools:"]),
    }));

    let mut facts = Facts::named(&paste.name);
    let die = die.map(|sides| format!("d{sides}")).unwrap_or_default();
    facts.text("hit_die", &die, "\"d10\"");
    facts.list("saves", &saves, "[\"dex\", \"cha\"]");
    let skills = skills.map(|skills| {
        let from = skill_names(&skills.from);
        format!("{{ choose = {}, from = {from} }}", skills.choose)
    });
    facts.raw(
        "skills",
        skills,
        "{ choose = 2, from = [\"acrobatics\", \"perception\"] }",
    );
    facts.raw(
        "equipment",
        None,
        "[[\"leather armor + 2 daggers\"], [\"mace\", \"any simple weapon\"]]",
    );
    training(&mut facts, &trained);
    facts.table(
        "spellcasting",
        &[],
        &["ability = \"wis\"", "slots = \"full\""],
    );
    facts.table("features", &levels, &["1 = [\"Quick Draw\"]"]);
    (facts, markdown(&paste.parts, &[]))
}

pub(super) fn subclass(text: &str) -> (Facts, String) {
    let (spells, text) = spells(text);
    let mut paste = read(&text, &SUBCLASS);
    under_headings(&mut paste, &[]);
    if !spells.is_empty() {
        without_empty_lists(&mut paste);
    }
    let levels = levels(&mut paste, 3);
    let text = markdown(&paste.parts, &[]);
    let hit_points = subclass_hit_points(&text);

    let mut facts = Facts::named(&paste.name);
    let class = class_of(&format!("{} {text}", paste.name)).unwrap_or_default();
    facts.raw("class", Some(quoted(class)), "");
    if hit_points > 0 {
        facts.set("hit_points", Some(Value::from(i64::from(hit_points))), "");
    }
    training(&mut facts, &subclass_training(&text));
    facts.table("features", &levels, &["3 = [\"Steady Aim\"]"]);
    facts.table("spells", &spells, &["3 = [\"Bless\"]"]);
    (facts, text)
}

/// The features by the level that brings them, as lines of the table. A heading
/// loses a `Level 3:` before its name.
///
/// One that names no level comes at `first`.
fn levels(paste: &mut Paste, first: u8) -> Vec<String> {
    let mut found: Vec<(u8, String)> = Vec::new();
    let texts = sections(paste);
    let headings = paste.parts.iter_mut().filter_map(|part| match part {
        Part::Heading(name) => Some(name),
        Part::Fact(..) | Part::Text(_) => None,
    });
    for (heading, (_, text)) in headings.zip(texts) {
        let led = heading.split_once(": ").and_then(|(level, name)| {
            let level = level.strip_prefix("Level ")?.parse::<u8>().ok()?;
            Some((level, name.to_owned()))
        });
        let level = if let Some((level, name)) = led {
            *heading = name;
            level
        } else {
            named_level(&text).unwrap_or(first)
        };
        found.push((level, heading.clone()));
    }
    found.sort_by_key(|(level, _)| *level);
    let lines = found
        .chunk_by(|(one, _), (other, _)| one == other)
        .map(|same| {
            let names: Vec<String> = same.iter().map(|(_, name)| name.clone()).collect();
            format!("{} = {}", same[0].0, Value::from(names))
        });
    lines.collect()
}

/// Leaves out the headings over a table of spells, which stands in the facts.
fn without_empty_lists(paste: &mut Paste) {
    let parts = std::mem::take(&mut paste.parts);
    let next = parts.iter().skip(1).map(Some).chain([None]);
    let is_kept = |(part, next): &(&Part, Option<&Part>)| match (part, next) {
        (Part::Heading(name), None | Some(Part::Heading(_))) => !name.ends_with(" Spells"),
        _ => true,
    };
    let kept = parts.iter().zip(next).filter(is_kept);
    paste.parts = kept.map(|(part, _)| part.clone()).collect();
}

/// Takes rows such as `3rd bless, cure wounds` out of a text, as lines of the
/// table with the spells that are always prepared.
fn spells(text: &str) -> (Vec<String>, String) {
    let mut found = Vec::new();
    let row = |line: &str| {
        let (level, listed) = line.trim().split_once([' ', '\t'])?;
        let level = ["st", "nd", "rd", "th"]
            .into_iter()
            .find_map(|end| level.strip_suffix(end))?;
        let level = level.parse::<u8>().ok()?;
        let is_list = listed.contains(',') && !listed.ends_with('.');
        is_list.then(|| {
            let spells: Vec<String> = names(listed).iter().map(|name| spelled(name)).collect();
            format!("{level} = {}", Value::from(spells))
        })
    };
    let rest: Vec<&str> = text
        .lines()
        .filter(|line| match row(line) {
            Some(line) => {
                found.push(line);
                false
            }
            None => true,
        })
        .collect();
    (found, rest.join("\n"))
}

/// The name of a spell with capitals, as in `Protection from Evil`.
fn spelled(name: &str) -> String {
    let words = name.split(' ').enumerate().map(|(at, word)| {
        let is_small = matches!(word, "and" | "from" | "of" | "or" | "the" | "to" | "with");
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if at == 0 || !is_small => first.to_uppercase().chain(letters).collect(),
            _ => word.to_owned(),
        }
    });
    words.collect::<Vec<String>>().join(" ")
}

/// The class that a text names most often.
fn class_of(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    let named = CLASSES.map(|class| (lower.matches(&class.to_lowercase()).count(), class));
    let most = named.into_iter().rev().max_by_key(|(count, _)| *count)?;
    (most.0 > 0).then_some(most.1)
}
