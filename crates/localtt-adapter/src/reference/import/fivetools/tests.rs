use std::path::Path;

use localtt_core::types::RefId;
use localtt_engine::content::ReferenceSource as _;
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::reference::{IndexedSources, write_source};

fn file(dir: &TempDir, name: &str, value: &Value) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, value.to_string()).expect("the file is written");
    path
}

fn sample() -> Value {
    json!({
        "_meta": {
            "sources": [
                { "json": "AshBook", "abbreviation": "AB", "full": "Book of Ash", "version": "1.2",
                  "authors": ["Ann", "Ben"], "convertedBy": ["Cid"], "url": "https://example.org/ash" },
                { "json": "SootBook", "abbreviation": "SB" },
            ],
            "spellSchools": { "Ash": { "full": "Ashes" } },
        },
        "spell": [
            { "name": "Ash Ball", "source": "AshBook", "level": 3, "school": "Ash", "entries": ["Burn."] },
            { "name": "Ash Ball", "source": "SootBook", "level": 2, "school": "V", "entries": ["Smoke."] },
            { "name": "Ash Ball", "source": "SootBook", "level": 1, "school": "V", "entries": ["Again."] },
            { "name": "No Level", "source": "AshBook" },
            { "name": "!", "source": "AshBook", "level": 1 },
        ],
        "monster": [{ "name": "Ash Hound", "source": "AshBook", "cr": "1", "hp": { "average": 5 }, "ac": [12],
            "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10 }],
        "item": [{ "name": "Urn", "source": "AshBook" }],
        "baseitem": [{ "name": "Poker", "source": "AshBook" }],
        "magicvariant": [{ "name": "Ashen Armor", "source": "AshBook" }],
        "race": [{ "name": "Ashling", "source": "AshBook" }],
        "subrace": [{ "name": "Coal", "source": "AshBook", "raceName": "Ashling" }],
        "background": [{ "name": "Sweeper", "source": "AshBook" }],
        "feat": [{ "name": "Ashen", "source": "AshBook", "entries": ["You smoulder."] }],
        "class": [{ "name": "Brute", "source": "AshBook", "hd": { "faces": 12 } }],
        "subclass": [
            { "name": "Lion", "source": "AshBook", "className": "Brute" },
            { "name": "Lion", "source": "AshBook", "className": "Fighter" },
        ],
        "optionalfeature": [{ "name": "Growl", "source": "AshBook", "entries": ["Grr."] }],
        "condition": [{ "name": "Sooty", "source": "AshBook", "entries": ["Black."] }],
        "variantrule": [{ "name": "Wind", "source": "AshBook", "entries": ["It blows."] }],
        "classFluff": [{ "name": "Brute" }],
        "foundryItem": [{ "name": "Urn" }],
        "vehicle": [{ "name": "Cart" }, { "name": "Sled" }],
    })
}

#[test]
fn a_file_becomes_a_source_that_can_be_read() {
    let dir = TempDir::new().expect("a directory");
    let path = file(&dir, "ash.json", &sample());

    let made = convert(&[path], None).expect("the file converts");

    let provenance = &made.snapshot.provenance;
    assert_eq!(provenance.namespace.as_str(), "brew.ashbook");
    assert_eq!(provenance.source, "Book of Ash, SootBook");
    assert_eq!(provenance.source_revision, "1.2");
    assert_eq!(provenance.license, "not stated");
    assert_eq!(provenance.url.as_deref(), Some("https://example.org/ash"));
    assert_eq!(
        made.credits,
        [
            "Book of Ash 1.2 by Ann, Ben, brought into the format by Cid, https://example.org/ash",
            "SootBook",
        ]
    );
    let names: Vec<String> = made
        .snapshot
        .entries
        .iter()
        .map(|entry| format!("{} {}", entry.kind.as_str(), entry.name))
        .collect();
    assert_eq!(
        names,
        [
            "spell Ash Ball",
            "spell Ash Ball (SB)",
            "monster Ash Hound",
            "item Urn",
            "item Poker",
            "item Ashen Armor",
            "race Ashling",
            "race Ashling (Coal)",
            "background Sweeper",
            "feat Ashen",
            "class Brute",
            "subclass Lion",
            "subclass Lion (Fighter)",
            "feature Growl",
            "condition Sooty",
            "rule Wind",
        ]
    );
    assert_eq!(made.left_out.len(), 4, "{:?}", made.left_out);
    assert_eq!(
        made.left_out[0],
        "spell Ash Ball: another one has the same name"
    );
    assert_eq!(
        made.left_out[3],
        "2 of the kind vehicle: there is no place for them"
    );
    assert_eq!(made.snapshot.report.format, "5etools");
    let spell = &made.snapshot.entries[0];
    let record = spell
        .ext
        .iter()
        .find(|(key, _)| key.as_str() == "src.5etools");
    assert_eq!(record.expect("the record").1["school"], "Ash");
    assert!(spell.description.contains("Ashes"));

    let out = dir.path().join("reference");
    write_source(&out, &made.snapshot).expect("the source is written");
    let read = IndexedSources::layered(&dir.path().join("none"), &out);
    let id = RefId::parse("brew.ashbook:class/brute").expect("a literal reference");
    let class = read.source.get(&id).expect("the source works");
    assert_eq!(class.expect("the class is there").name, "Brute");
}

#[test]
fn files_can_build_on_others_that_stay_out() {
    let dir = TempDir::new().expect("a directory");
    let core = json!({
        "_meta": { "sources": [{ "json": "Core", "full": "The Core", "authors": ["Ann"] }] },
        "monster": [
            { "name": "Wolf", "source": "Core", "size": ["M"], "type": "beast", "cr": "1/4",
              "action": [{ "name": "Bite", "entries": ["It bites."] }] },
            { "name": "Bear", "source": "Core", "size": ["L"], "type": "beast", "cr": "1" },
        ],
        "optionalfeature": [
            { "name": "Archery", "source": "Core", "entries": ["You aim well."] },
        ],
    });
    let own = json!({
        "monster": [{ "name": "Ash Wolf", "source": "Ash", "_copy": {
            "name": "Wolf", "source": "Core",
            "_mod": { "action": { "mode": "appendArr", "items": [
                { "name": "Howl", "entries": ["It howls."] },
            ] } },
        } }],
        "feat": [{ "name": "Hunter", "source": "Ash", "entries": [
            { "type": "refOptionalfeature", "optionalfeature": "Archery|Core" },
        ] }],
    });
    let files = [file(&dir, "ash.json", &own)];
    let using = [file(&dir, "core.json", &core)];

    let made = convert_using(&files, &using, None).expect("the file converts");
    let alone = convert(&files, None).expect("the feat converts");

    assert_eq!(made.snapshot.provenance.namespace.as_str(), "brew.ash");
    assert_eq!(made.left_out, Vec::<String>::new());
    assert_eq!(made.credits, ["with copies from The Core by Ann"]);
    let entries = &made.snapshot.entries;
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["Ash Wolf", "Hunter"]);
    let wolf = &entries[0].description;
    assert!(
        wolf.contains("It bites.") && wolf.contains("It howls."),
        "{wolf}"
    );
    let hunter = &entries[1].description;
    assert!(hunter.contains("You aim well."), "{hunter}");
    assert_eq!(alone.snapshot.entries.len(), 1);
    assert_eq!(alone.left_out.len(), 1);
    let missing = convert_using(&files, &[dir.path().join("none.json")], None);
    assert!(
        matches!(missing, Err(ImportError::Unavailable { .. })),
        "{missing:?}"
    );
}

#[test]
fn files_are_read_together() {
    let dir = TempDir::new().expect("a directory");
    let base = json!({ "spell": [
        { "name": "Fire", "source": "Core", "level": 3, "school": "V", "entries": ["{@damage 8d6} fire damage."] },
    ] });
    let copy = json!({ "spell": [
        { "name": "Ice", "source": "Cold", "_copy": { "name": "Fire", "source": "Core", "_mod": {
            "entries": [
                { "mode": "replaceTxt", "replace": "fire", "with": "cold" },
                { "mode": "unheard of" },
            ],
        } } },
    ] });
    let files = [file(&dir, "a.json", &base), file(&dir, "b.json", &copy)];

    let made = convert(&files, Some("my-spells")).expect("the files convert");
    let alone = convert(&files[1..], None);

    assert_eq!(
        made.snapshot.provenance.namespace.as_str(),
        "brew.my-spells"
    );
    assert_eq!(made.snapshot.provenance.source, "my-spells");
    assert_eq!(made.snapshot.provenance.source_revision, "not stated");
    assert!(
        made.snapshot
            .provenance
            .attribution
            .contains("does not say")
    );
    let ice = &made.snapshot.entries[1];
    assert!(
        ice.description.contains("8d6 cold damage."),
        "{}",
        ice.description
    );
    assert_eq!(ice.review_notes.len(), 1);
    assert_eq!(
        ice.ext.iter().next().expect("the record").1.get("_notes"),
        None
    );
    let why = alone.expect_err("the original is missing").to_string();
    assert!(
        why.contains("Fire of Core, which is not in these files"),
        "{why}"
    );
}

#[test]
fn a_file_that_says_nothing_is_named_after_its_records() {
    let dir = TempDir::new().expect("a directory");
    let path = dir.path().join("a.json");
    let text =
        r#"{ "condition": [{ "name": "Wet", "source": "Rain Book", "entries": ["Drip."] }] }"#;
    fs::write(&path, format!("\u{feff}{text}")).expect("the file is written");

    let made = convert(&[path], None).expect("the file converts");

    assert_eq!(
        made.snapshot.provenance.namespace.as_str(),
        "brew.rain-book"
    );
    assert_eq!(made.credits, Vec::<String>::new());
}

#[test]
fn what_is_no_such_file_is_refused() {
    let dir = TempDir::new().expect("a directory");
    let list = file(&dir, "list.json", &json!([1]));
    let empty = file(&dir, "empty.json", &json!({ "deity": [{ "name": "Ash" }] }));
    let good = file(&dir, "good.json", &sample());
    let broken = dir.path().join("broken.json");
    fs::write(&broken, "{").expect("the file is written");

    let refused = |path: &Path, name: Option<&str>| {
        let wrong = convert(&[path.to_owned()], name);
        wrong.expect_err("the file is refused").to_string()
    };

    assert!(refused(&list, None).contains("no object"));
    assert!(refused(&broken, None).contains("corrupt"));
    assert!(refused(&dir.path().join("none.json"), None).contains("unavailable"));
    assert!(refused(&good, Some("Big Name")).contains("small letters"));
    let why = refused(&empty, None);
    assert!(why.contains("1 of the kind deity"), "{why}");
}

#[test]
fn a_file_tells_what_sort_of_book_it_is() {
    let dir = TempDir::new().expect("a directory");
    let about = |extra: &Value| {
        let mut value = sample();
        let fields = value.as_object_mut().expect("the sample is an object");
        fields.extend(extra.as_object().cloned().unwrap_or_default());
        let path = file(&dir, "about.json", &value);
        convert(&[path], None).expect("the file converts").about
    };

    let plain = about(&json!({}));
    assert_eq!(plain.kind, Some(PackKind::Homebrew));
    assert_eq!((plain.edition, plain.published), (None, None));
    assert_eq!(plain.by, "Ann, Ben");

    let released = about(&json!({
        "_meta": { "sources": [{ "json": "AshBook", "dateReleased": "2019-05-01" }] },
    }));
    assert_eq!(released.edition, Some(RulesEdition::Of2014));
    let published = released.published.as_ref().map(PublicationDate::as_str);
    assert_eq!(published, Some("2019-05-01"));

    let adventure = about(&json!({
        "adventure": [{ "name": "Ash", "source": "AshBook", "published": "2025-01-02" }],
        "book": [{ "name": "Ash", "group": "core" }],
    }));
    assert_eq!(adventure.kind, Some(PackKind::Adventure));
    assert_eq!(
        adventure.edition, None,
        "a new book can be for either rules"
    );

    for (group, kind) in [
        ("core", PackKind::Core),
        ("setting-alt", PackKind::Setting),
        ("supplement", PackKind::Supplement),
        ("homebrew", PackKind::Homebrew),
    ] {
        let book = about(&json!({ "book": [{ "name": "Ash", "group": group }] }));
        assert_eq!(book.kind, Some(kind), "{group}");
    }
    for (name, edition) in [
        ("classic", RulesEdition::Of2014),
        ("one", RulesEdition::Of2024),
    ] {
        let feat = json!({ "name": "Ashen", "source": "AshBook", "edition": name });
        let named = about(&json!({ "feat": [feat] }));
        assert_eq!(named.edition, Some(edition), "{name}");
    }
}
