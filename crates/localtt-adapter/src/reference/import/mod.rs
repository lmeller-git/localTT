//! One-time converters into the snapshot format
//! (`docs/architecture.md` section 8).
//!
//! Ingestion is separate from serving: a converter reads some external format,
//! emits a [`SourceSnapshot`], and never runs at play time. Hand-authored packs
//! (U8) normalize into the same model through the pack loader instead.

use std::path::Path;

use localtt_core::types::RefId;
use thiserror::Error;

use crate::reference::snapshot::SourceSnapshot;

mod books;
mod chapters;
mod choices;
mod draft;
mod fivetools;
mod gear;
mod html;
pub mod open5e;
mod origins;
mod supplies;
mod variants;

pub use books::BookImporter;
pub(crate) use books::FILES as BOOK_FILES;
pub use draft::draft;
pub use fivetools::{Converted, convert, convert_using};
pub use open5e::Open5eImporter;

pub use crate::reference::ImportReport;

/// One-time conversion from an external source format to a [`SourceSnapshot`].
pub trait Importer {
    /// The format identifier recorded in the report, e.g. `"open5e"`.
    fn format(&self) -> &'static str;

    /// Reads the source tree and produces a snapshot; never touches the
    /// network.
    fn import(&self, input: &Path) -> Result<SourceSnapshot, ImportError>;
}

/// Import failure.
///
/// `file` is dataset-relative; messages are diagnostic, not user-facing.
#[derive(Clone, Debug, Error)]
#[non_exhaustive]
pub enum ImportError {
    /// The input tree or a required file is missing or unreadable.
    #[error("the source tree is unavailable: {message}")]
    Unavailable {
        /// Diagnostic detail (path, IO error).
        message: String,
    },
    /// A source file did not parse, or a record cannot be mapped.
    #[error("{file} is corrupt: {message}")]
    Corrupt {
        /// Dataset-relative file name.
        file: String,
        /// Diagnostic detail (parse error, unmappable record).
        message: String,
    },
    /// Two source records produce the same `RefId`; the converter resolves
    /// nothing silently.
    #[error("two records collide on {id}: {first} and {second}")]
    Collision {
        /// The colliding reference id.
        id: RefId,
        /// The first record, as `<file>: <name>`.
        first: String,
        /// The second record, as `<file>: <name>`.
        second: String,
    },
}
