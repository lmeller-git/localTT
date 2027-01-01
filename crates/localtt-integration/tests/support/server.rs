//! A real server on an ephemeral port with a temporary campaign.

use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, ensure};
use localtt_adapter::{reference::FixtureSource, rng::ChaChaRng};
use localtt_engine::commands::Command;
use localtt_server::{
    compose::{
        CreateCampaign,
        DmKeyMode,
        HttpOptions,
        LanMode,
        ServerToken,
        Session,
        SessionOptions,
        open_session,
        start_http,
    },
    http::ServerHandle,
    net::LanAccess,
};
use tempfile::TempDir;

/// The token the test browser enters on the login form.
pub(crate) const TOKEN: &str = "browser-e2e-token";

/// A running HTTP/WebSocket server and its temporary campaign.
pub(crate) struct TestServer {
    base_url: String,
    addr: SocketAddr,
    token: String,
    session: Session,
    server: ServerHandle,
    temp: Option<TempDir>,
    campaign_path: PathBuf,
    lan_ips: Vec<IpAddr>,
    advertise: Option<IpAddr>,
}

impl TestServer {
    /// Starts a fresh campaign and serves the built browser client from
    /// `web/dist`.
    pub(crate) async fn start(campaign_name: &str) -> anyhow::Result<Self> {
        Self::start_on(
            campaign_name,
            SocketAddr::from(([127, 0, 0, 1], 0)),
            Vec::new(),
            None,
        )
        .await
    }

    /// As [`Self::start`], with the shipped SRD and the example pack of
    /// `docs/examples` in place of the small test content.
    pub(crate) async fn start_with_pack(campaign_name: &str) -> anyhow::Result<Self> {
        let temp = TempDir::new().context("creating the browser-test data directory")?;
        let pack = temp.path().join("reference/pack.home");
        copy_folder(&example_pack(), &pack).context("copying the example pack")?;
        let campaign_path = temp.path().join("campaign.sqlite");
        let config = BootConfig {
            create: Some(CreateCampaign::new(campaign_name, "Test DM")),
            addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            token: TOKEN.to_owned(),
            lan_ips: Vec::new(),
            advertise: None,
        };
        boot(temp, campaign_path, config, &[]).await
    }

    /// The directory that the packs of the server are read from.
    pub(crate) fn pack_root(&self) -> PathBuf {
        self.campaign_path.with_file_name("reference")
    }

    /// Starts the server on every interface so a browser can open it through a
    /// non-loopback address, which is not a secure context.
    pub(crate) async fn start_lan(campaign_name: &str) -> anyhow::Result<Self> {
        let ip =
            lan_ipv4().context("the LAN journey needs a non-loopback IPv4 address on this host")?;
        Self::start_on(
            campaign_name,
            SocketAddr::from(([0, 0, 0, 0], 0)),
            vec![IpAddr::V4(ip)],
            Some(IpAddr::V4(ip)),
        )
        .await
    }

    async fn start_on(
        campaign_name: &str,
        bind: SocketAddr,
        lan_ips: Vec<IpAddr>,
        advertise: Option<IpAddr>,
    ) -> anyhow::Result<Self> {
        let temp = TempDir::new().context("creating the browser-test data directory")?;
        let campaign_path = temp.path().join("campaign.sqlite");
        let config = BootConfig {
            create: Some(CreateCampaign::new(campaign_name, "Test DM")),
            addr: bind,
            token: TOKEN.to_owned(),
            lan_ips,
            advertise,
        };
        boot(temp, campaign_path, config, &[]).await
    }

    /// Stops the server and starts it again on the same port and data.
    ///
    /// `commands` are applied through the actor after it loads the campaign and
    /// before the listener binds, so a reconnecting client cannot have received
    /// them as events. The browser must resync over REST to see them.
    ///
    /// # Errors
    ///
    /// Propagates store, actor and bind failures, including a port that another
    /// process took while the server was down.
    pub(crate) async fn restart(self, commands: &[Command]) -> anyhow::Result<Self> {
        self.stop().await?.start(commands).await
    }

    /// Stops the server and starts it again with a different bearer token.
    ///
    /// The browser keeps the old credential, so its next authenticated call is
    /// rejected.
    pub(crate) async fn restart_with_token(
        self,
        commands: &[Command],
        token: &str,
    ) -> anyhow::Result<Self> {
        self.stop().await?.start_with_token(commands, token).await
    }

    /// Stops the listener and joins the actor thread, keeping the data.
    pub(crate) async fn stop(mut self) -> anyhow::Result<StoppedServer> {
        let temp = self
            .temp
            .take()
            .context("the test data directory is still owned")?;
        self.server.stop();
        self.session
            .app()
            .shutdown()
            .await
            .context("stopping the browser-test actor")?;
        Ok(StoppedServer {
            addr: self.addr,
            token: self.token.clone(),
            temp,
            campaign_path: self.campaign_path.clone(),
            lan_ips: self.lan_ips.clone(),
            advertise: self.advertise,
        })
    }

    /// The origin the browser should open.
    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The bearer token the browser should use.
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// Stops the listener and joins the actor thread.
    pub(crate) async fn shutdown(&mut self) -> anyhow::Result<()> {
        self.server.stop();
        self.session
            .app()
            .shutdown()
            .await
            .context("stopping the browser-test actor")
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.server.stop();
    }
}

/// A stopped server's address, token and data, ready to be started again.
pub(crate) struct StoppedServer {
    addr: SocketAddr,
    token: String,
    temp: TempDir,
    campaign_path: PathBuf,
    lan_ips: Vec<IpAddr>,
    advertise: Option<IpAddr>,
}

impl StoppedServer {
    /// Starts the server again with the same token.
    pub(crate) async fn start(self, commands: &[Command]) -> anyhow::Result<TestServer> {
        let token = self.token.clone();
        self.start_with_token(commands, &token).await
    }

    /// Starts the server again with a different bearer token.
    pub(crate) async fn start_with_token(
        self,
        commands: &[Command],
        token: &str,
    ) -> anyhow::Result<TestServer> {
        boot(
            self.temp,
            self.campaign_path,
            BootConfig {
                create: None,
                addr: self.addr,
                token: token.to_owned(),
                lan_ips: self.lan_ips,
                advertise: self.advertise,
            },
            commands,
        )
        .await
        .context("restarting the browser-test server")
    }
}

/// How a browser-test server is created or reopened.
struct BootConfig {
    create: Option<CreateCampaign>,
    addr: SocketAddr,
    token: String,
    lan_ips: Vec<IpAddr>,
    advertise: Option<IpAddr>,
}

fn example_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pack.home")
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        if item.file_type()?.is_dir() {
            copy_folder(&item.path(), &target)?;
        } else {
            fs::copy(item.path(), target)?;
        }
    }
    Ok(())
}

/// Opens the campaign through the production composition, with a fixture
/// content source unless the data directory has packs, a seeded die source and a fixed DM key.
async fn boot(
    temp: TempDir,
    campaign_path: PathBuf,
    config: BootConfig,
    commands: &[Command],
) -> anyhow::Result<TestServer> {
    let BootConfig {
        create,
        addr,
        token,
        lan_ips,
        advertise,
    } = config;
    let mut options = SessionOptions::new()
        .data(temp.path())
        .campaign(&campaign_path)
        .backup(false)
        .rng(Box::new(ChaChaRng::from_seed([7; 32])));
    if !temp.path().join("reference").exists() {
        options = options.content(Arc::new(FixtureSource::new()));
    }
    if let Some(create) = create {
        options = options.create(create);
    }
    let session = open_session(options).context("creating or loading the browser-test campaign")?;
    for command in commands {
        session
            .app()
            .execute(session.actor(), command.clone())
            .await
            .context("applying a pre-serve test command")?;
    }

    let mut http_options = HttpOptions::new(addr)
        .web_dir(web_dist()?)
        .diagnostics(true)
        .mcp(true)
        .dm_key(DmKeyMode::Fixed(ServerToken::from_secret(token.as_str())));
    if !lan_ips.is_empty() {
        http_options = http_options.lan(LanMode::Fixed(LanAccess::new(
            None,
            lan_ips.iter().copied(),
        )));
    }
    let http = match start_http(&session, http_options).await {
        Ok(http) => http,
        Err(error) => {
            let _ = session.app().shutdown().await;
            return Err(error).context("starting the browser-test HTTP server");
        }
    };
    let server = http.server;
    let addr = server.local_addr();
    let advertised = SocketAddr::new(advertise.unwrap_or_else(|| addr.ip()), addr.port());

    Ok(TestServer {
        base_url: format!("http://{advertised}"),
        addr,
        token,
        session,
        server,
        temp: Some(temp),
        campaign_path,
        lan_ips,
        advertise,
    })
}

/// The host's default-route IPv4 address, without sending any packets.
fn lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn web_dist() -> anyhow::Result<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
    ensure!(
        path.join("index.html").is_file(),
        "web assets are missing at {}; run `just web-build` first",
        path.display()
    );
    Ok(path)
}
