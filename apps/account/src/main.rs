//! The account service binary.

use clap::Parser;
use std::sync::Arc;

/// Tokio frees much of what one worker allocates on another, which glibc's malloc serialises on an arena lock.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(version, about = "The OpenRustBot account service")]
struct Args {
    /// Where the database is kept.
    #[arg(long, env = "OPENRUSTBOT_ACCOUNT_DATA", default_value = "./account-data")]
    data_dir: std::path::PathBuf,
    #[arg(long, env = "OPENRUSTBOT_ACCOUNT_LISTEN", default_value = "127.0.0.1:7430")]
    listen: std::net::SocketAddr,
    /// The service's public address, the `iss` of its tickets (`https://account.example.com`).
    #[arg(long, env = "OPENRUSTBOT_ACCOUNT_ISSUER")]
    issuer: String,
    /// The SMTP server, as a URL (`smtps://user:password@smtp.example.com:465`).
    #[arg(long, env = "OPENRUSTBOT_SMTP_URL", hide_env_values = true)]
    smtp_url: Option<String>,
    /// The sender of the emails.
    #[arg(long, env = "OPENRUSTBOT_MAIL_FROM", default_value = "OpenRustBot <hello@openrustbot.com>")]
    mail_from: String,
    /// Write the emails, sign-in codes included, to the log instead of sending them. For trying the service out.
    #[arg(long, conflicts_with = "smtp_url")]
    mail_to_log: bool,
    /// Apple's notification key (`AuthKey_XXXX.p8`); without it servers cannot send notices to phones.
    #[arg(long, env = "OPENRUSTBOT_APNS_KEY_FILE", requires_all = ["apns_key_id", "apns_team_id"])]
    apns_key_file: Option<std::path::PathBuf>,
    #[arg(long, env = "OPENRUSTBOT_APNS_KEY_ID")]
    apns_key_id: Option<String>,
    #[arg(long, env = "OPENRUSTBOT_APNS_TEAM_ID")]
    apns_team_id: Option<String>,
    /// The phone app's bundle id.
    #[arg(long, env = "OPENRUSTBOT_APNS_TOPIC", default_value = "com.openrustbot.phone")]
    apns_topic: String,
    /// The header in which the proxy in front of the service writes the caller's address, read only from a proxy on
    /// this machine or a private network. Behind Cloudflare it is `cf-connecting-ip`.
    #[arg(long, env = "OPENRUSTBOT_CALLER_HEADER", default_value = "x-forwarded-for")]
    caller_header: axum::http::HeaderName,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let args = Args::parse();
    // Sessions, codes and tickets are stamped and expired by this clock, so a host whose clock reads before 1970 is refused
    // here rather than running with every timestamp at zero.
    anyhow::ensure!(std::time::SystemTime::now() >= std::time::UNIX_EPOCH, "the system clock reads before 1970; set it and start again");
    let mailer: Arc<dyn openrustbot_account::mail::Mailer> = match (&args.smtp_url, args.mail_to_log) {
        (Some(url), _) => Arc::new(openrustbot_account::mail::Smtp::new(url, &args.mail_from)?),
        (None, true) => Arc::new(openrustbot_account::mail::Log),
        (None, false) => anyhow::bail!("Give --smtp-url to send the emails, or --mail-to-log to try the service without."),
    };
    let apns = match &args.apns_key_file {
        Some(path) => Some(openrustbot_account::push::ApnsConfig {
            key_pem: std::fs::read_to_string(path).map_err(|e| anyhow::anyhow!("reading the APNs key: {e}"))?,
            key_id: args.apns_key_id.clone().unwrap_or_default(),
            team_id: args.apns_team_id.clone().unwrap_or_default(),
            topic: args.apns_topic.clone(),
            production: openrustbot_account::push::PRODUCTION.into(),
            sandbox: openrustbot_account::push::SANDBOX.into(),
        }),
        None => None,
    };
    let app = openrustbot_account::open(openrustbot_account::Config {
        data_dir: args.data_dir,
        issuer: args.issuer,
        mailer,
        clock: openrustbot_account::system_clock(),
        apns,
        caller_header: args.caller_header,
    })
    .await?;
    let listener = tokio::net::TcpListener::bind(args.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "listening");
    openrustbot_account::serve(app, listener, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}
