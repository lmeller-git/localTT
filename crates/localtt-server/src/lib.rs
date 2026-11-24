//! The driving layer: async façade, actor, startup and the TUI/HTTP adapters.
//!
//! The engine and the stores stay synchronous. [`app::AppHandle`] serializes
//! every call on one actor thread, and [`app::EventStream`] projects committed
//! changes per viewer. The TUI and the REST adapter in [`http`] are both clients
//! of this crate; [`protocol`] re-exports the shared wire contract from
//! `localtt-protocol`.

#![deny(missing_docs)]

pub mod app;
pub mod compose;
mod config;
pub mod error;
pub mod http;
pub mod identity;
pub mod net;
mod projection;
mod session;
#[cfg(feature = "tui")]
pub mod tui;

pub use localtt_protocol as protocol;
