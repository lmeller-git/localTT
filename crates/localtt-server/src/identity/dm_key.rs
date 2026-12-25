//! The DM key lifecycle: which bearer token the DM seat uses, where it is
//! persisted, and how it is kept in sync with the roster's token hash.

use std::{
    fs,
    io,
    path::{Path, PathBuf},
};

use localtt_core::types::{PlayerId, TokenHash};
use localtt_engine::commands::Command;
use thiserror::Error;

use super::{
    secret_file::{StagedSecret, read_secret},
    token::ServerToken,
};
use crate::{app::AppHandle, error::AppError};

/// How startup obtains the DM's bearer token.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DmKeyMode {
    /// Keep a key file beside the campaign. A matching file is reused; a
    /// mismatch, or a missing file while the seat already has a hash, is an
    /// error unless `rotate` is set. With no file and no seat hash, a pre-M5
    /// token file is adopted once.
    File {
        /// Replace the key file and the seat's hash.
        rotate: bool,
    },
    /// Mint a new key on every start and keep no file.
    Ephemeral,
    /// Use this token (tests and embedders).
    Fixed(ServerToken),
}

/// Why the DM key could not be resolved.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DmKeyError {
    /// A key file operation failed.
    #[error("{path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// The DM key file exists but is empty.
    #[error("{path} is empty; delete it or pass --rotate-dm-key")]
    Empty {
        /// The key file.
        path: PathBuf,
    },
    /// The DM key file does not match the selected DM seat.
    #[error("{path} does not match the DM seat's token hash; pass --rotate-dm-key to replace it")]
    Mismatch {
        /// The key file.
        path: PathBuf,
    },
    /// The DM seat has a hash but the key file is gone.
    #[error(
        "{path} is missing while the DM seat already has a key; restore it or pass --rotate-dm-key"
    )]
    Missing {
        /// The expected key file.
        path: PathBuf,
    },
    /// The seat's new hash is committed but the key file could not be
    /// published.
    #[error(
        "the DM key hash is committed but {path} was not published ({source}); rerun with \
         --rotate-dm-key to rewrite it"
    )]
    Unpublished {
        /// The key file.
        path: PathBuf,
        /// Why publishing failed.
        #[source]
        source: Box<DmKeyError>,
    },
    /// The engine refused or could not commit the seat's new hash.
    #[error(transparent)]
    App(#[from] AppError),
}

/// The selected DM seat and the files that hold its key.
#[derive(Clone, Debug)]
pub(crate) struct DmSeat {
    /// The DM seat acting for this process.
    pub(crate) actor: PlayerId,
    /// The seat's current token hash, if any.
    pub(crate) hash: Option<TokenHash>,
    /// The key file beside the campaign.
    pub(crate) key_file: PathBuf,
    /// The pre-M5 per-run token file, adopted once when present.
    pub(crate) legacy_file: PathBuf,
    /// Where an adopted legacy file is moved.
    pub(crate) legacy_migrated: PathBuf,
}

/// The resolved DM token and the notices startup should show.
#[derive(Debug)]
pub(crate) struct ResolvedDmKey {
    /// The DM's bearer token.
    pub(crate) token: ServerToken,
    /// One-line notices about files that were adopted or moved.
    pub(crate) notices: Vec<String>,
}

/// What startup should do with the DM key file.
#[derive(Debug)]
enum KeyPlan {
    /// The file matches the seat; keep both.
    Reuse(ServerToken),
    /// The seat has no hash; adopt the file's token.
    Adopt(ServerToken),
    /// Mint a token and publish a new file.
    Generate,
}

/// Resolves the DM's bearer token and keeps the roster hash in sync.
///
/// # Errors
///
/// The [`DmKeyError`] for an unusable key file, a key that does not match the
/// seat, or a failed commit of the seat's hash.
pub(crate) async fn resolve_dm_key(
    app: &AppHandle,
    seat: &DmSeat,
    mode: &DmKeyMode,
) -> Result<ResolvedDmKey, DmKeyError> {
    match mode {
        DmKeyMode::Fixed(token) => {
            commit_dm_hash(app, seat.actor, token).await?;
            Ok(resolved(token.clone()))
        }
        DmKeyMode::Ephemeral => {
            let token = ServerToken::generate();
            commit_dm_hash(app, seat.actor, &token).await?;
            Ok(resolved(token))
        }
        DmKeyMode::File { rotate } => resolve_from_file(app, seat, *rotate).await,
    }
}

fn resolved(token: ServerToken) -> ResolvedDmKey {
    ResolvedDmKey {
        token,
        notices: Vec::new(),
    }
}

async fn resolve_from_file(
    app: &AppHandle,
    seat: &DmSeat,
    rotate: bool,
) -> Result<ResolvedDmKey, DmKeyError> {
    let file = read_secret(&seat.key_file)?;
    match plan_dm_key(file.as_deref(), seat.hash.as_ref(), rotate, &seat.key_file)? {
        KeyPlan::Reuse(token) => Ok(resolved(token)),
        KeyPlan::Adopt(token) => {
            commit_dm_hash(app, seat.actor, &token).await?;
            Ok(resolved(token))
        }
        KeyPlan::Generate => generate_key_file(app, seat).await,
    }
}

/// Publishes a new key file: the staged secret is written first, the seat's
/// hash is committed, and only then does the file become visible, so a failed
/// commit leaves nothing behind.
async fn generate_key_file(app: &AppHandle, seat: &DmSeat) -> Result<ResolvedDmKey, DmKeyError> {
    let adopted = match read_secret(&seat.legacy_file)? {
        Some(secret) if !secret.trim().is_empty() => Some(ServerToken::from_secret(secret.trim())),
        _ => None,
    };
    let token = adopted.clone().unwrap_or_else(ServerToken::generate);
    let staged = StagedSecret::write(&seat.key_file, token.expose())?;
    commit_dm_hash(app, seat.actor, &token).await?;
    staged.commit().map_err(|source| DmKeyError::Unpublished {
        path: seat.key_file.clone(),
        source: Box::new(source),
    })?;

    let mut notices = Vec::new();
    if adopted.is_some() && seat.legacy_file.is_file() {
        notices.push(match fs::rename(&seat.legacy_file, &seat.legacy_migrated) {
            Ok(()) => format!(
                "adopted {} as the DM key and moved it to {}",
                seat.legacy_file.display(),
                seat.legacy_migrated.display()
            ),
            Err(error) => format!(
                "adopted {} as the DM key but could not rename it: {error}",
                seat.legacy_file.display()
            ),
        });
    }
    Ok(ResolvedDmKey { token, notices })
}

/// Chooses between reusing, adopting and replacing the DM key file.
///
/// A missing file with an existing seat hash fails closed; only an explicit
/// rotation may replace it.
fn plan_dm_key(
    file: Option<&str>,
    seat: Option<&TokenHash>,
    rotate: bool,
    path: &Path,
) -> Result<KeyPlan, DmKeyError> {
    if rotate {
        return Ok(KeyPlan::Generate);
    }
    let Some(secret) = file else {
        return if seat.is_some() {
            Err(DmKeyError::Missing {
                path: path.to_path_buf(),
            })
        } else {
            Ok(KeyPlan::Generate)
        };
    };
    let secret = secret.trim();
    if secret.is_empty() {
        return Err(DmKeyError::Empty {
            path: path.to_path_buf(),
        });
    }
    let token = ServerToken::from_secret(secret);
    match seat {
        Some(hash) if *hash == token.hash() => Ok(KeyPlan::Reuse(token)),
        Some(_) => Err(DmKeyError::Mismatch {
            path: path.to_path_buf(),
        }),
        None => Ok(KeyPlan::Adopt(token)),
    }
}

async fn commit_dm_hash(
    app: &AppHandle,
    actor: PlayerId,
    token: &ServerToken,
) -> Result<(), AppError> {
    app.execute(
        actor,
        Command::RotateDmKey {
            player: actor,
            token_hash: token.hash(),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_path() -> PathBuf {
        PathBuf::from("/data/campaigns/default.sqlite.dm.key")
    }

    #[test]
    fn a_matching_key_file_is_reused() {
        // Arrange
        let token = ServerToken::from_secret("dm-secret");
        let hash = token.hash();

        // Act
        let plan = plan_dm_key(Some("dm-secret"), Some(&hash), false, &key_path())
            .expect("the file matches the seat");

        // Assert
        assert!(matches!(plan, KeyPlan::Reuse(reused) if reused.expose() == "dm-secret"));
    }

    #[test]
    fn a_mismatched_key_file_is_refused_without_rotation() {
        // Arrange
        let seat = ServerToken::from_secret("seat-secret").hash();

        // Act
        let result = plan_dm_key(Some("stale-secret"), Some(&seat), false, &key_path());

        // Assert
        assert!(matches!(
            result,
            Err(DmKeyError::Mismatch { path }) if path == key_path()
        ));
    }

    #[test]
    fn a_missing_key_file_with_a_seat_hash_is_refused() {
        // Arrange
        let seat = ServerToken::from_secret("seat-secret").hash();

        // Act
        let result = plan_dm_key(None, Some(&seat), false, &key_path());

        // Assert
        assert!(matches!(
            result,
            Err(DmKeyError::Missing { path }) if path == key_path()
        ));
    }

    #[test]
    fn a_key_file_without_a_seat_hash_is_adopted() {
        // Act
        let plan = plan_dm_key(Some("dm-secret"), None, false, &key_path())
            .expect("a fresh seat adopts the file");

        // Assert
        assert!(matches!(plan, KeyPlan::Adopt(token) if token.expose() == "dm-secret"));
    }

    #[test]
    fn an_empty_key_file_is_refused() {
        // Act
        let result = plan_dm_key(Some("   \n"), None, false, &key_path());

        // Assert
        assert!(matches!(
            result,
            Err(DmKeyError::Empty { path }) if path == key_path()
        ));
    }

    #[test]
    fn rotation_generates_even_when_the_file_matches() {
        // Arrange
        let seat = ServerToken::from_secret("dm-secret").hash();

        // Act
        let plan = plan_dm_key(Some("dm-secret"), Some(&seat), true, &key_path())
            .expect("rotation is always allowed");

        // Assert
        assert!(matches!(plan, KeyPlan::Generate));
    }

    #[test]
    fn a_missing_file_and_hash_generates_a_new_key() {
        // Act
        let plan = plan_dm_key(None, None, false, &key_path()).expect("a fresh campaign generates");

        // Assert
        assert!(matches!(plan, KeyPlan::Generate));
    }
}
