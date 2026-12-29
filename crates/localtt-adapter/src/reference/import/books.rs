//! The books that Open5e has beside the free rules.
//!
//! Later revisions keep one file for each kind of record, with other field names
//! than the pinned dataset of the rules. [`renamed`] brings such a record into
//! the form of that dataset, so that both are read by the same code.

use std::path::Path;

use localtt_engine::content::Provenance;
use serde_json::{Map, Value, json};

use crate::reference::{
    import::{
        ImportError,
        Importer,
        html,
        open5e::{Catalog, corrupt, read_records},
    },
    snapshot::SourceSnapshot,
};

/// The files a book can have, in the order they are read.
///
/// Weapons and armor are left alone: no book that has them says that they may
/// be used.
pub(crate) const FILES: [&str; 8] = [
    "Spell",
    "Monster",
    "MagicItem",
    "Race",
    "Subrace",
    "Archetype",
    "Background",
    "Feat",
];

/// The converter for a book of Open5e: a directory with a file for each kind of
/// record that it has, such as `Spell.json`.
#[derive(Clone, Debug)]
pub struct BookImporter {
    provenance: Provenance,
    leave_out: Vec<String>,
}

impl BookImporter {
    /// Creates the converter for one book.
    #[must_use]
    #[inline]
    pub const fn new(provenance: Provenance) -> Self {
        Self {
            provenance,
            leave_out: Vec::new(),
        }
    }

    /// Leaves out the records with these names, such as the ones that the
    /// licence of the book does not cover.
    ///
    /// A race is left out with its subraces.
    #[must_use]
    #[inline]
    pub fn without(mut self, names: Vec<String>) -> Self {
        self.leave_out = names;
        self
    }

    /// The records of one file, renamed; none when the book has no such file.
    fn read(&self, input: &Path, kind: &str) -> Result<Vec<Record>, ImportError> {
        if !input.join(format!("{kind}.json")).is_file() {
            return Ok(Vec::new());
        }
        let mut records = Vec::new();
        for record in &read_records(input, kind)? {
            let (Some(key), Some(fields)) = (record["pk"].as_str(), record["fields"].as_object())
            else {
                let message = "a record has no key or no fields".to_owned();
                return Err(corrupt(&format!("{kind}.json"), message));
            };
            let known = fields.get("name").and_then(Value::as_str);
            if known.is_none_or(|name| !self.leave_out.iter().any(|other| other == name)) {
                records.push(Record {
                    key: key.to_owned(),
                    value: renamed(kind, fields),
                });
            }
        }
        Ok(records)
    }
}

/// A record in the form of the pinned dataset.
struct Record {
    key: String,
    value: Value,
}

impl Importer for BookImporter {
    #[inline]
    fn format(&self) -> &'static str {
        "open5e"
    }

    #[inline]
    fn import(&self, input: &Path) -> Result<SourceSnapshot, ImportError> {
        let mut catalog = Catalog::new(self.provenance.clone());
        for record in self.read(input, "Spell")? {
            catalog.spell("Spell.json", &record.value)?;
        }
        for record in self.read(input, "Monster")? {
            catalog.monster("Monster.json", &record.value)?;
        }
        for record in self.read(input, "MagicItem")? {
            catalog.magic_item("MagicItem.json", &record.value)?;
        }
        let subraces = self.read(input, "Subrace")?;
        for mut race in self.read(input, "Race")? {
            let of_race = subraces
                .iter()
                .filter(|record| record.value["parent_race"] == race.key.as_str());
            race.value["subtypes"] = of_race.map(|record| record.value.clone()).collect();
            catalog.race("Race.json", &race.value)?;
        }
        for record in self.read(input, "Archetype")? {
            let class = record.value["char_class"].as_str().unwrap_or_default();
            let class = capitalized(class);
            let first = first_level(&class);
            catalog.subclass("Archetype.json", &class, first, &record.value)?;
        }
        for record in self.read(input, "Background")? {
            catalog.background("Background.json", &record.value)?;
        }
        for record in self.read(input, "Feat")? {
            catalog.feat("Feat.json", &record.value)?;
        }
        Ok(catalog.finish())
    }
}

/// The level at which a class of the rules chooses its subclass.
fn first_level(class: &str) -> u8 {
    match class {
        "Cleric" | "Sorcerer" | "Warlock" => 1,
        "Druid" | "Wizard" => 2,
        _ => 3,
    }
}

/// One record with the names and values of the pinned dataset.
fn renamed(kind: &str, fields: &Map<String, Value>) -> Value {
    let mut record = Map::new();
    for (key, value) in fields {
        // Lists are JSON inside a text.
        let (key, value) = match (key.strip_suffix("_json"), value.as_str()) {
            (Some(key), Some(text)) => (key, serde_json::from_str(text).unwrap_or_default()),
            _ => (key.as_str(), clean(value)),
        };
        if !value.is_null() {
            record.insert(key.to_owned(), value);
        }
    }
    match kind {
        "Spell" => spell(&mut record),
        "MagicItem" => magic_item(&mut record),
        "Race" | "Subrace" => race(&mut record),
        "Archetype" => archetype(&mut record),
        "Background" => background(&mut record),
        "Feat" => feat(&mut record),
        _ => {}
    }
    Value::Object(record)
}

fn clean(value: &Value) -> Value {
    value.as_str().map_or_else(
        || value.clone(),
        |text| Value::String(html::to_markdown(&text.replace("\r\n", "\n"))),
    )
}

fn part(record: &Map<String, Value>, key: &str) -> String {
    let text = record.get(key).and_then(Value::as_str);
    text.unwrap_or_default().trim().to_owned()
}

fn rename(record: &mut Map<String, Value>, names: &[(&str, &str)]) {
    for (from, to) in names {
        if let Some(value) = record.remove(*from) {
            record.insert((*to).to_owned(), value);
        }
    }
}

/// Spells have two forms: one names the classes in a text and the other by key.
fn spell(record: &mut Map<String, Value>) {
    rename(
        record,
        &[
            ("spell_level", "level_int"),
            ("level", "level_int"),
            ("dnd_class", "class"),
            ("range_text", "range"),
            ("requires_concentration", "concentration"),
            ("can_be_cast_as_ritual", "ritual"),
            ("requires_verbal_components", "verbal"),
            ("requires_somatic_components", "somatic"),
            ("requires_material_components", "material_needed"),
        ],
    );
    let is = |key: &str| record.get(key).and_then(Value::as_bool).unwrap_or_default();
    let letters: Vec<&str> = [
        ("verbal", "V"),
        ("somatic", "S"),
        ("material_needed", "M"),
        ("material", "M"),
    ]
    .into_iter()
    .filter_map(|(key, letter)| is(key).then_some(letter))
    .collect();
    let yes_or_no = |key: &str| json!(if is(key) { "yes" } else { "no" });
    let mut changed = vec![
        ("components", json!(letters.join(", "))),
        ("concentration", yes_or_no("concentration")),
        ("ritual", yes_or_no("ritual")),
        ("school", json!(capitalized(&part(record, "school")))),
        ("casting_time", json!(casting_time(record))),
        ("range", json!(range(&part(record, "range")))),
        ("duration", json!(capitalized(&part(record, "duration")))),
    ];
    if let Some(keys) = record.get("classes").and_then(Value::as_array) {
        let names: Vec<String> = keys
            .iter()
            .filter_map(Value::as_str)
            .map(|key| capitalized(key.rsplit('_').next().unwrap_or(key)))
            .collect();
        changed.push(("class", json!(names.join(", "))));
    } else {
        let names = part(record, "class").replace("Sorceror", "Sorcerer");
        changed.push(("class", json!(names)));
    }
    if record.contains_key("material_specified") {
        changed.push(("material", json!(part(record, "material_specified"))));
    }
    for (key, value) in changed {
        record.insert(key.to_owned(), value);
    }
}

/// `bonus-action` as `1 bonus action`, with what a reaction waits for.
fn casting_time(record: &Map<String, Value>) -> String {
    let written = part(record, "casting_time").replace('-', " ");
    let first = written.find(|sign: char| !sign.is_ascii_digit());
    let time = match first {
        Some(0) => format!("1 {written}"),
        Some(end) => format!("{} {}", &written[..end], written[end..].trim()),
        None => written,
    };
    match part(record, "reaction_condition") {
        condition if condition.is_empty() => time,
        condition => format!("{time}, which you take when {}", {
            condition.trim_start_matches("when ").trim()
        }),
    }
}

/// `60 ft` and `60 Feet` as `60 feet`.
fn range(text: &str) -> String {
    let feet = text.strip_suffix(" ft").or(text.strip_suffix(" Feet"));
    feet.map_or_else(|| capitalized(text), |feet| format!("{feet} feet"))
}

fn magic_item(record: &mut Map<String, Value>) {
    let attunement = part(record, "requires_attunement");
    if !attunement.is_empty() {
        record.insert("requires-attunement".to_owned(), json!(attunement));
    }
}

fn race(record: &mut Map<String, Value>) {
    rename(
        record,
        &[("asi_desc", "asi-desc"), ("speed_desc", "speed-desc")],
    );
    for value in record.values_mut() {
        // The names of the traits, as in `***Darkvision.***`.
        if let Some(text) = value.as_str().filter(|text| text.contains("***")) {
            let marks = text.split("***").enumerate();
            *value = marks
                .map(|(position, part)| match position % 2 {
                    0 if position == 0 => part.to_owned(),
                    0 => format!("_**{part}"),
                    _ => format!("**_{part}"),
                })
                .collect::<String>()
                .into();
        }
    }
}

/// The tables name spells in italics, which are no part of the name.
fn archetype(record: &mut Map<String, Value>) {
    let lines: Vec<String> = part(record, "desc")
        .lines()
        .map(|line| {
            if line.starts_with('|') {
                line.replace('*', "").trim_end().to_owned()
            } else {
                line.trim_end().to_owned()
            }
        })
        .collect();
    record.insert("desc".to_owned(), json!(lines.join("\n")));
}

fn background(record: &mut Map<String, Value>) {
    rename(
        record,
        &[
            ("skill_proficiencies", "skill-proficiencies"),
            ("tool_proficiencies", "tool-proficiencies"),
            ("feature", "feature-name"),
            ("feature_desc", "feature-desc"),
            ("suggested_characteristics", "suggested-characteristics"),
        ],
    );
}

fn feat(record: &mut Map<String, Value>) {
    let needs = part(record, "prerequisite");
    let needs = needs.trim_matches('*').trim();
    record.insert("prerequisite".to_owned(), json!(needs));
    if let Some(Value::Array(effects)) = record.get_mut("effects_desc") {
        for effect in effects {
            if let Some(text) = effect.as_str().map(str::trim)
                && !text.starts_with(['*', '-', '|'])
            {
                *effect = json!(format!("* {text}"));
            }
        }
    }
}

fn capitalized(text: &str) -> String {
    let mut letters = text.trim().chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use localtt_core::types::{Ability, ItemKind, Namespace};
    use localtt_engine::content::{ContentData, ContentEntry};
    use tempfile::TempDir;

    use super::*;

    fn import(
        files: &[(&str, Value)],
        leave_out: &[&str],
    ) -> Result<Vec<ContentEntry>, ImportError> {
        let dir = TempDir::new().expect("a temporary directory");
        for (name, records) in files {
            fs::write(dir.path().join(format!("{name}.json")), records.to_string())
                .expect("the file writes");
        }
        let provenance = Provenance {
            namespace: Namespace::parse("book").expect("a literal namespace"),
            source: "A Book".to_owned(),
            source_revision: "1".to_owned(),
            license: "OGL-1.0a".to_owned(),
            attribution: "By someone.".to_owned(),
            url: None,
        };
        BookImporter::new(provenance)
            .without(leave_out.iter().map(|name| (*name).to_owned()).collect())
            .import(dir.path())
            .map(|snapshot| snapshot.entries)
    }

    fn one(kind: &str, fields: Value) -> ContentEntry {
        let mut entries = import(&[(kind, json!([{ "pk": "key", "fields": fields }]))], &[])
            .expect("the record is fine");
        assert_eq!(entries.len(), 1);
        entries.remove(0)
    }

    #[test]
    fn a_spell_with_its_classes_in_a_text() {
        let entry = one(
            "Spell",
            json!({
                "name": "Chute", "spell_level": 3, "school": "conjuration", "desc": "A door.",
                "dnd_class": "Sorceror, Wizard", "casting_time": "1 action", "range": "60 Feet",
                "duration": "Up to 10 minutes", "higher_level": "", "material": "",
                "requires_concentration": true, "can_be_cast_as_ritual": false,
                "requires_verbal_components": true, "requires_somatic_components": true,
                "requires_material_components": false,
            }),
        );

        assert!(entry.description.starts_with(
            "*3rd-level Conjuration*\n\n**Casting Time:** 1 action\n**Range:** 60 feet\n\
             **Components:** V, S\n**Duration:** Concentration, up to 10 minutes\n\nA door."
        ));
        let ContentData::Spell(spell) = entry.data else {
            panic!("a spell");
        };
        assert_eq!(spell.classes, ["Sorcerer", "Wizard"]);
        assert!(spell.concentration && !spell.ritual);
    }

    #[test]
    fn a_spell_with_its_classes_as_keys() {
        let entry = one(
            "Spell",
            json!({
                "name": "Ward", "level": 1, "school": "abjuration", "desc": "<em>No</em>.",
                "classes": ["srd_bard", "srd_wizard"], "casting_time": "reaction",
                "reaction_condition": "when  you are hit", "range_text": "Self", "range": 0,
                "duration": "1 round", "higher_level": "", "material": true,
                "material_specified": "a coin", "concentration": false, "ritual": true,
                "verbal": false, "somatic": true,
            }),
        );

        assert!(entry.description.contains("**Components:** S, M (a coin)"));
        assert!(entry.description.ends_with("*No*."));
        let ContentData::Spell(spell) = entry.data else {
            panic!("a spell");
        };
        assert_eq!(spell.classes, ["Bard", "Wizard"]);
        assert_eq!(
            spell.casting_time.as_deref(),
            Some("1 reaction, which you take when you are hit")
        );
        assert_eq!(spell.range.as_deref(), Some("Self"));
        assert!(spell.ritual);
    }

    #[test]
    fn a_monster_brings_its_bonus_actions() {
        let bite = r#"[{"name": "Bite", "desc": "Melee Weapon Attack: +5 to hit, reach 5 ft., one target. Hit: 7 (1d8 + 3) piercing damage."}]"#;
        let entry = one(
            "Monster",
            json!({
                "name": "Bug", "challenge_rating": "1/2", "armor_class": 13, "hit_points": 9,
                "strength": 10, "dexterity": 10, "constitution": 10, "intelligence": 2,
                "wisdom": 10, "charisma": 4, "actions_json": bite, "reactions_json": "null",
                "bonus_actions_json": r#"[{"name": "Hop", "desc": "It hops."}]"#,
            }),
        );

        assert!(entry.description.ends_with("**Hop.** It hops."));
        let ContentData::Monster(monster) = entry.data else {
            panic!("a monster");
        };
        assert_eq!(monster.attacks.len(), 1);
    }

    #[test]
    fn a_magic_item_needs_attunement_when_it_says_so() {
        let item = |attunement: &str| {
            let entry = one(
                "MagicItem",
                json!({ "name": "Cap", "desc": "Warm.", "type": "Wondrous item",
                        "rarity": "rare", "requires_attunement": attunement }),
            );
            match entry.data {
                ContentData::Item(item) => item,
                other => panic!("an item, got {other:?}"),
            }
        };
        assert!(item("requires attunement").requires_attunement);
        assert!(!item("").requires_attunement);
        assert_eq!(item("").kind, ItemKind::Wondrous);
    }

    #[test]
    fn races_have_their_subraces_and_leave_with_them() {
        let race = |key: &str, name: &str| {
            json!({ "pk": key, "fields": {
                "name": name, "desc": "Old.", "size": "***Size.*** Your size is Medium.",
                "asi_json": r#"[{"attributes": ["Dexterity"], "value": 2}]"#,
                "speed_json": r#"{"walk": 40}"#,
                "traits": "***Quick.*** You run.\n\n***Light.*** You float.",
            }})
        };
        let sub = |name: &str, of: &str| {
            json!({ "pk": name, "fields": {
                "name": name, "desc": "Odd.", "parent_race": of, "traits": "***Loud.*** You sing.",
            }})
        };
        let files = [
            (
                "Race",
                json!([race("elk", "Elk Folk"), race("ox", "Ox Folk")]),
            ),
            ("Subrace", json!([sub("Red", "elk"), sub("Grey", "ox")])),
        ];

        let entries = import(&files, &["Ox Folk"]).expect("the records are fine");

        let names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Elk Folk", "Red"]);
        assert!(
            entries[0]
                .description
                .contains("### Quick\n\nYou run.\n\n### Light")
        );
        let ContentData::Race(race) = &entries[0].data else {
            panic!("a race");
        };
        assert_eq!(race.abilities.get(&Ability::Dexterity), Some(&2));
        assert_eq!((race.speed_ft, race.traits.len()), (Some(40), 2));
        let ContentData::Race(red) = &entries[1].data else {
            panic!("a race");
        };
        assert_eq!(red.of.as_deref(), Some("Elk Folk"));
    }

    #[test]
    fn a_subclass_knows_its_class_features_and_spells() {
        let entry = one(
            "Archetype",
            json!({ "name": "Pact of Dust", "char_class": "warlock", "desc":
                "Dry.\n\n##### Expanded Spells\nMore.\n\n| Spell Level | Spells |\n|---|---|\n\
                 | 1st | *sleep*, *bane* | \n\n##### Dust Form\nAt 6th level, you blow away.\n\n\
                 | Level | Cantrips Known | Spells Known |\n|---|---|---|\n| 3rd | 2 | 3 |" }),
        );

        let ContentData::Subclass(subclass) = entry.data else {
            panic!("a subclass");
        };
        assert_eq!(subclass.class, "Warlock");
        let levels: Vec<_> = subclass.features.iter().map(|one| one.level).collect();
        assert_eq!(levels, [1, 6]);
        assert_eq!(subclass.spell_list, ["sleep", "bane"]);
        assert_eq!(subclass.spells, []);
        assert_eq!((first_level("Druid"), first_level("Bard")), (2, 3));
    }

    #[test]
    fn a_background_grants_only_what_is_certain() {
        let entry = one(
            "Background",
            json!({ "name": "Trickster", "desc": "Sly.", "feature": "Masks",
                    "feature_desc": "You have some.", "languages": null,
                    "skill_proficiencies": "Deception, and either Culture, Insight, or Stealth." }),
        );

        assert!(
            entry
                .description
                .contains("either Culture, Insight, or Stealth.")
        );
        let ContentData::Background(background) = entry.data else {
            panic!("a background");
        };
        assert_eq!(background.feature, "Masks");
        assert_eq!(background.training.skills.len(), 1);
    }

    #[test]
    fn a_feat_is_a_list_of_effects() {
        let entry = one(
            "Feat",
            json!({ "name": "Diehard", "desc": "Tough.", "prerequisite": "*Constitution 13*",
                    "effects_desc_json": r#"["* One.", "Two."]"# }),
        );
        assert_eq!(
            entry.description,
            "*Prerequisite: Constitution 13*\n\nTough.\n\n* One.\n* Two."
        );
    }

    #[test]
    fn a_record_without_fields_is_a_broken_file() {
        let broken = import(&[("Feat", json!([{ "pk": "a" }]))], &[]);
        assert!(matches!(broken, Err(ImportError::Corrupt { .. })));
    }
}
