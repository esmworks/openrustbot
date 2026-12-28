//! What the agents keep of a chat outside the server's data, removed when the person deletes the chat. An agent that runs
//! as the server's user keeps its sessions in its own folders in that user's home, every word of the chat among them, and
//! a deleted chat could still be read there.
//!
//! A chat that was started over had a session before, whose id is kept nowhere: that one stays until the agent clears
//! it itself.

use crate::{App, EngineChoice};
use std::collections::BTreeMap;
use std::path::Path;

/// The sessions chats that are about to go had.
#[derive(Default)]
pub(crate) struct Sessions {
    /// The server's ids of them, which Claude's records go by.
    ours: Vec<String>,
    /// The other agents' own ids, by agent and by the account they were made on (the folder's name; empty for the
    /// server's own sign-in).
    theirs: BTreeMap<(String, String), Vec<String>>,
}

/// The sessions of those of `chats` that are `person`'s, as only those are deleted: to be asked before the chats and
/// their folders go, as the ids lie there.
pub(crate) async fn of_chats(app: &App, person: &str, chats: &[String]) -> anyhow::Result<Sessions> {
    let chats: Vec<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND id IN (SELECT value FROM json_each(?))")
        .bind(person)
        .bind(serde_json::to_string(chats)?)
        .fetch_all(&app.hub.read)
        .await?;
    let ours = sqlx::query_scalar(
        "SELECT session_id FROM chats WHERE id IN (SELECT value FROM json_each(?1))
         UNION SELECT session_id FROM group_chat_bots WHERE chat IN (SELECT value FROM json_each(?1))
         UNION SELECT session FROM routine_runs WHERE session IS NOT NULL AND chat IN (SELECT value FROM json_each(?1))",
    )
    .bind(serde_json::to_string(&chats)?)
    .fetch_all(&app.hub.read)
    .await?;
    let folders: Vec<_> = chats.iter().map(|chat| app.config.data_dir.join("private").join(chat)).collect();
    let theirs = tokio::task::spawn_blocking(move || {
        let mut theirs = BTreeMap::new();
        folders.iter().for_each(|dir| noted(dir, 2, &mut theirs));
        theirs
    })
    .await?;
    Ok(Sessions { ours, theirs })
}

/// Adds the agents' sessions noted in the private folder `dir` (`acp-<agent>-session`: our id, theirs, the account) and
/// in those `depth` down, one a bot of a group chat or a routine's runs have for themselves.
fn noted(dir: &Path, depth: usize, out: &mut BTreeMap<(String, String), Vec<String>>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && depth > 1 {
            noted(&entry.path(), depth - 1, out);
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(agent) = name.strip_prefix("acp-").and_then(|n| n.strip_suffix("-session")).filter(|_| kind.is_file()) else { continue };
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let mut fields = text.split_whitespace().skip(1);
        if let Some(session) = fields.next() {
            out.entry((agent.to_owned(), fields.next().unwrap_or_default().to_owned())).or_default().push(session.to_owned());
        }
    }
}

/// Removes the sessions, once their chats are gone. What cannot be removed is logged: the chats are deleted all the same.
pub(crate) async fn forget(app: &App, sessions: Sessions) {
    let Sessions { ours, theirs } = sessions;
    if let EngineChoice::Claude(config) = &app.config.engine {
        let config = config.clone();
        match tokio::task::spawn_blocking(move || engine::claude::forget::sessions(&config, &ours)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("cannot remove Claude's records of a deleted chat: {e}"),
            Err(e) => tracing::warn!("cannot remove Claude's records of a deleted chat: {e}"),
        }
    }
    let Some(app) = app.runners.app().filter(|_| !theirs.is_empty()) else { return };
    // Each agent is started for it, which takes seconds: the person does not wait, and one runs at a time.
    tokio::spawn(async move {
        static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _held = ONE_AT_A_TIME.lock().await;
        for ((agent, account), sessions) in theirs {
            match ask_agent(&app, &agent, &account, &sessions).await {
                Ok(true) => {}
                Ok(false) => tracing::info!(agent, "the agent cannot delete sessions; it keeps those of a deleted chat"),
                Err(e) => tracing::warn!(agent, "cannot have the agent delete a deleted chat's sessions: {e:#}"),
            }
        }
    });
}

async fn ask_agent(app: &App, agent: &str, account: &str, sessions: &[String]) -> anyhow::Result<bool> {
    let Some(spec) = engine::agents::spec(agent).filter(|s| app.config.agents.installed(s)) else { return Ok(false) };
    let key = if account.is_empty() { protocol::plan::own_account(agent).unwrap_or_default() } else { account };
    let config = crate::account_logins::agents(app, agent, key);
    // An account that is gone took its sessions along; its folder is not made again.
    if config.account.as_ref().is_some_and(|folder| !folder.is_dir()) {
        return Ok(true);
    }
    let data = &app.config.data_dir;
    // Named so that one left by a crash is cleared (`doctor`).
    let place = data.join("private").join(format!("forget-{}", crate::new_id()));
    tokio::fs::create_dir_all(&place).await?;
    let mut stopping = app.stopping.subscribe();
    let done = tokio::select! {
        done = engine::agents::forget::sessions(config, spec, &place, data, sessions) => done,
        () = crate::stopped(&mut stopping) => Err(anyhow::anyhow!("the server is stopping")),
    };
    if let Err(e) = tokio::fs::remove_dir_all(&place).await {
        tracing::warn!("cannot remove the folder an agent deleted sessions from: {e}");
    }
    done
}

/// Removes what Claude keeps on the own folder of a bot that is being deleted, its notes among it; to be called while
/// that folder is still there.
pub(crate) async fn forget_folder(app: &App, workdir: std::path::PathBuf) {
    let EngineChoice::Claude(config) = &app.config.engine else { return };
    let config = config.clone();
    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || engine::claude::forget::folder(&config, &workdir)).await {
        tracing::warn!("cannot remove Claude's records of a deleted bot: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agents_sessions_are_read_from_a_chats_folder_and_its_bots_and_runs() {
        let dir = tempfile::tempdir().unwrap();
        let write = |rel: &str, text: &str| {
            let path = dir.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("acp-opencode-session", "ours ses_1 \n");
        write("run/acp-opencode-session", "ours ses_2 acc-1\n");
        write("bot/acp-gemini-session", "ours g-1 \n");
        write("home/deep/acp-opencode-session", "ours ses_3 \n");
        write("acp-kimi-session", "");
        let mut found = BTreeMap::new();
        noted(dir.path(), 2, &mut found);
        let of = |agent: &str, account: &str| found.get(&(agent.to_owned(), account.to_owned())).cloned().unwrap_or_default();
        assert_eq!((of("opencode", ""), of("opencode", "acc-1"), of("gemini", "")), (vec!["ses_1".to_owned()], vec!["ses_2".to_owned()], vec!["g-1".to_owned()]));
        assert_eq!(found.len(), 3);
    }
}
