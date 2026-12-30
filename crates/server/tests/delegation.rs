//! Whom a bot may give work to, and its work going to another bot when it cannot go on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{CardState, DelegationPage};
use serde_json::{Value, json};
use std::time::Duration;

struct Setting {
    s: Server,
    chat: String,
    owner: String,
    /// The bot the rules are about, and two others of the same person's.
    me: String,
    bora: String,
    cem: String,
    key: String,
    _dir: tempfile::TempDir,
}

impl Setting {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        let chat = s.chat().await;
        let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
        let owner = row.owner.clone();
        let mut made = vec![];
        for name in ["Bora", "Cem"] {
            let new = protocol::CreateBot { name: name.into(), ..Default::default() };
            made.push(s.app.hub.create_bot(&owner, &new, "script").await.unwrap().bot.id);
        }
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: owner.clone() });
        Self { chat, owner, me: row.bot.id, bora: made[0].clone(), cem: made[1].clone(), key, s, _dir: dir }
    }

    async fn put(&self, bot: &str, rule: Value) -> (u16, String) {
        self.s.http("PUT", &format!("/api/bots/{bot}/delegation"), Some(&rule.to_string()), &[]).await
    }

    async fn rule(&self, bot: &str, rule: Value) -> DelegationPage {
        let (status, text) = self.put(bot, rule).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn call(&self, tool: &str, args: Value) -> (bool, String) {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let (status, text) = self.s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {}", self.key))]).await;
        assert_eq!(status, 200, "{text}");
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    }

    /// What `from` wrote to `to` in the chat the two have.
    async fn written(&self, from: &str, to: &str) -> Vec<String> {
        let (from, to) = (self.s.app.hub.bot(from).await.unwrap().unwrap().1, self.s.app.hub.bot(to).await.unwrap().unwrap().1);
        let chat = self.s.app.hub.exchange_chat(&self.owner, &to, &from).await.unwrap().id;
        sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_id = ? ORDER BY created_at, rowid").bind(chat).bind(from.id).fetch_all(&self.s.app.hub.read).await.unwrap()
    }

    /// Sends the person's words and waits until no turn runs anywhere.
    async fn say(&self, nonce: &str, text: &str) {
        self.s.send(&self.chat, nonce, text).await;
        let mut quiet = 0;
        for _ in 0..1000 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            quiet = if self.s.app.runners.any_running() { 0 } else { quiet + 1 };
            if quiet == 20 {
                return;
            }
        }
        panic!("turns went on for too long");
    }
}

#[tokio::test]
async fn a_limited_bot_gives_work_only_where_its_owner_lets_it() {
    let t = Setting::new().await;
    // Without a rule every bot is open, as before.
    let (failed, said) = t.call("bot_send", json!({ "bot": "Cem", "message": "a" })).await;
    assert!(!failed, "{said}");

    t.rule(&t.bora, json!({ "labels": ["  Review ", "review", "Books"] })).await;
    let page = t.rule(&t.me, json!({ "limited": true, "to": [{ "label": "review", "ways": ["ask", "task"] }] })).await;
    assert_eq!(page.known_labels, ["Books", "Review"]);

    let (failed, said) = t.call("bot_ask", json!({ "bot": "Bora", "message": "b" })).await;
    assert!(!failed, "{said}");
    for (tool, bot) in [("bot_send", "Bora"), ("bot_ask", "Cem"), ("bot_send", "Cem")] {
        let (failed, said) = t.call(tool, json!({ "bot": bot, "message": "refused" })).await;
        assert!(failed && said.contains("does not let you") && said.contains("You may give work to: Bora."), "{tool} {bot}: {said}");
    }
    let (failed, said) = t.call("task_create", json!({ "title": "Kasım", "bot": "Cem" })).await;
    assert!(failed && said.contains("does not let you"), "{said}");
    let (failed, said) = t.call("task_create", json!({ "title": "Kasım", "bot": "Bora", "status": "later" })).await;
    assert!(!failed, "{said}");
    assert!(!t.written(&t.me, &t.cem).await.iter().any(|m| m == "refused") && !t.written(&t.me, &t.bora).await.iter().any(|m| m == "refused"));

    // The list says so before the bot tries.
    let (_, list) = t.call("bots_list", json!({})).await;
    let line = |name: &str| list.lines().find(|l| l.contains(&format!("{name} (id"))).unwrap().to_owned();
    assert!(line("Bora").contains("Review, Books") && !line("Bora").contains("may not"), "{list}");
    assert!(line("Cem").contains("you may not give it work"), "{list}");

    // The bot that takes over what it cannot do is told to it as one to hand work to, so it may.
    t.rule(&t.me, json!({ "limited": true, "escalate": { "bot": t.cem } })).await;
    let (failed, said) = t.call("bot_send", json!({ "bot": "Cem", "message": "devir" })).await;
    assert!(!failed, "{said}");
    assert!(t.call("bot_send", json!({ "bot": "Bora", "message": "refused" })).await.0);

    // Bots of nobody's, the bot itself and a line that names nothing are not taken.
    for to in [json!([{ "bot": "nope" }]), json!([{ "bot": t.me }]), json!([{}])] {
        assert_eq!(t.put(&t.me, json!({ "limited": true, "to": to })).await.0, 400);
    }
    assert_eq!(t.put(&t.me, json!({ "escalate": { "bot": t.me } })).await.0, 400);
    assert_eq!(t.put("nope", json!({})).await.0, 404);
}

#[tokio::test]
async fn work_the_person_wants_to_be_asked_about_waits_for_their_yes() {
    let t = Setting::new().await;
    t.rule(&t.me, json!({ "limited": true, "to": [{ "bot": t.cem, "askFirst": true }] })).await;
    let row = t.s.app.hub.chat(&t.chat).await.unwrap().unwrap();
    t.s.app.hub.start_turn(&row, &[]).await.unwrap();
    for (answer, words) in [("no", "first"), ("yes", "second")] {
        let sent = t.call("bot_send", json!({ "bot": "Cem", "message": words }));
        let pressed = async {
            let card = loop {
                if let Some(id) = pending(&t).await {
                    break id;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            let body = json!({ "values": [{ "id": "confirm", "values": [answer] }] });
            let (status, text) = t.s.http("POST", &format!("/api/cards/{card}/answer"), Some(&body.to_string()), &[]).await;
            assert!(status < 300, "{status} {text}");
        };
        let ((failed, said), ()) = tokio::join!(sent, pressed);
        assert_eq!(failed, answer == "no", "{said}");
    }
    assert_eq!(t.written(&t.me, &t.cem).await, ["second"]);
}

async fn pending(t: &Setting) -> Option<String> {
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM cards WHERE chat = ?").bind(&t.chat).fetch_all(&t.s.app.hub.read).await.unwrap();
    for id in ids {
        if t.s.app.hub.card(&id).await.unwrap().is_some_and(|c| c.state == CardState::Pending) {
            return Some(id);
        }
    }
    None
}

#[tokio::test]
async fn a_bot_that_cannot_go_on_hands_its_work_on_once() {
    let t = Setting::new().await;
    // Each hands on to the other, which must not become a circle.
    t.rule(&t.me, json!({ "escalate": { "bot": t.bora, "on": ["failed"] } })).await;
    t.rule(&t.bora, json!({ "escalate": { "bot": t.me, "on": ["failed", "limit"] } })).await;

    t.say("n1", "say it went well").await;
    assert!(t.written(&t.me, &t.bora).await.is_empty());
    t.say("n2", "fail with the invoices").await;
    let got = t.written(&t.me, &t.bora).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("fail with the invoices") && got[0].contains("its turn failed"), "{got:?}");
    assert!(t.written(&t.bora, &t.me).await.is_empty(), "work handed on is not handed on again");
    // Another message is other work.
    t.say("n3", "fail with the stock").await;
    assert_eq!(t.written(&t.me, &t.bora).await.len(), 2);
    // Only for the reasons picked.
    t.rule(&t.me, json!({ "escalate": { "bot": t.bora, "on": ["limit"] } })).await;
    t.say("n4", "fail with the letters").await;
    assert_eq!(t.written(&t.me, &t.bora).await.len(), 2);
}
