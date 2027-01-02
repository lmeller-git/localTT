//! The Leptos browser shell.

#[cfg_attr(not(feature = "builder"), path = "not_alone.rs")]
mod alone;
mod api;
mod battle;
mod cast;
mod check;
mod chest;
mod create;
mod creation;
mod creation_pages;
mod debug;
mod desk;
mod detail;
mod edit;
mod effects;
mod entities;
mod entries;
mod entry_form;
mod export;
mod files;
mod filters;
mod giving;
mod groups;
mod import;
mod initiative;
mod inventory;
mod level_choices;
mod level_up;
mod links;
mod login;
mod merge;
mod packs;
mod paper;
mod papers;
mod popover;
mod portrait;
mod reference;
mod rolling;
mod roster;
mod screens;
mod selection;
mod session;
mod share;
mod sheet;
mod shell;
mod spells;
mod state;
mod table;
mod talk;
mod text;
mod theme;
mod uses;
mod vitals;
mod write;

use leptos::{mount::mount_to_body, prelude::*};
use web_sys::window;

use self::{
    login::{JoinPrompt, Login},
    session::{clear_token, consume_join_link, reload_initial, start_session, stored_token},
    shell::Shell,
    state::{AppState, Session},
};
use crate::{BUILDER, url};

/// Mounts the browser app.
pub fn start() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let state = RwSignal::new(AppState {
        detail: detail::Detail::stored(),
        rolls: effects::stored_rolls(),
        ..AppState::default()
    });
    let token_input = RwSignal::new(String::new());

    if BUILDER {
        alone::open(state);
        return view! { <Frame state token_input /> };
    }

    // A join link replaces the login input only when this browser has no
    // stored session; otherwise the user confirms before signing out. The same
    // handler covers a same-document `#token=` navigation while the app is open.
    Effect::new(move |_| untrack(move || consume_join_link(state, token_input)));
    let hash_listener = window_event_listener(leptos::ev::hashchange, move |_| {
        consume_join_link(state, token_input);
    });
    on_cleanup(move || hash_listener.remove());

    // The stored-token bootstrap must not track the state it resets.
    Effect::new(move |_| {
        if let Some(token) = stored_token() {
            untrack(move || start_session(state, token));
        }
    });

    view! { <Frame state token_input /> }
}

/// The login form or the signed-in shell, whichever the session calls for.
#[component]
fn Frame(state: RwSignal<AppState>, token_input: RwSignal<String>) -> impl IntoView {
    let connect = Callback::new(move |()| {
        if state.with(|state| state.session) == Session::Connecting {
            return;
        }
        let input = token_input.get();
        if input.trim().is_empty() {
            state.update(|state| state.fail("Enter the bearer token."));
            return;
        }
        let Some(token) = url::token_from_input(&input).map(str::to_owned) else {
            state.update(|state| state.fail("That link does not contain a token."));
            return;
        };
        token_input.set(token.clone());
        start_session(state, token);
    });
    let refresh = Callback::new(move |()| {
        if let Some(token) = state.with(|state| state.token.clone()) {
            reload_initial(state, token);
        }
    });
    let logout = Callback::new(move |()| {
        clear_token();
        if let Some(window) = window() {
            let _ = window.location().reload();
        }
    });

    // The frame must only be rebuilt when the session changes hands: rebuilding
    // it on every state update would discard open forms and typed input.
    let pending_join = Memo::new(move |_| state.with(|state| state.pending_join.clone()));
    let ready = Memo::new(move |_| state.with(|state| state.session == Session::Ready));

    view! {
        <main class="app" data-testid="app">
            {move || {
                pending_join.get().map(|token| view! { <JoinPrompt state token /> })
            }}
            {move || {
                if ready.get() {
                    view! { <Shell state refresh logout /> }.into_any()
                } else {
                    view! { <Login state token_input connect /> }.into_any()
                }
            }}
        </main>
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use gloo_timers::future::TimeoutFuture;
    use leptos::mount::mount_to;
    use localtt_core::types::{
        Audience,
        CampaignId,
        CampaignTime,
        EntityId,
        EntityKind,
        PlayerId,
        Role,
        RulesetId,
        StatusId,
    };
    use localtt_protocol::{
        CampaignSettingsViewDto,
        CampaignViewDto,
        CommandOutcomeDto,
        EntityViewBodyDto,
        EntityViewDto,
        ExecutedDto,
        InitiativeViewDto,
        InviteDto,
        NoteViewDto,
        RosterAdminEntryDto,
        RosterEntryViewDto,
        SheetViewDto,
        StreamEventDto,
    };
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::wasm_bindgen_test;

    use super::{
        api::apply_outcome,
        roster::{apply_roster, clear_shown_invite, invite_belongs_to_other_seat},
        session::{active, expire_session, handle_stream_event, store_token, switch_session},
        state::DEBUG_LIMIT,
        *,
    };
    use crate::url::Screen;

    fn roster_entry(name: &str) -> RosterAdminEntryDto {
        RosterAdminEntryDto {
            id: PlayerId::new(),
            display_name: name.to_owned(),
            role: Role::Player,
            agent: false,
            has_invite: true,
        }
    }

    fn state_for(role: Role) -> AppState {
        let viewer = PlayerId::new();
        let campaign = CampaignViewDto {
            viewer,
            id: CampaignId::new(),
            name: "Test".to_owned(),
            default_ruleset: RulesetId::parse(RulesetId::DND5E_2014).expect("the ruleset parses"),
            clock: CampaignTime::from_seconds(0),
            settings: CampaignSettingsViewDto {
                player_roll_audience_default: Audience::Public,
                feed_capacity: 100,
                dawn_hour: 6,
                automatic_effects: false,
            },
            initiative: InitiativeViewDto::default(),
            group: None,
            groups: Vec::new(),
            roster: vec![RosterEntryViewDto {
                id: viewer,
                display_name: "Viewer".to_owned(),
                role,
                agent: false,
            }],
        };
        AppState {
            campaign: Some(campaign),
            ..AppState::default()
        }
    }

    #[wasm_bindgen_test]
    fn only_the_dm_role_opens_admin_controls() {
        assert!(state_for(Role::Dm).is_dm());
        assert!(!state_for(Role::Player).is_dm());
        assert!(!AppState::default().is_dm());
    }

    #[wasm_bindgen_test]
    fn resetting_a_session_keeps_a_pending_join_link() {
        let mut state = AppState {
            pending_join: Some("join-token".to_owned()),
            session: Session::Ready,
            ..AppState::default()
        };

        state.reset_session();

        assert_eq!(state.session, Session::SignedOut);
        assert_eq!(state.pending_join.as_deref(), Some("join-token"));
    }

    #[wasm_bindgen_test]
    fn an_expired_session_drops_a_pending_join_link() {
        clear_token();
        let state = RwSignal::new(AppState {
            token: Some("dead".to_owned()),
            session: Session::Ready,
            pending_join: Some("join-token".to_owned()),
            ..AppState::default()
        });

        expire_session(state, "the session expired");

        assert!(state.get().pending_join.is_none());
        assert_eq!(state.get().session, Session::SignedOut);
    }

    #[wasm_bindgen_test]
    fn a_join_link_replaces_an_attempt_that_is_still_connecting() {
        clear_token();
        let state = RwSignal::new(AppState {
            token: Some("stored".to_owned()),
            session: Session::Connecting,
            status: "connecting".to_owned(),
            ..AppState::default()
        });

        switch_session(state, "invite".to_owned());

        let current = state.get();
        assert_eq!(current.session, Session::Connecting);
        assert_eq!(current.token.as_deref(), Some("invite"));

        // The spawned attempt must not reach the network after the assertion.
        state.update(|state| state.token = None);
    }

    #[wasm_bindgen_test]
    fn only_the_newest_roster_response_is_applied() {
        let state = RwSignal::new(AppState::default());
        state.update(|state| state.roster_seq = 2);

        apply_roster(state, 1, vec![roster_entry("old")]);

        assert!(state.get().roster.is_none());
        assert_eq!(state.get().roster_revision, 0);

        apply_roster(state, 2, vec![roster_entry("new")]);

        let current = state.get();
        assert_eq!(
            current.roster.expect("the newest response applies")[0].display_name,
            "new"
        );
        assert_eq!(current.roster_revision, 2);
    }

    #[wasm_bindgen_test]
    fn clearing_an_invite_spares_another_seat() {
        let first = PlayerId::new();
        let second = PlayerId::new();
        let mut state = AppState {
            invite: Some(InviteDto {
                player: first,
                invite_url: "http://table/#token=abc".to_owned(),
            }),
            invite_copy_failed: true,
            ..AppState::default()
        };

        clear_shown_invite(&mut state, second);

        assert!(state.invite.is_some());
        assert!(state.invite_copy_failed);

        clear_shown_invite(&mut state, first);

        assert!(state.invite.is_none());
        assert!(!state.invite_copy_failed);
    }

    #[wasm_bindgen_test]
    fn another_seats_link_blocks_reissue_until_it_is_dismissed() {
        let shown = PlayerId::new();
        let other = PlayerId::new();
        let state = AppState {
            invite: Some(InviteDto {
                player: shown,
                invite_url: "http://table/#token=abc".to_owned(),
            }),
            ..AppState::default()
        };

        assert!(!invite_belongs_to_other_seat(&state, shown));
        assert!(invite_belongs_to_other_seat(&state, other));
        assert!(!invite_belongs_to_other_seat(&AppState::default(), other));
    }

    #[wasm_bindgen_test]
    fn the_roster_draft_survives_an_unrelated_update() {
        let state = RwSignal::new(AppState::default());
        state.update(|state| state.roster_draft = "Half typed".to_owned());

        state.update(|state| state.status = "loading".to_owned());

        assert_eq!(state.get().roster_draft, "Half typed");
    }

    #[wasm_bindgen_test]
    fn the_debug_ring_keeps_the_latest_entries() {
        let mut state = AppState::default();
        for index in 0..DEBUG_LIMIT + 2 {
            state.note(index.to_string());
        }

        assert_eq!(state.debug.len(), DEBUG_LIMIT);
        assert_eq!(
            state.debug.first().expect("the oldest retained entry").seq,
            3
        );
        assert_eq!(
            state.debug.last().expect("the newest entry").seq,
            u64::try_from(DEBUG_LIMIT + 2).expect("the test count fits")
        );
    }

    #[wasm_bindgen_test]
    fn resetting_a_session_drops_the_credential_but_keeps_the_notice() {
        let button = EntityId::new();
        let mut state = AppState {
            token: Some("rejected".to_owned()),
            session: Session::Ready,
            selected: Some(button),
            status: "ready".to_owned(),
            stream_status: "live".to_owned(),
            error: Some("the server rejected the token; enter a valid token".to_owned()),
            busy: true,
            show_debug: true,
            ..AppState::default()
        };

        state.reset_session();

        assert_eq!(state.session, Session::SignedOut);
        assert!(state.token.is_none());
        assert!(state.selected.is_none());
        assert!(state.status.is_empty());
        assert!(state.stream_status.is_empty());
        assert!(!state.busy);
        assert!(!state.show_debug);
        assert_eq!(
            state.error.as_deref(),
            Some("the server rejected the token; enter a valid token")
        );
    }

    #[wasm_bindgen_test]
    fn a_revoked_stream_clears_the_credential_and_stops() {
        // Arrange
        clear_token();
        store_token("revoked-token");
        let state = RwSignal::new(AppState {
            token: Some("revoked-token".to_owned()),
            session: Session::Ready,
            status: "ready".to_owned(),
            stream_status: "live".to_owned(),
            ..AppState::default()
        });

        // Act
        handle_stream_event(state, "revoked-token".to_owned(), StreamEventDto::Revoked);

        // Assert
        let current = state.get();
        assert_eq!(current.session, Session::SignedOut);
        assert!(current.token.is_none());
        assert!(current.status.is_empty());
        assert!(current.stream_status.is_empty());
        assert_eq!(
            current.error.as_deref(),
            Some("the server revoked this session; sign in again")
        );
        assert!(!active(state, "revoked-token"));
        assert!(stored_token().is_none());
    }

    #[cfg(not(feature = "builder"))]
    #[wasm_bindgen_test]
    fn the_login_shell_mounts() {
        console_error_panic_hook::set_once();
        let document = window()
            .and_then(|window| window.document())
            .expect("the test needs a document");
        let body = document.body().expect("the test needs a body");
        let root = document.create_element("div").expect("a mount point");
        body.append_child(&root).expect("the mount point attaches");
        let root: web_sys::HtmlElement = root.unchecked_into();
        let _app = mount_to(root.clone(), App);
        let text = root.text_content().unwrap_or_default();
        assert!(text.contains("local-tt"));
        assert!(text.contains("Bearer token"));
        assert!(text.contains("Connect"));
    }

    fn note(id: EntityId, rev: u64) -> EntityViewDto {
        EntityViewDto {
            id,
            kind: EntityKind::Note,
            owner: PlayerId::new(),
            parent: None,
            rev,
            writable: true,
            acl: Some(Vec::new()),
            hidden: BTreeSet::new(),
            name: Some("Clues".to_owned()),
            ext: None,
            files: None,
            body: Some(EntityViewBodyDto::Note(NoteViewDto {
                text: format!("draft {rev}"),
            })),
        }
    }

    #[wasm_bindgen_test]
    fn an_overtaken_response_does_not_replace_a_newer_entity() {
        let id = EntityId::new();
        let mut state = AppState::default();

        state.upsert_entity(note(id, 2));
        state.upsert_entity(note(id, 1));

        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities[0].rev, 2);
    }

    #[wasm_bindgen_test]
    fn a_new_document_is_new_even_when_the_live_connection_was_faster() {
        let (old, new) = (EntityId::new(), EntityId::new());
        let state = RwSignal::new(AppState::default());
        state.update(|state| state.upsert_entity(note(old, 1)));
        let known = BTreeSet::from([old]);

        state.update(|state| state.upsert_entity(note(new, 1)));
        let applied = apply_outcome(
            state,
            CommandOutcomeDto {
                executed: ExecutedDto {
                    warnings: Vec::new(),
                    events: Vec::new(),
                },
                views: vec![note(old, 2), note(new, 1)],
                campaign: None,
                feed: Vec::new(),
            },
        );

        assert_eq!(applied.created(&known), Some(new));
        assert_eq!(applied.created(&BTreeSet::from([old, new])), None);
    }

    #[wasm_bindgen_test]
    fn forgetting_the_selected_entity_clears_the_selection() {
        let id = EntityId::new();
        let mut state = AppState {
            selected: Some(id),
            ..AppState::default()
        };
        state.upsert_entity(note(id, 1));
        state.forget_entity(id);

        assert!(state.selected.is_none());
        assert!(state.entities.is_empty());
    }

    #[wasm_bindgen_test]
    fn the_open_sheet_waits_behind_the_papers() {
        let mut state = AppState::default();
        let (sheet, paper) = (EntityId::new(), EntityId::new());
        state.upsert_entity(note(paper, 1));
        state.selected = Some(sheet);

        state.open(paper);
        assert_eq!(
            (state.screen, state.selected, state.sheet_id()),
            (Screen::Papers, Some(paper), Some(sheet))
        );
        assert!(state.is_open(sheet) && state.is_open(paper));

        state.close();
        assert_eq!(state.selected, None);
        state.go(Screen::Reference);
        assert_eq!(state.selected, Some(sheet), "the sheet is back");
        assert_eq!(state.place().path(true), "/dm/reference");

        state.go(Screen::Papers);
        state.forget_entity(sheet);
        state.go(Screen::Home);
        assert_eq!(state.selected, None, "a deleted sheet does not come back");
    }

    #[wasm_bindgen_test]
    fn a_shared_paper_is_unread_until_it_is_opened() {
        let mut state = state_for(Role::Player);
        let id = EntityId::new();
        let shared = note(id, 1);
        assert!(state.is_unread(&shared));

        let mut own = note(EntityId::new(), 1);
        own.owner = state.campaign.as_ref().expect("a campaign").viewer;
        assert!(!state.is_unread(&own));

        state.seen.insert(id);
        assert!(!state.is_unread(&shared));
        assert!(!state_for(Role::Dm).is_unread(&note(EntityId::new(), 1)));
    }

    /// A creature concentrating on a spell that runs out at `expires_at`.
    fn concentrating(id: EntityId, expires_at: i64) -> EntityViewDto {
        let stats = serde_json::json!({
            "type": "statblock",
            "exhaustion": 0,
            "inspiration": false,
            "statuses": [{
                "id": StatusId::new(),
                "kind": "concentration",
                "name": "Bless",
                "started_at": 0,
                "duration": { "type": "timed", "expires_at": expires_at },
                "modifiers": [],
            }],
        });
        EntityViewDto {
            kind: EntityKind::Pc,
            body: Some(serde_json::from_value(stats).expect("the statblock parses")),
            ..note(id, 1)
        }
    }

    fn sheet(id: EntityId, rev: u64) -> SheetViewDto {
        serde_json::from_value(serde_json::json!({
            "entity": id,
            "rev": rev,
            "sheet": {
                "values": {},
                "resources": {},
                "slots": { "spell": {}, "pact": null },
                "hit_dice": {},
                "warnings": [],
            },
        }))
        .expect("the sheet parses")
    }

    #[wasm_bindgen_test]
    fn a_clock_move_reloads_only_sheets_with_timed_statuses() {
        let timed = EntityId::new();
        let plain = EntityId::new();
        let mut state = state_for(Role::Dm);
        state.upsert_entity(concentrating(timed, 60));
        state.upsert_entity(note(plain, 1));
        assert_eq!(state.next_stale_sheet(), Some(timed));
        state.upsert_sheet(sheet(timed, 1));
        assert_eq!(state.next_stale_sheet(), None);

        let mut campaign = state.campaign.clone().expect("the campaign is loaded");
        campaign.clock = CampaignTime::from_seconds(6);
        state.set_campaign(campaign);

        assert_eq!(state.next_stale_sheet(), Some(timed));
        state.upsert_sheet(sheet(timed, 1));
        assert_eq!(state.next_stale_sheet(), None);
    }

    #[wasm_bindgen_test]
    fn a_newer_hit_replaces_the_open_concentration_prompt() {
        let id = EntityId::new();
        let mut state = state_for(Role::Dm);
        state.upsert_entity(concentrating(id, 60));
        assert!(state.is_concentrating(id));

        state.prompt_concentration(id, 8);
        assert!(state.concentration.is_empty(), "the simple view never asks");

        state.set_detail(detail::Detail::Expanded);
        state.prompt_concentration(id, 8);
        state.prompt_concentration(id, 30);

        assert_eq!(state.concentration.len(), 1);
        assert_eq!(state.concentration[0].dc, 15);
        state.forget_entity(id);
        assert!(state.concentration.is_empty());
    }

    #[wasm_bindgen_test]
    async fn a_state_update_keeps_the_shell_and_its_typed_input() {
        // There are two forms for a new character.
        keeps_typed_text("character-guided", "guide-name").await;
        keeps_typed_text("character-by-hand", "character-name").await;
    }

    async fn keeps_typed_text(way: &str, field: &str) {
        // Arrange: a signed-in shell with a half-typed character name.
        let document = window()
            .and_then(|window| window.document())
            .expect("the test needs a document");
        let root = document.create_element("div").expect("a mount point");
        document
            .body()
            .expect("the test needs a body")
            .append_child(&root)
            .expect("the mount point attaches");
        let root: web_sys::HtmlElement = root.unchecked_into();
        let state = RwSignal::new(AppState {
            session: Session::Ready,
            ..state_for(Role::Dm)
        });
        let _shell = mount_to(root.clone(), move || {
            view! { <Frame state token_input=RwSignal::new(String::new()) /> }
        });
        let name = || {
            root.query_selector(&format!("[data-testid='{field}']"))
                .expect("the selector is valid")
                .expect("the character form is mounted")
                .unchecked_into::<web_sys::HtmlInputElement>()
        };
        root.query_selector(&format!("[data-testid='{way}']"))
            .expect("the selector is valid")
            .expect("both forms are offered")
            .unchecked_into::<web_sys::HtmlElement>()
            .click();
        TimeoutFuture::new(20).await;
        name().set_value("Half typed");

        // Act
        state.update(|state| state.status = "updated".to_owned());
        TimeoutFuture::new(20).await;

        // Assert
        assert_eq!(name().value(), "Half typed");
    }
}
