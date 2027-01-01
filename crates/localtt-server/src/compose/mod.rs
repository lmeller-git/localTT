//! Composition: the one place that wires paths, lock, store, content, actor,
//! DM key and HTTP listener into a running server.
//!
//! The `localtt` binary, the integration suites and embedders all go through
//! these functions, so the composition under test is the production one.
//! Nothing here prints: anything worth telling the user comes back as a value
//! ([`Session::warnings`], [`HttpSession::notices`]) and the caller decides
//! how to show it.
//!
//! Startup is two steps. [`open_session`] resolves the data root, takes the
//! campaign lock, opens the store and starts the actor. [`start_http`] resolves
//! the DM key, LAN access and the listener on top of a session.

use std::{fs, io, net::SocketAddr, path::PathBuf, sync::Arc, time::SystemTime};

use localtt_adapter::store::{FileStore, SqliteOptions, SqliteStore};
use localtt_core::types::{PlayerId, TokenHash};
use localtt_engine::{
    commands::CommandEnv,
    content::ReferenceSource,
    ports::{rng::Rng, store::StoreFault},
};
use thiserror::Error;

use crate::{
    app::AppHandle,
    config::{CampaignLock, DataPaths, dm_key_path, files_path, packs_path},
    http::{ServeError, ServerConfig, ServerHandle, serve},
    identity::{DmSeat, resolve_dm_key},
    net::{LanAccess, NetError},
    session::start,
    shelf::{Shelf, ShelfPaths},
};

mod content;
mod env;

pub use env::ServerEnv;
pub(crate) use env::wall_clock;

pub use crate::{
    config::ConfigError,
    identity::{DmKeyError, DmKeyMode, ServerToken},
    session::{CreateCampaign, StartError},
};

/// Why composition failed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ComposeError {
    /// The data root or the campaign lock could not be set up.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// The store failed to open.
    #[error(transparent)]
    Store(#[from] StoreFault),
    /// The campaign could not be loaded or created.
    #[error(transparent)]
    Start(#[from] StartError),
    /// The DM key could not be resolved.
    #[error(transparent)]
    DmKey(#[from] DmKeyError),
    /// LAN access could not be resolved.
    #[error(transparent)]
    Net(#[from] NetError),
    /// The HTTP listener could not start.
    #[error(transparent)]
    Http(#[from] ServeError),
    /// A directory could not be created or the actor thread could not start.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What [`open_session`] should open and with which backends.
///
/// Defaults match the CLI: the platform data root, the default campaign file,
/// a startup backup, the runtime content snapshots and an OS-seeded die
/// source.
pub struct SessionOptions {
    data: Option<PathBuf>,
    campaign: Option<PathBuf>,
    create: Option<CreateCampaign>,
    actor: Option<PlayerId>,
    backup: bool,
    content: Option<Arc<dyn ReferenceSource>>,
    rng: Option<Box<dyn Rng>>,
}

impl Default for SessionOptions {
    #[inline]
    fn default() -> Self {
        Self {
            data: None,
            campaign: None,
            create: None,
            actor: None,
            backup: true,
            content: None,
            rng: None,
        }
    }
}

impl SessionOptions {
    /// The default options.
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses `root` as the data root instead of the platform directory.
    #[must_use]
    #[inline]
    pub fn data(mut self, root: impl Into<PathBuf>) -> Self {
        self.data = Some(root.into());
        self
    }

    /// Uses `path` as the campaign store instead of `<data>/campaigns/default.sqlite`.
    #[must_use]
    #[inline]
    pub fn campaign(mut self, path: impl Into<PathBuf>) -> Self {
        self.campaign = Some(path.into());
        self
    }

    /// Creates the campaign when the store is empty.
    #[must_use]
    #[inline]
    pub fn create(mut self, create: CreateCampaign) -> Self {
        self.create = Some(create);
        self
    }

    /// Acts as this roster DM instead of the sole DM.
    #[must_use]
    #[inline]
    pub fn actor(mut self, actor: PlayerId) -> Self {
        self.actor = Some(actor);
        self
    }

    /// Whether to take the startup backup.
    #[must_use]
    #[inline]
    pub fn backup(mut self, backup: bool) -> Self {
        self.backup = backup;
        self
    }

    /// Serves this content source instead of loading the runtime snapshots.
    #[must_use]
    #[inline]
    pub fn content(mut self, content: Arc<dyn ReferenceSource>) -> Self {
        self.content = Some(content);
        self
    }

    /// Draws dice from `rng` instead of an OS-seeded source, so a session can
    /// be replayed.
    #[must_use]
    #[inline]
    pub fn rng(mut self, rng: Box<dyn Rng>) -> Self {
        self.rng = Some(rng);
        self
    }
}

/// An open campaign: the running actor, the acting DM seat and the held
/// campaign lock.
///
/// Dropping the session releases the lock; call [`AppHandle::shutdown`] first
/// to stop the actor.
pub struct Session {
    app: AppHandle,
    actor: PlayerId,
    paths: DataPaths,
    campaign: PathBuf,
    dm_hash: Option<TokenHash>,
    warnings: Vec<String>,
    _lock: CampaignLock,
}

impl Session {
    /// The actor handle.
    #[must_use]
    #[inline]
    pub fn app(&self) -> &AppHandle {
        &self.app
    }

    /// The DM seat this process acts as.
    #[must_use]
    #[inline]
    pub fn actor(&self) -> PlayerId {
        self.actor
    }

    /// The campaign store path.
    #[must_use]
    #[inline]
    pub fn campaign_path(&self) -> &std::path::Path {
        &self.campaign
    }

    /// Startup warnings the caller should show, such as unavailable content.
    #[must_use]
    #[inline]
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
}

/// Resolves the data root, locks one campaign, opens its store and starts the
/// actor.
///
/// # Errors
///
/// [`ComposeError`] for an unusable data root, a lock held by another process,
/// a store or campaign-selection failure, or an actor that cannot start.
#[inline]
pub fn open_session(options: SessionOptions) -> Result<Session, ComposeError> {
    let SessionOptions {
        data,
        campaign,
        create,
        actor,
        backup,
        content,
        rng,
    } = options;
    let paths = DataPaths::resolve(data.as_deref())?;
    paths.ensure()?;
    let campaign = campaign.unwrap_or_else(|| paths.default_campaign());
    if let Some(parent) = campaign.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let lock = CampaignLock::acquire(&campaign)?;

    let mut sqlite = SqliteOptions::default();
    sqlite.startup_backup = backup;
    let mut store = SqliteStore::open_with(&campaign, sqlite)?;
    let started = start(&mut store, create.as_ref(), actor)?;
    let dm_hash = {
        let snapshot = started.snapshot();
        snapshot
            .campaign
            .players
            .iter()
            .find(|player| player.id == started.actor())
            .and_then(|player| player.token_hash.clone())
    };

    let mut warnings = Vec::new();
    let files = FileStore::new(files_path(&campaign));
    let used = started
        .snapshot()
        .entities
        .iter()
        .flat_map(|entity| entity.files().iter().map(|file| file.id))
        .collect();
    if let Err(fault) = files.sweep(&used, SystemTime::now()) {
        warnings.push(format!("attached files: {fault}"));
    }
    let (content, shelf) = match content {
        Some(content) => (content, None),
        None => {
            let shelf = Shelf::open(ShelfPaths {
                shipped: content::shipped(),
                reference: paths.reference.clone(),
                choice: packs_path(&campaign),
            });
            let notes = shelf.packs().notes;
            warnings.extend(notes.iter().map(|note| format!("content: {note}")));
            (shelf.source(), Some(shelf))
        }
    };
    let env: Box<dyn CommandEnv> = Box::new(match rng {
        Some(rng) => ServerEnv::with_rng(Arc::clone(&content), rng),
        None => ServerEnv::new(Arc::clone(&content)),
    });
    let (snapshot, actor) = started.into_parts();
    let mut app = AppHandle::start(store, snapshot, env, content)?.with_files(files);
    if let Some(shelf) = shelf {
        app = app.with_shelf(shelf);
    }
    Ok(Session {
        app,
        actor,
        paths,
        campaign,
        dm_hash,
        warnings,
        _lock: lock,
    })
}

/// How other devices reach the listener.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub enum LanMode {
    /// No LAN scan; only an explicit non-loopback bind address is advertised.
    #[default]
    Off,
    /// Scan the host's interfaces and normalize the pinned host.
    Detect {
        /// A pinned `host` or `host:port` for invite links.
        host: Option<String>,
    },
    /// Use this access description as given (tests and embedders).
    Fixed(LanAccess),
}

/// How [`start_http`] binds and secures the listener.
#[derive(Clone, Debug)]
pub struct HttpOptions {
    bind: SocketAddr,
    origins: Vec<String>,
    web_dir: Option<PathBuf>,
    diagnostics: bool,
    lan: LanMode,
    dm_key: DmKeyMode,
    #[cfg(feature = "mcp")]
    mcp: bool,
}

impl HttpOptions {
    /// Binds `bind` with no extra origins, no web assets, no LAN access and a
    /// DM key file.
    #[must_use]
    #[inline]
    pub fn new(bind: SocketAddr) -> Self {
        Self {
            bind,
            origins: Vec::new(),
            web_dir: None,
            diagnostics: false,
            lan: LanMode::Off,
            dm_key: DmKeyMode::File { rotate: false },
            #[cfg(feature = "mcp")]
            mcp: false,
        }
    }

    /// Allows more browser origins.
    #[must_use]
    #[inline]
    pub fn origins(mut self, origins: impl IntoIterator<Item = String>) -> Self {
        self.origins.extend(origins);
        self
    }

    /// Serves the built browser client from `dir`.
    #[must_use]
    #[inline]
    pub fn web_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.web_dir = Some(dir.into());
        self
    }

    /// Exposes the authenticated diagnostics endpoint.
    #[must_use]
    #[inline]
    pub fn diagnostics(mut self, enabled: bool) -> Self {
        self.diagnostics = enabled;
        self
    }

    /// Lets agents connect at `/mcp` with the token of a seat.
    #[cfg(feature = "mcp")]
    #[must_use]
    #[inline]
    pub fn mcp(mut self, enabled: bool) -> Self {
        self.mcp = enabled;
        self
    }

    /// Chooses how LAN access is resolved.
    #[must_use]
    #[inline]
    pub fn lan(mut self, lan: LanMode) -> Self {
        self.lan = lan;
        self
    }

    /// Chooses how the DM's bearer token is obtained.
    #[must_use]
    #[inline]
    pub fn dm_key(mut self, mode: DmKeyMode) -> Self {
        self.dm_key = mode;
        self
    }
}

/// A running listener with the credentials and addresses it was started with.
pub struct HttpSession {
    /// The listener; dropping it stops accepting requests.
    pub server: ServerHandle,
    /// The DM's bearer token.
    pub token: ServerToken,
    /// The LAN access the listener advertises, before the bound address was
    /// added.
    pub lan: LanAccess,
    /// One-line notices about key files that were adopted or moved.
    pub notices: Vec<String>,
}

/// Resolves the DM key and LAN access, then starts the HTTP listener over
/// `session`.
///
/// The DM seat's token hash is committed before the listener binds, so no
/// request can arrive under an older key.
///
/// # Errors
///
/// [`ComposeError`] for an unusable DM key, a malformed LAN host, or a
/// listener that cannot start.
#[inline]
pub async fn start_http(
    session: &Session,
    options: HttpOptions,
) -> Result<HttpSession, ComposeError> {
    let HttpOptions {
        bind,
        origins,
        web_dir,
        diagnostics,
        lan,
        dm_key,
        #[cfg(feature = "mcp")]
        mcp,
    } = options;
    let seat = DmSeat {
        actor: session.actor,
        hash: session.dm_hash.clone(),
        key_file: dm_key_path(&session.campaign),
        legacy_file: session.paths.server_token(),
        legacy_migrated: session.paths.migrated_server_token(),
    };
    let resolved = resolve_dm_key(&session.app, &seat, &dm_key).await?;

    let lan = match lan {
        LanMode::Off => LanAccess::for_bind(bind),
        LanMode::Detect { host } => LanAccess::detect(host.as_deref(), bind)?,
        LanMode::Fixed(lan) => lan,
    };
    let mut config = ServerConfig::new(bind)
        .with_origins(origins)
        .with_diagnostics(diagnostics)
        .with_lan(lan.host().map(str::to_owned), lan.ips().iter().copied());
    if let Some(web_dir) = web_dir {
        config = config.with_web_dir(web_dir);
    }
    #[cfg(feature = "mcp")]
    {
        config = config.with_mcp(mcp);
    }
    let server = serve(session.app.clone(), config).await?;
    Ok(HttpSession {
        server,
        token: resolved.token,
        lan,
        notices: resolved.notices,
    })
}

#[cfg(test)]
mod tests {
    use localtt_adapter::reference::{FixtureSource, PackSelection};
    use localtt_core::types::{AnyEntity, Entity, EntityId, EntityKind, NoteBody};
    use localtt_engine::commands::Command;
    use tempfile::tempdir;

    use super::*;
    use crate::{Packs, app::StreamEvent, error::AppError, identity::hash_token};

    fn loopback() -> SocketAddr {
        "127.0.0.1:0".parse().expect("a socket address")
    }

    fn options(root: &std::path::Path) -> SessionOptions {
        SessionOptions::new()
            .data(root)
            .backup(false)
            .content(Arc::new(FixtureSource::new()))
            .create(CreateCampaign::new("Vault", "DM"))
    }

    #[tokio::test]
    async fn a_session_creates_the_campaign_and_holds_its_lock() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");

        // Act
        let session = open_session(options(dir.path())).expect("the campaign is created");
        let second = open_session(SessionOptions::new().data(dir.path()).backup(false));

        // Assert
        assert!(session.campaign_path().starts_with(dir.path()));
        assert!(session.warnings().is_empty());
        assert!(matches!(
            second,
            Err(ComposeError::Config(ConfigError::Locked { .. }))
        ));
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn dropping_the_session_releases_the_campaign() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");
        session.app().shutdown().await.expect("the actor stops");
        drop(session);

        // Act
        let reopened = open_session(
            SessionOptions::new()
                .data(dir.path())
                .backup(false)
                .content(Arc::new(FixtureSource::new())),
        );

        // Assert
        let reopened = reopened.expect("the lock was released");
        reopened.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_fixed_dm_key_authenticates_the_dm_seat() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");

        // Act
        let http = start_http(
            &session,
            HttpOptions::new(loopback()).dm_key(DmKeyMode::Fixed(ServerToken::from_secret("dm"))),
        )
        .await
        .expect("the listener starts");

        // Assert
        let viewer = session
            .app()
            .auth_index()
            .lookup(&hash_token("dm"))
            .expect("the fixed key resolves");
        assert_eq!(viewer.id, session.actor());
        assert_eq!(http.token.expose(), "dm");
        http.server.stop();
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn attached_files_sit_next_to_the_campaign_and_outlive_a_restart() {
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");
        let campaign = session.campaign_path().to_owned();
        let (dm, entity) = (session.actor(), EntityId::new());
        let body = NoteBody {
            text: String::new(),
        };
        let page = Entity::builder(EntityKind::Note, entity, "Plot", dm, body)
            .build()
            .expect("a note body fits its kind");
        let create = Command::CreateEntity {
            entity: Box::new(AnyEntity::from(page)),
        };
        let app = session.app();
        app.execute(dm, create).await.expect("the page is created");
        app.attach_file(dm, entity, "map.png".to_owned(), b"map".to_vec())
            .await
            .expect("the file is attached");
        let refused = app
            .attach_file(dm, entity, "/".to_owned(), b"map".to_vec())
            .await;
        assert!(refused.is_err());
        app.shutdown().await.expect("the actor stops");
        drop(session);

        let session = open_session(
            SessionOptions::new()
                .data(dir.path())
                .backup(false)
                .content(Arc::new(FixtureSource::new())),
        )
        .expect("the campaign reopens");

        let app = session.app();
        let view = app.get_entity(dm, entity).await.expect("the page is kept");
        let files = view.files.expect("the DM sees the files");
        let (_, bytes) = app
            .attached_file(dm, entity, files[0].id)
            .await
            .expect("the file reads")
            .expect("the file is kept");
        assert_eq!(bytes, b"map");
        let stored = fs::read_dir(files_path(&campaign)).expect("the directory exists");
        assert_eq!(stored.count(), 1, "a refused file is not kept");
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn the_dm_chooses_the_packs_while_others_play() {
        let dir = tempdir().expect("a temporary directory");
        let pack = dir.path().join("reference/pack.home");
        fs::create_dir_all(pack.join("items")).expect("the folder");
        fs::write(pack.join("pack.toml"), "name = \"Home\"").expect("the manifest");
        fs::write(
            pack.join("items/hat.md"),
            "+++\nname = \"Hat\"\n+++\nOdd.\n",
        )
        .expect("the item");
        let options = || SessionOptions::new().data(dir.path()).backup(false);
        let create = CreateCampaign::new("Vault", "DM");
        let session = open_session(options().create(create)).expect("the campaign is created");
        let (app, dm) = (session.app(), session.actor());
        let names = async |app: &AppHandle| {
            let sources = app.content_sources().await.expect("the sources");
            let names = sources
                .iter()
                .map(|source| source.namespace.as_str().to_owned());
            names.collect::<Vec<_>>()
        };
        assert_eq!(names(app).await, ["srd2014", "pack.home"]);
        let mut events = app.subscribe(dm).await.expect("a stream");

        let without = PackSelection {
            off: ["pack.home".to_owned()].into(),
            ..PackSelection::default()
        };
        let packs = app.choose_packs(without).await.expect("the choice is kept");

        assert_eq!(packs, app.packs());
        assert_eq!(names(app).await, ["srd2014"]);
        assert_eq!(events.recv().await, Some(StreamEvent::Lagged));
        app.shutdown().await.expect("the actor stops");
        drop(session);

        let session = open_session(options()).expect("the campaign reopens");
        assert_eq!(names(session.app()).await, ["srd2014"]);
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_session_with_its_own_content_has_no_packs() {
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");

        let refused = session.app().choose_packs(PackSelection::default()).await;

        assert!(matches!(refused, Err(AppError::NoPacks)));
        let id =
            localtt_core::types::RefId::parse("pack.home:item/hat").expect("a literal reference");
        let file = session.app().entry_file(id).await;
        assert!(matches!(file, Err(AppError::NoPacks)));
        assert_eq!(session.app().packs(), Packs::default());
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_dm_key_file_is_published_reused_and_guarded() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");
        let key_file = dm_key_path(session.campaign_path());

        // Act: the first start publishes a key file.
        let first = start_http(&session, HttpOptions::new(loopback()))
            .await
            .expect("the first start generates a key");
        first.server.stop();
        session.app().shutdown().await.expect("the actor stops");
        let published = fs::read_to_string(&key_file).expect("the key file exists");
        drop(session);

        // Assert: the next start reuses it.
        let session = open_session(
            SessionOptions::new()
                .data(dir.path())
                .backup(false)
                .content(Arc::new(FixtureSource::new())),
        )
        .expect("the campaign reopens");
        let second = start_http(&session, HttpOptions::new(loopback()))
            .await
            .expect("the matching key is reused");
        assert_eq!(second.token.expose(), published.trim());
        second.server.stop();

        // A removed key file fails closed; rotation replaces it.
        fs::remove_file(&key_file).expect("the key file is removed");
        let missing = start_http(&session, HttpOptions::new(loopback())).await;
        assert!(matches!(
            missing,
            Err(ComposeError::DmKey(DmKeyError::Missing { .. }))
        ));
        let rotated = start_http(
            &session,
            HttpOptions::new(loopback()).dm_key(DmKeyMode::File { rotate: true }),
        )
        .await
        .expect("rotation replaces the key");
        assert_ne!(rotated.token.expose(), published.trim());
        assert_eq!(
            fs::read_to_string(&key_file).expect("the key file is rewritten"),
            rotated.token.expose()
        );
        rotated.server.stop();
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn an_ephemeral_key_leaves_no_file() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");

        // Act
        let http = start_http(
            &session,
            HttpOptions::new(loopback()).dm_key(DmKeyMode::Ephemeral),
        )
        .await
        .expect("the listener starts");

        // Assert
        assert!(!dm_key_path(session.campaign_path()).exists());
        http.server.stop();
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_legacy_server_token_is_adopted_once() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");
        let legacy = dir.path().join("server.token");
        fs::write(&legacy, "legacy-secret\n").expect("the legacy token is written");

        // Act
        let http = start_http(&session, HttpOptions::new(loopback()))
            .await
            .expect("the legacy token is adopted");

        // Assert
        assert_eq!(http.token.expose(), "legacy-secret");
        assert_eq!(http.notices.len(), 1);
        assert!(!legacy.exists());
        assert!(dir.path().join("server.token.migrated").exists());
        http.server.stop();
        session.app().shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_malformed_lan_host_is_refused() {
        // Arrange
        let dir = tempdir().expect("a temporary directory");
        let session = open_session(options(dir.path())).expect("the campaign is created");

        // Act
        let result = start_http(
            &session,
            HttpOptions::new(loopback())
                .dm_key(DmKeyMode::Ephemeral)
                .lan(LanMode::Detect {
                    host: Some("http://nope".to_owned()),
                }),
        )
        .await;

        // Assert
        assert!(matches!(result, Err(ComposeError::Net(NetError::Host(_)))));
        session.app().shutdown().await.expect("the actor stops");
    }
}
