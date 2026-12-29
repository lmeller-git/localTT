//! Races, backgrounds, feats and the options of features, with the
//! proficiencies and the equipment that they and the classes write alike.

use std::collections::BTreeMap;

use localtt_core::types::{Ability, Coins, FeatureCategory, Size, Skill};
use localtt_engine::content::{
    BackgroundData,
    Characteristics,
    ChoiceOption,
    ContentData,
    ContentKind,
    EquipmentLine,
    EquipmentOption,
    FeatureData,
    ItemFacts,
    RaceCantrip,
    RaceData,
    SkillChoice,
    Supply,
    Training,
    TrainingChoice,
    TrainingKind,
};
use serde_json::{Map, Value};

use crate::reference::import::{
    fivetools::{
        classes::spell_names,
        items::coins,
        library::{Library, field},
        spells::{capitalized, size_named},
        tags::{ability as ability_name, parts, plain},
        text::{Writer, joined, ordinal, prerequisite, requirements},
    },
    open5e::{Mapped, ability_named},
    origins::subclass_hit_points,
};

/// Parts of a race that say what the entry has as a number, or nothing that
/// belongs on a sheet.
const NO_TRAITS: [&str; 13] = [
    "ability score",
    "ability scores",
    "ability score increase",
    "ability score increases",
    "age",
    "alignment",
    "creature type",
    "language",
    "languages",
    "names",
    "size",
    "speed",
    "subrace",
];

/// The kinds of equipment that a class can leave to the player.
const EQUIPMENT: [(&str, &str); 14] = [
    ("weapon", "weapon"),
    ("weaponSimple", "simple weapon"),
    ("weaponSimpleMelee", "simple melee weapon"),
    ("weaponSimpleRanged", "simple ranged weapon"),
    ("weaponMartial", "martial weapon"),
    ("weaponMartialMelee", "martial melee weapon"),
    ("weaponMartialRanged", "martial ranged weapon"),
    ("instrumentMusical", "musical instrument"),
    ("setGaming", "gaming set"),
    ("toolArtisan", "artisan's tools"),
    ("focusSpellcasting", "arcane focus"),
    ("focusSpellcastingArcane", "arcane focus"),
    ("focusSpellcastingDruidic", "druidic focus"),
    ("focusSpellcastingHoly", "holy symbol"),
];

/// A named part of a text.
pub(super) type Part<'a> = (&'a str, &'a Value);

/// Splits entries into what stands before the first name, and the named parts.
/// A part with one of the names in `own` is only a wrapping.
pub(super) fn split<'a>(entries: &'a Value, own: &[&str]) -> (Vec<&'a Value>, Vec<Part<'a>>) {
    let mut before = Vec::new();
    let mut named = Vec::new();
    for entry in entries.as_array().into_iter().flatten() {
        let name = field(entry, "name");
        let is_group = matches!(field(entry, "type"), "" | "entries" | "section");
        let is_own = own.iter().any(|own| own.eq_ignore_ascii_case(name));
        if is_group && entry.is_object() && (name.is_empty() || is_own) {
            let (inner, parts) = split(&entry["entries"], own);
            before.extend(inner);
            named.extend(parts);
        } else if name.is_empty() || !is_group {
            before.push(entry);
        } else {
            named.push((name, entry));
        }
    }
    (before, named)
}

/// Adds what the lists of proficiencies in a record give, and returns the
/// skills to choose. Only the first of several ways to have them is read.
pub(super) fn learn(record: &Value, training: &mut Training) {
    let first = |key: &str| {
        record[key]
            .as_array()
            .and_then(|ways| ways.first()?.as_object())
    };
    if let Some(skills) = first("skillProficiencies") {
        let (known, choice) = skill_list(skills);
        for skill in known {
            if !training.skills.contains(&skill) {
                training.skills.push(skill);
            }
        }
        training.skill_choice = training.skill_choice.take().or(choice);
    }
    if let Some(languages) = first("languageProficiencies") {
        let is_any = |key: &str| key.starts_with("any");
        learn_names(languages, TrainingKind::Language, is_any, training);
    }
    if let Some(tools) = first("toolProficiencies") {
        let is_any = |key: &str| matches!(key, "any" | "anyTool");
        learn_names(tools, TrainingKind::Tool, is_any, training);
    }
    for (kind, given) in first("weaponProficiencies").into_iter().flatten() {
        if *given == true {
            push_new(&mut training.weapons, weapons(kind));
        }
    }
    for (kind, given) in first("armorProficiencies").into_iter().flatten() {
        if *given == true {
            push_new(&mut training.armor, armor(kind));
        }
    }
}

fn push_new(names: &mut Vec<String>, name: String) {
    if !name.is_empty() && !names.contains(&name) {
        names.push(name);
    }
}

/// `light` as `light armor`, and a shield as the sheet writes it.
pub(super) fn armor(kind: &str) -> String {
    let kind = plain(kind).to_lowercase();
    match kind.split('|').next().unwrap_or_default().trim() {
        "shield" | "shields" => "shields".to_owned(),
        kind @ ("light" | "medium" | "heavy") => format!("{kind} armor"),
        kind => kind.to_owned(),
    }
}

/// `martial` as `martial weapons`; one weapon keeps its name.
pub(super) fn weapons(kind: &str) -> String {
    let kind = plain(kind).to_lowercase();
    match kind.split('|').next().unwrap_or_default().trim() {
        kind @ ("simple" | "martial" | "improvised") => format!("{kind} weapons"),
        kind => kind.to_owned(),
    }
}

fn skill(name: &str) -> Option<Skill> {
    let name = name.trim().to_lowercase().replace(' ', "_");
    serde_json::from_value(Value::String(name)).ok()
}

fn count(value: &Value) -> u8 {
    let count = value["count"].as_u64().or(value.as_u64()).unwrap_or(1);
    u8::try_from(count).unwrap_or(1)
}

/// The skills that are given, and those to choose.
pub(super) fn skill_list(skills: &Map<String, Value>) -> (Vec<Skill>, Option<SkillChoice>) {
    let given = skills.iter().filter(|(_, given)| **given == true);
    let known = given.filter_map(|(name, _)| skill(name)).collect();
    let choice = match (skills.get("choose"), skills.get("any")) {
        (Some(choice), _) => Some(SkillChoice {
            choose: count(choice),
            from: choice["from"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| skill(name.as_str()?))
                .collect(),
        }),
        (None, Some(any)) => Some(SkillChoice {
            choose: count(any),
            from: Vec::new(),
        }),
        (None, None) => None,
    };
    (known, choice)
}

/// Adds languages or tools: the given ones, and those to choose.
fn learn_names(
    names: &Map<String, Value>,
    kind: TrainingKind,
    is_any: impl Fn(&str) -> bool,
    training: &mut Training,
) {
    let written = |name: &str| {
        let name = name.split('|').next().unwrap_or_default();
        match kind {
            TrainingKind::Language => name
                .split(' ')
                .map(capitalized)
                .collect::<Vec<String>>()
                .join(" "),
            TrainingKind::Tool | TrainingKind::ToolOrLanguage => name.to_lowercase(),
        }
    };
    let mut choose = |choose: u8, from: Vec<String>| {
        training.choices.push(TrainingChoice { kind, choose, from });
    };
    let mut known = Vec::new();
    for (name, given) in names {
        match (name.as_str(), given) {
            ("choose", choice) => {
                let from = choice["from"].as_array().into_iter().flatten();
                let from = from.filter_map(Value::as_str).map(tool_group);
                choose(count(choice), from.map(|name| written(&name)).collect());
            }
            // A language that the text names and the format does not know.
            ("other", _) => {}
            (any, _) if is_any(any) => choose(count(given), Vec::new()),
            (any, _) if any.starts_with("any") => choose(count(given), vec![tool_group(any)]),
            (name, Value::Bool(true)) => known.push(written(name)),
            _ => {}
        }
    }
    let list = match kind {
        TrainingKind::Language => &mut training.languages,
        TrainingKind::Tool | TrainingKind::ToolOrLanguage => &mut training.tools,
    };
    for name in known {
        push_new(list, name);
    }
}

/// `anyArtisansTool` as the group that the rules ask for.
fn tool_group(name: &str) -> String {
    match name {
        "anyArtisansTool" => "artisan's tools",
        "anyGamingSet" => "gaming set",
        "anyMusicalInstrument" => "musical instrument",
        other => other,
    }
    .to_owned()
}

/// Starting equipment, and the coins that come with it whatever is chosen.
pub(super) fn equipment(library: &Library, lines: &Value) -> (Vec<EquipmentLine>, Coins) {
    let mut found = Vec::new();
    let mut copper = 0;
    for line in lines.as_array().into_iter().flatten() {
        let options = line.as_object().into_iter().flatten();
        let options: Vec<&Value> = options.map(|(_, items)| items).collect();
        let is_only = options.len() == 1;
        let options: Vec<EquipmentOption> = options
            .into_iter()
            .map(|items| {
                let items = items.as_array().into_iter().flatten();
                let items = items.filter_map(|item| {
                    let money = item["value"].as_u64().or(item["containsValue"].as_u64());
                    if is_only {
                        copper += money.unwrap_or(0);
                    }
                    supply(library, item, money.filter(|_| !is_only))
                });
                EquipmentOption {
                    items: items.collect(),
                    if_proficient: false,
                }
            })
            .filter(|option| !option.items.is_empty())
            .collect();
        if !options.is_empty() {
            found.push(EquipmentLine { options });
        }
    }
    (found, coins(copper))
}

/// One item of the equipment; `money` is what else it holds.
fn supply(library: &Library, item: &Value, money: Option<u64>) -> Option<Supply> {
    let count = item["quantity"].as_u64().unwrap_or(1);
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    let kind = field(item, "equipmentType");
    if !kind.is_empty() {
        let known = EQUIPMENT.iter().find(|(key, _)| *key == kind);
        return Some(Supply {
            name: known.map_or(kind, |(_, group)| group).to_owned(),
            count,
            any: known.is_some(),
        });
    }
    let written = [field(item, "displayName"), field(item, "special")];
    let written = written.into_iter().find(|name| !name.is_empty());
    let name = match (written, item.as_str().unwrap_or(field(item, "item"))) {
        (Some(name), _) => plain(name),
        (None, "") => String::new(),
        (None, reference) => item_name(library, reference),
    };
    let money = money.map(|copper| {
        let coins = coins(copper);
        let parts = [(coins.gp, "gp"), (coins.sp, "sp"), (coins.cp, "cp")];
        let parts = parts.iter().filter(|(amount, _)| *amount > 0);
        joined(parts.map(|(amount, coin)| format!("{amount} {coin}")), ", ")
    });
    let name = match (name.is_empty(), money) {
        (true, money) => money?,
        (false, Some(money)) => format!("{name} with {money}"),
        (false, None) => name,
    };
    Some(Supply {
        name: capitalized(&name),
        count,
        any: false,
    })
}

/// The name of an item that `leather armor|phb` means, as the rules in this
/// program call it.
fn item_name(library: &Library, reference: &str) -> String {
    for kind in ["item", "baseitem"] {
        if let Some(own) = library.named(kind, reference) {
            return field(own, "name").to_owned();
        }
    }
    let name = reference.split('|').next().unwrap_or_default().trim();
    let name = name.strip_suffix(" armor").unwrap_or(name);
    capitalized(name)
}

/// Starting equipment out of sentences such as `(a) a {@item mace|phb} or (b) a
/// {@item warhammer|phb}`.
pub(super) fn equipment_in(library: &Library, lines: &Value) -> Vec<EquipmentLine> {
    let lines = lines.as_array().into_iter().flatten();
    lines
        .filter_map(Value::as_str)
        .map(|line| {
            let marks = ["(a)", "(b)", "(c)", "(d)", "(e)"];
            let line = marks
                .iter()
                .fold(line.to_owned(), |line, mark| line.replace(mark, "\n"));
            let options = line
                .lines()
                .map(|option| option.trim().trim_end_matches(" or").trim_end_matches(','))
                .filter(|option| !option.is_empty())
                .map(|option| EquipmentOption {
                    items: supplies_in(library, option),
                    if_proficient: option.contains("if proficient"),
                });
            EquipmentLine {
                options: options.collect(),
            }
        })
        .collect()
}

/// The items that a text links to, or the text itself.
fn supplies_in(library: &Library, text: &str) -> Vec<Supply> {
    let mut found = Vec::new();
    let mut from = 0;
    for (start, _) in text.match_indices("{@") {
        let Some(end) = text[start..].find('}') else {
            break;
        };
        let (kind, body) = text[start + 2..start + end]
            .split_once(' ')
            .unwrap_or_default();
        let shown = parts(body);
        let count = number_in(&text[from..start])
            .or_else(|| number_in(shown.get(2).copied().unwrap_or_default()))
            .unwrap_or(1);
        from = start + end + 1;
        match kind {
            "item" => found.push(Supply {
                name: item_name(library, body),
                count,
                any: false,
            }),
            "filter" => found.push(Supply {
                name: shown[0].trim_end_matches('s').to_owned(),
                count,
                any: true,
            }),
            _ => {}
        }
    }
    if found.is_empty() {
        found.push(Supply {
            name: capitalized(&plain(text)),
            count: 1,
            any: false,
        });
    }
    found
}

/// The last number in a text such as `and two`.
fn number_in(text: &str) -> Option<u16> {
    text.split_whitespace().rev().find_map(|word| match word {
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "ten" => Some(10),
        "twenty" => Some(20),
        digits => digits.parse().ok(),
    })
}

/// A race, or a kind of the race that `parent` names.
pub(super) fn race(library: &Library, record: &Value, parent: Option<&str>) -> Mapped {
    let writer = Writer::new(library);
    let own = field(record, "name");
    let name = match parent {
        None => own.to_owned(),
        Some(parent) if own.is_empty() => parent.to_owned(),
        Some(parent) if own.to_lowercase().contains(&parent.to_lowercase()) => own.to_owned(),
        Some(parent) => format!("{parent} ({own})"),
    };
    let mut notes = Vec::new();
    let (abilities, free_abilities) = increases(&record["ability"], &mut notes);
    let sizes = record["size"].as_array().map_or(&[][..], Vec::as_slice);
    let size = match sizes {
        [size] => size_of(size.as_str().unwrap_or_default()),
        [] => None,
        _ => {
            notes.push("the player chooses its size".to_owned());
            None
        }
    };
    let speed = &record["speed"];
    let darkvision = record["darkvision"].as_u64();
    let (before, named) = split(&record["entries"], &[own]);
    let mut text = vec![writer.text(&before.into_iter().cloned().collect(), 3)];
    let mut data = RaceData {
        of: parent.map(str::to_owned),
        abilities,
        free_abilities,
        size,
        speed_ft: speed
            .as_i64()
            .or(speed["walk"].as_i64())
            .and_then(|feet| i32::try_from(feet).ok()),
        senses: darkvision.map_or_else(String::new, |feet| format!("darkvision {feet} ft.")),
        feat: record["feats"].is_array(),
        ..RaceData::default()
    };
    for (name, entry) in named {
        let body = writer.text(&entry["entries"], 4);
        data.hit_points += subclass_hit_points(&body);
        let name = plain(name);
        let name = name.trim().trim_end_matches(['.', ':']);
        text.push(format!("### {name}\n\n{body}"));
        if !NO_TRAITS.contains(&name.to_lowercase().as_str()) {
            data.traits.push(name.to_owned());
        }
    }
    learn(record, &mut data.training);
    data.cantrips = cantrips(library, &record["additionalSpells"]);
    if record["overwrite"].is_object() {
        notes.push("it replaces some of what its race gives, which counts as well here".to_owned());
    }
    Mapped {
        name,
        kind: ContentKind::Race,
        description: joined(text.into_iter(), "\n\n"),
        data: ContentData::Race(data),
        item: ItemFacts::default(),
        notes,
    }
}

fn size_of(code: &str) -> Option<Size> {
    let name = size_named(code).to_lowercase();
    serde_json::from_value(Value::String(name)).ok()
}

/// The points for abilities, and how many others get one.
fn increases(ability: &Value, notes: &mut Vec<String>) -> (BTreeMap<Ability, u8>, u8) {
    let mut scores = BTreeMap::new();
    let mut free = 0;
    let ways = ability.as_array().map_or(&[][..], Vec::as_slice);
    if ways.len() > 1 {
        notes.push("there are several ways to raise its abilities; the first was taken".to_owned());
    }
    for (key, points) in ways
        .first()
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let named = ability_named(&ability_name(key));
        match (named, points.as_i64()) {
            (Some(ability), Some(points)) => match u8::try_from(points) {
                Ok(points) => {
                    scores.insert(ability, points);
                }
                Err(_) => notes.push(format!("it lowers {} by {}", ability_name(key), -points)),
            },
            _ if key == "choose"
                && points["amount"].as_u64().unwrap_or(1) == 1
                && points["weighted"].is_null() =>
            {
                free += count(points);
            }
            _ => notes.push("its text has a choice of abilities that was not read".to_owned()),
        }
    }
    (scores, free)
}

/// The cantrips somebody knows from the first level on.
fn cantrips(library: &Library, spells: &Value) -> Vec<RaceCantrip> {
    let mut found = Vec::new();
    for group in spells.as_array().into_iter().flatten() {
        let ability = match &group["ability"] {
            Value::String(code) => ability_named(&ability_name(code)),
            choice => {
                let first = choice["choose"].as_array().and_then(|codes| codes.first());
                first.and_then(|code| ability_named(&ability_name(code.as_str()?)))
            }
        };
        let ability = ability.unwrap_or(Ability::Charisma);
        for kind in ["known", "innate"] {
            for level in ["1", "_"] {
                let list = &group[kind][level];
                for written in spell_names(library, list, true) {
                    found.push(RaceCantrip {
                        name: Some(written),
                        class: None,
                        ability,
                    });
                }
                let choices = list.as_array().into_iter().flatten();
                for choice in choices.filter_map(|one| one["choose"].as_str()) {
                    let class = choice
                        .split('|')
                        .find_map(|part| part.strip_prefix("class="));
                    if choice.contains("level=0")
                        && let Some(class) = class
                    {
                        found.push(RaceCantrip {
                            name: None,
                            class: Some(capitalized(class)),
                            ability,
                        });
                    }
                }
            }
        }
    }
    found
}

/// A background.
pub(super) fn background(library: &Library, record: &Value) -> Mapped {
    let writer = Writer::new(library);
    let own = field(record, "name");
    let (before, named) = split(&record["entries"], &[own]);
    let mut text = vec![writer.text(&before.into_iter().cloned().collect(), 3)];
    let mut feature = String::new();
    let mut characteristics = Characteristics::default();
    for (name, entry) in named {
        let name = plain(name);
        let title = name.strip_prefix("Feature: ").unwrap_or(&name).trim();
        if title != name.trim() && feature.is_empty() {
            title.clone_into(&mut feature);
        }
        let body = writer.text(&entry["entries"], 4);
        text.push(format!("### {title}\n\n{body}"));
        suggest(writer, entry, &mut characteristics);
    }
    let mut notes = Vec::new();
    if feature.is_empty() {
        notes.push("no feature was found in its text".to_owned());
    }
    let mut training = Training::default();
    learn(record, &mut training);
    let (equipment, coins) = equipment(library, &record["startingEquipment"]);
    Mapped {
        name: own.to_owned(),
        kind: ContentKind::Background,
        description: joined(text.into_iter(), "\n\n"),
        data: ContentData::Background(BackgroundData {
            training,
            feature,
            equipment,
            coins,
            characteristics,
        }),
        item: ItemFacts::default(),
        notes,
    }
}

/// Reads the tables with suggestions for the person, wherever they are.
fn suggest(writer: Writer<'_>, entry: &Value, found: &mut Characteristics) {
    let labels = entry["colLabels"]
        .as_array()
        .and_then(|labels| labels.last());
    let label = labels.map_or_else(String::new, |label| writer.line(label));
    let title = format!("{label} {}", field(entry, "caption")).to_lowercase();
    let list = [
        ("personality", &mut found.personality),
        ("ideal", &mut found.ideals),
        ("bond", &mut found.bonds),
        ("flaw", &mut found.flaws),
    ];
    if let Some((_, list)) = list.into_iter().find(|(word, _)| title.contains(word)) {
        let rows = entry["rows"].as_array().into_iter().flatten();
        list.extend(rows.filter_map(|row| Some(writer.line(row.as_array()?.last()?))));
        return;
    }
    for entry in entry["entries"].as_array().into_iter().flatten() {
        suggest(writer, entry, found);
    }
}

/// A feat.
pub(super) fn feat(library: &Library, record: &Value) -> Mapped {
    let writer = Writer::new(library);
    let mut notes = Vec::new();
    let (scores, free) = increases(&record["ability"], &mut notes);
    let mut raised: Vec<String> = scores
        .iter()
        .map(|(ability, points)| format!("Your {ability:?} score increases by {points}."))
        .collect();
    if free > 0 {
        let from = record["ability"][0]["choose"]["from"].as_array();
        let from = from.into_iter().flatten().filter_map(Value::as_str);
        let from = joined(from.map(ability_name), ", ");
        raised.push(format!("{free} of these increases by 1: {from}."));
    }
    let text = [
        prerequisite(&requirements(writer, &record["prerequisite"])),
        raised.join(" "),
        writer.text(&record["entries"], 4),
    ];
    Mapped {
        name: field(record, "name").to_owned(),
        kind: ContentKind::Feat,
        description: joined(text.into_iter(), "\n\n"),
        data: ContentData::Text,
        item: ItemFacts::default(),
        notes,
    }
}

/// An option of a class feature, such as an invocation, as an entry of its own.
pub(super) fn feature(library: &Library, record: &Value) -> Mapped {
    let text = option_text(library, record, 4);
    Mapped {
        name: field(record, "name").to_owned(),
        kind: ContentKind::Feature,
        description: text.clone(),
        data: ContentData::Feature(FeatureData {
            category: FeatureCategory::Class,
            text,
        }),
        item: ItemFacts::default(),
        notes: Vec::new(),
    }
}

/// What an option needs and does.
pub(super) fn option_text(library: &Library, record: &Value, rank: usize) -> String {
    let writer = Writer::new(library);
    let needs = prerequisite(&requirements(writer, &record["prerequisite"]));
    let text = writer.text(&record["entries"], rank);
    joined([needs, text].into_iter(), "\n\n")
}

/// An option as the list of a choice has it.
pub(super) fn option(library: &Library, record: &Value) -> ChoiceOption {
    let needs = &record["prerequisite"];
    let level = needs.as_array().and_then(|ways| {
        let level = &ways.first()?["level"];
        level["level"].as_u64().or(level.as_u64())
    });
    let needs = requirements(Writer::new(library), needs);
    // The level has a field of its own.
    let is_level = |part: &&str| {
        level.is_some_and(|level| part.starts_with(&ordinal(level)) && part.ends_with("level"))
    };
    let needs: Vec<&str> = needs.split(", ").filter(|part| !is_level(part)).collect();
    let needs = needs.join(", ");
    ChoiceOption {
        name: plain(field(record, "name")),
        level: level.and_then(|level| u8::try_from(level).ok()),
        needs: (!needs.is_empty()).then_some(needs),
    }
}

/// A text without numbers, such as a condition or a rule.
pub(super) fn text(library: &Library, kind: ContentKind, record: &Value) -> Mapped {
    let writer = Writer::new(library);
    let text = if record["rows"].is_array() {
        let mut table = record.clone();
        table["type"] = "table".into();
        writer.text(&table, 4)
    } else {
        writer.text(&record["entries"], 3)
    };
    Mapped {
        name: field(record, "name").to_owned(),
        kind,
        description: text,
        data: ContentData::Text,
        item: ItemFacts::default(),
        notes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn library(file: Value) -> Library {
        let mut library = Library::default();
        library.add(file.as_object().expect("a file").clone());
        library
    }

    fn race_of(record: Value, parent: Option<&str>) -> (RaceData, Mapped) {
        let entry = race(&Library::default(), &record, parent);
        let ContentData::Race(data) = &entry.data else {
            panic!("{:?} is no race", entry.data);
        };
        (data.clone(), entry)
    }

    #[test]
    fn a_race_has_its_traits_and_numbers() {
        let (data, entry) = race_of(
            json!({
                "name": "Ashling", "size": ["S"], "speed": { "walk": 25, "fly": 25 }, "darkvision": 60,
                "ability": [{ "dex": 2, "choose": { "from": ["str", "wis"], "count": 1 } }],
                "languageProficiencies": [{ "common": true, "deep speech": true, "anyStandard": 1, "other": true }],
                "skillProficiencies": [{ "stealth": true, "choose": { "from": ["arcana", "sleight of hand"] } }],
                "toolProficiencies": [{ "smith's tools": true, "anyArtisansTool": 1,
                    "choose": { "from": ["anyGamingSet", "lute|phb"], "count": 2 } }],
                "weaponProficiencies": [{ "longsword|phb": true, "martial": true, "net": false }],
                "armorProficiencies": [{ "light": true, "shield|phb": true }],
                "feats": [{ "any": 1 }],
                "additionalSpells": [{ "ability": "int", "innate": { "1": ["light#c", "bless"], "3": ["fly"] },
                    "known": { "1": [{ "choose": "level=0|class=wizard" }] } }],
                "entries": [
                    "Small and grey.",
                    { "name": "Age", "type": "entries", "entries": ["Short."] },
                    { "name": "Ashen.", "type": "entries", "entries": [
                        "Your hit point maximum increases by 1, and it increases by 1 every time you gain a level.",
                    ] },
                ],
            }),
            None,
        );

        assert_eq!(entry.name, "Ashling");
        assert_eq!(entry.notes, Vec::<String>::new());
        assert_eq!(data.abilities, [(Ability::Dexterity, 2)].into());
        assert_eq!((data.free_abilities, data.size), (1, Some(Size::Small)));
        assert_eq!(
            (data.speed_ft, &*data.senses),
            (Some(25), "darkvision 60 ft.")
        );
        assert_eq!(data.traits, ["Ashen"]);
        assert_eq!((data.hit_points, data.feat), (1, true));
        let training = &data.training;
        assert_eq!(training.languages, ["Common", "Deep Speech"]);
        assert_eq!(training.skills, [Skill::Stealth]);
        let skills = training.skill_choice.as_ref().expect("a choice");
        assert_eq!(skills.from, [Skill::Arcana, Skill::SleightOfHand]);
        assert_eq!(training.tools, ["smith's tools"]);
        assert_eq!(training.weapons, ["longsword", "martial weapons"]);
        assert_eq!(training.armor, ["light armor", "shields"]);
        let choices: Vec<(TrainingKind, u8, Vec<&str>)> = training
            .choices
            .iter()
            .map(|choice| {
                let from = choice.from.iter().map(String::as_str).collect();
                (choice.kind, choice.choose, from)
            })
            .collect();
        assert_eq!(choices.len(), 3);
        assert!(choices.contains(&(TrainingKind::Tool, 1, vec!["artisan's tools"])));
        assert!(choices.contains(&(TrainingKind::Tool, 2, vec!["gaming set", "lute"])));
        let cantrips: Vec<(Option<&str>, Option<&str>)> = data
            .cantrips
            .iter()
            .map(|cantrip| (cantrip.name.as_deref(), cantrip.class.as_deref()))
            .collect();
        assert_eq!(cantrips, [(None, Some("Wizard")), (Some("Light"), None)]);
        assert!(
            entry
                .description
                .starts_with("Small and grey.\n\n### Age\n\nShort.")
        );
    }

    #[test]
    fn a_subrace_belongs_to_its_race() {
        let entries = json!([{ "type": "section", "entries": [
            { "name": "Coal", "entries": ["Black.", { "name": "Hot", "entries": ["Warm."] }] },
        ] }]);

        let (data, entry) = race_of(
            json!({
                "name": "Coal", "entries": entries, "size": ["S", "M"], "speed": 30, "overwrite": {},
                "ability": [{ "cha": -2, "choose": { "weighted": {} } }, { "str": 1 }],
                "additionalSpells": [{ "ability": { "choose": ["wis"] }, "innate": { "_": ["light#c"] } }],
            }),
            Some("Ashling"),
        );

        assert_eq!(entry.name, "Ashling (Coal)");
        assert_eq!(data.of.as_deref(), Some("Ashling"));
        assert_eq!((data.size, data.speed_ft), (None, Some(30)));
        assert_eq!(data.traits, ["Hot"]);
        assert_eq!(data.cantrips[0].ability, Ability::Wisdom);
        assert_eq!(entry.description, "Black.\n\n### Hot\n\nWarm.");
        assert_eq!(entry.notes.len(), 5, "{:?}", entry.notes);
        let named = |name: &str| race_of(json!({ "name": name }), Some("Elf")).1.name;
        assert_eq!(named(""), "Elf");
        assert_eq!(named("Wood Elf"), "Wood Elf");
    }

    /// The items of an option, such as `2 any simple weapon, 1 Pouch`.
    fn listed(option: &EquipmentOption) -> String {
        let items = option.items.iter().map(|item| {
            let any = if item.any { "any " } else { "" };
            format!("{} {any}{}", item.count, item.name)
        });
        items.collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn a_background_has_its_feature_kit_and_person() {
        let table = |label: &str, caption: Value| json!({ "type": "table", "caption": caption, "colLabels": ["d6", label], "rows": [["1", "It is {@b so}."]] });
        let library = library(json!({ "item": [{ "name": "Ash Urn", "source": "X" }] }));
        let entry = background(
            &library,
            &json!({
                "name": "Sweeper",
                "skillProficiencies": [{ "any": 2 }],
                "startingEquipment": [
                    { "a": ["leather armor|phb"], "b": [{ "equipmentType": "weaponSimple", "quantity": 2 }],
                      "c": [{ "value": 1550 }], "d": [{ "special": "purse", "containsValue": 100 }] },
                    { "_": ["ash urn|x", { "item": "torch|phb", "quantity": 5 },
                        { "item": "x", "displayName": "a {@b broom}" },
                        { "equipmentType": "odd" }, { "value": 1200 }, { "special": "pouch", "containsValue": 34 }] },
                ],
                "entries": [
                    { "type": "list", "items": [{ "type": "item", "name": "Languages:", "entry": "none" }] },
                    { "name": "Feature: Chimneys", "type": "entries", "entries": ["You climb."] },
                    { "name": "Suggested Characteristics", "type": "entries", "entries": [
                        table("Personality Trait", json!(null)), table("Characteristic", json!("Ideal")),
                        table("Bond", json!(null)), table("Flaw", json!(null)), table("Other", json!(null)),
                    ] },
                ],
            }),
        );

        let ContentData::Background(data) = &entry.data else {
            panic!("{:?} is no background", entry.data);
        };
        assert_eq!(data.feature, "Chimneys");
        assert!(
            entry
                .description
                .contains("- **Languages:** none\n\n### Chimneys\n\nYou climb.")
        );
        assert_eq!(
            data.training
                .skill_choice
                .as_ref()
                .map(|choice| choice.choose),
            Some(2)
        );
        assert_eq!((data.coins.gp, data.coins.sp, data.coins.cp), (12, 3, 4));
        let lines: Vec<Vec<String>> = data
            .equipment
            .iter()
            .map(|line| line.options.iter().map(listed).collect())
            .collect();
        assert_eq!(
            lines,
            [
                vec![
                    "1 Leather",
                    "2 any simple weapon",
                    "1 15 gp, 5 sp",
                    "1 Purse with 1 gp"
                ],
                vec!["1 Ash Urn, 5 Torch, 1 A broom, 1 odd, 1 Pouch"],
            ]
        );
        let person = &data.characteristics;
        for list in [
            &person.personality,
            &person.ideals,
            &person.bonds,
            &person.flaws,
        ] {
            assert_eq!(*list, ["It is so."]);
        }
        assert_eq!(
            background(&library, &json!({ "name": "Bare" })).notes.len(),
            1
        );
    }

    #[test]
    fn sentences_name_the_equipment() {
        let lines = json!([
            "(a) a {@item shield|phb} and {@filter simple weapons|items|x} or (b) {@item arrow|phb|20 arrows}, or (c) two {@item handaxe|phb}{@b s} (if proficient)",
            "some string",
            "a {@item broken",
        ]);

        let found = equipment_in(&Library::default(), &lines);

        let first = &found[0].options;
        assert_eq!(first.len(), 3);
        assert_eq!(
            (&*first[0].items[0].name, first[0].items[0].any),
            ("Shield", false)
        );
        assert_eq!(
            (&*first[0].items[1].name, first[0].items[1].any),
            ("simple weapon", true)
        );
        assert_eq!(
            (&*first[1].items[0].name, first[1].items[0].count),
            ("Arrow", 20)
        );
        assert_eq!(
            (&*first[2].items[0].name, first[2].items[0].count),
            ("Handaxe", 2)
        );
        assert!(first[2].if_proficient);
        assert_eq!(found[1].options[0].items[0].name, "Some string");
        assert_eq!(found[2].options[0].items[0].name, "A {@item broken");
        for (word, number) in [
            ("three", 3),
            ("four", 4),
            ("five", 5),
            ("ten", 10),
            ("twenty", 20),
        ] {
            assert_eq!(number_in(word), Some(number));
        }
    }

    #[test]
    fn a_feat_says_what_it_needs_and_raises() {
        let entry = feat(
            &Library::default(),
            &json!({
                "name": "Ashen", "prerequisite": [{ "level": 4 }], "entries": ["You smoulder."],
                "ability": [{ "con": 1, "choose": { "from": ["str", "dex"], "amount": 1 } }],
            }),
        );

        assert_eq!(
            entry.description,
            "*Prerequisite: 4th level*\n\nYour Constitution score increases by 1. \
             1 of these increases by 1: Strength, Dexterity.\n\nYou smoulder."
        );
        assert_eq!(entry.kind, ContentKind::Feat);
    }

    #[test]
    fn an_option_knows_its_level_and_its_other_needs() {
        let library = Library::default();
        let record = json!({
            "name": "{@b Smoke}", "entries": ["Puff."],
            "prerequisite": [{ "level": { "level": 5, "class": { "name": "Brute" } }, "pact": "Tome" }],
        });

        let made = option(&library, &record);
        let entry = feature(&library, &record);

        assert_eq!((&*made.name, made.level), ("Smoke", Some(5)));
        assert_eq!(made.needs.as_deref(), Some("Pact of the Tome"));
        assert_eq!(option(&library, &json!({ "name": "X" })).needs, None);
        assert_eq!(
            entry.description,
            "*Prerequisite: 5th brute level, Pact of the Tome*\n\nPuff."
        );
        assert!(matches!(entry.data, ContentData::Feature(data) if data.text == entry.description));
    }

    #[test]
    fn a_table_of_its_own_is_a_text() {
        let library = Library::default();
        let table = json!({ "name": "Winds", "colLabels": ["d4"], "rows": [["1"]] });
        let rule = json!({ "name": "Wind", "entries": ["It blows."] });

        let table = text(&library, ContentKind::Rule, &table);
        let rule = text(&library, ContentKind::Condition, &rule);

        assert_eq!(table.description, "| d4 |\n|---|\n| 1 |");
        assert_eq!(
            (rule.kind, &*rule.description),
            (ContentKind::Condition, "It blows.")
        );
    }
}
