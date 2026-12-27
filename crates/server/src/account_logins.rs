//! Where the added accounts of ChatGPT, Google and OpenCode keep their sign-ins: each in a folder of its own in the
//! server's data (`accounts/<id>`), which its CLI is started with. The server's own sign-in stays where the CLI keeps it.
//!
//! What a chat runs on is named by a key: the server's own sign-in by the name `protocol::plan::own_account` gives it for
//! the engine, an added account by its id. So one service's limit is never taken for another's.

use crate::App;
use protocol::plan::own_account;
use std::path::{Path, PathBuf};

/// The engines whose added accounts are signed in on the server. Claude's have a token, which a CLI is given for one
/// process.
pub const SIGNED_IN: [&str; 3] = ["codex", "antigravity", "opencode"];

/// The credential of an account that is signed in rather than given a secret.
pub const SIGN_IN: &str = "sign_in";

/// The folder of the added account `id`.
pub fn folder(app: &App, id: &str) -> PathBuf {
    let data = std::path::absolute(&app.config.data_dir).unwrap_or_else(|_| app.config.data_dir.clone());
    data.join("accounts").join(id)
}

/// The folder of the account `key` stands for; none for the server's own sign-in.
fn folder_of(app: &App, engine: &str, key: &str) -> Option<PathBuf> {
    (own_account(engine) != Some(key)).then(|| folder(app, key))
}

/// Makes the folder of an account, open to the server's user alone.
pub fn make_folder(app: &App, id: &str) -> std::io::Result<PathBuf> {
    let dir = folder(app, id);
    std::fs::create_dir_all(&dir)?;
    for own in [dir.parent().unwrap_or(&dir), &dir] {
        engine::platform::set_mode(own, 0o700)?;
    }
    Ok(dir)
}

/// Codex on the account `key` stands for.
pub fn codex(app: &App, key: &str) -> engine::codex::CodexConfig {
    match folder_of(app, "codex", key) {
        Some(folder) => engine::codex::CodexConfig { login_home: Some(folder), ..app.config.codex.clone() },
        None => app.config.codex.clone(),
    }
}

/// The other agents on the account `key` stands for, for a bot on `engine`.
pub fn agents(app: &App, engine: &str, key: &str) -> engine::agents::AgentsConfig {
    app.config.agents.on_account(folder_of(app, engine, key).filter(|_| SIGNED_IN.contains(&engine)))
}

/// The home Antigravity keeps the sign-in of the account `key` stands for in.
pub fn google_home(app: &App, key: &str) -> Option<PathBuf> {
    folder_of(app, "antigravity", key).or_else(engine::platform::home)
}

/// Ends the sign-in of an added account that is gone and removes its folder.
pub async fn remove(app: &App, engine: &str, id: &str) {
    let dir = folder(app, id);
    if let Err(e) = sign_out(app, engine, id, &dir).await {
        tracing::warn!(account = id, "a removed account's sign-in could not be ended at its service: {e:#}");
    }
    match tokio::fs::remove_dir_all(&dir).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::error!(account = id, "cannot remove an account's sign-in: {e}"),
        _ => {}
    }
}

async fn sign_out(app: &App, engine: &str, id: &str, dir: &Path) -> anyhow::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    match engine {
        "codex" => {
            let config = codex(app, id);
            engine::sign_in::codex_sign_out(&config.bin, &config.login_home()).await
        }
        "opencode" => engine::sign_in::opencode_sign_out(&agents(app, engine, id), &app.config.data_dir).await,
        // Its sign-in is a file, which goes with the folder.
        _ => Ok(()),
    }
}

/// The added account of `engine` a bot runs on when none was picked and the server's own sign-in is not there: the first
/// one signed in. `None` while the server's own sign-in answers, or when no account does.
pub async fn standing_in(app: &App, engine: &str) -> anyhow::Result<Option<String>> {
    let added = crate::ai_accounts::list(app).await?.into_iter().filter(|a| a.kind == engine && a.credential == SIGN_IN);
    let added: Vec<_> = added.collect();
    if added.is_empty() || crate::subscriptions::is_signed_in(app, engine, None).await {
        return Ok(None);
    }
    for a in added {
        if crate::subscriptions::is_signed_in(app, engine, Some(&a)).await {
            return Ok(Some(a.id));
        }
    }
    Ok(None)
}
