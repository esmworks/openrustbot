//! A bot's own list of where a turn goes when its account cannot answer: walked in order and once, past what cannot
//! run, and never by a turn that did something. The script engine stands in for Claude and says which account it ran
//! on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{AiAccount, ChatMessage, MessageStatus};
use serde_json::{Value, json};

struct Setting {
    s: Server,
    chat: String,
    bot: String,
    _dir: tempfile::TempDir,
}

impl Setting {
    /// A bot on the claude engine, which the script answers for.
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
        let made = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "claude").await.unwrap();
        Self { s, chat: made.chat.id, bot: made.bot.id, _dir: dir }
    }

    async fn account(&self, label: &str) -> String {
        let body = json!({ "label": label, "credential": "token", "secret": format!("tok-{label}") }).to_string();
        let (status, body) = self.s.http("POST", "/api/accounts", Some(&body), &[]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<AiAccount>(&body).unwrap().id
    }

    async fn put(&self, targets: Value) -> (u16, String) {
        self.s.http("PUT", &format!("/api/bots/{}/fallbacks", self.bot), Some(&json!({ "targets": targets }).to_string()), &[]).await
    }

    async fn set(&self, targets: Value) {
        let (status, body) = self.put(targets).await;
        assert_eq!(status, 200, "{body}");
    }

    async fn ask(&self, feed: &mut Feed, nonce: &str, text: &str) -> ChatMessage {
        self.s.send(&self.chat, nonce, text).await;
        let next = async {
            loop {
                let (_, m) = feed.until_bot_message().await;
                if m.chat == self.chat && m.turn.is_some() {
                    return m;
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), next).await.expect("answered")
    }

    async fn notes(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'system' ORDER BY created_at, rowid").bind(&self.chat).fetch_all(&self.s.app.hub.read).await.unwrap()
    }
}

#[tokio::test]
async fn a_limited_turn_goes_down_the_list_past_what_cannot_run_and_leaves_the_bot_as_it_was() {
    let t = Setting::new().await;
    let (a, b) = (t.account("Work").await, t.account("Home").await);
    // Codezal has no key here, the second is limited too, and the third answers.
    t.set(json!([
        { "engine": "codezal", "model": "openai/gpt-5" },
        { "engine": "claude", "model": "opus", "account": a },
        { "engine": "claude", "model": "sonnet", "account": b },
    ])).await;
    let before = t.s.app.hub.chat(&t.chat).await.unwrap().unwrap();
    let mut feed = t.s.connect(None).await;
    let answered = t.ask(&mut feed, "n1", &format!("which account limit-on:default limit-on:{a}")).await;
    assert_eq!(answered.status, MessageStatus::Done, "{answered:?}");
    assert_eq!(text_of(&answered), format!("account: {b}, credential: token"), "one answer, without the failed ones' beginnings");
    let notes = t.notes().await;
    assert!(notes.iter().any(|n| n.contains("openai/gpt-5 was skipped") && n.contains("OpenAI")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("Claude sonnet (Home)") && n.contains("limit")), "{notes:?}");
    // The one that failed rests like any account; the chat keeps its engine, account and session.
    assert!(t.s.app.runners.resting.is_resting(&a, server::now_ms()));
    let after = t.s.app.hub.chat(&t.chat).await.unwrap().unwrap();
    assert_eq!((after.engine, after.session_id, after.bot.account, after.bot.model), (before.engine, before.session_id, None, before.bot.model));
    t.s.shutdown().await;
}

#[tokio::test]
async fn the_list_is_walked_once_and_the_failure_says_what_was_tried_last() {
    let t = Setting::new().await;
    let a = t.account("Work").await;
    // The bot's own account again, and the same target reached two ways, are not run a second time.
    t.set(json!([{ "engine": "claude" }, { "engine": "claude", "account": a }, { "engine": "claude", "account": "default" }])).await;
    let mut feed = t.s.connect(None).await;
    let failed = t.ask(&mut feed, "n1", &format!("limit-on:default limit-on:{a}")).await;
    assert_eq!(failed.status, MessageStatus::Failed, "{failed:?}");
    let error = failed.error.unwrap();
    assert!(error.contains("Claude (Work) was tried and failed too"), "{error}");
    assert_eq!(error.matches("tried and failed").count(), 1, "{error}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_turn_that_did_something_is_never_run_again_on_another_model() {
    let t = Setting::new().await;
    let a = t.account("Work").await;
    t.set(json!([{ "engine": "claude", "account": a }])).await;
    let mut feed = t.s.connect(None).await;
    let failed = t.ask(&mut feed, "n1", "which account tool limit-on:default").await;
    assert_eq!(failed.status, MessageStatus::Failed, "{failed:?}");
    assert!(!text_of(&failed).contains(&a), "{failed:?}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_message_does_not_wait_for_a_limit_to_lift_while_a_target_can_answer() {
    let t = Setting::new().await;
    let a = t.account("Work").await;
    t.set(json!([{ "engine": "claude", "account": a }])).await;
    t.s.app.runners.resting.rest("default", server::now_ms() + 3_600_000);
    let mut feed = t.s.connect(None).await;
    let answered = t.ask(&mut feed, "n1", "which account limit-on:default").await;
    assert_eq!(text_of(&answered), format!("account: {a}, credential: token"));
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_target_whose_account_was_removed_is_skipped_and_said() {
    let t = Setting::new().await;
    let (a, b) = (t.account("Work").await, t.account("Home").await);
    t.set(json!([{ "engine": "claude", "account": a }, { "engine": "claude", "account": b }])).await;
    let (status, body) = t.s.http("DELETE", &format!("/api/accounts/{a}"), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    let mut feed = t.s.connect(None).await;
    let answered = t.ask(&mut feed, "n1", "which account limit-on:default").await;
    assert_eq!(text_of(&answered), format!("account: {b}, credential: token"));
    let notes = t.notes().await;
    assert!(notes.iter().any(|n| n.contains("was skipped: the account was removed")), "{notes:?}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_list_holds_only_what_the_server_could_run() {
    let t = Setting::new().await;
    let a = t.account("Work").await;
    for bad in [
        json!([{ "engine": "nothing" }]),
        json!([{ "engine": "codezal" }]),
        json!([{ "engine": "codezal", "model": "gpt-5" }]),
        json!([{ "engine": "claude", "model": "openai/gpt-5" }]),
        json!([{ "engine": "codex", "account": a }]),
        json!([{ "engine": "claude", "account": "gone" }]),
        Value::Array((0..7).map(|n| json!({ "engine": "claude", "model": format!("m{n}") })).collect()),
    ] {
        let (status, body) = t.put(bad.clone()).await;
        assert_eq!(status, 400, "{bad}: {body}");
    }
    t.set(json!([{ "engine": " claude ", "model": " opus ", "account": "" }, { "engine": "claude", "model": "opus" }])).await;
    let (_, kept) = t.s.http("GET", &format!("/api/bots/{}/fallbacks", t.bot), None, &[]).await;
    assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), json!({ "targets": [{ "engine": "claude", "model": "opus" }] }));
    t.set(json!([])).await;
    let (status, _) = t.s.http("GET", "/api/bots/none/fallbacks", None, &[]).await;
    assert_eq!(status, 404);
    t.s.shutdown().await;
}
