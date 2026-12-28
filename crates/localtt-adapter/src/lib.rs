//! Driven adapters: persistence and external data sources (RFC-0001 section 3.4).
//!
//! Depends on [`localtt_core`] (the wire contract) and [`localtt_engine`] (whose
//! ports the adapters implement; docs/decisions.md ARCH-3 and ENG-1). The engine
//! never depends on this crate.
//!
//! The runtime surface is the SQLite store, the snapshot reader and `ChaChaRng`.
//! Two opt-in features keep the rest out of the shipped binary: `convert` (the
//! offline Open5e importer and `localtt-content-convert`) and `testing`
//! (`MemoryStore`, `FixtureSource` and sample character sheets, for the suites of
//! other crates).

#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc, clippy::undocumented_unsafe_blocks)]
#![warn(unsafe_op_in_unsafe_fn)]

pub mod character;
pub mod load;
mod pages;
pub mod pdf;
pub mod reference;
pub mod rng;
pub mod store;
