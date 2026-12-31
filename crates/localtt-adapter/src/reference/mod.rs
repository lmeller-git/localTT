//! Content sources behind the engine's `ReferenceSource` port
//! (`docs/architecture.md` section 8).
//!
//! Layout: `index` composes loaded snapshots, `snapshot` owns the on-disk
//! format and its writer, `source` defines the reader seam and the directory
//! reader, `srd` holds the shipped snapshot inside the program (feature `srd`),
//! `fixture` is the in-memory test source (feature `testing`),
//! `aliases` owns one-hop resolution, `pack` reads the packs people write by hand
//! and `files` finds what they link to,
//! `spell_text`, `spell_effect` and `monster_attacks` read what the rules need from the text
//! of a spell or a creature,
//! `replace` settles which entry stands in for another, `selection` says which packs are
//! used, and `import` holds the one-time
//! converters and `build` fetches what they read (feature `convert`).
//!
//! The snapshot format stores the engine's content enums (`ContentKind`,
//! `ContentData`, `Provenance`) as-is, so the format is only as stable as those
//! types; changing one of them is a snapshot-format change and needs a
//! `CURRENT_SNAPSHOT_VERSION` decision.

#[cfg(feature = "convert")]
pub mod build;
#[cfg(feature = "convert")]
pub mod import;

mod about;
mod aliases;
mod class_table;
mod files;
#[cfg(feature = "testing")]
mod fixture;
mod index;
mod measures;
mod monster_attacks;
mod monster_text;
mod pack;
mod replace;
mod selection;
mod snapshot;
mod source;
mod spell_effect;
mod spell_text;
#[cfg(feature = "srd")]
mod srd;

#[cfg(feature = "testing")]
pub use fixture::FixtureSource;
pub use index::{IndexedSources, LayeredSources, SkippedSource};
#[cfg(feature = "convert")]
pub use pack::{EntryError, HandPack};
pub use selection::{KnownPack, PackSelection};
pub use snapshot::{CURRENT_SNAPSHOT_VERSION, ImportReport, SourceSnapshot, write_source};
pub use source::SnapshotReader;

/// The data root in this checkout: `<crate>/data`.
///
/// `just content` builds the `srd2014` namespace into it; this is the source
/// the tests and the workspace default use. It is a build-time path; the server
/// looks beside an installed binary first (CONTENT-9).
pub const SHIPPED_DATA_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");
