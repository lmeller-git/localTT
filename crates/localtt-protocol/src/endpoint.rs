//! The REST surface as types (`docs/architecture.md` section 6).
//!
//! Each route is one zero-sized marker type implementing [`Endpoint`]: its
//! method, its route template, the request body it takes and the response it
//! returns. The server mounts its router from [`Endpoint::ROUTE`], and clients
//! build requests from the same marker, so a renamed path or a changed
//! response type is a compile error on both sides instead of a runtime 404 or
//! a failed decode.
//!
//! Templates use the router's own syntax (`{id}` for one segment, `{*id}` for
//! a catch-all). The `path` builders on the parameterised markers produce the
//! concrete request path; a test pins every builder against its template.
//! Query-string parameters are not part of the template.

use std::fmt::Write as _;

use localtt_core::types::{EntityId, FeedEntryId, FileId, PlayerId, RefId};

use crate::{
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
    ContentKindDto,
    ContentSummaryDto,
    CreateRosterEntryRequest,
    DiagnosticsDto,
    DraftRequestDto,
    EffectViewDto,
    EntityViewDto,
    EntryFileDto,
    FeedPageDto,
    HealthDto,
    InviteDto,
    KeepEntryDto,
    KeptEntryDto,
    LeftOutDto,
    LevelUpDto,
    LevelUpPlanDto,
    MergePlanDto,
    NewCharacterDto,
    PackChoiceDto,
    PacksDto,
    RosterAdminEntryDto,
    SheetCheckDto,
    SheetViewDto,
    SourceInfoDto,
    SpellSummaryDto,
    ToolCallDto,
    UpdateCharacterRequest,
};

/// The WebSocket route; it takes the token as `?token=` because the browser
/// WebSocket API cannot set headers.
pub const WS_ROUTE: &str = "/ws";

/// An HTTP method of the REST surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// `GET`.
    Get,
    /// `POST`.
    Post,
    /// `DELETE`.
    Delete,
}

impl Method {
    /// The method's wire spelling.
    #[must_use]
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Delete => "DELETE",
        }
    }
}

/// One REST route: where it lives and what it carries.
pub trait Endpoint {
    /// The HTTP method.
    const METHOD: Method;
    /// The route template, in the router's syntax.
    const ROUTE: &'static str;
    /// The JSON request body; `()` when the route takes none.
    type Request;
    /// The JSON response body; `()` when the route answers without one.
    type Response;
}

/// Percent-encodes a query value.
///
/// Uses the unreserved set from RFC 3986; everything else is UTF-8 percent
/// encoded.
#[must_use]
#[inline]
pub fn encode_query(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

macro_rules! endpoint {
    ($(#[$meta:meta])* $name:ident, $method:ident, $route:literal, $request:ty => $response:ty) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug)]
        pub struct $name;

        impl Endpoint for $name {
            const METHOD: Method = Method::$method;
            const ROUTE: &'static str = $route;
            type Request = $request;
            type Response = $response;
        }
    };
}

endpoint!(
    /// `GET /api/v1/health`: server version, protocol version and the clock.
    Health, Get, "/api/v1/health", () => HealthDto
);
endpoint!(
    /// `GET /api/v1/diagnostics`: opt-in actor counters; DM only.
    Diagnostics, Get, "/api/v1/diagnostics", () => DiagnosticsDto
);
endpoint!(
    /// `GET /api/v1/campaign`: the campaign as the authenticated viewer sees it.
    Campaign, Get, "/api/v1/campaign", () => CampaignViewDto
);
endpoint!(
    /// `GET /api/v1/effects`: the effects on targets that wait and concern the
    /// viewer, oldest first.
    Effects, Get, "/api/v1/effects", () => Vec<EffectViewDto>
);
endpoint!(
    /// `POST /api/v1/campaign/save`: flush the store; DM only.
    SaveCampaign, Post, "/api/v1/campaign/save", () => ()
);
endpoint!(
    /// `GET /api/v1/roster`: the roster with invite flags; DM only.
    RosterList, Get, "/api/v1/roster", () => Vec<RosterAdminEntryDto>
);
endpoint!(
    /// `POST /api/v1/roster`: create a seat and its first invite; DM only.
    RosterCreate, Post, "/api/v1/roster", CreateRosterEntryRequest => InviteDto
);
endpoint!(
    /// `POST /api/v1/roster/{id}/invite`: replace a seat's invite; DM only.
    RosterReissueInvite, Post, "/api/v1/roster/{id}/invite", () => InviteDto
);
endpoint!(
    /// `DELETE /api/v1/roster/{id}/invite`: revoke a seat's invite; DM only.
    RosterRevokeInvite, Delete, "/api/v1/roster/{id}/invite", () => ()
);
endpoint!(
    /// `DELETE /api/v1/roster/{id}`: remove a seat; DM only.
    RosterRemove, Delete, "/api/v1/roster/{id}", () => ()
);
endpoint!(
    /// `GET /api/v1/entities`: every entity the viewer may read.
    Entities, Get, "/api/v1/entities", () => Vec<EntityViewDto>
);
endpoint!(
    /// `GET /api/v1/entities/{id}`: one entity as the viewer sees it.
    EntityDetail, Get, "/api/v1/entities/{id}", () => EntityViewDto
);
endpoint!(
    /// `GET /api/v1/entities/{id}/sheet`: the derived sheet.
    EntitySheet, Get, "/api/v1/entities/{id}/sheet", () => SheetViewDto
);
endpoint!(
    /// `GET /api/v1/entities/{id}/check`: how a character compares with the rules.
    EntityCheck, Get, "/api/v1/entities/{id}/check", () => SheetCheckDto
);
endpoint!(
    /// `POST /api/v1/entities/{id}/level-up`: what one more level with these
    /// choices would change. Nothing is stored.
    EntityLevelUp, Post, "/api/v1/entities/{id}/level-up", LevelUpDto => LevelUpPlanDto
);
endpoint!(
    /// `POST /api/v1/entities/{id}/cast/plan`: what casting a spell takes and
    /// what the sheet has for it. Nothing is stored.
    EntityCastPlan, Post, "/api/v1/entities/{id}/cast/plan", CastDto => CastPlanDto
);
endpoint!(
    /// `POST /api/v1/entities/{id}/update/plan`: what an update from a file would
    /// change, and what is to decide. Nothing is stored.
    EntityUpdatePlan, Post, "/api/v1/entities/{id}/update/plan", CharacterUpdateDto => MergePlanDto
);
endpoint!(
    /// `POST /api/v1/entities/{id}/update`: updates a character from a file, and
    /// attaches the version before as a PDF.
    EntityUpdate, Post, "/api/v1/entities/{id}/update", UpdateCharacterRequest => CommandOutcomeDto
);
endpoint!(
    /// `GET /api/v1/entities/{id}/export`: what the PDF of a character would
    /// leave out.
    EntityExport, Get, "/api/v1/entities/{id}/export", () => LeftOutDto
);
endpoint!(
    /// `POST /api/v1/characters/draft`: the sheet of a new character with these
    /// choices, and what is still open. Nothing is stored.
    CharacterDraft, Post, "/api/v1/characters/draft", NewCharacterDto => CharacterDraftDto
);
endpoint!(
    /// `POST /api/v1/commands`: execute one command as the viewer.
    Commands, Post, "/api/v1/commands", CommandDto => CommandOutcomeDto
);
endpoint!(
    /// `GET /api/v1/feed`: one ascending page of visible feed entries, the
    /// newest ones without a cursor.
    Feed, Get, "/api/v1/feed", () => FeedPageDto
);
endpoint!(
    /// `GET /api/v1/chat`: one ascending page of the messages for the viewer.
    Chat, Get, "/api/v1/chat", () => ChatPageDto
);
endpoint!(
    /// `GET /api/v1/diagnostics/chat`: the same for every message; opt-in, for
    /// the DM.
    ChatInspection, Get, "/api/v1/diagnostics/chat", () => ChatPageDto
);
endpoint!(
    /// `GET /api/v1/diagnostics/tools`: the latest tool calls of agents, oldest
    /// first; opt-in, for the DM.
    ToolCalls, Get, "/api/v1/diagnostics/tools", () => Vec<ToolCallDto>
);
endpoint!(
    /// `GET /api/v1/reference/search`: reference search hits.
    ReferenceSearch, Get, "/api/v1/reference/search", () => Vec<ContentSummaryDto>
);
endpoint!(
    /// `GET /api/v1/reference/browse`: every entry of a kind, or those that a
    /// text finds, with what lists can filter and sort by.
    ReferenceBrowse, Get, "/api/v1/reference/browse", () => Vec<CatalogEntryDto>
);
endpoint!(
    /// `GET /api/v1/reference/spells`: every spell with its level and classes,
    /// ordered by name.
    ReferenceSpells, Get, "/api/v1/reference/spells", () => Vec<SpellSummaryDto>
);
endpoint!(
    /// `GET /api/v1/reference/sources`: the loaded content sources.
    ReferenceSources, Get, "/api/v1/reference/sources", () => Vec<SourceInfoDto>
);
endpoint!(
    /// `GET /api/v1/packs`: every pack that is there, for the DM.
    Packs, Get, "/api/v1/packs", () => PacksDto
);
endpoint!(
    /// `POST /api/v1/packs`: use other packs from now on, and read them all again.
    ChoosePacks, Post, "/api/v1/packs", PackChoiceDto => PacksDto
);
endpoint!(
    /// `POST /api/v1/packs/draft`: a pack entry made from pasted text, for the DM.
    /// Nothing is kept.
    DraftEntry, Post, "/api/v1/packs/draft", DraftRequestDto => EntryFileDto
);
endpoint!(
    /// `POST /api/v1/packs/entries`: keep an entry in a pack that is written by
    /// hand, and use it at once.
    KeepEntry, Post, "/api/v1/packs/entries", KeepEntryDto => KeptEntryDto
);
endpoint!(
    /// `GET /api/v1/packs/entries/{*id}`: the file of an entry of such a pack; the
    /// id contains `/`.
    EntryFile, Get, "/api/v1/packs/entries/{*id}", () => EntryFileDto
);
endpoint!(
    /// `GET /api/v1/reference/{*id}`: one reference entry; the id contains `/`.
    ReferenceEntry, Get, "/api/v1/reference/{*id}", () => ContentEntryDto
);

/// `GET /api/v1/reference/files/{*path}`: the bytes of a file that a reference
/// entry links to. Not an [`Endpoint`], because it does not answer in JSON.
pub const REFERENCE_FILE_ROUTE: &str = "/api/v1/reference/files/{*path}";

/// The request path for the file at `path`, `<namespace>/<path in the pack>`.
#[must_use]
#[inline]
pub fn reference_file_path(path: &str) -> String {
    let encoded: Vec<String> = path.split('/').map(encode_query).collect();
    format!("/api/v1/reference/files/{}", encoded.join("/"))
}

/// `POST /api/v1/entities/{id}/files?name=`: attaches the request body to a
/// document and answers like a command. Not an [`Endpoint`], because the body is
/// the file itself.
pub const ENTITY_FILES_ROUTE: &str = "/api/v1/entities/{id}/files";

/// `GET /api/v1/entities/{id}/files/{file}`: the bytes of an attached file, for
/// viewers who may read the document.
pub const ENTITY_FILE_ROUTE: &str = "/api/v1/entities/{id}/files/{file}";

/// `GET /api/v1/entities/{id}/export/pdf`: the character as a PDF that carries it
/// whole, for viewers who may read all of the sheet. Not an [`Endpoint`], because
/// it does not answer in JSON.
pub const ENTITY_PDF_ROUTE: &str = "/api/v1/entities/{id}/export/pdf";

/// `POST /api/v1/import/sheet`: reads the PDF in the request body, which is a
/// filled-in character sheet or carries a character, and answers with an
/// [`ImportedSheetDto`](crate::ImportedSheetDto), or `null` for any other file. Nothing is stored. Not an [`Endpoint`], because
/// the body is the file itself.
pub const IMPORT_SHEET_ROUTE: &str = "/api/v1/import/sheet";

/// The largest file that can be attached, in bytes.
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;

/// The request path that attaches a file called `name`.
#[must_use]
#[inline]
pub fn attach_file_path(entity: EntityId, name: &str) -> String {
    format!(
        "/api/v1/entities/{entity}/files?name={}",
        encode_query(name)
    )
}

/// The request path for one attached file.
#[must_use]
#[inline]
pub fn entity_file_path(entity: EntityId, file: FileId) -> String {
    format!("/api/v1/entities/{entity}/files/{file}")
}

/// The request path for the PDF of one character.
#[must_use]
#[inline]
pub fn entity_pdf_path(entity: EntityId) -> String {
    format!("/api/v1/entities/{entity}/export/pdf")
}

impl RosterReissueInvite {
    /// The request path for one seat's invite.
    #[must_use]
    #[inline]
    pub fn path(player: PlayerId) -> String {
        format!("/api/v1/roster/{player}/invite")
    }
}

impl RosterRevokeInvite {
    /// The request path for one seat's invite.
    #[must_use]
    #[inline]
    pub fn path(player: PlayerId) -> String {
        RosterReissueInvite::path(player)
    }
}

impl RosterRemove {
    /// The request path for one seat.
    #[must_use]
    #[inline]
    pub fn path(player: PlayerId) -> String {
        format!("/api/v1/roster/{player}")
    }
}

impl EntityDetail {
    /// The request path for one entity.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}")
    }
}

impl EntitySheet {
    /// The request path for one entity's derived sheet.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/sheet")
    }
}

impl EntityCheck {
    /// The request path for comparing one character with the rules.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/check")
    }
}

impl EntityExport {
    /// The request path for what an export leaves out.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/export")
    }
}

impl EntityLevelUp {
    /// The request path for the preview of one character's next level.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/level-up")
    }
}

impl EntityCastPlan {
    /// The request path for what casting a spell from one sheet takes.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/cast/plan")
    }
}

impl EntityUpdatePlan {
    /// The request path for the preview of an update.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/update/plan")
    }
}

impl EntityUpdate {
    /// The request path for updating one character.
    #[must_use]
    #[inline]
    pub fn path(id: EntityId) -> String {
        format!("/api/v1/entities/{id}/update")
    }
}

impl Feed {
    /// The request path for one feed page, optionally after a cursor.
    #[must_use]
    #[inline]
    pub fn path(after: Option<FeedEntryId>, limit: usize) -> String {
        match after {
            Some(cursor) => format!("/api/v1/feed?after={}&limit={limit}", cursor.get()),
            None => format!("/api/v1/feed?limit={limit}"),
        }
    }
}

/// `route` with the query for one page of messages.
fn chat_path(route: &str, cursor: ChatCursorDto, limit: usize) -> String {
    let cursor = match cursor {
        ChatCursorDto::Latest => String::new(),
        ChatCursorDto::After(id) => format!("after={}&", id.get()),
        ChatCursorDto::Before(id) => format!("before={}&", id.get()),
    };
    format!("{route}?{cursor}limit={limit}")
}

impl Chat {
    /// The request path for one page of messages.
    #[must_use]
    #[inline]
    pub fn path(cursor: ChatCursorDto, limit: usize) -> String {
        chat_path(Self::ROUTE, cursor, limit)
    }
}

impl ChatInspection {
    /// The request path for one page of everybody's messages.
    #[must_use]
    #[inline]
    pub fn path(cursor: ChatCursorDto, limit: usize) -> String {
        chat_path(Self::ROUTE, cursor, limit)
    }
}

impl ReferenceSearch {
    /// The request path for a search, optionally limited to one kind.
    #[must_use]
    #[inline]
    pub fn path(query: &str, kind: Option<ContentKindDto>, limit: usize) -> String {
        let query = encode_query(query);
        match kind {
            Some(kind) => format!(
                "/api/v1/reference/search?q={query}&kind={}&limit={limit}",
                kind.as_str()
            ),
            None => format!("/api/v1/reference/search?q={query}&limit={limit}"),
        }
    }
}

impl ReferenceBrowse {
    /// The request path for the entries of a kind, or of every kind; `query`
    /// limits them to those with the text, unless it is empty.
    #[must_use]
    #[inline]
    pub fn path(query: &str, kind: Option<ContentKindDto>) -> String {
        let kind = kind.map_or_else(String::new, |kind| format!("&kind={}", kind.as_str()));
        format!("/api/v1/reference/browse?q={}{kind}", encode_query(query))
    }
}

impl ReferenceEntry {
    /// The request path for one reference entry.
    #[must_use]
    #[inline]
    pub fn path(id: &RefId) -> String {
        format!("/api/v1/reference/{}", id.as_str())
    }
}

impl EntryFile {
    /// The request path for one reference entry.
    #[must_use]
    #[inline]
    pub fn path(id: &RefId) -> String {
        format!("/api/v1/packs/entries/{}", id.as_str())
    }
}

/// The authenticated WebSocket URL for `host`.
#[must_use]
#[inline]
pub fn websocket_url(host: &str, secure: bool, token: &str) -> String {
    let scheme = if secure { "wss" } else { "ws" };
    format!("{scheme}://{host}{WS_ROUTE}?token={}", encode_query(token))
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{ChatMessageId, Id};
    use uuid::Uuid;

    use super::*;

    fn id<T>(value: u128) -> Id<T> {
        Id::from_uuid(Uuid::from_u128(value))
    }

    /// The path without its query string.
    fn bare(path: &str) -> &str {
        path.split('?').next().expect("split yields one piece")
    }

    #[test]
    fn every_path_builder_matches_its_route_template() {
        let player: PlayerId = id(2);
        let entity: EntityId = id(1);
        let reference = RefId::parse("srd2014:spell/fireball").expect("a valid reference");
        let cases = [
            (
                RosterReissueInvite::path(player),
                RosterReissueInvite::ROUTE,
                player.to_string(),
            ),
            (
                RosterRevokeInvite::path(player),
                RosterRevokeInvite::ROUTE,
                player.to_string(),
            ),
            (
                RosterRemove::path(player),
                RosterRemove::ROUTE,
                player.to_string(),
            ),
            (
                EntityDetail::path(entity),
                EntityDetail::ROUTE,
                entity.to_string(),
            ),
            (
                EntitySheet::path(entity),
                EntitySheet::ROUTE,
                entity.to_string(),
            ),
            (
                EntityCheck::path(entity),
                EntityCheck::ROUTE,
                entity.to_string(),
            ),
            (
                EntityUpdatePlan::path(entity),
                EntityUpdatePlan::ROUTE,
                entity.to_string(),
            ),
            (
                EntityUpdate::path(entity),
                EntityUpdate::ROUTE,
                entity.to_string(),
            ),
            (
                EntityCastPlan::path(entity),
                EntityCastPlan::ROUTE,
                entity.to_string(),
            ),
            (
                EntityExport::path(entity),
                EntityExport::ROUTE,
                entity.to_string(),
            ),
            (
                entity_pdf_path(entity),
                ENTITY_PDF_ROUTE,
                entity.to_string(),
            ),
            (
                EntryFile::path(&reference),
                EntryFile::ROUTE,
                reference.as_str().to_owned(),
            ),
            (
                ReferenceEntry::path(&reference),
                ReferenceEntry::ROUTE,
                reference.as_str().to_owned(),
            ),
        ];
        for (path, route, value) in cases {
            let filled = route.replace("{*id}", &value).replace("{id}", &value);
            assert_eq!(path, filled, "{route}");
        }
    }

    #[test]
    fn parameterless_builders_stay_under_their_route() {
        assert_eq!(bare(&Feed::path(None, 100)), Feed::ROUTE);
        assert_eq!(bare(&Feed::path(Some(FeedEntryId::new(7)), 5)), Feed::ROUTE);
        assert_eq!(bare(&Chat::path(ChatCursorDto::Latest, 5)), Chat::ROUTE);
        assert_eq!(
            bare(&ReferenceSearch::path("fire", None, 20)),
            ReferenceSearch::ROUTE
        );
    }

    #[test]
    fn query_parameters_are_spelled_as_the_server_reads_them() {
        assert_eq!(Feed::path(None, 100), "/api/v1/feed?limit=100");
        assert_eq!(
            Feed::path(Some(FeedEntryId::new(7)), 5),
            "/api/v1/feed?after=7&limit=5"
        );
        let message = ChatMessageId::new(7);
        assert_eq!(
            Chat::path(ChatCursorDto::Latest, 100),
            "/api/v1/chat?limit=100"
        );
        assert_eq!(
            Chat::path(ChatCursorDto::After(message), 5),
            "/api/v1/chat?after=7&limit=5"
        );
        assert_eq!(
            ChatInspection::path(ChatCursorDto::Before(message), 5),
            "/api/v1/diagnostics/chat?before=7&limit=5"
        );
        assert_eq!(
            ReferenceSearch::path("magic missile", None, 20),
            "/api/v1/reference/search?q=magic%20missile&limit=20"
        );
        assert_eq!(
            ReferenceSearch::path("fire", Some(ContentKindDto::Spell), 20),
            "/api/v1/reference/search?q=fire&kind=spell&limit=20"
        );
        assert_eq!(
            ReferenceBrowse::path("deals fire", None),
            "/api/v1/reference/browse?q=deals%20fire"
        );
        assert_eq!(
            ReferenceBrowse::path("", Some(ContentKindDto::Spell)),
            "/api/v1/reference/browse?q=&kind=spell"
        );
    }

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(encode_query("fire ball"), "fire%20ball");
        assert_eq!(encode_query("a&b=c#d"), "a%26b%3Dc%23d");
        assert_eq!(encode_query("Über"), "%C3%9Cber");
        assert_eq!(encode_query("safe-_.~"), "safe-_.~");
    }

    #[test]
    fn reference_paths_keep_the_slashes_of_the_id() {
        let id = RefId::parse("srd2014:spell/fireball").expect("a reference");

        assert_eq!(
            ReferenceEntry::path(&id),
            "/api/v1/reference/srd2014:spell/fireball"
        );
        assert_eq!(
            ReferenceSearch::path("thieves tools", Some(ContentKindDto::Item), 20),
            "/api/v1/reference/search?q=thieves%20tools&kind=item&limit=20"
        );
    }

    #[test]
    fn file_paths_keep_slashes_and_escape_the_rest() {
        assert_eq!(
            reference_file_path("pack.home/maps/old crypt?.pdf"),
            "/api/v1/reference/files/pack.home/maps/old%20crypt%3F.pdf"
        );
    }

    #[test]
    fn methods_and_templates_are_pinned() {
        assert_eq!(Commands::METHOD.as_str(), "POST");
        assert_eq!(RosterRemove::METHOD.as_str(), "DELETE");
        assert_eq!(Health::METHOD.as_str(), "GET");
        assert_eq!(Commands::ROUTE, "/api/v1/commands");
        assert_eq!(WS_ROUTE, "/ws");
    }

    #[test]
    fn websocket_urls_encode_the_token() {
        assert_eq!(
            websocket_url("localhost:8787", false, "a b"),
            "ws://localhost:8787/ws?token=a%20b"
        );
        assert_eq!(
            websocket_url("tt.example", true, "tok"),
            "wss://tt.example/ws?token=tok"
        );
    }
}
