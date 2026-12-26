//! Dice, clock, feed and reference panels.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{execute_command, open_content, search_content},
    detail::ExpandedOnly,
    rolling,
    state::AppState,
    text::formatted_text,
};
use crate::{
    commands::{self, ClockUnit},
    format,
    markup::TextSource,
};

#[component]
pub(super) fn CommandPanel(state: RwSignal<AppState>) -> impl IntoView {
    let expression = RwSignal::new("1d20".to_owned());
    let clock_amount = RwSignal::new("10".to_owned());
    let clock_unit = RwSignal::new(ClockUnit::Minutes);
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let roll = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match commands::roll_command(
            &expression.get(),
            state.with(|state| state.selected),
            state.with(rolling::audience),
        ) {
            Ok(command) => rolling::roll(state, expression.get().trim().to_owned(), command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let advance_clock = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match commands::advance_clock_command(&clock_amount.get(), clock_unit.get()) {
            Ok(command) => execute_command(state, command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let target = move || {
        state.with(|state| {
            state
                .selected_view()
                .map_or_else(|| "free roll".to_owned(), format::entity_name)
        })
    };

    view! {
           <section class="commands" data-testid="command-panel">
               <h2>"Table"</h2>
               <form class="command-form" data-testid="roll-form" on:submit=roll>
                   <label>
                       <span>"Roll"</span>
                       <input
                           type="text"
                           name="expression"
                           data-testid="roll-expression"
                           prop:value=move || expression.get()
                           on:input=move |event| expression.set(event_target_value(&event))
                       />
                   </label>
                   <p class="muted">{move || format!("for {}", target())}</p>
                   {move || {
                       is_dm
                           .get()
                           .then(|| {
                               view! {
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
                               }
                           })
                   }}
                   <button type="submit" data-testid="roll-button" disabled=move || state.with(|state| state.busy)>
                       "Roll dice"
                   </button>
               </form>
               <ExpandedOnly state>
               <form class="command-form" data-testid="clock-form" on:submit=advance_clock>
                   <span class="label">"Advance clock"</span>
                   <div class="field-row">
                       <input
                           type="number"
                           name="clock_amount"
                           data-testid="clock-amount"
                           prop:value=move || clock_amount.get()
                           on:input=move |event| clock_amount.set(event_target_value(&event))
                       />
                       <select
                           name="clock_unit"
                           data-testid="clock-unit"
                           prop:value=move || clock_unit.get().value()
                           on:change=move |event| {
                               if let Some(unit) = ClockUnit::parse(&event_target_value(&event)) {
                                   clock_unit.set(unit);
                               }
                           }
                       >
                           <option value="seconds">"Seconds"</option>
                           <option value="minutes">"Minutes"</option>
                           <option value="hours">"Hours"</option>
                           <option value="days">"Days"</option>
                       </select>
                       <button type="submit" data-testid="clock-advance-button" disabled=move || state.with(|state| state.busy)>
                           "Advance"
                       </button>
                   </div>
               </form>
               </ExpandedOnly>
           </section>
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
        <section class="feed" data-testid="feed-panel">
            <h2>"Feed"</h2>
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

#[component]
pub(super) fn ReferencePanel(state: RwSignal<AppState>) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let search = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let text = query.get();
        if let Some(token) = state.with(|state| state.token.clone()) {
            spawn_local(search_content(state, token, text));
        }
    };
    let results = move || state.with(|state| state.search_results.clone());
    let content = Memo::new(move |_| state.with(|state| state.content.clone()));
    let sources = move || state.with(|state| state.sources.clone());

    view! {
        <section class="reference" data-testid="reference-panel">
            <h2>"Reference"</h2>
            <form class="search" data-testid="reference-search-form" on:submit=search>
                <input
                    type="search"
                    name="query"
                    data-testid="reference-search"
                    placeholder="Search the rules"
                    prop:value=move || query.get()
                    on:input=move |event| query.set(event_target_value(&event))
                />
                <button type="submit" data-testid="reference-search-button">"Go"</button>
            </form>
            <For
                each=results
                key=|hit| hit.id.clone()
                children=move |hit| {
                    let id = hit.id.clone();
                    let name = format::hit_label(&hit.name, &hit.id);
                    view! {
                        <button
                            type="button"
                            class="hit"
                            data-testid="reference-hit"
                            on:click=move |_| open_content(state, id.clone())
                        >
                            {name}
                        </button>
                    }
                }
            />
            {move || {
                content.get()
                    .map(|entry| {
                        let title = entry.name.clone();
                        let kind = format!("{:?}", entry.kind).to_lowercase();
                        let description = formatted_text(
                            state,
                            &entry.description,
                            &TextSource::of_entry(&entry),
                        );
                        let source = entry.provenance.source.clone();
                        let attribution = entry.provenance.attribution.clone();
                        let review = entry.needs_review;
                        view! {
                            <article class="entry note-box">
                                <h3>{title}</h3>
                                <p class="muted">{kind}</p>
                                {if review {
                                    view! { <p class="badge warning">"needs review"</p> }.into_any()
                                } else {
                                    view! { <span></span> }.into_any()
                                }}
                                <div class="content-text" data-testid="reference-text">{description}</div>
                                <p class="muted">{source} " / " {attribution}</p>
                            </article>
                        }
                        .into_any()
                    })
                    .unwrap_or_else(|| view! { <div></div> }.into_any())
            }}
            <details class="sources">
                <summary>"Sources"</summary>
                <For
                    each=sources
                    key=|source| source.namespace.to_string()
                    children=move |source| view! { <p class="muted">{source.source} " / " {source.license}</p> }
                />
            </details>
        </section>
    }
}
