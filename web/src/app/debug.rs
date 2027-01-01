//! The diagnostics panel.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{api::load_diagnostics, state::AppState, talk::ChatInspector};
use crate::format;

#[component]
pub(super) fn DebugPanel(state: RwSignal<AppState>) -> impl IntoView {
    let refresh = Callback::new(move |()| {
        if let Some(token) = state.with(|state| state.token.clone()) {
            spawn_local(load_diagnostics(state, token));
        }
    });
    let clear = Callback::new(move |()| state.update(|state| state.debug.clear()));
    let diagnostics = Memo::new(move |_| state.with(|state| state.diagnostics.clone()));
    let entries = move || {
        let mut entries = state.with(|state| state.debug.clone());
        entries.reverse();
        entries
    };

    view! {
        <section class="debug" data-testid="debug-panel">
            <header class="debug-head">
                <div>
                    <h2>"Debug"</h2>
                    <p class="muted">"Server counters and the latest browser events."</p>
                </div>
                <div class="actions">
                    <button
                        type="button"
                        data-testid="diagnostics-refresh"
                        on:click=move |_| refresh.run(())
                    >
                        "Refresh diagnostics"
                    </button>
                    <button
                        type="button"
                        data-testid="debug-clear"
                        on:click=move |_| clear.run(())
                    >
                        "Clear log"
                    </button>
                </div>
            </header>
            {move || match diagnostics.get() {
                Some(diagnostics) => {
                    view! {
                        <dl class="diagnostics" data-testid="diagnostics">
                            <div><dt>"Campaign"</dt><dd>{diagnostics.campaign_name}</dd></div>
                            <div><dt>"Clock"</dt><dd>{format::clock(diagnostics.clock)}</dd></div>
                            <div><dt>"Uptime s"</dt><dd>{diagnostics.uptime_s}</dd></div>
                            <div>
                                <dt>"Requests"</dt>
                                <dd data-testid="diagnostics-requests">{diagnostics.actor.requests}</dd>
                            </div>
                            <div><dt>"Errors"</dt><dd>{diagnostics.actor.errors}</dd></div>
                            <div><dt>"Commands"</dt><dd>{diagnostics.actor.commands}</dd></div>
                            <div><dt>"Reads"</dt><dd>{diagnostics.actor.reads}</dd></div>
                            <div><dt>"Saves"</dt><dd>{diagnostics.actor.saves}</dd></div>
                            <div><dt>"Subscribers"</dt><dd>{diagnostics.actor.subscribers}</dd></div>
                            <div>
                                <dt>"Queue"</dt>
                                <dd>{diagnostics.actor.queue_depth} " / " {diagnostics.actor.queue_capacity}</dd>
                            </div>
                        </dl>
                    }
                    .into_any()
                }
                None => {
                    view! {
                        <p class="muted" data-testid="diagnostics-empty">
                            "Diagnostics are not loaded. Start the server with --diagnostics and refresh."
                        </p>
                    }
                    .into_any()
                }
            }}
            <ChatInspector state />
            <ToolCalls state />
            <ol class="debug-ring" data-testid="debug-ring">
                <For
                    each=entries
                    key=|entry| entry.seq
                    children=move |entry| {
                        view! {
                            <li data-testid="debug-entry" data-level=entry.level.label()>
                                {format!("#{} [{}] {}", entry.seq, entry.level.label(), entry.message)}
                            </li>
                        }
                    }
                />
            </ol>
            {move || {
                state.with(|state| state.debug.is_empty())
                    .then(|| view! { <p class="muted" data-testid="debug-empty">"No events yet."</p> })
            }}
        </section>
    }
}

/// What agents asked for and what they got, newest first.
#[component]
fn ToolCalls(state: RwSignal<AppState>) -> impl IntoView {
    let calls = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref();
            let roster = campaign.map_or(&[][..], |campaign| &campaign.roster);
            let calls = state.tool_calls.iter().enumerate().rev();
            calls
                .map(|(index, call)| {
                    let line = format::tool_call(call, roster);
                    (index, line, call.answer.clone(), call.failed)
                })
                .collect::<Vec<_>>()
        })
    });
    view! {
        <Show when=move || calls.with(|calls| !calls.is_empty())>
            <h3>"What agents did"</h3>
            <ol class="debug-ring" data-testid="tool-calls">
                <For each=move || calls.get() key=|call| call.clone() let:call>
                    <li data-testid="tool-call" data-level=if call.3 { "error" } else { "info" }>
                        <details>
                            <summary>{call.1}</summary>
                            {call.2}
                        </details>
                    </li>
                </For>
            </ol>
        </Show>
    }
}
