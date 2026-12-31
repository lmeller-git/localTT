use std::{cell::RefCell, collections::BTreeMap};

use localtt_core::types::RefId;
use localtt_engine::content::ReferenceSource as _;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::reference::{IndexedSources, SHIPPED_DATA_ROOT};

/// A network with some files, which counts the calls.
#[derive(Default)]
struct Files {
    files: BTreeMap<String, Vec<u8>>,
    calls: RefCell<usize>,
}

impl Fetch for Files {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, String> {
        *self.calls.borrow_mut() += 1;
        self.files.get(url).cloned().ok_or("not found".to_owned())
    }
}

fn feat(name: &str) -> Value {
    json!({ "pk": name, "fields": {
        "name": name, "desc": "You are quick.", "effects_desc_json": "[\"Run.\"]",
        "prerequisite": "*Dexterity 13*",
    }})
}

fn recipe(from: &str, hash: Option<&str>, license: &str) -> String {
    let hash = hash.map_or_else(String::new, |hash| format!(", sha256 = \"{hash}\""));
    format!(
        "[[pack]]\nnamespace = \"book\"\ntitle = \"A Book\"\nabout = \"feats\"\n\
         format = \"open5e-book\"\nrevision = \"1\"\nlicense = \"{license}\"\n\
         attribution = \"A Book, by Someone.\"\nevidence = [\"https://example.org/legal\"]\n\
         leave_out = [\"Secret\"]\n\
         files = [{{ name = \"Feat\", from = \"{from}\"{hash} }}]\n"
    )
}

fn one(text: &str) -> Recipe {
    parse(text, Path::new(""))
        .expect("a valid recipe")
        .remove(0)
}

fn builder<'a>(files: &'a Files, dir: &TempDir) -> Builder<'a> {
    Builder::new(files, dir.path().join("downloads"), dir.path().join("out"))
}

const URL: &str = "https://example.org/Feat.json";

fn online() -> (Files, String) {
    let bytes = json!([feat("Fast"), feat("Secret")])
        .to_string()
        .into_bytes();
    let hash = digest(&bytes);
    let files = BTreeMap::from([(URL.to_owned(), bytes)]);
    (
        Files {
            files,
            ..Files::default()
        },
        hash,
    )
}

#[test]
fn a_pack_is_built_with_its_licence_and_without_what_that_does_not_cover() {
    let dir = TempDir::new().expect("a temporary directory");
    let (files, hash) = online();

    let built = builder(&files, &dir)
        .build(&one(&recipe(URL, Some(&hash), "OGL-1.0a")))
        .expect("the pack builds");

    assert_eq!(built.counts, [(ContentKind::Feat, 1)]);
    let layered = IndexedSources::layered(&dir.path().join("none"), &dir.path().join("out"));
    let id = RefId::parse("book:feat/fast").expect("a literal reference");
    let entry = layered.source.get(&id).expect("the source works");
    let entry = entry.expect("the feat is there");
    assert_eq!(
        entry.description,
        "*Prerequisite: Dexterity 13*\n\nYou are quick.\n\n* Run."
    );
    assert_eq!(entry.provenance.license, "OGL-1.0a");

    let notice = fs::read_to_string(built.path.join(NOTICE)).expect("a notice");
    assert!(notice.contains("https://example.org/legal"));
    assert!(notice.contains("10. Copy of this License"));
    assert!(notice.ends_with("15. COPYRIGHT NOTICE\n\nA Book, by Someone.\n"));
}

#[test]
fn a_file_is_fetched_once_and_again_when_it_is_damaged() {
    let dir = TempDir::new().expect("a temporary directory");
    let (files, hash) = online();
    let recipe = one(&recipe(URL, Some(&hash), "CC-BY-4.0"));
    let builder = builder(&files, &dir);

    builder.build(&recipe).expect("the pack builds");
    builder.build(&recipe).expect("the pack builds again");
    assert_eq!(*files.calls.borrow(), 1);

    let kept = dir.path().join("downloads/book/Feat.json");
    fs::write(&kept, "[]").expect("the file writes");
    builder.build(&recipe).expect("the pack builds once more");
    assert_eq!(*files.calls.borrow(), 2);
}

#[test]
fn a_changed_or_missing_file_builds_nothing() {
    let dir = TempDir::new().expect("a temporary directory");
    let (files, _) = online();
    let builder = builder(&files, &dir);

    let changed = builder.build(&one(&recipe(URL, Some("00"), "CC-BY-4.0")));
    assert!(matches!(changed, Err(BuildError::Changed { .. })));

    let missing = builder.build(&one(&recipe("https://example.org/x", None, "CC-BY-4.0")));
    assert!(matches!(missing, Err(BuildError::Fetch { .. })));
    assert!(!dir.path().join("out").exists());
}

#[test]
fn a_place_that_cannot_be_written_is_named() {
    let dir = TempDir::new().expect("a temporary directory");
    let (files, hash) = online();
    fs::write(dir.path().join("downloads"), "in the way").expect("the file");

    let failed = builder(&files, &dir).build(&one(&recipe(URL, Some(&hash), "OGL-1.0a")));

    let error = failed.expect_err("there is no folder for downloads");
    assert!(matches!(error, BuildError::Io { .. }), "{error}");
    assert!(error.to_string().contains("downloads"), "{error}");
}

#[test]
fn own_recipes_can_name_files_beside_them() {
    let dir = TempDir::new().expect("a temporary directory");
    fs::write(
        dir.path().join("mine.json"),
        json!([feat("Fast")]).to_string(),
    )
    .expect("the file writes");
    let path = dir.path().join("recipes.toml");
    fs::write(&path, recipe("mine.json", None, "CC-BY-4.0")).expect("the recipes write");

    let recipes = read_recipes(&path).expect("the recipes are valid");
    let files = Files::default();
    let built = builder(&files, &dir).build(&recipes[0]);

    assert_eq!(built.expect("it builds").counts, [(ContentKind::Feat, 1)]);
    assert_eq!(*files.calls.borrow(), 0);
}

#[test]
fn wrong_recipes_say_what_is_wrong() {
    let good = recipe(URL, None, "CC-BY-4.0");
    for (from, to, said) in [
        ("\"Feat\"", "\"../Feat\"", "unknown file"),
        ("from = \"https", "from = \"http", "not https"),
        ("CC-BY-4.0", "Unknown", "unknown variant"),
        ("about", "abuot", "unknown field"),
        (
            "files = [",
            "files = [{ name = \"Feat\", from = \"more.json\" }, ",
            "is there twice",
        ),
        ("files = [", "files = []\n# ", "no files"),
    ] {
        let wrong = parse(&good.replacen(from, to, 1), Path::new(""));
        let error = wrong.expect_err("the recipe is wrong").to_string();
        assert!(error.contains(said), "{error}");
    }
}

#[test]
fn every_known_file_is_pinned_and_every_pack_says_why_it_may_be_built() {
    let recipes = known_recipes();
    let names: BTreeSet<_> = recipes.iter().map(Recipe::namespace).collect();
    assert_eq!(names.len(), recipes.len());
    for recipe in &recipes {
        let name = recipe.namespace();
        assert!(!recipe.evidence().is_empty(), "{name}");
        assert!(!recipe.title().is_empty() && !recipe.about().is_empty());
        for file in &recipe.files {
            let hash = file.sha256.as_deref().unwrap_or_default();
            assert_eq!(hash.len(), 64, "{name}: {}", file.name);
            assert!(file.from.starts_with("https://"), "{name}: {}", file.name);
        }
    }
}

#[test]
fn the_rules_have_the_provenance_of_the_shipped_ones() {
    let index = fs::read(Path::new(SHIPPED_DATA_ROOT).join("srd2014/index.json"));
    let index: Value = serde_json::from_slice(&index.expect("the index reads")).expect("JSON");
    let recipe = known_recipes().remove(0);
    assert_eq!(index["provenance"]["source_revision"], recipe.revision);
    assert_eq!(index["provenance"]["attribution"], recipe.attribution);
}

#[test]
fn homebrew_files_become_a_pack_with_a_notice() {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("ash.json");
    let text = r#"{
        "_meta": { "sources": [{ "json": "Ash", "full": "Book of Ash", "authors": ["Ann"] }] },
        "feat": [{ "name": "Ashen", "source": "Ash", "entries": ["You smoulder."] }],
        "race": [{ "name": "Ashling", "source": "Ash", "size": ["S", "M"] }],
        "vehicle": [{ "name": "Cart" }]
    }"#;
    fs::write(&path, text).expect("the file is written");

    let made =
        convert_files(&[path], Some("home"), &dir.path().join("out")).expect("the file converts");

    assert_eq!(made.namespace.as_str(), "brew.home");
    assert_eq!(made.built.path, dir.path().join("out/brew.home"));
    assert_eq!(
        made.built.counts,
        [(ContentKind::Race, 1), (ContentKind::Feat, 1)]
    );
    assert_eq!(made.credits, ["Book of Ash by Ann"]);
    assert_eq!((made.left_out.len(), made.to_review), (1, 1));
    let about = fs::read_to_string(made.built.path.join(ABOUT_FILE));
    assert_eq!(
        about.expect("the facts"),
        r#"{"kind":"homebrew","by":"Ann"}"#
    );
    let notice = fs::read_to_string(made.built.path.join(NOTICE)).expect("a notice");
    assert!(
        notice.starts_with("Book of Ash\n\nBook of Ash by Ann\n"),
        "{notice}"
    );
    assert!(notice.contains("Ask the authors before you pass it on."));
    assert!(notice.contains("- 1 of the kind vehicle"), "{notice}");
}

#[test]
fn homebrew_that_cannot_be_written_says_so() {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("ash.json");
    fs::write(
        &path,
        r#"{ "feat": [{ "name": "Ashen", "entries": ["Hot."] }] }"#,
    )
    .expect("the file is written");

    let onto_file = convert_files(std::slice::from_ref(&path), None, &path);
    let no_file = convert_files(&[dir.path().join("none.json")], None, dir.path());
    let out = dir.path().join("out");
    fs::create_dir_all(out.join("brew.homebrew").join(NOTICE)).expect("a directory in the way");
    let in_the_way = convert_files(&[path], None, &out);

    assert!(
        matches!(onto_file, Err(BuildError::Write(_))),
        "{onto_file:?}"
    );
    assert!(matches!(no_file, Err(BuildError::Import(_))), "{no_file:?}");
    assert!(
        matches!(in_the_way, Err(BuildError::Io { .. })),
        "{in_the_way:?}"
    );
}
