//! Browser client for local-tt.
//!
//! Pure command, formatting and join-link helpers compile natively so their tests run
//! without a browser. The Leptos app itself is gated to `wasm32`.

#![deny(missing_docs)]

#[cfg(feature = "builder")]
pub mod builder;
pub mod cast;
pub mod catalog;
pub mod chat;
pub mod check;
pub mod combat;
pub mod commands;
pub mod creation;
pub mod editing;
pub mod effects;
pub mod entry;
pub mod export;
pub mod files;
pub mod format;
pub mod giving;
pub mod groups;
pub mod holdings;
pub mod import;
pub mod level_up;
pub mod markup;
pub mod merge;
pub mod party;
pub mod picks;
pub mod shelf;
pub mod trackers;
pub mod url;
pub mod uses;

/// Whether this is the character builder, which works without a server.
#[cfg(target_arch = "wasm32")]
const BUILDER: bool = cfg!(feature = "builder");

#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod http;

#[cfg(target_arch = "wasm32")]
pub use app::start;
