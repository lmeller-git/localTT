//! Store implementations behind the engine's `CampaignStore` port
//! (`docs/architecture.md` section 7).
//!
//! Layout per `docs/architecture.md` section 7: `memory` (feature `testing`; engine tests and the contract suite),
//! `sqlite` (feature `sqlite`; the shipped store), `export` (bundle decode and import), the
//! `StoreBackup` capability, and the crate-internal `schema` and
//! `doc_migrations` modules.
//!
//! The document pipeline lives in [`crate::load`]; `parse_document` and
//! `parse_value` are its store-facing wrappers, and `to_document` is the single
//! serialization point. The patch-shape preconditions live here too, so both
//! stores behave identically where the RFC demands it.

#[cfg(any(feature = "sqlite", feature = "testing"))]
use localtt_engine::ports::store::StatePatch;
use localtt_engine::ports::store::StoreFault;
#[cfg(any(feature = "sqlite", feature = "testing"))]
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::load;

pub mod export;
pub mod files;
#[cfg(feature = "testing")]
pub mod memory;
#[cfg(feature = "sqlite")]
pub mod sqlite;

#[cfg(feature = "sqlite")]
pub(crate) mod backup;
pub(crate) mod doc_migrations;
#[cfg(feature = "sqlite")]
pub(crate) mod schema;

#[cfg(feature = "sqlite")]
pub use backup::StoreBackup;
pub use export::{ExportBundle, decode_bundle, import_into};
pub use files::{FileFault, FileStore};
#[cfg(feature = "testing")]
pub use memory::MemoryStore;
#[cfg(feature = "sqlite")]
pub use sqlite::{SqliteOptions, SqliteStore};

/// Parses one stored document text through the schema-gated pipeline in
/// [`crate::load`].
#[cfg(any(feature = "sqlite", feature = "testing"))]
pub(crate) fn parse_document<T: DeserializeOwned>(text: &str) -> Result<T, StoreFault> {
    load::load_checked(text).map_err(StoreFault::from)
}

/// Parses one document already decoded into a JSON value, through the same
/// pipeline as [`parse_document`].
pub(crate) fn parse_value<T: DeserializeOwned>(value: &Value) -> Result<T, StoreFault> {
    load::load_value(value).map_err(StoreFault::from)
}

/// Serializes a typed document to its stored form.
///
/// Serialization is total for the current document types (no floats,
/// string-keyed maps): a failure can only mean a future document type that
/// cannot be stored, and it is a `Backend` fault, not a corrupt file.
#[cfg(any(feature = "sqlite", feature = "testing"))]
pub(crate) fn to_document<T: Serialize>(value: &T) -> Result<String, StoreFault> {
    serde_json::to_string(value).map_err(|error| StoreFault::Backend {
        message: format!("serializing a document failed: {error}"),
    })
}

/// Enforces the patch-only `apply` preconditions (items 1, 2, 4 and 6):
/// duplicate or overlapping entity lists, feed append order, and
/// appends below the trim cutoff.
///
/// The store-state preconditions (items 3, 5, 7 and 8) stay with each
/// implementation, which knows how to ask its own state.
#[cfg(any(feature = "sqlite", feature = "testing"))]
pub(crate) fn validate_shape(patch: &StatePatch<'_>) -> Result<(), StoreFault> {
    patch.validate()
}

#[cfg(any(feature = "sqlite", feature = "testing"))]
pub(crate) fn invalid_patch(message: impl Into<String>) -> StoreFault {
    StoreFault::InvalidPatch {
        message: message.into(),
    }
}
