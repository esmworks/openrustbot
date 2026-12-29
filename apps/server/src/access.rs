//! `access-key` and `second-factor`: what lets an owner in, from the machine the server runs on. The running server does
//! the work, so what was open with an old key closes at once and the change is in its access log.

use crate::login::{answer, key, unreachable};
use protocol::{AccessKey, SecondFactor};
use std::path::PathBuf;

#[derive(clap::Args)]
pub(crate) struct At {
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// The running server, as this machine reaches it.
    #[arg(long, default_value = "http://127.0.0.1:7420")]
    server: String,
}

impl At {
    async fn sent(&self, method: reqwest::Method, path: &str) -> anyhow::Result<reqwest::Response> {
        let base = self.server.trim_end_matches('/');
        let request = reqwest::Client::new().request(method, format!("{base}{path}")).bearer_auth(key(&self.data_dir)?);
        request.send().await.map_err(|e| unreachable(base, &e))
    }
}

pub(crate) async fn access_key(at: At, rotate: bool) -> anyhow::Result<()> {
    let key = if rotate {
        let new: AccessKey = answer(at.sent(reqwest::Method::POST, "/api/access-key/change").await?).await?;
        eprintln!("The access key was changed. Apps that were connected with the old one need this one; paired devices go on.");
        new.key
    } else {
        // Read from its file, so it is shown while the server is stopped too.
        let path = at.data_dir.join("access-key");
        std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("{}: {e}; give the server's --data-dir", path.display()))?.trim().to_owned()
    };
    println!("{key}");
    Ok(())
}

pub(crate) async fn second_factor(at: At, off: bool) -> anyhow::Result<()> {
    let now: SecondFactor = answer(at.sent(reqwest::Method::GET, "/api/second-factor").await?).await?;
    if !now.on {
        println!("The server asks its owner for no code of an authenticator app.");
        return Ok(());
    }
    if !off {
        println!("The server asks its owner for a code of an authenticator app; {} recovery codes are left. --off stops it.", now.recovery_left);
        return Ok(());
    }
    let done = at.sent(reqwest::Method::POST, "/api/second-factor/off").await?;
    if !done.status().is_success() {
        let _: serde::de::IgnoredAny = answer(done).await?;
    }
    println!("The server asks for no code any more. Set the authenticator app up again in the app's settings.");
    Ok(())
}
