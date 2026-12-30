//! Dice, the clock and the log.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::{
    tally::Tally,
    types::{EntityId, RestKind},
};

use super::{
    api::execute_command_then,
    effects::show_waiting,
    groups::GroupsForm,
    rolling,
    state::AppState,
};
use crate::{
    commands::{self, ClockUnit},
    format,
    party,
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
                    <option value="rounds">"Rounds"</option>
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
        <RestForm state />
        <GroupsForm state />
    }
}

/// Time passes: everyone who rests recovers, everyone who travels gets tired.
#[component]
fn RestForm(state: RwSignal<AppState>) -> impl IntoView {
    let resters = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                party::resters(campaign, &state.entities)
            })
        })
    });
    // Only what the DM ticked by hand; everyone else follows their hit points.
    let picked = RwSignal::new(BTreeMap::<EntityId, bool>::new());
    let resting = Memo::new(move |_| {
        picked.with(|picked| {
            resters
                .get()
                .into_iter()
                .filter(|rester| picked.get(&rester.id).copied().unwrap_or(rester.able))
                .map(|rester| rester.id)
                .collect::<Vec<_>>()
        })
    });
    let rations = RwSignal::new(true);
    let summary = move || {
        let (resting, all) = (resting.with(Vec::len), resters.with(Vec::len));
        if resting == all {
            "Everyone takes part".to_owned()
        } else {
            format!("{resting} of {all} take part")
        }
    };
    let travelled = Signal::derive(move || {
        let resting = resting.get();
        let taking_part = resters.get().into_iter();
        taking_part
            .filter(|rester| resting.contains(&rester.id))
            .map(|rester| rester.travelled)
            .max()
            .unwrap_or_default()
    });
    let travel =
        Callback::new(
            move |(hours, saves): (String, Option<String>)| match commands::travel_command(
                &hours,
                resting.get_untracked(),
                saves.as_deref(),
            ) {
                Ok(command) => execute_command_then(state, command, move || {
                    picked.set(BTreeMap::new());
                    state.update(|state| state.popover = None);
                    show_waiting();
                }),
                Err(message) => state.update(|state| state.fail(message)),
            },
        );
    let rest = Callback::new(move |(kind, hours): (RestKind, String)| {
        let rations = rations.get_untracked();
        match commands::rest_command(kind, &hours, resting.get_untracked(), rations) {
            Ok(command) => execute_command_then(state, command, move || {
                picked.set(BTreeMap::new());
                state.update(|state| state.popover = None);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    });
    view! {
        <section class="rest-form" data-testid="rest-form">
            <h3>"Rest and travel"</h3>
            <RestButton state kind=RestKind::Short hours="1" testid="short-rest" on_rest=rest />
            <RestButton state kind=RestKind::Long hours="8" testid="long-rest" on_rest=rest />
            <label class="check">
                <input
                    type="checkbox"
                    data-testid="rest-rations"
                    prop:checked=move || rations.get()
                    on:change=move |event| rations.set(event_target_checked(&event))
                />
                <span>"A long rest uses up a ration each"</span>
            </label>
            <TravelLine state travelled on_travel=travel />
            <details data-testid="rest-who">
                <summary>{summary}</summary>
                <div class="check-list">
                    <For
                        each=move || resters.get()
                        key=|rester| (rester.id, rester.name.clone())
                        let:rester
                    >
                        <label class="check">
                            <input
                                type="checkbox"
                                data-testid="rester"
                                prop:checked=move || {
                                    resting.with(|resting| resting.contains(&rester.id))
                                }
                                on:change=move |event| {
                                    let rests = event_target_checked(&event);
                                    picked
                                        .update(|picked| {
                                            picked.insert(rester.id, rests);
                                        });
                                }
                            />
                            <span>{rester.name}</span>
                        </label>
                    </For>
                </div>
            </details>
        </section>
    }
}

/// Travel with its hours, and the saves that they ask for unless the DM knows
/// better.
#[component]
fn TravelLine(
    state: RwSignal<AppState>,
    /// The most hours that anyone who takes part has travelled today.
    travelled: Signal<u32>,
    on_travel: Callback<(String, Option<String>)>,
) -> impl IntoView {
    let hours = RwSignal::new("8".to_owned());
    let written = RwSignal::new(None::<String>);
    let saves = move || {
        written.get().unwrap_or_else(|| {
            let hours = hours.with(|hours| commands::travel_hours(hours));
            let forced = hours.map(|hours| Tally::forced_hours(travelled.get(), hours));
            forced.unwrap_or_default().to_string()
        })
    };
    view! {
        <form
            class="rest-line"
            on:submit=move |event| {
                event.prevent_default();
                on_travel.run((hours.get_untracked(), written.get_untracked()));
            }
        >
            <button
                type="submit"
                data-testid="travel-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Travel"
            </button>
            <input
                type="number"
                min="1"
                max="24"
                data-testid="travel-hours"
                aria-label="Travel in hours"
                prop:value=move || hours.get()
                on:input=move |event| {
                    hours.set(event_target_value(&event));
                    written.set(None);
                }
            />
            <span>"hours"</span>
            <span class="muted">"Past 8 a day"</span>
            <input
                type="number"
                min="0"
                data-testid="travel-saves"
                aria-label="Constitution saves against exhaustion"
                prop:value=saves
                on:input=move |event| written.set(Some(event_target_value(&event)))
            />
            <span>"CON saves each"</span>
        </form>
    }
}

/// One kind of rest with the hours it takes.
#[component]
fn RestButton(
    state: RwSignal<AppState>,
    kind: RestKind,
    hours: &'static str,
    testid: &'static str,
    on_rest: Callback<(RestKind, String)>,
) -> impl IntoView {
    let hours = RwSignal::new(hours.to_owned());
    let label = match kind {
        RestKind::Short => "Short rest",
        RestKind::Long => "Long rest",
    };
    view! {
        <form
            class="rest-line"
            on:submit=move |event| {
                event.prevent_default();
                on_rest.run((kind, hours.get_untracked()));
            }
        >
            <button
                type="submit"
                data-testid=format!("{testid}-button")
                disabled=move || state.with(|state| state.busy)
            >
                {label}
            </button>
            <input
                type="number"
                min="1"
                data-testid=format!("{testid}-hours")
                aria-label=format!("{label} in hours")
                prop:value=move || hours.get()
                on:input=move |event| hours.set(event_target_value(&event))
            />
            <span>"hours"</span>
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
