//! The `localtt` binary: CLI parsing and terminal output over
//! [`localtt_server::compose`].

use std::{
    env,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
};

use clap::{Parser, Subcommand};
use localtt_core::types::PlayerId;
use localtt_server::{
    compose::{
        ComposeError,
        CreateCampaign,
        DmKeyMode,
        HttpOptions,
        HttpSession,
        LanMode,
        Session,
        SessionOptions,
        open_session,
        start_http,
    },
    error::AppError,
    packs::{self, PacksError},
};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(name = "localtt", version, about = "Local table-top campaign server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Mode>,
    /// Campaign store path; defaults to `<data>/campaigns/default.sqlite`.
    #[arg(long, global = true)]
    campaign: Option<PathBuf>,
    /// Data root; defaults to the platform local data directory.
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    /// Create a campaign in an empty store.
    #[arg(long, global = true)]
    create: bool,
    /// Display name for a newly created campaign.
    #[arg(long, global = true, requires = "create")]
    name: Option<String>,
    /// Display name for the DM seat of a newly created campaign.
    #[arg(long, global = true, requires = "create")]
    dm: Option<String>,
    /// Explicit roster member to act as; defaults to the sole DM.
    #[arg(long, global = true, value_parser = parse_actor)]
    actor: Option<PlayerId>,
    /// Skip the startup backup.
    #[arg(long, global = true)]
    no_backup: bool,
    /// HTTP bind address; defaults to loopback, or `0.0.0.0:8787` with `--lan`.
    #[arg(long, global = true)]
    bind: Option<SocketAddr>,
    /// Bind a non-loopback address and allow detected LAN origins.
    #[arg(long, global = true)]
    lan: bool,
    /// Pinned LAN host (host or host:port) for invite links; requires `--lan`.
    #[arg(long, global = true, value_name = "HOST", requires = "lan")]
    lan_host: Option<String>,
    /// Extra browser origin allowed by the HTTP adapter; repeatable.
    #[arg(long = "origin", global = true, value_name = "URL")]
    origins: Vec<String>,
    /// Serve the built browser client from this directory; omit for API only.
    #[arg(long, global = true, value_name = "DIR")]
    web_dir: Option<PathBuf>,
    /// Expose authenticated actor and queue diagnostics.
    #[arg(long, global = true)]
    diagnostics: bool,
    /// Let agents connect at `/mcp` with the token of a seat.
    #[cfg(feature = "mcp")]
    #[arg(long, global = true)]
    mcp: bool,
    /// Do not keep a DM key file; generate a new key on every start.
    #[arg(long, global = true)]
    no_dm_key_file: bool,
    /// Replace the DM key file and the DM seat's token hash.
    #[arg(long, global = true, conflicts_with = "no_dm_key_file")]
    rotate_dm_key: bool,
}

#[derive(Clone, Debug, Subcommand)]
enum Mode {
    /// Serve the HTTP API, and the browser client with `--web-dir` (the default).
    Serve,
    /// Build content packs from their sources, or list the known ones.
    Packs {
        #[command(subcommand)]
        action: Option<PacksAction>,
    },
}

#[derive(Clone, Debug, Subcommand)]
enum PacksAction {
    /// List the packs that can be built (the default).
    List {
        /// A file with more recipes.
        #[arg(long, value_name = "FILE")]
        from: Option<PathBuf>,
    },
    /// Download the sources of some packs and build them into `<data>/reference`.
    Build {
        /// The packs, by the names in the list.
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        names: Vec<String>,
        /// Build every pack of the list.
        #[arg(long)]
        all: bool,
        /// A file with more recipes.
        #[arg(long, value_name = "FILE")]
        from: Option<PathBuf>,
        /// Write the packs into this directory instead.
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
    },
    /// Make a pack out of your own homebrew files in the 5etools format.
    Convert {
        /// The files. They become one pack, and one can build on another.
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// A file that the others build on, such as the book whose creatures they
        /// change. It is only looked things up in; repeat it for more files.
        #[arg(long, value_name = "FILE")]
        using: Vec<PathBuf>,
        /// What to call the pack: `brew.<NAME>` instead of the name in the file.
        #[arg(long)]
        name: Option<String>,
        /// Write the pack into this directory instead of `<data>/reference`.
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Error)]
enum CliError {
    #[error(transparent)]
    Compose(#[from] ComposeError),
    #[error(transparent)]
    App(#[from] AppError),
    #[error(transparent)]
    Packs(#[from] PacksError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("{0}")]
    Bind(String),
}

impl Cli {
    /// Resolves the effective bind address under the `--lan` rule.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Bind`] for a non-loopback bind without `--lan`, or a
    /// loopback bind with `--lan`.
    fn bind_address(&self) -> Result<SocketAddr, CliError> {
        const LOOPBACK: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8787);
        const ANY: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 8787);
        match (self.lan, self.bind) {
            (false, None) => Ok(LOOPBACK),
            (false, Some(address)) if address.ip().is_loopback() => Ok(address),
            (false, Some(_)) => Err(CliError::Bind(
                "a non-loopback --bind requires --lan".to_owned(),
            )),
            (true, None) => Ok(ANY),
            (true, Some(address)) if address.ip().is_loopback() => Err(CliError::Bind(
                "--lan requires a non-loopback --bind".to_owned(),
            )),
            (true, Some(address)) => Ok(address),
        }
    }

    fn session_options(&self) -> SessionOptions {
        let mut options = SessionOptions::new().backup(!self.no_backup);
        if let Some(data) = &self.data {
            options = options.data(data);
        }
        if let Some(campaign) = &self.campaign {
            options = options.campaign(campaign);
        }
        if self.create {
            options = options.create(CreateCampaign::new(
                self.name
                    .clone()
                    .unwrap_or_else(|| "New Campaign".to_owned()),
                self.dm.clone().unwrap_or_else(default_dm_name),
            ));
        }
        if let Some(actor) = self.actor {
            options = options.actor(actor);
        }
        options
    }

    fn http_options(&self) -> Result<HttpOptions, CliError> {
        let mut options = HttpOptions::new(self.bind_address()?)
            .origins(self.origins.clone())
            .diagnostics(self.diagnostics)
            .dm_key(self.dm_key_mode());
        if self.lan {
            options = options.lan(LanMode::Detect {
                host: self.lan_host.clone(),
            });
        }
        if let Some(web_dir) = &self.web_dir {
            options = options.web_dir(web_dir);
        }
        #[cfg(feature = "mcp")]
        {
            options = options.mcp(self.mcp);
        }
        Ok(options)
    }

    fn dm_key_mode(&self) -> DmKeyMode {
        if self.no_dm_key_file {
            DmKeyMode::Ephemeral
        } else {
            DmKeyMode::File {
                rotate: self.rotate_dm_key,
            }
        }
    }
}

#[tokio::main]
async fn main() {
    init_tracing();
    let cli = Cli::parse();
    let result = match &cli.command {
        Some(Mode::Serve) | None => run_serve(cli).await,
        Some(Mode::Packs { action }) => run_packs(action.as_ref(), cli.data.as_deref()),
    };
    if let Err(error) = result {
        eprintln!("localtt: {error}");
        std::process::exit(1);
    }
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("localtt_server=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

fn open(cli: &Cli) -> Result<Session, CliError> {
    let session = open_session(cli.session_options())?;
    for warning in session.warnings() {
        eprintln!("localtt: {warning}");
    }
    Ok(session)
}

/// Starts the listener; on failure stops the actor so the process can exit.
async fn serve_http(session: &Session, cli: &Cli) -> Result<HttpSession, CliError> {
    let result = match cli.http_options() {
        Ok(options) => start_http(session, options).await.map_err(CliError::from),
        Err(error) => Err(error),
    };
    match result {
        Ok(http) => {
            print_banner(cli, &http);
            Ok(http)
        }
        Err(error) => {
            if let Err(shutdown) = session.app().shutdown().await {
                eprintln!("localtt: shutdown after HTTP failure: {shutdown}");
            }
            Err(error)
        }
    }
}

async fn run_serve(cli: Cli) -> Result<(), CliError> {
    let session = open(&cli)?;
    let http = serve_http(&session, &cli).await?;

    tokio::signal::ctrl_c().await?;
    http.server.stop();
    session.app().shutdown().await?;
    Ok(())
}

fn run_packs(action: Option<&PacksAction>, data: Option<&Path>) -> Result<(), CliError> {
    match action {
        None => print!("{}", packs::list(&packs::recipes(None)?)),
        Some(PacksAction::List { from }) => {
            print!("{}", packs::list(&packs::recipes(from.as_deref())?));
        }
        Some(PacksAction::Build {
            names,
            from,
            out,
            all: _,
        }) => {
            let recipes = packs::chosen(packs::recipes(from.as_deref())?, names)?;
            packs::build(&recipes, data, out.as_deref(), |line| println!("{line}"))?;
        }
        Some(PacksAction::Convert {
            files,
            using,
            name,
            out,
        }) => {
            let output = packs::folder(data, out.as_deref())?;
            let say = |line: &str| println!("{line}");
            packs::convert_using(files, using, name.as_deref(), &output, say)?;
        }
    }
    Ok(())
}

fn print_banner(cli: &Cli, http: &HttpSession) {
    for notice in &http.notices {
        eprintln!("localtt: {notice}");
    }
    if cli.lan && http.lan.is_empty() {
        eprintln!("localtt: --lan found no non-loopback interface addresses");
    }
    let bound = http.server.local_addr();
    let local = loopback_socket(bound);
    let token = http.token.expose();
    let dm_base = http.lan.host().map_or_else(
        || format!("http://{local}"),
        |host| format!("http://{host}"),
    );
    eprintln!("localtt: DM token: {token}");
    if cli.web_dir.is_some() {
        eprintln!("localtt: DM link: {dm_base}/#token={token}");
        for url in http.lan.bases(bound.port()) {
            eprintln!("localtt: player URL: {url}/");
        }
        if http.lan.is_empty() {
            if bound.ip().is_loopback() {
                eprintln!(
                    "localtt: invite links point at this machine only; \
                     pass --lan to invite other devices"
                );
            } else {
                eprintln!(
                    "localtt: no non-loopback interface address was found; \
                     invite links fall back to loopback"
                );
            }
        }
    } else {
        eprintln!("localtt: API only; pass --web-dir to serve the browser client");
    }
    eprintln!("localtt: HTTP listening on http://{local} (bound {bound})");
    #[cfg(feature = "mcp")]
    if cli.mcp {
        eprintln!("localtt: agents connect to http://{local}/mcp with the token of their seat");
    }
    if !bound.ip().is_loopback() {
        eprintln!(
            "localtt: LAN binding is cleartext HTTP/WebSocket; use only on a trusted network"
        );
    }
}

fn loopback_socket(bound: SocketAddr) -> SocketAddr {
    let ip = if bound.is_ipv6() {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    };
    SocketAddr::new(ip, bound.port())
}

fn parse_actor(raw: &str) -> Result<PlayerId, String> {
    Uuid::parse_str(raw)
        .map(PlayerId::from_uuid)
        .map_err(|_| "actor must be a UUID".to_owned())
}

fn default_dm_name() -> String {
    env::var("USER")
        .or_else(|_| env::var("USERNAME"))
        .unwrap_or_else(|_| "DM".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_accepts_global_options_after_the_subcommand() {
        let cli = Cli::try_parse_from([
            "localtt",
            "serve",
            "--data",
            "/tmp/localtt",
            "--origin",
            "http://localhost:5173",
            "--web-dir",
            "web/dist",
            "--no-dm-key-file",
        ])
        .expect("the CLI parses");
        assert!(matches!(cli.command, Some(Mode::Serve)));
        assert_eq!(cli.data, Some(PathBuf::from("/tmp/localtt")));
        assert_eq!(cli.origins, vec!["http://localhost:5173"]);
        assert_eq!(cli.web_dir, Some(PathBuf::from("web/dist")));
        assert!(cli.no_dm_key_file);
        assert!(!cli.rotate_dm_key);
    }

    #[test]
    fn packs_are_built_by_name_or_all_of_them() {
        let parse = |arguments: &[&str]| {
            let line = ["localtt", "packs"].iter().chain(arguments);
            Cli::try_parse_from(line).map(|cli| cli.command)
        };
        assert!(matches!(parse(&[]), Ok(Some(Mode::Packs { action: None }))));
        let built = parse(&["build", "tob1", "heroes", "--data", "/tmp/localtt"]);
        let Ok(Some(Mode::Packs {
            action:
                Some(PacksAction::Build {
                    names,
                    all,
                    from,
                    out,
                }),
        })) = built
        else {
            panic!("the arguments parse");
        };
        assert_eq!(names, ["tob1", "heroes"]);
        assert!(!all && from.is_none() && out.is_none());
        assert!(parse(&["build", "--all"]).is_ok());
        assert!(parse(&["build"]).is_err());
        assert!(parse(&["build", "tob1", "--all"]).is_err());
    }

    #[test]
    fn listing_packs_needs_no_data_and_a_wrong_name_is_refused() {
        run_packs(None, None).expect("the list prints");
        run_packs(Some(&PacksAction::List { from: None }), None).expect("the list prints");
        let wrong = PacksAction::Build {
            names: vec!["gone".to_owned()],
            all: false,
            from: None,
            out: None,
        };
        let refused = run_packs(Some(&wrong), None).expect_err("there is no such pack");
        assert!(refused.to_string().contains("there is no pack gone"));
    }

    #[test]
    fn a_recipe_of_ones_own_is_built_into_the_data_root() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let from = dir.path().join("recipes.toml");
        let recipe = "[[pack]]\nnamespace = \"mine\"\ntitle = \"Mine\"\nabout = \"one feat\"\n\
                      format = \"open5e-book\"\nrevision = \"1\"\nlicense = \"CC-BY-4.0\"\n\
                      attribution = \"By me.\"\n\
                      files = [{ name = \"Feat\", from = \"feats.json\" }]\n";
        std::fs::write(&from, recipe).expect("the recipe");
        let feat = r#"[{ "pk": "a", "fields": { "name": "Fast", "desc": "You are quick." } }]"#;
        std::fs::write(dir.path().join("feats.json"), feat).expect("the feat");
        let build = PacksAction::Build {
            names: vec!["mine".to_owned()],
            all: false,
            from: Some(from),
            out: Some(dir.path().join("elsewhere")),
        };

        run_packs(Some(&build), Some(dir.path())).expect("the pack builds");

        assert!(dir.path().join("elsewhere/mine/index.json").is_file());
        assert!(!dir.path().join("reference").exists());
    }

    #[test]
    fn homebrew_files_are_converted_from_the_command_line() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("ash.json");
        let text = r#"{ "feat": [{ "name": "Ashen", "source": "Ash", "_copy": {
            "name": "Tough", "source": "Core" } }] }"#;
        std::fs::write(&file, text).expect("the file");
        let core = dir.path().join("core.json");
        let text = r#"{ "feat": [{ "name": "Tough", "source": "Core", "entries": ["Hot."] }] }"#;
        std::fs::write(&core, text).expect("the file");
        let path = file.to_str().expect("a readable path");
        let core = core.to_str().expect("a readable path");
        let line = [
            "localtt", "packs", "convert", path, "--name", "home", "--using", core,
        ];
        let cli = Cli::try_parse_from(line).expect("the command parses");
        let Some(Mode::Packs { action }) = &cli.command else {
            panic!("{:?} is another command", cli.command);
        };

        run_packs(action.as_ref(), Some(dir.path())).expect("the file converts");

        assert!(dir.path().join("reference/brew.home/index.json").is_file());
        assert!(Cli::try_parse_from(["localtt", "packs", "convert"]).is_err());
    }

    #[test]
    fn dm_key_flags_are_exclusive() {
        let error =
            Cli::try_parse_from(["localtt", "serve", "--no-dm-key-file", "--rotate-dm-key"])
                .expect_err("regenerating and rotating at once is ambiguous");
        assert!(error.to_string().contains("cannot be used with"));
    }

    #[test]
    fn a_name_requires_create() {
        let error = Cli::try_parse_from(["localtt", "serve", "--name", "Vault"])
            .expect_err("name alone is invalid");
        assert!(error.to_string().contains("--create"));
    }

    #[test]
    fn the_default_bind_is_loopback() {
        let cli = Cli::try_parse_from(["localtt", "serve"]).expect("the CLI parses");
        let bind = cli.bind_address().expect("the default binds");
        assert_eq!(bind, "127.0.0.1:8787".parse().expect("a socket address"));
        assert!(bind.ip().is_loopback());
    }

    #[cfg(feature = "mcp")]
    #[test]
    fn agents_get_in_only_when_asked_for() {
        for (arguments, open) in [(&["localtt"][..], false), (&["localtt", "--mcp"], true)] {
            let cli = Cli::try_parse_from(arguments).expect("the CLI parses");
            let options = cli.http_options().expect("the options fit");
            assert!(format!("{options:?}").contains(&format!("mcp: {open}")));
        }
    }

    #[test]
    fn lan_alone_binds_every_interface() {
        // Arrange
        let cli = Cli::try_parse_from(["localtt", "serve", "--lan"]).expect("the CLI parses");

        // Act
        let bind = cli.bind_address().expect("--lan alone resolves");

        // Assert
        assert_eq!(bind, "0.0.0.0:8787".parse().expect("a socket address"));
    }

    #[test]
    fn a_non_loopback_bind_requires_lan() {
        // Arrange
        let cli = Cli::try_parse_from(["localtt", "serve", "--bind", "192.168.1.5:9000"])
            .expect("the CLI parses");

        // Act
        let error = cli
            .bind_address()
            .expect_err("a LAN bind without --lan is refused");

        // Assert
        assert!(error.to_string().contains("requires --lan"));
    }

    #[test]
    fn lan_refuses_an_explicit_loopback_bind() {
        // Arrange
        let cli = Cli::try_parse_from(["localtt", "serve", "--lan", "--bind", "127.0.0.1:9000"])
            .expect("the CLI parses");

        // Act
        let error = cli
            .bind_address()
            .expect_err("--lan with loopback is ambiguous");

        // Assert
        assert!(error.to_string().contains("non-loopback --bind"));
    }

    #[test]
    fn lan_accepts_a_non_loopback_bind() {
        // Arrange
        let cli = Cli::try_parse_from(["localtt", "serve", "--lan", "--bind", "192.168.1.5:9000"])
            .expect("the CLI parses");

        // Act
        let bind = cli.bind_address().expect("the LAN bind resolves");

        // Assert
        assert_eq!(bind, "192.168.1.5:9000".parse().expect("a socket address"));
    }

    #[test]
    fn lan_host_requires_lan() {
        let error = Cli::try_parse_from(["localtt", "serve", "--lan-host", "tt.local"])
            .expect_err("--lan-host alone is ambiguous");
        assert!(error.to_string().contains("--lan"));
    }

    #[test]
    fn serving_is_the_default() {
        let cli = Cli::try_parse_from(["localtt", "--create"]).expect("the CLI parses");
        assert!(cli.command.is_none());
        assert!(Cli::try_parse_from(["localtt", "tui"]).is_err());
    }

    #[test]
    fn actor_parsing_rejects_non_uuids() {
        assert!(parse_actor("not-a-uuid").is_err());
        let id = Uuid::new_v4();
        assert_eq!(
            parse_actor(&id.to_string()).expect("a UUID parses"),
            PlayerId::from_uuid(id)
        );
    }
}
