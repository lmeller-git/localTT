//! Which of the available packs are used.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use localtt_core::types::{Namespace, PackAbout, PackOrigin};
use localtt_engine::content::{ContentFault, ContentKind, Provenance};
use serde::{Deserialize, Serialize};

use crate::reference::{
    about::{Description, about_built, count},
    pack::{PACK_FILE, kinds_in, pack_about, pack_provenance},
    snapshot::{INDEX_FILE, IndexFile},
};

/// What a person chose: everything that is there is used, except for `off`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PackSelection {
    /// The names of the packs that are not used.
    pub off: BTreeSet<String>,
    /// Folders with a pack that lie elsewhere.
    pub folders: Vec<PathBuf>,
}

/// A pack that is there, whether it is used or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownPack {
    /// Its name, which is also the name of its folder.
    pub name: String,
    /// The title and the licence, when they can be read.
    pub provenance: Option<Provenance>,
    /// What sort of book it is.
    pub about: PackAbout,
    /// How it came to be; `None` for a folder without a pack.
    pub origin: Option<PackOrigin>,
    /// How many entries of each kind it has.
    pub counts: BTreeMap<ContentKind, usize>,
    /// Whether it is used and written by hand, so that entries can be added to it.
    pub by_hand: bool,
    /// The folder, when it was added by its path.
    pub folder: Option<PathBuf>,
    /// Whether its entries are found.
    pub used: bool,
    /// Why it is not, although it was chosen.
    pub problem: Option<String>,
}

/// The name of the pack in a folder that was added by its path, with the
/// directory the folder is in.
pub(super) fn split(folder: &Path) -> Result<(&Path, &str), ContentFault> {
    let unavailable = |message: String| ContentFault::Unavailable { message };
    if !folder.is_absolute() {
        return Err(unavailable("the path has to be a full one".to_owned()));
    }
    if !folder.join(PACK_FILE).is_file() && !folder.join(INDEX_FILE).is_file() {
        return Err(unavailable(format!(
            "there is no pack: neither {PACK_FILE} nor {INDEX_FILE}"
        )));
    }
    let name = folder.file_name().and_then(|name| name.to_str());
    folder
        .parent()
        .zip(name)
        .ok_or_else(|| unavailable("the folder has no usable name".to_owned()))
}

/// Reads what the pack in `dir` is, without its entries.
pub(super) fn describe(dir: &Path, name: &str) -> Description {
    let Ok(namespace) = Namespace::parse(name) else {
        return Description::default();
    };
    let manifest = dir.join(PACK_FILE);
    if manifest.is_file() {
        return Description {
            provenance: pack_provenance(&manifest, &namespace).ok(),
            about: pack_about(&manifest),
            counts: count(kinds_in(dir)),
        };
    }
    let index = fs::read(dir.join(INDEX_FILE)).ok();
    let index: Option<IndexFile> = index.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let (provenance, counts) = index
        .map(|index| {
            let kinds = index.rows.iter().map(|row| row.kind);
            (index.provenance.clone(), count(kinds))
        })
        .unzip();
    Description {
        provenance,
        about: about_built(dir, &namespace),
        counts: counts.unwrap_or_default(),
    }
}

/// What the pack in `dir` says about itself beside what is loaded of it.
pub(super) fn about(dir: &Path, namespace: &Namespace) -> PackAbout {
    let manifest = dir.join(PACK_FILE);
    if manifest.is_file() {
        pack_about(&manifest)
    } else {
        about_built(dir, namespace)
    }
}
