//! Credential handling, the initial load and the event stream.

use futures_util::StreamExt;
use gloo_net::websocket::{Message, futures::WebSocket};
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use localtt_protocol::{
    StreamEventDto,
    endpoint::{self, Endpoint as _},
};
use wasm_bindgen_futures::spawn_local;
use web_sys::window;

use super::{
    api::{load_detail, refresh_campaign, refresh_entities, refresh_feed, refresh_sheets},
    effects::refresh_effects,
    roster::load_roster,
    screens,
    state::{AppState, DebugLevel, Session},
    talk::{load_chat, refresh_chat},
};
use crate::{
    BUILDER,
    format,
    http::{self, WebError},
    url,
};

pub(super) const TOKEN_KEY: &str = "localtt.token";

/// Removes a join-link fragment from the address bar without adding history.
pub(super) fn strip_fragment(window: &web_sys::Window) {
    let Ok(href) = window.location().href() else {
        return;
    };
    let stripped = href.split_once('#').map_or(href.as_str(), |(head, _)| head);
    if let Ok(history) = window.history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(stripped));
    }
}

/// Reads a `#token=` fragment and either starts a session or asks first.
pub(super) fn consume_join_link(state: RwSignal<AppState>, token_input: RwSignal<String>) {
    let Some(window) = window() else {
        return;
    };
    let hash = window.location().hash().unwrap_or_default();
    let Some(token) = url::fragment_token(&hash) else {
        return;
    };
    let token = token.to_owned();
    strip_fragment(&window);
    if stored_token().is_some() {
        state.update(|state| state.pending_join = Some(token));
    } else {
        token_input.set(token.clone());
        switch_session(state, token);
    }
}

pub(super) fn stored_token() -> Option<String> {
    window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(TOKEN_KEY).ok().flatten())
}

pub(super) fn store_token(token: &str) {
    if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
        let _ = storage.set_item(TOKEN_KEY, token);
    }
}

pub(super) fn clear_token() {
    if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
        let _ = storage.remove_item(TOKEN_KEY);
    }
}

/// Starts a session attempt with `token`.
///
/// The token is not persisted until the first load succeeds, so a wrong token
/// never survives a reload. The event stream starts only after that load, which
/// keeps a rejected credential from opening a socket and hammering the server's
/// authentication limit.
pub(super) fn start_session(state: RwSignal<AppState>, token: String) {
    if state.with(|state| state.session) == Session::Connecting {
        return;
    }
    begin_session(state, token);
}

/// Replaces the current credential with `token`, even mid-connect.
///
/// A join link is an explicit request to switch, so it must not be silently
/// dropped while a stored-token attempt is still in flight. Earlier attempts
/// are ignored through [`active`] once the token changes.
pub(super) fn switch_session(state: RwSignal<AppState>, token: String) {
    begin_session(state, token);
}

pub(super) fn begin_session(state: RwSignal<AppState>, token: String) {
    state.update(|state| {
        state.reset_session();
        state.session = Session::Connecting;
        state.token = Some(token.clone());
        state.status = "connecting".to_owned();
        state.stream_status = "connecting".to_owned();
        state.error = None;
        state.debug.clear();
        state.debug_seq = 0;
        state.note("session starting");
    });
    spawn_local(async move {
        let loaded = load_initial(state, token.clone()).await;
        if active(state, &token) {
            watch_stream(state, token, !loaded).await;
        }
    });
}

pub(super) fn active(state: RwSignal<AppState>, token: &str) -> bool {
    state.get().token.as_deref() == Some(token)
}

/// Ends the session and shows `notice` above the login form.
///
/// Every authenticated call routes a rejected token or an exhausted
/// authentication window here, so a dead credential cannot leave a live shell
/// that keeps retrying it.
pub(super) fn expire_session(state: RwSignal<AppState>, notice: &str) {
    clear_token();
    state.update(|state| {
        state.reset_session();
        state.pending_join = None;
        state.fail(notice);
    });
}

/// Shows a failed call, ending the session when the credential is unusable.
pub(super) fn handle_error(state: RwSignal<AppState>, token: &str, error: &WebError) {
    if !active(state, token) {
        return;
    }
    match error.session_notice() {
        Some(notice) => expire_session(state, notice),
        None => state.update(|state| state.fail(error.to_string())),
    }
}

/// Refreshes the whole session in the background.
pub(super) fn reload_initial(state: RwSignal<AppState>, token: String) {
    spawn_local(async move {
        load_initial(state, token).await;
    });
}

/// Loads the campaign, roster, feed and the selected sheet.
///
/// Returns whether the reads succeeded, so the caller can decide whether the
/// first stream connection still needs a resync.
pub(super) async fn load_initial(state: RwSignal<AppState>, token: String) -> bool {
    if !active(state, &token) {
        return false;
    }
    state.update(|state| state.status = "loading".to_owned());
    let result = async {
        let health = http::get::<endpoint::Health>(endpoint::Health::ROUTE, &token).await?;
        let campaign = http::get::<endpoint::Campaign>(endpoint::Campaign::ROUTE, &token).await?;
        let entities = http::get::<endpoint::Entities>(endpoint::Entities::ROUTE, &token).await?;
        let feed = http::get::<endpoint::Feed>(&endpoint::Feed::path(None, 100), &token).await?;
        Ok::<_, WebError>((health, campaign, entities, feed))
    }
    .await;

    match result {
        Ok((health, campaign, entities, feed)) => {
            if !active(state, &token) {
                return false;
            }
            let first = state.with(|state| state.campaign.is_none());
            let campaign_name = health.campaign_name.clone();
            let notice = format::protocol_notice(health.protocol_version);
            if !BUILDER {
                store_token(&token);
            }
            state.update(|state| {
                state.session = Session::Ready;
                state.health = Some(health);
                state.set_campaign(campaign);
                state.replace_entities(entities);
                state.feed = feed.entries;
                state.feed_trimmed_before = feed.trimmed_before;
                state.status = "ready".to_owned();
                state.error = None;
                state.note(format!("campaign loaded: {campaign_name}"));
                if let Some(notice) = notice {
                    state.fail(notice);
                }
            });
            if first {
                screens::visit_address(state);
            } else {
                screens::keep_a_sheet(state);
                if let Some(id) = state.with(|state| state.selected) {
                    load_detail(state, token.clone(), id).await;
                }
            }
            spawn_local(refresh_sheets(state, token.clone()));
            spawn_local(refresh_effects(state, token.clone()));
            if !BUILDER {
                spawn_local(load_chat(state, token.clone()));
            }
            if let Ok(sources) =
                http::get::<endpoint::ReferenceSources>(endpoint::ReferenceSources::ROUTE, &token)
                    .await
                && active(state, &token)
            {
                state.update(|state| state.sources = sources);
            }
            true
        }
        Err(error) => {
            if !active(state, &token) {
                return false;
            }
            if error.session_notice().is_some() {
                handle_error(state, &token, &error);
                return false;
            }
            let connecting = state.with(|state| state.session) == Session::Connecting;
            state.update(|state| {
                if connecting {
                    state.session = Session::Ready;
                }
                state.status = "offline".to_owned();
                state.fail(error.to_string());
            });
            false
        }
    }
}

pub(super) fn handle_stream_event(state: RwSignal<AppState>, token: String, event: StreamEventDto) {
    if !active(state, &token) {
        return;
    }
    match event {
        StreamEventDto::EntityChanged { id } => {
            spawn_local(refresh_entities(state, token.clone()));
            // Another armor class changes who is hit.
            if state.with(|state| state.is_dm() && !state.effects.is_empty()) {
                spawn_local(refresh_effects(state, token.clone()));
            }
            if state.with(|state| state.is_open(id)) {
                spawn_local(load_detail(state, token, id));
            }
        }
        StreamEventDto::Forgotten { id } => {
            state.update(|state| state.forget_entity(id));
            spawn_local(refresh_entities(state, token));
        }
        StreamEventDto::CampaignChanged => {
            spawn_local(refresh_campaign(state, token.clone()));
            spawn_local(refresh_effects(state, token.clone()));
            if state.with(|state| state.show_roster) {
                spawn_local(load_roster(state, token));
            }
        }
        StreamEventDto::FeedAppended { .. } => {
            spawn_local(refresh_feed(state, token));
        }
        StreamEventDto::ChatAppended { .. } => {
            spawn_local(refresh_chat(state, token));
        }
        StreamEventDto::Revoked => {
            expire_session(state, "the server revoked this session; sign in again");
        }
        StreamEventDto::Lagged => {
            reload_initial(state, token);
        }
        // A newer server may stream events this build does not project yet.
        _ => {}
    }
}

pub(super) async fn watch_stream(state: RwSignal<AppState>, token: String, mut needs_resync: bool) {
    if BUILDER {
        // Nobody else changes anything, except another tab (see `alone`).
        state.update(|state| state.stream_status = "live".to_owned());
        return;
    }
    loop {
        if !active(state, &token) {
            break;
        }
        let Some(window) = window() else {
            break;
        };
        let location = window.location();
        let host = location.host().unwrap_or_default();
        let secure = location
            .protocol()
            .map(|scheme| scheme == "https:")
            .unwrap_or(false);
        let url = url::websocket_url(&host, secure, &token);
        let socket = match WebSocket::open(&url) {
            Ok(socket) => socket,
            Err(error) => {
                if !active(state, &token) {
                    break;
                }
                state.update(|state| {
                    state.stream_status = format!("stream offline: {error}");
                    state.record_debug(
                        DebugLevel::Error,
                        format!("stream connection failed: {error}"),
                    );
                });
                needs_resync = true;
                TimeoutFuture::new(2_000).await;
                continue;
            }
        };
        if !active(state, &token) {
            break;
        }
        state.update(|state| {
            state.stream_status = "live".to_owned();
            state.note("stream live");
        });
        if needs_resync {
            state.update(|state| state.note("stream resynced"));
            load_initial(state, token.clone()).await;
            if !active(state, &token) {
                break;
            }
        }
        needs_resync = true;
        let (sink, mut stream) = socket.split();
        while let Some(message) = stream.next().await {
            match message {
                Ok(Message::Text(text)) => {
                    if let Ok(event) = serde_json::from_str::<StreamEventDto>(&text) {
                        handle_stream_event(state, token.clone(), event);
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        drop(sink);
        if !active(state, &token) {
            break;
        }
        state.update(|state| {
            state.stream_status = "reconnecting".to_owned();
            state.note("stream reconnecting");
        });
        TimeoutFuture::new(2_000).await;
    }
}
