//! Which of the available packs are used.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use localtt_core::types::Namespace;
use localtt_engine::content::{ContentFault, Provenance};
use serde::{Deserialize, Serialize};

use crate::reference::{
    pack::{PACK_FILE, pack_provenance},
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

/// Reads who made the pack in `dir`, and nothing else of it.
pub(super) fn provenance_of(dir: &Path, name: &str) -> Option<Provenance> {
    let namespace = Namespace::parse(name).ok()?;
    if dir.join(PACK_FILE).is_file() {
        return pack_provenance(&dir.join(PACK_FILE), &namespace).ok();
    }
    let index = fs::read(dir.join(INDEX_FILE)).ok()?;
    let index: IndexFile = serde_json::from_slice(&index).ok()?;
    Some(index.provenance)
}
