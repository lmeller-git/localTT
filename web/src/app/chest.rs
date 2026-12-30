//! The party chest: what is carried together and belongs to nobody in particular.

use leptos::prelude::*;
use localtt_core::types::EntityId;

use super::{
    api::{execute_command, session_context},
    giving::GiveCoins,
    inventory::{InventoryAddForm, InventoryRow},
    paper::CoinBoxes,
    state::AppState,
};
use crate::{commands, giving};

/// The chest open on the desk. Everyone can put things in and take them out.
#[component]
pub(super) fn ChestPanel(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let inventory = Memo::new(move |_| {
        state.with(|state| {
            state
                .statblock(entity_id)
                .and_then(|stats| stats.inventory.clone())
                .unwrap_or_default()
        })
    });
    let coins = Memo::new(move |_| state.with(|state| state.statblock(entity_id)?.coins));
    let recipients = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                giving::recipients(campaign, &state.entities, entity_id)
            })
        })
    });
    view! {
        <section data-testid="inventory-section">
            <CoinBoxes state entity_id writable=true coins />
            <GiveCoins state source=entity_id recipients />
            <InventoryAddForm state entity_id />
            <For
                each=move || inventory.get()
                key=|entry| entry.id
                children=move |entry| {
                    let id = entry.id;
                    let row = Memo::new(move |_| {
                        inventory
                            .with(|entries| entries.iter().find(|entry| entry.id == id).cloned())
                    });
                    move || {
                        row.get()
                            .map(|entry| {
                                view! {
                                    <InventoryRow state entity_id writable=true recipients entry />
                                }
                            })
                    }
                }
            />
        </section>
    }
}

/// Makes the party chest and opens it. It needs no form.
pub(super) fn start_chest(state: RwSignal<AppState>) {
    let Some((actor, ruleset)) = session_context(state) else {
        state.update(|state| state.fail("the campaign is not loaded"));
        return;
    };
    match commands::chest_command(actor, &ruleset) {
        Ok(command) => {
            state.update(|state| state.popover = None);
            execute_command(state, command);
        }
        Err(message) => state.update(|state| state.fail(message)),
    }
}
