//! Conversions from the engine's types into the transport DTOs.
//!
//! Everything that names an engine type lives here, behind the `engine`
//! feature, so clients that only consume the DTOs do not link the engine.

mod casting;
mod chat;
mod command;
mod content;
mod creation;
mod effect;
mod error;
mod event;
mod level_up;
mod merge;
mod outcome;
mod sheet;
mod view;

fn all<T, D: From<T>>(items: Vec<T>) -> Vec<D> {
    items.into_iter().map(D::from).collect()
}
