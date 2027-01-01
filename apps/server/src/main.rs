//! Starts the server. The access key is kept in `<data-dir>/access-key` (made on first start).
//!
//! `backup`, `verify` and `restore` handle the server's own backup of the whole data folder.

mod access;
mod github;
mod headless;
mod login;
mod trigger;

use clap::{Parser, Subcommand, ValueEnum};
use std::net::SocketAddr;
use std::path::PathBuf;
use tracing_subscriber::fmt::writer::BoxMakeWriter;
use tracing_subscriber::filter::{FilterExt, LevelFilter};
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

/// Tokio frees much of what one worker allocates on another, which glibc's malloc serialises on an arena lock.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// `agent=path` for `--agent-bin`: the agent must be one the server runs.
fn agent_bin(text: &str) -> Result<(String, PathBuf), String> {
    let (agent, path) = text.split_once('=').ok_or("write it as agent=path")?;
    if engine::agents::spec(agent).is_none() {
        let known: Vec<_> = engine::agents::AGENTS.iter().map(|a| a.id).collect();
        return Err(format!("unknown agent {agent}; one of {}", known.join(", ")));
    }
    Ok((agent.to_owned(), PathBuf::from(path)))
}

#[derive(Parser)]
#[command(version, about = "The OpenRustBot server", args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    serve: Args,
}

#[derive(Subcommand)]
enum GithubCommand {
    /// Sign the running server's owner in to GitHub.
    Login(github::Login),
}

#[derive(Subcommand)]
enum Command {
    /// Write the whole data folder (keys and CLI logins included) to one archive, sealed with a password. Works while
    /// the server runs.
    Backup {
        #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        /// The archive to write; it must not exist and must lie outside the data folder.
        #[arg(long)]
        out: PathBuf,
        #[command(flatten)]
        password: PasswordArgs,
        /// Write a plain `.tar.gz`. Anyone with the file then has the server's keys.
        #[arg(long)]
        no_seal: bool,
    },
    /// Read an archive through and check every file and the database.
    Verify {
        archive: PathBuf,
        #[command(flatten)]
        password: PasswordArgs,
    },
    /// Bring the owner's bots, groups, conversations and messages over from a backup of the earlier Leaf Bot app.
    /// Stop the server first. Running it again adds only what is new.
    ImportLeafbot(ImportArgs),
    /// Bring bots over from an OpenBot export: the .zip, or the folder it was unpacked into. Stop the server first;
    /// `--preview` only reads the file. Running it again adds only what is new.
    ImportTransfer(TransferArgs),
    /// Link the running server to an account: to openrustbot.com with an install code from its "Add a server" page, or to
    /// the server's own account service with the token from its server list. People the owner invites can then sign
    /// in to this server.
    Link {
        #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        /// The running server, as this machine reaches it.
        #[arg(long, default_value = "http://127.0.0.1:7420")]
        server: String,
        /// The account service. Left out with an install code, openrustbot.com's (https://api.openrustbot.com).
        #[arg(long, env = "OPENRUSTBOT_ACCOUNT_URL")]
        account: Option<String>,
        /// The install code or link token. Kept out of the command line when given as `OPENRUSTBOT_LINK_TOKEN`.
        #[arg(long, env = "OPENRUSTBOT_LINK_TOKEN", hide_env_values = true)]
        token: String,
    },
    /// Link the running server to your openrustbot.com account: it asks for your email and the code sent to it, and the
    /// server then shows in the account's server list. In a container: `docker exec -it <container> openrustbot-server login`.
    Login {
        #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        /// The running server, as this machine reaches it.
        #[arg(long, default_value = "http://127.0.0.1:7420")]
        server: String,
        /// The account service.
        #[arg(long, env = "OPENRUSTBOT_ACCOUNT_URL", default_value = relay::account::DEFAULT_ACCOUNT)]
        account: String,
        /// The name the account lists the server by; the host of its public address when left out.
        #[arg(long)]
        name: Option<String>,
        /// The account's email; asked when left out.
        email: Option<String>,
    },
    /// Connect the bots to GitHub from this machine's terminal, with no browser on it: the command shows a code to enter
    /// at GitHub from any device.
    Github {
        #[command(subcommand)]
        command: GithubCommand,
    },
    /// Show the access key the apps ask for, or make another in its place. Paired devices go on; what was opened with the
    /// old key is closed.
    AccessKey {
        #[command(flatten)]
        at: access::At,
        /// Make another key; the old one opens nothing from then on.
        #[arg(long)]
        rotate: bool,
    },
    /// Say whether the server asks its owner for a code of an authenticator app, or stop it asking: for an owner who
    /// lost the phone and the recovery codes.
    SecondFactor {
        #[command(flatten)]
        at: access::At,
        /// Stop asking for codes.
        #[arg(long)]
        off: bool,
    },
    /// Start a routine from a script on this machine, once for each key. With no server answering, the event is written
    /// down in the data folder and taken when the server runs.
    Trigger(trigger::Trigger),
    /// Ask a bot of the running server and print its answer.
    Ask(headless::ask::Ask),
    /// Give a bot of the running server a task, wait for it and read what came of it.
    Task {
        #[command(subcommand)]
        command: headless::task::Task,
    },
    /// Make a team of bots on the running server from a file.
    Team {
        #[command(subcommand)]
        command: headless::team::Team,
    },
    /// Restore an archive into an empty or missing data folder. Stop the server first.
    Restore {
        archive: PathBuf,
        #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[command(flatten)]
        password: PasswordArgs,
    },
}

#[derive(clap::Args)]
struct ImportArgs {
    /// The backup (`.ybk`), made in the earlier Leaf Bot app's settings.
    backup: PathBuf,
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// A file whose first line is the backup's password. Without it: `OPENRUSTBOT_IMPORT_PASSWORD`.
    #[arg(long)]
    password_file: Option<PathBuf>,
    /// The server's secret key, as it is given to the server (32 bytes, base64). Without it, `<data-dir>/secret-key`.
    #[arg(long, env = "OPENRUSTBOT_SECRET_KEY", hide_env_values = true)]
    secret_key: Option<String>,
}

/// Opens a stopped server's data for an import, and holds it so that no server starts on it meanwhile.
async fn open_for_import(data_dir: &std::path::Path, secret_key: Option<&str>) -> anyhow::Result<(std::fs::File, std::sync::Arc<server::App>)> {
    let lock = server::lock_data_dir(data_dir)?;
    // A server that has run here keeps its key in the folder or is given it: opening its data without the key
    // would make a new one beside it and read nothing that was sealed with the old.
    if data_dir.join(server::db_seal::DB).exists() && server::secrets::Sealer::read(data_dir, secret_key)?.is_none() {
        anyhow::bail!(
            "{} has no secret-key file; give the server's key with --secret-key or OPENRUSTBOT_SECRET_KEY",
            data_dir.display()
        );
    }
    let app = server::open(server::Config {
        data_dir: data_dir.to_owned(),
        listen: SocketAddr::from(([127, 0, 0, 1], 0)),
        engine: server::EngineChoice::Claude(engine::claude::ClaudeConfig {
            bin: "claude".into(),
            model: None,
            config_dir: None,
            scrub_env: true,
            transcript: None,
            sandbox: Some(engine::claude::Sandbox { hidden: vec![std::path::absolute(data_dir)?], around: false }),
        }),
        extra_hosts: vec![],
        idle_close: std::time::Duration::from_secs(1),
        access_key: None,
        codezal: Default::default(),
        codex: Default::default(),
        agents: Default::default(),
        secret_key: secret_key.map(str::to_owned),
        public_url: None,
        access_poll: std::time::Duration::from_secs(60),
        card_waits: Default::default(),
        reaction_wait: server::reactions::WAIT,
        live_origin: None,
        assistants: true,
        local: false,
        relay: None,
        reports: None,
    })
    .await?;
    Ok((lock, app))
}

fn print_lines(report: &server::transfer::Report) {
    for line in report.lines(server::Locale::En) {
        println!("{line}");
    }
}

#[derive(clap::Args)]
struct TransferArgs {
    /// The exported .zip, or the folder it was unpacked into.
    export: PathBuf,
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// Say what would come over and what would not, and change nothing.
    #[arg(long)]
    preview: bool,
    /// Bring the files of the bots' folders and of the one they share too.
    #[arg(long)]
    with_files: bool,
    /// The server's secret key, as it is given to the server (32 bytes, base64). Without it, `<data-dir>/secret-key`.
    #[arg(long, env = "OPENRUSTBOT_SECRET_KEY", hide_env_values = true)]
    secret_key: Option<String>,
}

#[derive(clap::Args)]
struct PasswordArgs {
    /// A file whose first line is the password. Without it the password comes from `OPENRUSTBOT_BACKUP_PASSWORD`.
    #[arg(long)]
    password_file: Option<PathBuf>,
}

impl PasswordArgs {
    fn get(&self) -> anyhow::Result<Option<String>> {
        if let Some(file) = &self.password_file {
            let text = std::fs::read_to_string(file)?;
            return Ok(Some(text.lines().next().unwrap_or_default().to_owned()));
        }
        Ok(std::env::var("OPENRUSTBOT_BACKUP_PASSWORD").ok().filter(|p| !p.is_empty()))
    }
}

#[derive(clap::Args)]
struct Args {
    /// Folder for the database, the access key and the bots' workspaces.
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// Address to listen on. Without it: `0.0.0.0:$PORT` when `PORT` is set (Railway), else `127.0.0.1:7420`.
    #[arg(long, env = "OPENRUSTBOT_LISTEN")]
    listen: Option<SocketAddr>,
    /// Which agent answers. `script` writes the text back and spends no real turns.
    #[arg(long, value_enum, default_value_t = EngineArg::Claude)]
    engine: EngineArg,
    /// A `claude` executable installed here. Without it the server installs the version it was tested with into the
    /// data folder; the desktop app's own server first runs the person's `claude` from the search path, when the
    /// folder has no install yet and that one is not older than the pinned version.
    #[arg(long, env = "OPENRUSTBOT_CLAUDE_BIN")]
    claude_bin: Option<PathBuf>,
    #[arg(long)]
    model: Option<String>,
    /// The CLI's login folder; the person's own `~/.claude` when not given.
    #[arg(long)]
    claude_config_dir: Option<PathBuf>,
    /// Whether Claude Code strips login secrets from the environment of the commands a bot runs. On Linux that
    /// needs bubblewrap, and Claude Code does not start without it; turn it off only where bubblewrap cannot run
    /// and something else is the boundary, as the container is in the Docker image. The server passes the CLI no
    /// secrets in its environment either way.
    #[arg(long, env = "OPENRUSTBOT_CLAUDE_ENV_SCRUB", default_value_t = true, action = clap::ArgAction::Set)]
    claude_env_scrub: bool,
    /// Whether the commands a Claude bot runs are kept in the operating system's sandbox, which hides the home and the
    /// server's data from them and lets them write only in the chat's folders. On Linux it needs bubblewrap and
    /// socat, and a Claude chat does not start without them; turn it off only where something else is the boundary,
    /// as the container is in the Docker image.
    #[arg(long, env = "OPENRUSTBOT_CLAUDE_SANDBOX", default_value_t = true, action = clap::ArgAction::Set)]
    claude_sandbox: bool,
    /// Whether a Claude bot whose commands run outside the CLI's own sandbox (`--claude-sandbox false`, as in the Docker
    /// image) is kept out of the data folder but for its own folders, as a Codex bot is. Only on Linux: on a Mac the CLI
    /// keeps its login in the keychain, which these walls do not lead it to. Where the system cannot put them up the
    /// server says so, and such a bot runs without them.
    #[arg(long, env = "OPENRUSTBOT_CLAUDE_WALLS", default_value_t = true, action = clap::ArgAction::Set)]
    claude_walls: bool,
    /// Whether the other coding agents (`--agent-bin`) are kept out of the data folder but for the chat's folders and
    /// their own settings. On in the Docker image; elsewhere some of them put their commands in a sandbox of their own,
    /// which cannot start inside these walls. Only on Linux: on a Mac the server puts agents that ask first in a sandbox
    /// already, and macOS starts none inside another.
    #[arg(long, env = "OPENRUSTBOT_AGENT_WALLS", default_value_t = false, action = clap::ArgAction::Set)]
    agent_walls: bool,
    /// Another host name clients may use, e.g. the Mac's address on the local network. Repeatable.
    #[arg(long = "allow-host", env = "OPENRUSTBOT_ALLOW_HOSTS", value_delimiter = ',')]
    allow_hosts: Vec<String>,
    /// Seconds an agent process may sit without a turn before it is closed.
    #[arg(long, default_value_t = 600)]
    idle_secs: u64,
    /// Seconds the server, told to stop, waits for the turns running to end; 0 stops at once. A container's stop
    /// grace period must be longer.
    #[arg(long, env = "OPENRUSTBOT_DRAIN_SECS", default_value_t = 0)]
    drain_secs: u64,
    /// A `codezal` executable installed here, for bots that use a model with an API key. Without it the server
    /// installs the version it was tested with into the data folder.
    #[arg(long, env = "OPENRUSTBOT_CODEZAL_BIN")]
    codezal_bin: Option<PathBuf>,
    /// Whether a codezal bot, which runs its tools in its own process as the server's user, is kept out of the data
    /// folder but for its own folders: Landlock on Linux, the system's sandbox on macOS. A codezal chat does not start
    /// where those cannot be put up; turn it off only where something else keeps bots from the data, which the
    /// container alone does not: the server and its bots share its user there.
    #[arg(long, env = "OPENRUSTBOT_CODEZAL_SANDBOX", default_value_t = true, action = clap::ArgAction::Set)]
    codezal_sandbox: bool,
    /// The `codex` executable for bots on the Codex engine. Installed into the data folder at the pinned version when
    /// not given; the desktop app's own server first runs the person's `codex` from the search path, as with
    /// `--claude-bin`.
    #[arg(long, env = "OPENRUSTBOT_CODEX_BIN")]
    codex_bin: Option<PathBuf>,
    /// The folder holding Codex's login (`auth.json`); the server user's own `~/.codex` when not given. Bots do
    /// not run in it: only the login is taken from it.
    #[arg(long, env = "OPENRUSTBOT_CODEX_HOME")]
    codex_home: Option<PathBuf>,
    /// Whether Codex holds a bot's commands in its own sandbox, which on Linux needs bubblewrap. Turn it off only
    /// where bubblewrap cannot run and something else is the boundary, as the container is in the Docker image.
    #[arg(long, env = "OPENRUSTBOT_CODEX_SANDBOX", default_value_t = true, action = clap::ArgAction::Set)]
    codex_sandbox: bool,
    /// Whether a Codex bot whose commands run outside Codex's own sandbox (`--codex-sandbox false`, as in the Docker
    /// image) is kept out of the data folder but for its own folders, as a codezal bot is. Such a Codex chat does not
    /// start where those walls cannot be put up; turn it off only where something else keeps bots from the data.
    #[arg(long, env = "OPENRUSTBOT_CODEX_WALLS", default_value_t = true, action = clap::ArgAction::Set)]
    codex_walls: bool,
    /// The executable of another coding agent (OpenCode, Gemini CLI, Kimi Code, Cursor, GitHub Copilot, Antigravity)
    /// as `agent=path`, repeatable. Without one the agent is looked up on the PATH, and is reported as not installed
    /// when it is not there; Antigravity, and OpenCode when the PATH has none that may run, are installed into the data
    /// folder at the pinned version instead.
    #[arg(long = "agent-bin", env = "OPENRUSTBOT_AGENT_BINS", value_name = "AGENT=PATH", value_delimiter = ',', value_parser = agent_bin)]
    agent_bins: Vec<(String, PathBuf)>,
    /// The key provider keys are sealed with (32 bytes, base64). Without it, `<data-dir>/secret-key`, made on first
    /// start.
    #[arg(long, env = "OPENRUSTBOT_SECRET_KEY", hide_env_values = true)]
    secret_key: Option<String>,
    /// Where phones reach this server, like `https://bots.example.com`; given in the QR code and to the account
    /// service. Its host name is accepted like `--allow-host`.
    #[arg(long, env = "OPENRUSTBOT_PUBLIC_URL")]
    public_url: Option<String>,
    /// The signalling relay devices reach this server through once it is linked to openrustbot.com, like
    /// `wss://signal.example.com/v1/signal`. Without it, openrustbot.com's own.
    #[arg(long, env = "OPENRUSTBOT_RELAY_URL")]
    relay_url: Option<String>,
    /// Stop once the data is open, with exit code 3, when nothing here runs on its own (no routine that is on, no
    /// follow-up, no chat app or openrustbot.com link). The desktop app starts its server this way while its window
    /// shows another server.
    #[arg(long = "only-with-work")]
    only_with_work: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum EngineArg {
    Claude,
    Script,
}

/// The command line. The commands scripts tell outcomes by have 2 for work that waits for the person, which is what a
/// mistyped call would end with too.
fn parsed() -> Cli {
    Cli::try_parse().unwrap_or_else(|e| {
        let scripted = std::env::args().nth(1).is_some_and(|c| headless::COMMANDS.contains(&c.as_str()));
        if scripted && e.use_stderr() {
            let _ = e.print();
            std::process::exit(1);
        }
        e.exit()
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = parsed();
    let asked = tracing_subscriber::EnvFilter::try_from_default_env().ok();
    // Whoever sets a filter of their own is looking for something, and sees all of it.
    let tried_ways = server::problems::TriedWays { shown: asked.is_some() };
    let filter = asked.unwrap_or_else(|| "info,sqlx=warn".into()).and(tried_ways);
    // The filter is for the log alone: the owner hears of a problem however quiet the log is set.
    let (watch, heard) = server::problems::watch();
    // What a command prints is its answer, which a script reads: its log goes beside it.
    let out = if cli.command.is_some() { BoxMakeWriter::new(std::io::stderr) } else { BoxMakeWriter::new(std::io::stdout) };
    tracing_subscriber::registry().with(tracing_subscriber::fmt::layer().with_writer(out).with_filter(filter)).with(watch.with_filter(LevelFilter::WARN)).init();
    match cli.command {
        None => serve(cli.serve, heard).await,
        Some(Command::Backup { data_dir, out, password, no_seal }) => {
            let seal = match (no_seal, password.get()?) {
                (true, _) => server::backup::Seal::None,
                (false, Some(p)) => server::backup::Seal::Password(p),
                (false, None) => anyhow::bail!(
                    "give a password with --password-file or OPENRUSTBOT_BACKUP_PASSWORD, or pass --no-seal"
                ),
            };
            let summary = server::backup::backup(&data_dir, &out, seal).await?;
            println!("wrote {} ({} files, {} bytes before compression)", out.display(), summary.files, summary.bytes);
            for note in &summary.notes {
                eprintln!("warning: {note}");
            }
            Ok(())
        }
        Some(Command::Verify { archive, password }) => {
            let m = server::backup::verify(&archive, password.get()?).await?;
            println!("ok: {} files, database version {}, server {}", m.files.len(), m.migrations, m.server_version);
            Ok(())
        }
        Some(Command::ImportLeafbot(a)) => {
            let password = match &a.password_file {
                Some(f) => std::fs::read_to_string(f)?.lines().next().unwrap_or_default().to_owned(),
                None => std::env::var("OPENRUSTBOT_IMPORT_PASSWORD")
                    .map_err(|_| anyhow::anyhow!("give the backup's password with --password-file or OPENRUSTBOT_IMPORT_PASSWORD"))?,
            };
            let (_lock, app) = open_for_import(&a.data_dir, a.secret_key.as_deref()).await?;
            let r = server::leafbot::import(&app, &a.backup, &password).await?;
            for line in r.lines(server::Locale::En) {
                println!("{line}");
            }
            Ok(())
        }
        Some(Command::ImportTransfer(a)) => {
            // Read for no one in particular: the lines are the same for everyone.
            if a.preview {
                print_lines(&server::transfer::preview(&a.export, "")?.report);
                return Ok(());
            }
            let (_lock, app) = open_for_import(&a.data_dir, a.secret_key.as_deref()).await?;
            print_lines(&server::transfer::import(&app, &a.export, a.with_files).await?);
            Ok(())
        }
        Some(Command::Link { data_dir, server, account, token }) => {
            login::print_linked(&login::link(&data_dir, &server, account.unwrap_or_default(), token).await?);
            Ok(())
        }
        Some(Command::Login { data_dir, server, account, name, email }) => login::login(&data_dir, &server, &account, email, name).await,
        Some(Command::Github { command: GithubCommand::Login(login) }) => github::login(login).await,
        Some(Command::AccessKey { at, rotate }) => access::access_key(at, rotate).await,
        Some(Command::SecondFactor { at, off }) => access::second_factor(at, off).await,
        Some(Command::Trigger(event)) => trigger::trigger(event).await,
        Some(Command::Ask(ask)) => std::process::exit(headless::ask::run(ask).await),
        Some(Command::Task { command }) => std::process::exit(headless::task::run(command).await),
        Some(Command::Team { command }) => std::process::exit(headless::team::run(command).await),
        Some(Command::Restore { archive, data_dir, password }) => {
            // Held throughout, so a server started meanwhile does not open a database the restore then replaces.
            let _lock = server::lock_data_dir(&data_dir)?;
            let known = server::db::MIGRATOR.migrations.len();
            let m = server::backup::restore(&archive, password.get()?, &data_dir, known).await?;
            println!("restored {} files into {}", m.files.len(), data_dir.display());
            Ok(())
        }
    }
}

/// How often the computer's proxy is read again: a laptop that changed its network should not wait long for its bots.
const PROXY_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// Reads the proxy set for the person's computer, before anything asks for it, and again for as long as the server
/// runs: it goes on after the app that started it, and from one network to the next.
async fn follow_the_proxy() {
    let read = || tokio::task::spawn_blocking(system_proxy::refresh);
    let _ = read().await;
    if system_proxy::KEPT_HERE {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(PROXY_AGAIN).await;
                let _ = read().await;
            }
        });
    }
}

async fn serve(args: Args, heard: tokio::sync::mpsc::Receiver<server::problems::Seen>) -> anyhow::Result<()> {
    // Before anything is written or installed in the folder.
    let _lock = server::lock_data_dir(&args.data_dir)?;
    server::problems::keep_crashes(&args.data_dir);
    // The script engine is for trying the server out: it installs nothing.
    let real = matches!(args.engine, EngineArg::Claude);
    // Before a CLI installed on this computer is weighed against the versions known to break.
    runtimes::remote_blocked::load_kept(&args.data_dir);
    let local = std::env::var_os(server::STARTED_BY_DESKTOP).is_some();
    if local {
        follow_the_proxy().await;
    }
    let mut claude_given = args.claude_bin;
    let mut codex_given = args.codex_bin;
    if real && local {
        claude_given = claude_given.or(installed_here(&args.data_dir, "claude").await);
        codex_given = codex_given.or(installed_here(&args.data_dir, "codex").await);
    }
    let mut agent_bins: std::collections::HashMap<String, PathBuf> = args.agent_bins.into_iter().collect();
    // OpenCode keeps its sign-ins and chats in one database for every install of it, which a later version changes: the
    // person's own install runs here too, whatever this folder holds, so an earlier one never opens what theirs wrote.
    let mut opencode_given = agent_bins.remove("opencode");
    if real && opencode_given.is_none() {
        opencode_given = on_this_computer(&args.data_dir, "opencode").await;
    }
    // The CLIs given are used as they are; the others are installed in the background, one after the other, so the
    // server answers meanwhile and a turn that needs one says it is not there yet.
    let mut install = vec![];
    let mut cli = |name: &str, given: Option<PathBuf>, wanted: bool| -> PathBuf {
        if let Some(bin) = given {
            if wanted {
                tokio::spawn(warn_if_blocked(name.to_owned(), bin.clone()));
            }
            return bin;
        }
        match runtimes::pinned(&args.data_dir, name) {
            Ok(pinned) => {
                let bin = pinned.current_executable();
                if wanted {
                    install.push(pinned);
                }
                bin
            }
            Err(e) => {
                tracing::warn!("{e:#}; using {name} from the PATH");
                PathBuf::from(name)
            }
        }
    };
    let claude_bin = cli("claude", claude_given, real);
    let codezal_bin = cli("codezal", args.codezal_bin, real);
    let codex_bin = cli("codex", codex_given, real);
    let antigravity = cli("antigravity", agent_bins.remove("antigravity"), real);
    agent_bins.insert("antigravity".into(), antigravity);
    // Last, as the largest that the fewest use. The script engine leaves it to be looked up on the PATH.
    if real {
        let opencode = cli("opencode", opencode_given, real);
        agent_bins.insert("opencode".into(), opencode);
    }
    // These bots ran without walls before there were any: on a kernel that cannot put them up they go on so, and the
    // owner is told, rather than stop at an update.
    let linux = cfg!(target_os = "linux");
    if args.agent_walls && !linux {
        tracing::warn!("OPENRUSTBOT_AGENT_WALLS puts up walls on Linux only: the other coding agents run without them here");
    }
    let walled = linux && ((!args.claude_sandbox && args.claude_walls) || args.agent_walls);
    let walls_up = walled
        && engine::walls::available()
            .inspect_err(|e| tracing::warn!("this system cannot keep the commands of Claude bots and other agents out of the server's data folder: {e}"))
            .is_ok();
    let data = std::path::absolute(&args.data_dir)?;
    let engine = match args.engine {
        EngineArg::Script => server::EngineChoice::Script,
        EngineArg::Claude => server::EngineChoice::Claude(engine::claude::ClaudeConfig {
            bin: claude_bin,
            model: args.model,
            config_dir: args.claude_config_dir,
            scrub_env: args.claude_env_scrub,
            transcript: None,
            sandbox: match args.claude_sandbox {
                true => Some(engine::claude::Sandbox { hidden: vec![data.clone()], around: false }),
                false => (walls_up && args.claude_walls).then(|| engine::claude::Sandbox { hidden: vec![data.clone()], around: true }),
            },
        }),
    };
    // Where the system cannot put walls up, the data folder is still named, so a codezal chat fails to start rather
    // than run beside the data unwalled.
    let codezal_hidden = if args.codezal_sandbox { vec![std::path::absolute(&args.data_dir)?] } else { vec![] };
    if args.codezal_sandbox && !engine::walls::SUPPORTED {
        tracing::warn!(
            "this system has no sandbox to keep codezal bots out of the server's data folder, so their chats do not start; \
             set OPENRUSTBOT_CODEZAL_SANDBOX=false only where something else keeps them from it"
        );
    }
    // Codex's own sandbox cannot start inside walls, and reads anywhere: the walls go up only where it is off.
    let codex_hidden = if !args.codex_sandbox && args.codex_walls { vec![std::path::absolute(&args.data_dir)?] } else { vec![] };
    let listen = match (args.listen, std::env::var("PORT").ok()) {
        (Some(addr), _) => addr,
        (None, Some(port)) => SocketAddr::from(([0, 0, 0, 0], port.parse::<u16>()?)),
        (None, None) => SocketAddr::from(([127, 0, 0, 1], 7420)),
    };
    let app = server::open(server::Config {
        data_dir: args.data_dir.clone(),
        listen,
        engine,
        extra_hosts: args.allow_hosts,
        idle_close: std::time::Duration::from_secs(args.idle_secs),
        access_key: None,
        codezal: engine::codezal::CodezalConfig { bin: codezal_bin, transcript: None, hidden: codezal_hidden },
        codex: engine::codex::CodexConfig { bin: codex_bin, login_home: args.codex_home, transcript: None, own_sandbox: args.codex_sandbox, hidden: codex_hidden },
        agents: engine::agents::AgentsConfig { bins: agent_bins, hidden: if walls_up && args.agent_walls { vec![data] } else { vec![] }, ..Default::default() },
        secret_key: args.secret_key,
        public_url: args.public_url,
        access_poll: std::time::Duration::from_secs(60),
        card_waits: Default::default(),
        reaction_wait: server::reactions::WAIT,
        live_origin: None,
        assistants: true,
        local,
        relay: args.relay_url,
        reports: None,
    })
    .await;
    let app = match app {
        Err(e) if e.chain().any(|c| c.is::<server::db::NewerData>()) => {
            eprintln!("{e:#}");
            std::process::exit(protocol::NEWER_DATA_EXIT);
        }
        app => app?,
    };
    if args.only_with_work && !server::background_work::has_work(&app).await? {
        tracing::info!("nothing here runs on its own; the server stops until it is opened");
        std::process::exit(protocol::NOTHING_TO_RUN_EXIT);
    }
    // After the server has made its data folder, and only once it starts.
    if !install.is_empty() {
        // Turns wait for theirs, so one started at once does not find the new version of its agent missing.
        let mut left = std::collections::BTreeSet::new();
        for pinned in &install {
            let linked = pinned.prepare().unwrap_or_else(|e| {
                tracing::error!(cli = %pinned.name, "{e:#}");
                false
            });
            if !linked {
                left.insert(pinned.name.clone());
            }
        }
        app.installing.send_replace(left);
        let told = app.clone();
        let data_dir = args.data_dir.clone();
        tokio::spawn(async move {
            match runtimes::client() {
                Ok(client) => {
                    for pinned in &install {
                        take(&client, &told, pinned).await;
                        told.installing.send_modify(|left| {
                            left.remove(&pinned.name);
                        });
                    }
                    keep_off_blocked(client, data_dir, install).await;
                }
                Err(e) => {
                    tracing::error!("{e:#}");
                    told.installing.send_modify(|left| left.clear());
                }
            }
        });
    }
    // Fetched by the server program only, so tests and imports never reach the network for it.
    server::prices::spawn_refresh(app.clone());
    tracing::info!(file = %args.data_dir.join("access-key").display(), "access key");
    let problems = server::problems::keep(app.clone(), heard);
    let served = server::serve(app, std::time::Duration::from_secs(args.drain_secs)).await;
    problems.finish().await;
    served
}

/// On the desktop app's own server, the person's own install of a CLI, run while the data folder has no install of
/// the pinned one: a computer that has Claude Code or Codex already then needs no download before its bots answer. A
/// folder that has the pinned install keeps it, so an update of the server does not move it to a version not tested.
async fn installed_here(data_dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    let pinned = runtimes::pinned(data_dir, name).ok()?;
    if pinned.current_executable().exists() {
        return None;
    }
    on_this_computer(data_dir, name).await
}

/// The person's own install of a CLI, when it may run in place of the pinned one.
async fn on_this_computer(data_dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    let pinned = runtimes::pinned(data_dir, name).ok()?;
    let (bin, version) = runtimes::system::find(&pinned).await?;
    tracing::info!(cli = name, %version, bin = %bin.display(), "using the one installed on this computer");
    Some(bin)
}

/// Installs the pinned CLI and links it once it starts; when that fails, the install before it is run meanwhile.
async fn take(client: &reqwest::Client, app: &server::App, pinned: &runtimes::Pinned) {
    let taken = match runtimes::ensure(client, pinned, runtimes::Limits::default()).await {
        Ok(_) => pinned.take_pinned().await,
        Err(e) => Err(e),
    };
    let Err(e) = taken else { return };
    match pinned.fall_back() {
        Ok(Some(version)) => tracing::warn!(cli = %pinned.name, %version, "{e:#}; running the earlier install meanwhile; the server tries again when it next starts"),
        Ok(None) => {
            tracing::error!("{e:#}; the server tries again when it next starts");
            app.install_errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(pinned.name.clone(), format!("{e:#}"));
        }
        Err(link) => tracing::error!(cli = %pinned.name, "{e:#}; {link:#}"),
    }
}

/// Reads the published list of broken versions now and then, and moves each CLI off a version it names.
async fn keep_off_blocked(client: reqwest::Client, data_dir: PathBuf, install: Vec<runtimes::Pinned>) {
    loop {
        if let Err(e) = runtimes::remote_blocked::refresh(&client, runtimes::remote_blocked::SOURCE, &data_dir).await {
            tracing::debug!("the list of broken CLI versions was not read: {e:#}");
        }
        for pinned in &install {
            if let Err(e) = pinned.leave_blocked() {
                tracing::error!(cli = %pinned.name, "{e:#}");
            }
        }
        tokio::time::sleep(runtimes::remote_blocked::EVERY).await;
    }
}

/// Says so when a CLI installed here is a version known to break with this server.
async fn warn_if_blocked(name: String, bin: PathBuf) {
    let run = tokio::process::Command::new(&bin).arg("--version").kill_on_drop(true).output();
    let Ok(Ok(out)) = tokio::time::timeout(std::time::Duration::from_secs(20), run).await else { return };
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(version) = runtimes::parse_version(&text)
        && runtimes::blocked(&name, &version)
    {
        tracing::warn!(%version, bin = %bin.display(), "this {name} version is known to break with this server; use another");
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::Parser;

    #[test]
    fn claude_strips_its_commands_environment_unless_told_the_place_cannot() {
        let scrub = |args: &[&str]| Cli::try_parse_from(args).unwrap().serve.claude_env_scrub;
        assert!(scrub(&["openrustbot-server"]));
        assert!(!scrub(&["openrustbot-server", "--claude-env-scrub", "false"]));
    }

    #[test]
    fn an_import_is_given_the_servers_secret_key_as_the_server_is() {
        let cli = Cli::try_parse_from(["openrustbot-server", "import-leafbot", "old.ybk", "--secret-key", "K"]).unwrap();
        assert!(matches!(cli.command, Some(super::Command::ImportLeafbot(a)) if a.secret_key.as_deref() == Some("K")));
    }
}
