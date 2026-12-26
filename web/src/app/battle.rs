//! The DM's battle tracker.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::{EntityId, EntityKind, LifeState, ResourceKind, Role};
use localtt_protocol::{CommandDto, InitiativeViewDto};
use wasm_bindgen::JsCast;

use super::{
    api::{
        Sender,
        Stop,
        close_entity,
        execute_command,
        execute_command_then,
        run_task,
        select_entity,
    },
    create::CreatureForm,
    detail::{ExpandedOnly, expanded},
    sheet::AttackPanel,
    state::{AppState, ConcentrationPrompt},
    text::typed_text,
    vitals::{DeathSaveBoxes, HpBar, LifeBadge, StatusChips, Vitals, vitals},
};
use crate::{
    combat::{self, CONDITIONS, HpChange, StatusDraft},
    commands,
    format,
    trackers,
};

/// The selected rows; the flag marks a creature that saved for half damage.
type Selection = RwSignal<BTreeMap<EntityId, bool>>;

#[component]
pub(super) fn BattlePanel(state: RwSignal<AppState>) -> impl IntoView {
    let order = Memo::new(move |_| {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map(|campaign| campaign.initiative.clone())
                .unwrap_or_default()
        })
    });
    let ids = Memo::new(move |_| {
        order.with(|order| {
            order
                .entries
                .iter()
                .map(|entry| entry.entity)
                .collect::<Vec<_>>()
        })
    });
    let active = Memo::new(move |_| ids.with(|ids| !ids.is_empty()));
    let current = Memo::new(move |_| order.with(|order| order.current));
    let selection: Selection = RwSignal::new(BTreeMap::new());
    Effect::new(move |_| {
        let ids = ids.get();
        if selection.with_untracked(|rows| rows.keys().any(|id| !ids.contains(id))) {
            selection.update(|rows| rows.retain(|id, _| ids.contains(id)));
        }
    });
    let expanded = expanded(state);
    Effect::new(move |_| {
        if !expanded.get() {
            selection.set(BTreeMap::new());
        }
    });
    let round = move || {
        let round = order.with(|order| order.round);
        if round == 0 {
            "Not started".to_owned()
        } else {
            format!("Round {round}")
        }
    };
    let next_label = move || {
        if current.get().is_some() {
            "Next turn"
        } else {
            "Start battle"
        }
    };
    let next_turn = move || {
        if active.get_untracked() {
            execute_command(state, commands::advance_initiative_command());
        }
    };
    let shortcuts = window_event_listener(leptos::ev::keydown, move |event| {
        if event.ctrl_key() || event.alt_key() || event.meta_key() || event.repeat() {
            return;
        }
        if is_typing(event.target()) {
            return;
        }
        match event.key().as_str() {
            "n" => next_turn(),
            "Escape" => close_entity(state),
            _ => {}
        }
    });
    on_cleanup(move || shortcuts.remove());
    let has_players = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().is_some_and(|campaign| {
                campaign.roster.iter().any(|seat| seat.role == Role::Player)
            })
        })
    });

    view! {
        <section class="panel battle" class:active=active data-testid="initiative-panel">
            <header class="battle-head">
                <div>
                    <h2>"Battle"</h2>
                    <span class="muted" data-testid="initiative-round">{round}</span>
                </div>
                {move || {
                    active
                        .get()
                        .then(|| {
                            view! {
                                <div class="actions">
                                    <button
                                        type="button"
                                        class="primary"
                                        data-testid="initiative-advance"
                                        title="Shortcut: N"
                                        disabled=move || state.with(|state| state.busy)
                                        on:click=move |_| next_turn()
                                    >
                                        {next_label}
                                    </button>
                                    <button
                                        type="button"
                                        data-testid="initiative-clear"
                                        disabled=move || state.with(|state| state.busy)
                                        on:click=move |_| execute_command(
                                            state,
                                            commands::clear_initiative_command(),
                                        )
                                    >
                                        "End battle"
                                    </button>
                                </div>
                            }
                        })
                }}
            </header>
            {move || {
                if active.get() {
                    view! {
                        {move || {
                            has_players
                                .get()
                                .then(|| {
                                    view! {
                                        <p class="muted" data-testid="initiative-visible">
                                            {move || {
                                                if order.with(|order| order.entries.iter().any(|entry| entry.hidden)) {
                                                    "Players see this order without the hidden rows."
                                                } else {
                                                    "Players can read every name in this order."
                                                }
                                            }}
                                        </p>
                                    }
                                })
                        }}
                        <ExpandedOnly state>
                            <ConcentrationPrompts state />
                            {move || current.get().map(|id| view! { <TurnCard state id /> })}
                            <SelectionBar state selection />
                        </ExpandedOnly>
                        <ol class="battle-list">
                            <For
                                each=move || ids.get()
                                key=|id| *id
                                children=move |id| view! { <BattleRow state id order selection /> }
                            />
                        </ol>
                    }
                        .into_any()
                } else {
                    view! {
                        <p class="muted" data-testid="initiative-empty">
                            "No battle is running. Pick who fights to start one."
                        </p>
                    }
                        .into_any()
                }
            }}
            <BattleSetup state order />
        </section>
    }
}

/// Whether a key press belongs to a form control.
fn is_typing(target: Option<web_sys::EventTarget>) -> bool {
    target
        .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|element| {
            matches!(
                element.tag_name().to_ascii_uppercase().as_str(),
                "INPUT" | "TEXTAREA" | "SELECT"
            )
        })
}

/// Saves to settle after damage to concentrating creatures.
#[component]
fn ConcentrationPrompts(state: RwSignal<AppState>) -> impl IntoView {
    let prompts = Memo::new(move |_| {
        state.with(|state| {
            state
                .concentration
                .iter()
                .filter(|prompt| state.is_concentrating(prompt.entity))
                .map(|prompt| {
                    let name = state
                        .entity(prompt.entity)
                        .map(format::entity_name)
                        .unwrap_or_default();
                    (*prompt, name)
                })
                .collect::<Vec<_>>()
        })
    });
    let dismiss = move |id: EntityId| {
        state.update(|state| state.concentration.retain(|prompt| prompt.entity != id));
    };
    let roll = move |prompt: ConcentrationPrompt| match combat::concentration_save_command(
        prompt.entity,
        prompt.dc,
    ) {
        Ok(command) => run_task(state, move |sender| async move {
            let applied = sender.send(&command).await?;
            let rolled = combat::roll_total(&applied.feed, prompt.entity);
            state.update(|state| {
                for open in &mut state.concentration {
                    if open.entity == prompt.entity {
                        open.rolled = rolled;
                    }
                }
            });
            Ok(())
        }),
        Err(message) => state.update(|state| state.fail(message)),
    };
    move || {
        prompts
            .get()
            .into_iter()
            .map(|(prompt, name)| {
                let id = prompt.entity;
                let text = match prompt.rolled {
                    Some(total) if total >= prompt.dc => {
                        format!(
                            "{name} rolled {total} against DC {} and holds on.",
                            prompt.dc
                        )
                    }
                    Some(total) => {
                        format!(
                            "{name} rolled {total} against DC {} and loses it.",
                            prompt.dc
                        )
                    }
                    None => format!(
                        "{name} was hit while concentrating: Constitution save, DC {}.",
                        prompt.dc
                    ),
                };
                view! {
                    <div class="note-box prompt" role="status" data-testid="concentration-prompt">
                        <p>{text}</p>
                        <div class="actions">
                            {prompt.rolled.is_none()
                                .then(|| {
                                    view! {
                                        <button
                                            type="button"
                                            data-testid="concentration-roll"
                                            disabled=move || state.with(|state| state.busy)
                                            on:click=move |_| roll(prompt)
                                        >
                                            "Roll save"
                                        </button>
                                    }
                                })}
                            <button
                                type="button"
                                data-testid="concentration-keep"
                                on:click=move |_| dismiss(id)
                            >
                                "Keeps it"
                            </button>
                            <button
                                type="button"
                                data-testid="concentration-end"
                                disabled=move || state.with(|state| state.busy)
                                on:click=move |_| execute_command_then(
                                    state,
                                    CommandDto::EndConcentration {
                                        entity: id,
                                        expected_rev: None,
                                    },
                                    move || dismiss(id),
                                )
                            >
                                "Loses it"
                            </button>
                        </div>
                    </div>
                }
            })
            .collect_view()
    }
}

/// What the creature whose turn it is can do.
#[component]
fn TurnCard(state: RwSignal<AppState>, id: EntityId) -> impl IntoView {
    let vitals = vitals(state, id);
    let name = move || vitals.with(|vitals| vitals.as_ref().map(|vitals| vitals.name.clone()));
    let attacks = Memo::new(move |_| {
        state.with(|state| {
            state
                .sheets
                .get(&id)
                .map(|sheet| sheet.sheet.attacks.clone())
                .unwrap_or_default()
        })
    });
    let manual_attacks = Memo::new(move |_| {
        state.with(|state| {
            state
                .statblock(id)
                .and_then(|stats| stats.attacks.clone())
                .unwrap_or_default()
        })
    });
    let has_attacks =
        Memo::new(move |_| !attacks.with(Vec::is_empty) || !manual_attacks.with(Vec::is_empty));
    let inventory = Memo::new(move |_| {
        state.with(|state| {
            state
                .statblock(id)
                .and_then(|stats| stats.inventory.clone())
                .unwrap_or_default()
        })
    });
    let spells = Memo::new(move |_| {
        state.with(|state| {
            let blocks = state.statblock(id)?.spellcasting.as_ref()?;
            let names = blocks
                .iter()
                .flat_map(|block| &block.spells)
                .filter(|spell| spell.prepared || spell.level == Some(0))
                .map(|spell| spell.name.clone())
                .collect::<Vec<_>>();
            if names.is_empty() {
                return None;
            }
            let sheet = state.sheets.get(&id);
            let dc = sheet.map_or_else(
                || "-".to_owned(),
                |sheet| format::stat_value(sheet, "spell.dc"),
            );
            let attack = sheet.map_or_else(
                || "-".to_owned(),
                |sheet| format::stat_bonus(sheet, "attack.spell"),
            );
            Some((format!("DC {dc}, attack {attack}"), names.join(", ")))
        })
    });
    let resources = Memo::new(move |_| {
        state.with(|state| {
            let sheet = state.sheets.get(&id);
            state
                .statblock(id)
                .and_then(|stats| stats.resources.as_ref())
                .into_iter()
                .flatten()
                .filter(|resource| !matches!(resource.kind, ResourceKind::HitDie { .. }))
                .map(|resource| {
                    let max = trackers::resource_max(resource, sheet)
                        .map_or_else(|| "?".to_owned(), |max| max.to_string());
                    (
                        resource.id,
                        resource.name.clone(),
                        format!("{}/{max}", resource.current),
                    )
                })
                .collect::<Vec<_>>()
        })
    });
    let text = Memo::new(move |_| {
        state.with(|state| {
            state
                .statblock(id)
                .and_then(|stats| stats.notes.clone())
                .filter(|notes| !notes.trim().is_empty())
        })
    });
    let numbers =
        move || vitals.with(|vitals| vitals.as_ref().map(|vitals| format!("AC {}", vitals.ac)));

    view! {
        <article class="stat-block turn-card" data-testid="turn-card" data-entity-id=id.to_string()>
            <header class="turn-head">
                <h3>{name}</h3>
                <span class="numbers">{numbers}</span>
                <HpBar vitals />
                <button type="button" data-testid="turn-open" on:click=move |_| select_entity(state, id)>
                    "Open sheet"
                </button>
            </header>
            <div class="chips">
                <LifeBadge vitals />
                <DeathSaveBoxes state id vitals />
                <StatusChips state id vitals editable=true />
            </div>
            {move || {
                has_attacks
                    .get()
                    .then(|| {
                        view! { <AttackPanel state entity_id=id writable=false rollable=true attacks manual=manual_attacks inventory /> }
                    })
            }}
            {move || {
                spells
                    .get()
                    .map(|(numbers, names)| {
                        view! {
                            <p class="turn-line">
                                <strong>"Spells "</strong>
                                <small>{numbers}</small>
                                <span class="written">{names}</span>
                            </p>
                        }
                    })
            }}
            {move || {
                resources
                    .get()
                    .into_iter()
                    .map(|(resource, name, count)| {
                        view! {
                            <p class="turn-line">
                                <span class="written">{name}</span>
                                <strong>{count}</strong>
                                <button
                                    type="button"
                                    class="small"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=move |_| execute_command(
                                        state,
                                        CommandDto::SpendResource {
                                            entity: id,
                                            resource,
                                            amount: 1,
                                            expected_rev: None,
                                        },
                                    )
                                >
                                    "Spend 1"
                                </button>
                            </p>
                        }
                    })
                    .collect_view()
            }}
            {move || {
                text.get()
                    .map(|text| {
                        view! {
                            <details class="turn-text">
                                <summary>"Reference text"</summary>
                                <div class="content-text">{typed_text(state, &text)}</div>
                            </details>
                        }
                    })
            }}
        </article>
    }
}

/// Changes that apply to every selected row.
#[component]
fn SelectionBar(state: RwSignal<AppState>, selection: Selection) -> impl IntoView {
    let count = Memo::new(move |_| selection.with(BTreeMap::len));
    let amount = RwSignal::new(String::new());
    let status = RwSignal::new(StatusDraft::default());
    let change = move |change: HpChange| {
        let value = match commands::parse_amount(&amount.get_untracked()) {
            Ok(value) => value,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        let rows = selection.get_untracked();
        run_task(state, move |sender| async move {
            for (id, saved) in &rows {
                sender.send(&change.command(*id, value, *saved)).await?;
                // A refusal later in the loop leaves only untouched rows
                // selected, so a retry cannot hit a creature twice.
                selection.update(|selected| {
                    selected.remove(id);
                });
            }
            selection.set(rows.into_keys().map(|id| (id, false)).collect());
            amount.set(String::new());
            Ok(())
        });
    };
    let add_status = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let now = state.with_untracked(AppState::now);
        let draft = status.get_untracked();
        let commands = selection.with_untracked(|rows| {
            rows.keys()
                .map(|id| draft.command(*id, now).map(|command| (*id, command)))
                .collect::<Result<Vec<_>, _>>()
        });
        match commands {
            Ok(commands) => run_task(state, move |sender| async move {
                for (id, command) in &commands {
                    sender.send(command).await?;
                    selection.update(|selected| {
                        selected.remove(id);
                    });
                }
                status.set(StatusDraft::default());
                Ok(())
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let hp_button = move |kind: HpChange, label: &'static str, testid: &'static str| {
        view! {
            <button
                type="button"
                data-testid=testid
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| change(kind)
            >
                {label}
            </button>
        }
    };
    let any = Memo::new(move |_| count.get() > 0);

    move || {
        any.get().then(|| {
            view! {
                <div class="selection-bar" data-testid="selection-bar">
                    <div class="command-bar">
                        <strong>{move || format!("{} selected", count.get())}</strong>
                        <label class="amount">
                            <span>"Amount"</span>
                            <input
                                type="number"
                                min="0"
                                name="selection_amount"
                                data-testid="selection-amount"
                                prop:value=move || amount.get()
                                on:input=move |event| amount.set(event_target_value(&event))
                            />
                        </label>
                        {hp_button(HpChange::Damage, "Damage", "selection-damage")}
                        {hp_button(HpChange::Heal, "Heal", "selection-heal")}
                        {hp_button(HpChange::Temp, "Temp HP", "selection-temp")}
                        <button
                            type="button"
                            data-testid="selection-none"
                            on:click=move |_| selection.update(BTreeMap::clear)
                        >
                            "Deselect"
                        </button>
                    </div>
                    <form class="command-bar" data-testid="status-form" on:submit=add_status>
                        <label class="amount status-name">
                            <span>"Status"</span>
                            <input
                                type="text"
                                list="conditions"
                                name="status_name"
                                data-testid="status-name"
                                prop:value=move || status.get().name
                                on:input=move |event| {
                                    status.update(|draft| draft.name = event_target_value(&event));
                                }
                            />
                        </label>
                        <datalist id="conditions">
                            {CONDITIONS.map(|name| view! { <option value=name></option> }).collect_view()}
                        </datalist>
                        <label class="amount">
                            <span>"Rounds"</span>
                            <input
                                type="number"
                                min="1"
                                name="status_rounds"
                                data-testid="status-rounds"
                                placeholder="open"
                                prop:value=move || status.get().rounds
                                on:input=move |event| {
                                    status.update(|draft| draft.rounds = event_target_value(&event));
                                }
                            />
                        </label>
                        <label class="check">
                            <input
                                type="checkbox"
                                data-testid="status-concentration"
                                prop:checked=move || status.get().concentration
                                on:change=move |event| {
                                    status
                                        .update(|draft| draft.concentration = event_target_checked(&event));
                                }
                            />
                            <span>"Concentration"</span>
                        </label>
                        <button
                            type="submit"
                            data-testid="status-add"
                            disabled=move || state.with(|state| state.busy)
                        >
                            "Add status"
                        </button>
                    </form>
                </div>
            }
        })
    }
}

#[component]
fn BattleRow(
    state: RwSignal<AppState>,
    id: EntityId,
    order: Memo<InitiativeViewDto>,
    selection: Selection,
) -> impl IntoView {
    let vitals = vitals(state, id);
    let entry = Memo::new(move |_| {
        order.with(|order| {
            order
                .entries
                .iter()
                .find(|entry| entry.entity == id)
                .cloned()
        })
    });
    let is_current = Memo::new(move |_| order.with(|order| order.current == Some(id)));
    let hidden =
        Memo::new(move |_| entry.with(|entry| entry.as_ref().is_some_and(|entry| entry.hidden)));
    let toggle_hidden = move |_| {
        if let Some(entry) = entry.get_untracked() {
            execute_command(
                state,
                CommandDto::SetInitiative {
                    entity: id,
                    value: entry.value,
                    hidden: Some(!entry.hidden),
                },
            );
        }
    };
    let selected = Memo::new(move |_| selection.with(|rows| rows.contains_key(&id)));
    let name = move || {
        vitals
            .with(|vitals| vitals.as_ref().map(|vitals| vitals.name.clone()))
            .or_else(|| entry.with(|entry| entry.as_ref().map(|entry| entry.name.clone())))
    };
    let label = move || format!("Select {}", name().unwrap_or_default());
    let value = move || entry.with(|entry| entry.as_ref().map(|entry| entry.value));
    let ac =
        move || vitals.with(|vitals| vitals.as_ref().map(|vitals| format!("AC {}", vitals.ac)));
    let down = move || vitals.with(|vitals| vitals.as_ref().is_some_and(Vitals::is_down));
    let expanded = expanded(state);
    let hp_entry = RwSignal::new(String::new());
    let change_hp = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match combat::hp_entry_command(id, &hp_entry.get_untracked()) {
            Ok(command) => {
                execute_command_then(state, command, move || hp_entry.set(String::new()));
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let new_value = RwSignal::new(String::new());
    let change_value = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match commands::set_initiative_command(id, &new_value.get_untracked(), None) {
            Ok(command) => {
                execute_command_then(state, command, move || new_value.set(String::new()));
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <li
            class="initiative-row battle-row"
            class:simple=move || !expanded.get()
            class:current=is_current
            class:selected=selected
            class:down=down
            data-testid="initiative-row"
            data-entity-id=id.to_string()
        >
            <ExpandedOnly state><input
                type="checkbox"
                class="battle-select"
                data-testid="initiative-select"
                aria-label=label
                prop:checked=move || selected.get()
                on:change=move |event| {
                    let checked = event_target_checked(&event);
                    selection
                        .update(|rows| {
                            if checked {
                                rows.insert(id, false);
                            } else {
                                rows.remove(&id);
                            }
                        });
                }
            /></ExpandedOnly>
            <strong class="initiative-value">{value}</strong>
            <div class="battle-who">
                <button
                    type="button"
                    class="battle-name"
                    data-testid="initiative-open"
                    on:click=move |_| select_entity(state, id)
                >
                    {name}
                </button>
                <span class="numbers">{ac}</span>
                {move || {
                    is_current
                        .get()
                        .then(|| view! { <span class="badge" data-testid="initiative-current">"current"</span> })
                }}
                {move || {
                    hidden
                        .get()
                        .then(|| view! { <span class="badge" data-testid="initiative-hidden">"hidden"</span> })
                }}
                {move || {
                    selected
                        .get()
                        .then(|| {
                            view! {
                                <label class="check">
                                    <input
                                        type="checkbox"
                                        data-testid="initiative-saved"
                                        prop:checked=move || {
                                            selection.with(|rows| rows.get(&id).copied().unwrap_or(false))
                                        }
                                        on:change=move |event| {
                                            let saved = event_target_checked(&event);
                                            selection
                                                .update(|rows| {
                                                    if let Some(row) = rows.get_mut(&id) {
                                                        *row = saved;
                                                    }
                                                });
                                        }
                                    />
                                    <span>"half damage"</span>
                                </label>
                            }
                        })
                }}
            </div>
            <div class="battle-hp">
                <HpBar vitals />
                <form on:submit=change_hp>
                    <input
                        type="text"
                        inputmode="numeric"
                        data-testid="initiative-hp"
                        aria-label="Damage, or healing with a plus"
                        title="8 deals damage, +5 heals"
                        placeholder="8 / +5"
                        prop:value=move || hp_entry.get()
                        on:input=move |event| hp_entry.set(event_target_value(&event))
                    />
                </form>
            </div>
            <div class="chips">
                <LifeBadge vitals />
                <DeathSaveBoxes state id vitals />
                <StatusChips state id vitals editable=true />
            </div>
            <details class="battle-more" data-testid="initiative-more">
                <summary>"More"</summary>
                <div class="actions">
                    <form class="initiative-set" on:submit=change_value>
                        <input
                            type="number"
                            data-testid="initiative-value-input"
                            aria-label="New initiative value"
                            placeholder="Initiative"
                            prop:value=move || new_value.get()
                            on:input=move |event| new_value.set(event_target_value(&event))
                        />
                        <button
                            type="submit"
                            data-testid="initiative-set"
                            disabled=move || state.with(|state| state.busy)
                        >
                            "Set"
                        </button>
                    </form>
                    <button
                        type="button"
                        data-testid="initiative-turn"
                        disabled=move || state.with(|state| state.busy) || is_current.get()
                        on:click=move |_| execute_command(state, commands::set_initiative_turn_command(id))
                    >
                        "Set turn"
                    </button>
                    <button
                        type="button"
                        data-testid="initiative-hide"
                        disabled=move || state.with(|state| state.busy)
                        on:click=toggle_hidden
                    >
                        {move || if hidden.get() { "Show to players" } else { "Hide from players" }}
                    </button>
                    <button
                        type="button"
                        data-testid="initiative-remove"
                        disabled=move || state.with(|state| state.busy)
                        on:click=move |_| execute_command(state, commands::remove_initiative_command(id))
                    >
                        "Remove"
                    </button>
                </div>
            </details>
        </li>
    }
}

/// Picks who joins the battle, from the campaign or as new creatures.
#[component]
fn BattleSetup(state: RwSignal<AppState>, order: Memo<InitiativeViewDto>) -> impl IntoView {
    // A picked creature maps to its typed initiative; empty means "roll it".
    let picked = RwSignal::new(BTreeMap::<EntityId, String>::new());
    // It stays on after adding: a row left hidden can be shown, a name the
    // players have read cannot be taken back.
    let hide = RwSignal::new(false);
    let candidates = Memo::new(move |_| {
        let queued = order.with(|order| {
            order
                .entries
                .iter()
                .map(|entry| entry.entity)
                .collect::<Vec<_>>()
        });
        state.with(|state| {
            let mut rows = state
                .entities
                .iter()
                .filter(|entity| !queued.contains(&entity.id))
                .filter_map(|entity| {
                    let stats = state.statblock(entity.id)?;
                    let party = entity.kind == EntityKind::Pc;
                    let dead = stats.hp.is_some_and(|hp| {
                        let saves = stats.death_saves.unwrap_or_default();
                        LifeState::of(entity.kind, hp, saves) == LifeState::Dead
                    });
                    (!dead).then(|| (entity.id, format::entity_name(entity), party))
                })
                .collect::<Vec<_>>();
            rows.sort_by_key(|(_, _, party)| !*party);
            rows
        })
    });
    let some = Memo::new(move |_| candidates.with(|rows| !rows.is_empty()));
    let pick_party = move |_| {
        let party = candidates.get_untracked();
        picked.update(|picked| {
            for (id, _, _) in party.into_iter().filter(|(_, _, party)| *party) {
                picked.entry(id).or_default();
            }
        });
    };
    let add = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let open = candidates.get_untracked();
        let rows = picked
            .get_untracked()
            .into_iter()
            .filter(|(id, _)| open.iter().any(|(candidate, ..)| candidate == id))
            .collect::<Vec<_>>();
        if rows.is_empty() {
            state.update(|state| state.fail("pick who joins the battle"));
            return;
        }
        let hidden = hide.get_untracked();
        let typed = rows
            .into_iter()
            .map(|(id, raw)| {
                if raw.trim().is_empty() {
                    Ok((id, None))
                } else {
                    commands::set_initiative_command(id, &raw, Some(hidden))
                        .map(|command| (id, Some(command)))
                }
            })
            .collect::<Result<Vec<_>, _>>();
        match typed {
            Ok(rows) => run_task(state, move |sender| async move {
                for (id, typed) in rows {
                    match typed {
                        Some(command) => {
                            sender.send(&command).await?;
                        }
                        None => join_battle(state, &sender, &[id], hidden).await?,
                    }
                    picked.update(|picked| {
                        picked.remove(&id);
                    });
                }
                Ok(())
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <details class="battle-setup" data-testid="battle-setup">
            <summary>"Add combatants"</summary>
            <label class="check">
                <input
                    type="checkbox"
                    data-testid="battle-hide"
                    prop:checked=move || hide.get()
                    on:change=move |event| hide.set(event_target_checked(&event))
                />
                <span>"Hide from players until I show them"</span>
            </label>
            {move || {
                some.get()
                    .then(|| {
                        view! {
                            <form class="command-form" data-testid="initiative-add-form" on:submit=add>
                                <p class="muted">"Leave a number empty to roll it."</p>
                                <div class="candidates">
                                    <For
                                        each=move || candidates.get()
                                        key=|row| row.clone()
                                        children=move |(id, name, _)| {
                                            view! { <Candidate id name picked /> }
                                        }
                                    />
                                </div>
                                <div class="actions">
                                    <button
                                        type="submit"
                                        class="primary"
                                        data-testid="initiative-add"
                                        disabled=move || state.with(|state| state.busy)
                                    >
                                        "Add to battle"
                                    </button>
                                    <button type="button" data-testid="initiative-party" on:click=pick_party>
                                        "Pick the party"
                                    </button>
                                </div>
                            </form>
                        }
                    })
            }}
            <h3>"New creatures"</h3>
            <CreatureForm state joins=hide />
        </details>
    }
}

#[component]
fn Candidate(
    id: EntityId,
    name: String,
    picked: RwSignal<BTreeMap<EntityId, String>>,
) -> impl IntoView {
    let label = format!("Initiative of {name}");
    view! {
        <div class="candidate" data-testid="initiative-candidate" data-entity-id=id.to_string()>
            <label class="check">
                <input
                    type="checkbox"
                    data-testid="initiative-pick"
                    prop:checked=move || picked.with(|picked| picked.contains_key(&id))
                    on:change=move |event| {
                        let checked = event_target_checked(&event);
                        picked
                            .update(|picked| {
                                if checked {
                                    picked.entry(id).or_default();
                                } else {
                                    picked.remove(&id);
                                }
                            });
                    }
                />
                <span>{name}</span>
            </label>
            <input
                type="number"
                data-testid="initiative-add-value"
                aria-label=label
                placeholder="roll"
                prop:value=move || picked.with(|picked| picked.get(&id).cloned().unwrap_or_default())
                on:input=move |event| {
                    picked
                        .update(|picked| {
                            picked.insert(id, event_target_value(&event));
                        });
                }
            />
        </div>
    }
}

/// Rolls once for `group` and queues all of it at that place. Players see
/// neither the roll nor the rows of a `hidden` group.
pub(super) async fn join_battle(
    state: RwSignal<AppState>,
    sender: &Sender,
    group: &[EntityId],
    hidden: bool,
) -> Result<(), Stop> {
    let Some(first) = group.first().copied() else {
        return Ok(());
    };
    let roll = combat::roll_initiative_command(first, hidden);
    let applied = sender.send(&roll).await?;
    let Some(value) = combat::roll_total(&applied.feed, first) else {
        state.update(|state| state.fail("the initiative roll came back empty"));
        return Ok(());
    };
    for entity in group {
        sender
            .send(&CommandDto::SetInitiative {
                entity: *entity,
                value,
                hidden: Some(hidden),
            })
            .await?;
    }
    Ok(())
}
