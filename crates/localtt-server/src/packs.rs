//! `localtt packs`: builds content packs from their sources.
//!
//! The recipes and the conversion are in `localtt_adapter::reference::build`.
//! This module has the download, the choice of packs and the words around them.

use std::{fmt::Write as _, path::Path, time::Duration};

use localtt_adapter::reference::build::{
    BuildError,
    Builder,
    Built,
    Fetch,
    Recipe,
    known_recipes,
    read_recipes,
};
use thiserror::Error;
use ureq::Agent;

use crate::config::DataPaths;

/// More than any file of a source has.
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);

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
            Ok(built) => say(&report(recipe, &built)),
            Err(error) => {
                failed += 1;
                say(&format!("{}: {error}", recipe.namespace()));
            }
        }
    }
    if failed > 0 {
        return Err(PacksError::Failed(failed));
    }
    say("A running server finds them with \"Look again\" under \"Books and packs\" in the menu.");
    Ok(())
}

fn report(recipe: &Recipe, built: &Built) -> String {
    let counts: Vec<String> = built
        .counts
        .iter()
        .map(|(kind, count)| format!("{count} {}", kind.as_str()))
        .collect();
    format!(
        "{}: {} in {}",
        recipe.namespace(),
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
}
