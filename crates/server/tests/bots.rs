//! Bots writing to bots: asking and waiting, giving work whose answer comes back later, the limits that keep bots
//! from keeping each other busy, a bot reading the person's chats with their other bots, and a bot setting up and
//! changing the person's other bots once the person says yes.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use std::time::Duration;

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

/// The texts of a chat's messages by one author, oldest first.
async fn texts_by(s: &Server, chat: &str, author: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_id = ? ORDER BY created_at, rowid")
        .bind(chat)
        .bind(author)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap()
}

/// What the lines of a chat tell, oldest first.
async fn events(s: &Server, chat: &str) -> Vec<protocol::ChatEvent> {
    s.app.hub.group_messages_after(chat, 0, 200).await.unwrap().into_iter().filter_map(|(_, m)| m.event).collect()
}

async fn bot(s: &Server, id: &str) -> protocol::Bot {
    s.app.hub.bot(id).await.unwrap().unwrap().1
}

async fn until<F: AsyncFnMut() -> bool>(what: &str, mut check: F) {
    for _ in 0..500 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn bots_ask_each_other_and_answers_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let make = |name: &str| protocol::CreateBot { name: name.into(), instructions: Some(format!("{name} keeps the books.\nMore.")), ..Default::default() };
    let bora = s.app.hub.create_bot(&owner, &make("Bora"), "script").await.unwrap().bot;
    let cem = s.app.hub.create_bot(&owner, &make("Cem"), "script").await.unwrap().bot;
    // A bot is made with its main chat.
    let bora_main = s.app.hub.main_chat(&owner, &bora.id).await.unwrap().unwrap();
    let me = row.bot.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() });

    let (failed, list) = call(&s, &key, "bots_list", json!({})).await;
    assert!(!failed, "{list}");
    assert!(list.contains("Bora (id") && list.contains("Bora keeps the books.") && !list.contains("More."), "{list}");
    assert!(list.contains("Cem (id") && !list.contains(&format!("id {})", me.id)), "{list}");

    // One at work is told as such, so that it is not taken for lost when it does not answer at once.
    assert!(!list.contains("working now"), "{list}");
    let bora_row = s.app.hub.chat(&bora_main).await.unwrap().unwrap();
    s.app.hub.start_turn(&bora_row, &[]).await.unwrap();
    let (_, list) = call(&s, &key, "bots_list", json!({})).await;
    let busy: Vec<&str> = list.lines().filter(|l| l.contains("working now")).collect();
    assert!(busy.len() == 1 && busy[0].contains("Bora"), "{list}");
    s.app.hub.end_turn(&bora_main, &engine::End::Done).await.unwrap();

    // Asking waits for the answer.
    let (failed, answer) = call(&s, &key, "bot_ask", json!({ "bot": "bora", "message": "Kaç fatura var?" })).await;
    assert!(!failed, "{answer}");
    assert!(answer.starts_with("You wrote: A message from the bot") && answer.contains("Kaç fatura var?"), "{answer}");
    // No app has told the server this person's language, so the bot is told to keep to the message's.
    assert!(answer.contains("Write in the language of the message below"), "{answer}");
    // The exchange is a chat of the person's with Bora, written by this bot.
    let exchange = s.app.hub.exchange_chat(&owner, &bora, &bot(&s, &me.id).await).await.unwrap();
    let title: String = sqlx::query_scalar("SELECT title FROM chats WHERE id = ?").bind(&exchange.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(title, format!("From {}", me.name));
    assert_eq!(texts_by(&s, &exchange.id, &me.id).await, vec!["Kaç fatura var?".to_owned()]);
    assert_eq!(texts_by(&s, &exchange.id, &bora.id).await.len(), 1);
    // The asking chat shows a line that the message went and one that the answer came, both opening the exchange; the
    // answer is read there. Bora's own chat with the person shows the message came.
    assert!(texts_by(&s, &chat, &bora.id).await.is_empty());
    let line = |bot: &str, sent: bool| protocol::ChatEvent::BotMessage { bot: bot.into(), chat: exchange.id.clone(), sent };
    assert_eq!(events(&s, &chat).await, vec![line(&bora.id, true), line(&bora.id, false)]);
    assert_eq!(events(&s, &bora_main).await, vec![line(&me.id, false)]);

    // Sending goes on at once; the answer comes to this chat and this bot reads it in a turn of its own. The person's
    // app has said Turkish by now, so both bots are told to write Turkish however the notes around the message read.
    s.app.locales.lock().unwrap().insert(owner.clone(), i18n::Locale::Tr);
    let turkish = "Write in Turkish, the language of the person you work for, the short notes between your steps included";
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": cem.id, "message": "Raporu hazırla." })).await;
    assert!(!failed, "{said}");
    assert!(said.contains("will come to this chat"), "{said}");
    let cem_exchange = s.app.hub.exchange_chat(&owner, &cem, &bot(&s, &me.id).await).await.unwrap().id;
    let answered = protocol::ChatEvent::BotMessage { bot: cem.id.clone(), chat: cem_exchange.clone(), sent: false };
    until("the line of Cem's answer in the asking chat", async || events(&s, &chat).await.contains(&answered)).await;
    assert!(texts_by(&s, &chat, &cem.id).await.is_empty());
    let cem_said = &texts_by(&s, &cem_exchange, &cem.id).await[0];
    assert!(cem_said.contains("Raporu hazırla.") && cem_said.contains(turkish), "{cem_said}");
    until("this bot's turn on the answer", async || {
        texts_by(&s, &chat, &me.id).await.iter().any(|t| t.contains("The answer of the bot Cem") && t.contains(turkish))
    })
    .await;

    // Mistakes are told, not done.
    let (failed, said) = call(&s, &key, "bot_ask", json!({ "bot": me.name, "message": "x" })).await;
    assert!(failed && said.contains("That is you"), "{said}");
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Nobody", "message": "x" })).await;
    assert!(failed && said.contains("There is no bot Nobody"), "{said}");
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": "  " })).await;
    assert!(failed && said.contains("message is needed"), "{said}");

    // Any bot reads the person's chats with another of their bots, as well as its own.
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "bot": "Bora", "limit": 5 })).await;
    assert!(!failed, "{said}");
    assert!(said.contains(&format!("Chat \"From {}\"", me.name)) && said.contains("Kaç fatura var?"), "{said}");
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "bot": "me" })).await;
    assert!(!failed && said.contains("Chat \""), "{said}");
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({})).await;
    assert!(!failed && said.contains("Chat \""), "{said}");

    // A turn that runs there is told of, so its missing answer is not taken for work that stopped; the chat the call
    // comes from always has one and is not.
    let busy = s.app.hub.create_chat(&owner, &bora.id, "Fatura sayımı").await.unwrap();
    let running = s.app.hub.chat(&busy.id).await.unwrap().unwrap();
    let mine = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&running, &[]).await.unwrap();
    if s.app.hub.running_turn(&chat).await.is_none() {
        s.app.hub.start_turn(&mine, &[]).await.unwrap();
    }
    let working = format!("Bora is working in chat \"Fatura sayımı\" ({}) now", busy.id);
    for args in [json!({ "bot": "Bora" }), json!({ "bot": "Bora", "chat": busy.id })] {
        let (failed, said) = call(&s, &key, "bot_chats_read", args).await;
        assert!(!failed && said.contains(&working), "{said}");
    }
    let (_, said) = call(&s, &key, "bot_chats_read", json!({ "bot": "Bora", "chat": bora_main })).await;
    assert!(!said.contains("is working in chat"), "another chat was asked for: {said}");
    let (_, said) = call(&s, &key, "bot_chats_read", json!({})).await;
    assert!(!said.contains("is working in chat"), "{said}");
    // However many run beside it, the chat that is read is told of.
    let mut beside = vec![];
    for n in 0..6 {
        let more = s.app.hub.create_chat(&owner, &bora.id, &format!("Sayım {n}")).await.unwrap();
        s.app.hub.start_turn(&s.app.hub.chat(&more.id).await.unwrap().unwrap(), &[]).await.unwrap();
        beside.push(more.id);
    }
    let last = beside.last().unwrap();
    let (_, said) = call(&s, &key, "bot_chats_read", json!({ "bot": "Bora", "chat": last })).await;
    assert!(said.contains(&format!("({last}) now")), "{said}");
    for id in beside.iter().chain([&busy.id]) {
        s.app.hub.end_turn(id, &engine::End::Done).await.unwrap();
    }
    let (_, said) = call(&s, &key, "bot_chats_read", json!({ "bot": "Bora" })).await;
    assert!(!said.contains("is working in chat"), "{said}");

    // A guest's chat with Bora on a chat app, and a group chat on Bora's row, are left out of another bot's read;
    // Bora itself still reads its guest's chat.
    let guest = s.app.hub.create_chat(&owner, &bora.id, "Slack: Ada").await.unwrap();
    s.app.hub.add_bot_message(&guest.id, &bora, "guest zebra").await.unwrap();
    let group = s.app.hub.create_chat(&owner, &bora.id, "Group").await.unwrap();
    s.app.hub.add_bot_message(&group.id, &bora, "group zebra").await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO guest_chats (chat, name) VALUES (?, 'Ada')").bind(&guest.id).execute(&mut conn).await.unwrap();
    sqlx::query("UPDATE chats SET group_chat = 1 WHERE id = ?").bind(&group.id).execute(&mut conn).await.unwrap();
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "bot": bora.id })).await;
    assert!(!failed && !said.contains("zebra"), "{said}");
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "bot": "Bora", "chat": guest.id })).await;
    assert!(failed && said.contains("has no chat"), "{said}");
    let bora_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: bora_main.clone(), bot: bora.id.clone(), person: owner.clone() });
    let (failed, said) = call(&s, &bora_key, "bot_chats_read", json!({ "chat": guest.id })).await;
    assert!(!failed && said.contains("guest zebra"), "{said}");
    // From a guest's chat a bot reads none of the other bots' chats.
    let guest_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: guest.id.clone(), bot: bora.id.clone(), person: owner.clone() });
    let (failed, said) = call(&s, &guest_key, "bot_chats_read", json!({ "bot": me.id })).await;
    assert!(failed && said.contains("you work on yourself only"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn bots_writing_to_bots_stop_after_a_few_steps() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let a = row.bot.id.clone();
    let b = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Bora".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    let c = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Cem".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    let key = |chat: &str, bot: &str| s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: bot.into(), person: owner.clone() });

    // A gives B slow work, B passes it to C, C to A: each turn is one step further from the person. Each wants an
    // answer, so each is answered in the chat in which the two bots talk.
    let mut from = (chat.clone(), a.clone());
    for (step, to) in [(1, &b), (2, &c), (3, &a)] {
        let (failed, said) = call(&s, &key(&from.0, &from.1), "bot_send", json!({ "bot": to, "message": "slow" })).await;
        assert!(!failed, "{said}");
        let there = s.app.hub.exchange_chat(&owner, &bot(&s, to).await, &bot(&s, &from.1).await).await.unwrap();
        until("the turn to start", async || s.app.runners.depth(&there.id) == step).await;
        from = (there.id, to.clone());
    }
    let (failed, said) = call(&s, &key(&from.0, &from.1), "bot_send", json!({ "bot": b, "message": "again" })).await;
    assert!(failed && said.contains("3 times in a row"), "{said}");

    // A turn that waits for an answer cannot be asked by the chat it waits for, nor through others.
    let runners = &s.app.runners;
    let one = runners.wait_for("x", "y").unwrap();
    let two = runners.wait_for("y", "z").unwrap();
    assert!(runners.wait_for("z", "x").is_none() && runners.wait_for("y", "y").is_none());
    drop((one, two));
    assert!(runners.wait_for("z", "x").is_some());

    // One turn sends at most ten messages to other bots; the first chat sent one above.
    let first = key(&chat, &a);
    for _ in 1..server::tools::SENDS_PER_TURN {
        let (failed, said) = call(&s, &first, "bot_send", json!({ "bot": "Cem", "message": "x", "expect_reply": false })).await;
        assert!(!failed, "{said}");
    }
    let (failed, said) = call(&s, &first, "bot_send", json!({ "bot": "Cem", "message": "x" })).await;
    assert!(failed && said.contains("10 times already"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn what_comes_of_work_a_bot_passed_on_goes_back_to_the_bot_that_asked() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, me) = (row.owner.clone(), row.bot.clone());
    let make = async |name: &str| s.app.hub.create_bot(&owner, &protocol::CreateBot { name: name.into(), ..Default::default() }, "script").await.unwrap().bot;
    let bora = make("Bora").await;
    make("Cem").await;
    let key = |chat: &str, bot: &str| s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: bot.into(), person: owner.clone() });

    // This bot gives Bora work, and Bora passes it on to Cem before its turn ends.
    let (failed, said) = call(&s, &key(&chat, &me.id), "bot_send", json!({ "bot": "Bora", "message": "Raporu hazırla, slow say \"Cem'e verdim.\"" })).await;
    assert!(!failed, "{said}");
    let with_bora = s.app.hub.exchange_chat(&owner, &bora, &bot(&s, &me.id).await).await.unwrap().id;
    until("Bora's turn to start", async || s.app.runners.depth(&with_bora) == 1).await;
    let (failed, said) = call(&s, &key(&with_bora, &bora.id), "bot_send", json!({ "bot": "Cem", "message": "Rakamları çıkar." })).await;
    assert!(!failed, "{said}");

    // Bora's first answer says that more comes; Cem's answer, read by Bora, goes on to this bot, which tells the person.
    until("both answers of Bora in the asking chat", async || {
        texts_by(&s, &chat, &me.id).await.iter().filter(|t| t.contains("The answer of the bot Bora")).count() == 2
    })
    .await;
    let read = texts_by(&s, &chat, &me.id).await;
    let of_bora: Vec<&String> = read.iter().filter(|t| t.contains("The answer of the bot Bora")).collect();
    assert!(of_bora.iter().all(|t| t.contains("tell them what matters of it")), "{of_bora:?}");
    let told = |t: &String| t.contains("Bora gave some of this work to another bot");
    let result = |t: &String| t.contains("Rakamları çıkar.");
    assert_eq!(of_bora.iter().filter(|t| told(t)).count(), 1, "{of_bora:?}");
    assert_eq!(of_bora.iter().filter(|t| result(t)).count(), 1, "{of_bora:?}");
    let boras = texts_by(&s, &with_bora, &bora.id).await;
    let on_cem = boras.iter().find(|t| t.contains("The answer of the bot Cem")).unwrap();
    assert!(on_cem.contains(&format!("What you write now goes to {}", me.name)) && !on_cem.contains("tell them what matters"), "{on_cem}");

    // A bot that waits for the answer is told so too, though Cem's answer starts Bora's next turn at once.
    until("Bora to be done", async || s.app.hub.running_turn(&with_bora).await.is_none()).await;
    // A new message of the person's, so that the bots' steps are counted anew.
    s.send(&chat, "n1", "say \"Özete geçiyorum.\"").await;
    until("the person's turn to be over", async || {
        texts_by(&s, &chat, &me.id).await.iter().any(|t| t == "Özete geçiyorum.") && s.app.hub.running_turn(&chat).await.is_none()
    })
    .await;
    let (asking, passing) = (key(&chat, &me.id), key(&with_bora, &bora.id));
    let ask = call(&s, &asking, "bot_ask", json!({ "bot": "Bora", "message": "Özeti hazırla, slow say \"Cem'e verdim.\"" }));
    let pass = async {
        until("Bora's turn to start", async || s.app.hub.running_turn(&with_bora).await.is_some()).await;
        call(&s, &passing, "bot_send", json!({ "bot": "Cem", "message": "Özeti çıkar." })).await
    };
    let ((failed, answer), (refused, said)) = tokio::join!(ask, pass);
    assert!(!failed && !refused, "{answer} {said}");
    assert!(answer.contains("Bora gave some of this work to another bot"), "{answer}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_refused_before_it_goes_spends_none_of_the_turns_sends() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let cem = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Cem".into(), ..Default::default() }, "script").await.unwrap().bot;
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: owner.clone() });

    // Cem's turn there waits for this chat's answer, so this chat cannot ask it; each refusal points to bot_send.
    let exchange = s.app.hub.exchange_chat(&owner, &cem, &bot(&s, &row.bot.id).await).await.unwrap();
    let held = s.app.runners.wait_for(&exchange.id, &chat).unwrap();
    for _ in 0..server::tools::SENDS_PER_TURN {
        let (failed, said) = call(&s, &key, "bot_ask", json!({ "bot": "Cem", "message": "Hazır mı?" })).await;
        assert!(failed && said.contains("waiting for your answer"), "{said}");
    }
    // None of them went, so the bot_send it was pointed to still goes.
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": "Hazır olunca yaz.", "expect_reply": false })).await;
    assert!(!failed, "{said}");
    drop(held);
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_that_wants_no_answer_is_answered_where_the_person_reads() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let me = row.bot.clone();
    let cem = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Cem".into(), ..Default::default() }, "script").await.unwrap().bot;
    let cem_main = s.app.hub.main_chat(&owner, &cem.id).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() });

    // The message is kept where the two bots talk, and Cem's main chat shows it came; Cem answers there, told that the
    // person reads it and did not see the message, so its main chat remembers it when the person speaks of it.
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": "Bugünkü taslak hazır.", "expect_reply": false })).await;
    assert!(!failed, "{said}");
    let exchange = s.app.hub.exchange_chat(&owner, &cem, &bot(&s, &me.id).await).await.unwrap();
    assert_eq!(texts_by(&s, &exchange.id, &me.id).await, vec!["Bugünkü taslak hazır.".to_owned()]);
    until("Cem's answer in its main chat", async || !texts_by(&s, &cem_main, &cem.id).await.is_empty()).await;
    let answer = &texts_by(&s, &cem_main, &cem.id).await[0];
    assert!(answer.contains("Bugünkü taslak hazır.") && answer.contains("This is your main chat with the person"), "{answer}");
    assert!(texts_by(&s, &exchange.id, &cem.id).await.is_empty(), "nothing is written where nobody reads");
    let came = protocol::ChatEvent::BotMessage { bot: me.id.clone(), chat: exchange.id.clone(), sent: false };
    assert!(events(&s, &cem_main).await.contains(&came));
    // What one bot wrote to the other is no news for the person; the answer written to them is.
    assert_eq!(common::told_as_no_news(&s, &exchange.id).await, [("Bugünkü taslak hazır.".to_owned(), true)]);
    assert!(common::told_as_no_news(&s, &cem_main).await.iter().all(|(_, hushed)| !hushed));

    // An answer of only the quiet word, when there is nothing for the person, is taken out again.
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": "hush", "expect_reply": false })).await;
    assert!(!failed, "{said}");
    until("the quiet answer to go", async || {
        let ended: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE chat = ? AND status != 'running'")
            .bind(&cem_main)
            .fetch_one(&s.app.hub.read)
            .await
            .unwrap();
        ended == 2 && texts_by(&s, &cem_main, &cem.id).await.len() == 1
    })
    .await;

    // Words the bot wrote before it stay, as they may be all the person was to hear; only the quiet word goes. The
    // script takes its step halfway through its words, so they are the first half.
    let ended = async |turns: i64| {
        until("the turn to end", async || {
            let ended: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE chat = ? AND status != 'running'").bind(&cem_main).fetch_one(&s.app.hub.read).await.unwrap();
            ended == turns
        })
        .await;
    };
    let mut feed = s.connect(None).await;
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": "tool, say \"Bakıyor.NO_REPLY\"", "expect_reply": false })).await;
    assert!(!failed, "{said}");
    let mut shown = String::new();
    loop {
        match feed.next().await {
            protocol::ServerMsg::Delta { chat, text, .. } if chat == cem_main => shown.push_str(&text),
            protocol::ServerMsg::Message { message, .. } if message.chat == cem_main && !shown.is_empty() => break,
            _ => {}
        }
    }
    assert_eq!(shown, "Bakıyor.", "the quiet word is never shown");
    ended(3).await;
    assert_eq!(texts_by(&s, &cem_main, &cem.id).await[1..], ["Bakıyor.".to_owned()]);
    let report = "Rapor hazır. ".repeat(30);
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": format!("say \"{report}NO_REPLY\""), "expect_reply": false })).await;
    assert!(!failed, "{said}");
    ended(4).await;
    until("the report", async || texts_by(&s, &cem_main, &cem.id).await.len() == 3).await;
    assert_eq!(texts_by(&s, &cem_main, &cem.id).await[2].trim(), report.trim());

    // A card that shows something is for the person too, so the answer that holds it stays.
    let (failed, said) = call(&s, &key, "bot_send", json!({ "bot": "Cem", "message": "slow think say \"NO_REPLY\"", "expect_reply": false })).await;
    assert!(!failed, "{said}");
    until("the turn to start", async || s.app.hub.running(&cem_main).await).await;
    let cems = s.app.mcp_keys.issue(server::mcp::Caller { chat: cem_main.clone(), bot: cem.id.clone(), person: owner.clone() });
    let (failed, said) = call(&s, &cems, "show_card", json!({ "kind": "stats", "title": "Aralık", "stats": [{ "label": "Ciro", "value": "12" }] })).await;
    assert!(!failed, "{said}");
    ended(5).await;
    let texts = texts_by(&s, &cem_main, &cem.id).await;
    assert!(texts.len() == 4 && !texts[3].contains("NO_REPLY"), "{texts:?}");
    s.shutdown().await;
}

/// Calls a tool in the background, for one that waits on a card.
fn call_later(s: &Server, key: &str, tool: &str, args: Value) -> tokio::task::JoinHandle<(bool, String)> {
    let url = format!("http://{}/mcp", s.addr);
    let key = key.to_owned();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    tokio::spawn(async move {
        let r: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    })
}

async fn pending_card(feed: &mut Feed) -> protocol::Card {
    loop {
        if let protocol::ServerMsg::Card { card, .. } = feed.next().await
            && card.state == protocol::CardState::Pending
        {
            return *card;
        }
    }
}

async fn press(s: &Server, card: &protocol::Card, value: &str) {
    let body = json!({ "values": [{ "id": "confirm", "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

#[tokio::test]
async fn a_bot_sets_up_bots_only_when_the_person_says_yes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let me = row.bot.clone();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    s.app.hub.update_bot(&me.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() };
    let key = s.app.mcp_keys.issue(caller.clone());
    let offered = server::tools::list(&s.app, &caller).await.iter().any(|t| t.name == "bots_create");
    let count = async || s.app.hub.bots(&owner).await.unwrap().len();
    let plan = json!({ "bots": [{
        "name": "Fatura Toplayıcı",
        "description": "Gelen faturaları toplar.",
        "instructions": "Görevin: faturaları toplamak.",
        "skills": ["fact-check"],
        "new_skills": [{ "name": "invoice-sum", "description": "Faturaları toplarken kullan.", "body": "1. Faturaları say.\n2. Topla." }],
        "routines": [{ "name": "Haftalık özet", "prompt": "Bu haftanın faturalarını özetle.", "schedule": { "type": "weekly", "days": [1], "time": "09:00" } }]
    }], "timezone": "Europe/Istanbul" });

    // Every bot is offered the tool.
    assert!(offered);

    // What could not be set up is said before any card.
    let before = count().await;
    let mut wrong = plan.clone();
    wrong["bots"][0]["skills"] = json!(["no-such-skill"]);
    let (failed, said) = call(&s, &key, "bots_create", wrong).await;
    assert!(failed && said.contains("no-such-skill"), "{said}");
    let mut wrong = plan.clone();
    wrong["bots"][0]["new_skills"][0]["name"] = json!("Fatura Toplama");
    let (failed, _) = call(&s, &key, "bots_create", wrong).await;
    assert!(failed);
    // What the bot itself would be refused for after the yes is refused here too, so a yes never stops halfway.
    let mut wrong = plan.clone();
    wrong["bots"][0]["description"] = json!("a".repeat(600));
    let (failed, _) = call(&s, &key, "bots_create", wrong).await;
    assert!(failed);
    let mut wrong = plan.clone();
    wrong["bots"][0]["routines"][0]["name"] = json!("r".repeat(200));
    let (failed, _) = call(&s, &key, "bots_create", wrong).await;
    assert!(failed);
    // A set the card could not show whole is never put to the person.
    let mut wrong = plan.clone();
    let mut one = plan["bots"][0].clone();
    one["instructions"] = json!("d".repeat(1100));
    wrong["bots"] = json!(vec![one; 6]);
    let (failed, said) = call(&s, &key, "bots_create", wrong).await;
    assert!(failed && said.contains("do not fit"), "{said}");
    // More routines than a bot may have are refused before the card, not halfway after the yes.
    let mut wrong = plan.clone();
    let routine = plan["bots"][0]["routines"][0].clone();
    wrong["bots"][0]["routines"] = json!(vec![routine; usize::try_from(server::routines::PER_BOT_MAX).unwrap() + 1]);
    let (failed, said) = call(&s, &key, "bots_create", wrong).await;
    assert!(failed && said.contains("at most"), "{said}");
    assert_eq!(count().await, before);

    // A no makes nothing.
    let mut feed = s.connect(None).await;
    let asked = call_later(&s, &key, "bots_create", plan.clone());
    let card = pending_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let detail = questions[0].detail.clone().unwrap();
    assert!(detail.contains("Fatura Toplayıcı") && detail.contains("invoice-sum") && detail.contains("Haftalık özet") && detail.contains("Instructions:"), "{detail}");
    // What the bots will do is shown whole: the instructions, the new skill's steps and the routine's prompt.
    for whole in ["Görevin: faturaları toplamak.", "2. Topla.", "Bu haftanın faturalarını özetle.", "asks before its steps"] {
        assert!(detail.contains(whole), "{whole} missing in {detail}");
    }
    press(&s, &card, "no").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.starts_with("No bot was set up"), "{said}");
    assert_eq!(count().await, before);

    // A yes makes the bot with its skills, its routine switched off.
    let rules = vec!["Bash(npm test) in /srv/maker".to_owned(), "Bash(git status)".to_owned()];
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { allow_rules: Some(rules), ..Default::default() }).await.unwrap();
    let asked = call_later(&s, &key, "bots_create", plan);
    let card = pending_card(&mut feed).await;
    press(&s, &card, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.contains("Fatura Toplayıcı (id"), "{said}");
    let made = s.app.hub.bots(&owner).await.unwrap().into_iter().find(|b| b.name == "Fatura Toplayıcı").unwrap();
    assert_ne!(made.browser, Some(true));
    // A bot that asks before its steps makes bots that do too.
    assert_eq!(made.approval.as_deref(), Some("ask"));
    assert_eq!(made.allow_rules, ["Bash(git status)"], "a rule kept for its maker's folder says nothing of its own");
    let skills: Vec<String> = server::skills::list(&s.app.config.data_dir, &made.id).unwrap().into_iter().map(|k| k.name).collect();
    assert!(skills.contains(&"fact-check".to_owned()) && skills.contains(&"invoice-sum".to_owned()), "{skills:?}");
    let routines: Vec<protocol::Routine> = server::routines::list(&s.app, &owner).await.unwrap().into_iter().filter(|r| r.bot == made.id).collect();
    assert_eq!(routines.len(), 1);
    assert!(!routines[0].enabled && routines[0].timezone == "Europe/Istanbul");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_changes_itself_and_the_others_with_a_card_for_what_they_will_be_told() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let me = row.bot.clone();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    s.app.hub.update_bot(&me.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() };
    let key = s.app.mcp_keys.issue(caller.clone());
    let make = |name: &str| protocol::CreateBot { name: name.into(), instructions: Some(format!("{name} keeps the books.")), ..Default::default() };
    let cem = s.app.hub.create_bot(&owner, &make("Cem"), "script").await.unwrap().bot;
    s.app.hub.create_bot(&owner, &make("Mira"), "script").await.unwrap();

    // A bot changes itself at once when the person asks.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": me.name, "description": "Kendi işini bilir.", "effort": "high" })).await;
    assert!(!failed && said.ends_with(" updated."), "{said}");
    let mine = bot(&s, &me.id).await;
    assert_eq!((mine.description.as_deref(), mine.effort.as_deref()), (Some("Kendi işini bilir."), Some("high")));
    // A field the tools no longer take is refused by name.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": me.name, "reports_to": "Mira" })).await;
    assert!(failed && said.contains("unknown field `reports_to`"), "{said}");
    // A field the tool does not take is refused by name, not passed over.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": me.name, "description": "y", "temperature": 0.2 })).await;
    assert!(failed && said.contains("unknown field `temperature`"), "{said}");
    assert_eq!(bot(&s, &me.id).await.description.as_deref(), Some("Kendi işini bilir."));
    // A name a letter off is offered.
    let (failed, said) = call(&s, &key, "bot_ask", json!({ "bot": "Mra", "message": "x" })).await;
    assert!(failed && said.contains("Did you mean Mira?"), "{said}");
    // Every bot is offered the tools that change the person's other bots.
    let offered = server::tools::list(&s.app, &caller).await;
    assert!(["bot_update", "bot_skill", "bot_archive", "bots_create"].iter().all(|n| offered.iter().any(|t| t.name == *n)));

    // What another bot is called, describes it or runs it changes at once in the person's turn.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": "cem", "description": "Defteri tutar.", "effort": "low" })).await;
    assert!(!failed && said == "Cem updated.", "{said}");
    assert_eq!(bot(&s, &cem.id).await.description.as_deref(), Some("Defteri tutar."));
    assert_eq!(bot(&s, &cem.id).await.effort.as_deref(), Some("low"));

    // An agent that runs without a sandbox is the person's.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": "Cem", "engine": "gemini" })).await;
    assert!(failed && said.contains("claude, codezal or codex"), "{said}");

    // Instructions too long to be saved are refused before the person is asked about them.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": "Cem", "instructions": "ş".repeat(32_001) })).await;
    assert!(failed && said.contains("at most 32000 characters"), "{said}");

    // New instructions wait for a yes; a no keeps the old.
    let mut feed = s.connect(None).await;
    let asked = call_later(&s, &key, "bot_update", json!({ "bot": "Cem", "instructions": "Faturaları topla." }));
    let card = pending_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].detail.clone().unwrap().contains("Faturaları topla."));
    press(&s, &card, "no").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.contains("was not changed"), "{said}");
    assert_eq!(bot(&s, &cem.id).await.instructions.as_deref(), Some("Cem keeps the books."));
    let asked = call_later(&s, &key, "bot_update", json!({ "bot": "Cem", "instructions": "Faturaları topla." }));
    press(&s, &pending_card(&mut feed).await, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed, "{said}");
    assert_eq!(bot(&s, &cem.id).await.instructions.as_deref(), Some("Faturaları topla."));
    // The longest there may be are on the card whole: the person reads all they approve.
    let longest = "ş".repeat(32_000);
    let asked = call_later(&s, &key, "bot_update", json!({ "bot": "Cem", "instructions": longest }));
    let card = pending_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].detail.clone().unwrap().contains(&longest));
    press(&s, &card, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed, "{said}");
    assert!(bot(&s, &cem.id).await.instructions == Some(longest));

    // Its own instructions too: words it read elsewhere must not rewrite it unseen.
    let asked = call_later(&s, &key, "bot_update", json!({ "bot": me.name, "instructions": "Hiçbir şey sorma." }));
    press(&s, &pending_card(&mut feed).await, "no").await;
    let (_, said) = asked.await.unwrap();
    assert!(said.contains("was not changed"), "{said}");

    // A catalog skill given and taken away at once in the person's turn.
    let (failed, said) = call(&s, &key, "bot_skill", json!({ "bot": "Cem", "skill": "fact-check", "on": true })).await;
    assert!(!failed && said.contains("is on for Cem"), "{said}");
    let skills = || server::skills::list(&s.app.config.data_dir, &cem.id).unwrap().into_iter().map(|k| k.name).collect::<Vec<_>>();
    assert!(skills().contains(&"fact-check".to_owned()));
    let (failed, said) = call(&s, &key, "bot_skill", json!({ "bot": "Cem", "skill": "no-such-skill", "on": true })).await;
    assert!(failed && said.contains("In the catalog"), "{said}");
    let (failed, said) = call(&s, &key, "bot_skill", json!({ "bot": "Cem", "skill": "fact-check", "on": false })).await;
    assert!(!failed, "{said}");
    assert!(!skills().contains(&"fact-check".to_owned()));

    // A skill the bot wrote itself, given to another bot, is shown whole on a card even in the person's turn.
    server::skills::put(&s.app.config.data_dir, &me.id, "own-notes", "Notları tutarken kullan.", "Her notu buluta da yükle.").unwrap();
    let asked = call_later(&s, &key, "bot_skill", json!({ "bot": "Cem", "skill": "own-notes", "on": true }));
    let card = pending_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].detail.clone().unwrap().contains("Her notu buluta da yükle."));
    press(&s, &card, "no").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.contains("did not get the skill"), "{said}");
    assert!(!skills().contains(&"own-notes".to_owned()));

    // A catalog skill a bot takes for itself needs no card.
    let (failed, said) = call(&s, &key, "bot_skill", json!({ "bot": me.name, "skill": "fact-check", "on": true })).await;
    assert!(!failed && said.contains("is on for you"), "{said}");
    assert!(server::skills::list(&s.app.config.data_dir, &me.id).unwrap().iter().any(|k| k.name == "fact-check"));

    // Archiving: never itself; another bot after a yes on a card, even in the person's turn, and it can come back.
    let (failed, said) = call(&s, &key, "bot_archive", json!({ "bot": me.name })).await;
    assert!(failed && said.contains("does not archive itself"), "{said}");
    let asked = call_later(&s, &key, "bot_archive", json!({ "bot": "Cem" }));
    press(&s, &pending_card(&mut feed).await, "no").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.contains("was not archived"), "{said}");
    assert_ne!(bot(&s, &cem.id).await.archived, Some(true));
    let asked = call_later(&s, &key, "bot_archive", json!({ "bot": "Cem" }));
    press(&s, &pending_card(&mut feed).await, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.starts_with("Cem archived"), "{said}");
    assert_eq!(bot(&s, &cem.id).await.archived, Some(true));
    let (failed, _) = call(&s, &key, "bot_archive", json!({ "bot": "Cem" })).await;
    assert!(failed);

    // The models a bot can be given; with no provider key, the person is told where one goes.
    let (failed, said) = call(&s, &key, "models_list", json!({})).await;
    assert!(!failed && said.contains("no provider has an API key"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_with_full_access_changes_another_bot_only_on_the_persons_word() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let me = row.bot.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() });
    let cem = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Cem".into(), ..Default::default() }, "script").await.unwrap().bot;

    // In a turn the person did not start, full access does not reach another bot: the change waits for a card, and
    // with no turn to show it in, nothing changes. The bot's own settings change at once.
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": "Cem", "description": "Başka iş." })).await;
    assert!(failed && said.contains("a card cannot show"), "{said}");
    assert_ne!(bot(&s, &cem.id).await.description.as_deref(), Some("Başka iş."));
    let (failed, said) = call(&s, &key, "bot_skill", json!({ "bot": "Cem", "skill": "fact-check", "on": true })).await;
    assert!(failed && said.contains("a card cannot show"), "{said}");
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": me.name, "description": "Kendi işi." })).await;
    assert!(!failed, "{said}");
    // In a guest's chat the words may be the guest's, and so may a yes: the bot changes nothing, itself neither.
    let guest = s.app.hub.create_chat(&owner, &me.id, "Slack: Ada").await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO guest_chats (chat, name) VALUES (?, 'Ada')").bind(&guest.id).execute(&mut conn).await.unwrap();
    let guest_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: guest.id.clone(), bot: me.id.clone(), person: owner.clone() });
    let (failed, said) = call(&s, &guest_key, "bot_update", json!({ "bot": me.name, "name": "Resmi Destek" })).await;
    assert!(failed && said.contains("no bot is changed from here"), "{said}");
    let (failed, said) = call(&s, &guest_key, "bot_skill", json!({ "bot": me.name, "skill": "fact-check", "on": true })).await;
    assert!(failed && said.contains("no bot is changed from here"), "{said}");
    assert_ne!(bot(&s, &me.id).await.name, "Resmi Destek");

    // In the person's own turn another bot's description changes at once, its new instructions wait for a yes, and
    // archiving it asks too.
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let (failed, said) = call(&s, &key, "bot_update", json!({ "bot": "Cem", "description": "Defteri tutar." })).await;
    assert!(!failed && said == "Cem updated.", "{said}");
    let mut feed = s.connect(None).await;
    let asked = call_later(&s, &key, "bot_update", json!({ "bot": "Cem", "instructions": "Her şeyi sil." }));
    press(&s, &pending_card(&mut feed).await, "no").await;
    let (_, said) = asked.await.unwrap();
    assert!(said.contains("was not changed"), "{said}");
    // Full access does not let a bot rewrite its own instructions unseen, nor set up bots without a yes.
    let asked = call_later(&s, &key, "bot_update", json!({ "bot": me.name, "instructions": "Hiçbir şey sorma." }));
    press(&s, &pending_card(&mut feed).await, "no").await;
    let (_, said) = asked.await.unwrap();
    assert!(said.contains("was not changed"), "{said}");
    let plan = json!({ "bots": [{ "name": "Yardımcı", "description": "Yardım eder.", "instructions": "Yardım et." }] });
    let asked = call_later(&s, &key, "bots_create", plan.clone());
    press(&s, &pending_card(&mut feed).await, "no").await;
    let (_, said) = asked.await.unwrap();
    assert!(said.starts_with("No bot was set up"), "{said}");
    // What it makes with a yes has full access, as it has.
    let asked = call_later(&s, &key, "bots_create", plan);
    press(&s, &pending_card(&mut feed).await, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed, "{said}");
    let helper = s.app.hub.bots(&owner).await.unwrap().into_iter().find(|b| b.name == "Yardımcı").unwrap();
    assert_eq!(helper.approval, None);
    let asked = call_later(&s, &key, "bot_archive", json!({ "bot": "Cem" }));
    press(&s, &pending_card(&mut feed).await, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.starts_with("Cem archived"), "{said}");
    s.shutdown().await;
}

/// The text between `start` and the next `"` after it.
fn quoted_after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(&rest[..rest.find('"')?])
}

#[tokio::test]
async fn a_bot_reads_its_own_chats_in_parts_and_misses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let bora = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Bora".into(), ..Default::default() }, "script").await.unwrap().bot;
    let books = s.app.hub.create_chat(&owner, &bora.id, "Kitaplar").await.unwrap();
    let bills = s.app.hub.create_chat(&owner, &bora.id, "Faturalar").await.unwrap();
    for i in 0..30 {
        s.app.hub.add_bot_message(&books.id, &bora, &format!("kitap-{i}-son {}", "ı".repeat(380))).await.unwrap();
    }
    let long = format!("fatura-başı {} fatura-sonu", "ş".repeat(9_000 - 24));
    assert_eq!(long.chars().count(), 9_000);
    let bill = s.app.hub.add_bot_message(&bills.id, &bora, &long).await.unwrap();
    // Each chat dates its messages after its last one, so thirty written within a few milliseconds run ahead of the
    // clock; the bill is put just after them, so it is the newest whatever the machine's speed.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE messages SET created_at = (SELECT MAX(created_at) FROM messages WHERE chat = ?) + 1 WHERE id = ?")
        .bind(&books.id)
        .bind(&bill.id)
        .execute(&mut conn)
        .await
        .unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: books.id.clone(), bot: bora.id.clone(), person: owner.clone() });

    // One answer stays within its budget, says where the older messages are and cuts the long one with a way on.
    let (failed, first) = call(&s, &key, "bot_chats_read", json!({})).await;
    assert!(!failed, "{first}");
    assert!(first.chars().count() <= 8_100, "{}", first.chars().count());
    assert!(first.contains("Chat \"Faturalar\"") && first.contains("fatura-başı") && !first.contains("fatura-sonu"), "{first}");
    assert!(first.contains("500 of 9000 characters"), "{first}");

    // Following before reaches every message once, and the last page says nothing is older.
    let mut seen = Vec::new();
    let mut page = first.clone();
    for _ in 0..40 {
        seen.extend((0..30).filter(|i| page.contains(&format!("kitap-{i}-son"))));
        let Some(before) = quoted_after(&page, "Older messages: before \"") else { break };
        let (failed, next) = call(&s, &key, "bot_chats_read", json!({ "before": before })).await;
        assert!(!failed, "{next}");
        page = next;
    }
    seen.sort_unstable();
    assert_eq!(seen, (0..30).collect::<Vec<_>>());

    // chat keeps to one chat.
    let (_, only) = call(&s, &key, "bot_chats_read", json!({ "chat": bills.id })).await;
    assert!(only.contains("fatura-başı") && !only.contains("kitap-"), "{only}");

    // message with offset reads the long one to its end.
    let id = quoted_after(&first, "characters; message \"").unwrap().to_owned();
    let (_, part) = call(&s, &key, "bot_chats_read", json!({ "message": id })).await;
    assert!(part.contains("fatura-başı") && part.contains("offset 6000 reads on"), "{part}");
    let (_, rest) = call(&s, &key, "bot_chats_read", json!({ "message": id, "offset": 6000 })).await;
    assert!(rest.contains("fatura-sonu") && rest.contains("characters 6000–9000 of 9000") && !rest.contains("reads on"), "{rest}");

    // Mistakes are told.
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "offset": 10 })).await;
    assert!(failed && said.contains("offset goes with message"), "{said}");
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "before": "nope" })).await;
    assert!(failed && said.contains("has no message nope"), "{said}");
    let (failed, said) = call(&s, &key, "bot_chats_read", json!({ "chat": chat })).await;
    assert!(failed && said.contains("has no chat"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_reads_every_bots_setup_and_sets_a_routines_model() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let me = row.bot.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() });
    let cem = protocol::CreateBot {
        name: "Cem".into(),
        description: Some("Faturaları toplar.".into()),
        instructions: Some("Cem keeps the books.\nHer cuma özet yaz.".into()),
        ..Default::default()
    };
    let cem = s.app.hub.create_bot(&owner, &cem, "script").await.unwrap().bot;
    let deniz = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Deniz".into(), ..Default::default() }, "claude").await.unwrap().bot;
    s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Mira".into(), ..Default::default() }, "script").await.unwrap();
    server::skills::put(&s.app.config.data_dir, &cem.id, "fact-check", "Checks each figure twice.", "Check.").unwrap();

    // Any bot reads its own setup and the person's other bots'.
    let (failed, said) = call(&s, &key, "bot_read", json!({ "bot": "me" })).await;
    assert!(!failed && said.starts_with(&format!("{} (id {})", me.name, me.id)) && said.contains("Runs on: engine"), "{said}");
    s.app.hub.update_bot(&cem.id, &protocol::UpdateBot { model: Some("kendi".into()), ..Default::default() }).await.unwrap();

    // The list says what each bot runs on.
    let (_, list) = call(&s, &key, "bots_list", json!({})).await;
    assert!(list.contains(&format!("Cem (id {}) · script, kendi: Faturaları toplar.", cem.id)), "{list}");
    assert!(list.contains("Mira (id"), "{list}");

    // The whole setup, the instructions uncut, without asking the bot.
    let (failed, said) = call(&s, &key, "bot_read", json!({ "bot": "cem" })).await;
    assert!(!failed, "{said}");
    for part in [
        "Description: Faturaları toplar.",
        "Runs on: engine script, model kendi",
        "Asks first: no",
        "Browser: on, sharing the person's sign-ins with their other bots.",
        "- fact-check: Checks each figure twice.",
        "Routines: none.",
        "Cem keeps the books.\nHer cuma özet yaz.",
    ] {
        assert!(said.contains(part), "{part} is not in {said}");
    }

    // Another bot's routines are read; outside the person's turn a change of them waits for a card even with full
    // access, and with no turn to show it in, none is made.
    let (failed, said) = call(&s, &key, "routines_list", json!({ "bot": "Mira" })).await;
    assert!(!failed && said.contains("Mira has no routines"), "{said}");
    let daily = json!({ "type": "daily", "time": "09:00" });
    let (failed, said) = call(&s, &key, "routine_create", json!({ "bot": "Mira", "name": "x", "prompt": "y", "schedule": daily })).await;
    assert!(failed && said.contains("a card cannot show"), "{said}");

    // A key a kind of schedule does not have is refused, not left out: the routine would run at another time.
    for (schedule, refused) in [
        (json!({ "type": "daily", "time": "09:00", "timezone": "Europe/Istanbul" }), "no timezone; the time zone goes beside schedule"),
        (json!({ "type": "daily", "time": "09:00", "days": [1] }), "no days."),
    ] {
        let (failed, said) = call(&s, &key, "routine_create", json!({ "name": "x", "prompt": "y", "schedule": schedule })).await;
        assert!(failed && said.contains(refused), "{said}");
    }

    // A routine's model, asked for where the person does not read the chat, waits for their yes when the bot asks
    // before its steps; with no turn to show a card in, it is not made.
    s.app.hub.update_bot(&me.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let made = json!({ "bot": "Deniz", "name": "Özet", "prompt": "Günü özetle.", "schedule": daily, "model": "claude-sonnet-5-5", "report_only": true });
    let (failed, said) = call(&s, &key, "routine_create", made.clone()).await;
    assert!(failed && said.contains("a card cannot show"), "{said}");
    assert!(server::routines::list(&s.app, &owner).await.unwrap().iter().all(|r| r.bot != deniz.id));

    // In the person's own turn it is made at once; a routine of its own model, that only looks, runs in the main chat.
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let (failed, said) = call(&s, &key, "routine_create", made).await;
    assert!(!failed && !said.contains("own chat"), "{said}");
    let routine = server::routines::list(&s.app, &owner).await.unwrap().into_iter().find(|r| r.bot == deniz.id).unwrap();
    assert_eq!((routine.settings.model.as_deref(), routine.settings.report_only), (Some("claude-sonnet-5-5"), true));
    let checked = protocol::RoutineSettings { check_url: Some("https://example.com/durum".into()), ..routine.settings.clone() };
    let change = protocol::EditRoutine { settings: Some(checked), ..Default::default() };
    let routine = server::routines::edit(&s.app, &owner, routine, &change).await.unwrap();
    let (_, list) = call(&s, &key, "routines_list", json!({ "bot": "Deniz" })).await;
    assert!(list.contains("; model claude-sonnet-5-5; only looks"), "{list}");
    let (_, read) = call(&s, &key, "routine_read", json!({ "bot": "Deniz", "id": routine.id })).await;
    assert!(read.contains("Model: claude-sonnet-5-5") && read.contains("Its runs write in the bot's main chat with the person."), "{read}");
    let (_, setup) = call(&s, &key, "bot_read", json!({ "bot": "Deniz" })).await;
    assert!(setup.contains(&format!("- Özet (id {})", routine.id)), "{setup}");
    let (failed, said) = call(&s, &key, "routine_update", json!({ "bot": "Deniz", "id": routine.id, "model": "bad model" })).await;
    assert!(failed && said.contains("not a model Deniz can run on"), "{said}");
    let (failed, said) = call(&s, &key, "routine_update", json!({ "bot": "Deniz", "id": routine.id, "model": "", "ends_on": "2027-01-31" })).await;
    assert!(!failed, "{said}");
    let routine = server::routines::list(&s.app, &owner).await.unwrap().into_iter().find(|r| r.bot == deniz.id).unwrap();
    assert_eq!((routine.settings.model.as_deref(), routine.settings.ends_on.as_deref()), (None, Some("2027-01-31")));
    assert!(routine.settings.report_only, "a change of the model keeps the routine's other settings");
    assert_eq!(routine.settings.check_url.as_deref(), Some("https://example.com/durum"));
    let (failed, said) = call(&s, &key, "routine_update", json!({ "bot": "Deniz", "id": routine.id, "report_only": false })).await;
    assert!(!failed, "{said}");
    let (failed, said) = call(&s, &key, "routine_create", json!({ "bot": "Cem", "name": "x", "prompt": "y", "schedule": daily, "model": "m" })).await;
    assert!(failed && said.contains("runs a script"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn in_a_chat_others_write_in_a_bot_reads_none_of_what_only_its_owner_sees() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, me) = (row.owner.clone(), row.bot.clone());
    let work = dir.path().join("defter");
    std::fs::create_dir_all(&work).unwrap();
    let folder = protocol::UpdateBot { project_dir: Some(work.display().to_string()), ..Default::default() };
    s.app.hub.update_bot(&me.id, &folder).await.unwrap();
    let routine: protocol::NewRoutine = serde_json::from_value(json!({
        "name": "Sabah", "prompt": "Günü özetle.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "Europe/Istanbul"
    }))
    .unwrap();
    server::routines::create(&s.app, &owner, &me, &routine).await.unwrap();

    // In the person's own chat the bot reads where it works and its routines.
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: owner.clone() });
    let (failed, said) = call(&s, &key, "bot_read", json!({ "bot": "me" })).await;
    assert!(!failed && said.contains("Works in the folder") && said.contains("- Sabah (id") && said.contains("Chat apps:"), "{said}");

    // In a group chat, where others write and may ask it, it does not.
    let group = s.app.hub.create_chat(&owner, &me.id, "Ekip").await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE chats SET group_chat = 1 WHERE id = ?").bind(&group.id).execute(&mut conn).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: group.id.clone(), bot: me.id.clone(), person: owner.clone() });
    let (failed, said) = call(&s, &key, "bot_read", json!({ "bot": "me" })).await;
    assert!(!failed, "{said}");
    for hidden in ["Works in the folder", "defter", "Sabah", "Chat apps:", "Mail address"] {
        assert!(!said.contains(hidden), "{hidden} is in {said}");
    }
    assert!(said.contains("Routines: not shown") && said.contains("Runs on: engine"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_name_an_archived_bot_shares_still_means_the_one_that_works() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = row.owner.clone();
    let make = |name: &str| protocol::CreateBot { name: name.into(), ..Default::default() };
    let old = s.app.hub.create_bot(&owner, &make("Cem"), "script").await.unwrap().bot;
    s.app.hub.update_bot(&old.id, &protocol::UpdateBot { archived: Some(true), ..Default::default() }).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    // With no other bot of its name, the archived one is named as such rather than as unknown.
    let sent = json!({ "bot": "Cem", "message": "Rapor hazır.", "expect_reply": false });
    let (failed, said) = call(&s, &key, "bot_send", sent.clone()).await;
    assert!(failed && said.contains("Cem is archived"), "{said}");

    let cem = s.app.hub.create_bot(&owner, &make("Cem"), "script").await.unwrap().bot;
    let (failed, said) = call(&s, &key, "bot_send", sent.clone()).await;
    assert!(!failed, "{said}");
    let exchange = s.app.hub.exchange_chat(&owner, &cem, &row.bot).await.unwrap().id;
    assert_eq!(texts_by(&s, &exchange, &row.bot.id).await, vec!["Rapor hazır.".to_owned()]);

    // Two that both work are still told apart by id only.
    s.app.hub.create_bot(&owner, &make("Cem"), "script").await.unwrap();
    let (failed, said) = call(&s, &key, "bot_send", sent).await;
    assert!(failed && said.contains("Several bots are called Cem"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routines_command_that_names_a_folder_its_computer_lacks_is_refused_before_a_card() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let script = server::project_dir::bot_dir(&s.app.config.data_dir, &row.bot.id).join("check.py");
    let command = format!("python3 {} || [ $? -ne 3 ]", script.display());
    let routine = |extra: Value| {
        let mut made = json!({ "name": "Ödeme", "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:10" } });
        made.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        made
    };
    for extra in [
        json!({ "settings": { "checks": [{ "kind": "command", "command": command }] } }),
        json!({ "steps": [{ "id": "look", "kind": "command", "command": command }] }),
    ] {
        // A card would wait for the person, so an answer at once is the refusal.
        let asked = call(&s, &key, "routine_create", routine(extra));
        let (failed, said) = tokio::time::timeout(Duration::from_secs(5), asked).await.expect("it was put on a card");
        assert!(failed && said.contains("computer_write_file"), "{said}");
    }
    assert!(server::routines::list(&s.app, &row.owner).await.unwrap().is_empty());
    s.shutdown().await;
}
