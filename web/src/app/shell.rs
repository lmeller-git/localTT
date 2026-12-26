//! The signed-in frame around the panels.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{close_entity, load_diagnostics, save_campaign},
    battle::BattlePanel,
    create::CreatePanel,
    debug::DebugPanel,
    desk::Desk,
    edit::PageDrafts,
    entities::{EntityDetail, EntityList},
    initiative::InitiativePanel,
    rolling::RollSlip,
    roster::{RosterPanel, load_roster},
    state::AppState,
    table::{CommandPanel, FeedPanel, ReferencePanel},
    theme::Theme,
};
use crate::format;

#[component]
pub(super) fn Shell(
    state: RwSignal<AppState>,
    refresh: Callback<()>,
    logout: Callback<()>,
) -> impl IntoView {
    let campaign_name = Memo::new(move |_| {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map_or_else(|| "local-tt".to_owned(), |campaign| campaign.name.clone())
        })
    });
    let clock = move || {
        state.with(|state| {
            state
                .health
                .as_ref()
                .map(|health| format::clock(health.clock))
                .unwrap_or_default()
        })
    };
    let status = Memo::new(move |_| state.with(|state| state.status.clone()));
    let stream_status = move || state.with(|state| state.stream_status.clone());
    let error = Memo::new(move |_| state.with(|state| state.error.clone()));
    let loaded = move || state.with(|state| state.campaign.is_some());
    let shell_state = move || if loaded() { "ready" } else { "loading" };
    let busy = move || state.with(|state| state.busy).to_string();
    let ws_state = move || state.with(|state| state.stream_status.clone());
    let has_error = move || state.with(|state| state.error.is_some()).to_string();
    let dm = Memo::new(move |_| state.with(AppState::is_dm));
    let show_debug = Memo::new(move |_| state.with(|state| state.show_debug));
    let show_roster = Memo::new(move |_| state.with(|state| state.show_roster) && dm.get());
    let view_name = move || if dm.get() { "dm" } else { "play" };
    let menu_open = RwSignal::new(false);
    let theme = RwSignal::new(Theme::stored());
    Effect::new(move |_| theme.get().apply());
    let detail = Memo::new(move |_| state.with(|state| state.detail));
    let toggle_detail = move |_| {
        let next = detail.get_untracked().other();
        state.update(|state| state.set_detail(next));
        next.store();
    };
    let toggle_theme = move |_| {
        theme.update(|theme| *theme = theme.other());
        theme.get_untracked().store();
    };
    let toggle_roster = Callback::new(move |()| {
        let opening = !state.with(|state| state.show_roster);
        state.update(|state| {
            state.show_roster = opening;
            if !opening {
                state.pending_removal = None;
            }
        });
        if opening && let Some(token) = state.with(|state| state.token.clone()) {
            spawn_local(load_roster(state, token));
        }
    });
    let toggle_debug = Callback::new(move |()| {
        let opening = !state.with(|state| state.show_debug);
        state.update(|state| state.show_debug = opening);
        if opening && let Some(token) = state.with(|state| state.token.clone()) {
            spawn_local(load_diagnostics(state, token));
        }
    });

    view! {
        <header
            class="topbar"
            data-testid="shell"
            data-state=shell_state
            data-view=view_name
            data-detail=move || detail.get().value()
            data-busy=busy
            data-ws-state=ws_state
            data-error=has_error
        >
            <div>
                <h1 data-testid="campaign-name">{campaign_name}</h1>
                <span class="clock" data-testid="clock">{clock}</span>
            </div>
            <div class="actions">
                {move || {
                    let status = status.get();
                    (!status.is_empty() && status != "ready")
                        .then(|| {
                            view! {
                                <span class="status" role="status" data-testid="status">{status}</span>
                            }
                        })
                }}
                <span class="stream" data-testid="stream-status">{stream_status}</span>
                {move || {
                    dm.get()
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    data-testid="save-button"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=move |_| save_campaign(state)
                                >
                                    "Save"
                                </button>
                            }
                        })
                }}
                <details class="menu" prop:open=move || menu_open.get()>
                    <summary
                        data-testid="menu-button"
                        on:click=move |event| {
                            event.prevent_default();
                            menu_open.update(|open| *open = !*open);
                        }
                    >
                        "Menu"
                    </summary>
                    <div class="menu-items" on:click=move |_| menu_open.set(false)>
                        {move || {
                            dm.get()
                                .then(|| {
                                    view! {
                                        <button
                                            type="button"
                                            data-testid="roster-button"
                                            aria-expanded=move || state.with(|state| state.show_roster).to_string()
                                            on:click=move |_| toggle_roster.run(())
                                        >
                                            "Roster"
                                        </button>
                                        <button
                                            type="button"
                                            data-testid="debug-button"
                                            aria-expanded=move || state.with(|state| state.show_debug).to_string()
                                            on:click=move |_| toggle_debug.run(())
                                        >
                                            "Debug"
                                        </button>
                                    }
                                })
                        }}
                        <button type="button" data-testid="refresh-button" on:click=move |_| refresh.run(())>
                            "Refresh"
                        </button>
                        <button type="button" data-testid="detail-button" on:click=toggle_detail>
                            {move || detail.get().other().label()}
                        </button>
                        <button type="button" data-testid="theme-button" on:click=toggle_theme>
                            {move || theme.get().other().label()}
                        </button>
                        <button type="button" data-testid="sign-out-button" on:click=move |_| logout.run(())>
                            "Sign out"
                        </button>
                    </div>
                </details>
            </div>
        </header>
        {move || {
            error.get()
                .map(|message| {
                    view! {
                        <div class="error" role="alert" data-testid="error">
                            <span>{message}</span>
                            <button
                                type="button"
                                data-testid="error-dismiss"
                                on:click=move |_| state.update(|state| state.error = None)
                            >
                                "Dismiss"
                            </button>
                        </div>
                    }
                })
        }}
        {move || show_debug.get().then(|| view! { <DebugPanel state /> })}
        {move || {
            show_roster.get().then(|| view! { <RosterPanel state /> })
        }}
        {move || {
            if dm.get() {
                view! { <DmTable state /> }.into_any()
            } else {
                view! { <PlayerTable state /> }.into_any()
            }
        }}
        <RollSlip state />
    }
}

/// The DM's view: the battle and the desk, the open document beside them, and
/// the tools.
#[component]
fn DmTable(state: RwSignal<AppState>) -> impl IntoView {
    PageDrafts::provide();
    let open = Memo::new(move |_| state.with(|state| state.selected.is_some()));
    view! {
        <div class="layout dm" class:with-page=open>
            <div class="table-column">
                <BattlePanel state />
                <Desk state />
            </div>
            {move || {
                open.get()
                    .then(|| {
                        view! {
                            <section class="panel detail" data-testid="detail-panel">
                                <button
                                    type="button"
                                    class="page-close"
                                    data-testid="detail-close"
                                    title="Shortcut: Escape"
                                    on:click=move |_| close_entity(state)
                                >
                                    "Close"
                                </button>
                                <EntityDetail state />
                            </section>
                        }
                    })
            }}
            <aside class="panel side" data-testid="side-panel">
                <CommandPanel state />
                <FeedPanel state />
                <ReferencePanel state />
            </aside>
        </div>
    }
}

#[component]
fn PlayerTable(state: RwSignal<AppState>) -> impl IntoView {
    PageDrafts::provide();
    view! {
        <div class="layout">
            <aside class="panel entities" data-testid="entities-panel">
                <h2>"Characters"</h2>
                <EntityList state />
                <CreatePanel state />
            </aside>
            <section class="panel detail" data-testid="detail-panel">
                <EntityDetail state />
            </section>
            <aside class="panel side" data-testid="side-panel">
                <InitiativePanel state />
                <CommandPanel state />
                <FeedPanel state />
                <ReferencePanel state />
            </aside>
        </div>
    }
}
