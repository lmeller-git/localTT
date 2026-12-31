//! Turning the trees of entries into Markdown.

use serde_json::{Map, Value};

use crate::reference::import::fivetools::{
    library::{Library, field},
    tags::{ability, markdown, plain},
};

/// The smallest heading of Markdown. What is deeper has its name in the line.
const SMALLEST: usize = 6;

/// References can lead in a circle.
const MAX_DEPTH: usize = 24;

/// Writes entries, with the features they refer to.
#[derive(Clone, Copy, Debug)]
pub(super) struct Writer<'a> {
    library: &'a Library,
}

/// Where in the text an entry is.
#[derive(Clone, Copy)]
struct Place {
    /// The rank of the heading for the next name.
    rank: usize,
    depth: usize,
}

impl Place {
    const fn inside(self) -> Self {
        Self {
            rank: self.rank + 1,
            depth: self.depth + 1,
        }
    }

    /// A place whose names are part of the line.
    const fn in_line(self) -> Self {
        Self {
            rank: SMALLEST + 1,
            depth: self.depth + 1,
        }
    }
}

impl<'a> Writer<'a> {
    pub(super) const fn new(library: &'a Library) -> Self {
        Self { library }
    }

    /// The entries as Markdown. The first names in them become headings of
    /// `rank`, 1 being the largest.
    pub(super) fn text(self, entries: &Value, rank: usize) -> String {
        self.block(entries, Place { rank, depth: 0 })
    }

    /// The entries as one line without marks, for a cell or a short remark.
    pub(super) fn line(self, entries: &Value) -> String {
        match entries {
            Value::String(text) => one_line(&plain(text)),
            _ => one_line(&self.text(entries, SMALLEST + 1)),
        }
    }

    fn block(self, value: &Value, place: Place) -> String {
        if place.depth > MAX_DEPTH {
            return String::new();
        }
        match value {
            Value::String(text) => markdown(text.trim()),
            Value::Number(number) => number.to_string(),
            Value::Array(entries) => joined(
                entries.iter().map(|entry| {
                    let depth = place.depth + 1;
                    self.block(entry, Place { depth, ..place })
                }),
                "\n\n",
            ),
            Value::Object(entry) => self.object(value, entry, place),
            Value::Null | Value::Bool(_) => String::new(),
        }
    }

    fn object(self, value: &Value, entry: &Map<String, Value>, place: Place) -> String {
        match field(value, "type") {
            "list" => self.list(value, place),
            "table" => self.table(value),
            "tableGroup" => self.block(&value["tables"], place),
            "inset" | "insetReadaloud" | "quote" => self.quote(value, place),
            "inline" | "inlineBlock" => {
                let entries = value["entries"].as_array().into_iter().flatten();
                entries.map(|entry| self.block(entry, place)).collect()
            }
            "refClassFeature" => {
                let reference = field(value, "classFeature");
                self.reference(self.library.class_feature(reference), reference, place)
            }
            "refSubclassFeature" => {
                let reference = field(value, "subclassFeature");
                self.reference(self.library.subclass_feature(reference), reference, place)
            }
            "refOptionalfeature" => {
                let reference = field(value, "optionalfeature");
                let found = self.library.known_as("optionalfeature", reference);
                self.reference(found, reference, place)
            }
            "refFeat" => {
                let reference = field(value, "feat");
                self.reference(self.library.known_as("feat", reference), reference, place)
            }
            "abilityDc" => format!(
                "**{} save DC** = 8 + your proficiency bonus + your {} modifier",
                field(value, "name"),
                abilities(value)
            ),
            "abilityAttackMod" => format!(
                "**{} attack modifier** = your proficiency bonus + your {} modifier",
                field(value, "name").trim_end_matches(" attack modifier"),
                abilities(value)
            ),
            "abilityGeneric" => {
                let name = field(value, "name");
                let text = markdown(field(value, "text"));
                match (name.is_empty(), value["attributes"].is_array()) {
                    (true, _) => text,
                    (false, false) => format!("**{name}** = {text}"),
                    (false, true) => format!("**{name}** = {text} {} modifier", abilities(value)),
                }
            }
            "dice" | "bonus" | "bonusSpeed" | "cell" => self.cell(value),
            "link" => plain(field(value, "text")),
            "hr" => "---".to_owned(),
            "image" | "gallery" => String::new(),
            "statblock" => markdown(field(value, "name")),
            "spellcasting" => {
                let text = spellcasting(self, value);
                named(field(value, "name"), &text, place)
            }
            _ => {
                let has_name = !field(value, "name").is_empty();
                let inside = if has_name { place.inside() } else { place };
                let text = joined(
                    ["prerequisite", "entry", "entries", "items"]
                        .iter()
                        .filter_map(|key| entry.get(*key).map(|value| (*key, value)))
                        .map(|(key, value)| match (key, value) {
                            ("prerequisite", Value::String(needs)) => prerequisite(&plain(needs)),
                            ("prerequisite", _) => String::new(),
                            _ => self.block(value, inside),
                        }),
                    "\n\n",
                );
                named(field(value, "name"), &text, place)
            }
        }
    }

    /// The text of a feature that an entry refers to, or its name.
    fn reference(self, found: Option<&Value>, reference: &str, place: Place) -> String {
        let name = reference.split('|').next().unwrap_or_default();
        let Some(feature) = found else {
            return named(name, "", place);
        };
        let needs = prerequisite(&requirements(self, &feature["prerequisite"]));
        let text = self.block(&feature["entries"], place.inside());
        let text = joined([needs, text].into_iter(), "\n\n");
        named(field(feature, "name"), &text, place)
    }

    fn list(self, list: &Value, place: Place) -> String {
        let mut lines = Vec::new();
        for item in list["items"].as_array().into_iter().flatten() {
            let text = self.block(item, place.in_line());
            if field(item, "type") == "list" {
                lines.push(indented(&text, "  ", "  "));
            } else if !text.is_empty() {
                lines.push(indented(&text, "- ", "  "));
            }
        }
        let list_text = lines.join("\n");
        named(field(list, "name"), &list_text, place)
    }

    fn quote(self, quote: &Value, place: Place) -> String {
        let text = self.block(&quote["entries"], place.in_line());
        let by = match &quote["by"] {
            Value::Null => String::new(),
            by => format!("- {}", self.line(by)),
        };
        let text = joined([text, by].into_iter(), "\n\n");
        let text = named(field(quote, "name"), &text, place.in_line());
        indented(&text, "> ", "> ")
    }

    fn table(self, table: &Value) -> String {
        let rows: Vec<Vec<String>> = table["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| self.cells(row.get("row").unwrap_or(row)))
            .collect();
        let labels = table["colLabelRows"]
            .as_array()
            .and_then(|rows| rows.last())
            .unwrap_or(&table["colLabels"]);
        let mut head = self.cells(labels);
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        head.resize(head.len().max(columns), String::new());
        let text = markdown_table(&head, &rows);
        let caption = plain(field(table, "caption"));
        if caption.is_empty() || text.is_empty() {
            return text;
        }
        format!("**{caption}**\n\n{text}")
    }

    fn cells(self, row: &Value) -> Vec<String> {
        let cells = row.as_array().into_iter().flatten();
        cells.map(|cell| self.cell(cell)).collect()
    }

    /// A cell of a table as text.
    pub(super) fn cell(self, cell: &Value) -> String {
        let number = |value: &Value| value.as_i64().map(|number| number.to_string());
        match field(cell, "type") {
            "cell" => {
                let roll = &cell["roll"];
                let shown = match (number(&roll["min"]), number(&roll["max"])) {
                    (Some(from), Some(to)) => Some(format!("{from}-{to}")),
                    _ => number(&roll["exact"]),
                };
                match &cell["entry"] {
                    Value::Null => shown.unwrap_or_default(),
                    entry => self.cell(entry),
                }
            }
            "dice" => {
                let shown = field(cell, "displayText");
                if !shown.is_empty() {
                    return shown.to_owned();
                }
                let dice = cell["toRoll"].as_array().into_iter().flatten();
                let dice: Vec<String> = dice
                    .map(|dice| {
                        let count = dice["number"].as_i64().unwrap_or(1);
                        let sides = number(&dice["faces"]).unwrap_or_default();
                        let more = dice["modifier"].as_i64().filter(|more| *more != 0);
                        let more = more.map(|more| format!("{more:+}")).unwrap_or_default();
                        format!("{count}d{sides}{more}")
                    })
                    .collect();
                dice.join(" + ")
            }
            "bonus" => format!("{:+}", cell["value"].as_i64().unwrap_or(0)),
            "bonusSpeed" => format!("{:+} ft.", cell["value"].as_i64().unwrap_or(0)),
            _ if cell.is_string() => one_line(&markdown(cell.as_str().unwrap_or_default())),
            _ => one_line(&self.text(cell, SMALLEST + 1)),
        }
    }
}

/// A Markdown table; empty without rows.
pub(super) fn markdown_table(head: &[String], rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let line = |cells: &[String]| {
        let cells: Vec<String> = (0..head.len())
            .map(|at| cells.get(at).map_or("", String::as_str).replace('|', "\\|"))
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let ruler = format!("|{}", "---|".repeat(head.len()));
    let mut lines = vec![line(head), ruler];
    lines.extend(rows.iter().map(|row| line(row)));
    lines.join("\n")
}

/// The spells of a creature or a feature: its text and a line for each group.
pub(super) fn spellcasting(writer: Writer<'_>, block: &Value) -> String {
    let spells = |list: &Value| {
        let list = list.as_array().into_iter().flatten();
        let names: Vec<String> = list
            .map(|spell| match &spell["entry"] {
                Value::Null => writer.cell(spell),
                entry => writer.cell(entry),
            })
            .collect();
        names.join(", ")
    };
    let mut lines = Vec::new();
    for (key, title) in [("constant", "Constant"), ("will", "At will")] {
        if block[key].is_array() {
            lines.push(format!("- {title}: {}", spells(&block[key])));
        }
    }
    if block["ritual"].is_array() {
        lines.push(format!("- Rituals: {}", spells(&block["ritual"])));
    }
    for (key, time) in [
        ("daily", "/day"),
        ("rest", "/rest"),
        ("restLong", "/long rest"),
        ("weekly", "/week"),
        ("yearly", "/year"),
        ("recharge", ""),
        ("charges", " charges"),
        ("legendary", " legendary actions"),
    ] {
        for (count, list) in block[key].as_object().into_iter().flatten() {
            let (count, each) = match count.strip_suffix('e') {
                Some(count) => (count, " each"),
                None => (count.as_str(), ""),
            };
            let title = match key {
                "recharge" => format!("Recharge {count}-6"),
                _ => format!("{count}{time}{each}"),
            };
            lines.push(format!("- {title}: {}", spells(list)));
        }
    }
    for (level, group) in block["spells"].as_object().into_iter().flatten() {
        let title = match (level.as_str(), group["slots"].as_u64()) {
            ("0", _) => "Cantrips (at will)".to_owned(),
            (level, Some(1)) => format!("Level {level} (1 slot)"),
            (level, Some(slots)) => format!("Level {level} ({slots} slots)"),
            (level, None) => format!("Level {level}"),
        };
        lines.push(format!("- {title}: {}", spells(&group["spells"])));
    }
    let text = |key: &str| writer.text(&block[key], SMALLEST + 1);
    joined(
        [
            text("headerEntries"),
            lines.join("\n"),
            text("footerEntries"),
        ]
        .into_iter(),
        "\n\n",
    )
}

/// What somebody needs to have, out of the groups of which one is enough.
pub(super) fn requirements(writer: Writer<'_>, needs: &Value) -> String {
    let groups = needs.as_array().into_iter().flatten();
    let groups: Vec<String> = groups
        .filter_map(Value::as_object)
        .map(|group| {
            let parts = group
                .iter()
                .map(|(key, value)| requirement(writer, key, value));
            joined(parts, ", ")
        })
        .filter(|group| !group.is_empty())
        .collect();
    groups.join(" or ")
}

fn requirement(writer: Writer<'_>, key: &str, value: &Value) -> String {
    let list = |values: &Value| {
        let values = values.as_array().into_iter().flatten();
        let names: Vec<String> = values
            .map(|value| match value.as_str() {
                Some(name) => first_part(&writer.line(value), name),
                None => {
                    let shown = field(value, "displayEntry");
                    if shown.is_empty() {
                        let name = first_part(field(value, "name"), field(value, "name"));
                        let kind = field(value, "subrace");
                        [name.as_str(), kind].join(" ").trim().to_owned()
                    } else {
                        plain(shown)
                    }
                }
            })
            .collect();
        names.join(" or ")
    };
    match key {
        "level" => {
            let level = value["level"].as_u64().or(value.as_u64());
            let level = level.map_or_else(String::new, ordinal);
            let class = field(&value["class"], "name").to_lowercase();
            [level.as_str(), class.as_str(), "level"]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }
        "ability" => {
            let choices = value.as_array().into_iter().flatten();
            let choices: Vec<String> = choices
                .filter_map(Value::as_object)
                .map(|scores| {
                    let scores: Vec<String> = scores
                        .iter()
                        .map(|(code, score)| format!("{} {score}", ability(code)))
                        .collect();
                    scores.join(" and ")
                })
                .collect();
            choices.join(" or ")
        }
        "spellcasting" | "spellcasting2020" | "spellcastingFeature" => {
            "the ability to cast at least one spell".to_owned()
        }
        "proficiency" | "expertise" => {
            let kinds = value.as_array().into_iter().flatten();
            let kinds: Vec<String> = kinds
                .filter_map(Value::as_object)
                .flatten()
                .map(|(kind, what)| match (kind.as_str(), what.as_str()) {
                    ("armor", Some(what)) => format!("{what} armor"),
                    ("weapon", Some(what)) => format!("{what} weapons"),
                    (_, Some(what)) => what.to_owned(),
                    (kind, None) => kind.to_owned(),
                })
                .collect();
            format!("{key} with {}", kinds.join(" or "))
        }
        "otherSummary" => {
            let long = field(value, "entry");
            let shown = if long.is_empty() {
                field(value, "entrySummary")
            } else {
                long
            };
            plain(shown)
        }
        "pact" => format!("Pact of the {}", writer.line(value)),
        "patron" => format!("{} patron", writer.line(value)),
        "spell" => {
            let spells = value.as_array().into_iter().flatten();
            let spells: Vec<String> = spells
                .map(|spell| match spell.as_str() {
                    Some(name) => {
                        let (name, cantrip) = match name.split_once('#') {
                            Some((name, _)) => (name, " cantrip"),
                            None => (name, " spell"),
                        };
                        format!("{}{cantrip}", first_part(name, name))
                    }
                    None => plain(field(spell, "entry")),
                })
                .collect();
            spells.join(" or ")
        }
        "optionalfeature" | "feat" | "item" | "race" | "background" | "campaign" | "feature"
        | "culture" | "group" => list(value),
        "alignment" => "a certain alignment".to_owned(),
        _ => match value {
            Value::String(text) => plain(text),
            _ => key.to_owned(),
        },
    }
}

/// The name in `name|source`; a text with tags has been read already.
fn first_part(read: &str, written: &str) -> String {
    if written.contains("{@") {
        return read.to_owned();
    }
    written.split('|').next().unwrap_or(written).to_owned()
}

/// `*Prerequisite: 5th level*`, the form in which options have their needs.
pub(super) fn prerequisite(needs: &str) -> String {
    let needs = needs.trim();
    if needs.is_empty() {
        return String::new();
    }
    format!("*Prerequisite: {needs}*")
}

/// `1st`, `2nd`, `11th`.
pub(super) fn ordinal(number: u64) -> String {
    let ending = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{ending}")
}

/// The parts that are not empty, with `between` between them.
pub(super) fn joined(parts: impl Iterator<Item = String>, between: &str) -> String {
    let parts: Vec<String> = parts.filter(|part| !part.trim().is_empty()).collect();
    parts.join(between)
}

/// A text under its name: a heading, or bold in front of the text when the place
/// is too deep for one.
fn named(name: &str, text: &str, place: Place) -> String {
    let name = plain(name);
    let name = name.trim();
    if name.is_empty() {
        return text.to_owned();
    }
    if place.rank <= SMALLEST {
        let marks = "#".repeat(place.rank);
        return format!("{marks} {name}\n\n{text}").trim_end().to_owned();
    }
    run_in(name, text)
}

/// `**Name.** text`, the form of a name that is no heading.
pub(super) fn run_in(name: &str, text: &str) -> String {
    let stop = if name.ends_with(['.', ':', '!', '?']) {
        ""
    } else {
        "."
    };
    let between = if text.starts_with(['-', '|', '>', '#']) {
        "\n\n"
    } else {
        " "
    };
    format!("**{name}{stop}**{between}{text}")
        .trim_end()
        .to_owned()
}

/// The text with `first` before its first line and `rest` before the others.
fn indented(text: &str, first: &str, rest: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(at, line)| {
            let mark = if at == 0 { first } else { rest };
            format!("{mark}{line}").trim_end().to_owned()
        })
        .collect();
    lines.join("\n")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn abilities(value: &Value) -> String {
    let codes = value["attributes"].as_array().into_iter().flatten();
    let names: Vec<String> = codes.filter_map(Value::as_str).map(ability).collect();
    names.join(" or ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn written(entries: Value) -> String {
        Writer::new(&Library::default()).text(&entries, 4)
    }

    fn needs(value: Value) -> String {
        requirements(Writer::new(&Library::default()), &value)
    }

    #[test]
    fn names_become_headings_until_they_are_too_deep() {
        let text = written(json!([
            "First.",
            { "type": "entries", "name": "One", "entries": [
                { "type": "entries", "name": "Two", "entries": [
                    { "type": "section", "name": "Three", "entries": [
                        { "type": "entries", "name": "Four", "entries": ["Deep."] },
                        { "name": "Five!", "entries": [{ "type": "list", "items": ["x"] }] },
                    ] },
                ] },
            ] },
            { "type": "entries", "entries": ["Last."] },
            { "type": "image", "href": {} },
            { "type": "hr" },
        ]));

        assert_eq!(
            text,
            "First.\n\n#### One\n\n##### Two\n\n###### Three\n\n**Four.** Deep.\n\n\
             **Five!**\n\n- x\n\nLast.\n\n---"
        );
    }

    #[test]
    fn lists_quotes_and_tables_keep_their_form() {
        let text = written(json!([
            { "type": "list", "items": [
                "a {@dice 1d6}",
                { "type": "item", "name": "Bold", "entry": "text" },
                { "type": "item", "name": "Many:", "entries": ["one", "two"] },
                { "type": "list", "items": ["inner"] },
            ] },
            { "type": "inset", "name": "Aside", "entries": ["Told.", "Again."] },
            { "type": "quote", "entries": ["Hm."], "by": "Somebody" },
            { "type": "table", "caption": "Things", "colLabels": ["d6", "A|B"], "rows": [
                [{ "type": "cell", "roll": { "exact": 1 } }, "x|y"],
                { "type": "row", "row": [
                    { "type": "cell", "roll": { "min": 2, "max": 6 } },
                    { "type": "dice", "toRoll": [{ "number": 2, "faces": 8, "modifier": 1 }] },
                    { "type": "cell", "entry": { "type": "bonus", "value": 2 } },
                ] },
                [3, { "type": "dice", "displayText": "some" }, { "type": "bonusSpeed", "value": 10 }],
            ] },
            { "type": "table", "rows": [] },
        ]));

        assert_eq!(
            text,
            "- a 1d6\n- **Bold.** text\n- **Many:** one\n\n  two\n  - inner\n\n\
             > **Aside.** Told.\n>\n> Again.\n\n> Hm.\n>\n> - Somebody\n\n\
             **Things**\n\n| d6 | A\\|B |  |\n|---|---|---|\n| 1 | x\\|y |  |\n\
             | 2-6 | 2d8+1 | +2 |\n| 3 | some | +10 ft. |"
        );
    }

    #[test]
    fn numbers_of_a_caster_are_written_out() {
        let text = written(json!([
            { "type": "abilityDc", "name": "Spell", "attributes": ["wis"] },
            { "type": "abilityAttackMod", "name": "Spell attack modifier", "attributes": ["int", "cha"] },
            { "type": "abilityGeneric", "text": "Just this" },
            { "type": "abilityGeneric", "name": "Points", "text": "half your level" },
            { "type": "abilityGeneric", "name": "Points", "text": "your", "attributes": ["dex"] },
            { "type": "inline", "entries": ["a", "{@b c}"] },
            { "type": "link", "text": "there" },
        ]));

        assert_eq!(
            text,
            "**Spell save DC** = 8 + your proficiency bonus + your Wisdom modifier\n\n\
             **Spell attack modifier** = your proficiency bonus + your Intelligence or Charisma modifier\n\n\
             Just this\n\n**Points** = half your level\n\n**Points** = your Dexterity modifier\n\n\
             a**c**\n\nthere"
        );
    }

    #[test]
    fn references_bring_the_text_of_what_they_name() {
        let mut library = Library::default();
        let file = json!({
            "optionalfeature": [{
                "name": "Archery", "source": "X", "entries": ["Shoot."],
                "prerequisite": [{ "level": 5 }],
            }],
            "feat": [{ "name": "Lucky", "source": "X", "entries": ["Luck."] }],
            "classFeature": [{
                "name": "Loop", "className": "C", "level": 1,
                "entries": [{ "type": "refClassFeature", "classFeature": "Loop|C||1" }],
            }],
            "subclassFeature": [{
                "name": "Roar", "className": "C", "subclassShortName": "S", "level": 3,
                "entries": ["Loud."],
            }],
        });
        library.add(file.as_object().expect("a file").clone());

        let text = Writer::new(&library).text(
            &json!([
                { "type": "options", "count": 1, "entries": [
                    { "type": "refOptionalfeature", "optionalfeature": "Archery|X" },
                    { "type": "refOptionalfeature", "optionalfeature": "Defense" },
                ] },
                { "type": "refFeat", "feat": "Lucky|X" },
                { "type": "refSubclassFeature", "subclassFeature": "Roar|C||S||3" },
            ]),
            3,
        );

        assert_eq!(
            text,
            "### Archery\n\n*Prerequisite: 5th level*\n\nShoot.\n\n### Defense\n\n\
             ### Lucky\n\nLuck.\n\n### Roar\n\nLoud."
        );
        let circle = json!([{ "type": "refClassFeature", "classFeature": "Loop|C||1" }]);
        assert!(
            Writer::new(&library)
                .text(&circle, 3)
                .starts_with("### Loop")
        );
    }

    #[test]
    fn spellcasting_lists_its_spells() {
        let text = written(json!([{
            "type": "spellcasting", "name": "Spellcasting", "headerEntries": ["It casts."],
            "will": ["{@spell light}", { "entry": "{@spell mending}", "hidden": true }],
            "constant": ["{@spell fly}"], "ritual": ["{@spell alarm}"],
            "daily": { "1": ["a"], "2e": ["b", "c"] },
            "recharge": { "5": ["d"] },
            "spells": {
                "0": { "spells": ["e"] }, "1": { "slots": 4, "spells": ["f"] },
                "2": { "slots": 1, "spells": ["g"] }, "3": { "spells": ["h"] },
            },
            "footerEntries": ["Done."],
        }]));

        assert_eq!(
            text,
            "#### Spellcasting\n\nIt casts.\n\n- Constant: *fly*\n- At will: *light*, *mending*\n\
             - Rituals: *alarm*\n- 1/day: a\n- 2/day each: b, c\n- Recharge 5-6: d\n\
             - Cantrips (at will): e\n- Level 1 (4 slots): f\n- Level 2 (1 slot): g\n\
             - Level 3: h\n\nDone."
        );
    }

    #[test]
    fn requirements_read_as_a_sentence() {
        for (value, read) in [
            (json!([{ "level": 4 }]), "4th level"),
            (
                json!([{ "level": { "level": 11, "class": { "name": "Brute" } }, "other": "a {@b sword}" }]),
                "11th brute level, a sword",
            ),
            (
                json!([{ "ability": [{ "str": 13 }, { "dex": 13 }] }]),
                "Strength 13 or Dexterity 13",
            ),
            (
                json!([{ "race": [{ "name": "elf" }, { "name": "dwarf", "subrace": "hill" }] }]),
                "elf or dwarf hill",
            ),
            (
                json!([{ "feat": ["lucky|x"] }, { "feature": ["{@b Rage}"] }]),
                "lucky or Rage",
            ),
            (
                json!([{ "spellcasting": true }]),
                "the ability to cast at least one spell",
            ),
            (
                json!([{ "proficiency": [{ "armor": "medium" }, { "weapon": "martial" }] }]),
                "proficiency with medium armor or martial weapons",
            ),
            (
                json!([{ "pact": "Tome", "patron": "Fiend" }]),
                "Pact of the Tome, Fiend patron",
            ),
            (
                json!([{ "spell": ["eldritch blast#c", "hex|phb", { "entry": "any {@b one}" }] }]),
                "eldritch blast cantrip or hex spell or any one",
            ),
            (
                json!([{ "otherSummary": { "entry": "", "entrySummary": "claws" } }]),
                "claws",
            ),
            (
                json!([{ "race": [{ "name": "x", "displayEntry": "{@race small ones}" }] }]),
                "small ones",
            ),
            (json!([{ "alignment": ["G"] }]), "a certain alignment"),
            (json!([{ "somethingNew": true }]), "somethingNew"),
            (json!(null), ""),
        ] {
            assert_eq!(needs(value), read);
        }
        assert_eq!(prerequisite(" "), "");
        assert_eq!(ordinal(22), "22nd");
        assert_eq!(ordinal(12), "12th");
    }

    #[test]
    fn a_line_has_no_marks_and_no_breaks() {
        let library = Library::default();
        let writer = Writer::new(&library);

        assert_eq!(writer.line(&json!("a {@b b}\nc")), "a b c");
        assert_eq!(writer.line(&json!(["a", "b"])), "a b");
    }
}
