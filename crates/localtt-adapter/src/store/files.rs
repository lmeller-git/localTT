//! The bytes of attached files, in one directory per campaign
//! (`docs/architecture.md` section 7; STORE-18).
//!
//! They stay out of the SQLite file, because every start copies that file as a
//! backup. A document names its files by id; this store knows nothing else about
//! them.

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use localtt_core::types::{FileId, Uuid};
use thiserror::Error;

/// How much all files of one campaign may take, in bytes.
const MAX_TOTAL: u64 = 1024 * 1024 * 1024;

/// How long a file stays after the last start that still used it, so that a
/// startup backup which names it keeps working.
const KEEP_UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The suffix of a file that is still being written.
const TEMP_SUFFIX: &str = "tmp";

/// Why a file could not be stored or read.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum FileFault {
    /// The campaign's files would take more than it may use.
    #[error("the files of this campaign would take more than {limit} bytes")]
    Full {
        /// The most all files together may take.
        limit: u64,
    },
    /// The directory or a file in it could not be used.
    #[error("{action}: {error}")]
    Io {
        /// What was attempted.
        action: &'static str,
        /// The failure.
        error: io::Error,
    },
}

/// Names an attempt, for `map_err`.
fn io_fault(action: &'static str) -> impl FnOnce(io::Error) -> FileFault {
    move |error| FileFault::Io { action, error }
}

/// The directory that holds the attached files of one campaign.
#[derive(Clone, Debug)]
pub struct FileStore {
    dir: PathBuf,
    max_total: u64,
}

impl FileStore {
    /// Uses `dir`, which is created with the first file.
    #[must_use]
    #[inline]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            max_total: MAX_TOTAL,
        }
    }

    /// Stores `bytes` under `id`, readable by this user only.
    ///
    /// # Errors
    ///
    /// [`FileFault::Full`] past the campaign's limit, [`FileFault::Io`] when the
    /// file cannot be written. Nothing is left behind then.
    #[inline]
    pub fn save(&self, id: FileId, bytes: &[u8]) -> Result<(), FileFault> {
        create_dir(&self.dir).map_err(io_fault("creating the file directory"))?;
        let used = self.used().map_err(io_fault("listing the files"))?;
        if used.saturating_add(bytes.len() as u64) > self.max_total {
            return Err(FileFault::Full {
                limit: self.max_total,
            });
        }
        let path = self.path(id);
        let temporary = path.with_extension(TEMP_SUFFIX);
        let written = write_private(&temporary, bytes).and_then(|()| fs::rename(&temporary, &path));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written.map_err(io_fault("writing a file"))
    }

    /// The bytes stored under `id`; `None` when there are none.
    ///
    /// # Errors
    ///
    /// [`FileFault::Io`] when the file cannot be read.
    #[inline]
    pub fn read(&self, id: FileId) -> Result<Option<Vec<u8>>, FileFault> {
        match fs::read(self.path(id)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_fault("reading a file")(error)),
        }
    }

    /// Deletes the bytes stored under `id`, if there are any.
    ///
    /// # Errors
    ///
    /// [`FileFault::Io`] when the file cannot be deleted.
    #[inline]
    pub fn remove(&self, id: FileId) -> Result<(), FileFault> {
        match fs::remove_file(self.path(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(io_fault("deleting a file")(error))
            }
            _ => Ok(()),
        }
    }

    /// Deletes what no document has used for 30 days, and unfinished uploads.
    ///
    /// Runs at startup, before anything is uploaded. A file in `used` counts as
    /// used at `now`. Anything not named like a stored file is left alone.
    ///
    /// # Errors
    ///
    /// [`FileFault::Io`] for the first file that cannot be handled.
    #[inline]
    pub fn sweep(&self, used: &BTreeSet<FileId>, now: SystemTime) -> Result<(), FileFault> {
        let fault = || io_fault("cleaning up the files");
        for path in self.list().map_err(fault())? {
            let Some(id) = file_id(&path) else {
                continue;
            };
            if path.extension().is_some() {
                fs::remove_file(&path).map_err(fault())?;
            } else if used.contains(&id) {
                fs::OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .and_then(|file| file.set_modified(now))
                    .map_err(fault())?;
            } else {
                let last_used = fs::metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .map_err(fault())?;
                if now
                    .duration_since(last_used)
                    .is_ok_and(|age| age > KEEP_UNUSED)
                {
                    fs::remove_file(&path).map_err(fault())?;
                }
            }
        }
        Ok(())
    }

    fn path(&self, id: FileId) -> PathBuf {
        self.dir.join(id.to_string())
    }

    /// Everything in the directory; nothing before the first file.
    fn list(&self) -> io::Result<Vec<PathBuf>> {
        match fs::read_dir(&self.dir) {
            Ok(entries) => entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    /// How many bytes the files take.
    fn used(&self) -> io::Result<u64> {
        self.list()?
            .iter()
            .map(|path| match fs::metadata(path) {
                Ok(metadata) => Ok(metadata.len()),
                // Another upload has just finished or failed.
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
                Err(error) => Err(error),
            })
            .sum()
    }
}

/// The id in the name of a stored or unfinished file.
fn file_id(path: &Path) -> Option<FileId> {
    let known = path
        .extension()
        .is_none_or(|extension| extension == TEMP_SUFFIX);
    let stem = path.file_stem()?.to_str()?;
    known
        .then(|| Uuid::parse_str(stem).ok())?
        .map(FileId::from_uuid)
}

fn create_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(dir)
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, FileStore) {
        let root = tempfile::tempdir().expect("a temporary directory");
        let store = FileStore::new(root.path().join("files"));
        (root, store)
    }

    fn names(store: &FileStore) -> Vec<String> {
        let mut names: Vec<_> = store
            .list()
            .expect("the directory lists")
            .iter()
            .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_file_reads_back_until_it_is_removed() {
        let (_root, store) = store();
        let id = FileId::new();
        assert_eq!(store.read(id).expect("nothing is stored"), None);

        store.save(id, b"map").expect("it fits");
        assert_eq!(names(&store), [id.to_string()]);
        assert_eq!(
            store.read(id).expect("readable").as_deref(),
            Some(&b"map"[..])
        );

        store.remove(id).expect("removable");
        store.remove(id).expect("already gone");
        assert_eq!(store.read(id).expect("nothing is stored"), None);
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private_to_this_user() {
        use std::os::unix::fs::PermissionsExt;

        let (_root, store) = store();
        let id = FileId::new();
        store.save(id, b"secret").expect("it fits");

        let mode = |path: &Path| {
            let metadata = fs::metadata(path).expect("it exists");
            metadata.permissions().mode() & 0o777
        };
        assert_eq!(mode(&store.path(id)), 0o600);
        assert_eq!(mode(&store.dir), 0o700);
    }

    #[test]
    fn a_campaign_holds_a_limited_amount() {
        let (_root, mut store) = store();
        store.max_total = 5;
        store.save(FileId::new(), b"map").expect("it fits");
        assert!(matches!(
            store.save(FileId::new(), b"map"),
            Err(FileFault::Full { limit: 5 })
        ));
        assert_eq!(names(&store).len(), 1);
        store.save(FileId::new(), b"ma").expect("exactly full");
    }

    #[test]
    fn a_sweep_deletes_only_what_is_long_unused() {
        let (_root, store) = store();
        store
            .sweep(&BTreeSet::new(), SystemTime::now())
            .expect("no directory yet");
        let (kept, removed) = (FileId::new(), FileId::new());
        store.save(kept, b"a").expect("it fits");
        store.save(removed, b"b").expect("it fits");
        let foreign = store.dir.join("read me.txt");
        fs::write(&foreign, "mine").expect("writable");
        let unfinished = store.path(FileId::new()).with_extension(TEMP_SUFFIX);
        fs::write(unfinished, "half").expect("writable");

        let used = BTreeSet::from([kept]);
        let day = Duration::from_secs(24 * 60 * 60);
        let start = SystemTime::now();
        store.sweep(&used, start + day * 29).expect("sweeps");
        assert!(store.read(removed).expect("readable").is_some());

        store.sweep(&used, start + day * 31).expect("sweeps");
        assert_eq!(names(&store), [kept.to_string(), "read me.txt".to_owned()]);

        // The last start that used it was day 31.
        store
            .sweep(&BTreeSet::new(), start + day * 60)
            .expect("sweeps");
        assert!(store.read(kept).expect("readable").is_some());
        store
            .sweep(&BTreeSet::new(), start + day * 62)
            .expect("sweeps");
        assert_eq!(names(&store), ["read me.txt"]);
    }
}
