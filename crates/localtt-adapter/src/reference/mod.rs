//! Content sources behind the engine's `ReferenceSource` port
//! (`docs/architecture.md` section 8).
//!
//! Layout: `index` composes loaded snapshots, `snapshot` owns the on-disk
//! format and its writer, `source` defines the reader seam and the directory
//! reader, `fixture` is the in-memory test source (feature `testing`),
//! `aliases` owns one-hop resolution, `pack` reads the packs people write by hand
//! and `files` finds what they link to,
//! `replace` settles which entry stands in for another, and `import` holds the one-time
//! converters (feature `convert`).
//!
//! The snapshot format stores the engine's content enums (`ContentKind`,
//! `ContentData`, `Provenance`) as-is, so the format is only as stable as those
//! types; changing one of them is a snapshot-format change and needs a
//! `CURRENT_SNAPSHOT_VERSION` decision.

#[cfg(feature = "convert")]
pub mod import;

mod aliases;
mod class_table;
mod files;
#[cfg(feature = "testing")]
mod fixture;
mod index;
mod measures;
mod pack;
mod replace;
mod snapshot;
mod source;

#[cfg(feature = "testing")]
pub use fixture::FixtureSource;
pub use index::{IndexedSources, LayeredSources, SkippedSource};
pub use snapshot::{CURRENT_SNAPSHOT_VERSION, ImportReport, SourceSnapshot, write_source};
pub use source::SnapshotReader;

/// The committed data root in this checkout: `<crate>/data`.
///
/// The converted `srd2014` namespace lives under it; this is the source the
/// tests and the workspace default use. It is a build-time path, not an
/// installed-layout promise: U7 resolves the runtime default root and the
/// `--data` flags, and a packaging story installs the directory next to the
/// binary (CONTENT-9, S6).
pub const SHIPPED_DATA_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");
