//! Commands and reads that update the shared state.

use std::collections::BTreeSet;

use leptos::prelude::*;
use localtt_core::types::{EntityId, PlayerId, RefId, RulesetId};
use localtt_protocol::{
    CharacterDraftDto,
    CommandDto,
    CommandOutcomeDto,
    ContentEntryDto,
    ContentKindDto,
    ContentSummaryDto,
    EntityViewBodyDto,
    EventDto,
    FeedEntryViewDto,
    ImportedSheetDto,
    LeftOutDto,
    NewCharacterDto,
    SpellSummaryDto,
    UpdateCharacterRequest,
    endpoint::{self, Endpoint as _, EntityExport, entity_pdf_path},
};
use wasm_bindgen_futures::spawn_local;

use super::{
    effects::refresh_effects,
    session::{active, handle_error},
    state::{AppState, DebugLevel, is_thing},
    talk::{inspect_chat, refresh_chat},
};
use crate::{
    http::{self, WebError},
    url::{Place, Screen},
};

pub(super) fn session_context(state: RwSignal<AppState>) -> Option<(PlayerId, RulesetId)> {
    state.with(|state| {
        state
            .campaign
            .as_ref()
            .map(|campaign| (campaign.viewer, campaign.default_ruleset.clone()))
    })
}

/// What one accepted command produced.
pub(super) struct Applied {
    /// The feed entries it appended.
    pub(super) feed: Vec<FeedEntryViewDto>,
    /// The documents it created or changed.
    changed: Vec<EntityId>,
}

impl Applied {
    /// The first document that was not `known` when the command was sent.
    ///
    /// The live connection reports a new document too, and can be faster than
    /// the answer, so what is known by now says nothing.
    pub(super) fn created(&self, known: &BTreeSet<EntityId>) -> Option<EntityId> {
        let mut changed = self.changed.iter();
        changed.find(|id| !known.contains(id)).copied()
    }
}

/// Why a running task stopped early.
pub(super) enum Stop {
    /// The credential changed hands; its results no longer matter.
    SessionEnded,
    /// The server refused a command or could not be reached.
    Failed(WebError),
}

impl From<WebError> for Stop {
    fn from(error: WebError) -> Self {
        Self::Failed(error)
    }
}

/// A connection that sends commands for one busy period.
pub(super) struct Sender {
    state: RwSignal<AppState>,
    token: String,
}

impl Sender {
    /// Sends one command and folds its outcome into the state.
    pub(super) async fn send(&self, command: &CommandDto) -> Result<Applied, Stop> {
        let state = self.state;
        let outcome =
            http::post::<endpoint::Commands>(endpoint::Commands::ROUTE, &self.token, command).await;
        let (applied, events) = self.take(outcome)?;
        state.update(|state| {
            if let CommandDto::ApplyDamage { entity, amount, .. } = command
                && *amount > 0
                && state.is_concentrating(*entity)
            {
                state.prompt_concentration(*entity, *amount);
            }
            if let CommandDto::SettleEffect { results, .. } = command {
                let hit = results.iter().filter(|result| result.damage > 0);
                let hit: Vec<_> = hit
                    .filter(|result| state.is_concentrating(result.entity))
                    .collect();
                for result in hit {
                    state.prompt_concentration(result.entity, result.damage);
                }
            }
            state.note(format!("command applied ({events} events)"));
        });
        if matches!(command, CommandDto::Say { .. }) {
            refresh_chat(state, self.token.clone()).await;
            if !active(state, &self.token) {
                return Err(Stop::SessionEnded);
            }
        }
        if is_about_effects(command) {
            refresh_effects(state, self.token.clone()).await;
            if !active(state, &self.token) {
                return Err(Stop::SessionEnded);
            }
        }
        Ok(applied)
    }

    /// Attaches a file to a document and folds the outcome into the state.
    pub(super) async fn upload(&self, entity: EntityId, file: &web_sys::File) -> Result<(), Stop> {
        let path = endpoint::attach_file_path(entity, &file.name());
        self.take(http::upload(&path, &self.token, file).await)?;
        Ok(())
    }

    /// Fetches the PDF of a character, and what it leaves out.
    pub(super) async fn character_pdf(
        &self,
        id: EntityId,
    ) -> Result<(http::FileUrl, LeftOutDto), Stop> {
        let left_out = http::get::<EntityExport>(&EntityExport::path(id), &self.token).await?;
        let pdf = http::file(&entity_pdf_path(id), &self.token).await?;
        if !active(self.state, &self.token) {
            return Err(Stop::SessionEnded);
        }
        Ok((pdf, left_out))
    }

    /// Reads a filled-in character sheet; `None` for any other file.
    pub(super) async fn read_sheet(
        &self,
        file: &web_sys::File,
    ) -> Result<Option<ImportedSheetDto>, Stop> {
        let read = http::upload(endpoint::IMPORT_SHEET_ROUTE, &self.token, file).await;
        if !active(self.state, &self.token) {
            return Err(Stop::SessionEnded);
        }
        Ok(read?)
    }

    /// Updates a character from a PDF and folds the outcome into the state.
    pub(super) async fn update_character(
        &self,
        entity: EntityId,
        request: &UpdateCharacterRequest,
    ) -> Result<(), Stop> {
        let path = endpoint::EntityUpdate::path(entity);
        let updated = http::post::<endpoint::EntityUpdate>(&path, &self.token, request).await;
        self.take(updated)?;
        Ok(())
    }

    /// Makes a character of the choices, without storing it.
    pub(super) async fn draft_character(
        &self,
        choices: &NewCharacterDto,
    ) -> Result<CharacterDraftDto, Stop> {
        let route = endpoint::CharacterDraft::ROUTE;
        let made = http::post::<endpoint::CharacterDraft>(route, &self.token, choices).await;
        if !active(self.state, &self.token) {
            return Err(Stop::SessionEnded);
        }
        Ok(made?)
    }

    /// Folds an answer into the state, with the number of events it had.
    fn take(
        &self,
        outcome: Result<CommandOutcomeDto, http::WebError>,
    ) -> Result<(Applied, usize), Stop> {
        if !active(self.state, &self.token) {
            return Err(Stop::SessionEnded);
        }
        let outcome = outcome?;
        let events = outcome.executed.events.len();
        Ok((apply_outcome(self.state, outcome), events))
    }
}

/// Whether a command changes the effects that wait, so the next step of a form
/// has to see them.
const fn is_about_effects(command: &CommandDto) -> bool {
    matches!(
        command,
        CommandDto::ProposeEffect { .. }
            | CommandDto::AnswerEffect { .. }
            | CommandDto::JudgeEffect { .. }
            | CommandDto::AimEffect { .. }
            | CommandDto::ExtendEffect { .. }
            | CommandDto::SettleEffect { .. }
            | CommandDto::WithdrawEffect { .. }
    )
}

/// Runs `task` as the one busy period of the session.
///
/// Commands sent by the task are applied one by one, so those before a refusal
/// stay applied. The derived sheets are refreshed once at the end.
pub(super) fn run_task<F, Fut>(state: RwSignal<AppState>, task: F)
where
    F: FnOnce(Sender) -> Fut + 'static,
    Fut: Future<Output = Result<(), Stop>> + 'static,
{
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
        let result = task(Sender {
            state,
            token: token.clone(),
        })
        .await;
        if matches!(result, Err(Stop::SessionEnded)) || !active(state, &token) {
            return;
        }
        state.update(|state| state.busy = false);
        if let Err(Stop::Failed(error)) = result {
            state.update(|state| state.status = "ready".to_owned());
            handle_error(state, &token, &error);
        }
        if let Some(id) = state.with(|state| state.selected) {
            spawn_local(load_detail(state, token.clone(), id));
        }
        refresh_sheets(state, token).await;
    });
}

/// Runs one command and folds its outcome into the state.
pub(super) fn execute_command(state: RwSignal<AppState>, command: CommandDto) {
    execute_command_then(state, command, || {});
}

/// Runs one command and calls `on_applied` once the server accepted it.
///
/// Forms keep their draft while the command is in flight and after a refusal,
/// so `on_applied` is where a form resets itself. An entity the command
/// created is opened.
pub(super) fn execute_command_then(
    state: RwSignal<AppState>,
    command: CommandDto,
    on_applied: impl FnOnce() + 'static,
) {
    run_task(state, move |sender| async move {
        let known = state.with_untracked(|state| {
            let entities = state.entities.iter();
            entities.map(|entity| entity.id).collect()
        });
        let applied = sender.send(&command).await?;
        if let Some(id) = applied.created(&known) {
            state.update(|state| state.open(id));
        }
        on_applied();
        Ok(())
    });
}

/// Deletes documents for good, one after another.
pub(super) fn delete_entities(state: RwSignal<AppState>, ids: Vec<EntityId>) {
    run_task(state, move |sender| async move {
        for entity in ids {
            sender
                .send(&CommandDto::DeleteEntity {
                    entity,
                    expected_rev: None,
                })
                .await?;
        }
        Ok(())
    });
}

/// Folds one command outcome into the state.
pub(super) fn apply_outcome(state: RwSignal<AppState>, outcome: CommandOutcomeDto) -> Applied {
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
    let changed = views.iter().map(|view| view.id).collect();
    let appended = feed.clone();
    state.update(|state| {
        for event in &executed.events {
            if let EventDto::EntityRemoved { id } = event {
                state.forget_entity(*id);
            }
        }
        for view in views {
            state.upsert_entity(view);
        }
        if let Some(campaign) = campaign {
            state.set_campaign(campaign);
        }
        merge_feed(state, feed);
        state.error = None;
        state.status = if warnings.is_empty() {
            "updated".to_owned()
        } else {
            format!("warning: {}", warnings.join(" / "))
        };
    });
    Applied {
        feed: appended,
        changed,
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
    if !active(state, &token) || !state.with(|state| state.is_open(id)) {
        return;
    }
    let is_statblock =
        view.kind.is_creature() && matches!(view.body, Some(EntityViewBodyDto::Statblock(_)));
    state.update(|state| {
        state.upsert_entity(view);
    });
    if !is_statblock {
        return;
    }
    match http::get::<endpoint::EntitySheet>(&endpoint::EntitySheet::path(id), &token).await {
        Ok(sheet) => {
            if active(state, &token) && state.with(|state| state.is_open(id)) {
                state.update(|state| state.upsert_sheet(sheet));
            }
        }
        Err(error) => {
            handle_error(state, &token, &error);
        }
    }
}

/// Loads every missing or outdated sheet, one after another.
///
/// Only the DM's overview shows derived values of entities that are not open.
pub(super) async fn refresh_sheets(state: RwSignal<AppState>, token: String) {
    if !state.with(|state| state.is_dm() && !state.sheets_loading) {
        return;
    }
    state.update(|state| state.sheets_loading = true);
    while let Some(id) = state.with(AppState::next_stale_sheet) {
        let sheet =
            http::get::<endpoint::EntitySheet>(&endpoint::EntitySheet::path(id), &token).await;
        if !active(state, &token) {
            return;
        }
        match sheet {
            Ok(sheet) => state.update(|state| state.upsert_sheet(sheet)),
            Err(error) => {
                handle_error(state, &token, &error);
                break;
            }
        }
    }
    state.update(|state| state.sheets_loading = false);
}

pub(super) fn select_entity(state: RwSignal<AppState>, id: EntityId) {
    let Some(token) = state.with(|state| state.token.clone()) else {
        return;
    };
    state.update(|state| {
        state.open(id);
        state.error = None;
    });
    spawn_local(load_detail(state, token, id));
}

/// Searches one kind of entry by its name and text.
pub(super) fn search_kind(
    state: RwSignal<AppState>,
    query: String,
    kind: ContentKindDto,
    on_results: impl FnOnce(Vec<ContentSummaryDto>) + 'static,
) {
    let Some(token) = state.with(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        let path = endpoint::ReferenceSearch::path(&query, Some(kind), 20);
        match http::get::<endpoint::ReferenceSearch>(&path, &token).await {
            Ok(results) if active(state, &token) => on_results(results),
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Loads one reference entry for a form.
pub(super) fn load_content(
    state: RwSignal<AppState>,
    id: RefId,
    on_entry: impl FnOnce(ContentEntryDto) + 'static,
) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        match http::get::<endpoint::ReferenceEntry>(&endpoint::ReferenceEntry::path(&id), &token)
            .await
        {
            Ok(entry) if active(state, &token) => on_entry(entry),
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Loads every spell with its level and classes, for a form.
pub(super) fn load_spells(
    state: RwSignal<AppState>,
    on_spells: impl FnOnce(Vec<SpellSummaryDto>) + 'static,
) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        match http::get::<endpoint::ReferenceSpells>(endpoint::ReferenceSpells::ROUTE, &token).await
        {
            Ok(spells) if active(state, &token) => on_spells(spells),
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Opens an entry on the reference screen.
pub(super) fn open_content(state: RwSignal<AppState>, id: RefId) {
    state.update(|state| {
        state.go(Screen::Reference);
        state.reading = Some(id.clone());
        state.content = None;
    });
    load_content(state, id.clone(), move |entry| {
        state.update(|state| {
            if state.reading.as_ref() == Some(&id) {
                state.content = Some(entry);
            }
        });
    });
}

/// Goes to an address, as far as this person can still see what it names.
pub(super) fn visit(state: RwSignal<AppState>, place: &Place) {
    if state.with_untracked(|state| state.campaign.is_none()) {
        return;
    }
    let document = |papers: bool| {
        let id = place.open.clone()?;
        let id = serde_json::from_value::<EntityId>(id.into()).ok()?;
        state.with_untracked(|state| {
            state
                .entity(id)
                .is_some_and(|entity| is_thing(entity.kind) == papers)
                .then_some(id)
        })
    };
    match place.screen {
        Screen::Home => {
            let id = document(false).or_else(|| {
                state
                    .with_untracked(|state| (!state.is_dm()).then(|| state.first_sheet()).flatten())
            });
            state.update(|state| state.go(Screen::Home));
            match id {
                Some(id) => select_entity(state, id),
                None => state.update(|state| state.selected = None),
            }
        }
        Screen::Papers => match document(true) {
            Some(id) => select_entity(state, id),
            None => state.update(|state| {
                state.go(Screen::Papers);
                state.selected = None;
            }),
        },
        Screen::Reference => {
            let id = place.open.as_deref().and_then(|id| RefId::parse(id).ok());
            match id {
                Some(id) if state.with_untracked(|state| state.reading.as_ref() == Some(&id)) => {
                    state.update(|state| state.go(Screen::Reference));
                }
                Some(id) => open_content(state, id),
                None => state.update(|state| {
                    state.go(Screen::Reference);
                    state.close();
                }),
            }
        }
        Screen::Talk | Screen::Log => state.update(|state| state.go(place.screen)),
    }
}

pub(super) async fn refresh_entities(state: RwSignal<AppState>, token: String) {
    match http::get::<endpoint::Entities>(endpoint::Entities::ROUTE, &token).await {
        Ok(entities) => {
            if !active(state, &token) {
                return;
            }
            state.update(|state| state.replace_entities(entities));
            refresh_sheets(state, token).await;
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
            let clock_moved = state.with(|state| {
                state.campaign.as_ref().is_none_or(|known| {
                    known.clock != campaign.clock || known.groups != campaign.groups
                })
            });
            state.update(|state| {
                state.health = Some(health);
                state.set_campaign(campaign);
            });
            // A clock move can expire statuses, which changes derived values
            // without touching the entity.
            if clock_moved {
                if let Some(id) = state.with(|state| state.selected) {
                    load_detail(state, token.clone(), id).await;
                }
                refresh_sheets(state, token).await;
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
                inspect_chat(state, false);
                load_tool_calls(state, token).await;
            }
        }
        Err(error) => {
            if error.session_notice().is_some() {
                handle_error(state, &token, &error);
            } else if active(state, &token) {
                state.update(|state| {
                    state.diagnostics = None;
                    state.inspection = None;
                    state.tool_calls.clear();
                    state.record_debug(
                        DebugLevel::Error,
                        format!("diagnostics unavailable: {error}"),
                    );
                });
            }
        }
    }
}

/// Loads the tool calls of agents. A server without a door for them has none.
async fn load_tool_calls(state: RwSignal<AppState>, token: String) {
    let calls = http::get::<endpoint::ToolCalls>(endpoint::ToolCalls::ROUTE, &token).await;
    if !active(state, &token) {
        return;
    }
    match calls {
        Err(error) if error.session_notice().is_some() => handle_error(state, &token, &error),
        calls => state.update(|state| state.tool_calls = calls.unwrap_or_default()),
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
