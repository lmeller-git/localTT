//! The initiative order.

use leptos::prelude::*;
use localtt_core::types::EntityId;
use localtt_protocol::{EntityViewBodyDto, InitiativeEntryViewDto};

use super::{
    api::{execute_command, execute_command_then},
    state::AppState,
};
use crate::{
    commands::{self},
    format,
};

#[component]
pub(super) fn InitiativePanel(state: RwSignal<AppState>) -> impl IntoView {
    let entries = move || {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map(|campaign| campaign.initiative.entries.clone())
                .unwrap_or_default()
        })
    };
    let round = move || {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map_or(0, |campaign| campaign.initiative.round)
        })
    };
    let round_label = move || {
        let round = round();
        if round == 0 {
            "Not started".to_owned()
        } else {
            format!("Round {round}")
        }
    };
    let advance_label = move || {
        let started = state.with(|state| {
            state
                .campaign
                .as_ref()
                .is_some_and(|campaign| campaign.initiative.current.is_some())
        });
        if started {
            "Next turn"
        } else {
            "Start encounter"
        }
    };
    let candidates = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .filter(|entity| matches!(&entity.body, Some(EntityViewBodyDto::Statblock(_))))
                .map(|entity| (entity.id, format::entity_name(entity)))
                .collect::<Vec<_>>()
        })
    });
    let add_entity = RwSignal::new(None::<EntityId>);
    let add_value = RwSignal::new("10".to_owned());
    let advance = move |_| execute_command(state, commands::advance_initiative_command());
    let clear = move |_| execute_command(state, commands::clear_initiative_command());
    let add = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some(entity) = add_entity.get() else {
            state.update(|state| state.fail("choose a participant"));
            return;
        };
        match commands::set_initiative_command(entity, &add_value.get()) {
            Ok(command) => {
                execute_command_then(state, command, move || add_entity.set(None));
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <section class="initiative" data-testid="initiative-panel">
            <h2>"Initiative"</h2>
            <p class="muted" data-testid="initiative-round">
                {round_label}
            </p>
            {move || {
                if entries().is_empty() {
                    view! {
                        <p class="muted" data-testid="initiative-empty">
                            "No one is in the initiative order yet."
                        </p>
                    }
                        .into_any()
                } else {
                    view! {
                        <ol class="initiative-list">
                            <For
                                each=entries
                                key=|entry| {
                                    (entry.entity, entry.value, entry.owner, entry.name.clone())
                                }
                                children=move |entry| view! { <InitiativeRow state entry /> }
                            />
                        </ol>
                    }
                        .into_any()
                }
            }}
            {move || {
                state.with(AppState::is_dm)
                    .then(|| {
                        view! {
                            <div class="actions initiative-controls">
                                <button
                                    type="button"
                                    data-testid="initiative-advance"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=advance
                                >
                                    {advance_label}
                                </button>
                                <button
                                    type="button"
                                    data-testid="initiative-clear"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=clear
                                >
                                    "Clear"
                                </button>
                            </div>
                            <form class="command-form" data-testid="initiative-add-form" on:submit=add>
                                <span class="label">"Add participant"</span>
                                <select
                                    name="initiative_entity"
                                    data-testid="initiative-add-entity"
                                    prop:value=move || {
                                        add_entity.get().map(|id| id.to_string()).unwrap_or_default()
                                    }
                                    on:change=move |event| {
                                        let raw = event_target_value(&event);
                                        let selected = candidates.with_untracked(|candidates| {
                                            candidates
                                                .iter()
                                                .map(|(id, _)| *id)
                                                .find(|id| id.to_string() == raw)
                                        });
                                        add_entity.set(selected);
                                    }
                                >
                                    <option value="">"Choose a participant"</option>
                                    <For
                                        each=move || candidates.get()
                                        key=|(id, _)| *id
                                        children=move |(id, name)| {
                                            view! { <option value=id.to_string()>{name}</option> }
                                        }
                                    />
                                </select>
                                <div class="field-row">
                                    <input
                                        type="number"
                                        name="initiative_value"
                                        data-testid="initiative-add-value"
                                        aria-label="Initiative value"
                                        prop:value=move || add_value.get()
                                        on:input=move |event| add_value.set(event_target_value(&event))
                                    />
                                    <button
                                        type="submit"
                                        data-testid="initiative-add"
                                        disabled=move || state.with(|state| state.busy)
                                    >
                                        "Add"
                                    </button>
                                </div>
                            </form>
                        }
                    })
            }}
        </section>
    }
}

#[component]
pub(super) fn InitiativeRow(
    state: RwSignal<AppState>,
    entry: InitiativeEntryViewDto,
) -> impl IntoView {
    let id = entry.entity;
    let owner = entry.owner;
    let name = entry.name;
    let stored = entry.value;
    let value = RwSignal::new(stored.to_string());
    let is_current = move || {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .and_then(|campaign| campaign.initiative.current)
        }) == Some(id)
    };
    let is_dm = move || state.with(AppState::is_dm);
    let is_own = move || {
        state.with(|state| {
            let live_owner = state.entity(id).map_or(owner, |entity| entity.owner);
            state
                .campaign
                .as_ref()
                .is_some_and(|campaign| campaign.viewer == live_owner)
        })
    };
    let can_edit = move || is_dm() || is_own();
    let owner_label = move || {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map(|campaign| format::player_name(owner, &campaign.roster))
                .unwrap_or_else(|| owner.to_string())
        })
    };
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match commands::set_initiative_command(id, &value.get()) {
            Ok(command) => execute_command(state, command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let remove = move |_| execute_command(state, commands::remove_initiative_command(id));
    let turn = move |_| execute_command(state, commands::set_initiative_turn_command(id));

    view! {
        <li
            class="initiative-row"
            data-testid="initiative-row"
            data-entity-id=id.to_string()
            class:current=is_current
        >
            <div class="initiative-who">
                <span class="initiative-value">{stored}</span>
                <span class="initiative-name">{name}</span>
                <span class="muted">{owner_label}</span>
                {move || {
                    is_current()
                        .then(|| view! { <span class="badge" data-testid="initiative-current">"current"</span> })
                }}
            </div>
            <div class="initiative-actions">
                {move || {
                    if can_edit() {
                        view! {
                            <form class="initiative-set" on:submit=submit>
                                <input
                                    type="number"
                                    data-testid="initiative-value-input"
                                    aria-label="Initiative value"
                                    prop:value=move || value.get()
                                    on:input=move |event| value.set(event_target_value(&event))
                                />
                                <button
                                    type="submit"
                                    data-testid="initiative-set"
                                    disabled=move || state.with(|state| state.busy)
                                >
                                    "Set"
                                </button>
                            </form>
                        }
                            .into_any()
                    } else {
                        view! { <span></span> }.into_any()
                    }
                }}
                {move || {
                    is_dm()
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    data-testid="initiative-turn"
                                    disabled=move || state.with(|state| state.busy) || is_current()
                                    on:click=turn
                                >
                                    "Set turn"
                                </button>
                            }
                        })
                }}
                {move || {
                    is_dm()
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    data-testid="initiative-remove"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=remove
                                >
                                    "Remove"
                                </button>
                            }
                        })
                }}
            </div>
        </li>
    }
}
