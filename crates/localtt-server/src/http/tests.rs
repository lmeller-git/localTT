//! HTTP adapter tests: auth, origin checks, body caps, command mapping and the
//! read-only API.

use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::{
        HeaderMap,
        HeaderValue,
        Method,
        Request,
        StatusCode,
        header::{
            ACCESS_CONTROL_ALLOW_ORIGIN,
            ACCESS_CONTROL_REQUEST_HEADERS,
            ACCESS_CONTROL_REQUEST_METHOD,
            AUTHORIZATION,
            CACHE_CONTROL,
            CONTENT_DISPOSITION,
            CONTENT_SECURITY_POLICY,
            CONTENT_TYPE,
            HOST,
            ORIGIN,
            REFERRER_POLICY,
            RETRY_AFTER,
            WWW_AUTHENTICATE,
            X_CONTENT_TYPE_OPTIONS,
            X_FRAME_OPTIONS,
        },
    },
};
use futures_util::StreamExt;
use localtt_adapter::{
    character::CharacterFile,
    pdf::{
        PdfFile,
        sample::{character_sheet, merged},
    },
    reference::{FixtureSource, IndexedSources},
    rng::ChaChaRng,
    store::{FileStore, MemoryStore, StoreBackup},
};
use localtt_core::{
    builders::{CampaignBuilder, StatblockBuilder},
    types::{
        Abilities,
        AclEntry,
        AclLevel,
        AnyEntity,
        Audience,
        Campaign,
        ClassLevel,
        ClassLevelId,
        ContentRef,
        Entity,
        EntityId,
        EntityKind,
        HandoutBody,
        HandoutContent,
        InventoryItem,
        ItemLook,
        ItemState,
        NoteBody,
        PlayerId,
        RefId,
        RefOrText,
        SpellEntryId,
        StatKey,
        StatblockEntity,
        UnixTime,
    },
};
use localtt_engine::{
    commands::{Command, RollSpec, StatblockEdit},
    content::{EmptyReference, ReferenceSource},
    ports::store::{CampaignSnapshot, CampaignStore, StatePatch, StoreFault},
};
use serde_json::{Value, json};
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream,
    WebSocketStream,
    connect_async,
    tungstenite::{Message as WsMessage, protocol::frame::coding::CloseCode},
};
use tower::ServiceExt;

use super::{
    MAX_BODY_BYTES,
    ServeError,
    ServerConfig,
    ServerHandle,
    auth::OriginPolicy,
    csp,
    request_id::REQUEST_ID_HEADER,
    routes,
    serve,
    state_for,
};
use crate::{
    app::AppHandle,
    compose::ServerEnv,
    identity::{VerifiedSnapshot, hash_token},
    net::LanAccess,
    protocol::endpoint::{
        EntityExport,
        EntityUpdate,
        EntityUpdatePlan,
        IMPORT_SHEET_ROUTE,
        MAX_FILE_BYTES,
        attach_file_path,
        entity_pdf_path,
    },
    shelf::{Shelf, ShelfPaths},
};

const TOKEN: &str = "test-token-0123456789abcdef";
const PLAYER_TOKEN: &str = "player-token-0123456789abcdef";
const ALLOWED_ORIGIN: &str = "http://localhost:8787";

fn test_bound() -> std::net::SocketAddr {
    "127.0.0.1:8787".parse().expect("a loopback socket address")
}

struct BackupSpy<S> {
    inner: S,
    syncs: Arc<AtomicUsize>,
}

impl<S: CampaignStore> CampaignStore for BackupSpy<S> {
    fn load(&self) -> Result<CampaignSnapshot, StoreFault> {
        self.inner.load()
    }

    fn apply(&mut self, patch: &StatePatch<'_>) -> Result<(), StoreFault> {
        self.inner.apply(patch)
    }
}

impl<S: CampaignStore> StoreBackup for BackupSpy<S> {
    fn backup(&mut self, _to: &Path) -> Result<(), StoreFault> {
        Err(StoreFault::Unavailable {
            message: "the test spy has no backup file".to_owned(),
        })
    }

    fn sync(&mut self) -> Result<(), StoreFault> {
        self.syncs.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

struct Fixture {
    app: AppHandle,
    actor: PlayerId,
    owner: PlayerId,
    entity: EntityId,
    router: axum::Router,
    syncs: Arc<AtomicUsize>,
    files: tempfile::TempDir,
}

fn fixture() -> Fixture {
    fixture_with(Arc::new(FixtureSource::new()))
}

fn fixture_with(content: Arc<dyn ReferenceSource>) -> Fixture {
    let mut builder = CampaignBuilder::new("Curse of the Vault");
    let dm = builder.dm("Dungeon Master");
    let owner = builder.player("Owner");
    builder.player("Other");
    let mut campaign: Campaign = builder.build();
    for (seat, token) in [(dm, TOKEN), (owner, PLAYER_TOKEN)] {
        campaign
            .players
            .iter_mut()
            .find(|player| player.id == seat)
            .expect("the seat exists")
            .token_hash = Some(hash_token(token));
    }
    let mut stats = StatblockBuilder::character();
    stats.abilities(Abilities::all(10)).hp(32, 32);
    let mut entity = stats
        .build_entity(EntityKind::Pc, EntityId::new(), "Aria", dm)
        .expect("abilities and hp are set");
    entity.acl.clear();
    let entity_id = entity.id;
    let entity = AnyEntity::from(entity);

    let mut store = MemoryStore::new();
    CampaignStore::apply(
        &mut store,
        &StatePatch {
            campaign: Some(&campaign),
            upserts: vec![&entity],
            ..StatePatch::default()
        },
    )
    .expect("the fixture is a valid patch");
    let snapshot = CampaignStore::load(&store).expect("the fixture loaded");
    let syncs = Arc::new(AtomicUsize::new(0));
    let store = BackupSpy {
        inner: store,
        syncs: Arc::clone(&syncs),
    };
    let app = AppHandle::start(
        store,
        VerifiedSnapshot::new(snapshot).expect("the fixture roster is indexable"),
        Box::new(ServerEnv::with_rng(
            Arc::clone(&content),
            Box::new(ChaChaRng::from_seed([11; 32])),
        )),
        content,
    )
    .expect("the actor starts");
    let files = tempfile::tempdir().expect("a temporary directory");
    let app = app.with_files(FileStore::new(files.path().join("files")));
    let state = state_for(
        app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        false,
        test_bound(),
    );
    let router = routes::router(state);
    Fixture {
        app,
        actor: dm,
        owner,
        entity: entity_id,
        router,
        syncs,
        files,
    }
}

fn auth_request(method: Method, uri: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .expect("the request builds")
}

fn auth_json(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("the request builds")
}

fn player_request(method: Method, uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .expect("the request builds")
}

fn invite_token(invite_url: &str) -> &str {
    invite_url
        .split_once("#token=")
        .expect("the invite carries a token fragment")
        .1
}

async fn send(router: &axum::Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the router responds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("the body collects");
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("the response is JSON")
    };
    (status, body)
}

#[tokio::test]
async fn health_campaign_save_and_auth_are_wired() {
    let fixture = fixture();

    let (status, body) = send(
        &fixture.router,
        Request::builder()
            .uri("/api/v1/health")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/health")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["campaign_name"], "Curse of the Vault");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert!(body["campaign_id"].is_string());

    let (status, body) = send(
        &fixture.router,
        Request::builder()
            .uri("/ws?token=wrong")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/campaign"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "Curse of the Vault");
    assert_eq!(body["viewer"], json!(fixture.actor));
    assert_eq!(body["roster"].as_array().expect("a roster").len(), 3);

    let (status, _) = send(
        &fixture.router,
        auth_request(Method::POST, "/api/v1/campaign/save"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(fixture.syncs.load(Ordering::SeqCst), 1);

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn commands_update_the_entity_and_project_the_outcome() {
    let fixture = fixture();

    let (status, body) = send(
        &fixture.router,
        auth_json(
            "/api/v1/commands",
            json!({"type": "apply_damage", "entity": fixture.entity, "amount": 12}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["views"].as_array().expect("views").len(), 1);
    assert_eq!(body["executed"]["events"][0]["type"], "entity_changed");
    assert_eq!(body["executed"]["warnings"], json!([]));

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, &format!("/api/v1/entities/{}", fixture.entity)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], json!(fixture.entity));
    assert_eq!(body["rev"], 1);

    let (status, body) = send(
        &fixture.router,
        auth_request(
            Method::GET,
            &format!("/api/v1/entities/{}/sheet", fixture.entity),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["entity"], json!(fixture.entity));
    assert_eq!(body["rev"], 1);
    assert!(body["sheet"]["values"]["ac"].is_object());

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/entities?kind=pc"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().expect("entities").len(), 1);

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/entities?kind=monster"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([]));

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/entities?kind=dragon"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "malformed");

    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/feed")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["entries"], json!([]));
    assert_eq!(body["trimmed_before"], Value::Null);

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn malformed_and_unknown_commands_use_the_safe_error_shape() {
    let fixture = fixture();

    let (status, body) = send(
        &fixture.router,
        auth_json("/api/v1/commands", json!({"type": "apply_damage"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "malformed");

    let (status, body) = send(
        &fixture.router,
        auth_json("/api/v1/commands", json!({"type": "future_command"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "unsupported_command");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn origin_and_rate_limits_are_enforced() {
    let fixture = fixture();

    let (status, body) = send(
        &fixture.router,
        Request::builder()
            .uri("/api/v1/health")
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(ORIGIN, "http://evil.example")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "origin_denied");

    let (status, _) = send(
        &fixture.router,
        Request::builder()
            .uri("/api/v1/health")
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(ORIGIN, ALLOWED_ORIGIN)
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    for attempt in 0..8 {
        let (status, _) = send(
            &fixture.router,
            Request::builder()
                .uri("/api/v1/health")
                .header(AUTHORIZATION, "Bearer wrong")
                .body(Body::empty())
                .expect("the request builds"),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {attempt}");
    }
    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/health")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "auth_rate_limited");

    let (status, headers, _) =
        send_raw(&fixture.router, auth_request(Method::GET, "/api/v1/health")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        headers
            .get(RETRY_AFTER)
            .expect("a retry-after header on a rate limit"),
        "60"
    );

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_dm_sees_and_chooses_the_packs() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("a temporary directory");
    let pack = root.path().join("reference/pack.home");
    fs::create_dir_all(&pack).expect("the folder");
    fs::write(
        pack.join("pack.toml"),
        "name = \"Home\"\nlicense = \"mine\"",
    )
    .expect("the pack");
    let shelf = Shelf::open(ShelfPaths {
        shipped: root.path().join("shipped"),
        reference: root.path().join("reference"),
        choice: root.path().join("packs.json"),
    });
    let router = routes::router(state_for(
        fixture.app.clone().with_shelf(shelf),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        false,
        test_bound(),
    ));

    let (status, body) = send(&router, auth_request(Method::GET, "/api/v1/packs")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["packs"][0],
        json!({
            "name": "pack.home", "title": "Home", "license": "mine", "used": true, "by_hand": true,
            "about": { "kind": "homebrew" }, "origin": "by_hand",
        })
    );

    let nowhere = root.path().display().to_string();
    let choice = json!({ "off": ["pack.home"], "folders": [nowhere] });
    let request = |body: String| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/packs")
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .expect("the request builds")
    };
    let (status, body) = send(&router, request(choice.to_string())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let packs = body["packs"].as_array().expect("a list");
    assert_eq!(packs.len(), 2);
    let home = packs.iter().find(|pack| pack["name"] == "pack.home");
    assert_eq!(home.map(|pack| &pack["used"]), Some(&json!(false)));
    let folder = packs.iter().find(|pack| pack["folder"] == json!(nowhere));
    assert!(folder.is_some_and(|pack| pack["problem"].is_string()));

    let (status, _) = send(&router, request("[]".to_owned())).await;
    assert!(status.is_client_error());
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_dm_drafts_keeps_and_changes_an_entry() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("a temporary directory");
    let shelf = Shelf::open(ShelfPaths {
        shipped: root.path().join("shipped"),
        reference: root.path().join("reference"),
        choice: root.path().join("packs.json"),
    });
    let router = routes::router(state_for(
        fixture.app.clone().with_shelf(shelf),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        false,
        test_bound(),
    ));
    let post = |path: &str, body: &Value| {
        Request::builder()
            .method(Method::POST)
            .uri(path)
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("the request builds")
    };
    let (draft, entries) = ("/api/v1/packs/draft", "/api/v1/packs/entries");

    let pasted = json!({ "kind": "item", "text": "Odd Hat\nIt is odd." });
    let (status, body) = send(&router, post(draft, &pasted)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let text = body["text"].as_str().expect("a text").to_owned();
    assert!(text.contains("name = \"Odd Hat\""), "{text}");
    let rule = json!({ "kind": "rule", "text": "" });
    let (status, _) = send(&router, post(draft, &rule)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let entry = json!({ "pack": "pack.home", "kind": "item", "text": text });
    let (status, body) = send(&router, post(entries, &entry)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "id": "pack.home:item/odd-hat" }));
    let (_, body) = send(&router, post(entries, &entry)).await;
    assert!(
        body["id"].is_null() && body["problem"].is_string(),
        "{body}"
    );
    let mut changed = entry;
    changed["instead"] = json!("pack.home:item/odd-hat");
    changed["text"] = json!(text.replace("It is odd.", "It is even."));
    let (_, body) = send(&router, post(entries, &changed)).await;
    assert_eq!(body, json!({ "id": "pack.home:item/odd-hat" }));

    let file = |id: &str| auth_request(Method::GET, &format!("{entries}/{id}"));
    let (status, body) = send(&router, file("pack.home:item/odd-hat")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["text"], changed["text"]);
    let (status, _) = send(&router, file("pack.home:item/no-hat")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&router, file("nonsense")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    fs::remove_dir_all(root.path().join("reference")).expect("the folder goes");
    fs::write(root.path().join("reference"), "").expect("a file in the way");
    let (status, _) = send(&router, post(entries, &changed)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_valid_player_token_is_forbidden_on_dm_routes() {
    let fixture = fixture();
    let state = state_for(
        fixture.app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        true,
        test_bound(),
    );
    let router = routes::router(state);
    let player_request = |method: Method, uri: &str| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(AUTHORIZATION, format!("Bearer {PLAYER_TOKEN}"))
            .body(Body::empty())
            .expect("the request builds")
    };

    let (status, body) = send(&router, player_request(Method::GET, "/api/v1/campaign")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["viewer"], json!(fixture.owner));

    let (status, body) = send(
        &router,
        player_request(Method::POST, "/api/v1/campaign/save"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "unauthorized");
    assert_eq!(fixture.syncs.load(Ordering::SeqCst), 0);

    for method in [Method::GET, Method::POST] {
        let (status, body) = send(&router, player_request(method, "/api/v1/packs")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }

    for path in ["/api/v1/packs/draft", "/api/v1/packs/entries"] {
        let (status, _) = send(&router, player_request(Method::POST, path)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let file = "/api/v1/packs/entries/pack.home:item/hat";
    let (status, _) = send(&router, player_request(Method::GET, file)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = send(&router, player_request(Method::GET, "/api/v1/diagnostics")).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "unauthorized");

    let (status, body) = send(
        &router,
        Request::builder()
            .uri("/api/v1/campaign")
            .header(AUTHORIZATION, "Bearer not-a-roster-token")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    fixture
        .app
        .execute(
            fixture.actor,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: None,
            },
        )
        .await
        .expect("the DM revokes the player token");
    let (status, _) = send(&router, player_request(Method::GET, "/api/v1/campaign")).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a revoked token stops authenticating without a restart"
    );

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn oversized_bodies_return_the_transport_error() {
    let fixture = fixture();
    let payload = " ".repeat(MAX_BODY_BYTES + 1);
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/commands")
        .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(payload))
        .expect("the request builds");

    let (status, body) = send(&fixture.router, request).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "payload_too_large");
    fixture.app.shutdown().await.expect("the actor stops");
}

fn upload(entity: impl std::fmt::Display, name: &str, token: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/entities/{entity}/files?name={name}"))
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body.to_owned()))
        .expect("the request builds")
}

/// Shares the fixture's entity with its player at `level`, or with nobody.
async fn share(fixture: &Fixture, level: Option<&str>) {
    let acl = level.map_or_else(
        || json!([]),
        |level| json!([{"player": fixture.owner, "level": level}]),
    );
    let command = json!({"type": "set_acl", "entity": fixture.entity, "acl": acl});
    let (status, _) = send(&fixture.router, auth_json("/api/v1/commands", command)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn an_attached_file_is_read_by_those_who_read_the_document() {
    let fixture = fixture();
    let entity = fixture.entity;

    let (status, body) = send(
        &fixture.router,
        upload(entity, "My%20map.png", TOKEN, "pixels"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let file = &body["views"][0]["files"][0];
    assert_eq!(file["name"], "My map.png");
    assert_eq!(file["size"], 6);
    let uri = format!(
        "/api/v1/entities/{entity}/files/{}",
        file["id"].as_str().expect("an id")
    );

    let read = async |token: &str| {
        let request = player_request(Method::GET, &uri, token);
        fixture
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router responds")
    };
    let response = read(TOKEN).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[CONTENT_TYPE], "image/png");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    let bytes = to_bytes(response.into_body(), 100).await.expect("a body");
    assert_eq!(&bytes[..], b"pixels");

    assert_ne!(read(PLAYER_TOKEN).await.status(), StatusCode::OK);
    share(&fixture, Some("read")).await;
    assert_eq!(read(PLAYER_TOKEN).await.status(), StatusCode::OK);
    share(&fixture, None).await;
    assert_ne!(read(PLAYER_TOKEN).await.status(), StatusCode::OK);

    let remove = json!({"type": "remove_file", "entity": entity, "file": file["id"]});
    let (status, _) = send(&fixture.router, auth_json("/api/v1/commands", remove)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(read(TOKEN).await.status(), StatusCode::NOT_FOUND);
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn only_those_who_may_write_attach_files() {
    let fixture = fixture();
    let entity = fixture.entity;
    let attach = async |token: &str| {
        send(&fixture.router, upload(entity, "a.txt", token, "text"))
            .await
            .0
    };

    assert_ne!(attach(PLAYER_TOKEN).await, StatusCode::OK);
    share(&fixture, Some("read")).await;
    assert_eq!(attach(PLAYER_TOKEN).await, StatusCode::FORBIDDEN);
    share(&fixture, Some("write")).await;
    assert_eq!(attach(PLAYER_TOKEN).await, StatusCode::OK);
    assert_eq!(attach("wrong").await, StatusCode::UNAUTHORIZED);
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_player_cannot_name_a_file_of_another_document() {
    let fixture = fixture();
    let secret = fixture.entity;
    let (_, body) = send(&fixture.router, upload(secret, "secret.txt", TOKEN, "x")).await;
    let file = body["views"][0]["files"][0].clone();

    // Through the player's own document, which has no such file.
    let own = EntityId::new();
    let mut draft = Entity::builder(
        EntityKind::Note,
        own,
        "Diary",
        fixture.owner,
        NoteBody {
            text: String::new(),
        },
    )
    .build()
    .expect("a note body fits its kind");
    let create = |entity: &Entity<NoteBody>| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/commands")
            .header(AUTHORIZATION, format!("Bearer {PLAYER_TOKEN}"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"type": "create_entity", "entity": entity}).to_string(),
            ))
            .expect("the request builds")
    };
    draft.files = vec![serde_json::from_value(file.clone()).expect("an attached file")];
    let (status, _) = send(&fixture.router, create(&draft)).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a draft cannot bring files"
    );

    draft.files.clear();
    let (status, _) = send(&fixture.router, create(&draft)).await;
    assert_eq!(status, StatusCode::OK);
    let id = file["id"].as_str().expect("an id");
    let uri = format!("/api/v1/entities/{own}/files/{id}");
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, &uri, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let attach = json!({"type": "attach_file", "entity": own, "file": file});
    let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", attach)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "unsupported_command");
    fixture.app.shutdown().await.expect("the actor stops");
}

fn import(token: &str, body: Vec<u8>) -> Request<Body> {
    let mut request = player_request(Method::POST, IMPORT_SHEET_ROUTE, token);
    *request.body_mut() = Body::from(body);
    request
}

#[tokio::test]
async fn a_filled_in_sheet_is_read_but_not_stored() {
    // Arrange
    let fixture = fixture();
    let pdf = character_sheet(
        &[
            ("CharacterName", "Brakka"),
            ("ClassLevel", "Fighter 3"),
            ("HPMax", "30"),
        ],
        &[],
    );
    let entities = || {
        send(
            &fixture.router,
            auth_request(Method::GET, "/api/v1/entities"),
        )
    };
    let (_, before) = entities().await;

    // Act
    let (status, body) = send(&fixture.router, import(PLAYER_TOKEN, pdf)).await;

    // Assert
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["sheet"]["name"], "Brakka");
    assert_eq!(body["sheet"]["owner"], json!(fixture.owner));
    assert_eq!(entities().await.1, before);

    let mut draft = body["sheet"].clone();
    draft["kind"] = json!("pc");
    let command = json!({"type": "create_entity", "entity": draft});
    let mut request = player_request(Method::POST, "/api/v1/commands", PLAYER_TOKEN);
    request
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    *request.body_mut() = Body::from(command.to_string());
    let (status, body) = send(&fixture.router, request).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the draft is a valid entity: {body}"
    );
    fixture.app.shutdown().await.expect("the actor stops");
}

/// The PDF of a character, as `token` gets it.
async fn exported(fixture: &Fixture, entity: EntityId, token: &str) -> (StatusCode, Vec<u8>) {
    let request = player_request(Method::GET, &entity_pdf_path(entity), token);
    let response = fixture
        .router
        .clone()
        .oneshot(request)
        .await
        .expect("the router is infallible");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), MAX_FILE_BYTES)
        .await
        .expect("the body is readable");
    (status, bytes.to_vec())
}

fn player_command(command: &Value) -> Request<Body> {
    let mut request = player_request(Method::POST, "/api/v1/commands", PLAYER_TOKEN);
    request
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    *request.body_mut() = Body::from(command.to_string());
    request
}

#[tokio::test]
async fn an_exported_character_comes_back_as_a_copy_or_as_itself() {
    // Arrange
    let fixture = fixture();
    let aria = fixture.entity;
    let (status, pdf) = exported(&fixture, aria, TOKEN).await;
    assert_eq!(status, StatusCode::OK);
    assert!(pdf.starts_with(b"%PDF-"));

    // Act: the original is still there, although this player cannot read it.
    let (status, copy) = send(&fixture.router, import(PLAYER_TOKEN, pdf.clone())).await;

    // Assert
    assert_eq!(status, StatusCode::OK);
    assert_eq!(copy["carried"], json!({"newer": false}));
    assert_eq!(copy["unread"], json!([]));
    assert_eq!(copy["sheet"]["name"], "Aria");
    assert_eq!(copy["sheet"]["owner"], json!(fixture.owner));
    assert_eq!(copy["sheet"]["origin"], json!(aria));
    assert_ne!(copy["sheet"]["id"], json!(aria));
    assert_eq!(copy["update"], Value::Null, "it belongs to somebody else");
    let add = json!({"type": "import_character", "character": copy["sheet"]});
    let (status, body) = send(&fixture.router, player_command(&add)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let delete = json!({"type": "delete_entity", "entity": aria});
    let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", delete)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, back) = send(&fixture.router, import(PLAYER_TOKEN, pdf)).await;
    assert_eq!(back["sheet"]["id"], json!(aria));
    assert_eq!(back["sheet"]["origin"], Value::Null);
    fixture.app.shutdown().await.expect("the actor stops");
}

fn carried(pdf: &[u8]) -> CharacterFile {
    let pdf = PdfFile::read(pdf).expect("this is a PDF");
    let read = CharacterFile::from_pdf(&pdf).expect("the data is whole");
    read.expect("the PDF carries a character").file
}

fn printed(file: &CharacterFile) -> Vec<u8> {
    file.to_pdf(&EmptyReference).expect("nothing to look up")
}

/// What the client sends back after it read `imported`.
fn update_of(imported: &Value, choices: &Value) -> Value {
    json!({
        "character": imported["sheet"],
        "shared": imported["update"]["shared"],
        "choices": choices,
    })
}

#[tokio::test]
async fn a_changed_character_updates_the_one_in_the_campaign() {
    // Arrange: Aria leaves, gets a name and coins outside, and coins inside.
    let fixture = fixture();
    let aria = fixture.entity;
    let (_, pdf) = exported(&fixture, aria, TOKEN).await;
    let file = carried(&pdf);
    let mut outside = file.character().clone();
    outside.name = "Aria the Bold".to_owned();
    outside.body.coins.gp = 7;
    let pdf = printed(&file.changed(outside, UnixTime::from_seconds(4_000_000_000)));
    let coins = json!({"type": "edit_statblock", "entity": aria, "edit": {
        "coins": {"cp": 0, "sp": 0, "ep": 0, "gp": 50, "pp": 0},
    }});
    let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", coins)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Act: the file is read, the plan asked for, and the update made.
    let (_, imported) = send(&fixture.router, import(TOKEN, pdf)).await;
    assert_eq!(imported["update"]["entity"], json!(aria));
    assert_eq!(imported["update"]["shared"]["name"], "Aria");
    let path = EntityUpdatePlan::path(aria);
    let update = update_of(&imported, &json!({}));
    let (status, plan) = send(&fixture.router, auth_json(&path, update)).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["taken"], json!(["name"]));
    assert_eq!(plan["questions"], json!(["coins"]));
    assert_eq!(plan["ours"]["name"], "Aria");
    let request = json!({
        "update": update_of(&imported, &json!({"from_file": ["coins"]})),
        "exported_at": imported["update"]["exported_at"],
        "expected_rev": plan["rev"],
    });
    let path = EntityUpdate::path(aria);
    let (status, body) = send(&fixture.router, auth_json(&path, request.clone())).await;

    // Assert
    assert_eq!(status, StatusCode::OK, "{body}");
    let uri = format!("/api/v1/entities/{aria}");
    let (_, after) = send(&fixture.router, auth_request(Method::GET, &uri)).await;
    assert_eq!(after["name"], "Aria the Bold");
    assert_eq!(after["body"]["coins"]["gp"], 7);
    assert_eq!(after["rev"], json!(plan["rev"].as_u64().map(|rev| rev + 1)));
    assert_eq!(after["files"][0]["name"], "Before the update.pdf");
    let backup = format!(
        "{uri}/files/{}",
        after["files"][0]["id"].as_str().expect("an id")
    );
    let (_, _, backup) = send_raw(&fixture.router, auth_request(Method::GET, &backup)).await;
    let backup = carried(&backup);
    assert_eq!(backup.character().name, "Aria");
    assert_eq!(backup.character().body.coins.gp, 50);

    // An answer to an old sheet is refused, and its backup is not kept.
    let (status, _) = send(&fixture.router, auth_json(&path, request)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let kept = fs::read_dir(fixture.files.path().join("files"));
    assert_eq!(kept.expect("the directory is there").count(), 1);
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn an_update_without_a_change_leaves_nothing_behind() {
    let fixture = fixture();
    let aria = fixture.entity;
    let (_, pdf) = exported(&fixture, aria, TOKEN).await;
    let (_, imported) = send(&fixture.router, import(TOKEN, pdf)).await;
    let uri = format!("/api/v1/entities/{aria}");
    let (_, before) = send(&fixture.router, auth_request(Method::GET, &uri)).await;

    let request = json!({
        "update": update_of(&imported, &json!({})),
        "exported_at": imported["update"]["exported_at"], "expected_rev": before["rev"],
    });
    let update = auth_json(&EntityUpdate::path(aria), request);
    let (status, body) = send(&fixture.router, update).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, after) = send(&fixture.router, auth_request(Method::GET, &uri)).await;
    assert_eq!(after, before);
    let kept = fs::read_dir(fixture.files.path().join("files"));
    assert_eq!(kept.map_or(0, Iterator::count), 0);
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_pdf_of_the_first_import_says_what_both_had() {
    // Arrange: a character made outside comes in with its PDF.
    let fixture = fixture();
    let saved = |character: StatblockEntity, seconds| {
        printed(&CharacterFile::new(
            character,
            UnixTime::from_seconds(seconds),
        ))
    };
    let (_, aria) = exported(&fixture, fixture.entity, TOKEN).await;
    let mut made = carried(&aria).into_character();
    made.id = EntityId::new();
    made.name = "Borin".to_owned();
    let first = saved(made.clone(), 2_000);
    let (_, imported) = send(&fixture.router, import(PLAYER_TOKEN, first.clone())).await;
    assert_eq!(imported["update"], Value::Null);
    let add = json!({"type": "import_character", "character": imported["sheet"]});
    let (status, body) = send(&fixture.router, player_command(&add)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let offer = async |seconds| {
        let mut later = made.clone();
        later.name = "Borin the Old".to_owned();
        let request = import(PLAYER_TOKEN, saved(later, seconds));
        let (_, imported) = send(&fixture.router, request).await;
        assert_eq!(imported["update"]["entity"], json!(made.id));
        imported["update"]["shared"]["name"].clone()
    };
    assert_eq!(offer(3_000).await, Value::Null, "no PDF is attached yet");

    // Act
    for (name, bytes) in [
        ("notes.pdf", b"no PDF".to_vec()),
        ("Aria.pdf", aria),
        ("Borin.PDF", first),
    ] {
        let path = attach_file_path(made.id, name);
        let mut request = player_request(Method::POST, &path, PLAYER_TOKEN);
        *request.body_mut() = Body::from(bytes);
        let (status, body) = send(&fixture.router, request).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    // Assert
    assert_eq!(offer(3_000).await, "Borin");
    assert_eq!(
        offer(1_000).await,
        Value::Null,
        "an older file did not come from the one that was imported"
    );
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_next_pdf_is_compared_with_the_last_one_merged() {
    // Arrange: a character from the builder, with its PDF attached.
    let fixture = fixture();
    let at = UnixTime::from_seconds;
    let earns = |file: &CharacterFile, gp, seconds| {
        let mut character = file.character().clone();
        character.body.coins.gp = gp;
        file.clone().changed(character, at(seconds))
    };
    let (_, aria) = exported(&fixture, fixture.entity, TOKEN).await;
    let mut made = carried(&aria).into_character();
    made.id = EntityId::new();
    let first = CharacterFile::new(made, at(1_000));
    let id = first.character().id;
    let add = json!({"type": "import_character", "character": first.character()});
    let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", add)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = attach_file_path(id, "Borin.pdf");
    let mut request = player_request(Method::POST, &path, TOKEN);
    *request.body_mut() = Body::from(printed(&first));
    let (status, body) = send(&fixture.router, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let planned = async |file: &CharacterFile| {
        let (_, imported) = send(&fixture.router, import(TOKEN, printed(file))).await;
        let update = update_of(&imported, &json!({}));
        let path = EntityUpdatePlan::path(id);
        let (status, plan) = send(&fixture.router, auth_json(&path, update)).await;
        assert_eq!(status, StatusCode::OK, "{plan}");
        (imported, plan)
    };
    let laptop = earns(&first, 7, 2_000);

    // Act
    let (imported, plan) = planned(&laptop).await;
    assert_eq!(plan["taken"], json!(["coins"]));
    let request = json!({
        "update": update_of(&imported, &json!({})),
        "exported_at": imported["update"]["exported_at"],
        "expected_rev": plan["rev"],
    });
    let path = EntityUpdate::path(id);
    let (status, body) = send(&fixture.router, auth_json(&path, request)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Assert
    let nothing = json!([]);
    let (_, same) = planned(&laptop).await;
    assert_eq!((&same["taken"], &same["questions"]), (&nothing, &nothing));
    let (_, next) = planned(&earns(&laptop, 9, 3_000)).await;
    assert_eq!(next["taken"], json!(["coins"]));
    assert_eq!(next["questions"], nothing, "the last update answered this");
    // A PDF from another device never saw the seven coins.
    let (_, other) = planned(&earns(&first, 9, 4_000)).await;
    assert_eq!(other["questions"], json!(["coins"]));
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn only_who_may_write_the_sheet_plans_and_makes_an_update() {
    let fixture = fixture();
    let aria = fixture.entity;
    let (_, pdf) = exported(&fixture, aria, TOKEN).await;
    let (_, imported) = send(&fixture.router, import(TOKEN, pdf)).await;
    let update = update_of(&imported, &json!({"everything": true}));
    let request = json!({"update": update, "exported_at": 0, "expected_rev": 0});

    for (path, body) in [
        (EntityUpdatePlan::path(aria), update),
        (EntityUpdate::path(aria), request),
    ] {
        let mut sent = auth_json(&path, body);
        let token = format!("Bearer {PLAYER_TOKEN}");
        sent.headers_mut()
            .insert(AUTHORIZATION, token.parse().expect("a header"));
        let (status, _) = send(&fixture.router, sent).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        let (status, _) = send(&fixture.router, auth_json(&path, json!({}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
    }
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn only_who_reads_the_whole_sheet_exports_it() {
    let fixture = fixture();
    let aria = fixture.entity;
    let left_out = EntityExport::path(aria);

    let (status, body) = send(
        &fixture.router,
        player_request(Method::GET, &left_out, TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"files": [], "companions": [], "effects": []}));

    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, &left_out, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for (entity, token, expected) in [
        (aria, PLAYER_TOKEN, StatusCode::FORBIDDEN),
        (aria, "wrong", StatusCode::UNAUTHORIZED),
        (EntityId::new(), TOKEN, StatusCode::NOT_FOUND),
    ] {
        let (status, _) = exported(&fixture, entity, token).await;
        assert_eq!(status, expected);
    }
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn two_characters_in_one_file_are_refused_with_a_reason() {
    // Arrange
    let fixture = fixture();
    let (_, first) = exported(&fixture, fixture.entity, TOKEN).await;
    let rename = json!({"type": "rename_entity", "entity": fixture.entity, "name": "Borin"});
    let (status, _) = send(&fixture.router, auth_json("/api/v1/commands", rename)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, second) = exported(&fixture, fixture.entity, TOKEN).await;

    // Act
    let both = import(PLAYER_TOKEN, merged(&[&first, &second]));
    let (status, body) = send(&fixture.router, both).await;

    // Assert
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "character_unreadable");
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn only_members_read_sheets_and_another_file_is_none() {
    let fixture = fixture();

    let (status, _) = send(&fixture.router, import("wrong", Vec::new())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for file in [b"not a PDF".to_vec(), Vec::new()] {
        let answer = send(&fixture.router, import(TOKEN, file)).await;
        assert_eq!(answer, (StatusCode::OK, Value::Null));
    }
    let too_large = vec![b'x'; MAX_FILE_BYTES + 1];
    let (status, _) = send(&fixture.router, import(TOKEN, too_large)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn an_upload_may_be_larger_than_a_command_but_has_a_limit() {
    let fixture = fixture();
    let entity = fixture.entity;
    let large = "x".repeat(MAX_BODY_BYTES + 1);
    let (status, _) = send(&fixture.router, upload(entity, "a.pdf", TOKEN, &large)).await;
    assert_eq!(status, StatusCode::OK);

    let too_large = "x".repeat(MAX_FILE_BYTES + 1);
    let (status, body) = send(&fixture.router, upload(entity, "b.pdf", TOKEN, &too_large)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "payload_too_large");
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn reference_search_entry_and_sources_are_available() {
    let fixture = fixture();

    let (status, body) = send(
        &fixture.router,
        auth_request(
            Method::GET,
            "/api/v1/reference/search?q=fire&kind=spell&limit=5",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().expect("hits").len(), 1);
    assert_eq!(body[0]["id"], "fixture:spell/fire-bolt");

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/reference/fixture:spell/fire-bolt"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "Fire Bolt");

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/reference/sources"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.as_array().expect("sources").is_empty());

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/reference/fixture:spell/missing"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/reference/search?kind=dragon"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "malformed");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn everybody_gets_the_spells_with_their_level_and_classes() {
    let fixture = fixture();
    let route = "/api/v1/reference/spells";

    let (status, spells) = send(
        &fixture.router,
        player_request(Method::GET, route, PLAYER_TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let names: Vec<_> = spells
        .as_array()
        .expect("a list")
        .iter()
        .map(|spell| (spell["name"].as_str(), spell["level"].as_u64()))
        .collect();
    assert_eq!(
        names,
        [
            (Some("Cinder Fan"), Some(1)),
            (Some("Fire Bolt"), Some(0)),
            (Some("Recall"), Some(3)),
            (Some("Shield"), Some(1)),
        ]
    );
    assert_eq!(spells[3]["id"], "fixture:spell/shield");
    assert_eq!(
        spells[3]["classes"],
        serde_json::json!(["Sorcerer", "Wizard"])
    );
}

#[tokio::test]
async fn browsing_lists_a_whole_kind_with_what_it_can_be_filtered_by() {
    let fixture = fixture();
    let browse = async |query: &str| {
        let route = format!("/api/v1/reference/browse{query}");
        let request = player_request(Method::GET, &route, PLAYER_TOKEN);
        send(&fixture.router, request).await
    };

    let (status, spells) = browse("?kind=spell").await;
    assert_eq!(status, StatusCode::OK);
    let spells = spells.as_array().expect("a list");
    assert_eq!(spells.len(), 4, "without a text it is all of them");
    let bolt = spells.iter().find(|spell| spell["name"] == "Fire Bolt");
    let facts = &bolt.expect("the spell")["facts"];
    assert_eq!(facts["type"], "spell");
    assert_eq!(facts["damage_types"], serde_json::json!(["fire"]));

    let (_, found) = browse("?q=fire&kind=spell,item").await;
    let names: Vec<_> = found.as_array().expect("a list").iter().collect();
    assert_eq!(names.len(), 2);
    assert_eq!(names[0]["name"], "Fire Bolt", "the best match comes first");
    let (_, all) = browse("").await;
    assert!(all.as_array().expect("a list").len() > 10);
    let (status, _) = browse("?kind=dragon").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn dm_only_entries_reach_a_player_once_their_sheet_links_to_them() {
    let data = tempfile::tempdir().expect("a temporary directory");
    let pack = data.path().join("pack.home");
    for folder in ["items", "classes"] {
        fs::create_dir_all(pack.join(folder)).expect("the pack folders");
    }
    fs::write(pack.join("pack.toml"), "name = \"Home\"").expect("the manifest");
    fs::write(
        pack.join("classes/seer.md"),
        "+++\nname = \"Seer\"\ndm_only = true\nhit_die = \"d6\"\n+++\nIt sees.",
    )
    .expect("the class");
    for file in ["idol.png", "notes.html"] {
        fs::write(pack.join("items").join(file), "bytes").expect("a linked file");
    }
    let linked = " ![Idol](idol.png) [Notes](notes.html)";
    for (slug, facts, links) in [("idol", "dm_only = true", linked), ("idol-copy", "", "")] {
        fs::write(
            pack.join(format!("items/{slug}.md")),
            format!("+++\nname = \"Idol\"\n{facts}\n+++\nIt hums.{links}"),
        )
        .expect("the entry");
    }
    let layered = IndexedSources::layered(&data.path().join("none"), data.path());
    let fixture = fixture_with(Arc::new(layered.source));
    let search = "/api/v1/reference/search?q=idol&limit=1";
    let idol = "/api/v1/reference/pack.home:item/idol";
    let picture = "/api/v1/reference/files/pack.home/items/idol.png";
    let page = "/api/v1/reference/files/pack.home/items/notes.html";
    for (request, expected) in [
        (auth_request(Method::GET, picture), StatusCode::OK),
        (
            player_request(Method::GET, picture, PLAYER_TOKEN),
            StatusCode::NOT_FOUND,
        ),
        (
            auth_request(Method::GET, "/api/v1/reference/files/pack.home/pack.toml"),
            StatusCode::NOT_FOUND,
        ),
    ] {
        let response = fixture.router.clone().oneshot(request).await;
        assert_eq!(response.expect("an answer").status(), expected);
    }

    let (_, hits) = send(&fixture.router, auth_request(Method::GET, search)).await;
    assert_eq!(hits[0]["id"], "pack.home:item/idol", "the DM finds it");
    let (status, _) = send(&fixture.router, auth_request(Method::GET, idol)).await;
    assert_eq!(status, StatusCode::OK);

    let (_, hits) = send(
        &fixture.router,
        player_request(Method::GET, search, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(hits.as_array().expect("hits").len(), 1);
    assert_eq!(hits[0]["id"], "pack.home:item/idol-copy");
    for query in ["?kind=item", "?q=idol"] {
        let browse = format!("/api/v1/reference/browse{query}");
        let (_, listed) = send(&fixture.router, auth_request(Method::GET, &browse)).await;
        assert_eq!(listed.as_array().expect("a list").len(), 2);
        let request = player_request(Method::GET, &browse, PLAYER_TOKEN);
        let (_, listed) = send(&fixture.router, request).await;
        assert_eq!(listed.as_array().expect("a list").len(), 1);
        assert_eq!(listed[0]["id"], "pack.home:item/idol-copy");
    }
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, idol, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    for command in [
        Command::AddInventoryItem {
            entity: fixture.entity,
            item: Box::new(InventoryItem::Ref(ContentRef {
                id: RefId::parse("pack.home:item/idol").expect("a literal id"),
                name: "Idol".to_owned(),
            })),
            qty: 1,
            state: ItemState::Carried,
            attuned: false,
            notes: String::new(),
            expected_rev: None,
            unidentified: None,
        },
        Command::TransferEntity {
            entity: fixture.entity,
            recipient: fixture.owner,
            expected_rev: None,
        },
    ] {
        fixture
            .app
            .execute(fixture.actor, command)
            .await
            .expect("the DM hands the sheet over");
    }
    let (status, body) = send(
        &fixture.router,
        player_request(Method::GET, idol, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body["description"]
            .as_str()
            .is_some_and(|text| text.starts_with("It hums."))
    );
    for (path, media_type, disposition) in [
        (picture, "image/png", "inline"),
        (page, "application/octet-stream", "attachment"),
    ] {
        let request = player_request(Method::GET, path, PLAYER_TOKEN);
        let response = fixture.router.clone().oneshot(request).await;
        let response = response.expect("an answer");
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()[CONTENT_TYPE], media_type);
        assert_eq!(response.headers()[CONTENT_DISPOSITION], disposition);
    }

    let seer = "/api/v1/reference/pack.home:class/seer";
    let read_seer = || player_request(Method::GET, seer, PLAYER_TOKEN);
    let (status, _) = send(&fixture.router, read_seer()).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another hidden entry stays so"
    );
    let levels = vec![ClassLevel {
        id: ClassLevelId::new(),
        class: RefOrText::Ref(ContentRef {
            id: RefId::parse("pack.home:class/seer").expect("a literal id"),
            name: "Seer".to_owned(),
        }),
        level: 1,
        subclass: None,
        hit_die: None,
        caster: None,
    }];
    let edit = Command::EditStatblock {
        entity: fixture.entity,
        edit: Box::new(StatblockEdit {
            levels: Some(levels),
            ..StatblockEdit::default()
        }),
        expected_rev: None,
    };
    fixture
        .app
        .execute(fixture.actor, edit)
        .await
        .expect("the DM sets the class");
    let (status, _) = send(&fixture.router, read_seer()).await;
    assert_eq!(status, StatusCode::OK, "a class on the sheet can be read");

    fixture.app.shutdown().await.expect("the actor stops");
}

/// Everything the player can fetch about the campaign, as one text.
async fn all_a_player_sees(fixture: &Fixture) -> String {
    let mut seen = String::new();
    for uri in [
        "/api/v1/entities".to_owned(),
        format!("/api/v1/entities/{}", fixture.entity),
        format!("/api/v1/entities/{}/sheet", fixture.entity),
        "/api/v1/feed".to_owned(),
        "/api/v1/campaign".to_owned(),
    ] {
        let request = player_request(Method::GET, &uri, PLAYER_TOKEN);
        let (status, body) = send(&fixture.router, request).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        seen.push_str(&body.to_string());
    }
    seen
}

#[tokio::test]
async fn shared_loot_shows_a_player_only_what_they_know() {
    let data = tempfile::tempdir().expect("a temporary directory");
    let pack = data.path().join("pack.home");
    fs::create_dir_all(pack.join("items")).expect("the pack folders");
    fs::write(pack.join("pack.toml"), "name = \"Home\"").expect("the manifest");
    fs::write(
        pack.join("items/zorn.md"),
        "+++\nname = \"Ring of Zorn\"\ndm_only = true\n+++\nZorn made it.",
    )
    .expect("the entry");
    let layered = IndexedSources::layered(&data.path().join("none"), data.path());
    let fixture = fixture_with(Arc::new(layered.source));
    let share = async |unidentified| {
        let content = HandoutContent::Loot {
            item: InventoryItem::Ref(ContentRef {
                id: RefId::parse("pack.home:item/zorn").expect("a literal id"),
                name: "Ring of Zorn".to_owned(),
            }),
            qty: 1,
            unidentified,
        };
        let mut handout = Entity::builder(
            EntityKind::Handout,
            EntityId::new(),
            "From the chest",
            fixture.actor,
            HandoutBody { content },
        )
        .build()
        .expect("a handout kind pairs with a handout body");
        handout.acl = vec![AclEntry {
            player: fixture.owner,
            level: AclLevel::Read,
            field_mask: None,
        }];
        let command = Command::CreateEntity {
            entity: Box::new(AnyEntity::from(handout)),
        };
        fixture
            .app
            .execute(fixture.actor, command)
            .await
            .expect("the DM prepares the loot");
    };
    let page = || {
        let uri = "/api/v1/reference/pack.home:item/zorn";
        player_request(Method::GET, uri, PLAYER_TOKEN)
    };

    let transfer = Command::TransferEntity {
        entity: fixture.entity,
        recipient: fixture.owner,
        expected_rev: None,
    };
    fixture
        .app
        .execute(fixture.actor, transfer)
        .await
        .expect("the player gets a sheet");

    share(Some(ItemLook {
        name: "Plain ring".to_owned(),
        text: "It feels warm.".to_owned(),
    }))
    .await;
    let seen = all_a_player_sees(&fixture).await;
    assert!(seen.contains("Plain ring") && seen.contains("It feels warm."));
    for secret in ["Zorn", "zorn", "unidentified"] {
        assert!(!seen.contains(secret), "{secret} in {seen}");
    }
    let (status, _) = send(&fixture.router, page()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    share(None).await;
    assert!(all_a_player_sees(&fixture).await.contains("Ring of Zorn"));
    let (status, _) = send(&fixture.router, page()).await;
    assert_eq!(status, StatusCode::OK, "a shared handout opens its link");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn an_unidentified_item_works_without_telling_the_player_what_it_is() {
    let data = tempfile::tempdir().expect("a temporary directory");
    let pack = data.path().join("pack.home");
    fs::create_dir_all(pack.join("items")).expect("the pack folders");
    fs::write(pack.join("pack.toml"), "name = \"Home\"").expect("the manifest");
    fs::write(
        pack.join("items/zorn.md"),
        "+++\nname = \"Ring of Zorn\"\ndm_only = true\nattunement = true\n\
         [[bonus]]\nto = \"ac\"\nadd = 1\nwhen = \"equipped\"\n\
         [[bonus]]\nto = \"save\"\nadd = 1\n+++\nZorn made it.",
    )
    .expect("the entry");
    let layered = IndexedSources::layered(&data.path().join("none"), data.path());
    let fixture = fixture_with(Arc::new(layered.source));
    let add = |unidentified| Command::AddInventoryItem {
        entity: fixture.entity,
        item: Box::new(InventoryItem::Ref(ContentRef {
            id: RefId::parse("pack.home:item/zorn").expect("a literal id"),
            name: "Ring of Zorn".to_owned(),
        })),
        qty: 1,
        state: ItemState::Equipped,
        attuned: false,
        notes: String::new(),
        unidentified,
        expected_rev: None,
    };
    let look = ItemLook {
        name: "Plain ring".to_owned(),
        text: "It feels warm.".to_owned(),
    };
    for command in [
        add(Some(look.clone())),
        Command::TransferEntity {
            entity: fixture.entity,
            recipient: fixture.owner,
            expected_rev: None,
        },
        Command::Roll {
            entity: Some(fixture.entity),
            spec: RollSpec::Check {
                stat: StatKey::parse("save.dex").expect("a literal stat"),
                target_dc: None,
                bonus: None,
            },
            audience: Some(Audience::Public),
            ammunition: None,
        },
    ] {
        fixture
            .app
            .execute(fixture.actor, command)
            .await
            .expect("the DM prepares the sheet");
    }
    let entry = {
        let (_, body) = send(
            &fixture.router,
            auth_request(Method::GET, &format!("/api/v1/entities/{}", fixture.entity)),
        )
        .await;
        let text = body.to_string();
        assert!(text.contains("Ring of Zorn") && text.contains("Plain ring"));
        serde_json::from_value(body["body"]["inventory"][0]["id"].clone()).expect("the entry id")
    };

    let seen = all_a_player_sees(&fixture).await;
    assert!(seen.contains("Plain ring") && seen.contains("It feels warm."));
    for secret in ["Zorn", "zorn", "unidentified"] {
        assert!(!seen.contains(secret), "{secret} in {seen}");
    }
    let sheet = format!("/api/v1/entities/{}/sheet", fixture.entity);
    let (_, body) = send(
        &fixture.router,
        player_request(Method::GET, &sheet, PLAYER_TOKEN),
    )
    .await;
    assert!(
        body.to_string().contains("\"label\":\"Plain ring\""),
        "the bonus counts under the plain name: {body}"
    );
    let page = "/api/v1/reference/pack.home:item/zorn";
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, page, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "owning it is not knowing it");

    let identify = Command::IdentifyItem {
        entity: fixture.entity,
        entry,
        expected_rev: None,
    };
    for command in [identify.clone(), add(Some(look))] {
        let refused = fixture.app.execute(fixture.owner, command).await;
        assert!(refused.is_err(), "only the DM decides what is known");
    }
    let edit = Command::EditInventoryItem {
        entity: fixture.entity,
        entry,
        qty: None,
        state: None,
        attuned: Some(true),
        notes: None,
        expected_rev: None,
    };
    fixture
        .app
        .execute(fixture.owner, edit)
        .await
        .expect("the player uses the item");
    assert!(!all_a_player_sees(&fixture).await.contains("Zorn"));

    fixture
        .app
        .execute(fixture.actor, identify.clone())
        .await
        .expect("the DM identifies the ring");
    let seen = all_a_player_sees(&fixture).await;
    assert!(seen.contains("Ring of Zorn"), "{seen}");
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, page, PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "now it can be read");
    assert!(
        fixture.app.execute(fixture.actor, identify).await.is_err(),
        "it is already identified"
    );

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn cors_preflight_and_security_headers_are_set() {
    let fixture = fixture();

    let response = fixture
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/v1/commands")
                .header(ORIGIN, ALLOWED_ORIGIN)
                .header(ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .header(ACCESS_CONTROL_REQUEST_HEADERS, "content-type,authorization")
                .body(Body::empty())
                .expect("the request builds"),
        )
        .await
        .expect("the router responds");
    assert!(
        response.status().is_success(),
        "preflight status: {}",
        response.status()
    );
    assert_eq!(
        response
            .headers()
            .get(ACCESS_CONTROL_ALLOW_ORIGIN)
            .expect("an allow-origin header"),
        ALLOWED_ORIGIN
    );
    assert!(
        response
            .headers()
            .get("access-control-allow-methods")
            .expect("an allow-methods header")
            .to_str()
            .expect("a visible header")
            .contains("DELETE")
    );

    let response = fixture
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .header(ORIGIN, ALLOWED_ORIGIN)
                .body(Body::empty())
                .expect("the request builds"),
        )
        .await
        .expect("the router responds");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response
            .headers()
            .get(ACCESS_CONTROL_ALLOW_ORIGIN)
            .expect("an allow-origin header on the error"),
        ALLOWED_ORIGIN
    );
    assert_eq!(
        response
            .headers()
            .get(WWW_AUTHENTICATE)
            .expect("a challenge header"),
        "Bearer"
    );
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .expect("a cache header"),
        "no-store"
    );

    let mut request = auth_request(Method::GET, "/api/v1/health");
    request
        .headers_mut()
        .insert(ORIGIN, ALLOWED_ORIGIN.parse().expect("a header value"));
    let response = fixture
        .router
        .clone()
        .oneshot(request)
        .await
        .expect("the router responds");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(ACCESS_CONTROL_ALLOW_ORIGIN)
            .expect("an allow-origin header"),
        ALLOWED_ORIGIN
    );
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .expect("a cache header"),
        "no-store"
    );
    assert_eq!(
        response
            .headers()
            .get(X_CONTENT_TYPE_OPTIONS)
            .expect("a nosniff header"),
        "nosniff"
    );

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_bound_server_reports_its_address() {
    let fixture = fixture();
    let server = serve(
        fixture.app.clone(),
        ServerConfig::new("127.0.0.1:0".parse().expect("an address")),
    )
    .await
    .expect("the listener binds");
    assert_ne!(server.local_addr().port(), 0);

    server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

type TestSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn open_websocket(fixture: &Fixture, token: &str) -> (ServerHandle, TestSocket) {
    let server = serve(
        fixture.app.clone(),
        ServerConfig::new("127.0.0.1:0".parse().expect("an address")),
    )
    .await
    .expect("the listener binds");
    let url = format!("ws://{}/ws?token={token}", server.local_addr());
    let (socket, response) = timeout(Duration::from_secs(5), connect_async(url))
        .await
        .expect("the handshake does not time out")
        .expect("the handshake succeeds");
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    (server, socket)
}

async fn next_message(socket: &mut TestSocket) -> WsMessage {
    timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("a message arrives")
        .expect("the socket is open")
        .expect("the message reads")
}

async fn next_event(socket: &mut TestSocket) -> Value {
    let text = next_message(socket)
        .await
        .into_text()
        .expect("the event is text");
    serde_json::from_str(text.as_str()).expect("the event is JSON")
}

async fn expect_revocation(socket: &mut TestSocket) {
    assert_eq!(next_event(socket).await, json!({"type": "revoked"}));
    match next_message(socket).await {
        WsMessage::Close(Some(frame)) => {
            assert_eq!(frame.code, CloseCode::Policy);
            assert_eq!(frame.reason.as_str(), "token revoked");
        }
        other => panic!("expected a policy close, got {other:?}"),
    }
    match timeout(Duration::from_secs(1), socket.next()).await {
        Ok(None) | Ok(Some(Err(_))) => {}
        other => panic!("expected no events after the close, got {other:?}"),
    }
}

#[tokio::test]
async fn the_websocket_streams_projected_events_with_a_query_token() {
    let fixture = fixture();
    let (server, mut socket) = open_websocket(&fixture, TOKEN).await;

    fixture
        .app
        .execute(fixture.actor, Command::AdvanceClock { by_seconds: 60 })
        .await
        .expect("the DM advances the clock");

    assert_eq!(
        next_event(&mut socket).await,
        json!({"type": "campaign_changed"})
    );

    socket.close(None).await.expect("the client closes");
    server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_revoked_websocket_sends_revoked_and_closes_with_policy_code() {
    let fixture = fixture();
    let (server, mut socket) = open_websocket(&fixture, PLAYER_TOKEN).await;

    fixture
        .app
        .execute(
            fixture.actor,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: None,
            },
        )
        .await
        .expect("the DM revokes the player token");

    expect_revocation(&mut socket).await;

    server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_reissued_player_token_revokes_the_old_websocket() {
    let fixture = fixture();
    let (server, mut socket) = open_websocket(&fixture, PLAYER_TOKEN).await;

    fixture
        .app
        .execute(
            fixture.actor,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: Some(hash_token("reissued-player-token")),
            },
        )
        .await
        .expect("the DM reissues the player token");

    expect_revocation(&mut socket).await;

    server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn rotating_the_dm_key_revokes_the_dm_websocket() {
    let fixture = fixture();
    let (server, mut socket) = open_websocket(&fixture, TOKEN).await;

    fixture
        .app
        .execute(
            fixture.actor,
            Command::RotateDmKey {
                player: fixture.actor,
                token_hash: hash_token("rotated-dm-token"),
            },
        )
        .await
        .expect("the DM key rotates");

    expect_revocation(&mut socket).await;

    server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn removing_a_player_revokes_their_websocket() {
    let fixture = fixture();
    let (server, mut socket) = open_websocket(&fixture, PLAYER_TOKEN).await;

    fixture
        .app
        .execute(
            fixture.actor,
            Command::RemovePlayer {
                player: fixture.owner,
                reassign_to: fixture.actor,
            },
        )
        .await
        .expect("the DM removes the player");

    expect_revocation(&mut socket).await;

    server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

async fn send_raw(
    router: &axum::Router,
    request: Request<Body>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("the body collects");
    (status, headers, bytes.to_vec())
}

#[tokio::test]
async fn browser_assets_are_public_but_api_stays_guarded() {
    let fixture = fixture();
    let web = tempfile::tempdir().expect("the web fixture directory");
    fs::write(
        web.path().join("index.html"),
        "<!doctype html><title>localtt web fixture</title><script>start()</script>",
    )
    .expect("the index writes");
    fs::write(web.path().join("app.js"), "console.log('fixture');").expect("the asset writes");

    let state = state_for(
        fixture.app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        false,
        test_bound(),
    );
    let router = routes::router_with_web(state, web.path().to_path_buf());

    let (status, headers, body) = send_raw(
        &router,
        Request::builder()
            .uri("/")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "text/html");
    assert_eq!(headers[CACHE_CONTROL], "no-store");
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[REFERRER_POLICY], "no-referrer");
    assert_eq!(headers[X_FRAME_OPTIONS], "DENY");
    assert!(
        headers[CONTENT_SECURITY_POLICY]
            .to_str()
            .expect("the CSP is text")
            .contains("wasm-unsafe-eval")
    );
    let policy = headers[CONTENT_SECURITY_POLICY]
        .to_str()
        .expect("the CSP is text");
    assert!(!policy.contains("unsafe-inline"));
    assert!(policy.contains("'sha256-"), "the start script is allowed");
    assert!(
        String::from_utf8(body)
            .expect("the body is UTF-8")
            .contains("localtt web fixture")
    );

    let (status, headers, _) = send_raw(
        &router,
        Request::builder()
            .uri("/app.js")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "text/javascript");
    let policy = headers[CONTENT_SECURITY_POLICY]
        .to_str()
        .expect("the CSP is text");
    assert!(!policy.contains("sha256"), "only a page has scripts in it");

    let (status, _, body) = send_raw(
        &router,
        Request::builder()
            .uri("/characters/one")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8(body)
            .expect("the body is UTF-8")
            .contains("localtt web fixture")
    );

    let (status, _, _) = send_raw(
        &router,
        Request::builder()
            .uri("/api/v1/health")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = send(&router, auth_request(Method::GET, "/api/v1/unknown")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
async fn every_api_response_carries_a_distinct_request_id() {
    let fixture = fixture();

    let (status, headers, _) =
        send_raw(&fixture.router, auth_request(Method::GET, "/api/v1/health")).await;
    assert_eq!(status, StatusCode::OK);
    let first = headers
        .get(REQUEST_ID_HEADER)
        .expect("the response has a request id")
        .to_str()
        .expect("the request id is text")
        .to_owned();

    let (status, headers, _) =
        send_raw(&fixture.router, auth_request(Method::GET, "/api/v1/health")).await;
    assert_eq!(status, StatusCode::OK);
    let second = headers
        .get(REQUEST_ID_HEADER)
        .expect("the response has a request id")
        .to_str()
        .expect("the request id is text")
        .to_owned();
    assert_ne!(first, second);

    let (status, headers, _) = send_raw(
        &fixture.router,
        Request::builder()
            .uri("/api/v1/health")
            .body(Body::empty())
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(headers.contains_key(REQUEST_ID_HEADER));

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn diagnostics_are_gated_and_report_actor_counters() {
    let fixture = fixture();

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::GET, "/api/v1/diagnostics"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    let state = state_for(
        fixture.app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        true,
        test_bound(),
    );
    let router = routes::router(state);
    let (status, body) = send(&router, auth_request(Method::GET, "/api/v1/diagnostics")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["campaign_name"], "Curse of the Vault");
    assert_eq!(body["actor"]["queue_capacity"], 64);
    assert_eq!(body["actor"]["queue_depth"], 0);
    assert_eq!(body["actor"]["subscribers"], 0);
    assert!(body["actor"]["requests"].as_u64().expect("a count") >= 2);
    assert!(body["actor"]["reads"].as_u64().expect("a count") >= 1);

    fixture.app.shutdown().await.expect("the actor stops");
}

/// What `token` says, as a `say` command, and the answer.
async fn say(fixture: &Fixture, token: &str, voice: Value, to: Value, text: &str) -> StatusCode {
    let command = json!({"type": "say", "voice": voice, "to": to, "text": text});
    let mut request = auth_json("/api/v1/commands", command);
    let bearer = format!("Bearer {token}").parse().expect("a header");
    request.headers_mut().insert(AUTHORIZATION, bearer);
    send(&fixture.router, request).await.0
}

/// The texts on one page of the chat, and the whole page.
async fn chat(router: &axum::Router, token: &str, uri: &str) -> (Vec<String>, Value) {
    let (status, page) = send(router, player_request(Method::GET, uri, token)).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {page}");
    let messages = page["messages"].as_array().expect("a list");
    let texts = messages
        .iter()
        .map(|message| message["text"].as_str().expect("a text").to_owned())
        .collect();
    (texts, page)
}

#[tokio::test]
async fn a_whisper_is_read_and_announced_only_where_it_belongs() {
    // Arrange
    let fixture = fixture();
    let (dm_server, mut dm_socket) = open_websocket(&fixture, TOKEN).await;
    let (server, mut socket) = open_websocket(&fixture, PLAYER_TOKEN).await;
    let table = json!({"type": "table"});
    let own = json!({"type": "own"});
    let other = fixture
        .app
        .campaign(fixture.actor)
        .await
        .expect("the DM reads the campaign")
        .roster
        .iter()
        .find(|seat| seat.display_name == "Other")
        .expect("the third seat")
        .id;
    let to_other = json!({"type": "people", "players": [other]});
    let to_owner = json!({"type": "people", "players": [fixture.owner]});

    // Act
    let hello = say(&fixture, PLAYER_TOKEN, own.clone(), table.clone(), "Hello").await;
    let secret = say(&fixture, PLAYER_TOKEN, own, to_other, "A secret").await;
    let stranger = json!({"type": "name", "name": "A stranger"});
    let warning = say(&fixture, TOKEN, stranger.clone(), to_owner, "Beware").await;
    let refused = say(&fixture, PLAYER_TOKEN, stranger, table, "I am fake").await;

    // Assert
    assert_eq!(
        [hello, secret, warning, refused],
        [
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::FORBIDDEN
        ]
    );
    let (texts, page) = chat(&fixture.router, PLAYER_TOKEN, "/api/v1/chat").await;
    assert_eq!(texts, ["Hello", "A secret", "Beware"]);
    assert_eq!(page["more"], false);
    assert_eq!(page["inspected"], false);
    assert_eq!(page["messages"][2]["speaker"]["name"], "A stranger");
    let (texts, page) = chat(&fixture.router, TOKEN, "/api/v1/chat").await;
    assert_eq!(texts, ["Hello", "Beware"]);
    assert!(!page.to_string().contains("secret"));

    for id in [1, 2, 3] {
        assert_eq!(
            next_event(&mut socket).await,
            json!({"type": "chat_appended", "id": id})
        );
    }
    for id in [1, 3] {
        assert_eq!(
            next_event(&mut dm_socket).await,
            json!({"type": "chat_appended", "id": id})
        );
    }

    server.stop();
    dm_server.stop();
    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_dm_reads_whispers_only_where_the_server_runs_to_debug() {
    // Arrange
    let fixture = fixture();
    let own = || json!({"type": "own"});
    let players = fixture
        .app
        .campaign(fixture.actor)
        .await
        .expect("the DM reads the campaign")
        .roster;
    let other = players.iter().find(|seat| seat.display_name == "Other");
    let other = other.expect("the third seat").id;
    let whisper = json!({"type": "people", "players": [other]});
    say(&fixture, PLAYER_TOKEN, own(), whisper, "A secret").await;
    let debugging = routes::router(state_for(
        fixture.app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        true,
        test_bound(),
    ));
    let uri = "/api/v1/diagnostics/chat";

    // Act and assert
    let (status, _) = send(&fixture.router, auth_request(Method::GET, uri)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&debugging, player_request(Method::GET, uri, PLAYER_TOKEN)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(chat(&debugging, TOKEN, uri).await.0, ["A secret"]);

    // Whoever whispers there is told, and the chat of the DM stays as it was.
    let (texts, page) = chat(&debugging, PLAYER_TOKEN, "/api/v1/chat").await;
    assert_eq!(texts, ["A secret"]);
    assert_eq!(page["inspected"], true);
    assert!(chat(&debugging, TOKEN, "/api/v1/chat").await.0.is_empty());

    fixture.app.shutdown().await.expect("the actor stops");
}

/// One message to the door for agents.
#[cfg(feature = "mcp")]
async fn rpc(router: &axum::Router, token: &str, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let mut request = agent_request("127.0.0.1:8787", token, &body);
    if method == "server/discover" {
        let headers = request.headers_mut();
        headers.insert(
            "mcp-protocol-version",
            HeaderValue::from_static("2026-07-28"),
        );
        headers.insert("mcp-method", HeaderValue::from_static("server/discover"));
    }
    let (status, answer) = send(router, request).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer["result"].clone()
}

#[cfg(feature = "mcp")]
fn agent_request(host: &str, token: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(HOST, host)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(Body::from(body.to_string()))
        .expect("the request builds")
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn an_agent_is_told_what_its_seat_is_for() {
    let fixture = fixture();
    let older = json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}
    });
    let newer = json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"}
    }});

    for (method, params) in [("initialize", older), ("server/discover", newer)] {
        let player = rpc(&fixture.router, PLAYER_TOKEN, method, params.clone()).await;
        let dm = rpc(&fixture.router, TOKEN, method, params).await;

        let player = player["instructions"].as_str().expect("a text");
        let dm = dm["instructions"].as_str().expect("a text");
        assert!(player.contains("You are a player") && !player.contains("You are the DM"));
        assert!(dm.contains("You are the DM") && !dm.contains("You are a player"));
        assert!(
            dm.contains("`wait`") && dm.contains("`read_chat`"),
            "{method} has what everybody needs"
        );
    }

    let tools = rpc(&fixture.router, TOKEN, "tools/list", json!({})).await;
    let tools = tools["tools"].as_array().expect("a list");
    let names: Vec<_> = tools.iter().map(|tool| &tool["name"]).collect();
    assert_eq!(
        names,
        [
            "answer",
            "attack",
            "cast",
            "change_hp",
            "check",
            "create_character",
            "end_turn",
            "give",
            "level_up",
            "look",
            "read_chat",
            "read_entry",
            "roll",
            "say",
            "search_ref",
            "spend_turn",
            "use",
            "wait"
        ]
    );
    for tool in tools {
        assert!(
            tool["description"]
                .as_str()
                .is_some_and(|text| text.len() > 40),
            "{tool}"
        );
    }

    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn the_dm_sees_what_agents_did_only_where_the_server_runs_to_debug() {
    let fixture = fixture();
    let debugging = routes::router(state_for(
        fixture.app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        true,
        test_bound(),
    ));
    let call = |tool: &str, arguments: Value| json!({"name": tool, "arguments": arguments});
    for router in [&fixture.router, &debugging] {
        let good = call("look", json!({"what": null}));
        rpc(router, PLAYER_TOKEN, "tools/call", good).await;
        let bad = call("say", json!({"text": "Hm", "to": ["Nobody"]}));
        rpc(router, PLAYER_TOKEN, "tools/call", bad).await;
        rpc(router, PLAYER_TOKEN, "tools/call", call("fly", json!({}))).await;
    }
    let uri = "/api/v1/diagnostics/tools";

    let (status, _) = send(&fixture.router, auth_request(Method::GET, uri)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&debugging, player_request(Method::GET, uri, PLAYER_TOKEN)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, calls) = send(&debugging, auth_request(Method::GET, uri)).await;

    assert_eq!(status, StatusCode::OK);
    let calls = calls.as_array().expect("a list");
    let told = |call: &Value| (call["tool"].clone(), call["failed"].clone());
    assert_eq!(
        calls.iter().map(told).collect::<Vec<_>>(),
        [
            (json!("look"), json!(false)),
            (json!("say"), json!(true)),
            (json!("fly"), json!(true)),
        ]
    );
    assert_eq!(calls[1]["player"], json!(fixture.owner));
    assert!(calls[1]["arguments"].to_string().contains("Nobody"));
    assert!(calls[1]["answer"].to_string().contains("Dungeon Master"));
    assert!(!json!(calls).to_string().contains(PLAYER_TOKEN));

    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn an_agent_sees_the_battle_and_its_papers() {
    let fixture = fixture();
    let look = async |token, what: Value| {
        let call = json!({"name": "look", "arguments": {"what": what, "full": true}});
        let answer = rpc(&fixture.router, token, "tools/call", call).await;
        (
            answer["structuredContent"].clone(),
            answer["isError"] == true,
        )
    };
    let (quiet, _) = look(PLAYER_TOKEN, Value::Null).await;
    let commands = [
        json!({"type": "set_initiative", "entity": fixture.entity, "value": 12}),
        json!({"type": "advance_initiative"}),
    ];
    for command in commands {
        let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", command)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let body = NoteBody {
        text: "The baron lies.".to_owned(),
    };
    for _ in 0..2 {
        let diary = Entity::builder(
            EntityKind::Note,
            EntityId::new(),
            "Diary",
            fixture.owner,
            body.clone(),
        );
        let entity = Box::new(AnyEntity::from(diary.build().expect("a note")));
        let create = Command::CreateEntity { entity };
        let done = fixture.app.execute(fixture.owner, create).await;
        done.expect("a player keeps a diary");
    }

    let (table, _) = look(PLAYER_TOKEN, Value::Null).await;
    assert!(quiet.get("battle").is_none(), "{quiet}");
    let battle =
        json!({"round": 1, "turn": "Aria", "order": [{"name": "Aria", "health": "unhurt"}]});
    assert_eq!(table["battle"], battle);
    assert_eq!(table["time"], "Day 0, 00:00");

    // Both papers have the same name, so each has its id.
    let things = table["things"].as_array().expect("a list");
    assert_eq!(things.len(), 2, "Aria is closed to the player");
    assert_eq!(things[0]["yours"], true);
    assert!(look(PLAYER_TOKEN, json!("Diary")).await.1);
    let (diary, _) = look(PLAYER_TOKEN, things[0]["id"].clone()).await;
    assert_eq!(diary["entity"]["body"]["text"], "The baron lies.");
    assert!(diary.get("sheet").is_none());
    let (aria, _) = look(TOKEN, json!("aria")).await;
    assert!(aria["sheet"]["values"].is_object(), "{aria}");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn a_wait_outlasts_other_news_and_ends_with_the_server() {
    let fixture = fixture();
    let call = json!({"name": "wait", "arguments": {"seconds": 50}});
    let wait = rpc(&fixture.router, PLAYER_TOKEN, "tools/call", call.clone());
    let events = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let clock = json!({"type": "advance_clock", "by_seconds": 60});
        let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", clock)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        fixture.app.shutdown().await.expect("the actor stops");
    };

    let both = async { tokio::join!(wait, events) };
    let (answer, ()) = timeout(Duration::from_secs(10), both)
        .await
        .expect("nobody waits for a server that is gone");

    assert_eq!(answer["isError"], true);
    let text = answer["content"][0]["text"].as_str().expect("a sentence");
    assert_eq!(text, "The server stops.");
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call});
    let late = agent_request("localhost", PLAYER_TOKEN, &body);
    let (status, _) = send(&fixture.router, late).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn an_agent_rolls_with_the_dice_of_the_server() {
    let fixture = fixture();
    let roll = async |token, expr: &str| {
        let call = json!({"name": "roll", "arguments": {"expr": expr}});
        rpc(&fixture.router, token, "tools/call", call).await
    };
    let values = |list: &Value| -> Vec<i64> {
        let list = list.as_array().into_iter().flatten();
        list.map(|die| die.as_i64().expect("a number")).collect()
    };

    for token in [TOKEN, PLAYER_TOKEN] {
        let plain = roll(token, "2d6+3").await["structuredContent"].clone();
        let dice = values(&plain["dice"]);
        assert_eq!(dice.len(), 2, "{plain}");
        assert!(dice.iter().all(|die| (1..=6).contains(die)), "{plain}");
        assert_eq!(plain["total"], dice.iter().sum::<i64>() + 3);
        assert!(plain.get("dropped").is_none(), "{plain}");

        let advantage = roll(token, "2d20kh1-30").await["structuredContent"].clone();
        let (kept, dropped) = (values(&advantage["dice"]), values(&advantage["dropped"]));
        assert_eq!((kept.len(), dropped.len()), (1, 1), "{advantage}");
        assert!(kept[0] >= dropped[0], "{advantage}");
        assert_eq!(advantage["total"], kept[0] - 30, "below zero too");
    }
    for (expr, told) in [
        ("2d", "That did not work"),
        ("1000000d6", "limit"),
        ("17", "has no dice"),
    ] {
        let answer = roll(PLAYER_TOKEN, expr).await;
        assert_eq!(answer["isError"], true, "{expr}: {answer}");
        let text = answer["content"][0]["text"].as_str().expect("a sentence");
        assert!(text.contains(told), "{expr}: {text}");
    }

    // The rolls are in the log of the DM, and what was refused is not.
    let log = player_request(Method::GET, "/api/v1/feed", TOKEN);
    let (_, log) = send(&fixture.router, log).await;
    let entries = log["entries"].as_array().expect("a list");
    assert_eq!(entries.len(), 4, "{log}");
    let by_player = entries
        .iter()
        .filter(|entry| entry["actor"] == json!(fixture.owner));
    assert_eq!(by_player.count(), 2);
    fixture.app.shutdown().await.expect("the actor stops");
}

/// What a tool about the reference answers, and whether it failed.
#[cfg(feature = "mcp")]
async fn consult(fixture: &Fixture, token: &str, tool: &str, arguments: Value) -> (Value, bool) {
    let call = json!({"name": tool, "arguments": arguments});
    let answer = rpc(&fixture.router, token, "tools/call", call).await;
    (
        answer["structuredContent"].clone(),
        answer["isError"] == true,
    )
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn an_agent_finds_an_entry_and_reads_it() {
    let fixture = fixture();
    let search = async |arguments| {
        let (answer, failed) = consult(&fixture, PLAYER_TOKEN, "search_ref", arguments).await;
        assert!(!failed, "{answer}");
        answer
    };
    let read = async |raw: &str| {
        let arguments = json!({ "raw": raw });
        consult(&fixture, PLAYER_TOKEN, "read_entry", arguments).await
    };

    let fire = search(json!({"raw": "fire"})).await;
    let bolt = &fire["entries"][0];
    assert_eq!(bolt["id"], "fixture:spell/fire-bolt", "the best match");
    assert_eq!(bolt["facts"]["damage_types"], json!(["fire"]));
    let spells = search(json!({"kind": "spell", "limit": 3})).await;
    assert_eq!(spells["found"], 4, "{spells}");
    assert_eq!(spells["entries"].as_array().map(Vec::len), Some(3));
    let conditions = search(json!({"kind": "condition"})).await;
    assert!(conditions["entries"][0].get("facts").is_none());
    // The limit comes after the filters, and a text goes with them.
    let filters = json!({"class": "wizard", "damage_type": "fire"});
    let burning = search(json!({"filters": filters, "limit": 1})).await;
    assert_eq!(burning["found"], 2, "{burning}");
    assert_eq!(burning["entries"][0]["name"], "Cinder Fan");
    let bolt = search(json!({"raw": "bolt", "filters": filters})).await;
    assert_eq!(bolt["found"], 1, "{bolt}");
    let nothing = search(json!({"raw": "no such thing"})).await;
    assert_eq!(nothing, json!({"found": 0, "entries": []}));

    // The spell and the item have one name, and each id leads to its own.
    let shields = search(json!({"raw": "shield"})).await;
    for (shield, kind) in [(0, "spell"), (1, "item")] {
        let shield = &shields["entries"][shield];
        assert_eq!(
            (&shield["name"], &shield["kind"]),
            (&json!("Shield"), &json!(kind))
        );
        let (entry, _) = read(shield["id"].as_str().expect("an id")).await;
        assert_eq!(
            (&entry["id"], &entry["data"]["type"]),
            (&shield["id"], &json!(kind))
        );
    }
    let (named, _) = read(" fire bolt ").await;
    assert_eq!(named["id"], "fixture:spell/fire-bolt");
    for unknown in ["no such thing", "", "fixture:spell/missing"] {
        assert!(read(unknown).await.1, "{unknown:?}");
    }

    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn an_agent_that_plays_does_not_find_what_is_hidden_from_players() {
    let data = tempfile::tempdir().expect("a temporary directory");
    let pack = data.path().join("pack.home");
    fs::create_dir_all(pack.join("items")).expect("the pack folders");
    fs::write(pack.join("pack.toml"), "name = \"Home\"").expect("the manifest");
    let idol = "+++\nname = \"Idol\"\ndm_only = true\n+++\nIt hums.";
    fs::write(pack.join("items/idol.md"), idol).expect("the entry");
    let layered = IndexedSources::layered(&data.path().join("none"), data.path());
    let fixture = fixture_with(Arc::new(layered.source));
    let id = "pack.home:item/idol";

    for (token, found) in [(TOKEN, 1), (PLAYER_TOKEN, 0)] {
        for arguments in [json!({"raw": "idol"}), json!({"kind": "item"})] {
            let (answer, _) = consult(&fixture, token, "search_ref", arguments).await;
            assert_eq!(answer["found"], found, "{answer}");
        }
        for raw in ["Idol", id] {
            let (_, failed) = consult(&fixture, token, "read_entry", json!({"raw": raw})).await;
            assert_eq!(failed, found == 0, "{raw}");
        }
    }

    // It is on a sheet of the player now, and sheets show ids.
    let item = InventoryItem::Ref(ContentRef {
        id: RefId::parse(id).expect("a literal id"),
        name: "Idol".to_owned(),
    });
    for command in [
        Command::AddInventoryItem {
            entity: fixture.entity,
            item: Box::new(item),
            qty: 1,
            state: ItemState::Carried,
            attuned: false,
            notes: String::new(),
            expected_rev: None,
            unidentified: None,
        },
        Command::TransferEntity {
            entity: fixture.entity,
            recipient: fixture.owner,
            expected_rev: None,
        },
    ] {
        let done = fixture.app.execute(fixture.actor, command).await;
        done.expect("the DM may do that");
    }
    let (entry, _) = consult(&fixture, PLAYER_TOKEN, "read_entry", json!({"raw": id})).await;
    assert_eq!(entry["description"], "It hums.");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn an_agent_that_mixes_something_up_is_told() {
    let fixture = fixture();
    let own = json!({"type": "own"});
    say(
        &fixture,
        PLAYER_TOKEN,
        own,
        json!({"type": "table"}),
        "Hello",
    )
    .await;

    for (tool, arguments, told) in [
        (
            "read_chat",
            json!({"after": 99}),
            "The newest one for you is 1",
        ),
        ("say", json!({"text": "x".repeat(4001)}), "limit of 4000"),
        (
            "say",
            json!({"text": "Hm", "speak_as": "Aria", "made_up_name": "The king"}),
            "not both",
        ),
        (
            "say",
            json!({"text": "Hm", "made_up_name": "The king"}),
            "may not",
        ),
        ("look", json!({"who": "Aria"}), "unknown field"),
        ("look", json!({"who": "Aria"}), "connect again"),
        (
            "search_ref",
            json!({"kind": "dragon"}),
            "expected one of `spell`",
        ),
        (
            "search_ref",
            json!({"filters": {"damage_type": "ice"}}),
            "expected one of `acid`",
        ),
        (
            "search_ref",
            json!({"filters": {"cr": "1"}}),
            "unknown field",
        ),
    ] {
        let call = json!({"name": tool, "arguments": arguments});
        let answer = rpc(&fixture.router, PLAYER_TOKEN, "tools/call", call).await;
        assert_eq!(answer["isError"], true, "{tool}: {answer}");
        let text = answer["content"][0]["text"].as_str().expect("a sentence");
        assert!(text.contains(told), "{text}");
    }

    let (texts, _) = chat(&fixture.router, TOKEN, "/api/v1/chat").await;
    assert_eq!(texts, ["Hello"], "nothing else was said");
    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn a_zero_in_an_optional_field_does_not_read_the_chat_again() {
    let fixture = fixture();
    let read = async || {
        let call = json!({"name": "read_chat", "arguments": {"after": 0}});
        let answer = rpc(&fixture.router, PLAYER_TOKEN, "tools/call", call).await;
        answer["structuredContent"]["messages"].clone()
    };
    say(
        &fixture,
        TOKEN,
        json!({"type": "own"}),
        json!({"type": "table"}),
        "Hello",
    )
    .await;

    assert_eq!(read().await[0]["text"], "Hello");
    assert_eq!(read().await, json!([]));
    fixture.app.shutdown().await.expect("the actor stops");
}

#[cfg(feature = "mcp")]
#[tokio::test]
async fn the_door_for_agents_has_the_locks_of_the_api() {
    let fixture = fixture();
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let knock = async |request: Request<Body>| {
        let response = fixture.router.clone().oneshot(request).await;
        response.expect("the router responds").status()
    };
    let known = "localhost:8787";

    assert_eq!(
        knock(agent_request(known, TOKEN, &list)).await,
        StatusCode::OK
    );
    assert_eq!(
        knock(agent_request(known, "wrong", &list)).await,
        StatusCode::UNAUTHORIZED
    );
    // A page elsewhere cannot reach it with a name that points here.
    assert_eq!(
        knock(agent_request("evil.example", TOKEN, &list)).await,
        StatusCode::FORBIDDEN
    );
    let mut page = agent_request(known, TOKEN, &list);
    let origin = HeaderValue::from_static("http://evil.example");
    page.headers_mut().insert(ORIGIN, origin);
    assert_eq!(knock(page).await, StatusCode::FORBIDDEN);

    // Others in the network come by the address of the invites.
    let mut state = state_for(
        fixture.app.clone(),
        OriginPolicy::default(),
        false,
        test_bound(),
    );
    state.lan = LanAccess::new(None, ["192.168.1.5".parse().expect("an address")]);
    let lan = routes::router(state);
    let request = agent_request("192.168.1.5:8787", TOKEN, &list);
    let response = lan.oneshot(request).await.expect("the router responds");
    assert_eq!(response.status(), StatusCode::OK);

    fixture.app.shutdown().await.expect("the actor stops");
}

#[test]
fn a_page_of_the_chat_has_a_default_and_a_largest_size() {
    let size = |limit| {
        let query = routes::ChatQuery {
            after: None,
            before: None,
            limit,
        };
        query.page().expect("one cursor at most").1
    };

    assert_eq!(size(None), 100);
    assert_eq!(size(Some(500)), 500);
    assert_eq!(size(Some(501)), 500);
    assert_eq!(size(Some(0)), 0);
}

#[tokio::test]
async fn the_chat_is_read_in_pages() {
    let fixture = fixture();
    for text in ["one", "two", "three", "four"] {
        let own = json!({"type": "own"});
        say(&fixture, TOKEN, own, json!({"type": "table"}), text).await;
    }

    for (query, texts, more) in [
        ("limit=2", vec!["three", "four"], true),
        ("before=3&limit=2", vec!["one", "two"], false),
        ("after=1&limit=2", vec!["two", "three"], true),
        ("after=4", vec![], false),
    ] {
        let uri = format!("/api/v1/chat?{query}");
        let (found, page) = chat(&fixture.router, TOKEN, &uri).await;
        assert_eq!(found, texts, "{query}");
        assert_eq!(page["more"], more, "{query}");
    }
    for query in ["after=1&before=3", "after=x", "limit=-1"] {
        let uri = format!("/api/v1/chat?{query}");
        let (status, body) = send(&fixture.router, auth_request(Method::GET, &uri)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(body["code"], "malformed");
    }

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_level_is_previewed_before_it_is_added() {
    let fixture = fixture();
    let path = format!("/api/v1/entities/{}/level-up", fixture.entity);
    let sheet = format!("/api/v1/entities/{}", fixture.entity);
    let choices = json!({
        "class": { "type": "class", "class": "Fighter" },
        "hit_die_roll": 4,
    });

    let (status, plan) = send(&fixture.router, auth_json(&path, choices.clone())).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["total_level"], 1);
    assert_eq!(plan["hit_points"]["maximum"], 36);
    let (_, before) = send(&fixture.router, auth_request(Method::GET, &sheet)).await;
    assert_eq!(before["body"]["hp"]["max"], 32, "a preview stores nothing");

    let command = json!({
        "type": "level_up",
        "entity": fixture.entity,
        "choices": choices,
    });
    let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", command)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, after) = send(&fixture.router, auth_request(Method::GET, &sheet)).await;
    assert_eq!(after["body"]["hp"]["max"], 36);
    assert_eq!(after["body"]["levels"][0]["class"], "Fighter");

    let refused = json!({
        "class": { "type": "class", "class": "Fighter" },
        "hit_die_roll": 40,
    });
    let (status, body) = send(&fixture.router, auth_json(&path, refused)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let mut player = auth_json(&path, choices);
    player.headers_mut().insert(
        AUTHORIZATION,
        format!("Bearer {PLAYER_TOKEN}")
            .parse()
            .expect("a header value"),
    );
    let (status, _) = send(&fixture.router, player).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the sheet is not shared");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn an_effect_waits_for_its_rolls_and_is_applied_once() {
    // Arrange
    let fixture = fixture();
    let commands = "/api/v1/commands";
    let (creature, path) = (fixture.entity, "/api/v1/effects");
    let fireball = json!({
        "type": "propose_effect",
        "effect": {
            "name": "Fireball",
            "steps": [{
                "check": { "type": "save", "ability": "dex", "dc": 15, "half": true },
                "amounts": [{
                    "kind": "damage",
                    "damage_type": "fire",
                    "dice": { "type": "roll", "count": 8, "sides": 6 },
                }],
            }],
        },
        "targets": [creature],
    });

    // Act
    let (proposed, body) = send(&fixture.router, auth_json(commands, fireball)).await;
    let (status, waiting) = send(&fixture.router, auth_request(Method::GET, path)).await;
    let effect = &waiting[0];
    let answer = json!({
        "type": "answer_effect",
        "effect": effect["id"],
        "answers": [
            {
                "type": "check",
                "target": effect["targets"][0]["id"],
                "roll": { "by": "person", "total": 15 },
            },
            {
                "type": "amounts",
                "roll": { "by": "person", "amounts": [{ "kind": "damage", "total": 5 }] },
            },
        ],
    });
    let (answered, _) = send(&fixture.router, auth_json(commands, answer)).await;
    let (_, rolled) = send(&fixture.router, auth_request(Method::GET, path)).await;
    let settle = json!({
        "type": "settle_effect",
        "effect": effect["id"],
        "results": [rolled[0]["targets"][0]["result"]],
    });
    let (settled, _) = send(&fixture.router, auth_json(commands, settle.clone())).await;
    let (again, _) = send(&fixture.router, auth_json(commands, settle)).await;

    // Assert
    assert_eq!(proposed, StatusCode::OK, "{body}");
    assert_eq!(status, StatusCode::OK, "{waiting}");
    assert_eq!(effect["targets"][0]["roll"], json!({ "state": "open" }));
    assert_eq!(effect["asks"][0]["dice"][0]["dice"]["count"], 8);
    assert_eq!(answered, StatusCode::OK);
    let result = &rolled[0]["targets"][0]["result"];
    assert_eq!(result["damage"], 2, "half of five");
    assert_eq!(settled, StatusCode::OK);
    assert_eq!(again, StatusCode::NOT_FOUND);
    let (_, left) = send(&fixture.router, auth_request(Method::GET, path)).await;
    assert_eq!(left, json!([]));
}

#[tokio::test]
async fn a_cast_is_planned_before_it_is_made() {
    // Arrange
    let fixture = fixture();
    let path = format!("/api/v1/entities/{}/cast/plan", fixture.entity);
    let sheet = format!("/api/v1/entities/{}", fixture.entity);
    let commands = "/api/v1/commands";
    let learn = json!({
        "type": "add_spell",
        "entity": fixture.entity,
        "placement": { "type": "new", "source": "Wizard", "ability": "int" },
        "spell": {
            "name": "Shield",
            "reference": "fixture:spell/shield",
            "level": 1,
            "prepared": true,
        },
    });
    let slots = json!({
        "type": "add_resource",
        "entity": fixture.entity,
        "name": "Level 1 slots",
        "kind": { "type": "spell_slot", "level": 1 },
        "max": 2,
        "recharge": "long",
    });
    for command in [learn, slots] {
        let (status, body) = send(&fixture.router, auth_json(commands, command)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (_, before) = send(&fixture.router, auth_request(Method::GET, &sheet)).await;
    let spell = before["body"]["spellcasting"][0]["spells"][0]["id"].clone();

    // Act
    let (status, plan) = send(
        &fixture.router,
        auth_json(&path, json!({ "spell": spell.clone() })),
    )
    .await;
    let cast = json!({
        "type": "cast_spell",
        "entity": fixture.entity,
        "spell": spell,
        "slot": plan["slots"][0]["slot"],
        "concentrate": false,
        "expected_rev": plan["rev"],
    });
    let (cast_status, body) = send(&fixture.router, auth_json(commands, cast)).await;

    // Assert
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["level"], 1);
    assert_eq!(plan["slots"][0]["left"], 2);
    assert_eq!(
        plan["components"],
        json!({ "verbal": true, "somatic": true })
    );
    assert_eq!(cast_status, StatusCode::OK, "{body}");
    let (_, after) = send(&fixture.router, auth_request(Method::GET, &sheet)).await;
    assert_eq!(after["body"]["resources"][0]["current"], 1);
    let unknown = json!({ "spell": SpellEntryId::new() });
    let (status, _) = send(&fixture.router, auth_json(&path, unknown.clone())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut player = auth_json(&path, unknown);
    player.headers_mut().insert(
        AUTHORIZATION,
        format!("Bearer {PLAYER_TOKEN}")
            .parse()
            .expect("a header value"),
    );
    let (status, _) = send(&fixture.router, player).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the sheet is not shared");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_character_is_drafted_before_it_is_created() {
    let fixture = fixture();
    let path = "/api/v1/characters/draft";
    let entities = "/api/v1/entities";
    let choices = json!({
        "name": "Ada",
        "scores": { "str": 15, "dex": 14, "con": 13, "int": 12, "wis": 10, "cha": 8 },
        "race": "Moon Moth",
        "class": { "class": { "type": "class", "class": "Fighter" } },
    });

    let (status, draft) = send(&fixture.router, auth_json(path, choices.clone())).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft["sheet"]["name"], "Ada");
    assert_eq!(draft["sheet"]["owner"], json!(fixture.actor));
    // The die and Constitution.
    assert_eq!(draft["sheet"]["body"]["hp"]["max"], 11);
    assert_eq!(draft["plan"]["class"]["total_level"], 1);
    assert_eq!(draft["plan"]["missing"], json!([{ "type": "background" }]));
    let (_, before) = send(&fixture.router, auth_request(Method::GET, entities)).await;

    let command = json!({ "type": "create_entity", "entity": draft["sheet"] });
    let (status, body) = send(&fixture.router, auth_json("/api/v1/commands", command)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, after) = send(&fixture.router, auth_request(Method::GET, entities)).await;
    let count = |list: &Value| list.as_array().expect("a list").len();
    assert_eq!(
        count(&after),
        count(&before) + 1,
        "only the command stores it"
    );
    let id = draft["sheet"]["id"].as_str().expect("an id");
    let stored = format!("/api/v1/entities/{id}");
    let (_, stored) = send(&fixture.router, auth_request(Method::GET, &stored)).await;
    for part in ["features", "resources", "hp", "levels"] {
        let (stored, sent) = (&stored["body"][part], &draft["sheet"]["body"][part]);
        assert_eq!(stored, sent, "{part} is stored as drafted");
    }

    let mut player = auth_json(path, choices);
    player.headers_mut().insert(
        AUTHORIZATION,
        format!("Bearer {PLAYER_TOKEN}")
            .parse()
            .expect("a header value"),
    );
    let (status, draft) = send(&fixture.router, player).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_ne!(draft["sheet"]["owner"], json!(fixture.actor));

    let refused = json!({
        "scores": { "str": 99, "dex": 14, "con": 13, "int": 12, "wis": 10, "cha": 8 },
    });
    let (status, body) = send(&fixture.router, auth_json(path, refused)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_admin_roster_lists_invites_and_is_dm_only() {
    // Arrange
    let fixture = fixture();

    // Act
    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/roster")).await;

    // Assert
    assert_eq!(status, StatusCode::OK, "{body}");
    let entries = body.as_array().expect("the roster is an array");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["id"], json!(fixture.actor));
    assert_eq!(entries[0]["role"], "dm");
    assert_eq!(entries[0]["has_invite"], true);
    assert_eq!(entries[1]["role"], "player");
    assert_eq!(entries[1]["has_invite"], true);
    assert_eq!(entries[2]["has_invite"], false);
    assert!(!body.to_string().contains("token_hash"));

    let (status, body) = send(
        &fixture.router,
        player_request(Method::GET, "/api/v1/roster", PLAYER_TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "unauthorized");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn create_mints_one_invite_that_authenticates_and_reissue_replaces_it() {
    // Arrange
    let fixture = fixture();

    // Act
    let (status, body) = send(
        &fixture.router,
        auth_json("/api/v1/roster", json!({"display_name": "  Aria  "})),
    )
    .await;

    // Assert
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let player = body["player"].as_str().expect("the invite names a seat");
    let first_url = body["invite_url"].as_str().expect("the invite has a URL");
    assert_eq!(
        first_url,
        format!("http://127.0.0.1:8787/#token={}", invite_token(first_url))
    );
    let first_token = invite_token(first_url).to_owned();

    let (status, body) = send(
        &fixture.router,
        player_request(Method::GET, "/api/v1/health", &first_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/roster")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created = body
        .as_array()
        .expect("the roster is an array")
        .iter()
        .find(|entry| entry["id"] == json!(player))
        .expect("the new seat is on the roster");
    assert_eq!(created["display_name"], "Aria");
    assert_eq!(created["role"], "player");
    assert_eq!(created["has_invite"], true);

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::POST, &format!("/api/v1/roster/{player}/invite")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let second_token = invite_token(body["invite_url"].as_str().expect("the invite has a URL"));
    assert_ne!(second_token, first_token);

    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, "/api/v1/health", &first_token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, "/api/v1/health", second_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send(
        &fixture.router,
        auth_request(Method::DELETE, &format!("/api/v1/roster/{player}/invite")),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, "/api/v1/health", second_token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/roster")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let revoked = body
        .as_array()
        .expect("the roster is an array")
        .iter()
        .find(|entry| entry["id"] == json!(player))
        .expect("the seat remains after revocation");
    assert_eq!(revoked["has_invite"], false);

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn remove_deletes_the_seat_and_protects_dm_seats() {
    // Arrange
    let fixture = fixture();
    let (status, body) = send(
        &fixture.router,
        auth_json("/api/v1/roster", json!({"display_name": "Borin"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let player = body["player"].as_str().expect("the invite names a seat");
    let token = invite_token(body["invite_url"].as_str().expect("the invite has a URL"));

    // Act
    let (status, _) = send(
        &fixture.router,
        auth_request(Method::DELETE, &format!("/api/v1/roster/{player}")),
    )
    .await;

    // Assert
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &fixture.router,
        player_request(Method::GET, "/api/v1/health", token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = send(&fixture.router, auth_request(Method::GET, "/api/v1/roster")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_array().expect("the roster is an array").len(), 3);

    let (status, body) = send(
        &fixture.router,
        auth_request(Method::DELETE, &format!("/api/v1/roster/{}", fixture.actor)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "unauthorized");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_dm_cannot_invite_or_revoke_its_own_seat_through_the_roster_routes() {
    // Arrange
    let fixture = fixture();
    let own = fixture.actor;

    // Act
    let (status, body) = send(
        &fixture.router,
        auth_request(Method::POST, &format!("/api/v1/roster/{own}/invite")),
    )
    .await;

    // Assert
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "unauthorized");
    let (status, body) = send(
        &fixture.router,
        auth_request(Method::DELETE, &format!("/api/v1/roster/{own}/invite")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "unauthorized");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn unknown_roster_seats_are_not_found() {
    // Arrange
    let fixture = fixture();
    let missing = PlayerId::new();

    // Act
    let (status, body) = send(
        &fixture.router,
        auth_request(Method::POST, &format!("/api/v1/roster/{missing}/invite")),
    )
    .await;

    // Assert
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn invite_bases_prefer_allowed_non_loopback_origins_and_hosts() {
    // Arrange
    let fixture = fixture();
    let lan_origin = "http://192.168.10.5:8787";
    let state = state_for(
        fixture.app.clone(),
        OriginPolicy::new([lan_origin.to_owned()]),
        false,
        test_bound(),
    );
    let router = routes::router(state);

    // Act
    let (status, body) = send(
        &router,
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/roster")
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, lan_origin)
            .body(Body::from(
                json!({"display_name": "Lan Origin"}).to_string(),
            ))
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["invite_url"]
            .as_str()
            .expect("the invite has a URL")
            .starts_with(&format!("{lan_origin}/#token="))
    );

    let (status, body) = send(
        &router,
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/roster")
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(CONTENT_TYPE, "application/json")
            .header(HOST, "192.168.10.5:8787")
            .body(Body::from(json!({"display_name": "Lan Host"}).to_string()))
            .expect("the request builds"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["invite_url"]
            .as_str()
            .expect("the invite has a URL")
            .starts_with("http://192.168.10.5:8787/#token=")
    );

    let (status, body) = send(
        &router,
        auth_json("/api/v1/roster", json!({"display_name": "Loopback"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["invite_url"]
            .as_str()
            .expect("the invite has a URL")
            .starts_with("http://127.0.0.1:8787/#token=")
    );

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_pinned_lan_host_wins_and_a_lan_address_is_the_last_base() {
    // Arrange
    let fixture = fixture();
    let lan_origin = "http://192.168.10.5:8787";
    let mut state = state_for(
        fixture.app.clone(),
        OriginPolicy::new([lan_origin.to_owned()]),
        false,
        test_bound(),
    );
    state.lan = LanAccess::new(
        Some("tt.local:8787".to_owned()),
        ["192.168.1.5".parse().expect("a LAN address")],
    );
    let router = routes::router(state);

    // Act
    let (status, body) = send(
        &router,
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/roster")
            .header(AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, lan_origin)
            .body(Body::from(json!({"display_name": "Pinned"}).to_string()))
            .expect("the request builds"),
    )
    .await;

    // Assert
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["invite_url"]
            .as_str()
            .expect("the invite has a URL")
            .starts_with("http://tt.local:8787/#token=")
    );

    let mut state = state_for(
        fixture.app.clone(),
        OriginPolicy::new([ALLOWED_ORIGIN.to_owned()]),
        false,
        test_bound(),
    );
    state.lan = LanAccess::new(None, ["192.168.1.5".parse().expect("a LAN address")]);
    let router = routes::router(state);
    let (status, body) = send(
        &router,
        auth_json("/api/v1/roster", json!({"display_name": "Fallback"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["invite_url"]
            .as_str()
            .expect("the invite has a URL")
            .starts_with("http://192.168.1.5:8787/#token=")
    );

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn the_csp_includes_lan_websocket_origins() {
    // Arrange
    let fixture = fixture();
    let mut state = state_for(
        fixture.app.clone(),
        OriginPolicy::default(),
        false,
        test_bound(),
    );
    state.lan = LanAccess::new(
        Some("[fd00::2]:8787".to_owned()),
        [
            "192.168.1.5".parse().expect("a LAN address"),
            "fd00::1".parse().expect("a LAN address"),
        ],
    );

    // Act
    let csp = csp::Policy::new(std::path::PathBuf::new(), &state)
        .header("")
        .to_str()
        .expect("the CSP is text")
        .to_owned();

    // Assert
    assert!(csp.contains("ws://192.168.1.5:*"));
    assert!(csp.contains("ws://[fd00::1]:*"));
    assert!(csp.contains("ws://[fd00::2]:*"));
    assert!(csp.contains("ws://127.0.0.1:*"));

    fixture.app.shutdown().await.expect("the actor stops");
}

#[tokio::test]
async fn a_configured_web_dir_must_contain_an_index() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("the fixture directory");
    let config = ServerConfig::new("127.0.0.1:0".parse().expect("the bind address"))
        .with_web_dir(root.path().join("missing"));
    let error = serve(fixture.app, config)
        .await
        .expect_err("missing web assets are refused");
    assert!(matches!(error, ServeError::WebAssetsMissing(_)));
}

#[tokio::test]
async fn every_endpoint_is_mounted_under_its_method_and_template() {
    use crate::protocol::{
        ChatCursorDto,
        endpoint::{
            Campaign,
            CharacterDraft,
            Chat,
            ChatInspection,
            ChoosePacks,
            Commands,
            Diagnostics,
            DraftEntry,
            Effects,
            Endpoint,
            Entities,
            EntityCastPlan,
            EntityCheck,
            EntityDetail,
            EntityExport,
            EntityLevelUp,
            EntitySheet,
            EntryFile,
            Feed,
            Health,
            KeepEntry,
            Method as EndpointMethod,
            Packs,
            ReferenceBrowse,
            ReferenceEntry,
            ReferenceSearch,
            ReferenceSources,
            ReferenceSpells,
            RosterCreate,
            RosterList,
            RosterReissueInvite,
            RosterRemove,
            RosterRevokeInvite,
            SaveCampaign,
        },
    };

    // Arrange
    let fixture = fixture();
    let reference = FixtureSource::catalog()
        .first()
        .expect("the fixture has content")
        .id
        .clone();
    let cases: Vec<(EndpointMethod, String, bool)> = vec![
        (Health::METHOD, Health::ROUTE.to_owned(), true),
        (Diagnostics::METHOD, Diagnostics::ROUTE.to_owned(), false),
        (Campaign::METHOD, Campaign::ROUTE.to_owned(), true),
        (Effects::METHOD, Effects::ROUTE.to_owned(), true),
        (SaveCampaign::METHOD, SaveCampaign::ROUTE.to_owned(), true),
        (RosterList::METHOD, RosterList::ROUTE.to_owned(), true),
        (RosterCreate::METHOD, RosterCreate::ROUTE.to_owned(), true),
        (
            RosterReissueInvite::METHOD,
            RosterReissueInvite::path(fixture.owner),
            true,
        ),
        (
            RosterRevokeInvite::METHOD,
            RosterRevokeInvite::path(fixture.owner),
            true,
        ),
        (
            RosterRemove::METHOD,
            RosterRemove::path(fixture.owner),
            true,
        ),
        (Entities::METHOD, Entities::ROUTE.to_owned(), true),
        (
            EntityDetail::METHOD,
            EntityDetail::path(fixture.entity),
            true,
        ),
        (EntitySheet::METHOD, EntitySheet::path(fixture.entity), true),
        (EntityCheck::METHOD, EntityCheck::path(fixture.entity), true),
        (
            EntityExport::METHOD,
            EntityExport::path(fixture.entity),
            true,
        ),
        (
            EntityCastPlan::METHOD,
            EntityCastPlan::path(fixture.entity),
            true,
        ),
        (
            EntityLevelUp::METHOD,
            EntityLevelUp::path(fixture.entity),
            true,
        ),
        (
            CharacterDraft::METHOD,
            CharacterDraft::ROUTE.to_owned(),
            true,
        ),
        (Commands::METHOD, Commands::ROUTE.to_owned(), true),
        (Feed::METHOD, Feed::path(None, 10), true),
        (Chat::METHOD, Chat::path(ChatCursorDto::Latest, 10), true),
        (
            ChatInspection::METHOD,
            ChatInspection::path(ChatCursorDto::Latest, 10),
            false,
        ),
        (
            ReferenceSearch::METHOD,
            ReferenceSearch::path("a", None, 5),
            true,
        ),
        (
            ReferenceBrowse::METHOD,
            ReferenceBrowse::path("", None),
            true,
        ),
        (
            ReferenceSources::METHOD,
            ReferenceSources::ROUTE.to_owned(),
            true,
        ),
        (Packs::METHOD, Packs::ROUTE.to_owned(), true),
        (ChoosePacks::METHOD, ChoosePacks::ROUTE.to_owned(), true),
        (DraftEntry::METHOD, DraftEntry::ROUTE.to_owned(), true),
        (KeepEntry::METHOD, KeepEntry::ROUTE.to_owned(), true),
        (EntryFile::METHOD, EntryFile::path(&reference), true),
        (
            ReferenceSpells::METHOD,
            ReferenceSpells::ROUTE.to_owned(),
            true,
        ),
        (
            ReferenceEntry::METHOD,
            ReferenceEntry::path(&reference),
            true,
        ),
    ];

    // Assert
    assert_eq!(
        RosterRevokeInvite::ROUTE,
        RosterReissueInvite::ROUTE,
        "one router entry serves both invite methods"
    );
    for (method, path, must_exist) in cases {
        let method = match method {
            EndpointMethod::Get => Method::GET,
            EndpointMethod::Post => Method::POST,
            EndpointMethod::Delete => Method::DELETE,
        };
        let (status, _) = send(&fixture.router, auth_request(method.clone(), &path)).await;
        assert_ne!(
            status,
            StatusCode::METHOD_NOT_ALLOWED,
            "{method} {path} is not mounted for its method"
        );
        if must_exist {
            assert_ne!(
                status,
                StatusCode::NOT_FOUND,
                "{method} {path} is not mounted"
            );
        }
    }

    fixture.app.shutdown().await.expect("the actor stops");
}
