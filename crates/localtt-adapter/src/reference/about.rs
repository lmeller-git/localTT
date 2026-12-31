//! What sort of book a pack is, from the pack or from what the program knows.

use std::{collections::BTreeMap, fs, path::Path};

use localtt_core::types::{
    Namespace,
    PackAbout,
    PackKind,
    PackOrigin,
    PublicationDate,
    RulesEdition,
};
use localtt_engine::content::{ContentKind, Provenance};

use crate::reference::pack::PACK_FILE;

/// The file beside the index of a pack that says what sort of book it is.
pub(crate) const ABOUT_FILE: &str = "about.json";

/// What the namespaces of converted files start with, so that they never take
/// the place of another source.
pub(crate) const CONVERTED: &str = "brew";

/// The open books that the program can build. The years are those of their
/// copyright notices.
const BOOKS: [(&str, PackKind, Option<&str>, &str); 9] = [
    (
        "srd2014",
        PackKind::Core,
        Some("2016"),
        "Wizards of the Coast",
    ),
    ("a5e", PackKind::Core, Some("2021"), "EN Publishing"),
    ("tob1", PackKind::Supplement, Some("2016"), KOBOLD_PRESS),
    ("tob2", PackKind::Supplement, Some("2020"), KOBOLD_PRESS),
    ("tob3", PackKind::Supplement, Some("2022"), KOBOLD_PRESS),
    ("codex", PackKind::Supplement, Some("2018"), KOBOLD_PRESS),
    ("vault", PackKind::Supplement, Some("2021"), KOBOLD_PRESS),
    ("heroes", PackKind::Supplement, Some("2022"), KOBOLD_PRESS),
    (
        "stds",
        PackKind::Supplement,
        None,
        "Omega Ankh, somanyrobots",
    ),
];

const KOBOLD_PRESS: &str = "Kobold Press";

/// What a list of packs shows about one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Description {
    pub(super) provenance: Option<Provenance>,
    pub(super) about: PackAbout,
    /// How many entries of each kind it has.
    pub(super) counts: BTreeMap<ContentKind, usize>,
}

/// How the pack `name` in `dir` came to be.
pub(super) fn origin(dir: &Path, name: &str) -> PackOrigin {
    let is_converted = || {
        let rest = name.strip_prefix(CONVERTED);
        rest.is_some_and(|rest| rest.starts_with('.'))
    };
    if dir.join(PACK_FILE).is_file() {
        PackOrigin::ByHand
    } else if is_converted() {
        PackOrigin::Converted
    } else {
        PackOrigin::Built
    }
}

/// What the file of a built or converted pack says about it, or else what the
/// program knows about the book. A file that cannot be read says nothing.
pub(super) fn about_built(dir: &Path, namespace: &Namespace) -> PackAbout {
    let written = fs::read(dir.join(ABOUT_FILE)).ok();
    let written = written.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    written
        .or_else(|| about_book(namespace.as_str()))
        .unwrap_or_default()
}

fn about_book(name: &str) -> Option<PackAbout> {
    let (_, kind, year, by) = BOOKS.iter().find(|(known, ..)| *known == name)?;
    Some(PackAbout {
        kind: Some(*kind),
        edition: Some(RulesEdition::Of2014),
        published: year.and_then(|year| PublicationDate::parse(year).ok()),
        by: (*by).to_owned(),
    })
}

/// How many entries of each kind there are.
pub(super) fn count(kinds: impl Iterator<Item = ContentKind>) -> BTreeMap<ContentKind, usize> {
    let mut counts = BTreeMap::new();
    for kind in kinds {
        *counts.entry(kind).or_default() += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::reference::build::known_recipes;

    #[test]
    fn every_book_that_can_be_built_is_known() {
        for recipe in known_recipes() {
            let name = recipe.namespace().as_str().to_owned();
            let about = about_book(&name).unwrap_or_else(|| panic!("{name} is not in the list"));
            assert_eq!(about.published.is_none(), name == "stds", "{name}");
            assert!(!about.by.is_empty() && about.kind.is_some(), "{name}");
        }
        assert_eq!(known_recipes().len(), BOOKS.len());
    }

    #[test]
    fn the_file_of_a_pack_comes_before_what_the_program_knows() {
        let dir = TempDir::new().expect("a directory");
        let namespace = |name| Namespace::parse(name).expect("a literal namespace");
        let by = |name| about_built(dir.path(), &namespace(name)).by;
        assert_eq!(by("tob1"), "Kobold Press");
        assert_eq!(by("mine"), "");

        fs::write(dir.path().join(ABOUT_FILE), r#"{"by":"Ann"}"#).expect("the file");
        assert_eq!(
            (by("tob1"), by("mine")),
            ("Ann".to_owned(), "Ann".to_owned())
        );

        fs::write(dir.path().join(ABOUT_FILE), "Ann").expect("the file");
        assert_eq!(by("tob1"), "Kobold Press");
    }

    #[test]
    fn the_name_and_the_manifest_say_how_a_pack_came_to_be() {
        let dir = TempDir::new().expect("a directory");
        assert_eq!(origin(dir.path(), "tob1"), PackOrigin::Built);
        assert_eq!(origin(dir.path(), "brewery"), PackOrigin::Built);
        assert_eq!(origin(dir.path(), "brew.ash"), PackOrigin::Converted);
        fs::write(dir.path().join(PACK_FILE), "").expect("the file");
        assert_eq!(origin(dir.path(), "brew.ash"), PackOrigin::ByHand);
    }

    #[test]
    fn entries_are_counted_by_kind() {
        let kinds = [ContentKind::Spell, ContentKind::Item, ContentKind::Spell];
        let counts = count(kinds.into_iter());
        assert_eq!(
            counts,
            [(ContentKind::Spell, 2), (ContentKind::Item, 1)].into()
        );
    }
}
