//! The records of the files, the ones that copy another, and finding one by the
//! reference that others make to it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// A copy of a copy of a copy; more than this is a circle.
const MAX_COPIES: usize = 8;

/// Where the notes about a merged copy are, until its entry is made.
const NOTES: &str = "_notes";

/// The records of some files, by kind.
type Records = BTreeMap<String, Vec<Value>>;

/// Every record of some files, and those of other files that they build on.
#[derive(Debug, Default)]
pub(super) struct Library {
    records: Records,
    /// Records that are only looked up, and never become entries.
    others: Records,
    /// The sources of the others that a record copies.
    copied_from: BTreeSet<String>,
}

impl Library {
    /// Adds the records of a file. The kinds are the lists at its top.
    pub(super) fn add(&mut self, file: Map<String, Value>) {
        extend(&mut self.records, file);
    }

    /// Adds the records of a file that the others may copy or refer to.
    pub(super) fn add_other(&mut self, file: Map<String, Value>) {
        extend(&mut self.others, file);
    }

    /// The sources of the other files that a record copies, after
    /// [`Self::merge_copies`].
    pub(super) const fn copied_from(&self) -> &BTreeSet<String> {
        &self.copied_from
    }

    /// The records of a kind that may be copied or referred to, the own first.
    fn known(&self, kind: &str) -> impl Iterator<Item = &Value> + Clone {
        let others = self.others.get(kind).map_or(&[][..], Vec::as_slice);
        self.all(kind).iter().chain(others)
    }

    /// The records of a kind in the order of the files.
    pub(super) fn all(&self, kind: &str) -> &[Value] {
        self.records.get(kind).map_or(&[], Vec::as_slice)
    }

    /// The kinds there are, with how many records each has.
    pub(super) fn kinds(&self) -> impl Iterator<Item = (&str, usize)> {
        self.records
            .iter()
            .map(|(kind, records)| (kind.as_str(), records.len()))
    }

    /// Merges every record that copies another one with it, and takes out those
    /// that copy one that is not there. Returns a line for each of these.
    pub(super) fn merge_copies(&mut self) -> Vec<String> {
        let mut missing = Vec::new();
        let mut merged = BTreeMap::new();
        for (kind, records) in &self.records {
            let mut originals = Originals {
                own: records,
                others: self.others.get(kind).map_or(&[], Vec::as_slice),
                copied_from: &mut self.copied_from,
            };
            let mut kept = Vec::with_capacity(records.len());
            for record in records {
                match originals.merge(record, 0) {
                    Ok(record) => kept.push(record),
                    Err(why) => missing.push(format!("{kind} {}: {why}", field(record, "name"))),
                }
            }
            merged.insert(kind.clone(), kept);
        }
        self.records = merged;
        missing
    }

    /// The feature of a class that a reference such as `Name|Class|Source|3`
    /// means.
    pub(super) fn class_feature(&self, reference: &str) -> Option<&Value> {
        let parts = lower_parts(reference);
        self.known("classFeature").find(|record| {
            matches(record, "name", parts.first())
                && matches(record, "className", parts.get(1))
                && matches_if_given(record, "classSource", parts.get(2))
                && level_matches(record, parts.get(3))
        })
    }

    /// The feature of a subclass that a reference such as
    /// `Name|Class|Source|Subclass|Source|3` means.
    pub(super) fn subclass_feature(&self, reference: &str) -> Option<&Value> {
        let parts = lower_parts(reference);
        self.known("subclassFeature").find(|record| {
            matches(record, "name", parts.first())
                && matches(record, "className", parts.get(1))
                && matches_if_given(record, "classSource", parts.get(2))
                && matches(record, "subclassShortName", parts.get(3))
                && matches_if_given(record, "subclassSource", parts.get(4))
                && level_matches(record, parts.get(5))
        })
    }

    /// The record of these files that `Name|Source` means: that of the source,
    /// or else the first with the name.
    pub(super) fn named(&self, kind: &str, reference: &str) -> Option<&Value> {
        named(self.all(kind).iter(), reference)
    }

    /// As [`Self::named`], also in the files that these build on. For what a
    /// record says, and not for what its entry is called.
    pub(super) fn known_as(&self, kind: &str, reference: &str) -> Option<&Value> {
        named(self.known(kind), reference)
    }
}

/// Adds the records of a file. The kinds are the lists at its top.
fn extend(records: &mut Records, file: Map<String, Value>) {
    for (kind, value) in file {
        if let (false, Value::Array(new)) = (kind.starts_with('_'), value) {
            let new = new.into_iter().filter(Value::is_object);
            records.entry(kind).or_default().extend(new);
        }
    }
}

fn named<'a>(
    records: impl Iterator<Item = &'a Value> + Clone,
    reference: &str,
) -> Option<&'a Value> {
    let parts = lower_parts(reference);
    let mut same_name = records.filter(|record| matches(record, "name", parts.first()));
    same_name
        .clone()
        .find(|record| matches(record, "source", parts.get(1)))
        .or_else(|| same_name.next())
}

/// A text field, trimmed; empty when there is none.
pub(super) fn field<'a>(record: &'a Value, key: &str) -> &'a str {
    record[key].as_str().unwrap_or_default().trim()
}

/// The level at the end of a reference to a feature.
pub(super) fn level_of(reference: &str, at: usize) -> Option<u8> {
    reference.split('|').nth(at)?.trim().parse().ok()
}

/// Takes the notes about a merged copy out of a record.
pub(super) fn take_notes(record: &mut Value) -> Vec<String> {
    let notes = record
        .as_object_mut()
        .and_then(|record| record.remove(NOTES));
    let notes = notes.as_ref().and_then(Value::as_array);
    notes
        .into_iter()
        .flatten()
        .filter_map(|note| note.as_str().map(str::to_owned))
        .collect()
}

fn lower_parts(reference: &str) -> Vec<String> {
    reference
        .split('|')
        .map(|part| part.trim().to_lowercase())
        .collect()
}

fn matches(record: &Value, key: &str, wanted: Option<&String>) -> bool {
    wanted.is_some_and(|wanted| field(record, key).to_lowercase() == *wanted)
}

fn matches_if_given(record: &Value, key: &str, wanted: Option<&String>) -> bool {
    wanted.is_none_or(String::is_empty) || matches(record, key, wanted)
}

fn level_matches(record: &Value, wanted: Option<&String>) -> bool {
    wanted.is_none_or(String::is_empty)
        || record["level"].as_u64() == wanted.and_then(|level| level.parse().ok())
}

/// What the records of a kind can be copies of.
struct Originals<'a> {
    own: &'a [Value],
    others: &'a [Value],
    copied_from: &'a mut BTreeSet<String>,
}

impl<'a> Originals<'a> {
    /// The record with everything it copies.
    fn merge(&mut self, record: &Value, depth: usize) -> Result<Value, String> {
        let Some(copy) = record.get("_copy").and_then(Value::as_object) else {
            return Ok(record.clone());
        };
        let name = copy.get("name").and_then(Value::as_str).unwrap_or_default();
        let source = copy.get("source").and_then(Value::as_str);
        let missing = || {
            let source = source.unwrap_or("the same book");
            format!("it copies {name} of {source}, which is not in these files")
        };
        // Whatever tells the original from others of the name, such as its class.
        let is_original = |other: &&Value| {
            copy.iter()
                .filter(|(key, value)| !key.starts_with('_') && value.is_string())
                .all(|(key, value)| {
                    let wanted = value.as_str().unwrap_or_default();
                    field(other, key).eq_ignore_ascii_case(wanted.trim())
                })
        };
        if depth > MAX_COPIES {
            return Err(missing());
        }
        let find = |records: &'a [Value]| {
            let mut records = records.iter();
            records.find(|other| *other != record && is_original(other))
        };
        let (own, others) = (self.own, self.others);
        let original = match find(own) {
            Some(original) => original,
            None => {
                let original = find(others).ok_or_else(missing)?;
                self.copied_from
                    .insert(field(original, "source").to_owned());
                original
            }
        };
        let mut merged = self.merge(original, depth + 1)?;
        let mut notes = take_notes(&mut merged);
        let (Some(fields), Some(own)) = (merged.as_object_mut(), record.as_object()) else {
            return Err(missing());
        };
        if let Some(changes) = copy.get("_mod").and_then(Value::as_object) {
            for (path, changes) in changes {
                let changes = match changes {
                    Value::Array(changes) => changes.as_slice(),
                    one => std::slice::from_ref(one),
                };
                for change in changes {
                    if !apply(fields, path, change) {
                        let mode = change["mode"].as_str().or(change.as_str());
                        let mode = mode.unwrap_or("a change");
                        notes.push(format!(
                            "it is a copy of {name}, and {mode} of {path} was not carried over"
                        ));
                    }
                }
            }
        }
        if copy.contains_key("_templates") {
            notes.push(format!(
                "it is a copy of {name} with a template that was not applied"
            ));
        }
        for (key, value) in own.iter().filter(|(key, _)| *key != "_copy") {
            fields.insert(key.clone(), value.clone());
        }
        if !notes.is_empty() {
            fields.insert(NOTES.to_owned(), notes.into());
        }
        Ok(merged)
    }
}

/// Changes what a copy says at `path`; whether that was understood.
fn apply(fields: &mut Map<String, Value>, path: &str, change: &Value) -> bool {
    if change == "remove" {
        fields.remove(path);
        return true;
    }
    let mode = change["mode"].as_str().unwrap_or_default();
    if mode == "replaceTxt" {
        return replace_text(fields, path, change);
    }
    let Some(target) = value_at(fields, path) else {
        return false;
    };
    let items = match &change["items"] {
        Value::Null => Vec::new(),
        Value::Array(items) => items.clone(),
        one => vec![one.clone()],
    };
    if target.is_null() {
        *target = Value::Array(Vec::new());
    }
    let Some(list) = target.as_array_mut() else {
        return false;
    };
    match mode {
        "appendArr" => list.extend(items),
        "appendIfNotExistsArr" => {
            let new: Vec<Value> = items
                .into_iter()
                .filter(|item| !list.contains(item))
                .collect();
            list.extend(new);
        }
        "prependArr" => {
            list.splice(0..0, items);
        }
        "insertArr" => {
            let at = change["index"]
                .as_u64()
                .and_then(|at| usize::try_from(at).ok());
            let at = at.unwrap_or(list.len()).min(list.len());
            list.splice(at..at, items);
        }
        "replaceArr" | "replaceOrAppendArr" => {
            let place = position(list, &change["replace"]);
            match place {
                Some(at) => {
                    list.splice(at..=at, items);
                }
                None if mode == "replaceOrAppendArr" => list.extend(items),
                None => return false,
            }
        }
        "removeArr" => {
            let names: Vec<&Value> = match (&change["names"], &change["items"]) {
                (Value::Array(names), _) | (Value::Null, Value::Array(names)) => {
                    names.iter().collect()
                }
                (Value::Null, name) | (name, _) => vec![name],
            };
            for name in names {
                match position(list, name) {
                    Some(at) => {
                        list.remove(at);
                    }
                    None => return false,
                }
            }
        }
        _ => return false,
    }
    true
}

/// The value at a path such as `inherits.entries`; a new one when only the last
/// step is missing.
fn value_at<'a>(fields: &'a mut Map<String, Value>, path: &str) -> Option<&'a mut Value> {
    match path.split_once('.') {
        Some((first, rest)) => value_at(fields.get_mut(first)?.as_object_mut()?, rest),
        None => Some(fields.entry(path.to_owned()).or_insert(Value::Null)),
    }
}

/// Where the item is that a change names by its name, its place or its text.
fn position(list: &[Value], wanted: &Value) -> Option<usize> {
    if let Some(at) = wanted["index"].as_u64() {
        return usize::try_from(at).ok().filter(|at| *at < list.len());
    }
    list.iter()
        .position(|item| item == wanted || (wanted.is_string() && item["name"] == *wanted))
}

/// Replaces a text everywhere under `path`, or in the whole record for `*`. A
/// search pattern is not understood.
fn replace_text(fields: &mut Map<String, Value>, path: &str, change: &Value) -> bool {
    let (Some(from), Some(to)) = (change["replace"].as_str(), change["with"].as_str()) else {
        return false;
    };
    let is_pattern = from.contains(['\\', '[', ']', '(', ')', '^', '$', '*', '+', '?', '|']);
    if from.is_empty() || is_pattern {
        return false;
    }
    let any_case = change["flags"]
        .as_str()
        .is_some_and(|flags| flags.contains('i'));
    let change = |value: &mut Value| replace_in(value, from, to, any_case);
    if path == "*" {
        let entries = fields.iter_mut().filter(|(key, _)| !is_identity(key));
        entries.for_each(|(_, value)| change(value));
        true
    } else {
        value_at(fields, path).is_some_and(|value| {
            change(value);
            true
        })
    }
}

/// Whether a field says which record it is.
fn is_identity(key: &str) -> bool {
    matches!(key, "name" | "source" | "className" | "classSource")
}

fn replace_in(value: &mut Value, from: &str, to: &str, any_case: bool) {
    match value {
        Value::String(text) if any_case => *text = replaced_any_case(text, from, to),
        Value::String(text) => *text = text.replace(from, to),
        Value::Array(items) => {
            for item in items {
                replace_in(item, from, to, any_case);
            }
        }
        Value::Object(fields) => {
            for value in fields.values_mut() {
                replace_in(value, from, to, any_case);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn replaced_any_case(text: &str, from: &str, to: &str) -> String {
    // Lowering ASCII letters keeps every place where it is.
    let lower = text.to_ascii_lowercase();
    let from = from.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut kept = 0;
    for (at, _) in lower.match_indices(&from) {
        out.push_str(&text[kept..at]);
        out.push_str(to);
        kept = at + from.len();
    }
    out.push_str(&text[kept..]);
    out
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

    #[test]
    fn a_copy_has_the_fields_of_the_original_and_its_own() {
        let mut library = library(json!({
            "_meta": [1],
            "monster": [
                { "name": "Wolf", "source": "A", "hp": 11, "trait": [
                    { "name": "Smell" }, { "name": "Pack" }, { "name": "Howl" },
                ], "text": "The wolf bites the Wolf." },
                { "name": "Ash Wolf", "source": "B", "hp": 20, "_copy": {
                    "name": "wolf", "source": "a",
                    "_mod": {
                        "*": { "mode": "replaceTxt", "replace": "the wolf", "with": "it", "flags": "i" },
                        "trait": [
                            { "mode": "appendArr", "items": { "name": "Fire" } },
                            { "mode": "appendIfNotExistsArr", "items": { "name": "Fire" } },
                            { "mode": "prependArr", "items": [{ "name": "First" }] },
                            { "mode": "insertArr", "index": 1, "items": { "name": "Second" } },
                            { "mode": "replaceArr", "replace": "Pack", "items": { "name": "Herd" } },
                            { "mode": "replaceOrAppendArr", "replace": "None", "items": { "name": "Last" } },
                            { "mode": "removeArr", "names": "Smell" },
                            { "mode": "removeArr", "names": ["Howl"] },
                        ],
                    },
                } },
            ],
        }));

        let missing = library.merge_copies();

        assert_eq!(missing, Vec::<String>::new());
        let copy = &library.all("monster")[1];
        assert_eq!(copy["name"], "Ash Wolf");
        assert_eq!(copy["hp"], 20);
        assert_eq!(copy["text"], "it bites it.");
        let traits: Vec<&str> = copy["trait"]
            .as_array()
            .expect("the traits")
            .iter()
            .map(|one| field(one, "name"))
            .collect();
        assert_eq!(traits, ["First", "Second", "Herd", "Fire", "Last"]);
        assert_eq!(library.kinds().collect::<Vec<_>>(), [("monster", 2)]);
    }

    #[test]
    fn a_change_that_is_not_understood_becomes_a_note() {
        let mut library = library(json!({ "item": [
            { "name": "Rope", "source": "A", "entries": ["long"], "weight": 1, "value": 2 },
            { "name": "Cord", "source": "A", "_copy": {
                "name": "Rope", "source": "A", "_templates": [{}],
                "_mod": {
                    "weight": { "mode": "scalarAdd", "scalar": 2 },
                    "value": "remove",
                    "entries": [
                        { "mode": "replaceTxt", "replace": "l(o)ng", "with": "short" },
                        { "mode": "replaceArr", "replace": "nowhere", "items": "x" },
                        { "mode": "removeArr", "names": "nowhere" },
                        { "mode": "somethingArr", "items": "x" },
                    ],
                    "other.place": { "mode": "appendArr", "items": "x" },
                },
            } },
        ] }));

        library.merge_copies();

        let mut copy = library.all("item")[1].clone();
        assert_eq!(copy.get("value"), None);
        assert_eq!(copy["entries"], json!(["long"]));
        let notes = take_notes(&mut copy);
        assert_eq!(notes.len(), 7, "{notes:?}");
        assert!(notes[0].contains("Rope"), "{notes:?}");
        assert_eq!(take_notes(&mut copy), Vec::<String>::new());
    }

    #[test]
    fn another_file_is_only_looked_things_up_in() {
        let mut library = library(json!({ "item": [
            { "name": "Rope", "source": "B", "value": 1 },
            { "name": "Cord", "source": "B", "_copy": { "name": "Rope", "source": "B" } },
            { "name": "Whip", "source": "B", "_copy": { "name": "Lash", "source": "A" } },
        ] }));
        let other = json!({
            "item": [
                { "name": "Rope", "source": "B", "value": 9 },
                { "name": "Lash", "source": "A", "_copy": { "name": "Strap", "source": "C" } },
                { "name": "Strap", "source": "C", "value": 3 },
            ],
            "classFeature": [{ "name": "Rage", "className": "Brute", "level": 1 }],
        });
        library.add_other(other.as_object().expect("a file").clone());

        let missing = library.merge_copies();

        assert_eq!(missing, Vec::<String>::new());
        let values: Vec<_> = library
            .all("item")
            .iter()
            .map(|item| &item["value"])
            .collect();
        assert_eq!(values, [1, 1, 3], "the own rope comes first");
        let copied: Vec<_> = library.copied_from().iter().collect();
        assert_eq!(copied, ["A", "C"]);
        assert!(library.named("item", "lash|a").is_none());
        assert!(library.known_as("item", "lash|a").is_some());
        assert!(library.class_feature("Rage|Brute||1").is_some());
        assert!(library.all("classFeature").is_empty());
    }

    #[test]
    fn a_copy_without_its_original_is_taken_out() {
        let mut library = library(json!({ "spell": [
            { "name": "Ball", "source": "B", "_copy": { "name": "Fireball", "source": "PHB" } },
            { "name": "One", "source": "B", "_copy": { "name": "Two", "source": "B" } },
            { "name": "Two", "source": "B", "_copy": { "name": "One", "source": "B" } },
            { "name": "Light", "source": "B" },
        ] }));

        let missing = library.merge_copies();

        assert_eq!(library.all("spell").len(), 1);
        assert_eq!(
            missing[0],
            "spell Ball: it copies Fireball of PHB, which is not in these files"
        );
        assert_eq!(missing.len(), 3);
    }

    #[test]
    fn references_find_their_record() {
        let library = library(json!({
            "classFeature": [
                { "name": "Rage", "className": "Brute", "classSource": "X", "level": 1 },
                { "name": "Rage", "className": "Brute", "classSource": "X", "level": 5 },
            ],
            "subclassFeature": [{
                "name": "Roar", "className": "Brute", "classSource": "X",
                "subclassShortName": "Lion", "subclassSource": "Y", "level": 3,
            }],
            "optionalfeature": [
                { "name": "Archery", "source": "A" }, { "name": "Archery", "source": "B" },
            ],
        }));

        let rage = library.class_feature("rage|brute|x|5");
        assert_eq!(rage.expect("the feature")["level"], 5);
        assert!(library.class_feature("Rage|Brute||1").is_some());
        assert!(library.class_feature("Rage|Brute|Z|1").is_none());
        assert!(library.subclass_feature("Roar|Brute|X|Lion|Y|3").is_some());
        assert!(library.subclass_feature("Roar|Brute|X|Bear|Y|3").is_none());
        let of = |reference| library.named("optionalfeature", reference);
        assert_eq!(of("archery|b").expect("the option")["source"], "B");
        assert_eq!(of("Archery").expect("the option")["source"], "A");
        assert_eq!(of("Defense"), None);
        assert_eq!(library.all("nothing"), &[] as &[Value]);
        assert_eq!(level_of("Rage|Brute|X|5", 3), Some(5));
        assert_eq!(level_of("Rage", 3), None);
    }
}
