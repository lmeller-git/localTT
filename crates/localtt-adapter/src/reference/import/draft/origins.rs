//! Drafts of races, backgrounds and feats.

use localtt_core::types::{Ability, Skill};
use localtt_engine::content::{EquipmentLine, Supply, Training, TrainingChoice, TrainingKind};
use serde_json::json;
use toml::Value;

use crate::reference::import::{
    draft::{
        Facts,
        lines::{Layout, Part, Paste, read},
        markdown,
        number_in,
        quoted,
        under_headings,
    },
    open5e::ability_named,
    origins::{background_data, race_data},
    supplies::Names,
};

/// The parts of a race that are facts and no traits.
const NO_TRAITS: [&str; 7] = [
    "Ability Score Increase",
    "Ability Scores",
    "Age",
    "Alignment",
    "Size",
    "Speed",
    "Languages",
];

const FEAT: Layout = Layout {
    labels: &["Prerequisite:", "Prerequisites:"],
    has_kind: false,
};

const BACKGROUND: Layout = Layout {
    labels: &[
        "Skill Proficiencies:",
        "Tool Proficiencies:",
        "Languages:",
        "Equipment:",
    ],
    has_kind: false,
};

pub(super) fn feat(text: &str) -> (Facts, String) {
    let paste = read(text, &FEAT);
    let mut text = markdown(&paste.parts, &[]);
    if let Some(needs) = paste.fact(FEAT.labels) {
        text.insert_str(0, &format!("*Prerequisite: {needs}*\n\n"));
    }
    (Facts::named(&paste.name), text)
}

pub(super) fn race(text: &str) -> (Facts, String) {
    let mut paste = read(
        text,
        &Layout {
            labels: &[],
            has_kind: false,
        },
    );
    under_headings(&mut paste, &NO_TRAITS);
    let sections = sections(&paste);
    let part = |name: &str| {
        let found = sections.iter().find(|(heading, _)| heading == name);
        found.map(|(_, text)| text.as_str()).unwrap_or_default()
    };
    let traits: Vec<&(String, String)> = sections
        .iter()
        .filter(|(name, _)| !NO_TRAITS.contains(&name.as_str()))
        .collect();
    let written = traits
        .iter()
        .map(|(name, text)| format!("**_{name}._** {text}"));
    let increases = format!(
        "{} {}",
        part("Ability Score Increase"),
        part("Ability Scores")
    );
    let data = race_data(
        &json!({
            "asi": increase(&increases),
            "size": format!("Your size is {}", size(part("Size"))),
            "speed": { "walk": number_in(part("Speed")) },
            "languages": part("Languages"),
            "vision": part("Darkvision"),
            "traits": written.collect::<Vec<_>>().join("\n\n"),
        }),
        None,
    );

    let mut facts = Facts::named(paste.name.trim_end_matches(" Traits"));
    facts.set("race", None, "\"Dwarf\"  # when it is a kind of this race");
    let raised = data
        .abilities
        .iter()
        .map(|(ability, points)| format!("{} = {points}", short(*ability)));
    let raised = raised.collect::<Vec<_>>().join(", ");
    let raised = (!raised.is_empty()).then(|| format!("{{ {raised} }}"));
    facts.raw("abilities", raised, "{ dex = 2, wis = 1 }");
    let free = (data.free_abilities > 0).then(|| i64::from(data.free_abilities));
    facts.set("free_abilities", free.map(Value::from), "1");
    let size = data.size.and_then(|size| Value::try_from(size).ok());
    facts.set("size", size, "\"medium\"");
    facts.set(
        "speed",
        data.speed_ft.map(|feet| Value::from(i64::from(feet))),
        "30",
    );
    facts.text("senses", &data.senses, "\"darkvision 60 ft.\"");
    facts.list("traits", &data.traits, "[\"Sure Footing\"]");
    if data.hit_points > 0 {
        facts.set(
            "hit_points",
            Some(Value::from(i64::from(data.hit_points))),
            "",
        );
    }
    training(&mut facts, &data.training);
    (facts, markdown(&paste.parts, &[]))
}

/// The headings with what stands under each.
pub(super) fn sections(paste: &Paste) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    for part in &paste.parts {
        match part {
            Part::Heading(name) => sections.push((name.clone(), String::new())),
            Part::Text(text) => {
                if let Some((_, body)) = sections.last_mut() {
                    body.push_str(text);
                    body.push(' ');
                }
            }
            Part::Fact(..) => {}
        }
    }
    sections
}

/// Reads `Your Dexterity score increases by 2, and one other score of your choice
/// increases by 1` into the form of the converter.
fn increase(text: &str) -> serde_json::Value {
    if text.contains("ability scores each increase by 1") {
        let names = [
            "strength",
            "dexterity",
            "constitution",
            "intelligence",
            "wisdom",
            "charisma",
        ];
        return json!([{ "attributes": names, "value": 1 }]);
    }
    let mut found = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        if ability_named(word).is_some() {
            names.push(word);
        } else if matches!(word, "choice" | "other") && !names.contains(&"other") {
            names.push("other");
        } else if word == "two" && words.peek().is_some_and(|next| *next != "points") {
            names.extend(["other", "other"]);
        } else if word == "by"
            && let Some(points) = words.peek().and_then(|word| number_in(word))
        {
            found.push(json!({ "attributes": names, "value": points }));
            names.clear();
        }
    }
    serde_json::Value::Array(found)
}

/// The first size that a text names.
fn size(text: &str) -> &'static str {
    ["Small", "Medium", "Large", "Tiny"]
        .into_iter()
        .filter_map(|size| Some((text.find(size)?, size)))
        .min()
        .map_or("", |(_, size)| size)
}

pub(super) fn background(text: &str) -> (Facts, String) {
    let mut paste = read(text, &BACKGROUND);
    under_headings(&mut paste, &[]);
    let mut feature = String::new();
    for part in &mut paste.parts {
        if let Part::Heading(name) = part
            && let Some(named) = name.strip_prefix("Feature:")
        {
            feature = named.trim().to_owned();
            name.clone_from(&feature);
        }
    }
    let fact = |label: &'static str| paste.fact(&[label]).unwrap_or_default();
    let tools = fact("Tool Proficiencies:").to_lowercase();
    let tools = if tools.starts_with("one type of ") {
        format!("choose {tools}")
    } else {
        tools
    };
    let data = background_data(
        &json!({
            "skill-proficiencies": fact("Skill Proficiencies:").replace(" and ", ", "),
            "tool-proficiencies": tools,
            "languages": fact("Languages:"),
            "equipment": fact("Equipment:"),
        }),
        &Names::new(&[]),
    );

    let mut facts = Facts::named(&paste.name);
    facts.text("feature", &feature, "\"Known at Every Landing\"");
    let gold = i64::from(data.coins.gp);
    let coins = if gold > 0 {
        format!("{gold} gp")
    } else {
        String::new()
    };
    facts.text("coins", &coins, "\"15 gp\"");
    equipment(&mut facts, &data.equipment);
    training(&mut facts, &data.training);
    (facts, markdown(&paste.parts, &[]))
}

/// Writes what somebody starts with.
pub(super) fn equipment(facts: &mut Facts, lines: &[EquipmentLine]) {
    let item = |item: &Supply| match (item.count, item.any) {
        (1, false) => item.name.clone(),
        (1, true) => format!("any {}", item.name),
        (count, _) => format!("{count} {}", item.name),
    };
    let lines = lines.iter().map(|line| {
        let options = line.options.iter().map(|option| {
            let items: Vec<String> = option.items.iter().map(item).collect();
            quoted(&items.join(" + "))
        });
        format!("    [{}],\n", options.collect::<Vec<_>>().join(", "))
    });
    let lines: String = lines.collect();
    let written = (!lines.is_empty()).then(|| format!("[\n{lines}]"));
    facts.raw(
        "equipment",
        written,
        "[[\"staff + 2 sacks\"], [\"mace\", \"any simple weapon\"]]",
    );
}

/// Writes the table with proficiencies and languages.
pub(super) fn training(facts: &mut Facts, training: &Training) {
    let mut known = Vec::new();
    if !training.skills.is_empty() {
        known.push(format!("skills = {}", skill_names(&training.skills)));
    }
    for (key, list) in [
        ("armor", &training.armor),
        ("weapons", &training.weapons),
        ("tools", &training.tools),
        ("languages", &training.languages),
    ] {
        if !list.is_empty() {
            known.push(format!("{key} = {}", Value::from(list.clone())));
        }
    }
    if let Some(choice) = &training.skill_choice {
        let from = if choice.from.is_empty() {
            String::new()
        } else {
            format!(", from = {}", skill_names(&choice.from))
        };
        known.push(format!(
            "choose_skills = {{ choose = {}{from} }}",
            choice.choose
        ));
    }
    if !training.choices.is_empty() {
        let choices: Vec<String> = training.choices.iter().map(choice).collect();
        known.push(format!("choose = [{}]", choices.join(", ")));
    }
    facts.table(
        "training",
        &known,
        &[
            "skills = [\"perception\"]",
            "tools = [\"herbalism kit\"]",
            "languages = [\"Common\"]",
            "choose = [{ kind = \"language\" }]",
        ],
    );
}

/// Such as `["arcana", "sleight_of_hand"]`.
pub(super) fn skill_names(skills: &[Skill]) -> Value {
    let names = skills
        .iter()
        .filter_map(|skill| Value::try_from(*skill).ok());
    Value::Array(names.collect())
}

fn choice(choice: &TrainingChoice) -> String {
    let kind = match choice.kind {
        TrainingKind::Tool => "tool",
        TrainingKind::Language => "language",
        TrainingKind::ToolOrLanguage => "tool_or_language",
    };
    let mut written = format!("{{ kind = \"{kind}\"");
    if choice.choose != 1 {
        written.push_str(&format!(", count = {}", choice.choose));
    }
    if !choice.from.is_empty() {
        written.push_str(&format!(", from = {}", Value::from(choice.from.clone())));
    }
    written.push_str(" }");
    written
}

/// The names of abilities in a text, as the facts write them.
pub(super) fn abilities(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphabetic());
    let found: Vec<Ability> = words.filter_map(ability_named).collect();
    found.into_iter().map(short).collect()
}

/// Such as `dex`.
fn short(ability: Ability) -> String {
    let written = Value::try_from(ability).ok();
    let written = written.as_ref().and_then(Value::as_str);
    written.unwrap_or_default().to_owned()
}
