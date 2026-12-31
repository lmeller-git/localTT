//! Which screen shows, and the address bar that follows it.
//!
//! The state is the truth: the address is written from it, and the browser's
//! Back button is the only thing that reads it again.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::EntityId;
use wasm_bindgen::JsValue;
use web_sys::window;

use super::{
    api::visit,
    state::{AppState, is_thing},
};
use crate::{
    BUILDER,
    url::{Place, Screen},
};

const SEEN_KEY: &str = "localtt.seen";

/// Below this width an open sheet covers the DM's overview (see `style.css`).
const PAGE_BESIDE: f64 = 1100.0;

/// How a new address enters the browser history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The person went somewhere, so Back returns from there.
    Push,
    /// The old address is no longer worth returning to.
    Replace,
}

fn address() -> Option<String> {
    let location = window()?.location();
    if BUILDER {
        // The page can lie in any folder, so its path says nothing.
        return Some(location.hash().ok()?.trim_start_matches('#').to_owned());
    }
    location.pathname().ok()
}

/// How many steps of this app lie behind the current history entry.
fn depth() -> f64 {
    window()
        .and_then(|window| window.history().ok())
        .and_then(|history| history.state().ok())
        .and_then(|state| state.as_f64())
        .unwrap_or_default()
}

fn write_address(path: &str, step: Step) {
    if address().as_deref() == Some(path) {
        return;
    }
    let Some(history) = window().and_then(|window| window.history().ok()) else {
        return;
    };
    let url = if BUILDER {
        format!("#{path}")
    } else {
        path.to_owned()
    };
    let _ = match step {
        Step::Push => {
            history.push_state_with_url(&JsValue::from_f64(depth() + 1.0), "", Some(&url))
        }
        Step::Replace => {
            history.replace_state_with_url(&JsValue::from_f64(depth()), "", Some(&url))
        }
    };
}

/// Goes where the address bar points. What it names may be gone, so the
/// address is corrected without a step in the history.
pub(super) fn visit_address(state: RwSignal<AppState>) {
    if state.with_untracked(|state| state.campaign.is_none()) {
        return;
    }
    visit(state, &Place::parse(&address().unwrap_or_default()));
    let path = state.with_untracked(|state| state.place().path(state.is_dm()));
    write_address(&path, Step::Replace);
}

/// Gives a player without an open sheet their first one.
pub(super) fn keep_a_sheet(state: RwSignal<AppState>) {
    state.update(|state| {
        if state.sheet_id().is_none() && !state.is_dm() {
            let first = state.first_sheet();
            if state.screen == Screen::Papers {
                state.parked = first;
            } else {
                state.selected = first;
            }
        }
    });
}

/// Returns to where the person came from, or closes what is open.
pub(super) fn go_back(state: RwSignal<AppState>) {
    let history = window().and_then(|window| window.history().ok());
    match history {
        Some(history) if depth() > 0.0 => {
            let _ = history.back();
        }
        _ => state.update(AppState::close),
    }
}

/// Keeps the address, the scroll position and the read papers in step with
/// what is open.
pub(super) fn follow(state: RwSignal<AppState>) {
    let place = Memo::new(move |_| {
        state.with(|state| {
            state
                .campaign
                .is_some()
                .then(|| (state.place(), state.is_dm()))
        })
    });
    Effect::new(move |previous: Option<Option<(Place, bool)>>| {
        let current = place.get();
        if let Some((now, is_dm)) = &current {
            let gone = previous.flatten().is_none_or(|(before, _)| {
                matches!(before.screen, Screen::Home | Screen::Papers)
                    && before.open.is_some_and(|open| {
                        state.with_untracked(|state| {
                            !state
                                .entities
                                .iter()
                                .any(|entity| entity.id.to_string() == open)
                        })
                    })
            });
            let step = if gone { Step::Replace } else { Step::Push };
            write_address(&now.path(*is_dm), step);
        }
        current
    });
    let back = window_event_listener(leptos::ev::popstate, move |_| {
        state.update(|state| state.popover = None);
        visit_address(state);
    });
    on_cleanup(move || back.remove());

    keep_scroll(place);
    remember_read(state);
}

/// Every place keeps its own scroll position while the app is open.
fn keep_scroll(place: Memo<Option<(Place, bool)>>) {
    let spots = StoredValue::new(BTreeMap::<String, f64>::new());
    let here = StoredValue::new(String::new());
    let listener = window_event_listener(leptos::ev::scroll, move |_| {
        if let Some(y) = window().and_then(|window| window.scroll_y().ok()) {
            spots.update_value(|spots| {
                spots.insert(here.get_value(), y);
            });
        }
    });
    on_cleanup(move || listener.remove());
    Effect::new(move |_| {
        let Some((place, is_dm)) = place.get() else {
            return;
        };
        let beside = is_dm
            && place.screen == Screen::Home
            && window()
                .and_then(|window| window.inner_width().ok())
                .and_then(|width| width.as_f64())
                .is_some_and(|width| width > PAGE_BESIDE);
        let key = if beside {
            "overview".to_owned()
        } else {
            place.path(is_dm)
        };
        if here.get_value() == key {
            return;
        }
        let y = spots.with_value(|spots| spots.get(&key).copied().unwrap_or_default());
        here.set_value(key);
        request_animation_frame(move || {
            if let Some(window) = window() {
                window.scroll_to_with_x_and_y(0.0, y);
            }
        });
    });
}

/// Marks an opened paper as read, in this browser.
fn remember_read(state: RwSignal<AppState>) {
    state.update_untracked(|state| state.seen = stored_seen());
    let opened = Memo::new(move |_| {
        state.with(|state| {
            state.selected.filter(|id| {
                state
                    .entity(*id)
                    .is_some_and(|entity| is_thing(entity.kind))
            })
        })
    });
    Effect::new(move |_| {
        let Some(id) = opened.get() else {
            return;
        };
        if state.with_untracked(|state| state.seen.contains(&id)) {
            return;
        }
        state.update(|state| {
            state.seen.insert(id);
        });
        let storage = window().and_then(|window| window.local_storage().ok().flatten());
        let seen = state.with_untracked(|state| serde_json::to_string(&state.seen));
        if let (Some(storage), Ok(seen)) = (storage, seen) {
            let _ = storage.set_item(SEEN_KEY, &seen);
        }
    });
}

fn stored_seen() -> std::collections::BTreeSet<EntityId> {
    window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(SEEN_KEY).ok().flatten())
        .and_then(|seen| serde_json::from_str(&seen).ok())
        .unwrap_or_default()
}

/// The tabs between the screens. Pressing the open one goes to its start.
#[component]
pub(super) fn ScreenTabs(state: RwSignal<AppState>) -> impl IntoView {
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let papers = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .filter(|entity| state.is_unread(entity))
                .count()
        })
    });
    let messages = Memo::new(move |_| state.with(AppState::unread_messages));
    let unread = move |screen: Screen| match screen {
        Screen::Papers => Some((papers.get(), "papers-unread")),
        Screen::Talk => Some((messages.get(), "talk-unread")),
        Screen::Home | Screen::Reference | Screen::Log => None,
    };
    let open = move |screen: Screen| {
        state.update(|state| {
            let again = state.screen == screen;
            state.go(screen);
            if again {
                state.close();
            }
        });
    };
    let current = Memo::new(move |_| state.with(|state| state.screen));
    let tab = move |screen: Screen, testid: &'static str| {
        view! {
            <button
                type="button"
                class="tab"
                data-testid=testid
                aria-current=move || (current.get() == screen).then_some("page")
                on:click=move |_| open(screen)
            >
                {move || match screen {
                    Screen::Home if is_dm.get() => "Overview",
                    Screen::Home => "Sheet",
                    Screen::Reference => "Reference",
                    Screen::Papers => "Things",
                    Screen::Talk => "Talk",
                    Screen::Log => "Log",
                }}
                {move || {
                    unread(screen)
                        .filter(|(count, _)| *count > 0)
                        .map(|(count, testid)| {
                            view! {
                                <span class="count" data-testid=testid>
                                    {format!("{count} new")}
                                </span>
                            }
                        })
                }}
            </button>
        }
    };
    view! {
        {tab(Screen::Home, "screen-home")}
        {tab(Screen::Reference, "screen-reference")}
        // Alone there is nobody to write to, and nothing keeps a log.
        {(!BUILDER)
            .then(|| {
                (
                    tab(Screen::Papers, "screen-papers"),
                    tab(Screen::Talk, "screen-talk"),
                    tab(Screen::Log, "screen-log"),
                )
            })}
    }
}
