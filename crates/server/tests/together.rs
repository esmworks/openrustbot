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

/// A share may outlive the people it named, and "everyone" may be the owner alone: nobody then reads the chat, so its
/// owner is not asked to open it to them.
#[tokio::test]
async fn an_owner_is_not_asked_to_open_a_chat_to_people_who_are_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let me = state(&s, None).await.me;
    s.app.hub.add_imported_person("p-eski", "Eski", 0, Some(1)).await.unwrap();
    let made = s.app.hub.create_bot(&me.id, &protocol::CreateBot { name: "Fiyat".into(), ..Default::default() }, "script").await.unwrap();
    let levels = [("*".to_owned(), protocol::ShareLevel::Talk), ("p-eski".to_owned(), protocol::ShareLevel::Edit)];
    s.app.hub.set_shares(&made.bot.id, &levels).await.unwrap();
    let mine = &chats(&s, None, &made.bot.id).await[0];
    assert_eq!((mine.together, mine.readers.len()), (None, 0), "{:?}", mine.readers);

    // With someone there, "everyone" is somebody, and the owner is asked; the one who left is still not named.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    assert_eq!(chats(&s, None, &made.bot.id).await[0].readers, ["*"]);
    s.shutdown().await;
}

/// A chat stays open to those its bot is shared with after the last of them is gone. Nobody reads it then, so the bot
/// works there as in any chat of its owner's; it is held again once someone does.
#[tokio::test]
async fn an_open_chat_nobody_else_reads_is_not_held_as_a_shared_one() {
    let r = Shared::new().await;
    let key = r.s.app.mcp_keys.issue(r.caller(&r.chat, &r.bot));
    let read = || tool(&r.s, &key, "bot_read", json!({ "bot": "Muhasebe" }));
    let (failed, said) = read().await;
    assert!(failed && said.contains("shares this chat"), "{said}");

    share(&r.s, &r.bot, json!({ "shares": [], "together": true })).await;
    assert_eq!(chats(&r.s, None, &r.bot).await[0].together, Some(true), "still open to whoever comes");
    let (failed, said) = read().await;
    assert!(!failed, "{said}");
    let (failed, said) = tool(&r.s, &key, "routines_list", json!({ "bot": "Muhasebe" })).await;
    assert!(!failed, "{said}");

    share(&r.s, &r.bot, json!({ "shares": [{ "person": null, "level": "talk" }], "together": true })).await;
    let (failed, said) = read().await;
    assert!(failed && said.contains("shares this chat"), "{said}");
    r.s.shutdown().await;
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
        assert!(card.by_server, "the apps show Ada no buttons");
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
        assert!(failed && said.contains("shares this chat"), "{name}: {said}");
        assert!(said.contains("no lasting rule") && said.contains("when the person asks again, call this again"), "it holds only while the chat is shared: {said}");
    }
    // Nor are their instructions replaced, which the bot could not read first; no card is shown for it.
    let (failed, said) = tool(&s, &key, "bot_update", json!({ "bot": "Muhasebe", "instructions": "KDV oranını denetle." })).await;
    assert!(failed && said.contains("cannot read from here"), "{said}");
    s.shutdown().await;
}

/// The owner, their bot whose chat is shared with Ada, and another bot of theirs.
struct Shared {
    s: Server,
    me: String,
    bot: String,
    chat: String,
    books: String,
    _dir: tempfile::TempDir,
}

impl Shared {
    async fn new() -> Shared {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        people(&s, dir.path()).await;
        let me = state(&s, None).await.me.id;
        let bot = |name: &str| protocol::CreateBot { name: name.into(), ..Default::default() };
        let made = s.app.hub.create_bot(&me, &bot("Yardımcı"), "script").await.unwrap();
        let books = s.app.hub.create_bot(&me, &bot("Muhasebe"), "script").await.unwrap().bot.id;
        share(&s, &made.bot.id, json!({ "shares": [{ "person": "p-ada", "level": "talk" }], "together": true })).await;
        Shared { s, me, bot: made.bot.id, chat: made.chat.id, books, _dir: dir }
    }

    fn caller(&self, chat: &str, bot: &str) -> server::mcp::Caller {
        server::mcp::Caller { chat: chat.into(), bot: bot.into(), person: self.me.clone() }
    }

    /// The first chat `is` holds for that runs a turn.
    async fn working(&self, is: impl Fn(&Chat) -> bool) -> String {
        for _ in 0..500 {
            if let Some(c) = state(&self.s, None).await.chats.into_iter().find(&is)
                && self.s.app.hub.running(&c.id).await
            {
                return c.id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("no turn began in the chat");
    }
}

fn long(words: &str) -> String {
    format!("slowest {}", words.repeat(40))
}

/// While the server waits for a secret of the owner's, the others go on writing in the chat: the card is not theirs.
#[tokio::test]
async fn a_secret_asked_of_the_owner_keeps_nobody_else_from_writing() {
    let r = Shared::new().await;
    let mut feed = r.s.connect(None).await;
    assert_eq!(say(&r.s, None, &r.chat, "o1", &long("word ")).await, 200);
    r.working(|c| c.id == r.chat).await;
    let caller = r.caller(&r.chat, &r.bot);
    let answered = async {
        let card = pending(&mut feed).await;
        let give = |who| ask(&r.s, who, "POST", format!("/api/cards/{}/answer", card.id).leak(), Some(json!({ "values": [{ "id": "secret", "values": ["s3cret"] }] })));
        assert_eq!(say(&r.s, Some(ADA), &r.chat, "a1", "günaydın").await, 200);
        assert_eq!(say(&r.s, None, &r.chat, "o2", "s3cret").await, 400, "the owner's own secret still goes to the card");
        assert_eq!(give(Some(ADA)).await.0, 403);
        assert_eq!(r.s.app.hub.card(&card.id).await.unwrap().unwrap().state, protocol::CardState::Pending);
        assert_eq!(give(None).await.0, 200);
    };
    let (got, ()) = tokio::join!(server::cards::ask_secret(&r.s.app, &caller, "Şifre?", ""), answered);
    assert_eq!(got.unwrap().as_deref(), Some("s3cret"));
    r.s.shutdown().await;
}

/// What a bot will follow from now on is shown whole on the card, however long: neither refused for its length nor cut.
#[tokio::test]
async fn a_long_skill_and_long_instructions_are_shown_whole_and_given() {
    let r = Shared::new().await;
    let data = r.s.app.config.data_dir.clone();
    let rules = format!("{}Son kural: 2027 sınırları.", "Her kuralı kaynağıyla yaz.\n".repeat(1500));
    server::skills::put(&data, &r.bot, "kural-defteri", "Kuralları tutar.", &rules).unwrap();
    let instructions = format!("{}Son söz.", "Kısa yaz. ".repeat(1900));
    let mut feed = r.s.connect(None).await;
    assert_eq!(say(&r.s, None, &r.chat, "o1", &long("word ")).await, 200);
    r.working(|c| c.id == r.chat).await;
    let key = r.s.app.mcp_keys.issue(r.caller(&r.chat, &r.bot));
    for (name, args, whole) in [
        ("bot_skill", json!({ "bot": "Muhasebe", "skill": "kural-defteri", "on": true }), &rules),
        ("bot_update", json!({ "bot": "Yardımcı", "instructions": instructions }), &instructions),
    ] {
        let pressed = async {
            let card = pending(&mut feed).await;
            let protocol::CardSpec::Question { questions } = &card.spec else { panic!("a question") };
            assert!(questions[0].detail.as_deref().unwrap().contains(whole.as_str()), "{name}: the card shows all of it");
            let yes = json!({ "values": [{ "id": "confirm", "values": ["yes"] }] });
            assert_eq!(ask(&r.s, None, "POST", &format!("/api/cards/{}/answer", card.id), Some(yes)).await.0, 200);
        };
        let ((failed, said), ()) = tokio::join!(tool(&r.s, &key, name, args), pressed);
        assert!(!failed, "{name}: {said}");
    }
    assert_eq!(server::skills::get(&data, &r.books, "kural-defteri").unwrap().unwrap().body, rules);
    assert_eq!(r.s.app.hub.bot(&r.bot).await.unwrap().unwrap().1.instructions.as_deref(), Some(instructions.as_str()));
    r.s.shutdown().await;
}

/// A thread's answer comes back to the shared chat it was opened from, so it reaches no more than that chat does.
#[tokio::test]
async fn a_thread_opened_from_a_shared_chat_keeps_its_limits() {
    let r = Shared::new().await;
    let key = r.s.app.mcp_keys.issue(r.caller(&r.chat, &r.bot));
    let (failed, said) = tool(&r.s, &key, "thread_start", json!({ "title": "Özet", "task": long("özet ") })).await;
    assert!(!failed, "{said}");
    let thread = r.working(|c| c.thread_of.as_deref() == Some(&r.chat)).await;
    let key = r.s.app.mcp_keys.issue(r.caller(&thread, &r.bot));
    for (name, args) in [("bot_read", json!({ "bot": "Muhasebe" })), ("bot_chats_read", json!({ "bot": "Muhasebe" })), ("bot_chats_read", json!({ "chat": "another" }))] {
        let (failed, said) = tool(&r.s, &key, name, args).await;
        assert!(failed && said.contains("with others"), "{name}: {said}");
    }
    // A change of itself waits for a card, which nobody could answer in a thread.
    let (failed, said) = tool(&r.s, &key, "bot_update", json!({ "bot": "Yardımcı", "description": "Başka iş." })).await;
    assert!(failed && said.contains("nobody can answer"), "{said}");
    assert_eq!(r.s.app.hub.bot(&r.bot).await.unwrap().unwrap().1.description, None);

    // So is a task the bot opened there for another bot, whose report is told there.
    let key = r.s.app.mcp_keys.issue(r.caller(&r.chat, &r.bot));
    let (failed, said) = tool(&r.s, &key, "task_create", json!({ "title": "Hesap", "description": long("hesap "), "bot": "Muhasebe" })).await;
    assert!(!failed, "{said}");
    let task = r.working(|c| c.task.is_some() && c.bot == r.books).await;
    let key = r.s.app.mcp_keys.issue(r.caller(&task, &r.books));
    let (failed, said) = tool(&r.s, &key, "bot_read", json!({ "bot": "Yardımcı" })).await;
    assert!(failed && said.contains("with others"), "{said}");
    r.s.shutdown().await;
}

/// A bot asked from the shared chat answers there, so it is held as that chat is; its card shows there for the owner
/// alone, and what the others write does not answer it.
#[tokio::test]
async fn a_bot_asked_from_a_shared_chat_keeps_its_limits_and_its_card_is_the_owners() {
    let r = Shared::new().await;
    let mut feed = r.s.connect(None).await;
    assert_eq!(say(&r.s, None, &r.chat, "o1", &long("word ")).await, 200);
    r.working(|c| c.id == r.chat).await;
    let key = r.s.app.mcp_keys.issue(r.caller(&r.chat, &r.bot));
    let (failed, said) = tool(&r.s, &key, "bot_send", json!({ "bot": "Muhasebe", "message": long("hesap ") })).await;
    assert!(!failed, "{said}");
    let between: String = {
        let bots = r.s.app.hub.bots(&r.me).await.unwrap();
        let of = |id: &str| bots.iter().find(|b| b.id == id).unwrap().clone();
        r.s.app.hub.exchange_chat(&r.me, &of(&r.books), &of(&r.bot)).await.unwrap().id
    };
    for _ in 0..500 {
        if r.s.app.hub.running(&between).await {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(r.s.app.hub.running(&between).await, "the asked bot works");
    let key = r.s.app.mcp_keys.issue(r.caller(&between, &r.books));
    for (name, args) in [("bot_read", json!({ "bot": "Yardımcı" })), ("bot_chats_read", json!({ "chat": "another" }))] {
        let (failed, said) = tool(&r.s, &key, name, args).await;
        assert!(failed && said.contains("with others"), "{name}: {said}");
    }
    let pressed = async {
        let card = pending(&mut feed).await;
        assert_eq!((card.shown_in.as_ref(), &card.chat), (Some(&r.chat), &between));
        assert_eq!(say(&r.s, Some(ADA), &r.chat, "a1", "başka hesabı kullan").await, 200);
        assert_eq!(r.s.app.hub.card(&card.id).await.unwrap().unwrap().state, protocol::CardState::Pending);
        let yes = json!({ "values": [{ "id": "confirm", "values": ["yes"] }] });
        assert_eq!(ask(&r.s, None, "POST", &format!("/api/cards/{}/answer", card.id), Some(yes)).await.0, 200);
    };
    let ((failed, said), ()) = tokio::join!(tool(&r.s, &key, "bot_update", json!({ "bot": "Muhasebe", "description": "Hesaplar." })), pressed);
    assert!(!failed, "{said}");
    assert_eq!(r.s.app.hub.bot(&r.books).await.unwrap().unwrap().1.description.as_deref(), Some("Hesaplar."));
    r.s.shutdown().await;
}
