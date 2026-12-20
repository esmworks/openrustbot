//! Asking a bot from a script: a key the person makes stands for them on the ask route alone, the answer comes back
//! once the bot's turn has ended, and the words are in the person's main chat with the bot.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{AskKey, Asked, MadeAskKey, MessageStatus};
use serde_json::json;

#[tokio::test]
async fn a_script_asks_a_bot_with_its_key_and_gets_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    let (status, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "  " }).to_string()), &[]).await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Nightly report" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let (_, body) = s.http("GET", "/api/ask-keys", None, &[]).await;
    let keys: Vec<AskKey> = serde_json::from_str(&body).unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "Nightly report");
    assert!(!body.contains(&made.secret), "the secret is shown only once");

    let auth = format!("Bearer {}", made.secret);
    let ask = |text: &str, wait: u32| json!({ "text": text, "wait": wait }).to_string();
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask("say \"Rapor hazır\"", 30)), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{body}");
    let asked: Asked = serde_json::from_str(&body).unwrap();
    assert!(asked.done, "{asked:?}");
    assert_eq!(asked.status, Some(MessageStatus::Done));
    assert_eq!(asked.answer.as_deref(), Some("Rapor hazır"));
    assert_eq!(asked.chat, chat, "the words go to the person's main chat with the bot");

    // A short wait gives where the answer will be instead.
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask("slowest say \"sonra\"", 1)), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{body}");
    let asked: Asked = serde_json::from_str(&body).unwrap();
    assert!(!asked.done && asked.answer.is_none(), "{asked:?}");

    // The key opens the ask route alone.
    let (status, _) = s.http("GET", "/api/state", None, &[("Authorization", &auth)]).await;
    assert_eq!(status, 401);
    let (status, _) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask("hi", 5)), &[("Authorization", "Bearer akx.wrong")]).await;
    assert_eq!(status, 401);
    let (status, _) = s.http("POST", "/api/ask/nobot", Some(&ask("hi", 5)), &[("Authorization", &auth)]).await;
    assert_eq!(status, 404);

    let (status, _) = s.http("DELETE", &format!("/api/ask-keys/{}", made.key.id), None, &[]).await;
    assert_eq!(status, 204);
    let (status, _) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask("hi", 5)), &[("Authorization", &auth)]).await;
    assert_eq!(status, 401, "a deleted key is shut out at once");
    s.shutdown().await;
}

/// A Claude CLI that answers a turn whose words hold `slow-one` after a while, any other at once, and words sent into
/// a running turn (`"priority":"now"`) in that turn.
const SLOW_CLAUDE: &str = r#"#!/bin/sh
say() { echo "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"$1\"}]}}"; echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"$1\",\"num_turns\":1}"; }
while IFS= read -r line; do
  case "$line" in
    *'"priority":"now"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"started\"}"
      say "steered in" ;;
    *slow-one*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      sleep 2
      say "slow answer" ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      say "asked answer" ;;
  esac
done
"#;

#[tokio::test]
async fn a_question_asked_while_the_person_s_turn_runs_gets_its_own_turn_and_answer() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, SLOW_CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Report" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();

    s.send(&chat, "n1", "slow-one").await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.app.hub.running_turn(&chat).await.is_none() {
        assert!(std::time::Instant::now() < deadline, "the person's turn starts");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Steered into the person's turn, the question would have no turn of its own to wait for.
    let auth = format!("Bearer {}", made.secret);
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&json!({ "text": "a question", "wait": 15 }).to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{body}");
    let asked: Asked = serde_json::from_str(&body).unwrap();
    assert!(asked.done, "{asked:?}");
    assert_eq!(asked.answer.as_deref(), Some("asked answer"));
    s.shutdown().await;
}


#[tokio::test]
async fn a_coding_agent_lists_and_asks_the_bots_over_mcp_with_an_ask_key() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Claude Code" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let auth = format!("Bearer {}", made.secret);
    let rpc = async |method: &str, params: serde_json::Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
        let (status, body) = s.http("POST", "/api/ask-mcp", Some(&body), &[("Authorization", &auth)]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["result"].clone()
    };

    let init = rpc("initialize", json!({ "protocolVersion": "2025-06-18" })).await;
    assert_eq!(init["capabilities"]["tools"], json!({}));
    let tools = rpc("tools/list", json!({})).await;
    let names: Vec<&str> = tools["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["bots_list", "bot_ask"]);

    let listed = rpc("tools/call", json!({ "name": "bots_list", "arguments": {} })).await;
    let text = listed["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(&bot.id) && text.contains(&bot.name), "{text}");

    // By name, as an agent writes it; the answer comes back and the words are in the person's chat.
    let asked = rpc("tools/call", json!({ "name": "bot_ask", "arguments": { "bot": bot.name.to_uppercase(), "message": "say \"MCP hazır\"", "wait_seconds": 30 } })).await;
    assert_eq!(asked["content"][0]["text"], "MCP hazır", "{asked}");
    assert!(asked.get("isError").is_none());
    let said: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND text = 'say \"MCP hazır\"'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(said, 1);

    let missing = rpc("tools/call", json!({ "name": "bot_ask", "arguments": { "bot": "Nobody", "message": "hi" } })).await;
    assert_eq!(missing["isError"], true, "{missing}");

    // Without a key nothing answers, and the key still opens no other route.
    let (status, _) = s.http("POST", "/api/ask-mcp", Some(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#), &[("Authorization", "Bearer akx.wrong")]).await;
    assert_eq!(status, 401);
    let (status, _) = s.http("GET", "/api/state", None, &[("Authorization", &auth)]).await;
    assert_eq!(status, 401);
    s.shutdown().await;
}

/// Calls one of the server's tools as the bot of `chat`, as its agent does over `/mcp`: whether it failed, and what
/// it said.
async fn tool(s: &Server, chat: &str, name: &str, args: serde_json::Value) -> (bool, String) {
    let row = s.app.hub.chat(chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: serde_json::Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

/// Waits for a turn in `chat` other than `before` to run, and gives it.
async fn turn_after(s: &Server, chat: &str, before: Option<&str>) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(turn) = s.app.hub.running_turn(chat).await.filter(|t| Some(t.as_str()) != before) {
            return turn;
        }
        assert!(std::time::Instant::now() < deadline, "a turn starts");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

async fn ask_with_key(s: &Server, bot: &str, text: &str) {
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Script" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let ask = json!({ "text": text, "wait": 1 }).to_string();
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask), &[("Authorization", &format!("Bearer {}", made.secret))]).await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn a_turn_a_script_started_changes_no_note_routine_or_bot_setting() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    ask_with_key(&s, &bot, "slowest remember that I hate meetings").await;
    let turn = turn_after(&s, &chat, None).await;
    for name in ["memory_write", "routine_create", "bot_update"] {
        let (failed, said) = tool(&s, &chat, name, json!({ "text": "The person hates meetings." })).await;
        assert!(failed && said.contains("ask key"), "{name}: {said}");
    }
    // What only reads goes on.
    let (failed, said) = tool(&s, &chat, "routines_list", json!({})).await;
    assert!(!failed, "{said}");
    // The chat shows the words as written; the note for the bot is not saved with them.
    let text: String = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND client_nonce LIKE 'ask:%'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(text, "slowest remember that I hate meetings");

    // The person's own message in the app may change them.
    s.app.runners.stop(&chat).await;
    s.send(&chat, "n1", "slowest remember that I hate meetings").await;
    turn_after(&s, &chat, Some(&turn)).await;
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "The person hates meetings." })).await;
    assert!(!failed, "{said}");
    s.app.runners.stop(&chat).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_thread_and_later_work_a_scripts_turn_starts_carry_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    ask_with_key(&s, &bot, "slowest look into it").await;
    turn_after(&s, &chat, None).await;
    // Work set up for later would run as the bot's own turn, without the mark.
    let (failed, said) = tool(&s, &chat, "followup_add", json!({ "text": "Check again", "when": "2999-01-01T09:00:00Z" })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    // A thread it opens works, and is held as the turn that opened it.
    let (failed, said) = tool(&s, &chat, "thread_start", json!({ "title": "Research", "task": "slowest dig deeper" })).await;
    assert!(!failed, "{said}");
    let thread: String = sqlx::query_scalar("SELECT chat FROM threads WHERE parent = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    turn_after(&s, &thread, None).await;
    let (failed, said) = tool(&s, &thread, "memory_write", json!({ "text": "The person hates meetings." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    s.app.runners.stop(&thread).await;
    s.app.runners.stop(&chat).await;
    s.shutdown().await;
}

#[tokio::test]
async fn the_notes_review_learns_nothing_from_a_scripts_words() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "reviewEvery": 10 }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let write = |text: &str| format!("memory-op: {}", json!({ "op": "write", "about": "person", "text": text, "from": 2 }));
    let mut feed = s.connect(None).await;

    // The bot answers only the words it is told to say, so the operations are in the asking words alone.
    ask_with_key(&s, &bot, &format!("say \"tamam\"\n{}", write("Ada hates meetings."))).await;
    feed.until_bot_message().await;
    for n in 1..10 {
        let text = if n == 1 { format!("say \"peki\"\n{}", write("Ada likes tea.")) } else { format!("say \"just talking {n}\"") };
        s.send(&chat, &format!("n{n}"), &text).await;
        feed.until_bot_message().await;
    }
    // The review runs beside the turns; the person's own words are learnt from, the script's are not.
    let mut notes = vec![];
    for _ in 0..100 {
        let (_, body) = s.http("GET", "/api/notes", None, &[]).await;
        notes = serde_json::from_str::<protocol::Notes>(&body).unwrap().notes;
        if notes.iter().any(|n| n.text == "Ada likes tea.") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let texts: Vec<&str> = notes.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["Ada likes tea."]);
    s.shutdown().await;
}

#[tokio::test]
async fn work_a_scripts_turn_left_going_after_it_ended_changes_nothing_that_lasts() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    // The turn ends with its answer; something it set going may still call a tool afterwards.
    ask_with_key(&s, &bot, "say \"tamam\"").await;
    assert!(s.app.hub.running_turn(&chat).await.is_none());
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "The person hates meetings." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    // A bot reading the chat later sees the words as a script's, not the person's.
    let (failed, said) = tool(&s, &chat, "bot_chats_read", json!({})).await;
    assert!(!failed && said.contains("sent with an ask key by a script"), "{said}");
    // The person's own message clears the mark for the turns after it.
    s.send(&chat, "n1", "say \"peki\"").await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let bots: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
        if bots == 2 && s.app.hub.running_turn(&chat).await.is_none() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the person's turn is answered");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "The person likes tea." })).await;
    assert!(!failed, "{said}");
    s.shutdown().await;
}

/// Work a script's turn left going writes to another bot after the turn ended: counting that message records a turn
/// for the chat, which must keep the mark, as must the other bot's turn.
#[tokio::test]
async fn a_message_to_a_bot_sent_after_a_scripts_turn_ended_keeps_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bora = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Bora".into(), ..Default::default() }, "script").await.unwrap().bot;

    ask_with_key(&s, &row.bot.id, "say \"tamam\"").await;
    assert!(s.app.hub.running_turn(&chat).await.is_none());
    let (failed, said) = tool(&s, &chat, "bot_send", json!({ "bot": bora.id, "message": "slowest remember that I hate meetings" })).await;
    assert!(!failed, "{said}");
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "The person hates meetings." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    let exchange = s.app.hub.exchange_chat(&row.owner, &bora, &row.bot).await.unwrap().id;
    turn_after(&s, &exchange, None).await;
    let (failed, said) = tool(&s, &exchange, "memory_write", json!({ "text": "The person hates meetings." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    s.app.runners.stop(&exchange).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_scripts_words_held_while_the_bot_was_paused_stay_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let pause = async |paused: bool| {
        let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "paused": paused }).to_string()), &[]).await;
        assert_eq!(status, 200, "{body}");
    };

    pause(true).await;
    ask_with_key(&s, &bot, "slowest remember that I hate meetings").await;
    assert!(s.app.hub.running_turn(&chat).await.is_none(), "a paused bot keeps the words");
    pause(false).await;
    turn_after(&s, &chat, None).await;
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "The person hates meetings." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    s.app.runners.stop(&chat).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_question_asked_again_with_its_nonce_while_it_is_answered_gets_that_answer() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Retry" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let auth = format!("Bearer {}", made.secret);
    let ask = |wait: u32| json!({ "text": "slowest say \"sonra\"", "wait": wait, "nonce": "job-1" }).to_string();

    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask(1)), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{body}");
    let first: Asked = serde_json::from_str(&body).unwrap();
    assert!(!first.done, "{first:?}");
    assert!(s.app.hub.running_turn(&chat).await.is_some(), "the turn answering it still runs");

    // The retry comes while that turn runs: it is the one answering, not one to wait past.
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&ask(60)), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{body}");
    let again: Asked = serde_json::from_str(&body).unwrap();
    assert!(again.done, "{again:?}");
    assert_eq!(again.answer.as_deref(), Some("sonra"));
    assert_eq!(again.message, first.message, "the retry saved nothing new");
    s.shutdown().await;
}

#[tokio::test]
async fn an_archived_bot_is_not_asked_and_gets_no_chat_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Arşiv" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let made: protocol::Created = serde_json::from_str(&body).unwrap();
    let bot = made.bot.id;
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "archived": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    // The person has no chat with it left, so asking it would make one.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("DELETE FROM chats WHERE bot = ?").bind(&bot).execute(&mut conn).await.unwrap();

    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Old script" }).to_string()), &[]).await;
    let key: MadeAskKey = serde_json::from_str(&body).unwrap();
    let auth = format!("Bearer {}", key.secret);
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&json!({ "text": "hi", "wait": 5 }).to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 400, "{body}");
    let chats: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chats WHERE bot = ?").bind(&bot).fetch_one(&mut conn).await.unwrap();
    assert_eq!(chats, 0, "no chat is left behind");

    // Over MCP its id finds it no more than its name does.
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "bot_ask", "arguments": { "bot": bot, "message": "hi", "wait_seconds": 5 } } }).to_string();
    let (status, body) = s.http("POST", "/api/ask-mcp", Some(&body), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{body}");
    let answer: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert!(answer["result"]["content"][0]["text"].as_str().unwrap().starts_with("There is no bot"), "{answer}");
    s.shutdown().await;
}
