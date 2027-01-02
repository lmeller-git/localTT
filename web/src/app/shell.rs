//! The signed-in frame around the panels.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    alone,
    api::{load_diagnostics, save_campaign},
    battle::{BattlePanel, is_typing},
    debug::DebugPanel,
    desk::Desk,
    detail::{ExpandedOnly, expanded},
    edit::PageDrafts,
    effects::{self, AutomaticButton, EffectPanel, RollsButton, WaitingEffects},
    entities::{EntityDetail, SheetTabs},
    initiative::TurnLine,
    papers::PapersScreen,
    popover::{NewForm, Popover, Popovers},
    reference::ReferenceScreen,
    rolling::RollSlip,
    roster::{RosterPanel, load_roster},
    screens::{self, ScreenTabs},
    selection::{Selection, SelectionBar},
    state::AppState,
    table::FeedPanel,
    talk::{TalkScreen, TalkSlip},
    theme::Theme,
};
use crate::{BUILDER, groups, url::Screen};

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
    let day = Memo::new(move |_| state.with(AppState::is_day));
    Effect::new(move |_| theme.get().apply(day.get()));
    let detail = Memo::new(move |_| state.with(|state| state.detail));
    let toggle_detail = move |_| {
        let next = detail.get_untracked().other();
        state.update(|state| state.set_detail(next));
        next.store();
    };
    let toggle_theme = move |_| {
        theme.update(|theme| *theme = theme.next());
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

    PageDrafts::provide();
    Selection::provide(state);
    screens::follow(state);
    effects::roll_by_itself(state);
    let screen = Memo::new(move |_| state.with(|state| state.screen));
    let shortcuts = window_event_listener(leptos::ev::keydown, move |event| {
        if event.key() != "Escape" {
            return;
        }
        state.update(|state| {
            if state.popover.take().is_none() && !is_typing(event.target()) {
                state.close();
            }
        });
    });
    on_cleanup(move || shortcuts.remove());

    view! {
        <header
            class="topbar"
            data-testid="shell"
            data-state=shell_state
            data-view=view_name
            data-screen=move || screen_name(screen.get())
            data-detail=move || detail.get().value()
            data-busy=busy
            data-ws-state=ws_state
            data-error=has_error
        >
            <div>
                <h1 data-testid="campaign-name">{campaign_name}</h1>
                {(!BUILDER).then(|| view! { <Clock state dm /> })}
            </div>
            <nav class="screens" aria-label="Screens">
                <ScreenTabs state />
                <button
                    type="button"
                    class="tab"
                    data-testid="dice-button"
                    on:click=move |_| state.update(|state| state.popover = Some(Popover::Dice))
                >
                    "Roll"
                </button>
                {BUILDER
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="tab"
                                data-testid="new-character-button"
                                on:click=move |_| open_character_form(state)
                            >
                                "New"
                            </button>
                        }
                    })}
            </nav>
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
                {move || {
                    let status = stream_status();
                    (status != "live")
                        .then(|| {
                            view! { <span class="stream" data-testid="stream-status">{status}</span> }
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
                        {(!BUILDER)
                            .then(|| {
                                view! {
                                    <button
                                        type="button"
                                        data-testid="menu-new-button"
                                        on:click=move |_| {
                                            state
                                                .update(|state| {
                                                    state.popover = Some(Popover::New(NewForm::Pick));
                                                });
                                        }
                                    >
                                        "New..."
                                    </button>
                                }
                            })}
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
                                        <button
                                            type="button"
                                            data-testid="roster-button"
                                            aria-expanded=move || state.with(|state| state.show_roster).to_string()
                                            on:click=move |_| toggle_roster.run(())
                                        >
                                            "Roster"
                                        </button>
                                        <ExpandedOnly state>
                                            <button
                                                type="button"
                                                data-testid="menu-packs-button"
                                                on:click=move |_| {
                                                    state.update(|state| state.popover = Some(Popover::Packs));
                                                }
                                            >
                                                "Books and packs..."
                                            </button>
                                        </ExpandedOnly>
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
                        {(!BUILDER)
                            .then(|| {
                                view! {
                                    <button
                                        type="button"
                                        data-testid="refresh-button"
                                        on:click=move |_| refresh.run(())
                                    >
                                        "Refresh"
                                    </button>
                                }
                            })}
                        <button type="button" data-testid="detail-button" on:click=toggle_detail>
                            {move || detail.get().other().label()}
                        </button>
                        <button type="button" data-testid="theme-button" on:click=toggle_theme>
                            {move || theme.get().label()}
                        </button>
                        {(!BUILDER).then(|| view! { <RollsButton state /> })}
                        {(!BUILDER).then(|| view! { <AutomaticButton state /> })}
                        {(!BUILDER)
                            .then(|| {
                                view! {
                                    <button
                                        type="button"
                                        data-testid="sign-out-button"
                                        on:click=move |_| logout.run(())
                                    >
                                        "Sign out"
                                    </button>
                                }
                            })}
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
        <TurnLine state />
        <WaitingEffects state />
        {move || match screen.get() {
            Screen::Papers => Some(view! { <PapersScreen state /> }.into_any()),
            Screen::Log => Some(view! { <FeedPanel state /> }.into_any()),
            Screen::Home | Screen::Reference | Screen::Talk => None,
        }}
        // These keep what is typed in them while another screen shows.
        {(!BUILDER)
            .then(|| {
                view! {
                    <div hidden=move || screen.get() != Screen::Talk>
                        <TalkScreen state />
                    </div>
                    <TalkSlip state />
                }
            })}
        <div hidden=move || screen.get() != Screen::Reference>
            <ReferenceScreen state />
        </div>
        <div hidden=move || screen.get() != Screen::Home>
            {move || {
                if dm.get() {
                    view! { <Overview state /> }.into_any()
                } else {
                    view! { <PlayerSheet state /> }.into_any()
                }
            }}
        </div>
        {alone::about(state)}
        <Popovers state />
        <RollSlip state />
    }
}

/// The value of the `data-screen` hook.
const fn screen_name(screen: Screen) -> &'static str {
    match screen {
        Screen::Home => "home",
        Screen::Reference => "reference",
        Screen::Papers => "papers",
        Screen::Talk => "talk",
        Screen::Log => "log",
    }
}

/// The campaign time. The DM presses it to move it, in the expanded view.
#[component]
fn Clock(state: RwSignal<AppState>, dm: Memo<bool>) -> impl IntoView {
    let expanded = expanded(state);
    let clock = move || {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map(groups::clock_label)
                .unwrap_or_default()
        })
    };
    view! {
        <Show
            when=move || dm.get() && expanded.get()
            fallback=move || view! { <span class="clock" data-testid="clock">{clock}</span> }
        >
            <button
                type="button"
                class="clock"
                data-testid="clock"
                title="Let time pass"
                on:click=move |_| state.update(|state| state.popover = Some(Popover::Clock))
            >
                {clock}
            </button>
        </Show>
    }
}

/// The DM's home: the battle and everyone in it, and one open sheet beside.
#[component]
fn Overview(state: RwSignal<AppState>) -> impl IntoView {
    let sheet = Memo::new(move |_| state.with(AppState::sheet_id));
    let open = Memo::new(move |_| sheet.get().is_some());
    view! {
        <div class="layout" class:with-page=move || open.get()>
            <div class="table-column">
                <EffectPanel state />
                <BattlePanel state />
                <Desk state />
                <ExpandedOnly state><SelectionBar state /></ExpandedOnly>
            </div>
            <Show when=move || open.get()>
                <section class="panel detail" data-testid="detail-panel">
                    <button
                        type="button"
                        class="page-close"
                        data-testid="detail-close"
                        title="Shortcut: Escape"
                        on:click=move |_| state.update(AppState::close)
                    >
                        "Close"
                    </button>
                    <EntityDetail state id=sheet />
                </section>
            </Show>
        </div>
    }
}

fn open_character_form(state: RwSignal<AppState>) {
    state.update(|state| state.popover = Some(Popover::New(NewForm::Character)));
}

/// A player's home: their sheet.
#[component]
fn PlayerSheet(state: RwSignal<AppState>) -> impl IntoView {
    let sheet = Memo::new(move |_| state.with(AppState::sheet_id));
    let open = Memo::new(move |_| sheet.get().is_some());
    view! {
        {alone::notices(state)}
        <SheetTabs state />
        <section class="panel detail" data-testid="detail-panel">
            <EntityDetail state id=sheet />
            <Show when=move || !open.get()>
                <div class="empty" data-testid="detail-empty">
                    <p>
                        {if BUILDER {
                            "There is no character here yet. Make one, or open one from a PDF."
                        } else {
                            "You have no character yet. The DM can give you one, or you make your own."
                        }}
                    </p>
                    <button
                        type="button"
                        class="primary"
                        data-testid="first-character"
                        on:click=move |_| open_character_form(state)
                    >
                        "New character"
                    </button>
                </div>
            </Show>
        </section>
    }
}
