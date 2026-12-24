//! A bot's shared chat: sharing a bot opens the owner's main chat with it, what was said there included; both write in
//! it and read each other live; the owner's other chats stay theirs; it closes with the share.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Author, Chat, ServerMsg, ServerState};
use serde_json::json;
use sha2::Digest;

const ADA: &str = "Bearer d-ada.ada-secret";
/// Ada's device key, as the live feed takes it.
const ADA_KEY: &str = "d-ada.ada-secret";
const BO: &str = "Bearer d-bo.bo-secret";

async fn people(s: &Server, data: &std::path::Path) {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    for (id, name, secret) in [("p-ada", "Ada", "ada-secret"), ("p-bo", "Bo", "bo-secret")] {
        s.app.hub.add_imported_person(id, name, 0, None).await.unwrap();
        let hash: String = sha2::Sha256::digest(secret.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES (?, ?, ?, 'Mac', 0, 0)")
            .bind(format!("d-{}", &id[2..]))
            .bind(id)
            .bind(hash)
            .execute(&mut conn)
            .await
            .unwrap();
    }
}

async fn ask(s: &Server, who: Option<&str>, method: &str, path: &str, body: Option<serde_json::Value>) -> (u16, String) {
    let extra: Vec<(&str, &str)> = who.map(|a| vec![("Authorization", a)]).unwrap_or_default();
    s.http(method, path, body.map(|b| b.to_string()).as_deref(), &extra).await
}

async fn state(s: &Server, who: Option<&str>) -> ServerState {
    let (status, body) = ask(s, who, "GET", "/api/state", None).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// The chats with `bot` that `who` has.
async fn chats(s: &Server, who: Option<&str>, bot: &str) -> Vec<Chat> {
    state(s, who).await.chats.into_iter().filter(|c| c.bot == bot).collect()
}

async fn say(s: &Server, who: Option<&str>, chat: &str, nonce: &str, text: &str) -> u16 {
    ask(s, who, "POST", &format!("/api/chats/{chat}/messages"), Some(json!({ "clientNonce": nonce, "text": text }))).await.0
}

async fn share(s: &Server, bot: &str, body: serde_json::Value) {
    let (status, text) = ask(s, None, "PUT", &format!("/api/bots/{bot}/shares"), Some(body)).await;
    assert_eq!(status, 200, "{text}");
}

/// Reads `feed` until a message in `chat` says `text`; gives who wrote it.
async fn heard(feed: &mut Feed, chat: &str, text: &str) -> Author {
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && message.chat == chat
            && text_of(&message) == text
        {
            return message.author;
        }
    }
}

async fn gone(feed: &mut Feed, chat: &str) {
    loop {
        if let ServerMsg::ChatsDeleted { chats, .. } = feed.next().await {
            assert_eq!(chats, [chat.to_owned()]);
            return;
        }
    }
}

#[tokio::test]
async fn sharing_a_bot_opens_its_chat_with_what_was_said_and_both_write_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    people(&s, dir.path()).await;
    let me = state(&s, None).await.me;
    let made = s.app.hub.create_bot(&me.id, &protocol::CreateBot { name: "Fiyat".into(), ..Default::default() }, "script").await.unwrap();
    let (bot, chat) = (made.bot.id, made.chat.id);
    let mut mine = s.connect(None).await;
    assert_eq!(say(&s, None, &chat, "n1", "say \"eski cevap\"").await, 200);
    heard(&mut mine, &chat, "eski cevap").await;

    // Ada is connected before the bot is shared: the chat and what was said in it come without a new start.
    let mut ada = s.connect_as(ADA_KEY, None).await;
    let level = json!({ "person": "p-ada", "level": "talk" });
    share(&s, &bot, json!({ "shares": [level], "together": true })).await;
    let author = heard(&mut ada, &chat, "say \"eski cevap\"").await;
    assert!(matches!(author, Author::Person { id, .. } if id == me.id));
    heard(&mut ada, &chat, "eski cevap").await;
    let hers = chats(&s, Some(ADA), &bot).await;
    assert_eq!(hers.iter().map(|c| (c.id.as_str(), c.owner.as_deref(), c.together)).collect::<Vec<_>>(), [(chat.as_str(), Some(me.id.as_str()), Some(true))]);

    assert_eq!(hers[0].readers, ["p-ada"]);

    // Each reads the other live, and the bot is told who writes.
    assert_eq!(say(&s, Some(ADA), &chat, "n2", "say \"ada'ya\"").await, 200);
    let author = heard(&mut mine, &chat, "say \"ada'ya\"").await;
    assert!(matches!(author, Author::Person { name, .. } if name == "Ada"));
    heard(&mut mine, &chat, "ada'ya").await;
    heard(&mut ada, &chat, "ada'ya").await;
    let told = s.app.hub.handoff_lines(&chat, 10).await.unwrap();
    assert!(told.contains(&(server::hub::Who::Other("Ada".into()), "say \"ada'ya\"".into())), "{told:?}");
    assert_eq!(say(&s, None, &chat, "n3", "say \"ikimize\"").await, 200);
    heard(&mut ada, &chat, "ikimize").await;

    // Where the owner keeps the chat in their own list is not hers, and what is the owner's to do she cannot.
    assert_eq!(ask(&s, None, "PATCH", &format!("/api/chats/{chat}"), Some(json!({ "archived": true, "onTop": true }))).await.0, 200);
    let hers = chats(&s, Some(ADA), &bot).await;
    assert!(!hers[0].archived && !hers[0].on_top);
    assert_eq!(ask(&s, Some(ADA), "DELETE", &format!("/api/chats/{chat}"), None).await.0, 404);
    assert_eq!(ask(&s, Some(ADA), "POST", &format!("/api/chats/{chat}/fresh"), None).await.0, 404);
    assert_eq!(ask(&s, Some(ADA), "PUT", &format!("/api/chats/{chat}/together"), Some(json!({ "together": false }))).await.0, 404);

    let found = |who| ask(&s, who, "GET", "/api/search?q=ikimize", None);
    assert!(found(Some(ADA)).await.1.contains(&chat), "her search finds what was said there");
    assert!(!found(Some(BO)).await.1.contains(&chat));

    // Bo, whom it is not shared with, neither sees it nor writes in it.
    assert!(chats(&s, Some(BO), &bot).await.is_empty());
    assert_eq!(say(&s, Some(BO), &chat, "n4", "say \"olmaz\"").await, 404);

    // A new chat is the one's who opens it, on either side.
    let (_, body) = ask(&s, None, "POST", &format!("/api/bots/{bot}/chats"), Some(json!({ "title": "Özel" }))).await;
    let private: Chat = serde_json::from_str(&body).unwrap();
    let (_, body) = ask(&s, Some(ADA), "POST", &format!("/api/bots/{bot}/chats"), Some(json!({ "title": "Benim" }))).await;
    let adas: Chat = serde_json::from_str(&body).unwrap();
    assert_eq!(say(&s, Some(ADA), &private.id, "n5", "say \"olmaz\"").await, 404);
    assert!(chats(&s, Some(ADA), &bot).await.iter().all(|c| c.id != private.id));
    assert!(chats(&s, None, &bot).await.iter().all(|c| c.id != adas.id));

    // The share ends: the chat goes from her, stays with the owner, and takes no more of her words.
    share(&s, &bot, json!({ "shares": [], "together": true })).await;
    gone(&mut ada, &chat).await;
    assert_eq!(chats(&s, Some(ADA), &bot).await.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [adas.id.as_str()]);
    assert_eq!(say(&s, Some(ADA), &chat, "n6", "say \"olmaz\"").await, 404);
    assert!(chats(&s, None, &bot).await.iter().any(|c| c.id == chat));
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_shared_before_there_was_a_choice_keeps_its_chat_until_its_owner_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    people(&s, dir.path()).await;
    let me = state(&s, None).await.me;
    let made = s.app.hub.create_bot(&me.id, &protocol::CreateBot { name: "Fiyat".into(), ..Default::default() }, "script").await.unwrap();
    let (bot, chat) = (made.bot.id, made.chat.id);
    // As an app that says nothing of the chat shares it, and then one that does: the chat was not said to open.
    let everyone = json!({ "person": null, "level": "edit" });
    share(&s, &bot, json!({ "shares": [everyone] })).await;
    share(&s, &bot, json!({ "shares": [everyone, { "person": "p-ada", "level": "edit" }], "together": true })).await;
    assert!(chats(&s, Some(ADA), &bot).await.is_empty());
    let mine = &chats(&s, None, &bot).await[0];
    assert_eq!((mine.together, mine.readers.as_slice()), (None, ["*".to_owned(), "p-ada".to_owned()].as_slice()), "whom the owner is asked about");

    // The owner opens it, and it comes to those already connected; a file sent there opens for them too.
    let mut ada = s.connect_as(ADA_KEY, None).await;
    let file = server::files::save(&s.app, &me.id, "fiyat.txt", Some("text/plain"), axum::body::Body::from("100")).await.ok().unwrap();
    assert_eq!(ask(&s, None, "POST", &format!("/api/chats/{chat}/messages"), Some(json!({ "clientNonce": "f1", "text": "say \"aldım\"", "files": [file.id] }))).await.0, 200);
    assert_eq!(ask(&s, Some(ADA), "GET", &format!("/api/files/{}", file.id), None).await.0, 404);
    let path = format!("/api/chats/{chat}/together");
    let open = |on: bool| ask(&s, None, "PUT", &path, Some(json!({ "together": on })));
    assert_eq!(open(true).await.0, 200);
    heard(&mut ada, &chat, "say \"aldım\"").await;
    assert_eq!(ask(&s, Some(ADA), "GET", &format!("/api/files/{}", file.id), None).await.0, 200);
    assert_eq!(chats(&s, Some(BO), &bot).await[0].id, chat, "shared with everyone");

    // Kept to the owner again, it goes from them; the bot stays theirs to use.
    assert_eq!(open(false).await.0, 200);
    gone(&mut ada, &chat).await;
    assert!(state(&s, Some(ADA)).await.bots.iter().any(|b| b.id == bot));
    assert!(chats(&s, Some(ADA), &bot).await.is_empty());
    assert_eq!(chats(&s, None, &bot).await[0].together, Some(false));
    s.shutdown().await;
}

async fn tool(s: &Server, key: &str, name: &str, args: serde_json::Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: serde_json::Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn pending(feed: &mut Feed) -> protocol::Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == protocol::CardState::Pending
        {
            return *card;
        }
    }
}

/// The owner works with the bot in the chat they share, so what they ask of their bots is done there, on their own yes;
/// others write there too, whose words and yes change nothing.
#[tokio::test]
async fn the_owner_changes_bots_from_the_shared_chat_and_nobody_else_does() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    people(&s, dir.path()).await;
    let me = state(&s, None).await.me;
    let made = s.app.hub.create_bot(&me.id, &protocol::CreateBot { name: "Yardımcı".into(), ..Default::default() }, "script").await.unwrap();
    let (bot, chat) = (made.bot.id, made.chat.id);
    let books = s.app.hub.create_bot(&me.id, &protocol::CreateBot { name: "Muhasebe".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    share(&s, &bot, json!({ "shares": [{ "person": "p-ada", "level": "talk" }], "together": true })).await;
    let data = s.app.config.data_dir.clone();
    server::skills::put(&data, &bot, "kural-defteri", "Kuralları tutar.", "Her kuralı kaynağıyla yaz.").unwrap();
    let has = |bot: &str, skill: &str| server::skills::exists(&data, bot, skill);
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: me.id.clone() });
    let give = |to: &'static str, skill: &'static str| tool(&s, &key, "bot_skill", json!({ "bot": to, "skill": skill, "on": true }));
    let answer = |who, card: String| {
        let s = &s;
        async move { ask(s, who, "POST", &format!("/api/cards/{card}/answer"), Some(json!({ "values": [{ "id": "confirm", "values": ["yes"] }] }))).await.0 }
    };

    let mut feed = s.connect(None).await;
    assert_eq!(say(&s, None, &chat, "o1", &format!("slowest {}", "word ".repeat(40))).await, 200);
    while !s.app.hub.running(&chat).await {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // The card shows the whole skill; Ada sees it, and neither her yes nor her words answer it.
    let pressed = async {
        let card = pending(&mut feed).await;
        assert!(serde_json::to_string(&card.spec).unwrap().contains("Her kuralı kaynağıyla yaz."));
        assert_eq!(answer(Some(ADA), card.id.clone()).await, 403);
        assert_eq!(say(&s, Some(ADA), &chat, "a1", "olsun").await, 200);
        assert_eq!(s.app.hub.card(&card.id).await.unwrap().unwrap().state, protocol::CardState::Pending);
        assert!(!has(&books, "kural-defteri"));
        assert_eq!(answer(None, card.id).await, 200);
    };
    let ((failed, said), ()) = tokio::join!(give("Muhasebe", "kural-defteri"), pressed);
    assert!(!failed && has(&books, "kural-defteri"), "{said}");

    // Ada wrote last, into the turn the owner started: nothing changes and no card is shown, for the bot itself neither.
    for to in ["Muhasebe", "Yardımcı"] {
        let (failed, said) = give(to, "fact-check").await;
        assert!(failed && said.contains("someone else wrote here last"), "{said}");
    }
    let (failed, said) = tool(&s, &key, "bot_update", json!({ "bot": "Muhasebe", "description": "Başka iş." })).await;
    assert!(failed && said.contains("someone else wrote here last"), "{said}");
    let (failed, said) = tool(&s, &key, "bot_archive", json!({ "bot": "Muhasebe" })).await;
    assert!(failed && said.contains("someone else wrote here last"), "{said}");

    // Once the owner writes again it does, still on a card where a chat of their own would show none.
    assert_eq!(say(&s, None, &chat, "o2", "devam").await, 200);
    let pressed = async {
        let card = pending(&mut feed).await;
        assert_eq!(answer(None, card.id).await, 200);
    };
    let ((failed, said), ()) = tokio::join!(give("Yardımcı", "fact-check"), pressed);
    assert!(!failed && has(&bot, "fact-check"), "{said}");

    // The others would read the answer, so the owner's other bots are not read from here.
    for name in ["bot_read", "bot_chats_read"] {
        let (failed, said) = tool(&s, &key, name, json!({ "bot": "Muhasebe" })).await;
        assert!(failed && said.contains("shares this chat with others"), "{name}: {said}");
    }
    s.shutdown().await;
}
