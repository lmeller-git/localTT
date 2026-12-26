//! Dice, the clock and the log.

use leptos::prelude::*;

use super::{api::execute_command_then, rolling, state::AppState};
use crate::{
    commands::{self, ClockUnit},
    format,
};

/// The dice of the quick buttons, by number of sides.
const DICE: [u32; 7] = [4, 6, 8, 10, 12, 20, 100];

/// Rolls any dice, for the open sheet if this person plays it.
#[component]
pub(super) fn DiceForm(state: RwSignal<AppState>) -> impl IntoView {
    let expression = RwSignal::new("1d20".to_owned());
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let roller = Memo::new(move |_| {
        state.with(|state| {
            state
                .sheet_id()
                .and_then(|id| state.entity(id))
                .filter(|entity| entity.writable)
                .map(|entity| (entity.id, format::entity_name(entity)))
        })
    });
    let roll = move |dice: String| {
        let entity = roller.get_untracked().map(|(id, _)| id);
        match commands::roll_command(&dice, entity, state.with_untracked(rolling::audience)) {
            Ok(command) => {
                state.update(|state| state.popover = None);
                rolling::roll(state, dice.trim().to_owned(), command);
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <form
            class="command-form"
            data-testid="roll-form"
            on:submit=move |event| {
                event.prevent_default();
                roll(expression.get_untracked());
            }
        >
            <label>
                <span>"Dice"</span>
                <input
                    type="text"
                    name="expression"
                    data-testid="roll-expression"
                    prop:value=move || expression.get()
                    on:input=move |event| expression.set(event_target_value(&event))
                />
            </label>
            <div class="field-row" data-testid="quick-dice">
                {DICE
                    .into_iter()
                    .map(|sides| {
                        view! {
                            <button
                                type="button"
                                disabled=move || state.with(|state| state.busy)
                                on:click=move |_| roll(format!("1d{sides}"))
                            >
                                {format!("d{sides}")}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
            <p class="muted">
                {move || {
                    roller
                        .get()
                        .map_or_else(
                            || "Not for anyone in particular".to_owned(),
                            |(_, name)| format!("For {name}"),
                        )
                }}
            </p>
            <Show when=move || is_dm.get()>
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="roll-public"
                        prop:checked=move || state.with(|state| state.open_rolls)
                        on:change=move |event| {
                            let open = event_target_checked(&event);
                            state.update(|state| state.open_rolls = open);
                        }
                    />
                    <span>"Show players the result"</span>
                </label>
            </Show>
            <button
                type="submit"
                class="primary"
                data-testid="roll-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Roll"
            </button>
        </form>
    }
}

/// Moves the campaign time.
#[component]
pub(super) fn ClockForm(state: RwSignal<AppState>) -> impl IntoView {
    let amount = RwSignal::new("10".to_owned());
    let unit = RwSignal::new(ClockUnit::Minutes);
    let advance = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match commands::advance_clock_command(&amount.get_untracked(), unit.get_untracked()) {
            Ok(command) => execute_command_then(state, command, move || {
                state.update(|state| state.popover = None);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="clock-form" on:submit=advance>
            <div class="field-row">
                <input
                    type="number"
                    name="clock_amount"
                    data-testid="clock-amount"
                    aria-label="Amount"
                    prop:value=move || amount.get()
                    on:input=move |event| amount.set(event_target_value(&event))
                />
                <select
                    name="clock_unit"
                    data-testid="clock-unit"
                    aria-label="Unit"
                    prop:value=move || unit.get().value()
                    on:change=move |event| {
                        if let Some(picked) = ClockUnit::parse(&event_target_value(&event)) {
                            unit.set(picked);
                        }
                    }
                >
                    <option value="seconds">"Seconds"</option>
                    <option value="minutes">"Minutes"</option>
                    <option value="hours">"Hours"</option>
                    <option value="days">"Days"</option>
                </select>
                <button
                    type="submit"
                    class="primary"
                    data-testid="clock-advance-button"
                    disabled=move || state.with(|state| state.busy)
                >
                    "Advance"
                </button>
            </div>
        </form>
    }
}

#[component]
pub(super) fn FeedPanel(state: RwSignal<AppState>) -> impl IntoView {
    let lines = Memo::new(move |_| {
        state.with(|state| {
            let roster = state
                .campaign
                .as_ref()
                .map_or(&[][..], |campaign| campaign.roster.as_slice());
            state
                .feed
                .iter()
                .rev()
                .map(|entry| {
                    let subject = entry
                        .entity
                        .and_then(|id| state.entity(id))
                        .map(format::entity_name);
                    (
                        entry.id,
                        format::feed_line(entry, roster, subject.as_deref()),
                    )
                })
                .collect::<Vec<_>>()
        })
    });
    let trimmed = Memo::new(move |_| state.with(|state| state.feed_trimmed_before));
    view! {
        <section class="panel feed" data-testid="feed-panel">
            <header class="screen-head">
                <h2>"Log"</h2>
            </header>
            {move || {
                trimmed.get()
                    .map(|id| view! { <p class="muted">{format!("Earlier entries were trimmed before #{}.", id.get())}</p> }.into_any())
                    .unwrap_or_else(|| view! { <div></div> }.into_any())
            }}
            <For
                each=move || lines.get()
                key=|line| line.clone()
                children=move |(id, line)| {
                    view! { <p class="feed-line" data-feed-id=id.get().to_string()>{line}</p> }
                }
            />
        </section>
    }
}
