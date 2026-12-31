//! `localtt packs`: builds content packs from their sources, and out of homebrew
//! files.
//!
//! The recipes and the conversion are in `localtt_adapter::reference::build`.
//! This module has the download, the choice of packs and the words around them.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    time::Duration,
};

use localtt_adapter::reference::build::{
    BuildError,
    Builder,
    Built,
    Fetch,
    Recipe,
    convert_files_using,
    known_recipes,
    read_recipes,
};
use localtt_core::types::Namespace;
use thiserror::Error;
use ureq::Agent;

use crate::config::DataPaths;

/// More than any file of a source has.
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);
/// How many records that were left out are listed; all are in the notice of the
/// pack.
const LISTED: usize = 20;
/// How a running server gets to know a new pack.
const LOOK_AGAIN: &str =
    "A running server finds it with \"Look again\" under \"Books and packs\" in the menu.";

/// Why packs could not be built.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PacksError {
    /// No recipe has this name.
    #[error("there is no pack {0}; `localtt packs` lists them")]
    Unknown(String),
    /// The platform has no place for data and none was given.
    #[error("no data directory; pass one with --data")]
    NoDataDir,
    /// The recipes are wrong.
    #[error(transparent)]
    Recipes(BuildError),
    /// Homebrew files could not be converted.
    #[error(transparent)]
    Convert(BuildError),
    /// Some packs failed; each was reported.
    #[error("{0} of the packs could not be built")]
    Failed(usize),
}

/// The known recipes, with those of the file `from` before them; one of the same
/// name replaces a known one.
///
/// # Errors
///
/// Returns [`PacksError::Recipes`] when the file cannot be read or is wrong.
#[inline]
pub fn recipes(from: Option<&Path>) -> Result<Vec<Recipe>, PacksError> {
    let mut recipes = from
        .map(read_recipes)
        .transpose()
        .map_err(PacksError::Recipes)?
        .unwrap_or_default();
    for known in known_recipes() {
        if recipes
            .iter()
            .all(|own| own.namespace() != known.namespace())
        {
            recipes.push(known);
        }
    }
    Ok(recipes)
}

/// The recipes with these names, or all when there are none.
///
/// # Errors
///
/// Returns [`PacksError::Unknown`] for the first name without a recipe.
#[inline]
pub fn chosen(recipes: Vec<Recipe>, names: &[String]) -> Result<Vec<Recipe>, PacksError> {
    let known = |name: &&String| recipes.iter().any(|one| one.namespace().as_str() == **name);
    if let Some(name) = names.iter().find(|name| !known(name)) {
        return Err(PacksError::Unknown(name.clone()));
    }
    let is_wanted = |one: &Recipe| names.iter().any(|name| name == one.namespace().as_str());
    Ok(recipes
        .into_iter()
        .filter(|one| names.is_empty() || is_wanted(one))
        .collect())
}

/// The recipes as a list for people, with the pages behind each licence.
#[must_use]
#[inline]
pub fn list(recipes: &[Recipe]) -> String {
    let mut text = String::new();
    for recipe in recipes {
        let _ = writeln!(
            text,
            "{}  {} ({})\n    {}",
            recipe.namespace(),
            recipe.title(),
            recipe.license(),
            recipe.about(),
        );
        for page in recipe.evidence() {
            let _ = writeln!(text, "    licence: {page}");
        }
    }
    text.push_str("\nBuild some with `localtt packs build <name>...`, or all with `--all`.\n");
    text
}

/// Builds packs into `out`, or else into the `reference` directory of the data
/// root `data`. Downloads are kept in the data root.
///
/// One that fails does not stop the others. `say` gets a line for each.
///
/// # Errors
///
/// Returns [`PacksError::Failed`] when at least one failed, and
/// [`PacksError::NoDataDir`] without a data root.
#[inline]
pub fn build(
    recipes: &[Recipe],
    data: Option<&Path>,
    out: Option<&Path>,
    say: impl FnMut(&str),
) -> Result<(), PacksError> {
    let mut paths = DataPaths::resolve(data).map_err(|_| PacksError::NoDataDir)?;
    if let Some(out) = out {
        out.clone_into(&mut paths.reference);
    }
    build_with(&Web::new(), recipes, &paths, say)
}

fn build_with(
    fetch: &dyn Fetch,
    recipes: &[Recipe],
    paths: &DataPaths,
    mut say: impl FnMut(&str),
) -> Result<(), PacksError> {
    let builder = Builder::new(fetch, paths.root.join("downloads"), paths.reference.clone());
    let mut failed = 0;
    for recipe in recipes {
        match builder.build(recipe) {
            Ok(built) => say(&report(recipe.namespace(), &built)),
            Err(error) => {
                failed += 1;
                say(&format!("{}: {error}", recipe.namespace()));
            }
        }
    }
    if failed > 0 {
        return Err(PacksError::Failed(failed));
    }
    say(LOOK_AGAIN);
    Ok(())
}

/// Makes a pack out of homebrew files in the format of 5etools.
///
/// It goes into `out`, or else into the `reference` directory of the data root
/// `data`, as `brew.<name>`; without a name the files say what it is called.
/// `say` gets a line for everything that matters about the result.
///
/// # Errors
///
/// Returns [`PacksError::Convert`] when the files cannot be converted or the
/// pack cannot be written, and [`PacksError::NoDataDir`] without a data root.
#[inline]
pub fn convert(
    files: &[PathBuf],
    name: Option<&str>,
    data: Option<&Path>,
    out: Option<&Path>,
    say: impl FnMut(&str),
) -> Result<(), PacksError> {
    convert_using(files, &[], name, &folder(data, out)?, say)
}

/// Where packs go: `out`, or else the `reference` directory of the data root
/// `data`.
///
/// # Errors
///
/// Returns [`PacksError::NoDataDir`] without a data root.
#[inline]
pub fn folder(data: Option<&Path>, out: Option<&Path>) -> Result<PathBuf, PacksError> {
    match out {
        Some(out) => Ok(out.to_owned()),
        None => DataPaths::resolve(data)
            .map(|paths| paths.reference)
            .map_err(|_| PacksError::NoDataDir),
    }
}

/// As [`convert`], for `files` that build on those in `using`, into the folder
/// `output`.
///
/// What is in the files of `using` can be copied and referred to, and does not
/// get into the pack itself.
///
/// # Errors
///
/// Returns [`PacksError::Convert`] when a file cannot be converted or the pack
/// cannot be written.
#[inline]
pub fn convert_using(
    files: &[PathBuf],
    using: &[PathBuf],
    name: Option<&str>,
    output: &Path,
    mut say: impl FnMut(&str),
) -> Result<(), PacksError> {
    let made = convert_files_using(files, using, name, output).map_err(PacksError::Convert)?;
    say(&report(&made.namespace, &made.built));
    for credit in &made.credits {
        say(&format!("  {credit}"));
    }
    say("  The files name no licence: keep the pack to your own table.");
    if made.to_review > 0 {
        let of = made.to_review;
        say(&format!(
            "  {of} of them did not read well; report.json in the pack says why."
        ));
    }
    for line in made.left_out.iter().take(LISTED) {
        say(&format!("  left out: {line}"));
    }
    if let Some(more) = made.left_out.len().checked_sub(LISTED + 1) {
        let more = more + 1;
        say(&format!(
            "  and {more} more, which LICENSE.txt in the pack lists."
        ));
    }
    say(LOOK_AGAIN);
    Ok(())
}

fn report(namespace: &Namespace, built: &Built) -> String {
    let counts: Vec<String> = built
        .counts
        .iter()
        .map(|(kind, count)| format!("{count} {}", kind.as_str()))
        .collect();
    format!(
        "{namespace}: {} in {}",
        counts.join(", "),
        built.path.display()
    )
}

/// The real network.
struct Web(Agent);

impl Web {
    fn new() -> Self {
        let config = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .https_only(true)
            .user_agent("localtt")
            .build();
        Self(config.into())
    }
}

impl Fetch for Web {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut answer = self.0.get(url).call().map_err(|error| error.to_string())?;
        let body = answer.body_mut().with_config().limit(MAX_DOWNLOAD);
        body.read_to_vec().map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    struct Offline;

    impl Fetch for Offline {
        fn fetch(&self, _url: &str) -> Result<Vec<u8>, String> {
            Err("no network".to_owned())
        }
    }

    const OWN: &str = r#"
[[pack]]
namespace = "stds"
title = "My Feats"
about = "one feat"
format = "open5e-book"
revision = "1"
license = "CC-BY-4.0"
attribution = "By me."
files = [{ name = "Feat", from = "feats.json" }]
"#;

    fn own() -> (TempDir, Vec<Recipe>) {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("recipes.toml");
        fs::write(&path, OWN).expect("the recipes write");
        let feat = r#"[{ "pk": "a", "fields": { "name": "Fast", "desc": "You are quick." } }]"#;
        fs::write(dir.path().join("feats.json"), feat).expect("the file writes");
        let recipes = recipes(Some(&path)).expect("the recipes are valid");
        (dir, recipes)
    }

    #[test]
    fn own_recipes_come_first_and_replace_known_ones() {
        let (_dir, own) = own();
        let known = recipes(None).expect("the known recipes");

        assert_eq!(own.len(), known.len());
        assert_eq!(own[0].title(), "My Feats");
        assert!(list(&own).contains("stds  My Feats (CC-BY-4.0)\n    one feat\n"));
        assert!(list(&known).contains("    licence: https://"));
    }

    #[test]
    fn packs_are_chosen_by_name() {
        let names = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            let known = recipes(None).expect("the known recipes");
            let count = known.len();
            chosen(known, &names).map(|chosen| (chosen.len(), count))
        };
        assert_eq!(names(&["tob1", "srd2014"]).expect("both are known").0, 2);
        let (all, count) = names(&[]).expect("all are known");
        assert_eq!(all, count);
        assert!(matches!(names(&["gone"]), Err(PacksError::Unknown(name)) if name == "gone"));
    }

    #[test]
    fn a_pack_from_files_on_disk_needs_no_network() {
        let (dir, own) = own();
        let own = chosen(own, &["stds".to_owned()]).expect("it is known");

        let mut said = Vec::new();
        build(&own, Some(dir.path()), None, |line| {
            said.push(line.to_owned());
        })
        .expect("it builds");

        assert_eq!(said.len(), 2);
        assert!(said[1].contains("Look again"));
    }

    #[test]
    fn only_encrypted_downloads_are_made() {
        let refused = Web::new().fetch("http://localhost/Feat.json");
        assert!(refused.is_err_and(|error| error.contains("https")));
    }

    #[test]
    fn a_pack_that_fails_does_not_stop_the_others() {
        let (dir, own) = own();
        let chosen = chosen(own, &["stds".to_owned(), "tob1".to_owned()]).expect("both are known");
        let paths = DataPaths::resolve(Some(dir.path())).expect("a data root");

        let mut said = Vec::new();
        let result = build_with(&Offline, &chosen, &paths, |line| said.push(line.to_owned()));

        assert!(matches!(result, Err(PacksError::Failed(1))));
        assert_eq!(said.len(), 2);
        assert!(said[0].starts_with("stds: 1 feat in "), "{}", said[0]);
        assert!(said[1].starts_with("tob1: https://") && said[1].ends_with("no network"));
        assert!(paths.reference.join("stds/LICENSE.txt").is_file());
    }

    #[test]
    fn homebrew_files_are_converted_and_what_is_missing_is_told() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("ash.json");
        let gone: Vec<String> = (0..25)
            .map(|at| format!(r#"{{ "name": "Copy {at}", "_copy": {{ "name": "None" }} }}"#))
            .collect();
        let text = format!(
            r#"{{ "_meta": {{ "sources": [{{ "json": "Ash", "authors": ["Ann"] }}] }},
                "race": [{{ "name": "Ashling", "source": "Ash", "size": ["S", "M"] }}],
                "spell": [{}] }}"#,
            gone.join(",")
        );
        fs::write(&path, text).expect("the file writes");

        let mut said = Vec::new();
        convert(
            std::slice::from_ref(&path),
            None,
            Some(dir.path()),
            None,
            |line| {
                said.push(line.to_owned());
            },
        )
        .expect("the file converts");
        let mut quiet = Vec::new();
        let out = dir.path().join("elsewhere");
        convert(&[path], Some("mine"), None, Some(&out), |line| {
            quiet.push(line.to_owned());
        })
        .expect("the file converts");

        assert!(said[0].starts_with("brew.ash: 1 race in "), "{}", said[0]);
        assert_eq!(said[1], "  Ash by Ann");
        assert!(said[2].contains("no licence"), "{}", said[2]);
        assert!(said[3].contains("1 of them"), "{}", said[3]);
        assert!(
            said[4].starts_with("  left out: spell Copy 0: "),
            "{}",
            said[4]
        );
        assert_eq!(said.len(), 4 + LISTED + 2);
        assert!(
            said[4 + LISTED].contains("and 5 more"),
            "{}",
            said[4 + LISTED]
        );
        assert!(dir.path().join("reference/brew.ash/index.json").is_file());
        assert!(out.join("brew.mine/index.json").is_file());
    }

    #[test]
    fn homebrew_that_is_none_is_refused() {
        let dir = TempDir::new().expect("a temporary directory");

        let refused = convert(
            &[dir.path().join("none.json")],
            None,
            Some(dir.path()),
            None,
            |_| {},
        );

        assert!(
            matches!(refused, Err(PacksError::Convert(_))),
            "{refused:?}"
        );
    }
}
