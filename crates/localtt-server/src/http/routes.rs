//! REST handlers and the WebSocket upgrade route (`docs/architecture.md` section 6).

use std::{path::PathBuf, time::Duration};

#[cfg(feature = "mcp")]
use axum::routing::post_service;
use axum::{
    Json,
    Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit,
        Extension,
        FromRequest,
        Path,
        Query,
        Request,
        State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::{
        HeaderMap,
        HeaderName,
        HeaderValue,
        Method,
        StatusCode,
        header::{
            AUTHORIZATION,
            CACHE_CONTROL,
            CONTENT_DISPOSITION,
            CONTENT_TYPE,
            HOST,
            ORIGIN,
            REFERRER_POLICY,
            X_CONTENT_TYPE_OPTIONS,
            X_FRAME_OPTIONS,
        },
    },
    middleware,
    response::{IntoResponse, Response},
    routing::{any, delete, get, post},
};
use localtt_adapter::reference::{PackSelection, import::draft};
use localtt_core::types::{
    ChatMessageId,
    EntityId,
    EntityKind,
    FeedEntryId,
    FileId,
    PlayerId,
    RefId,
    Role,
};
use localtt_engine::{commands::Command, content::ContentKind};
use serde::Deserialize;
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};
use uuid::Uuid;

use super::{
    ApiState,
    ErrorResponse,
    MAX_BODY_BYTES,
    auth::authorize,
    csp,
    request_id::{REQUEST_ID_HEADER, correlate},
    ws,
};
use crate::{
    app::ContentQuery,
    identity::{InviteSite, Viewer, create_invite, reissue_invite, revoke_invite},
    protocol::{
        CampaignViewDto,
        CastDto,
        CastPlanDto,
        CatalogEntryDto,
        CharacterDraftDto,
        CharacterUpdateDto,
        ChatCursorDto,
        ChatPageDto,
        CommandDto,
        CommandOutcomeDto,
        ContentEntryDto,
        ContentSummaryDto,
        CreateRosterEntryRequest,
        DiagnosticsDto,
        DraftRequestDto,
        EffectViewDto,
        EntityViewDto,
        EntryFileDto,
        ErrorResponse as ProtocolErrorResponse,
        FeedPageDto,
        HealthDto,
        ImportedSheetDto,
        InviteDto,
        KeepEntryDto,
        KeptEntryDto,
        LeftOutDto,
        LevelUpDto,
        LevelUpPlanDto,
        MergePlanDto,
        NewCharacterDto,
        PackChoiceDto,
        PackDto,
        PacksDto,
        RosterAdminEntryDto,
        SheetCheckDto,
        SheetViewDto,
        SourceInfoDto,
        SpellSummaryDto,
        UpdateCharacterRequest,
        UpdateOfferDto,
        endpoint::{
            Campaign,
            CharacterDraft,
            Chat,
            ChatInspection,
            Commands,
            Diagnostics,
            DraftEntry,
            ENTITY_FILE_ROUTE,
            ENTITY_FILES_ROUTE,
            ENTITY_PDF_ROUTE,
            Effects,
            Endpoint,
            Entities,
            EntityCastPlan,
            EntityCheck,
            EntityDetail,
            EntityExport,
            EntityLevelUp,
            EntitySheet,
            EntityUpdate,
            EntityUpdatePlan,
            EntryFile,
            Feed,
            Health,
            IMPORT_SHEET_ROUTE,
            KeepEntry,
            MAX_FILE_BYTES,
            Packs as PacksEndpoint,
            REFERENCE_FILE_ROUTE,
            ReferenceBrowse,
            ReferenceEntry,
            ReferenceSearch,
            ReferenceSources,
            ReferenceSpells,
            RosterList,
            RosterReissueInvite,
            RosterRemove,
            SaveCampaign,
            WS_ROUTE,
        },
    },
    shelf::{NewEntry, Packs},
};
#[cfg(feature = "mcp")]
use crate::{
    mcp::{MCP_ROUTE, Table, mark_agent},
    protocol::{ToolCallDto, endpoint::ToolCalls},
};

/// The largest update from a file, in bytes. It holds two versions of a
/// character, which a character file limits to a little less.
const MAX_UPDATE_BYTES: usize = 5 * 1024 * 1024;

/// Builds the authenticated API router; the listener and tests share this shape.
pub(crate) fn router(state: ApiState) -> Router {
    api_router(state)
}

/// Builds the API router plus the unauthenticated browser shell and assets.
///
/// API and WebSocket routes stay behind the auth middleware. Unknown `/api`
/// paths are answered as JSON before the SPA fallback can return `index.html`.
pub(crate) fn router_with_web(state: ApiState, web_dir: PathBuf) -> Router {
    let index = web_dir.join("index.html");
    let assets = ServeDir::new(web_dir).fallback(ServeFile::new(&index));
    let policy = csp::Policy::new(index, &state);

    api_router(state)
        .fallback_service(assets)
        .layer(SetResponseHeaderLayer::overriding(
            CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(middleware::from_fn_with_state(policy, csp::protect))
}

fn api_router(state: ApiState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(state.origins.header_values()))
        .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::OPTIONS])
        .allow_headers([AUTHORIZATION, CONTENT_TYPE])
        .expose_headers([HeaderName::from_static(REQUEST_ID_HEADER)])
        .max_age(Duration::from_secs(600));

    let router = Router::new()
        .route(Health::ROUTE, get(health).options(preflight))
        .route(Diagnostics::ROUTE, get(diagnostics).options(preflight))
        .route(Campaign::ROUTE, get(campaign).options(preflight))
        .route(Effects::ROUTE, get(effects).options(preflight))
        .route(SaveCampaign::ROUTE, post(save).options(preflight))
        .route(
            RosterList::ROUTE,
            get(roster).post(create_roster_entry).options(preflight),
        )
        .route(
            RosterReissueInvite::ROUTE,
            post(reissue_roster_invite)
                .delete(revoke_roster_invite)
                .options(preflight),
        )
        .route(
            RosterRemove::ROUTE,
            delete(remove_roster_entry).options(preflight),
        )
        .route(Entities::ROUTE, get(entities).options(preflight))
        .route(EntityDetail::ROUTE, get(entity).options(preflight))
        .route(EntitySheet::ROUTE, get(entity_sheet).options(preflight))
        .route(EntityCheck::ROUTE, get(entity_check).options(preflight))
        .route(EntityExport::ROUTE, get(entity_export).options(preflight))
        .route(ENTITY_PDF_ROUTE, get(entity_pdf).options(preflight))
        .route(EntityCastPlan::ROUTE, post(cast_plan).options(preflight))
        .route(EntityLevelUp::ROUTE, post(level_up_plan).options(preflight))
        .route(
            EntityUpdatePlan::ROUTE,
            post(update_plan)
                .options(preflight)
                .layer(DefaultBodyLimit::max(MAX_UPDATE_BYTES)),
        )
        .route(
            EntityUpdate::ROUTE,
            post(update_character)
                .options(preflight)
                .layer(DefaultBodyLimit::max(MAX_UPDATE_BYTES)),
        )
        .route(
            CharacterDraft::ROUTE,
            post(draft_character).options(preflight),
        )
        .route(
            IMPORT_SHEET_ROUTE,
            post(import_sheet)
                .options(preflight)
                .layer(DefaultBodyLimit::max(MAX_FILE_BYTES)),
        )
        .route(
            ENTITY_FILES_ROUTE,
            post(attach_file)
                .options(preflight)
                .layer(DefaultBodyLimit::max(MAX_FILE_BYTES)),
        )
        .route(ENTITY_FILE_ROUTE, get(attached_file).options(preflight))
        .route(Commands::ROUTE, post(command).options(preflight))
        .route(Feed::ROUTE, get(feed).options(preflight))
        .route(Chat::ROUTE, get(chat).options(preflight))
        .route(ChatInspection::ROUTE, get(inspect_chat).options(preflight))
        .route(
            ReferenceSearch::ROUTE,
            get(reference_search).options(preflight),
        )
        .route(
            ReferenceBrowse::ROUTE,
            get(reference_browse).options(preflight),
        )
        .route(
            ReferenceSpells::ROUTE,
            get(reference_spells).options(preflight),
        )
        .route(
            ReferenceSources::ROUTE,
            get(reference_sources).options(preflight),
        )
        .route(
            PacksEndpoint::ROUTE,
            get(packs).post(choose_packs).options(preflight),
        )
        .route(DraftEntry::ROUTE, post(draft_entry).options(preflight))
        .route(KeepEntry::ROUTE, post(keep_entry).options(preflight))
        .route(EntryFile::ROUTE, get(entry_file).options(preflight))
        .route(REFERENCE_FILE_ROUTE, get(reference_file).options(preflight))
        .route(
            ReferenceEntry::ROUTE,
            get(reference_entry).options(preflight),
        )
        .route("/api", any(api_not_found))
        .route("/api/{*rest}", any(api_not_found))
        .route(WS_ROUTE, get(ws::websocket));
    #[cfg(feature = "mcp")]
    let router = with_agents(router, &state);
    router
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize))
        .layer(cors)
        .layer(middleware::from_fn(correlate))
        .with_state(state)
}

/// Opens the door for agents, if the server is meant to have one.
#[cfg(feature = "mcp")]
fn with_agents(router: Router<ApiState>, state: &ApiState) -> Router<ApiState> {
    let Some(calls) = state.agents.clone() else {
        return router;
    };
    let app = state.app.clone();
    let table = Table::service(app.clone(), calls, state.lan.connect_hosts());
    let mark = middleware::from_fn_with_state(app, mark_agent);
    router
        .route(MCP_ROUTE, post_service(table).layer(mark))
        .route(ToolCalls::ROUTE, get(tool_calls).options(preflight))
}

#[cfg(feature = "mcp")]
async fn tool_calls(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<Vec<ToolCallDto>>, ErrorResponse> {
    require_dm(viewer)?;
    match state.agents {
        Some(calls) if state.diagnostics => Ok(Json(calls.latest())),
        _ => Err(ProtocolErrorResponse::not_found().into()),
    }
}

async fn packs(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<PacksDto>, ErrorResponse> {
    require_dm(viewer)?;
    Ok(Json(packs_dto(state.app.packs())))
}

async fn choose_packs(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    payload: Result<Json<PackChoiceDto>, JsonRejection>,
) -> Result<Json<PacksDto>, ErrorResponse> {
    require_dm(viewer)?;
    let Json(choice) = payload.map_err(json_rejection)?;
    let selection = PackSelection {
        off: choice.off,
        folders: choice.folders.into_iter().map(PathBuf::from).collect(),
    };
    let packs = state
        .app
        .choose_packs(selection)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(packs_dto(packs)))
}

async fn draft_entry(
    Extension(viewer): Extension<Viewer>,
    payload: Result<Json<DraftRequestDto>, JsonRejection>,
) -> Result<Json<EntryFileDto>, ErrorResponse> {
    require_dm(viewer)?;
    let Json(request) = payload.map_err(json_rejection)?;
    let text = draft(request.kind.into(), &request.text);
    let text = text.ok_or_else(ProtocolErrorResponse::malformed)?;
    Ok(Json(EntryFileDto { text }))
}

async fn keep_entry(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    payload: Result<Json<KeepEntryDto>, JsonRejection>,
) -> Result<Json<KeptEntryDto>, ErrorResponse> {
    require_dm(viewer)?;
    let Json(entry) = payload.map_err(json_rejection)?;
    let entry = NewEntry {
        pack: entry.pack,
        kind: entry.kind.into(),
        text: entry.text,
        instead: entry.instead,
    };
    let kept = state.app.keep_entry(entry).await;
    Ok(Json(match kept.map_err(ErrorResponse::from)? {
        Ok(id) => KeptEntryDto {
            id: Some(id),
            problem: None,
        },
        Err(problem) => KeptEntryDto {
            id: None,
            problem: Some(problem),
        },
    }))
}

async fn entry_file(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<EntryFileDto>, ErrorResponse> {
    require_dm(viewer)?;
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = RefId::parse(&raw).map_err(|_| ProtocolErrorResponse::malformed())?;
    let text = state
        .app
        .entry_file(id)
        .await
        .map_err(ErrorResponse::from)?;
    let text = text.ok_or_else(ProtocolErrorResponse::not_found)?;
    Ok(Json(EntryFileDto { text }))
}

fn packs_dto(Packs { packs, notes }: Packs) -> PacksDto {
    let packs = packs.into_iter().map(|pack| {
        let (title, license) = pack
            .provenance
            .map(|provenance| (provenance.source, provenance.license))
            .unwrap_or_default();
        PackDto {
            name: pack.name,
            title,
            license,
            about: pack.about,
            origin: pack.origin,
            entries: pack
                .counts
                .into_iter()
                .map(|(kind, count)| (kind.into(), count))
                .collect(),
            folder: pack.folder.map(|folder| folder.display().to_string()),
            used: pack.used,
            by_hand: pack.by_hand,
            problem: pack.problem,
        }
    });
    PacksDto {
        packs: packs.collect(),
        notes,
    }
}

async fn api_not_found() -> ErrorResponse {
    ProtocolErrorResponse::not_found().into()
}

async fn health(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<HealthDto>, ErrorResponse> {
    let campaign = state
        .app
        .campaign(viewer.id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(HealthDto::new(&CampaignViewDto::from(campaign))))
}

async fn diagnostics(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<DiagnosticsDto>, ErrorResponse> {
    require_dm(viewer)?;
    if !state.diagnostics {
        return Err(ProtocolErrorResponse::not_found().into());
    }
    let campaign = state
        .app
        .campaign(viewer.id)
        .await
        .map_err(ErrorResponse::from)?;
    let stats = state.app.stats().await.map_err(ErrorResponse::from)?;
    Ok(Json(DiagnosticsDto::new(
        &CampaignViewDto::from(campaign),
        state.app.uptime().as_secs(),
        stats.into(),
    )))
}

async fn campaign(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<CampaignViewDto>, ErrorResponse> {
    let campaign = state
        .app
        .campaign(viewer.id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(CampaignViewDto::from(campaign)))
}

async fn effects(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<Vec<EffectViewDto>>, ErrorResponse> {
    let effects = state
        .app
        .effects(viewer.id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(effects.into_iter().map(EffectViewDto::from).collect()))
}

async fn save(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<StatusCode, ErrorResponse> {
    require_dm(viewer)?;
    state.app.save().await.map_err(ErrorResponse::from)?;
    Ok(StatusCode::NO_CONTENT)
}

fn require_dm(viewer: Viewer) -> Result<(), ErrorResponse> {
    if viewer.role == Role::Dm {
        Ok(())
    } else {
        Err(ProtocolErrorResponse::forbidden().into())
    }
}

async fn roster(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<Vec<RosterAdminEntryDto>>, ErrorResponse> {
    require_dm(viewer)?;
    let entries = state
        .app
        .roster_admin(viewer.id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(
        entries.into_iter().map(RosterAdminEntryDto::from).collect(),
    ))
}

async fn create_roster_entry(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    headers: HeaderMap,
    payload: Result<Json<CreateRosterEntryRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<InviteDto>), ErrorResponse> {
    require_dm(viewer)?;
    let Json(request) = payload.map_err(json_rejection)?;
    let site = invite_site(&state, &headers);
    let invite = create_invite(&state.app, viewer.id, request.display_name, &site)
        .await
        .map_err(ErrorResponse::from)?;
    Ok((StatusCode::CREATED, Json(invite)))
}

async fn reissue_roster_invite(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    headers: HeaderMap,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<InviteDto>, ErrorResponse> {
    require_dm(viewer)?;
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let player = parse_player_id(&raw)?;
    require_other_seat(&viewer, player)?;
    let site = invite_site(&state, &headers);
    let invite = reissue_invite(&state.app, viewer.id, player, &site)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(invite))
}

async fn revoke_roster_invite(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, ErrorResponse> {
    require_dm(viewer)?;
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let player = parse_player_id(&raw)?;
    require_other_seat(&viewer, player)?;
    revoke_invite(&state.app, viewer.id, player)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_roster_entry(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, ErrorResponse> {
    require_dm(viewer)?;
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let player = parse_player_id(&raw)?;
    state
        .app
        .execute(
            viewer.id,
            Command::RemovePlayer {
                player,
                reassign_to: viewer.id,
            },
        )
        .await
        .map_err(ErrorResponse::from)?;
    Ok(StatusCode::NO_CONTENT)
}

fn require_other_seat(viewer: &Viewer, player: PlayerId) -> Result<(), ErrorResponse> {
    if viewer.id == player {
        Err(ProtocolErrorResponse::forbidden().into())
    } else {
        Ok(())
    }
}

fn parse_player_id(raw: &str) -> Result<PlayerId, ErrorResponse> {
    Uuid::parse_str(raw)
        .map(PlayerId::from_uuid)
        .map_err(|_| ProtocolErrorResponse::malformed().into())
}

/// What this request reveals about where invite links should point.
///
/// An `Origin` only counts when the origin policy allows it.
fn invite_site<'a>(state: &'a ApiState, headers: &'a HeaderMap) -> InviteSite<'a> {
    InviteSite {
        lan: &state.lan,
        bound: state.bound,
        origin: headers
            .get(ORIGIN)
            .and_then(|value| value.to_str().ok())
            .filter(|origin| state.origins.allows(origin)),
        host: headers.get(HOST).and_then(|value| value.to_str().ok()),
    }
}

async fn preflight() -> StatusCode {
    StatusCode::NO_CONTENT
}

#[derive(Debug, Deserialize)]
struct EntityQuery {
    kind: Option<String>,
}

async fn entities(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    query: Result<Query<EntityQuery>, QueryRejection>,
) -> Result<Json<Vec<EntityViewDto>>, ErrorResponse> {
    let Query(query) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let kind = query.kind.as_deref().map(parse_entity_kind).transpose()?;
    let entities = state
        .app
        .list_entities(viewer.id)
        .await
        .map_err(ErrorResponse::from)?;
    let entities = match kind {
        Some(kind) => entities
            .into_iter()
            .filter(|entity| entity.kind == kind)
            .collect(),
        None => entities,
    };
    Ok(Json(
        entities.into_iter().map(EntityViewDto::from).collect(),
    ))
}

async fn entity(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<EntityViewDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let view = state
        .app
        .get_entity(viewer.id, id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(EntityViewDto::from(view)))
}

async fn entity_sheet(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<SheetViewDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let sheet = state
        .app
        .sheet(viewer.id, id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(SheetViewDto::from(sheet)))
}

async fn entity_check(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<SheetCheckDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let check = state
        .app
        .check(viewer.id, id)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(SheetCheckDto::from(check)))
}

async fn cast_plan(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
    payload: Result<Json<CastDto>, JsonRejection>,
) -> Result<Json<CastPlanDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let Json(cast) = payload.map_err(json_rejection)?;
    let plan = state
        .app
        .cast_plan(viewer.id, id, cast.spell)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(CastPlanDto::from(plan)))
}

async fn level_up_plan(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
    payload: Result<Json<LevelUpDto>, JsonRejection>,
) -> Result<Json<LevelUpPlanDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let Json(choices) = payload.map_err(json_rejection)?;
    let plan = state
        .app
        .level_up_plan(viewer.id, id, choices.into())
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(LevelUpPlanDto::from(plan)))
}

async fn update_plan(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
    payload: Result<Json<CharacterUpdateDto>, JsonRejection>,
) -> Result<Json<MergePlanDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let Json(update) = payload.map_err(json_rejection)?;
    let plan = state
        .app
        .update_plan(viewer.id, id, update.into())
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(plan.into()))
}

async fn update_character(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
    payload: Result<Json<UpdateCharacterRequest>, JsonRejection>,
) -> Result<Json<CommandOutcomeDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = parse_entity_id(&raw)?;
    let Json(request) = payload.map_err(json_rejection)?;
    let outcome = state
        .app
        .update_character(
            viewer.id,
            id,
            request.update.into(),
            request.exported_at,
            request.expected_rev,
        )
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(outcome.into()))
}

async fn draft_character(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    payload: Result<Json<NewCharacterDto>, JsonRejection>,
) -> Result<Json<CharacterDraftDto>, ErrorResponse> {
    let Json(choices) = payload.map_err(json_rejection)?;
    let draft = state
        .app
        .draft_character(viewer.id, viewer.role == Role::Dm, choices.into())
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(draft.into()))
}

async fn command(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    payload: Result<Json<CommandDto>, JsonRejection>,
) -> Result<Json<CommandOutcomeDto>, ErrorResponse> {
    let Json(dto) = payload.map_err(json_rejection)?;
    let command = Command::try_from(dto).map_err(ErrorResponse::from)?;
    let outcome = state
        .app
        .execute(viewer.id, command)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(outcome.into()))
}

#[derive(Debug, Deserialize)]
struct FeedQuery {
    after: Option<String>,
    limit: Option<usize>,
}

async fn feed(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    query: Result<Query<FeedQuery>, QueryRejection>,
) -> Result<Json<FeedPageDto>, ErrorResponse> {
    let Query(query) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let after = query
        .after
        .as_deref()
        .map(parse_feed_entry_id)
        .transpose()?;
    let limit = query.limit.unwrap_or(100).min(500);
    let page = state
        .app
        .feed_after(viewer.id, after, limit)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(FeedPageDto::from(page)))
}

#[derive(Debug, Deserialize)]
pub(super) struct ChatQuery {
    pub(super) after: Option<u64>,
    pub(super) before: Option<u64>,
    pub(super) limit: Option<usize>,
}

impl ChatQuery {
    /// Which messages, and how many of them.
    pub(super) fn page(&self) -> Result<(ChatCursorDto, usize), ProtocolErrorResponse> {
        let cursor = match (self.after, self.before) {
            (None, None) => ChatCursorDto::Latest,
            (Some(id), None) => ChatCursorDto::After(ChatMessageId::new(id)),
            (None, Some(id)) => ChatCursorDto::Before(ChatMessageId::new(id)),
            (Some(_), Some(_)) => return Err(ProtocolErrorResponse::malformed()),
        };
        Ok((cursor, self.limit.unwrap_or(100).min(500)))
    }
}

async fn chat(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    query: Result<Query<ChatQuery>, QueryRejection>,
) -> Result<Json<ChatPageDto>, ErrorResponse> {
    let Query(query) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let (cursor, limit) = query.page()?;
    let page = state.app.chat(viewer.id, cursor.into(), limit).await;
    let page = page.map_err(ErrorResponse::from)?;
    Ok(Json(ChatPageDto::new(page, state.diagnostics)))
}

async fn inspect_chat(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    query: Result<Query<ChatQuery>, QueryRejection>,
) -> Result<Json<ChatPageDto>, ErrorResponse> {
    require_dm(viewer)?;
    if !state.diagnostics {
        return Err(ProtocolErrorResponse::not_found().into());
    }
    let Query(query) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let (cursor, limit) = query.page()?;
    let page = state
        .app
        .inspect_chat(viewer.id, cursor.into(), limit)
        .await;
    let page = page.map_err(ErrorResponse::from)?;
    Ok(Json(ChatPageDto::new(page, state.diagnostics)))
}

#[derive(Debug, Deserialize)]
struct ReferenceSearchQuery {
    q: Option<String>,
    kind: Option<String>,
    limit: Option<usize>,
}

async fn reference_search(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    query: Result<Query<ReferenceSearchQuery>, QueryRejection>,
) -> Result<Json<Vec<ContentSummaryDto>>, ErrorResponse> {
    let Query(query) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let kinds = parse_content_kinds(query.kind.as_deref())?;
    let summaries = state
        .app
        .search_content(ContentQuery {
            text: query.q.unwrap_or_default(),
            kinds,
            limit: query.limit.unwrap_or(20),
            dm_only: viewer.role == Role::Dm,
        })
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(
        summaries.into_iter().map(ContentSummaryDto::from).collect(),
    ))
}

async fn reference_browse(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    query: Result<Query<ReferenceSearchQuery>, QueryRejection>,
) -> Result<Json<Vec<CatalogEntryDto>>, ErrorResponse> {
    let Query(query) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let entries = state
        .app
        .browse_content(ContentQuery {
            text: query.q.unwrap_or_default(),
            kinds: parse_content_kinds(query.kind.as_deref())?,
            limit: usize::MAX,
            dm_only: viewer.role == Role::Dm,
        })
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(entries.into_iter().map(Into::into).collect()))
}

async fn reference_spells(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Json<Vec<SpellSummaryDto>>, ErrorResponse> {
    let spells = state
        .app
        .spells(viewer.role == Role::Dm)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(spells.into_iter().map(Into::into).collect()))
}

async fn reference_sources(
    State(state): State<ApiState>,
) -> Result<Json<Vec<SourceInfoDto>>, ErrorResponse> {
    let sources = state
        .app
        .content_sources()
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(sources.into_iter().map(SourceInfoDto::from).collect()))
}

async fn reference_entry(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<ContentEntryDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let id = RefId::parse(&raw).map_err(|_| ProtocolErrorResponse::malformed())?;
    if viewer.role != Role::Dm
        && !state
            .app
            .player_may_read(viewer.id, &id)
            .await
            .map_err(ErrorResponse::from)?
    {
        return Err(ProtocolErrorResponse::not_found().into());
    }
    let entry = state
        .app
        .content_entry(&id)
        .await
        .map_err(ErrorResponse::from)?;
    let entry = entry.ok_or_else(ProtocolErrorResponse::not_found)?;
    Ok(Json(ContentEntryDto::from(entry)))
}

async fn reference_file(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ErrorResponse> {
    let Path(path) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let player = (viewer.role != Role::Dm).then_some(viewer.id);
    let bytes = state
        .app
        .content_file(player, &path)
        .await
        .map_err(ErrorResponse::from)?
        .ok_or_else(ProtocolErrorResponse::not_found)?;
    Ok(file_response(&path, bytes))
}

#[derive(Debug, Deserialize)]
struct AttachQuery {
    name: String,
}

/// Attaches the request body to a document.
///
/// Whether the viewer may write is settled before the body is read, so nobody
/// else can make the server take in a large one.
async fn attach_file(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<AttachQuery>, QueryRejection>,
    request: Request,
) -> Result<Json<CommandOutcomeDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let entity = parse_entity_id(&raw)?;
    let Query(AttachQuery { name }) = query.map_err(|_| ProtocolErrorResponse::malformed())?;
    let view = state
        .app
        .get_entity(viewer.id, entity)
        .await
        .map_err(ErrorResponse::from)?;
    if !view.writable {
        return Err(ProtocolErrorResponse::forbidden().into());
    }
    let bytes = Bytes::from_request(request, &state)
        .await
        .map_err(|rejection| body_rejection(rejection.status()))?;
    let outcome = state
        .app
        .attach_file(viewer.id, entity, name, bytes.into())
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(outcome.into()))
}

/// Says what the PDF of a character would leave out.
async fn entity_export(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<LeftOutDto>, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let entity = parse_entity_id(&raw)?;
    let left_out = state
        .app
        .left_out(viewer.id, entity)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(left_out.into()))
}

/// Answers with the PDF of a character.
async fn entity_pdf(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ErrorResponse> {
    let Path(raw) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let entity = parse_entity_id(&raw)?;
    let pdf = state
        .app
        .character_pdf(viewer.id, entity)
        .await
        .map_err(ErrorResponse::from)?;
    Ok(file_response("character.pdf", pdf))
}

/// Reads the character in the request body for the viewer.
async fn import_sheet(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    request: Request,
) -> Result<Json<Option<ImportedSheetDto>>, ErrorResponse> {
    let bytes = Bytes::from_request(request, &state)
        .await
        .map_err(|rejection| body_rejection(rejection.status()))?;
    let imported = state
        .app
        .read_sheet(viewer.id, bytes.into())
        .await
        .map_err(ErrorResponse::from)?;
    Ok(Json(imported.map(|read| ImportedSheetDto {
        update: read.update.map(|offer| UpdateOfferDto {
            entity: offer.entity,
            exported_at: offer.exported_at,
            shared: offer.shared.map(Box::new),
        }),
        ..read.imported.into()
    })))
}

async fn attached_file(
    State(state): State<ApiState>,
    Extension(viewer): Extension<Viewer>,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, ErrorResponse> {
    let Path((entity, file)) = path.map_err(|_| ProtocolErrorResponse::malformed())?;
    let entity = parse_entity_id(&entity)?;
    let file = Uuid::parse_str(&file)
        .map(FileId::from_uuid)
        .map_err(|_| ProtocolErrorResponse::malformed())?;
    let (file, bytes) = state
        .app
        .attached_file(viewer.id, entity, file)
        .await
        .map_err(ErrorResponse::from)?
        .ok_or_else(ProtocolErrorResponse::not_found)?;
    Ok(file_response(&file.name, bytes))
}

/// Answers with the bytes of the file called `name`.
fn file_response(name: &str, bytes: Vec<u8>) -> Response {
    let (media_type, disposition) = media_type(name);
    (
        [
            (CONTENT_TYPE, media_type),
            (CONTENT_DISPOSITION, disposition),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

/// The media type of a file by its ending, and whether a browser may show
/// it. Anything that could carry a script is a download.
fn media_type(path: &str) -> (&'static str, &'static str) {
    let ending = path.rsplit('.').next().unwrap_or_default();
    match ending.to_ascii_lowercase().as_str() {
        "png" => ("image/png", "inline"),
        "jpg" | "jpeg" => ("image/jpeg", "inline"),
        "webp" => ("image/webp", "inline"),
        "pdf" => ("application/pdf", "attachment"),
        _ => ("application/octet-stream", "attachment"),
    }
}

fn parse_entity_id(raw: &str) -> Result<EntityId, ErrorResponse> {
    Uuid::parse_str(raw)
        .map(EntityId::from_uuid)
        .map_err(|_| ProtocolErrorResponse::malformed().into())
}

fn parse_feed_entry_id(raw: &str) -> Result<FeedEntryId, ErrorResponse> {
    raw.parse::<u64>()
        .map(FeedEntryId::new)
        .map_err(|_| ProtocolErrorResponse::malformed().into())
}

fn parse_entity_kind(raw: &str) -> Result<EntityKind, ErrorResponse> {
    serde_json::from_value(raw.into()).map_err(|_| ProtocolErrorResponse::malformed().into())
}

fn parse_content_kinds(raw: Option<&str>) -> Result<Vec<ContentKind>, ErrorResponse> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    raw.split(',')
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
        .map(|kind| {
            ContentKind::ALL
                .iter()
                .copied()
                .find(|candidate| candidate.as_str() == kind)
                .ok_or_else(|| ErrorResponse::from(ProtocolErrorResponse::malformed()))
        })
        .collect()
}

fn json_rejection(rejection: JsonRejection) -> ErrorResponse {
    body_rejection(rejection.status())
}

fn body_rejection(status: StatusCode) -> ErrorResponse {
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        ProtocolErrorResponse::payload_too_large()
    } else {
        ProtocolErrorResponse::malformed()
    }
    .into()
}
