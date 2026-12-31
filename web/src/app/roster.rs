//! The DM roster and invite panel.

use leptos::prelude::*;
use localtt_core::types::{PlayerId, Role};
use localtt_protocol::{
    CommandDto,
    CreateRosterEntryRequest,
    RosterAdminEntryDto,
    endpoint::{self, Endpoint as _},
};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::window;

use super::{
    api::{execute_command, refresh_campaign},
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    http::{self, WebError},
    url,
};

#[component]
pub(super) fn RosterPanel(state: RwSignal<AppState>) -> impl IntoView {
    let create = Callback::new(move |()| {
        let snapshot = state.get();
        if snapshot.invite.is_some() {
            state.update(|state| {
                state.fail("dismiss the shown invite before creating another seat")
            });
            return;
        }
        let name = snapshot.roster_draft.trim().to_owned();
        if name.is_empty() {
            state.update(|state| state.fail("Enter a display name."));
            return;
        }
        let Some(token) = snapshot.token.clone() else {
            return;
        };
        state.update(|state| state.roster_busy = true);
        spawn_local(async move { create_roster_entry(state, token, name).await });
    });
    let refresh = Callback::new(move |()| {
        if let Some(token) = state.with(|state| state.token.clone()) {
            spawn_local(load_roster(state, token));
        }
    });
    let entries = move || state.with(|state| state.roster.clone()).unwrap_or_default();
    let busy = move || state.with(|state| state.roster_busy);

    view! {
        <section
            class="roster"
            data-testid="roster-panel"
            data-roster-revision=move || state.with(|state| state.roster_revision).to_string()
        >
            <header class="roster-head">
                <div>
                    <h2>"Roster"</h2>
                    <p class="muted">
                        "Seats, invites and removals. An invite link is shown once."
                    </p>
                </div>
                <div class="actions">
                    <button
                        type="button"
                        data-testid="roster-refresh"
                        on:click=move |_| refresh.run(())
                    >
                        "Refresh"
                    </button>
                </div>
            </header>
            <form
                class="roster-create"
                on:submit=move |event| {
                    event.prevent_default();
                    create.run(());
                }
            >
                <label for="roster-name">"New seat"</label>
                <div class="actions">
                    <input
                        id="roster-name"
                        data-testid="roster-name"
                        type="text"
                        autocomplete="off"
                        placeholder="Player name"
                        prop:value=move || state.with(|state| state.roster_draft.clone())
                        on:input=move |event| {
                            let value = event_target_value(&event);
                            state.update(|state| state.roster_draft = value);
                        }
                    />
                    <button
                        type="submit"
                        data-testid="roster-create"
                        disabled=move || busy() || state.get().invite.is_some()
                    >
                        "Create seat"
                    </button>
                </div>
            </form>
            {move || {
                state
                    .get()
                    .invite
                    .map(|invite| {
                        let copy_url = invite.invite_url.clone();
                        let copy = Callback::new(move |()| copy_invite(state, copy_url.clone()));
                        let url = invite.invite_url;
                        let machine_local = url::invite_is_machine_local(&url);
                        let owner = state
                            .get()
                            .roster
                            .as_ref()
                            .and_then(|entries| {
                                entries.iter().find(|entry| entry.id == invite.player)
                            })
                            .map_or_else(
                                || invite.player.to_string(),
                                |entry| entry.display_name.clone(),
                            );
                        view! {
                            <div class="invite" data-testid="invite-link">
                                <p class="muted">
                                    "One-time link for " <strong>{owner}</strong>
                                    ". Copy it now; it is not shown again. Dismiss it to create or reissue another seat's link."
                                </p>
                                <div class="actions">
                                    <input
                                        readonly=true
                                        data-testid="invite-url"
                                        aria-label="One-time invite link"
                                        prop:value=url
                                    />
                                    <button
                                        type="button"
                                        data-testid="copy-invite"
                                        on:click=move |_| copy.run(())
                                    >
                                        "Copy"
                                    </button>
                                    <button
                                        type="button"
                                        data-testid="dismiss-invite"
                                        on:click=move |_| state.update(|state| state.invite = None)
                                    >
                                        "Dismiss"
                                    </button>
                                </div>
                                {machine_local.then(|| {
                                    view! {
                                        <p class="warnings" data-testid="invite-local-warning">
                                            "This link points at this computer only. Restart the server with "
                                            <code>"--lan"</code>
                                            " so another device can join; use " <code>"--lan-host"</code>
                                            " if the detected address is not the one players can reach."
                                        </p>
                                    }
                                })}
                                {move || {
                                    state.with(|state| state.invite_copy_failed)
                                        .then(|| {
                                            view! {
                                                <p class="muted" data-testid="copy-fallback">
                                                    "Copy failed; select the link and copy it manually."
                                                </p>
                                            }
                                        })
                                }}
                            </div>
                        }
                    })
            }}
            {move || {
                state
                    .get()
                    .roster
                    .as_ref()
                    .is_some_and(Vec::is_empty)
                    .then(|| {
                        view! { <p class="muted" data-testid="roster-empty">"No seats."</p> }
                    })
            }}
            <ul class="roster-list" data-testid="roster-list">
                <For
                    each=entries
                    key=|entry| {
                        (entry.id, entry.display_name.clone(), entry.has_invite, entry.agent)
                    }
                    children=move |entry| roster_row(state, entry)
                />
            </ul>
        </section>
    }
}

pub(super) fn roster_row(state: RwSignal<AppState>, entry: RosterAdminEntryDto) -> impl IntoView {
    let id = entry.id;
    let name = entry.display_name;
    let role = entry.role;
    let agent = entry.agent;
    let has_invite = entry.has_invite;
    let player_seat = role == Role::Player;
    let removing = move || state.with(|state| state.pending_removal) == Some(id);
    let busy = move || state.with(|state| state.roster_busy);
    let invite_elsewhere = move || state.with(|state| invite_belongs_to_other_seat(state, id));
    let reissue = Callback::new(move |()| {
        let snapshot = state.get();
        if invite_belongs_to_other_seat(&snapshot, id) {
            state.update(|state| {
                state.fail("dismiss the shown invite before reissuing another seat")
            });
            return;
        }
        let Some(token) = snapshot.token.clone() else {
            return;
        };
        state.update(|state| state.roster_busy = true);
        spawn_local(async move { reissue_invite(state, token, id).await });
    });
    let revoke = Callback::new(move |()| {
        let Some(token) = state.with(|state| state.token.clone()) else {
            return;
        };
        state.update(|state| state.roster_busy = true);
        spawn_local(async move { revoke_invite(state, token, id).await });
    });
    let remove = Callback::new(move |()| {
        if !removing() {
            state.update(|state| state.pending_removal = Some(id));
            return;
        }
        let Some(token) = state.with(|state| state.token.clone()) else {
            return;
        };
        state.update(|state| {
            state.pending_removal = None;
            state.roster_busy = true;
        });
        spawn_local(async move { remove_roster_entry(state, token, id).await });
    });
    let cancel = Callback::new(move |()| state.update(|state| state.pending_removal = None));

    view! {
        <li class="roster-row" data-testid="roster-row" data-player-id=id.to_string() data-role=if role == Role::Dm { "dm" } else { "player" }>
            <div class="roster-who">
                <strong>{name}</strong>
                <span class="muted">
                    {if role == Role::Dm { "Dungeon master" } else { "Player" }}
                    {agent.then_some(", played by an agent")}
                </span>
            </div>
            <span class="badge" data-testid="invite-state">
                {if role == Role::Dm {
                    "DM key"
                } else if has_invite {
                    "invite active"
                } else {
                    "no invite"
                }}
            </span>
            <div class="actions">
                <button
                    type="button"
                    data-testid="mark-agent"
                    disabled=busy
                    on:click=move |_| {
                        execute_command(state, CommandDto::MarkAgent { player: id, agent: !agent });
                    }
                >
                    {if agent { "Not an agent" } else { "Mark as agent" }}
                </button>
                {player_seat
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                data-testid="reissue-invite"
                                disabled=move || busy() || invite_elsewhere()
                                on:click=move |_| reissue.run(())
                            >
                                {if has_invite { "Reissue link" } else { "Create link" }}
                            </button>
                            <button
                                type="button"
                                data-testid="revoke-invite"
                                disabled=move || busy() || !has_invite
                                on:click=move |_| revoke.run(())
                            >
                                "Revoke"
                            </button>
                            <button
                                type="button"
                                data-testid="remove-seat"
                                disabled=busy
                                on:click=move |_| remove.run(())
                            >
                                {move || if removing() { "Confirm remove" } else { "Remove" }}
                            </button>
                            {move || {
                                removing()
                                    .then(|| {
                                        view! {
                                            <button
                                                type="button"
                                                data-testid="cancel-remove"
                                                on:click=move |_| cancel.run(())
                                            >
                                                "Cancel"
                                            </button>
                                        }
                                    })
                            }}
                        }
                    })}
            </div>
        </li>
    }
}

pub(super) async fn load_roster(state: RwSignal<AppState>, token: String) {
    let mut seq = 0;
    state.update(|state| {
        state.roster_seq = state.roster_seq.saturating_add(1);
        seq = state.roster_seq;
    });
    match http::get::<endpoint::RosterList>(endpoint::RosterList::ROUTE, &token).await {
        Ok(entries) => {
            if active(state, &token) {
                apply_roster(state, seq, entries);
            }
        }
        Err(error) => {
            if state.with(|state| state.roster_seq) == seq {
                roster_error(state, &token, &error);
            }
        }
    }
}

/// Applies a roster response only when it belongs to the newest request.
pub(super) fn apply_roster(state: RwSignal<AppState>, seq: u64, entries: Vec<RosterAdminEntryDto>) {
    state.update(|state| {
        if state.roster_seq == seq {
            state.roster = Some(entries);
            state.roster_revision = seq;
        }
    });
}

pub(super) async fn create_roster_entry(
    state: RwSignal<AppState>,
    token: String,
    display_name: String,
) {
    let request = CreateRosterEntryRequest { display_name };
    match http::post::<endpoint::RosterCreate>(endpoint::RosterCreate::ROUTE, &token, &request)
        .await
    {
        Ok(invite) => {
            if active(state, &token) {
                state.update(|state| {
                    state.roster_draft.clear();
                    state.invite = Some(invite);
                    state.invite_copy_failed = false;
                    state.status = "seat created".to_owned();
                });
                load_roster(state, token).await;
            }
        }
        Err(error) => roster_error(state, &token, &error),
    }
    state.update(|state| state.roster_busy = false);
}

pub(super) async fn reissue_invite(state: RwSignal<AppState>, token: String, player: PlayerId) {
    match http::post_action::<endpoint::RosterReissueInvite>(
        &endpoint::RosterReissueInvite::path(player),
        &token,
    )
    .await
    {
        Ok(invite) => {
            if active(state, &token) {
                state.update(|state| {
                    state.invite = Some(invite);
                    state.invite_copy_failed = false;
                    state.status = "invite reissued".to_owned();
                });
                load_roster(state, token).await;
            }
        }
        Err(error) => roster_error(state, &token, &error),
    }
    state.update(|state| state.roster_busy = false);
}

pub(super) async fn revoke_invite(state: RwSignal<AppState>, token: String, player: PlayerId) {
    match http::delete::<endpoint::RosterRevokeInvite>(
        &endpoint::RosterRevokeInvite::path(player),
        &token,
    )
    .await
    {
        Ok(()) => {
            if active(state, &token) {
                state.update(|state| {
                    clear_shown_invite(state, player);
                    state.status = "invite revoked".to_owned();
                });
                load_roster(state, token).await;
            }
        }
        Err(error) => roster_error(state, &token, &error),
    }
    state.update(|state| state.roster_busy = false);
}

pub(super) async fn remove_roster_entry(
    state: RwSignal<AppState>,
    token: String,
    player: PlayerId,
) {
    match http::delete::<endpoint::RosterRemove>(&endpoint::RosterRemove::path(player), &token)
        .await
    {
        Ok(()) => {
            if active(state, &token) {
                state.update(|state| {
                    clear_shown_invite(state, player);
                    state.status = "seat removed".to_owned();
                });
                load_roster(state, token.clone()).await;
                refresh_campaign(state, token).await;
            }
        }
        Err(error) => roster_error(state, &token, &error),
    }
    state.update(|state| state.roster_busy = false);
}

/// Drops the displayed invite only when it belongs to the changed seat.
pub(super) fn clear_shown_invite(state: &mut AppState, player: PlayerId) {
    if state
        .invite
        .as_ref()
        .is_some_and(|invite| invite.player == player)
    {
        state.invite = None;
        state.invite_copy_failed = false;
    }
}

/// Whether the displayed one-time link belongs to a seat other than `player`.
pub(super) fn invite_belongs_to_other_seat(state: &AppState, player: PlayerId) -> bool {
    state
        .invite
        .as_ref()
        .is_some_and(|invite| invite.player != player)
}

/// Sends a roster failure to the session handler, closing admin controls when
/// the server says this token is not a DM.
pub(super) fn roster_error(state: RwSignal<AppState>, token: &str, error: &WebError) {
    if !active(state, token) {
        return;
    }
    if matches!(error, WebError::Status { status: 403, .. }) {
        state.update(|state| {
            state.roster = None;
            state.show_roster = false;
            state.fail("only the DM can administer the roster".to_owned());
        });
    } else {
        handle_error(state, token, error);
    }
}

/// Copies an invite URL, keeping the readonly field as the fallback.
///
/// `navigator.clipboard` is absent outside a secure context, so a LAN
/// `http://` page must take the fallback without calling into it.
pub(super) fn copy_invite(state: RwSignal<AppState>, url: String) {
    let Some(token) = state.get().token else {
        return;
    };
    let Some(window) = window() else {
        mark_copy_failed(state, &token);
        return;
    };
    if !window.is_secure_context() {
        mark_copy_failed(state, &token);
        return;
    }
    spawn_local(async move {
        let clipboard = window.navigator().clipboard();
        match JsFuture::from(clipboard.write_text(&url)).await {
            Ok(_) => {
                if active(state, &token) {
                    state.update(|state| {
                        state.invite_copy_failed = false;
                        state.status = "invite link copied".to_owned();
                    });
                }
            }
            Err(_) => mark_copy_failed(state, &token),
        }
    });
}

/// Points the user at the readonly field when the clipboard is unavailable.
pub(super) fn mark_copy_failed(state: RwSignal<AppState>, token: &str) {
    if !active(state, token) {
        return;
    }
    state.update(|state| {
        state.invite_copy_failed = true;
        state.status = "copy failed; select the link and copy it".to_owned();
    });
}
