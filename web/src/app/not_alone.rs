//! The places of `alone.rs` in the campaign client, where they stay empty.

use leptos::prelude::*;
use localtt_core::types::EntityId;

use super::state::AppState;

pub(super) const fn open(_state: RwSignal<AppState>) {}

pub(super) const fn notices(_state: RwSignal<AppState>) {}

pub(super) const fn unsaved(_state: RwSignal<AppState>, _entity_id: EntityId) {}

pub(super) const fn duplicate(_state: RwSignal<AppState>, _entity_id: EntityId) {}

pub(super) const fn about(_state: RwSignal<AppState>) {}
