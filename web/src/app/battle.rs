//! The DM's battle tracker.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::{EntityId, EntityKind, LifeState, ResourceKind, Role};
use localtt_protocol::{CommandDto, InitiativeViewDto};
use wasm_bindgen::JsCast;

use super::{
    api::{Sender, Stop, execute_command, execute_command_then, run_task, select_entity},
    create::CreatureForm,
    detail::{ExpandedOnly, expanded},
    groups::BattleNewsList,
    selection::{SelectBox, Selection},
    sheet::AttackPanel,
    state::{AppState, ConcentrationPrompt},
    text::typed_text,
    vitals::{DeathSaveBoxes, HpBar, HpEntry, LifeBadge, StatusChips, TurnBoxes, Vitals, vitals},
};
use crate::{combat, commands, format, trackers};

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
    // Only rows of this list show the mark for half damage.
    let selection = Selection::get();
    Effect::new(move |_| ids.with(|ids| selection.unmark_except(ids)));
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
        let covered = state.with_untracked(|state| state.popover.is_some());
        if active.get_untracked() && !covered {
            let command = commands::next_turn_command(current.get_untracked());
            execute_command(state, command);
        }
    };
    let shortcuts = window_event_listener(leptos::ev::keydown, move |event| {
        if event.ctrl_key() || event.alt_key() || event.meta_key() || event.repeat() {
            return;
        }
        if is_typing(event.target()) {
            return;
        }
        if event.key() == "n" {
            next_turn();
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
            <BattleNewsList state />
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
                        </ExpandedOnly>
                        <ol class="battle-list">
                            <For
                                each=move || ids.get()
                                key=|id| *id
                                children=move |id| view! { <BattleRow state id order /> }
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
pub(super) fn is_typing(target: Option<web_sys::EventTarget>) -> bool {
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
    let answer = move |id: EntityId, total: Option<i32>| {
        state.update(|state| {
            for open in &mut state.concentration {
                if open.entity == id {
                    open.rolled = total;
                }
            }
        });
    };
    let roll = move |prompt: ConcentrationPrompt| match combat::concentration_save_command(
        prompt.entity,
        prompt.dc,
    ) {
        Ok(command) => run_task(state, move |sender| async move {
            let applied = sender.send(&command).await?;
            let rolled = combat::roll_total(&applied.feed, prompt.entity);
            answer(prompt.entity, rolled);
            Ok(())
        }),
        Err(message) => state.update(|state| state.fail(message)),
    };
    let next = Memo::new(move |_| {
        state.with(|state| {
            let mut open = state.concentration.iter();
            open.find(|prompt| {
                let waits = prompt.rolled.is_none() && !prompt.tried;
                let holds = state.is_concentrating(prompt.entity);
                waits && holds && !state.busy && state.rolls_by_itself(prompt.entity)
            })
            .copied()
        })
    });
    Effect::new(move |_| {
        let Some(prompt) = next.get() else {
            return;
        };
        state.update(|state| {
            for open in &mut state.concentration {
                open.tried |= open.entity == prompt.entity;
            }
        });
        untrack(move || roll(prompt));
    });
    move || {
        prompts
            .get()
            .into_iter()
            .map(|(prompt, name)| {
                let id = prompt.entity;
                let typed = RwSignal::new(String::new());
                let enter = move |event: leptos::ev::SubmitEvent| {
                    event.prevent_default();
                    match typed.get_untracked().trim().parse() {
                        Ok(total) => answer(id, Some(total)),
                        Err(_) => state.update(|state| state.fail("type the total of the save")),
                    }
                };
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
                                        <form class="owed-entry" on:submit=enter>
                                            <label class="owed-number">
                                                <span>"Total"</span>
                                                <input
                                                    type="number"
                                                    data-testid="concentration-total"
                                                    prop:value=move || typed.get()
                                                    on:input=move |event| typed.set(event_target_value(&event))
                                                />
                                            </label>
                                            <button type="submit" data-testid="concentration-enter">
                                                "Enter"
                                            </button>
                                        </form>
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
            <TurnBoxes state id only_reaction=false />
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

#[component]
fn BattleRow(
    state: RwSignal<AppState>,
    id: EntityId,
    order: Memo<InitiativeViewDto>,
) -> impl IntoView {
    let selection = Selection::get();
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
    let selected = Memo::new(move |_| selection.holds(id));
    let name = move || {
        vitals
            .with(|vitals| vitals.as_ref().map(|vitals| vitals.name.clone()))
            .or_else(|| entry.with(|entry| entry.as_ref().map(|entry| entry.name.clone())))
    };
    let value = move || entry.with(|entry| entry.as_ref().map(|entry| entry.value));
    let ac =
        move || vitals.with(|vitals| vitals.as_ref().map(|vitals| format!("AC {}", vitals.ac)));
    let down = move || vitals.with(|vitals| vitals.as_ref().is_some_and(Vitals::is_down));
    let expanded = expanded(state);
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
            <ExpandedOnly state>
                <SelectBox id name=Signal::derive(name) testid="initiative-select" />
            </ExpandedOnly>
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
                                        prop:checked=move || selection.is_marked(id)
                                        on:change=move |event| {
                                            selection.mark(id, event_target_checked(&event));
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
                <HpEntry state id testid="initiative-hp" />
            </div>
            <div class="chips">
                <LifeBadge vitals />
                <DeathSaveBoxes state id vitals />
                <StatusChips state id vitals editable=true />
                <Show when=move || !is_current.get()>
                    <TurnBoxes state id only_reaction=true />
                </Show>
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
                .filter(|entity| {
                    entity.kind.is_creature()
                        && !queued.contains(&entity.id)
                        && !state.is_paused(entity.id)
                })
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
    let add = Callback::new(move |rolls: bool| {
        let open = candidates.get_untracked();
        let rows = picked
            .get_untracked()
            .into_iter()
            .filter_map(|(id, raw)| {
                let (_, name, _) = open.iter().find(|(candidate, ..)| *candidate == id)?;
                Some((id, name.clone(), raw))
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            state.update(|state| state.fail("pick who joins the battle"));
            return;
        }
        let hidden = hide.get_untracked();
        let typed = rows
            .into_iter()
            .map(|(id, name, raw)| {
                let rolls = rolls || state.with_untracked(|state| state.rolls_by_itself(id));
                commands::typed_initiative(&raw, rolls, &name).map(|typed| (id, typed))
            })
            .collect::<Result<Vec<_>, _>>();
        match typed {
            Ok(rows) => run_task(state, move |sender| async move {
                for (id, typed) in rows {
                    join_battle(state, &sender, &[id], (typed, hidden)).await?;
                    picked.update(|picked| {
                        picked.remove(&id);
                    });
                }
                Ok(())
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    });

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
                            <form class="command-form" data-testid="initiative-add-form"
                                on:submit=move |event| {
                                    event.prevent_default();
                                    add.run(false);
                                }
                            >
                                <p class="muted">"Type what everyone rolled."</p>
                                <div class="candidates">
                                    <For
                                        each=move || candidates.get()
                                        key=|row| row.clone()
                                        children=move |(id, name, _)| {
                                            view! { <Candidate state id name picked /> }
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
                                    <button
                                        type="button"
                                        data-testid="initiative-roll"
                                        title="Rolls for everybody who is picked and has no number, and adds them"
                                        disabled=move || state.with(|state| state.busy)
                                        on:click=move |_| add.run(true)
                                    >
                                        "Roll the missing"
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
    state: RwSignal<AppState>,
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
                placeholder=move || {
                    state.with(|state| state.rolls_by_itself(id)).then_some("rolls")
                }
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

/// Queues all of `group` at the initiative `typed`, or at one that is rolled once
/// for everybody. Players see neither the roll nor the rows of a `hidden` group.
pub(super) async fn join_battle(
    state: RwSignal<AppState>,
    sender: &Sender,
    group: &[EntityId],
    (typed, hidden): (Option<i32>, bool),
) -> Result<(), Stop> {
    let Some(first) = group.first().copied() else {
        return Ok(());
    };
    let value = match typed {
        Some(value) => value,
        None => {
            let roll = combat::roll_initiative_command(first, hidden);
            let applied = sender.send(&roll).await?;
            let Some(value) = combat::roll_total(&applied.feed, first) else {
                state.update(|state| state.fail("the initiative roll came back empty"));
                return Ok(());
            };
            value
        }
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
