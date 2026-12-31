//! Cards: a bot's tool call shows a card and returns the person's answer; only what the saved card offers is
//! taken, a secret is never saved, and a card closes with its turn.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, Part, ServerMsg};
use serde_json::{Value, json};
use sha2::Digest;

/// Calls a tool over `/mcp` in the background, as the CLI does while the turn runs.
fn call_tool(s: &Server, key: &str, name: &str, args: Value) -> tokio::task::JoinHandle<Value> {
    let url = format!("http://{}/mcp", s.addr);
    let key = key.to_owned();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    tokio::spawn(async move {
        let r = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap();
        let v: Value = r.json().await.unwrap();
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned();
        if v["result"]["isError"] == true {
            return json!({ "error": text });
        }
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    })
}

/// The next card that waits for an answer, past the changes of earlier cards.
async fn asked_card(feed: &mut Feed) -> Card {
    loop {
        let card = next_card(feed).await;
        if card.state == CardState::Pending {
            return card;
        }
    }
}

async fn next_card(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await {
            return *card;
        }
    }
}

/// A turn running in the first chat, as a person's message starts it, and the key its process would have.
async fn running_turn(s: &Server) -> (server::hub::ChatRow, String, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let turn = s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (row, turn, key)
}

fn answer(values: Value) -> String {
    json!({ "values": values }).to_string()
}

#[tokio::test]
async fn a_bot_asks_and_gets_what_the_person_chose() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (row, turn, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let mixed = call_tool(&s, &key, "ask_user", json!({ "questions": [
        { "question": "Hangi gün?" },
        { "question": "Gelen kod?", "secret": true },
    ]}))
    .await
    .unwrap();
    assert!(mixed["error"].as_str().unwrap().contains("alone"), "a secret is asked alone: {mixed}");

    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [
        { "question": "Hangi gün?", "options": [{ "label": "Pazartesi" }, { "label": "Cuma" }] },
        { "id": "not", "question": "Not eklemek ister misiniz?" },
    ]}));
    let card = asked_card(&mut feed).await;
    assert_eq!((card.state, card.chat.as_str(), card.turn.as_str()), (CardState::Pending, row.id.as_str(), turn.as_str()));

    let url = format!("/api/cards/{}/answer", card.id);
    let (status, body) = s.http("POST", &url, Some(&answer(json!([{ "id": "q1", "values": ["9"] }, { "id": "not", "values": ["yok"] }]))), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 400);
    assert!(body.contains("“Hangi gün?” için böyle bir seçenek yok"), "{body}");
    let (status, body) = s.http("POST", &url, Some(&answer(json!([{ "id": "q1", "values": ["2"] }]))), &[]).await;
    assert_eq!(status, 400, "every question needs its answer: {body}");

    let (status, body) = s.http("POST", &url, Some(&answer(json!([{ "id": "q1", "values": ["2"] }, { "id": "not", "values": [" Öğleden sonra "] }]))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let answered: Card = serde_json::from_str(&body).unwrap();
    assert_eq!(answered.state, CardState::Answered);
    assert_eq!(
        serde_json::to_value(&answered.answer).unwrap(),
        json!({ "values": [{ "id": "q1", "values": ["2"] }, { "id": "not", "values": ["Öğleden sonra"] }] })
    );
    let (status, _) = s.http("POST", &url, Some(&answer(json!([{ "id": "q1", "values": ["1"] }, { "id": "not", "values": ["x"] }]))), &[]).await;
    assert_eq!(status, 409, "a card is answered once");

    let got = asked.await.unwrap();
    assert_eq!(got["status"], "answered", "{got}");
    assert_eq!(got["answers"][0]["answer"], json!(["Cuma"]));
    assert_eq!(got["answers"][1]["answer"], json!(["Öğleden sonra"]));

    let message = s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap().unwrap();
    assert!(message.parts.contains(&Part::Card { id: card.id.clone() }), "{:?}", message.parts);
    s.shutdown().await;
}

#[tokio::test]
async fn a_secret_goes_to_the_bot_and_is_never_saved() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (row, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "id": "code", "question": "Gelen kod?", "secret": true }] }));
    let card = asked_card(&mut feed).await;

    // Written as a message it would be saved, so it is refused before anything is written.
    let body = json!({ "clientNonce": "n1", "text": "482913" }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{}/messages", row.id), Some(&body), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 400);
    assert!(body.contains("Gizli bir soru bekliyor"), "{body}");

    let (status, body) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer(json!([{ "id": "code", "values": [" 482913 "] }]))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let answered: Card = serde_json::from_str(&body).unwrap();
    assert_eq!(answered.answer.unwrap().values, []);
    let got = asked.await.unwrap();
    assert_eq!(got["answers"][0]["answer"], json!(["482913"]), "the bot gets the secret: {got}");

    // Read again later, the secret is no longer there.
    let again = call_tool(&s, &key, "wait_for_card", json!({ "card": card.id })).await.unwrap();
    assert_eq!(again["answers"][0]["answer"], Value::Null, "{again}");
    let saved: String = sqlx::query_scalar("SELECT group_concat(payload, ' ') FROM events").fetch_one(&s.app.hub.read).await.unwrap();
    let kept: String = sqlx::query_scalar("SELECT group_concat(coalesce(answer, ''), ' ') FROM cards").fetch_one(&s.app.hub.read).await.unwrap();
    let said: String = sqlx::query_scalar("SELECT coalesce(group_concat(text, ' '), '') FROM messages").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!saved.contains("482913") && !kept.contains("482913") && !said.contains("482913"), "a secret answer was saved");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_cannot_wait_on_a_card_the_server_asked_itself() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (row, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let caller = server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let app = s.app.clone();
    let asked = tokio::spawn(async move { server::cards::ask_secret(&app, &caller, "Şifre?", "").await.unwrap() });
    let card = asked_card(&mut feed).await;

    // The secret is the server's alone: the bot is told no such card exists, while the server's wait goes on.
    // Asked before the answer, so a call that could wait would still be waiting: refused, it comes back at once.
    let peeked = tokio::time::timeout(std::time::Duration::from_secs(10), call_tool(&s, &key, "wait_for_card", json!({ "card": card.id })))
        .await
        .expect("the bot's call waited on the server's card")
        .unwrap();
    assert!(peeked["error"].as_str().is_some_and(|e| e.contains("No card")), "{peeked}");
    let (status, body) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer(json!([{ "id": "secret", "values": ["S3cret"] }]))), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(asked.await.unwrap().as_deref(), Some("S3cret"));
    s.shutdown().await;
}

#[tokio::test]
async fn a_long_wait_comes_back_until_the_card_is_answered_or_too_old() {
    let dir = tempfile::tempdir().unwrap();
    let waits = server::cards::Waits { each: std::time::Duration::from_millis(150), in_all: std::time::Duration::from_millis(1200), ..Default::default() };
    let s = Server::start_with(dir.path(), |c| c.card_waits = waits).await;
    let (_, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;

    let first = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "id": "code", "question": "Kod?", "secret": true }] }));
    let card = asked_card(&mut feed).await;
    let got = first.await.unwrap();
    assert_eq!((got["status"].as_str(), got["card"].as_str()), (Some("waiting"), Some(card.id.as_str())), "{got}");
    assert!(got["next"].as_str().unwrap().contains("Do not end your turn"));
    // Answered while no call waits: the next call gets it, secret included.
    let (status, _) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer(json!([{ "id": "code", "values": ["77"] }]))), &[]).await;
    assert_eq!(status, 200);
    let got = call_tool(&s, &key, "wait_for_card", json!({ "card": card.id })).await.unwrap();
    assert_eq!(got["answers"][0]["answer"], json!(["77"]), "{got}");

    // Never answered: after the whole wait it closes, and the bot may ask again.
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Hangisi?" }] }));
    let card = asked_card(&mut feed).await;
    assert_eq!(asked.await.unwrap()["status"], "waiting");
    let mut last = Value::Null;
    for _ in 0..20 {
        last = call_tool(&s, &key, "wait_for_card", json!({ "card": card.id })).await.unwrap();
        if last["status"] != "waiting" {
            break;
        }
    }
    assert_eq!(last["status"], "expired", "{last}");
    assert_eq!(next_card(&mut feed).await.state, CardState::Expired);
    let again = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Yeniden?" }] }));
    assert_eq!(asked_card(&mut feed).await.state, CardState::Pending);
    again.abort();
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_goes_on_as_it_said_when_nobody_answers_a_question_easy_to_undo() {
    let dir = tempfile::tempdir().unwrap();
    let waits = server::cards::Waits { each: std::time::Duration::from_millis(100), assumed: std::time::Duration::from_millis(300), ..Default::default() };
    let s = Server::start_with(dir.path(), |c| c.card_waits = waits).await;
    let (_, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;

    let refused = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Kod?", "secret": true }], "if_unanswered": "boş geçerim" })).await.unwrap();
    assert!(refused["error"].as_str().unwrap().contains("stands in for a secret"), "{refused}");

    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "PDF mi Word mü?", "detail": "Rapor için." }], "if_unanswered": "PDF yaparım" }));
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{card:?}") };
    let detail = questions[0].detail.as_deref().unwrap();
    assert!(detail.starts_with("Rapor için.\n") && detail.ends_with("PDF yaparım"), "the person reads what happens without them: {detail}");
    let mut last = asked.await.unwrap();
    for _ in 0..20 {
        if last["status"] != "waiting" {
            break;
        }
        last = call_tool(&s, &key, "wait_for_card", json!({ "card": card.id })).await.unwrap();
    }
    assert_eq!(last["status"], "expired", "{last}");
    assert!(last["note"].as_str().unwrap().contains("Go on as you said: PDF yaparım"), "{last}");
    assert_eq!(next_card(&mut feed).await.state, CardState::Expired);
    s.shutdown().await;
}

#[tokio::test]
async fn words_sent_with_an_ask_key_answer_no_card() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (row, _, key) = running_turn(&s).await;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Script" }).to_string()), &[]).await;
    let made: protocol::MadeAskKey = serde_json::from_str(&body).unwrap();
    let mut feed = s.connect(None).await;
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Rapor hangi gün gelsin?" }] }));
    let card = asked_card(&mut feed).await;

    // A script's words go to the chat as a message; the card asks the person, and waits for them.
    // The turn here is one the server's runner knows nothing of, so it would start another for the script's words, and
    // the end of that one closes the chat's cards, sometimes before the person writes. A paused bot's words only wait.
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { paused: Some(true), ..Default::default() }).await.unwrap();
    let ask = json!({ "text": "Pazartesi olsun", "wait": 1 }).to_string();
    let (status, body) = s.http("POST", &format!("/api/ask/{}", row.bot.id), Some(&ask), &[("Authorization", &format!("Bearer {}", made.secret))]).await;
    assert_eq!(status, 200, "{body}");
    let saved = s.app.hub.card(&card.id).await.unwrap().unwrap();
    assert!(saved.answer.is_none(), "{saved:?}");
    assert!(!asked.is_finished());

    s.send(&row.id, "n1", "Cuma sabahı olsun").await;
    let got = asked.await.unwrap();
    assert_eq!(got["text"].as_str(), Some("Cuma sabahı olsun"), "{got}");
    s.shutdown().await;
}

#[tokio::test]
async fn words_written_in_the_chat_answer_the_waiting_card() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (row, turn, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Rapor hangi gün gelsin?" }] }));
    let card = asked_card(&mut feed).await;

    let sent = s.send(&row.id, "n1", "Cuma sabahı olsun").await;
    assert!(sent.created);
    let got = asked.await.unwrap();
    assert_eq!((got["status"].as_str(), got["text"].as_str()), (Some("answered"), Some("Cuma sabahı olsun")), "{got}");
    let saved = s.app.hub.card(&card.id).await.unwrap().unwrap();
    assert_eq!(saved.answer.and_then(|a| a.text).as_deref(), Some("Cuma sabahı olsun"));

    // The words went to the card, not to a turn of their own: the turn running is still the one that asked.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let ended = s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap().unwrap();
    assert_eq!(ended.turn.as_deref(), Some(turn.as_str()));
    let bots: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE chat = ? AND author_kind = 'bot'")
        .bind(&row.id)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(bots, 1);

    // A skipped form tells the bot so.
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let asked = call_tool(&s, &key, "ask_form", json!({ "title": "Adres", "fields": [{ "id": "city", "label": "Şehir", "required": true }] }));
    let card = asked_card(&mut feed).await;
    let (status, _) = s.http("POST", &format!("/api/cards/{}/skip", card.id), Some(""), &[]).await;
    assert_eq!(status, 200);
    assert_eq!(asked.await.unwrap()["status"], "skipped");
    s.shutdown().await;
}

#[tokio::test]
async fn a_card_is_only_its_chats_and_closes_with_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let (row, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;

    let refused = call_tool(&s, &key, "ask_form", json!({ "title": "x", "fields": [{ "id": "d", "kind": "date", "label": "Gün", "value": "yarın" }] })).await.unwrap();
    assert!(refused["error"].as_str().unwrap().contains("does not fit"), "{refused}");

    let asked = call_tool(&s, &key, "ask_form", json!({ "title": "Gezi", "fields": [
        { "id": "city", "kind": "select", "label": "Şehir", "options": ["İzmir", "Ankara"], "required": true },
        { "id": "day", "kind": "date", "label": "Gün" },
    ]}));
    let card = asked_card(&mut feed).await;
    let second = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Bir de?" }] })).await.unwrap();
    assert!(second["error"].as_str().unwrap().contains("still waits"), "one card waits at a time: {second}");

    // Someone else neither sees nor answers it.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let ada = [("Authorization", "Bearer d-ada.ada-secret")];
    let body = answer(json!([{ "id": "city", "values": ["İzmir"] }]));
    assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &ada).await.0, 404);
    assert!(!s.app.hub.shows("p-ada", &ServerMsg::Card { rev: 1, card: Box::new(card.clone()) }));

    // Stopping the turn closes it, and the bot learns it.
    s.app.hub.end_turn(&row.id, &engine::End::Stopped).await.unwrap();
    assert_eq!(asked.await.unwrap()["status"], "expired");
    assert_eq!(next_card(&mut feed).await.state, CardState::Expired);
    assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await.0, 409);

    // A card left waiting when the server stopped is closed when it starts again.
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let left = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Kaldı mı?" }] }));
    let card = asked_card(&mut feed).await;
    left.abort();
    drop(feed);
    s.shutdown().await;
    let s = Server::start(&data).await;
    assert_eq!(s.app.hub.card(&card.id).await.unwrap().unwrap().state, CardState::Expired);
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_waiting_on_a_card_does_not_hold_up_the_server_stopping() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Kapanırken?" }] }));
    asked_card(&mut feed).await;
    drop(feed);
    // The call would wait two minutes for the person; the stop takes far less than that.
    s.shutdown().await;
    let said = asked.await.unwrap();
    assert!(said["error"].as_str().unwrap().contains("stopping"), "{said}");
}

#[tokio::test]
async fn a_status_card_shows_and_changes_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (row, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let shown = call_tool(&s, &key, "show_status", json!({ "title": "Raporu hazırlıyorum", "text": "3 dosyadan 1'i" })).await.unwrap();
    let id = shown["card"].as_str().unwrap().to_owned();
    assert_eq!(next_card(&mut feed).await.state, CardState::Shown);
    call_tool(&s, &key, "show_status", json!({ "title": "Rapor hazır", "progress": "done", "card": id })).await.unwrap();
    let changed = next_card(&mut feed).await;
    assert_eq!(serde_json::to_value(&changed.spec).unwrap(), json!({ "kind": "status", "title": "Rapor hazır", "progress": "done" }));
    // A waiting status does not exist, so the bot may still ask.
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Göndereyim mi?", "options": [{ "label": "Evet" }] }] }));
    let card = asked_card(&mut feed).await;
    assert_eq!(s.http("POST", &format!("/api/cards/{id}/skip"), Some(""), &[]).await.0, 409, "a status has nothing to skip");
    s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer(json!([{ "id": "q1", "values": ["1"] }]))), &[]).await;
    assert_eq!(asked.await.unwrap()["answers"][0]["answer"], json!(["Evet"]));

    // With no turn running there is nowhere to show one.
    s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap();
    let late = call_tool(&s, &key, "show_status", json!({ "title": "Geç" })).await.unwrap();
    assert!(late["error"].as_str().unwrap().contains("no turn"), "{late}");
    s.shutdown().await;
}

#[tokio::test]
async fn numbers_a_chart_and_a_day_are_shown_and_wait_for_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, _, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;
    let shown = call_tool(&s, &key, "show_card", json!({ "kind": "stats", "title": "Aralık", "stats": [{ "label": "Ciro", "value": "₺12.500", "delta": "+12%", "trend": "up" }] }))
        .await
        .unwrap();
    assert!(shown["card"].is_string(), "{shown}");
    let card = next_card(&mut feed).await;
    assert_eq!(card.state, CardState::Shown);
    assert_eq!(serde_json::to_value(&card.spec).unwrap()["kind"], "stats");

    call_tool(&s, &key, "show_card", json!({ "kind": "chart", "title": "Satış", "labels": ["Eki", "Kas"], "series": [{ "label": "2026", "values": [3, 4] }] })).await.unwrap();
    let chart = next_card(&mut feed).await;
    assert_eq!(serde_json::to_value(&chart.spec).unwrap()["series"][0]["color"], "blue");
    call_tool(&s, &key, "show_card", json!({ "kind": "timeline", "title": "Yarın", "events": [{ "label": "Servis", "start": "09:00", "end": "11:00" }] })).await.unwrap();
    assert_eq!(next_card(&mut feed).await.state, CardState::Shown);
    // Nothing to skip, and a card it cannot draw is refused with why.
    assert_eq!(s.http("POST", &format!("/api/cards/{}/skip", card.id), Some(""), &[]).await.0, 409);
    let refused = call_tool(&s, &key, "show_card", json!({ "kind": "chart", "title": "x", "labels": ["a"], "series": [{ "label": "s", "values": [1, 2] }] })).await.unwrap();
    assert!(refused["error"].as_str().unwrap().contains("2 values for 1 labels"), "{refused}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_card_asked_between_bots_shows_where_the_person_reads_and_is_answered_there() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, kahya) = (row.owner.clone(), row.bot.clone());
    let make = async |name: &str| s.app.hub.create_bot(&owner, &protocol::CreateBot { name: name.into(), ..Default::default() }, "script").await.unwrap().bot;
    let (mudur, cem) = (make("Müdür").await, make("Cem").await);
    let main_of = async |bot: &str| s.app.hub.main_chat(&owner, bot).await.unwrap().unwrap();
    let (kahya_main, mudur_main) = (main_of(&kahya.id).await, main_of(&mudur.id).await);
    let bot = async |id: &str| s.app.hub.bot(id).await.unwrap().unwrap().1;
    let exchange = async |to: &str, from: &str| s.app.hub.exchange_chat(&owner, &bot(to).await, &bot(from).await).await.unwrap();
    let place = async |there: &server::hub::ChatRow, asking: &str| server::card_place::find(&s.app, there, asking).await;

    // The card shows in the chat the asking bot wrote from: the person's chat with it, or the one its routine runs in.
    let to_cem = exchange(&cem.id, &mudur.id).await;
    assert_eq!(place(&to_cem, &mudur_main).await.as_deref(), Some(mudur_main.as_str()));
    // A chat that is not between bots is read by the person already.
    assert_eq!(place(&s.app.hub.chat(&mudur_main).await.unwrap().unwrap(), &kahya_main).await, None);
    // Asked from a chat between bots whose turn has ended, the asking bot's main chat stands for it.
    let to_kahya = exchange(&kahya.id, &cem.id).await;
    assert_eq!(place(&to_kahya, &to_cem.id).await.as_deref(), Some(main_of(&cem.id).await.as_str()));
    // Down the chain every card goes where the first one's went.
    s.app.hub.set_card_place(&to_cem.id, Some(mudur_main.clone()));
    assert_eq!(place(&to_kahya, &to_cem.id).await.as_deref(), Some(mudur_main.as_str()));
    // A turn no bot asked for (the agent answering on its own) in a chat between bots shows its cards in the main chat
    // of the bot that writes there, and in a chat the person reads, in that chat.
    server::card_place::settle_unasked(&s.app, &to_kahya).await;
    assert_eq!(s.app.hub.card_place(&to_kahya.id).as_deref(), Some(main_of(&cem.id).await.as_str()));
    server::card_place::settle_unasked(&s.app, &s.app.hub.chat(&mudur_main).await.unwrap().unwrap()).await;
    assert_eq!(s.app.hub.card_place(&mudur_main), None);
    s.app.hub.set_card_place(&to_kahya.id, None);

    // Müdür's routine asks Kahya, and Kahya asks the person: the card shows in Müdür's main chat, where its routine
    // runs, as Kahya's message, and the words written there answer it.
    let between = exchange(&kahya.id, &mudur.id).await;
    s.app.hub.start_turn(&between, &[]).await.unwrap();
    s.app.hub.set_card_place(&between.id, place(&between, &mudur_main).await);
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: between.id.clone(), bot: kahya.id.clone(), person: owner.clone() });
    let mut feed = s.connect(None).await;
    let asked = call_tool(&s, &key, "ask_user", json!({ "questions": [{ "question": "Taslak gönderilsin mi?" }] }));
    let card = asked_card(&mut feed).await;
    assert_eq!((card.chat.as_str(), card.place()), (between.id.as_str(), mudur_main.as_str()));
    until_card_message(&s, &mudur_main, &card.id).await;
    assert_eq!(s.app.hub.waiting_card(&mudur_main).await.unwrap().map(|c| c.id), Some(card.id.clone()));
    // An app that does not know where it shows still answers it in its own chat.
    assert_eq!(s.app.hub.waiting_card(&between.id).await.unwrap().map(|c| c.id), Some(card.id.clone()));
    let body = json!({ "clientNonce": "n1", "text": "Evet, gönder" }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{mudur_main}/messages"), Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let got = asked.await.unwrap();
    assert_eq!((got["status"].as_str(), got["text"].as_str()), (Some("answered"), Some("Evet, gönder")), "{got}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_card_between_bots_stays_in_its_chat_when_the_persons_chat_with_the_asker_is_in_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, kahya) = (row.owner.clone(), row.bot.clone());
    let cem = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Cem".into(), ..Default::default() }, "script").await.unwrap().bot;
    let cem_main = s.app.hub.main_chat(&owner, &cem.id).await.unwrap().unwrap();
    let bot = async |id: &str| s.app.hub.bot(id).await.unwrap().unwrap().1;
    let to_cem = s.app.hub.exchange_chat(&owner, &bot(&cem.id).await, &bot(&kahya.id).await).await.unwrap();
    let to_kahya = s.app.hub.exchange_chat(&owner, &bot(&kahya.id).await, &bot(&cem.id).await).await.unwrap();
    assert_eq!(server::card_place::find(&s.app, &to_kahya, &to_cem.id).await.as_deref(), Some(cem_main.as_str()));

    // The person put their only chat with Cem in the archive, where they would not see a card: it is not taken, while
    // Cem itself is not in the archive.
    let body = json!({ "archived": true }).to_string();
    let (status, body) = s.http("PATCH", &format!("/api/chats/{cem_main}"), Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(s.app.hub.main_chat(&owner, &cem.id).await.unwrap().as_deref(), Some(cem_main.as_str()));
    assert_eq!(server::card_place::find(&s.app, &to_kahya, &to_cem.id).await, None);
    server::card_place::settle_unasked(&s.app, &to_kahya).await;
    assert_eq!(s.app.hub.card_place(&to_kahya.id), None);
}

/// Waits for the message that shows card `id` in `chat`.
async fn until_card_message(s: &Server, chat: &str, id: &str) {
    for _ in 0..250 {
        let shown = s.app.hub.group_messages_after(chat, 0, 200).await.unwrap().into_iter().any(|(_, m)| m.parts.contains(&Part::Card { id: id.into() }));
        if shown {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the card {id} did not show in {chat}");
}
