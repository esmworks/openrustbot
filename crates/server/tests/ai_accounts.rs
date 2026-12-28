//! More AI accounts for a Claude bot: kept sealed and never sent back, managed by the owner and the admins, and used
//! when a turn hits a limit: the turn that did nothing yet runs again on the next account, the account rests, and a
//! turn that did something is never run again. The script engine stands in for Claude and says which account it ran on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{AiAccount, MessageStatus};
use serde_json::json;
use sqlx::Row;

async fn add(s: &Server, label: &str, credential: &str, secret: &str) -> AiAccount {
    let body = json!({ "label": label, "credential": credential, "secret": secret }).to_string();
    let (status, body) = s.http("POST", "/api/accounts", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// An account added with an API key, as servers took them before keys were refused: added as a token, then turned
/// into a key in the database, since the API no longer adds one.
async fn add_key(s: &Server, label: &str, secret: &str) -> AiAccount {
    let made = add(s, label, "token", secret).await;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE ai_accounts SET credential = 'api_key' WHERE id = ?").bind(&made.id).execute(&mut conn).await.unwrap();
    AiAccount { credential: "api_key".into(), ..made }
}

/// A bot on the claude engine (the server runs the script in its place) and its chat.
async fn claude_bot(s: &Server) -> (String, String) {
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
    let made = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "claude").await.unwrap();
    (made.chat.id, made.bot.id)
}

async fn set_bot(s: &Server, bot: &str, change: serde_json::Value) -> (u16, String) {
    s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &[]).await
}

/// The next saved bot message of `chat`.
async fn answer(feed: &mut Feed, chat: &str) -> protocol::ChatMessage {
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == chat && m.turn.is_some() {
            return m;
        }
    }
}

async fn notes(s: &Server, chat: &str) -> Vec<String> {
    sqlx::query("SELECT text FROM messages WHERE chat = ? AND author_kind = 'system' ORDER BY created_at")
        .bind(chat)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect()
}

#[tokio::test]
async fn accounts_are_sealed_never_sent_back_and_only_for_the_owner_and_admins() {
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let secret = "sk-ant-oat01-very-secret";
    let made = add(&s, "Work", "token", secret).await;
    assert_eq!((made.kind.as_str(), made.credential.as_str()), ("claude", "token"));

    let (status, listed) = s.http("GET", "/api/accounts", None, &[]).await;
    assert_eq!(status, 200, "{listed}");
    assert!(!listed.contains(secret) && !listed.contains("secret"), "{listed}");
    let list: Vec<AiAccount> = serde_json::from_str(&listed).unwrap();
    assert_eq!(list.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["default", made.id.as_str()], "the default sign-in comes first");
    let sealed: Vec<u8> = sqlx::query("SELECT sealed FROM ai_accounts").fetch_one(&s.app.hub.read).await.unwrap().get(0);
    assert!(!sealed.windows(secret.len()).any(|w| w == secret.as_bytes()), "sealed in the database");

    for (body, want) in [
        (json!({ "label": "", "credential": "token", "secret": "x" }), 400),
        (json!({ "label": "A", "credential": "password", "secret": "x" }), 400),
        // A model paid by API key runs on a provider's key, not as a Claude account.
        (json!({ "label": "A", "credential": "api_key", "secret": "sk-ant-api03-x" }), 400),
        (json!({ "label": "A", "credential": "token", "secret": "two words" }), 400),
        (json!({ "label": "A", "credential": "token", "secret": "" }), 400),
        (json!({ "label": "A", "kind": "codex", "credential": "token", "secret": "x" }), 400),
    ] {
        assert_eq!(s.http("POST", "/api/accounts", Some(&body.to_string()), &[]).await.0, want, "{body}");
    }
    let (status, body) = s.http("PATCH", &format!("/api/accounts/{}", made.id), Some(r#"{"label":"Office"}"#), &[]).await;
    assert!(status == 200 && body.contains("Office") && !body.contains(secret), "{body}");
    assert_eq!(s.http("PATCH", "/api/accounts/nope", Some(r#"{"label":"x"}"#), &[]).await.0, 404);

    // Someone who is neither the owner nor an admin reaches none of it.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let ada = [("Authorization", "Bearer d-ada.ada-secret")];
    let new = json!({ "label": "Mine", "credential": "token", "secret": "x" }).to_string();
    let path = format!("/api/accounts/{}", made.id);
    // Listing is open, for the picker on a bot's page; it carries no secret.
    let (status, listed) = s.http("GET", "/api/accounts", None, &ada).await;
    assert!(status == 200 && !listed.contains("sealed"), "{listed}");
    assert_eq!(s.http("POST", "/api/accounts", Some(&new), &ada).await.0, 403);
    assert_eq!(s.http("PATCH", &path, Some(r#"{"label":"x"}"#), &ada).await.0, 403);
    assert_eq!(s.http("DELETE", &path, None, &ada).await.0, 403);
    s.shutdown().await;
}

#[tokio::test]
async fn a_bots_accounts_are_checked_and_leave_it_when_the_account_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, bot) = claude_bot(&s).await;
    let (a, b) = (add(&s, "A", "token", "ta").await, add_key(&s, "B", "kb").await);

    let (status, body) = set_bot(&s, &bot, json!({ "account": a.id, "backupAccounts": [b.id, "default"] })).await;
    assert_eq!(status, 200, "{body}");
    let now: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((now.account.as_deref(), now.backup_accounts.clone()), (Some(a.id.as_str()), vec![b.id.clone(), "default".to_owned()]));

    for (change, why) in [
        (json!({ "backupAccounts": ["nope"] }), "an account that is not there"),
        (json!({ "backupAccounts": [a.id] }), "the bot's own account as a backup"),
        (json!({ "backupAccounts": [b.id, b.id] }), "an account twice"),
        (json!({ "backupAccounts": ["default", "default"] }), "the default twice"),
        (json!({ "account": "nope" }), "an account that is not there"),
        (json!({ "backupAccounts": ["1", "2", "3", "4", "5", "6"] }), "six backups"),
        (json!({ "backupAtLeft": 51 }), "more than half of the plan left unused"),
    ] {
        let (status, body) = set_bot(&s, &bot, change).await;
        assert_eq!(status, 400, "{why}: {body}");
    }
    // How much of the plan is left when it moves is kept with them, and 0 takes it away again.
    for (left, kept) in [(10, Some(10)), (0, None)] {
        let (status, body) = set_bot(&s, &bot, json!({ "backupAtLeft": left })).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().backup_at_left, kept);
    }
    // Moving to an account that was a backup takes it out of the backups.
    let (status, body) = set_bot(&s, &bot, json!({ "account": b.id })).await;
    assert_eq!(status, 200, "{body}");
    let now: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((now.account.as_deref(), now.backup_accounts), (Some(b.id.as_str()), vec!["default".to_owned()]));
    // Back to the default sign-in.
    let (_, body) = set_bot(&s, &bot, json!({ "account": "default", "backupAccounts": [a.id, b.id] })).await;
    let now: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((now.account, now.backup_accounts.len()), (None, 2));

    // A bot that moves to another service leaves this one's accounts, and takes none of them there, nor when it left them.
    assert_eq!(set_bot(&s, &bot, json!({ "backupAtLeft": 10 })).await.0, 200);
    let (status, body) = set_bot(&s, &bot, json!({ "engine": "codex", "model": "gpt-5" })).await;
    assert_eq!(status, 200, "{body}");
    let now: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((now.account, now.backup_accounts.len(), now.backup_at_left), (None, 0, None));
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [a.id] })).await.0, 400);
    let (status, body) = set_bot(&s, &bot, json!({ "engine": "claude", "model": "", "backupAccounts": [a.id, b.id] })).await;
    assert_eq!(status, 200, "{body}");

    // Deleting an account takes it from every bot that named it.
    assert_eq!(s.http("DELETE", &format!("/api/accounts/{}", a.id), None, &[]).await.0, 204);
    assert_eq!(s.http("DELETE", &format!("/api/accounts/{}", a.id), None, &[]).await.0, 404);
    let kept = s.app.hub.bot(&bot).await.unwrap().unwrap().1;
    assert_eq!(kept.backup_accounts, vec![b.id.clone()]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_limited_turn_that_did_nothing_runs_again_on_the_backup_and_the_resting_account_is_skipped_next() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = claude_bot(&s).await;
    let backup = add(&s, "Backup A", "token", "tok-a").await;
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [backup.id] })).await.0, 200);
    let mut feed = s.connect(None).await;

    // On the server's own sign-in the first turn is limited; the same prompt runs on the backup, and the chat holds the
    // one answer, not the beginning of the limited one as well.
    s.send(&chat, "n1", "which account limit-on:default").await;
    let first = answer(&mut feed, &chat).await;
    assert_eq!(first.status, MessageStatus::Done, "{first:?}");
    assert_eq!(text_of(&first), format!("account: {}, credential: token", backup.id));
    let said = notes(&s, &chat).await;
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("\"Backup A\"") && said[0].contains("limit"), "{said:?}");

    // The default account rests, so the next turn starts on the backup without meeting the limit again.
    assert!(s.app.runners.resting.is_resting("default", server::now_ms()));
    s.send(&chat, "n2", "which account").await;
    let second = answer(&mut feed, &chat).await;
    assert_eq!(text_of(&second), format!("account: {}, credential: token", backup.id));
    assert_eq!(notes(&s, &chat).await.len(), 1, "nothing to tell: the turn started where it could");

    // An account added with an API key before keys were refused still runs, told apart from a token by the script.
    let key = add_key(&s, "Keyed", "key-b").await;
    assert_eq!(set_bot(&s, &bot, json!({ "account": key.id, "backupAccounts": [] })).await.0, 200);
    s.send(&chat, "n3", "which account").await;
    let third = answer(&mut feed, &chat).await;
    assert_eq!(text_of(&third), format!("account: {}, credential: api_key", key.id));
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_run_in_the_main_chat_that_meets_a_limit_runs_again_on_the_backup_in_its_own_session() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = claude_bot(&s).await;
    let backup = add(&s, "Backup A", "token", "tok-a").await;
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [backup.id] })).await.0, 200);
    let body = json!({ "name": "Sabah", "prompt": "which account limit-on:default", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC" });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", routine.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: protocol::RoutineRun = serde_json::from_str(&body).unwrap();
    let mut ended = None;
    for _ in 0..1000 {
        let (_, body) = s.http("GET", &format!("/api/routines/{}/runs", routine.id), None, &[]).await;
        let runs = serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs;
        if let Some(r) = runs.into_iter().find(|r| r.id == run.id && r.status != protocol::RunStatus::Running) {
            ended = Some(r);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let ended = ended.expect("the run did not end");
    assert_eq!(ended.status, protocol::RunStatus::Done, "{ended:?}");
    assert_eq!(ended.chat.as_deref(), Some(chat.as_str()), "it writes in the main chat");
    let answer: String = sqlx::query_scalar("SELECT text FROM messages WHERE id = ?").bind(ended.message.unwrap()).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(answer, format!("account: {}, credential: token", backup.id));
    s.shutdown().await;
}

#[tokio::test]
async fn a_limited_turn_that_acted_carries_on_on_the_next_account_and_is_never_run_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = claude_bot(&s).await;
    let backup = add(&s, "Backup A", "token", "tok-a").await;
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [backup.id] })).await.0, 200);
    let mut feed = s.connect(None).await;

    // The turn called a tool before the limit: it is not run again, which could do that twice, but told on the next
    // account to carry on, with what it wrote kept.
    s.send(&chat, "n1", "which account tool limit-on:default").await;
    let carried = answer(&mut feed, &chat).await;
    assert_eq!(carried.status, MessageStatus::Done, "{carried:?}");
    let text = text_of(&carried);
    assert!(text.contains("account: default") && text.contains("Carry on from where you stopped"), "{text}");
    let notes = notes(&s, &chat).await;
    assert!(notes.iter().any(|n| n.contains("in the middle of its work") && n.contains("Backup A")), "{notes:?}");
    // The limit still counts against the account.
    assert!(s.app.runners.resting.is_resting("default", server::now_ms()));

    // With no account left the turn fails as it stopped.
    s.send(&chat, "n2", &format!("tool limit-on:default limit-on:{}", backup.id)).await;
    let failed = answer(&mut feed, &chat).await;
    assert_eq!(failed.status, MessageStatus::Failed, "{failed:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_run_again_on_the_backup_counts_what_it_spent_before_against_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = claude_bot(&s).await;
    let backup = add(&s, "Backup A", "token", "tok-a").await;
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [backup.id] })).await.0, 200);
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/limits"), Some(&json!({ "turnLimitUsd": 0.5 }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let mut feed = s.connect(None).await;

    // Each run spends $0.40, within the limit alone; the run on the backup carries on the turn's count, not a new one.
    s.send(&chat, "n1", "which account spending 0.4 limit-on:default").await;
    let m = answer(&mut feed, &chat).await;
    assert_eq!(m.status, MessageStatus::Failed, "{m:?}");
    assert!(m.error.as_deref().unwrap_or_default().contains("reached its limit of $0.50 a turn ($0.80 spent)"), "{m:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_failure_that_echoes_an_added_accounts_secret_is_shown_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, _) = claude_bot(&s).await;
    // Not on the bot's list and not the one the turn ran on: a turn may have moved to a backup, so every one is hidden.
    add(&s, "Backup", "token", "plain-looking-secret-7319").await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "fail-saying:401 refused plain-looking-secret-7319 here").await;
    let failed = answer(&mut feed, &chat).await;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("401 refused *** here"));
    s.shutdown().await;
}

#[tokio::test]
async fn without_accounts_or_a_fallback_a_failure_is_shown_once_and_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, _) = claude_bot(&s).await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "which account limit-on:default").await;
    let failed = answer(&mut feed, &chat).await;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("You've hit your limit · resets 3pm"));
    assert!(text_of(&failed).contains("account: default, credential: sign-in"), "what it wrote stays, as before");
    assert!(notes(&s, &chat).await.is_empty());
    assert!(tokio::time::timeout(std::time::Duration::from_millis(600), feed.until_bot_message()).await.is_err());
    // The one account there is is tried again at once; nothing was given to the CLI beyond the sign-in.
    s.send(&chat, "n2", "which account").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "account: default, credential: sign-in");
    s.shutdown().await;
}

#[tokio::test]
async fn the_fallback_model_runs_once_beside_the_chat_and_leaves_its_engine_and_session_alone() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, _) = claude_bot(&s).await;
    let mut feed = s.connect(None).await;
    let before = s.app.hub.chat(&chat).await.unwrap().unwrap();

    let (status, body) = s.http("PATCH", "/api/settings", Some(r#"{"fallbackModel":"gpt-5"}"#), &[]).await;
    assert_eq!(status, 400, "a fallback names its provider: {body}");
    let (status, body) = s.http("PATCH", "/api/settings", Some(r#"{"fallbackModel":"openai/gpt-5"}"#), &[]).await;
    assert!(status == 200 && body.contains(r#""fallbackModel":"openai/gpt-5""#), "{body}");

    // The bot's owner has no key for the provider: no fallback, and the failure says why.
    s.send(&chat, "n1", "limit-on:default").await;
    let failed = answer(&mut feed, &chat).await;
    let error = failed.error.unwrap();
    assert!(error.contains("hit your limit") && error.contains("The fallback model openai/gpt-5 could not be used") && error.contains("OpenAI"), "{error}");

    // With a key the fallback is tried once; codezal is not installed here, so it fails too, and both reasons show.
    let (status, body) = s.http("PUT", "/api/providers/openai", Some(r#"{"key":"sk-test"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    s.send(&chat, "n2", "limit-on:default").await;
    let failed = answer(&mut feed, &chat).await;
    let error = failed.error.unwrap();
    assert!(error.contains("hit your limit") && error.contains("openai/gpt-5 was tried and failed too"), "{error}");
    assert_eq!(error.matches("openai/gpt-5").count(), 1, "tried once, not again: {error}");

    // The chat is as it was, and the next turn goes back to the bot's own engine.
    let after = s.app.hub.chat(&chat).await.unwrap().unwrap();
    assert_eq!((after.engine.as_str(), after.session_id.as_str()), (before.engine.as_str(), before.session_id.as_str()));
    s.send(&chat, "n3", "which account").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "account: default, credential: sign-in");
    s.shutdown().await;
}

#[tokio::test]
async fn while_every_account_rests_a_message_waits_and_is_answered_after() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = claude_bot(&s).await;
    let backup = add(&s, "Backup A", "token", "tok-a").await;
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [backup.id] })).await.0, 200);
    let now = server::now_ms();
    s.app.runners.resting.rest("default", now + 1500);
    s.app.runners.resting.rest(&backup.id, now + 3000);
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "which account").await;
    let answered = answer(&mut feed, &chat).await;
    assert_eq!(answered.status, MessageStatus::Done, "{answered:?}");
    // It ran once the first account could answer again, on that account, and the chat was told it waited.
    assert!(server::now_ms() >= now + 1500);
    assert!(text_of(&answered).contains("account: default"), "{answered:?}");
    let notes = notes(&s, &chat).await;
    assert!(notes.iter().any(|n| n.contains("Every AI account") && n.contains("about 1 minutes")), "{notes:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_backup_added_while_a_message_waits_answers_it_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = claude_bot(&s).await;
    s.app.runners.resting.rest("default", server::now_ms() + 3_600_000);
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "which account").await;
    // It waits for the hour the only account rests.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !notes(&s, &chat).await.iter().any(|n| n.contains("Every AI account")) {
        assert!(std::time::Instant::now() < deadline, "the chat is told it waits");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    // A backup is added: the message does not wait out the hour.
    let backup = add(&s, "Backup A", "token", "tok-a").await;
    assert_eq!(set_bot(&s, &bot, json!({ "backupAccounts": [backup.id] })).await.0, 200);
    let answered = tokio::time::timeout(std::time::Duration::from_secs(10), answer(&mut feed, &chat)).await.expect("answered without waiting the hour");
    assert_eq!(answered.status, MessageStatus::Done, "{answered:?}");
    assert!(text_of(&answered).contains(&format!("account: {}", backup.id)), "{answered:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_removed_or_replaced_secret_stays_hidden_for_the_agents_that_may_still_hold_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (old, new) = ("sk-ant-oat01-replaced-secret", "sk-ant-oat01-removed-secret");
    let made = add(&s, "Work", "token", old).await;
    let path = format!("/api/accounts/{}", made.id);
    let (status, body) = s.http("PATCH", &path, Some(&json!({ "secret": new }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(server::ai_accounts::retired().iter().any(|r| r == old), "the replaced secret");
    assert_eq!(s.http("DELETE", &path, None, &[]).await.0, 204);
    assert!(server::ai_accounts::retired().iter().any(|r| r == new), "the removed secret");
    s.shutdown().await;
}
