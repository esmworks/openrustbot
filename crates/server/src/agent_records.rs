//! What the agents keep of a chat outside the server's data, removed when the person deletes the chat. An agent that runs
//! as the server's user keeps its sessions in its own folders in that user's home, every word of the chat among them, and
//! a deleted chat could still be read there.
//!
//! A chat that was started over had a session before, whose id is kept nowhere: that one stays until the agent clears
//! it itself.

use crate::{App, EngineChoice};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The sessions chats that are about to go had.
#[derive(Default)]
pub(crate) struct Sessions {
    /// The server's ids of them, which Claude's records go by.
    ours: Vec<String>,
    /// The other agents' own ids, by agent and by the account they were made on (the folder's name; empty for the
    /// server's own sign-in).
    theirs: BTreeMap<(String, String), Vec<String>>,
}

impl Sessions {
    pub(crate) fn add(&mut self, more: Sessions) {
        self.ours.extend(more.ours);
        for (of, ids) in more.theirs {
            self.theirs.entry(of).or_default().extend(ids);
        }
    }
}

/// The sessions of those of `chats` that are `person`'s, as only those are deleted: to be asked before the chats and
/// their folders go, as the ids lie there.
pub(crate) async fn of_chats(app: &App, person: &str, chats: &[String]) -> anyhow::Result<Sessions> {
    let chats: Vec<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND id IN (SELECT value FROM json_each(?))")
        .bind(person)
        .bind(serde_json::to_string(chats)?)
        .fetch_all(&app.hub.read)
        .await?;
    let list = serde_json::to_string(&chats)?;
    let ours = sqlx::query_scalar(
        "SELECT session_id FROM chats WHERE id IN (SELECT value FROM json_each(?1))
         UNION SELECT session FROM routine_runs WHERE session IS NOT NULL AND chat IN (SELECT value FROM json_each(?1))",
    )
    .bind(&list)
    .fetch_all(&app.hub.read)
    .await?;
    let seats: Vec<(String, String, String)> =
        sqlx::query_as("SELECT chat, bot, session_id FROM group_chat_bots WHERE chat IN (SELECT value FROM json_each(?))").bind(&list).fetch_all(&app.hub.read).await?;
    let private = app.config.data_dir.join("private");
    // Only the folders the server gives an agent: beside them lies the home of a walled bot, which writes there what
    // it likes.
    let folders = chats.iter().flat_map(|chat| {
        let own = private.join(chat);
        [own.join(crate::routine_session::PRIVATE_SUB), own.join(crate::fallback::PRIVATE_SUB), own]
    });
    let mut sessions = Sessions { ours, theirs: noted(folders.collect()).await? };
    sessions.add(of_seats(app, seats).await?);
    Ok(sessions)
}

/// The sessions `bots` have in the group chats `rooms`: to be asked before they leave them, as their seats hold the ids.
pub(crate) async fn of_leaving(app: &App, rooms: &[String], bots: &[String]) -> anyhow::Result<Sessions> {
    let seats = sqlx::query_as(
        "SELECT chat, bot, session_id FROM group_chat_bots WHERE chat IN (SELECT value FROM json_each(?)) AND bot IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(rooms)?)
    .bind(serde_json::to_string(bots)?)
    .fetch_all(&app.hub.read)
    .await?;
    of_seats(app, seats).await
}

/// The sessions of these seats: the group chat, the bot, the server's id of its session.
async fn of_seats(app: &App, seats: Vec<(String, String, String)>) -> anyhow::Result<Sessions> {
    let private = app.config.data_dir.join("private");
    let folders = seats.iter().map(|(chat, bot, _)| private.join(chat).join(bot)).collect();
    Ok(Sessions { theirs: noted(folders).await?, ours: seats.into_iter().map(|(_, _, session)| session).collect() })
}

/// The sessions the runs of `routine` had, which are kept with the runs alone: to be asked before it goes.
pub(crate) async fn of_routine(app: &App, routine: &str) -> anyhow::Result<Sessions> {
    Ok(of_runs(sqlx::query_scalar("SELECT session FROM routine_runs WHERE session IS NOT NULL AND routine = ?").bind(routine).fetch_all(&app.hub.read).await?))
}

/// The sessions with these ids of the server's, of runs that are no longer kept. What another agent than Claude calls
/// them is noted in the chat's folder, for the last of them only, and goes with the chat.
pub(crate) fn of_runs(ours: Vec<String>) -> Sessions {
    Sessions { ours, ..Default::default() }
}

/// The agents' sessions noted in the private folders `dirs` (`acp-<agent>-session`: our id, theirs, the account).
async fn noted(dirs: Vec<PathBuf>) -> anyhow::Result<BTreeMap<(String, String), Vec<String>>> {
    Ok(tokio::task::spawn_blocking(move || {
        let mut out = BTreeMap::new();
        dirs.iter().for_each(|dir| noted_in(dir, &mut out));
        out
    })
    .await?)
}

fn noted_in(dir: &Path, out: &mut BTreeMap<(String, String), Vec<String>>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(agent) = name.strip_prefix("acp-").and_then(|n| n.strip_suffix("-session")).filter(|_| entry.file_type().is_ok_and(|t| t.is_file())) else { continue };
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
    if let EngineChoice::Claude(config) = &app.config.engine
        && !ours.is_empty()
    {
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
    // The account names a folder, so only one that is there is taken; one that is gone took its sessions along.
    if !account.is_empty() && crate::ai_accounts::find(app, account).await?.is_none_or(|a| a.kind != agent) {
        return Ok(true);
    }
    let key = if account.is_empty() { protocol::plan::own_account(agent).unwrap_or_default() } else { account };
    let config = crate::account_logins::agents(app, agent, key);
    // Its folder is not made again.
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

/// Removes what Claude keeps on `workdir`, its notes among it: a folder of the server's own that is being deleted with
/// its bot or its chat. To be called while the folder is still there.
pub(crate) async fn forget_folder(app: &App, workdir: PathBuf) {
    let EngineChoice::Claude(config) = &app.config.engine else { return };
    let config = config.clone();
    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || engine::claude::forget::folder(&config, &workdir)).await {
        tracing::warn!("cannot remove Claude's records of a deleted folder: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agents_sessions_are_read_from_the_folder_alone() {
        let dir = tempfile::tempdir().unwrap();
        let write = |rel: &str, text: &str| {
            let path = dir.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("acp-opencode-session", "ours ses_1 \n");
        write("routine/acp-opencode-session", "ours ses_2 acc-1\n");
        write("home/acp-opencode-session", "ours ses_3 \n");
        write("acp-kimi-session", "");
        let mut found = BTreeMap::new();
        noted_in(dir.path(), &mut found);
        noted_in(&dir.path().join("routine"), &mut found);
        let of = |account: &str| found.get(&("opencode".to_owned(), account.to_owned())).cloned().unwrap_or_default();
        assert_eq!((of(""), of("acc-1"), found.len()), (vec!["ses_1".to_owned()], vec!["ses_2".to_owned()], 2));
    }
}
