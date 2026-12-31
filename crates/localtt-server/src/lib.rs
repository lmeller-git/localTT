//! The driving layer: async façade, actor, startup and the HTTP adapter.
//!
//! The engine and the stores stay synchronous. [`app::AppHandle`] serializes
//! every call on one actor thread, and [`app::EventStream`] projects committed
//! changes per viewer. The REST adapter in [`http`] is a client of it; [`protocol`]
//! re-exports the shared wire contract from `localtt-protocol`.

#![deny(missing_docs)]

pub mod app;
pub mod compose;
mod config;
pub mod error;
pub mod http;
pub mod identity;
#[cfg(feature = "mcp")]
mod mcp;
pub mod net;
pub mod packs;
mod projection;
mod session;
mod shelf;

pub use localtt_protocol as protocol;
pub use shelf::{NewEntry, Packs};
