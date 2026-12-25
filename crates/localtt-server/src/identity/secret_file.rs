//! Reading and atomically publishing the secret files behind the DM key.

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use uuid::Uuid;

use super::dm_key::DmKeyError;

/// Reads a secret file, returning `None` when it does not exist.
///
/// The caller trims and validates the contents; this helper only turns a
/// missing file into a value instead of an error.
///
/// # Errors
///
/// [`DmKeyError::Io`] for a path that exists but cannot be read.
pub(super) fn read_secret(path: &Path) -> Result<Option<String>, DmKeyError> {
    match fs::read_to_string(path) {
        Ok(secret) => Ok(Some(secret)),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(DmKeyError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// A secret written to a same-directory temporary file, not yet visible at its
/// final path.
///
/// [`Self::write`] creates the temporary file with owner-only permissions and
/// fsyncs it; [`Self::commit`] makes it visible with one atomic rename. The
/// temporary file is removed on drop, so a failed engine commit leaves nothing
/// behind. On Unix the parent directory is fsynced after the rename; other
/// platforms rely on the rename itself.
#[derive(Debug)]
pub(super) struct StagedSecret {
    temp: PathBuf,
    target: PathBuf,
}

impl StagedSecret {
    /// Stages `secret` beside `target`.
    ///
    /// # Errors
    ///
    /// [`DmKeyError::Io`] when the temporary file cannot be created, written
    /// or fsynced.
    pub(super) fn write(target: &Path, secret: &str) -> Result<Self, DmKeyError> {
        let staged = Self {
            temp: temporary_path(target),
            target: target.to_path_buf(),
        };
        let io_error = |source| DmKeyError::Io {
            path: staged.temp.clone(),
            source,
        };
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&staged.temp).map_err(io_error)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(io_error)?;
        }
        file.write_all(secret.as_bytes()).map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        Ok(staged)
    }

    /// Atomically renames the staged secret over its target.
    ///
    /// # Errors
    ///
    /// [`DmKeyError::Io`] when the rename or the parent-directory fsync fails.
    /// The temporary file is removed on failure.
    pub(super) fn commit(self) -> Result<(), DmKeyError> {
        fs::rename(&self.temp, &self.target).map_err(|source| DmKeyError::Io {
            path: self.target.clone(),
            source,
        })?;
        #[cfg(unix)]
        {
            let parent = self.target.parent().unwrap_or_else(|| Path::new("."));
            let io_error = |source| DmKeyError::Io {
                path: parent.to_path_buf(),
                source,
            };
            File::open(parent)
                .map_err(io_error)?
                .sync_all()
                .map_err(io_error)?;
        }
        Ok(())
    }
}

impl Drop for StagedSecret {
    #[inline]
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}

fn temporary_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map_or_else(|| "secret".into(), |name| name.to_os_string());
    let mut temp = OsString::from(".");
    temp.push(name);
    temp.push(format!(".tmp-{}", Uuid::new_v4().simple()));
    target.with_file_name(temp)
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn reading_a_missing_secret_is_not_an_error() {
        let dir = tempdir().expect("a temporary directory");
        assert_eq!(
            read_secret(&dir.path().join("missing")).expect("a missing file is absent"),
            None
        );
    }

    #[test]
    fn a_staged_secret_becomes_visible_only_on_commit() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let path = dir.path().join("campaign.sqlite.dm.key");

        // Act
        let staged = StagedSecret::write(&path, "dm-secret").expect("the secret stages");
        assert!(!path.exists(), "the target is untouched before the commit");
        staged.commit().expect("the rename succeeds");

        // Assert
        assert_eq!(
            read_secret(&path)
                .expect("the key file reads")
                .expect("the key file exists"),
            "dm-secret"
        );
        let leftovers = fs::read_dir(dir.path())
            .expect("the directory reads")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "campaign.sqlite.dm.key")
            .count();
        assert_eq!(leftovers, 0, "the temporary file is gone");
    }

    #[test]
    fn dropping_a_staged_secret_removes_the_temporary_file() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let path = dir.path().join("campaign.sqlite.dm.key");
        let staged = StagedSecret::write(&path, "dm-secret").expect("the secret stages");

        // Act
        drop(staged);

        // Assert
        assert!(!path.exists(), "an abandoned secret is never published");
        assert_eq!(
            fs::read_dir(dir.path())
                .expect("the directory reads")
                .count(),
            0
        );
    }

    #[test]
    fn committing_a_staged_secret_replaces_an_existing_key() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let path = dir.path().join("campaign.sqlite.dm.key");
        fs::write(&path, "old-key").expect("the initial key writes");

        // Act
        StagedSecret::write(&path, "new-key")
            .expect("the replacement stages")
            .commit()
            .expect("the rename succeeds");

        // Assert
        assert_eq!(
            read_secret(&path)
                .expect("the key file reads")
                .expect("the key file exists"),
            "new-key"
        );
    }

    #[test]
    fn a_staged_secret_cannot_be_written_to_a_missing_directory() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let path = dir.path().join("missing/campaign.sqlite.dm.key");

        // Act
        let result = StagedSecret::write(&path, "dm-secret");

        // Assert
        assert!(matches!(result, Err(DmKeyError::Io { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn a_staged_secret_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let path = dir.path().join("campaign.sqlite.dm.key");

        // Act
        StagedSecret::write(&path, "dm-secret")
            .expect("the secret stages")
            .commit()
            .expect("the rename succeeds");

        // Assert
        let mode = fs::metadata(&path)
            .expect("the key file has metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}
