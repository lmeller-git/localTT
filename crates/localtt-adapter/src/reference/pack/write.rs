//! Keeping an entry that somebody wrote in the app.

use std::{
    fs,
    io,
    path::{Path, PathBuf},
};

use localtt_core::types::{Namespace, RefId};
use localtt_engine::content::ContentKind;
use thiserror::Error;

use crate::reference::{
    import::open5e::slugify,
    pack::{FOLDERS, PACK_FILE, parse},
};

/// The longest file name that is made from a name, without its ending.
const LONGEST: usize = 80;

/// Why an entry was not kept.
#[derive(Debug, Error)]
pub enum EntryError {
    /// The text is no entry; what is wrong with it is for the person who wrote it.
    #[error("{0}")]
    Invalid(String),
    /// Another entry of the pack has the name already.
    #[error("the pack has {0} already")]
    Taken(RefId),
    /// The files could not be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A folder with a pack that is written by hand. It may not be there yet.
#[derive(Clone, Copy, Debug)]
pub struct HandPack<'a> {
    dir: &'a Path,
    namespace: &'a Namespace,
}

impl<'a> HandPack<'a> {
    /// The pack of this name in `dir`.
    #[must_use]
    #[inline]
    pub fn new(dir: &'a Path, namespace: &'a Namespace) -> Self {
        Self { dir, namespace }
    }

    /// Whether `dir` has a pack that is written by hand.
    #[must_use]
    #[inline]
    pub fn exists(&self) -> bool {
        self.dir.join(PACK_FILE).is_file()
    }

    /// The file of an entry as it was written; `None` when there is none.
    ///
    /// # Errors
    ///
    /// Any other problem with reading it.
    #[inline]
    pub fn entry(&self, id: &RefId) -> io::Result<Option<String>> {
        let Some(path) = self.path(id) else {
            return Ok(None);
        };
        match fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Keeps the entry in `text` and gives its id, which is made from its name.
    ///
    /// The entry `instead` is written over and keeps its id, whatever the new
    /// name is. Without it nothing is written over.
    ///
    /// # Errors
    ///
    /// [`EntryError`] when the text would not load, the name is taken, or a file
    /// cannot be written.
    #[inline]
    pub fn write(
        &self,
        kind: ContentKind,
        text: &str,
        instead: Option<&RefId>,
    ) -> Result<RefId, EntryError> {
        let id = match instead {
            Some(id) if id.kind() == kind.as_str() => id.clone(),
            Some(id) => return Err(EntryError::Invalid(format!("{id} is of another kind"))),
            None => self.new_id(kind, text)?,
        };
        parse(&id, kind, text).map_err(EntryError::Invalid)?;
        let path = self
            .path(&id)
            .ok_or_else(|| EntryError::Invalid(format!("{id} is not in {}", self.namespace)))?;
        if instead.is_none() && path.exists() {
            return Err(EntryError::Taken(id));
        }
        self.create()?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let fresh = path.with_extension("md.tmp");
        fs::write(&fresh, text)?;
        fs::rename(&fresh, &path)?;
        Ok(id)
    }

    /// The id that the name in `text` gives.
    fn new_id(&self, kind: ContentKind, text: &str) -> Result<RefId, EntryError> {
        let id = |slug: &str| {
            let id = format!("{}:{}/{slug}", self.namespace, kind.as_str());
            RefId::parse(&id).map_err(|_| {
                EntryError::Invalid("the name needs a letter from a to z or a digit".to_owned())
            })
        };
        let name = parse(&id("new")?, kind, text)
            .map_err(EntryError::Invalid)?
            .name();
        let slug = slugify(&name);
        id(slug.get(..LONGEST).unwrap_or(&slug).trim_end_matches('-'))
    }

    /// The file of an entry; `None` when it belongs to another pack or has no
    /// folder.
    fn path(&self, id: &RefId) -> Option<PathBuf> {
        let (folder, _) = FOLDERS
            .iter()
            .find(|(_, kind)| kind.as_str() == id.kind())?;
        let is_here = id.namespace() == self.namespace.as_str() && !id.slug().contains('/');
        is_here.then(|| self.dir.join(folder).join(format!("{}.md", id.slug())))
    }

    /// Makes the folder and says whose it is, unless that is done.
    fn create(&self) -> io::Result<()> {
        if self.exists() {
            return Ok(());
        }
        fs::create_dir_all(self.dir)?;
        fs::write(self.dir.join(PACK_FILE), "name = \"House rules\"\n")
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const HAT: &str = "+++\nname = \"Odd Hat\"\n+++\nIt is odd.\n";

    fn home() -> Namespace {
        Namespace::parse("pack.home").expect("a literal namespace")
    }

    fn id(raw: &str) -> RefId {
        RefId::parse(raw).expect("a literal id")
    }

    #[test]
    fn an_entry_makes_the_pack_and_can_be_changed() {
        let dir = TempDir::new().expect("a temporary directory");
        let (folder, namespace) = (dir.path().join("pack.home"), home());
        let pack = HandPack::new(&folder, &namespace);
        let hat = id("pack.home:item/odd-hat");
        assert!(!pack.exists());
        assert_eq!(pack.entry(&hat).expect("nothing is wrong"), None);

        let made = pack
            .write(ContentKind::Item, HAT, None)
            .expect("it is kept");
        let again = pack.write(ContentKind::Item, HAT, None);
        let renamed = HAT.replace("Odd Hat", "Odder Hat");
        let changed = pack.write(ContentKind::Item, &renamed, Some(&hat));

        assert_eq!(made, hat);
        assert!(pack.exists());
        assert!(matches!(again, Err(EntryError::Taken(taken)) if taken == hat));
        assert_eq!(changed.expect("it is kept"), hat);
        assert_eq!(pack.entry(&hat).expect("it is read"), Some(renamed));
        let files = fs::read_dir(folder.join("items")).expect("the folder");
        assert_eq!(files.count(), 1);
    }

    #[test]
    fn a_pack_that_is_there_keeps_its_name() {
        let dir = TempDir::new().expect("a temporary directory");
        let namespace = home();
        fs::write(dir.path().join(PACK_FILE), "name = \"Mine\"").expect("the manifest");

        let written = HandPack::new(dir.path(), &namespace).write(ContentKind::Item, HAT, None);

        assert!(written.is_ok());
        let manifest = fs::read_to_string(dir.path().join(PACK_FILE)).expect("the manifest");
        assert_eq!(manifest, "name = \"Mine\"");
    }

    #[test]
    fn what_would_not_load_is_not_kept() {
        let dir = TempDir::new().expect("a temporary directory");
        let folder = dir.path().join("pack.home");
        let namespace = home();
        let pack = HandPack::new(&folder, &namespace);
        let other = id("pack.far:item/odd-hat");
        let spell = id("pack.home:spell/zap");
        for (text, instead, said) in [
            ("It is odd.", None, "must start with facts"),
            ("+++\nname = \"\"\n+++\n", None, "name is empty"),
            (
                "+++\nname = \"\u{e9}\"\n+++\n",
                None,
                "a letter from a to z",
            ),
            (HAT, Some(&other), "is not in pack.home"),
            (HAT, Some(&spell), "of another kind"),
        ] {
            let refused = pack.write(ContentKind::Item, text, instead);
            let refused = refused.expect_err(said).to_string();
            assert!(refused.contains(said), "{refused}");
        }
        assert!(!folder.exists());
        assert_eq!(pack.entry(&other).expect("nothing is wrong"), None);
        let rule = id("pack.home:rule/zap");
        assert_eq!(pack.entry(&rule).expect("nothing is wrong"), None);
    }

    #[test]
    fn a_long_name_gives_a_short_file_name() {
        let dir = TempDir::new().expect("a temporary directory");
        let namespace = home();
        let text = format!("+++\nname = \"{}\"\n+++\n", "Hat of Hats ".repeat(20));

        let made = HandPack::new(dir.path(), &namespace).write(ContentKind::Item, &text, None);

        let made = made.expect("it is kept");
        assert!(made.slug().len() <= LONGEST && !made.slug().ends_with('-'));
    }

    #[test]
    fn files_that_cannot_be_used_say_so() {
        let dir = TempDir::new().expect("a temporary directory");
        let namespace = home();
        let hat = id("pack.home:item/odd-hat");
        fs::create_dir_all(dir.path().join("items/odd-hat.md")).expect("a folder in the way");
        fs::write(dir.path().join("spells"), "").expect("a file in the way");
        let pack = HandPack::new(dir.path(), &namespace);

        let read = pack.entry(&hat);
        let written = pack.write(ContentKind::Item, HAT, Some(&hat));
        let no_folder = pack.write(ContentKind::Spell, HAT, None);

        assert!(read.is_err());
        assert!(matches!(written, Err(EntryError::Io(_))), "{written:?}");
        assert!(matches!(no_folder, Err(EntryError::Io(_))), "{no_folder:?}");
    }
}
