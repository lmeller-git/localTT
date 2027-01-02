//! The initiative order as a player sees it.

use leptos::prelude::*;
use localtt_core::types::Health;
use localtt_protocol::InitiativeEntryViewDto;

use super::{
    api::{execute_command, execute_command_then},
    detail::Detail,
    state::AppState,
    vitals::TurnBoxes,
};
use crate::{
    combat,
    commands::{self},
    format,
    groups,
    url::Screen,
};

/// Whose turn it is, on every screen that does not show the battle itself.
///
/// A player opens the line to see the whole order and set their own initiative.
#[component]
pub(super) fn TurnLine(state: RwSignal<AppState>) -> impl IntoView {
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let line = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref()?;
            let order = &campaign.initiative;
            let shows =
                !order.entries.is_empty() && !(state.is_dm() && state.screen == Screen::Home);
            let me = (!state.is_dm()).then_some(campaign.viewer);
            let paused = groups::waiting(campaign).is_some();
            shows.then(|| (order.round, combat::turn_line(order, me), paused))
        })
    });
    let shown = Memo::new(move |_| line.with(Option::is_some));
    let own_turn = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref()?;
            let plays = !state.is_dm() && groups::waiting(campaign).is_none();
            let turn = combat::own_turn(&campaign.initiative, campaign.viewer);
            turn.filter(|_| plays)
        })
    });
    // While a hidden creature acts, the page still shows the turn before it.
    let ended = RwSignal::new(None);
    Effect::new(move |_| {
        let now = own_turn.get();
        if ended.with_untracked(|ended| ended.is_some() && *ended != now) {
            ended.set(None);
        }
    });
    let mine = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref();
            let shown = campaign.filter(|campaign| {
                state.detail == Detail::Expanded && groups::waiting(campaign).is_none()
            });
            let order = shown.map(|campaign| (campaign.viewer, &campaign.initiative));
            let rows = order.into_iter().flat_map(|(me, order)| {
                let own = order.entries.iter().filter(move |entry| entry.owner == me);
                own.filter_map(|entry| {
                    combat::turn_use(order, entry.entity)?;
                    Some((entry.entity, entry.name.clone()))
                })
            });
            rows.collect::<Vec<_>>()
        })
    });
    let is_over = move || ended.with(|ended| ended.is_some() && *ended == own_turn.get());
    let to_end = move || own_turn.get().filter(|_| !is_over());
    let text = move || {
        line.get().map(|(round, line, paused)| {
            let line = if is_over() {
                "Your turn is over".to_owned()
            } else {
                line
            };
            view! {
                {(round > 0).then(|| view! { <span class="muted">{format!("Round {round}")}</span> })}
                <strong data-testid="turn-text">{line}</strong>
                {paused.then(|| view! { <span class="badge" data-testid="turn-paused">"paused"</span> })}
            }
        })
    };
    view! {
        <Show when=move || shown.get()>
            <Show
                when=move || is_dm.get()
                fallback=move || {
                    view! {
                        <div class="turn-row">
                        <details class="panel turn" data-testid="turn-line">
                            <summary>{text}</summary>
                            <InitiativePanel state />
                        </details>
                        {move || {
                            to_end()
                                .map(|turn| {
                                    view! {
                                        <button
                                            type="button"
                                            class="primary"
                                            data-testid="turn-end"
                                            disabled=move || state.with(|state| state.busy)
                                            on:click=move |_| execute_command_then(
                                                state,
                                                commands::end_turn_command(turn.1),
                                                move || ended.set(Some(turn)),
                                            )
                                        >
                                            "End turn"
                                        </button>
                                    }
                                })
                        }}
                        </div>
                        <For
                            each=move || mine.get()
                            key=|creature| creature.clone()
                            children=move |(id, name)| {
                                let acts = move || {
                                    to_end().is_some_and(|(_, acting)| acting == id)
                                };
                                let waits = Signal::derive(move || !acts());
                                let named = move || {
                                    (mine.with(Vec::len) > 1).then(|| name.clone())
                                };
                                view! {
                                    <div class="own-turn" data-testid="own-turn">
                                        <span class="muted">{named}</span>
                                        <TurnBoxes state id only_reaction=waits />
                                    </div>
                                }
                            }
                        />
                    }
                }
            >
                <div class="panel turn" data-testid="turn-line">
                    {text}
                    <button
                        type="button"
                        data-testid="turn-next"
                        title="Shortcut: N"
                        disabled=move || state.with(|state| state.busy)
                        on:click=move |_| execute_command(
                            state,
                            commands::next_turn_command(
                                state
                                    .with_untracked(|state| {
                                        state.campaign.as_ref()?.initiative.current
                                    }),
                            ),
                        )
                    >
                        {move || {
                            if line.with(|line| line.as_ref().is_some_and(|(round, ..)| *round > 0)) {
                                "Next turn"
                            } else {
                                "Start battle"
                            }
                        }}
                    </button>
                </div>
            </Show>
        </Show>
    }
}

#[component]
fn InitiativePanel(state: RwSignal<AppState>) -> impl IntoView {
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
        </section>
    }
}

#[component]
fn InitiativeRow(state: RwSignal<AppState>, entry: InitiativeEntryViewDto) -> impl IntoView {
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
    let is_own = move || {
        state.with(|state| {
            let live_owner = state.entity(id).map_or(owner, |entity| entity.owner);
            state
                .campaign
                .as_ref()
                .is_some_and(|campaign| campaign.viewer == live_owner)
        })
    };
    let health = move || {
        state.with(|state| {
            let order = &state.campaign.as_ref()?.initiative;
            let mut entries = order.entries.iter();
            entries.find(|entry| entry.entity == id)?.health
        })
    };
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
        match commands::set_initiative_command(id, &value.get(), None) {
            Ok(command) => execute_command(state, command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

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
                    health()
                        .map(|health| {
                            let grave = health >= Health::Bloodied;
                            view! {
                                <span class="badge" class:grave=grave data-testid="initiative-health">
                                    {health.label()}
                                </span>
                            }
                        })
                }}
                {move || {
                    is_current()
                        .then(|| view! { <span class="badge" data-testid="initiative-current">"current"</span> })
                }}
            </div>
            <div class="initiative-actions">
                {move || {
                    if is_own() {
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
            </div>
        </li>
    }
}
