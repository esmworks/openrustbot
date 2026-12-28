//! What the added AI accounts need put right as the server starts, before it answers anyone: bots that still name
//! accounts of a service they were moved away from, and the folders of accounts that are gone.

use crate::App;
use crate::account_logins::{folder, remove};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

pub async fn at_start(app: &Arc<App>) {
    if let Err(e) = leave_other_services(app).await {
        tracing::error!("cannot take other services' accounts from the bots that name them: {e:#}");
    }
    match left_folders(app).await {
        Ok(left) if left.is_empty() => {}
        Ok(left) => {
            let app = app.clone();
            // Ending a sign-in starts its CLI, which the server's start does not wait for.
            tokio::spawn(async move {
                for (engine, id) in left {
                    tracing::info!(account = id, engine, "removing the sign-in of an account that is gone");
                    remove(&app, engine, &id).await;
                }
            });
        }
        Err(e) => tracing::error!("cannot look for the sign-ins of accounts that are gone: {e:#}"),
    }
}

/// Takes from every bot the accounts of another service than its own. A bot moved from Claude to another engine used to
/// keep the accounts it had, which only Claude read; now each engine reads them, and would take them for its own. The
/// apps hear of each bot changed as of any other change.
async fn leave_other_services(app: &App) -> anyhow::Result<()> {
    // Bots the script engine answers for are Claude's.
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "WITH named AS (SELECT b.id AS bot, a.id AS account FROM bots b JOIN ai_accounts a
                          ON a.kind <> CASE COALESCE(b.engine, 'claude') WHEN 'script' THEN 'claude' ELSE COALESCE(b.engine, 'claude') END
                         WHERE b.account = a.id OR EXISTS (SELECT 1 FROM json_each(b.backup_accounts) WHERE value = a.id))
         SELECT b.id, (SELECT account FROM named WHERE bot = b.id AND account = b.account),
                (SELECT json_group_array(value) FROM json_each(b.backup_accounts) WHERE value NOT IN (SELECT account FROM named WHERE bot = b.id))
           FROM bots b WHERE b.id IN (SELECT bot FROM named)",
    )
    .fetch_all(&app.hub.read)
    .await?;
    for (bot, own, backups) in rows {
        let change = protocol::UpdateBot { account: own.map(|_| String::new()), backup_accounts: Some(serde_json::from_str(&backups)?), ..Default::default() };
        app.hub.update_bot(&bot, &change).await?;
        tracing::info!(bot, "the bot no longer names accounts of another service");
    }
    Ok(())
}

/// The folders under `accounts` that belong to no account, by the engine each was signed in for: what is left when an
/// account's removal was cut off. Read before the server answers, as a new account has its folder before its row.
async fn left_folders(app: &App) -> anyhow::Result<Vec<(&'static str, String)>> {
    let entries = match std::fs::read_dir(folder(app, "")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        entries => entries?,
    };
    // A list that cannot be read is an error, never an empty one: every account's folder would go.
    let known: HashSet<String> = crate::ai_accounts::list(app).await?.into_iter().map(|a| a.id).collect();
    let mut left = vec![];
    for entry in entries {
        let entry = entry?;
        let Ok(id) = entry.file_name().into_string() else { continue };
        if entry.file_type()?.is_dir() && uuid::Uuid::try_parse(&id).is_ok() && !known.contains(&id) {
            left.push((signed_in_for(&entry.path()), id));
        }
    }
    Ok(left)
}

/// The engine whose sign-in `dir` holds, by the file its CLI keeps it in. Antigravity's is a file that goes with the
/// folder, as does a folder with no sign-in.
fn signed_in_for(dir: &Path) -> &'static str {
    if dir.join("opencode.db").is_file() {
        "opencode"
    } else if dir.join("auth.json").is_file() {
        "codex"
    } else {
        "antigravity"
    }
}
