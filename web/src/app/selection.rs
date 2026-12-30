//! Who is selected on the overview, and what can be done to all of them at once.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::EntityId;

use super::{
    api::run_task,
    detail::expanded,
    inventory::ItemFields,
    popover::Popover,
    state::AppState,
};
use crate::{
    combat::{CONDITIONS, HpChange, StatusDraft},
    commands::{self, ItemDraft},
    format,
};

/// The selected creatures of the overview, the same in the battle and the piles.
///
/// The flag marks a creature that saved for half damage.
#[derive(Clone, Copy)]
pub(super) struct Selection(RwSignal<BTreeMap<EntityId, bool>>);

impl Selection {
    /// Makes an empty selection available to everything below the caller.
    pub(super) fn provide(state: RwSignal<AppState>) {
        let selection = Self(RwSignal::new(BTreeMap::new()));
        provide_context(selection);
        let expanded = expanded(state);
        Effect::new(move |_| {
            if !expanded.get() {
                selection.0.set(BTreeMap::new());
            }
        });
        let gone = Memo::new(move |_| {
            selection.0.with(|rows| {
                state.with(|state| {
                    rows.keys()
                        .copied()
                        .filter(|id| state.statblock(*id).is_none())
                        .collect::<Vec<_>>()
                })
            })
        });
        Effect::new(move |_| {
            let gone = gone.get();
            if !gone.is_empty() {
                selection
                    .0
                    .update(|rows| rows.retain(|id, _| !gone.contains(id)));
            }
        });
    }

    /// The selection of the overview.
    pub(super) fn get() -> Self {
        expect_context()
    }

    /// Whether the creature is selected.
    pub(super) fn holds(self, id: EntityId) -> bool {
        self.0.with(|rows| rows.contains_key(&id))
    }

    /// Whether the creature takes half damage.
    pub(super) fn is_marked(self, id: EntityId) -> bool {
        self.0
            .with(|rows| rows.get(&id).copied().unwrap_or_default())
    }

    /// Sets whether a selected creature takes half damage.
    pub(super) fn mark(self, id: EntityId, saved: bool) {
        self.0.update(|rows| {
            if let Some(row) = rows.get_mut(&id) {
                *row = saved;
            }
        });
    }

    /// Clears the mark for half damage of everyone not in `ids`.
    pub(super) fn unmark_except(self, ids: &[EntityId]) {
        let stale = |(id, saved): (&EntityId, &bool)| *saved && !ids.contains(id);
        if self.0.with_untracked(|rows| rows.iter().any(stale)) {
            self.0.update(|rows| {
                for (id, saved) in rows {
                    *saved &= ids.contains(id);
                }
            });
        }
    }

    fn names(self, state: RwSignal<AppState>) -> String {
        self.0.with(|rows| {
            state.with(|state| {
                rows.keys()
                    .filter_map(|id| state.entity(*id).map(format::entity_name))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        })
    }
}

/// Selects one creature.
#[component]
pub(super) fn SelectBox(
    id: EntityId,
    name: Signal<Option<String>>,
    testid: &'static str,
) -> impl IntoView {
    let selection = Selection::get();
    view! {
        <input
            type="checkbox"
            class="select-box"
            data-testid=testid
            aria-label=move || format!("Select {}", name.get().unwrap_or_default())
            prop:checked=move || selection.holds(id)
            on:change=move |event| {
                let checked = event_target_checked(&event);
                selection
                    .0
                    .update(|rows| {
                        if checked {
                            rows.insert(id, false);
                        } else {
                            rows.remove(&id);
                        }
                    });
            }
        />
    }
}

/// What can be done to everyone who is selected.
#[component]
pub(super) fn SelectionBar(state: RwSignal<AppState>) -> impl IntoView {
    let selection = Selection::get();
    let count = Memo::new(move |_| selection.0.with(BTreeMap::len));
    let names = move || selection.names(state);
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
        let rows = selection.0.get_untracked();
        run_task(state, move |sender| async move {
            for (id, saved) in &rows {
                if let Some(command) = change.command(*id, value, *saved) {
                    sender.send(&command).await?;
                }
                // A refusal later in the loop leaves only untouched rows
                // selected, so a retry cannot hit a creature twice.
                selection.0.update(|selected| {
                    selected.remove(id);
                });
            }
            selection
                .0
                .set(rows.into_keys().map(|id| (id, false)).collect());
            amount.set(String::new());
            Ok(())
        });
    };
    let add_status = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let draft = status.get_untracked();
        let commands = selection.0.with_untracked(|rows| {
            rows.keys()
                .map(|id| {
                    let now = state.with_untracked(|state| state.time_of(*id));
                    draft.command(*id, now).map(|command| (*id, command))
                })
                .collect::<Result<Vec<_>, _>>()
        });
        match commands {
            Ok(commands) => run_task(state, move |sender| async move {
                for (id, command) in &commands {
                    sender.send(command).await?;
                    selection.0.update(|selected| {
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
    // Only a narrow screen folds the status fields.
    let status_open = RwSignal::new(false);

    move || {
        any.get().then(|| {
            view! {
                <div class="selection-bar" data-testid="selection-bar">
                    <header class="selected-head">
                        <p class="selected-names" data-testid="selection-names">
                            <strong>{move || format!("{} selected", count.get())}</strong>
                            <span class="muted">{names}</span>
                        </p>
                        <button
                            type="button"
                            data-testid="selection-none"
                            on:click=move |_| selection.0.update(BTreeMap::clear)
                        >
                            "Deselect"
                        </button>
                    </header>
                    <div class="command-bar">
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
                        {hp_button(HpChange::LowerMaximum, "Lower max", "selection-lower")}
                        <button
                            type="button"
                            data-testid="selection-give"
                            on:click=move |_| {
                                state.update(|state| state.popover = Some(Popover::Give));
                            }
                        >
                            "Give item..."
                        </button>
                        <button
                            type="button"
                            class="status-toggle"
                            data-testid="status-toggle"
                            aria-expanded=move || status_open.get().to_string()
                            on:click=move |_| status_open.update(|open| *open = !*open)
                        >
                            "Status..."
                        </button>
                    </div>
                    <form class="command-bar status-form" class:open=move || status_open.get() data-testid="status-form" on:submit=add_status>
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
                            <option value="Disease"></option>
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
                        <label class="amount">
                            <span>"Max HP"</span>
                            <input
                                type="number"
                                name="status_maximum"
                                data-testid="status-maximum"
                                placeholder="-10"
                                prop:value=move || status.get().maximum
                                on:input=move |event| {
                                    status.update(|draft| draft.maximum = event_target_value(&event));
                                }
                            />
                        </label>
                        <label class="amount status-text">
                            <span>"What it does"</span>
                            <input
                                type="text"
                                name="status_text"
                                data-testid="status-text"
                                placeholder="resistance to fire damage"
                                prop:value=move || status.get().text
                                on:input=move |event| {
                                    status.update(|draft| draft.text = event_target_value(&event));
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

/// Gives an item to everyone who is selected.
#[component]
pub(super) fn GiveForm(state: RwSignal<AppState>) -> impl IntoView {
    let selection = Selection::get();
    let draft = RwSignal::new(ItemDraft::default());
    let several = Memo::new(move |_| selection.0.with(|rows| rows.len() > 1));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let rows = selection.0.get_untracked();
        if rows.is_empty() {
            state.update(|state| state.fail("select who gets it first"));
            return;
        }
        let item = draft.get_untracked();
        let commands = rows
            .keys()
            .map(|id| item.give_command(*id).map(|command| (*id, command)))
            .collect::<Result<Vec<_>, _>>();
        match commands {
            Ok(commands) => run_task(state, move |sender| async move {
                for (id, command) in &commands {
                    sender.send(command).await?;
                    // As with damage: a retry must not reach anyone twice.
                    selection.0.update(|selected| {
                        selected.remove(id);
                    });
                }
                selection.0.set(rows);
                draft.set(ItemDraft::default());
                state.update(|state| state.popover = None);
                Ok(())
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="give-form" on:submit=submit>
            <p data-testid="give-names">
                {move || format!("For {}", selection.names(state))}
                {move || several.get().then_some(". Each gets the full quantity.")}
            </p>
            <div class="command-form inventory-add">
                <ItemFields state draft />
            </div>
            <button
                type="submit"
                class="primary"
                data-testid="give-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Give"
            </button>
        </form>
    }
}
