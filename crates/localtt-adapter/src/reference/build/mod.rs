//! Builds content packs from their sources on this machine.
//!
//! A recipe says where the files of a source are, what they have to hash to,
//! under which licence it stands and what that licence does not cover. The
//! builder fetches the files, converts them with an [`Importer`] and writes the
//! result with a notice about the licence. The known recipes are in
//! `recipes.toml`; [`read_recipes`] reads more of the same form.

use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    io,
    path::{Path, PathBuf},
};

use localtt_core::types::Namespace;
use localtt_engine::content::{ContentFault, ContentKind, Provenance};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use thiserror::Error;

use crate::reference::{
    import::{BOOK_FILES, BookImporter, ImportError, Importer, Open5eImporter},
    write_source,
};

#[cfg(test)]
mod tests;

const RECIPES: &str = include_str!("recipes.toml");
/// The Open Game License, which has to be part of every copy.
const OGL: &str = include_str!("ogl-1.0a.txt");
/// The folder of the rules dataset and the one with its additions.
const RULES: &str = "rules";
const GEAR: &str = "gear";
/// The file with the licence, beside the entries.
const NOTICE: &str = "LICENSE.txt";

/// Gets the bytes behind a `https://` address.
///
/// The adapter has no network client of its own; the program brings one.
pub trait Fetch {
    /// Fetches `url`, or says why it could not.
    ///
    /// # Errors
    ///
    /// Returns a message for people when there is no answer or a refusal.
    fn fetch(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// How the files of a source are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Format {
    /// The free rules, in the two revisions of Open5e that together have all.
    Open5eRules,
    /// Any other book of Open5e.
    Open5eBook,
}

/// A licence that lets people copy a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
enum License {
    #[serde(rename = "CC-BY-4.0")]
    CcBy,
    #[serde(rename = "OGL-1.0a")]
    Ogl,
}

impl License {
    const fn name(self) -> &'static str {
        match self {
            Self::CcBy => "CC-BY-4.0",
            Self::Ogl => "OGL-1.0a",
        }
    }
}

/// One file of a source.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFile {
    /// What it is, such as `Spell` or `rules/spells`.
    name: String,
    /// An `https://` address, or a path that starts at the recipes.
    from: String,
    /// The SHA-256 of the contents, in hexadecimal digits.
    sha256: Option<String>,
}

/// How to build one pack.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    namespace: Namespace,
    title: String,
    about: String,
    format: Format,
    revision: String,
    license: License,
    attribution: String,
    url: Option<String>,
    /// Pages that show what may be used.
    #[serde(default)]
    evidence: Vec<String>,
    /// Names that the licence does not cover, or that nobody could confirm.
    #[serde(default)]
    leave_out: Vec<String>,
    files: Vec<SourceFile>,
    /// Where paths start.
    #[serde(skip)]
    base: PathBuf,
}

impl Recipe {
    /// The namespace of the pack, by which people name it.
    #[must_use]
    #[inline]
    pub const fn namespace(&self) -> &Namespace {
        &self.namespace
    }

    /// The title of the source.
    #[must_use]
    #[inline]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// What is in it, in a few words.
    #[must_use]
    #[inline]
    pub fn about(&self) -> &str {
        &self.about
    }

    /// The short name of its licence.
    #[must_use]
    #[inline]
    pub const fn license(&self) -> &'static str {
        self.license.name()
    }

    /// The pages that show what the licence covers.
    #[must_use]
    #[inline]
    pub fn evidence(&self) -> &[String] {
        &self.evidence
    }

    /// What stands in every entry of the pack.
    fn provenance(&self) -> Provenance {
        Provenance {
            namespace: self.namespace.clone(),
            source: self.title.clone(),
            source_revision: self.revision.clone(),
            license: self.license().to_owned(),
            attribution: self.attribution.clone(),
            url: self.url.clone(),
        }
    }

    /// The licence as a file for people.
    fn notice(&self) -> String {
        let mut text = format!("{}\n\n{}\n", self.title, self.attribution);
        for page in &self.evidence {
            let _ = writeln!(text, "See {page}");
        }
        text.push_str(
            "\nChanges: the records were converted into the format of localtt. Some\n\
             fields were left out or brought into another form.\n",
        );
        if self.license == License::Ogl {
            let _ = write!(
                text,
                "\nEverything in entries.jsonl is Open Game Content, used under the Open Game\n\
                 License version 1.0a below.\n\n{}\n\n{}\n",
                OGL.trim(),
                self.attribution
            );
        }
        text
    }

    fn check(&self) -> Result<(), String> {
        let known = |name: &str| match self.format {
            Format::Open5eRules => name
                .split_once('/')
                .is_some_and(|(dir, file)| [RULES, GEAR].contains(&dir) && is_plain(file)),
            Format::Open5eBook => BOOK_FILES.contains(&name),
        };
        let mut seen = BTreeSet::new();
        for file in &self.files {
            if !known(&file.name) {
                return Err(format!("{}: unknown file {}", self.namespace, file.name));
            }
            if !seen.insert(&file.name) {
                return Err(format!("{}: {} is there twice", self.namespace, file.name));
            }
            if file.from.contains("://") && !file.from.starts_with("https://") {
                return Err(format!("{}: {} is not https", self.namespace, file.from));
            }
        }
        if self.files.is_empty() {
            return Err(format!("{}: no files", self.namespace));
        }
        Ok(())
    }
}

/// Whether a file name has nothing in it that leads elsewhere.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Why a pack could not be built.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum BuildError {
    /// The recipes do not parse or say something impossible.
    #[error("the recipes are wrong: {0}")]
    Recipes(String),
    /// A file could not be fetched.
    #[error("{from}: {message}")]
    Fetch {
        /// The address or path.
        from: String,
        /// Why.
        message: String,
    },
    /// A file is not the one the recipe means.
    #[error("{from} has changed: its SHA-256 is {found}, not {expected}")]
    Changed {
        /// The address or path.
        from: String,
        /// What the recipe says.
        expected: String,
        /// What it is.
        found: String,
    },
    /// The files could not be converted.
    #[error(transparent)]
    Import(#[from] ImportError),
    /// The pack could not be written.
    #[error("the pack was not written: {0}")]
    Write(#[from] ContentFault),
    /// A file or directory could not be used.
    #[error("{path}: {source}")]
    Io {
        /// Which one.
        path: PathBuf,
        /// What the system says.
        source: io::Error,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeFile {
    #[serde(default)]
    pack: Vec<Recipe>,
}

/// The recipes that come with the program.
///
/// # Panics
///
/// Never for a released program: a test reads the file.
#[must_use]
#[inline]
pub fn known_recipes() -> Vec<Recipe> {
    parse(RECIPES, Path::new("")).expect("the recipes of the program are valid")
}

/// Reads recipes from a file of the form of the known ones. Paths in it start
/// at its directory.
///
/// # Errors
///
/// Returns [`BuildError::Io`] when the file cannot be read, and
/// [`BuildError::Recipes`] when it is wrong.
#[inline]
pub fn read_recipes(path: &Path) -> Result<Vec<Recipe>, BuildError> {
    let text = fs::read_to_string(path).map_err(|error| failed(path, error))?;
    parse(&text, path.parent().unwrap_or(Path::new("")))
}

fn parse(text: &str, base: &Path) -> Result<Vec<Recipe>, BuildError> {
    let file: RecipeFile =
        toml::from_str(text).map_err(|error| BuildError::Recipes(error.to_string()))?;
    let mut recipes = file.pack;
    for recipe in &mut recipes {
        recipe.check().map_err(BuildError::Recipes)?;
        base.clone_into(&mut recipe.base);
    }
    Ok(recipes)
}

/// What a build made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    /// The directory of the pack.
    pub path: PathBuf,
    /// How many entries of each kind it has.
    pub counts: Vec<(ContentKind, usize)>,
}

/// Builds packs into a directory of sources.
pub struct Builder<'a> {
    fetch: &'a dyn Fetch,
    downloads: PathBuf,
    output: PathBuf,
}

impl<'a> Builder<'a> {
    /// A builder that keeps what it fetches in `downloads` and writes to
    /// `output`, the directory that the server reads.
    #[must_use]
    #[inline]
    pub const fn new(fetch: &'a dyn Fetch, downloads: PathBuf, output: PathBuf) -> Self {
        Self {
            fetch,
            downloads,
            output,
        }
    }

    /// Builds one pack; an older one of the same name is replaced.
    ///
    /// Nothing is written to the output before all files are there and
    /// converted. A file that was fetched before is not fetched again.
    ///
    /// # Errors
    ///
    /// Returns a [`BuildError`] for the first thing that fails.
    #[inline]
    pub fn build(&self, recipe: &Recipe) -> Result<Built, BuildError> {
        let input = self.downloads.join(recipe.namespace.as_str());
        for file in &recipe.files {
            let path = input.join(format!("{}.json", file.name));
            self.provide(recipe, file, &path)?;
        }
        let snapshot = match recipe.format {
            Format::Open5eRules => {
                Open5eImporter::new(recipe.namespace.clone(), recipe.revision.clone())
                    .with_gear(input.join(GEAR))
                    .import(&input.join(RULES))?
            }
            Format::Open5eBook => BookImporter::new(recipe.provenance())
                .without(recipe.leave_out.clone())
                .import(&input)?,
        };
        write_source(&self.output, &snapshot)?;
        let path = self.output.join(recipe.namespace.as_str());
        let notice = path.join(NOTICE);
        fs::write(&notice, recipe.notice()).map_err(|error| failed(&notice, error))?;
        Ok(Built {
            path,
            counts: snapshot.report.counts.into_iter().collect(),
        })
    }

    /// Puts one file to `path`, unless it is there already.
    fn provide(&self, recipe: &Recipe, file: &SourceFile, path: &Path) -> Result<(), BuildError> {
        let expected = file.sha256.as_deref();
        if let (Some(expected), Ok(bytes)) = (expected, fs::read(path))
            && expected.eq_ignore_ascii_case(&digest(&bytes))
        {
            return Ok(());
        }
        let bytes = if file.from.starts_with("https://") {
            let fetched = self.fetch.fetch(&file.from);
            fetched.map_err(|message| BuildError::Fetch {
                from: file.from.clone(),
                message,
            })?
        } else {
            let local = recipe.base.join(&file.from);
            fs::read(&local).map_err(|error| failed(&local, error))?
        };
        let found = digest(&bytes);
        if let Some(expected) = expected.filter(|expected| !expected.eq_ignore_ascii_case(&found)) {
            return Err(BuildError::Changed {
                from: file.from.clone(),
                expected: expected.to_owned(),
                found,
            });
        }
        let dir = path.parent().unwrap_or(&self.downloads);
        fs::create_dir_all(dir).map_err(|error| failed(dir, error))?;
        fs::write(path, bytes).map_err(|error| failed(path, error))
    }
}

fn failed(path: &Path, source: io::Error) -> BuildError {
    BuildError::Io {
        path: path.to_owned(),
        source,
    }
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}
