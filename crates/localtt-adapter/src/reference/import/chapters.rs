//! The chapters of the rules that the pinned dataset leaves out, such as the
//! ones about combat.
//!
//! A later revision of Open5e has all of the same document: `RuleSet.json` lists
//! the chapters and `Rule.json` their sections.

use std::path::Path;

use serde_json::{Value, json};

use crate::reference::import::{
    ImportError,
    open5e::{corrupt, read_records},
};

/// The file with the chapters.
pub(super) const FILE: &str = "RuleSet.json";

/// Reads the chapters in `dir` that `known` does not have, as records of the
/// form that `known` has.
pub(super) fn missing_chapters(dir: &Path, known: &[Value]) -> Result<Vec<Value>, ImportError> {
    let sections = read_records(dir, "Rule")?;
    let mut chapters = Vec::new();
    for record in &read_records(dir, "RuleSet")? {
        let fields = &record["fields"];
        let (Some(key), Some(name)) = (record["pk"].as_str(), fields["name"].as_str()) else {
            return Err(corrupt(FILE, "a chapter has no key or no name".to_owned()));
        };
        // One chapter is called `Background` here and `Backgrounds` there.
        let is_known = known
            .iter()
            .filter_map(|record| record["name"].as_str())
            .any(|other| other == name || other.strip_suffix('s') == Some(name));
        if is_known {
            continue;
        }
        let mut parts: Vec<&Value> = sections
            .iter()
            .map(|record| &record["fields"])
            .filter(|fields| fields["ruleset"] == key)
            .collect();
        parts.sort_by_key(|fields| fields["index"].as_u64());
        let text: Vec<String> = Some(clean(&fields["desc"]))
            .filter(|text| !text.is_empty())
            .into_iter()
            .chain(parts.into_iter().map(section))
            .collect();
        chapters.push(json!({ "name": name, "desc": text.join("\n\n") }));
    }
    Ok(chapters)
}

/// One section under its heading.
fn section(fields: &Value) -> String {
    let level = fields["initialHeaderLevel"].as_u64().unwrap_or(2);
    let marks = "#".repeat(usize::try_from(level).unwrap_or(2).clamp(2, 6));
    let name = fields["name"].as_str().unwrap_or_default();
    format!("{marks} {name}\n\n{}", clean(&fields["desc"]))
}

fn clean(text: &Value) -> String {
    let text = text.as_str().unwrap_or_default();
    text.replace("\r\n", "\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn read(chapters: &Value, sections: &Value) -> Result<Vec<Value>, ImportError> {
        let dir = TempDir::new().expect("a temporary directory");
        for (name, value) in [("RuleSet", chapters), ("Rule", sections)] {
            fs::write(dir.path().join(format!("{name}.json")), value.to_string())
                .expect("the file writes");
        }
        let known = [json!({ "name": "Armor" }), json!({ "name": "Backgrounds" })];
        missing_chapters(dir.path(), &known)
    }

    #[test]
    fn a_missing_chapter_has_its_sections_in_order() {
        let chapter = |key: &str, name: &str, text: &str| json!({ "pk": key, "fields": { "name": name, "desc": text } });
        let section = |set: &str, index: u8, level: u8, name: &str| {
            json!({ "fields": {
                "ruleset": set,
                "index": index,
                "initialHeaderLevel": level,
                "name": name,
                "desc": format!("About it.\r\n{name}.\r\n"),
            }})
        };

        let chapters = read(
            &json!([
                chapter("a", "Armor", "Known."),
                chapter("b", "Background", "Known by another name."),
                chapter("c", "Cover", "Walls help.\n"),
                chapter("r", "Races", ""),
            ]),
            &json!([
                section("c", 10, 3, "Total"),
                section("c", 2, 2, "Half"),
                section("a", 1, 2, "Leather"),
                section("r", 1, 2, "Age"),
            ]),
        );

        assert_eq!(
            chapters.expect("the files are fine"),
            [
                json!({
                    "name": "Cover",
                    "desc": "Walls help.\n\n## Half\n\nAbout it.\nHalf.\n\n### Total\n\nAbout it.\nTotal.",
                }),
                json!({ "name": "Races", "desc": "## Age\n\nAbout it.\nAge." }),
            ]
        );
    }

    #[test]
    fn a_chapter_without_a_name_is_a_broken_file() {
        let broken = read(&json!([{ "pk": "a", "fields": {} }]), &json!([]));
        assert!(matches!(broken, Err(ImportError::Corrupt { .. })));
    }
}
