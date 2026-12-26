//! Commands and reads that update the shared state.

use leptos::prelude::*;
use localtt_core::types::{EntityId, PlayerId, RefId, RulesetId};
use localtt_protocol::{
    CommandDto,
    CommandOutcomeDto,
    EntityViewBodyDto,
    FeedEntryViewDto,
    endpoint::{self, Endpoint as _},
};
use wasm_bindgen_futures::spawn_local;

use super::{
    session::{active, handle_error},
    state::{AppState, DebugLevel},
};
use crate::http::{self, WebError};

pub(super) fn session_context(state: RwSignal<AppState>) -> Option<(PlayerId, RulesetId)> {
    state.with(|state| {
        state
            .campaign
            .as_ref()
            .map(|campaign| (campaign.viewer, campaign.default_ruleset.clone()))
    })
}

/// Runs one command and folds its outcome into the state.
pub(super) fn execute_command(state: RwSignal<AppState>, command: CommandDto) {
    execute_command_then(state, command, || {});
}

/// Runs one command and calls `on_applied` once the server accepted it.
///
/// Forms keep their draft while the command is in flight and after a refusal,
/// so `on_applied` is where a form resets itself.
pub(super) fn execute_command_then(
    state: RwSignal<AppState>,
    command: CommandDto,
    on_applied: impl FnOnce() + 'static,
) {
    if state.with(|state| state.busy) {
        return;
    }
    let Some(token) = state.with(|state| state.token.clone()) else {
        state.update(|state| state.fail("the session is not connected"));
        return;
    };
    state.update(|state| {
        state.busy = true;
        state.status = "working".to_owned();
        state.error = None;
    });
    spawn_local(async move {
        match http::post::<endpoint::Commands>(endpoint::Commands::ROUTE, &token, &command).await {
            Ok(outcome) => {
                if !active(state, &token) {
                    return;
                }
                let events = outcome.executed.events.len();
                let selected = apply_outcome(state, outcome);
                on_applied();
                state.update(|state| {
                    state.busy = false;
                    state.note(format!("command applied ({events} events)"));
                });
                if let Some(id) = selected {
                    spawn_local(load_detail(state, token, id));
                }
            }
            Err(error) => {
                if active(state, &token) {
                    state.update(|state| {
                        state.busy = false;
                        state.status = "ready".to_owned();
                    });
                    handle_error(state, &token, &error);
                }
            }
        }
    });
}

pub(super) fn apply_outcome(
    state: RwSignal<AppState>,
    outcome: CommandOutcomeDto,
) -> Option<EntityId> {
    let CommandOutcomeDto {
        executed,
        views,
        campaign,
        feed,
    } = outcome;
    let warnings = executed
        .warnings
        .iter()
        .map(|warning| warning.message.clone())
        .collect::<Vec<_>>();
    let mut created = Vec::new();
    state.update(|state| {
        for view in views {
            let id = view.id;
            if state.upsert_entity(view) {
                created.push(id);
            }
        }
        if let Some(campaign) = campaign {
            if let Some(health) = state.health.as_mut() {
                health.clock = campaign.clock;
            }
            state.campaign = Some(campaign);
        }
        merge_feed(state, feed);
        state.error = None;
        state.status = if warnings.is_empty() {
            "updated".to_owned()
        } else {
            format!("warning: {}", warnings.join(" / "))
        };
    });

    if let Some(id) = created.first().copied() {
        state.update(|state| state.selected = Some(id));
        Some(id)
    } else {
        state.with(|state| state.selected)
    }
}

pub(super) fn merge_feed(state: &mut AppState, entries: Vec<FeedEntryViewDto>) {
    for entry in entries {
        if !state.feed.iter().any(|known| known.id == entry.id) {
            state.feed.push(entry);
        }
    }
    state.feed.sort_by_key(|entry| entry.id.get());
}

pub(super) fn save_campaign(state: RwSignal<AppState>) {
    if state.with(|state| state.busy) {
        return;
    }
    let Some(token) = state.with(|state| state.token.clone()) else {
        return;
    };
    state.update(|state| {
        state.busy = true;
        state.status = "saving".to_owned();
        state.error = None;
    });
    spawn_local(async move {
        match http::post_empty::<endpoint::SaveCampaign>(endpoint::SaveCampaign::ROUTE, &token)
            .await
        {
            Ok(()) => {
                if active(state, &token) {
                    state.update(|state| {
                        state.busy = false;
                        state.status = "saved".to_owned();
                        state.note("campaign saved");
                    });
                }
            }
            Err(error) => {
                if active(state, &token) {
                    state.update(|state| {
                        state.busy = false;
                        state.status = "ready".to_owned();
                    });
                    handle_error(state, &token, &error);
                }
            }
        }
    });
}

pub(super) async fn load_detail(state: RwSignal<AppState>, token: String, id: EntityId) {
    let view = match http::get::<endpoint::EntityDetail>(&endpoint::EntityDetail::path(id), &token)
        .await
    {
        Ok(view) => view,
        Err(error) => {
            handle_error(state, &token, &error);
            return;
        }
    };
    if !active(state, &token) || state.with(|state| state.selected) != Some(id) {
        return;
    }
    let is_statblock = matches!(view.body, Some(EntityViewBodyDto::Statblock(_)));
    state.update(|state| {
        state.upsert_entity(view);
    });
    if !is_statblock {
        return;
    }
    match http::get::<endpoint::EntitySheet>(&endpoint::EntitySheet::path(id), &token).await {
        Ok(sheet) => {
            if active(state, &token) && state.with(|state| state.selected) == Some(id) {
                state.update(|state| state.upsert_sheet(sheet));
            }
        }
        Err(error) => {
            handle_error(state, &token, &error);
        }
    }
}

pub(super) fn select_entity(state: RwSignal<AppState>, id: EntityId) {
    let Some(token) = state.with(|state| state.token.clone()) else {
        return;
    };
    state.update(|state| {
        state.selected = Some(id);
        state.error = None;
    });
    spawn_local(load_detail(state, token, id));
}

pub(super) async fn search_content(state: RwSignal<AppState>, token: String, query: String) {
    match http::get::<endpoint::ReferenceSearch>(
        &endpoint::ReferenceSearch::path(&query, None, 20),
        &token,
    )
    .await
    {
        Ok(results) => {
            if active(state, &token) {
                state.update(|state| state.search_results = results);
            }
        }
        Err(error) => {
            handle_error(state, &token, &error);
        }
    }
}

pub(super) fn open_content(state: RwSignal<AppState>, id: RefId) {
    let Some(token) = state.with(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        match http::get::<endpoint::ReferenceEntry>(&endpoint::ReferenceEntry::path(&id), &token)
            .await
        {
            Ok(entry) => {
                if active(state, &token) {
                    state.update(|state| state.content = Some(entry));
                }
            }
            Err(error) => {
                handle_error(state, &token, &error);
            }
        }
    });
}

pub(super) async fn refresh_entities(state: RwSignal<AppState>, token: String) {
    match http::get::<endpoint::Entities>(endpoint::Entities::ROUTE, &token).await {
        Ok(entities) => {
            if !active(state, &token) {
                return;
            }
            state.update(|state| state.replace_entities(entities));
        }
        Err(error) => {
            handle_error(state, &token, &error);
        }
    }
}

pub(super) async fn refresh_campaign(state: RwSignal<AppState>, token: String) {
    let result = async {
        let health = http::get::<endpoint::Health>(endpoint::Health::ROUTE, &token).await?;
        let campaign = http::get::<endpoint::Campaign>(endpoint::Campaign::ROUTE, &token).await?;
        Ok::<_, WebError>((health, campaign))
    }
    .await;
    match result {
        Ok((health, campaign)) => {
            if !active(state, &token) {
                return;
            }
            let clock_moved = state.with(|state| state.campaign.as_ref().map(|known| known.clock))
                != Some(campaign.clock);
            state.update(|state| {
                state.health = Some(health);
                state.campaign = Some(campaign);
            });
            // A clock move can expire statuses, which changes derived values
            // without touching the entity.
            if clock_moved && let Some(id) = state.with(|state| state.selected) {
                load_detail(state, token, id).await;
            }
        }
        Err(error) => {
            handle_error(state, &token, &error);
        }
    }
}

pub(super) async fn load_diagnostics(state: RwSignal<AppState>, token: String) {
    match http::get::<endpoint::Diagnostics>(endpoint::Diagnostics::ROUTE, &token).await {
        Ok(diagnostics) => {
            if active(state, &token) {
                state.update(|state| {
                    state.diagnostics = Some(diagnostics);
                    state.note("diagnostics refreshed");
                });
            }
        }
        Err(error) => {
            if error.session_notice().is_some() {
                handle_error(state, &token, &error);
            } else if active(state, &token) {
                state.update(|state| {
                    state.diagnostics = None;
                    state.record_debug(
                        DebugLevel::Error,
                        format!("diagnostics unavailable: {error}"),
                    );
                });
            }
        }
    }
}

pub(super) async fn refresh_feed(state: RwSignal<AppState>, token: String) {
    let after = state.with(|state| state.feed.last().map(|entry| entry.id));
    match http::get::<endpoint::Feed>(&endpoint::Feed::path(after, 100), &token).await {
        Ok(page) => {
            if active(state, &token) {
                state.update(|state| {
                    state.feed_trimmed_before = page.trimmed_before;
                    if after.is_none() {
                        state.feed = page.entries;
                    } else {
                        merge_feed(state, page.entries);
                    }
                });
            }
        }
        Err(error) => {
            handle_error(state, &token, &error);
        }
    }
}
