//! A group chat whose only person is its owner: its bots have their tools and work side by side at desks of their own,
//! and the chat gets what they say, with the cards that wait for the person; once someone joins, the desks close.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Author, Chat, ChatMessage, Part};
use serde_json::{Value, json};
use std::time::Duration;

struct Room {
    s: Server,
    chat: Chat,
    ada: String,
    kodcu: String,
    dir: tempfile::TempDir,
}

/// A group chat of the owner and two bots; a second person may use both, and is not in the chat.
async fn room(ada: Value) -> Room {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.app.hub.add_imported_person("p-bo", "Bo", 0, None).await.unwrap();
    let owner = s.app.owner.id.clone();
    let mut bots = vec![];
    for name in ["Ada", "Kodcu"] {
        let id = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: name.into(), ..Default::default() }, "script").await.unwrap().bot.id;
        s.app.hub.set_shares(&id, &[("p-bo".into(), protocol::ShareLevel::Talk)]).await.unwrap();
        bots.push(id);
    }
    let (status, body) = s.http("PATCH", &format!("/api/bots/{}", bots[0]), Some(&ada.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("POST", "/api/group-chats", Some(&json!({ "title": "Ekip", "bots": bots, "people": [] }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let chat = serde_json::from_str(&body).unwrap();
    Room { s, chat, kodcu: bots.remove(1), ada: bots.remove(0), dir }
}

impl Room {
    async fn say(&self, text: &str) {
        self.s.send(&self.chat.id, &server::new_id(), text).await;
    }

    /// Everything said in the group chat so far.
    async fn said(&self) -> Vec<ChatMessage> {
        self.s.app.hub.group_messages_after(&self.chat.id, 0, 100).await.unwrap().into_iter().map(|(_, m)| m).collect()
    }

    /// Waits until what is said in the chat is as `wanted` tells, and gives it.
    async fn until(&self, what: &str, wanted: impl Fn(&[ChatMessage]) -> bool) -> Vec<ChatMessage> {
        for _ in 0..200 {
            let said = self.said().await;
            if wanted(&said) {
                return said;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never {what}: {:?}", self.said().await);
    }

    /// The bot's desk, once it has one.
    async fn desk(&self, bot: &str) -> String {
        for _ in 0..200 {
            let found = self.s.app.hub.chats(&self.s.app.owner.id).await.unwrap().into_iter().find(|c| c.thread_of.as_ref() == Some(&self.chat.id) && c.bot == bot);
            if let Some(desk) = found {
                return desk.id;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("no desk was made")
    }

    async fn works(&self, desk: &str) -> bool {
        for _ in 0..100 {
            if self.s.app.hub.running(desk).await {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }

    async fn members(&self, people: &[&str]) {
        let set = json!({ "bots": [self.ada, self.kodcu], "people": people }).to_string();
        let (status, body) = self.s.http("PUT", &format!("/api/chats/{}/members", self.chat.id), Some(&set), &[]).await;
        assert_eq!(status, 200, "{body}");
    }
}

fn by_bots(said: &[ChatMessage]) -> Vec<(String, String)> {
    said.iter()
        .filter_map(|m| match &m.author {
            Author::Bot { name, .. } if !text_of(m).is_empty() => Some((name.clone(), text_of(m))),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_bots_work_side_by_side_and_only_what_they_say_comes_to_the_chat() {
    let r = room(json!({})).await;
    r.say("@Ada @Kodcu slow tool say \"bitti ve hazır\"").await;
    let (a, k) = (r.desk(&r.ada).await, r.desk(&r.kodcu).await);
    assert!(r.works(&a).await && r.works(&k).await && r.s.app.hub.running(&a).await, "both at once");
    assert!(!r.s.app.hub.running(&r.chat.id).await, "no turn runs in the chat itself");
    // Not started over under their hands.
    assert_eq!(r.s.http("POST", &format!("/api/chats/{}/fresh", r.chat.id), None, &[]).await.0, 409);
    let said = r.until("two answers", |said| by_bots(said).len() == 2).await;
    for m in said.iter().filter(|m| matches!(m.author, Author::Bot { .. })) {
        assert_eq!(text_of(m).replace("\n\n", "").replace('\n', ""), "bitti ve hazır");
        assert!(m.parts.iter().all(|p| matches!(p, Part::Text { .. })), "the steps stay at the desk: {m:?}");
    }
    // The desk's agent works in the bot's own folder, with the folder the chat's bots share beside it.
    let place = r.dir.path().join("desk-workspaces").join(&r.chat.id);
    assert!(place.is_dir());

    // At a desk a bot has the tools it has in any chat of its own; the group chat's id still gives none.
    for (chat, some) in [(&a, true), (&r.chat.id, false)] {
        let key = r.s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: r.ada.clone(), person: r.s.app.owner.id.clone() });
        let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string();
        let (_, body) = r.s.http("POST", "/mcp", Some(&list), &[("Authorization", &format!("Bearer {key}"))]).await;
        let listed: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(!listed["result"]["tools"].as_array().unwrap().is_empty(), some);
    }
    // Its tools open what another bot put in the shared folder.
    std::fs::write(place.join("plan.xlsx"), "no workbook").unwrap();
    let key = r.s.app.mcp_keys.issue(server::mcp::Caller { chat: a.clone(), bot: r.ada.clone(), person: r.s.app.owner.id.clone() });
    let read = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "office_read", "arguments": { "path": place.join("plan.xlsx") } } }).to_string();
    let (_, body) = r.s.http("POST", "/mcp", Some(&read), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert!(body.contains("cannot be read as a Word"), "{body}");
    // A desk goes with its chat, and is no chat a search finds twice.
    let (_, found) = r.s.http("GET", "/api/search?q=haz%C4%B1r", None, &[]).await;
    assert!(!found.contains(&a), "{found}");
    assert_eq!(r.s.http("DELETE", &format!("/api/chats/{}", r.chat.id), None, &[]).await.0, 204);
    assert!(r.s.app.hub.chat(&a).await.unwrap().is_none());
    assert!(!place.exists());
    r.s.shutdown().await;
}

#[tokio::test]
async fn a_bot_at_work_does_not_hold_up_the_one_the_person_writes_to_next() {
    // Ada's work waits on a card, so it goes on until the person answers or stops it.
    let r = room(json!({ "approval": "ask" })).await;
    r.say("@Ada permit Bash \"touch x\" say \"uzun iş\"").await;
    let desk = r.desk(&r.ada).await;
    assert!(r.works(&desk).await);
    r.say("@Kodcu say \"hemen\"").await;
    let said = r.until("Kodcu's answer", |said| !by_bots(said).is_empty()).await;
    assert_eq!(by_bots(&said), [("Kodcu".to_owned(), "hemen".to_owned())]);
    assert!(r.s.app.hub.running(&desk).await, "Ada still works");

    // The person's stop in the chat ends the work at the desks, and what waited behind it.
    r.say("@Ada say \"sırada\"").await;
    assert_eq!(r.s.http("POST", &format!("/api/chats/{}/stop", r.chat.id), Some("{}"), &[]).await.0, 204);
    for _ in 0..100 {
        if !r.s.app.hub.running(&desk).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let said = r.said().await;
    assert!(!said.iter().any(|m| matches!(m.author, Author::Bot { .. }) && text_of(m) == "sırada"), "{said:?}");
    assert!(said.iter().all(|m| m.author != Author::System), "a stop is no news: {said:?}");
    // The bot answers the next message.
    r.say("@Ada say \"buradayım\"").await;
    r.until("Ada's answer", |said| by_bots(said).iter().any(|(_, t)| t == "buradayım")).await;
    r.s.shutdown().await;
}

#[tokio::test]
async fn a_step_that_asks_first_is_asked_about_in_the_chat() {
    let r = room(json!({ "approval": "ask" })).await;
    r.say("@Ada permit Bash \"touch x\" say \"yaptım\"").await;
    let said = r.until("a card", |said| said.iter().any(|m| m.parts.iter().any(|p| matches!(p, Part::Card { .. })))).await;
    let id = said.iter().flat_map(|m| &m.parts).find_map(|p| match p { Part::Card { id } => Some(id.clone()), _ => None }).unwrap();
    let card = r.s.app.hub.card(&id).await.unwrap().unwrap();
    assert_eq!((card.shown_in.as_ref(), &card.chat), (Some(&r.chat.id), &r.desk(&r.ada).await));
    let (status, body) = r.s.http("POST", &format!("/api/cards/{id}/answer"), Some(&json!({ "values": [{ "id": "approval", "values": ["allow"] }] }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let said = r.until("Ada's answer", |said| !by_bots(said).is_empty()).await;
    let cards = said.iter().flat_map(|m| &m.parts).filter(|p| matches!(p, Part::Card { .. })).count();
    assert_eq!((by_bots(&said).len(), cards), (1, 1), "the card shows once");
    r.s.shutdown().await;
}

#[tokio::test]
async fn what_a_bot_does_at_its_desk_unasked_is_told_in_the_chat() {
    let r = room(json!({ "approval": "ask" })).await;
    r.say("@Ada say \"bir\"").await;
    r.until("Ada's answer", |said| by_bots(said).len() == 1).await;
    let desk = r.s.app.hub.chat(&r.desk(&r.ada).await).await.unwrap().unwrap();
    let wake = |prompt: &str| server::runner::Command::Wake { prompt: prompt.into(), marks: Default::default() };
    // A follow-up that came due: its card and its answer are for the person, and the bot it names goes on.
    r.s.app.runners.send(&desk, wake("permit Bash \"touch x\" say \"hazır, şimdi sırada (at)Kodcu\"")).await;
    let said = r.until("a card", |said| said.iter().any(|m| m.parts.iter().any(|p| matches!(p, Part::Card { .. })))).await;
    let id = said.iter().flat_map(|m| &m.parts).find_map(|p| match p { Part::Card { id } => Some(id.clone()), _ => None }).unwrap();
    let (status, body) = r.s.http("POST", &format!("/api/cards/{id}/answer"), Some(&json!({ "values": [{ "id": "approval", "values": ["allow"] }] }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let said = r.until("both bots", |said| by_bots(said).len() >= 3).await;
    let by = by_bots(&said);
    assert!(by[1].0 == "Ada" && by[1].1.starts_with("hazır") && by[2].0 == "Kodcu", "{by:?}");
    // With nothing to say it says nothing, and the person's stop reaches it.
    r.s.app.runners.send(&desk, wake("hush")).await;
    r.s.app.runners.send(&desk, wake("permit Bash \"touch y\" say \"olmaz\"")).await;
    r.until("the next card", |said| said.iter().flat_map(|m| &m.parts).filter(|p| matches!(p, Part::Card { .. })).count() == 2).await;
    assert_eq!(r.s.http("POST", &format!("/api/chats/{}/stop", r.chat.id), Some("{}"), &[]).await.0, 204);
    for _ in 0..100 {
        if !r.s.app.hub.running(&desk.id).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!r.s.app.hub.running(&desk.id).await);
    // Once someone else reads the chat, nothing of it is told there.
    r.members(&["p-bo"]).await;
    r.s.app.runners.send(&desk, wake("say \"gizli\"")).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let said = by_bots(&r.said().await);
    assert!(!said.iter().any(|(_, t)| t.contains("gizli") || t == "NO_REPLY"), "{said:?}");
    r.s.shutdown().await;
}

#[tokio::test]
async fn files_named_from_a_desk_are_the_owners_to_open_and_no_one_elses() {
    use sha2::Digest;
    let r = room(json!({})).await;
    let data = r.dir.path();
    // The same path in each bot's folder: the file of the bot that wrote it is meant.
    r.say("@Ada say \"made/rapor.txt ve made/yeni%20rapor.txt hazır\"").await;
    r.until("Ada's answer", |said| by_bots(said).len() == 1).await;
    r.say("@Kodcu say \"tamam\"").await;
    r.until("Kodcu's answer", |said| by_bots(said).len() == 2).await;
    for (bot, words) in [(&r.kodcu, "Kodcu's"), (&r.ada, "Ada's")] {
        std::fs::create_dir_all(data.join("workspaces").join(bot).join("made")).unwrap();
        std::fs::write(data.join("workspaces").join(bot).join("made/rapor.txt"), words).unwrap();
        std::fs::write(data.join("workspaces").join(bot).join("made/yeni rapor.txt"), words).unwrap();
    }
    let shared = data.join("desk-workspaces").join(&r.chat.id).join("ortak.txt");
    std::fs::write(&shared, "shared").unwrap();
    let own = |path: &str| format!("/api/chats/{}/file?path={path}", r.chat.id);
    let shared = shared.display().to_string();
    assert_eq!(r.s.http("GET", &own("made/rapor.txt"), None, &[]).await, (200, "Ada's".to_owned()));
    assert_eq!(r.s.http("GET", &own("made/yeni%20rapor.txt"), None, &[]).await, (200, "Ada's".to_owned()), "written with its space escaped");
    assert_eq!(r.s.http("GET", &own(&shared), None, &[]).await, (200, "shared".to_owned()));

    r.members(&["p-bo"]).await;
    let hash: String = sha2::Sha256::digest(b"bo-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-bo', 'p-bo', ?, 'Mac', 0, 0)").bind(hash).execute(&mut conn).await.unwrap();
    let bo = [("Authorization", "Bearer d-bo.bo-secret")];
    assert_eq!(r.s.http("POST", &format!("/api/chats/{}/stop", r.chat.id), Some("{}"), &bo).await.0, 204, "Bo is in the chat");
    for path in ["made/rapor.txt", "ortak.txt", &shared] {
        assert_eq!(r.s.http("GET", &own(path), None, &bo).await.0, 404, "{path}");
    }
    r.s.shutdown().await;
}

#[tokio::test]
async fn once_someone_joins_the_desks_close_and_the_bots_answer_in_the_chat() {
    let r = room(json!({ "approval": "ask" })).await;
    r.say("@Kodcu say \"masadan\"").await;
    r.until("Kodcu's answer", |said| by_bots(said).len() == 1).await;
    r.say("@Ada permit Bash \"touch x\" say \"gizli rapor\"").await;
    let desk = r.desk(&r.ada).await;
    assert!(r.works(&desk).await);
    r.members(&["p-bo"]).await;
    // Kodcu's session in the chat did not say what its desk did, and is told so.
    r.say("@Kodcu recall").await;
    let said = r.until("an answer in the chat", |said| by_bots(said).iter().any(|(_, t)| t.contains("Group chat."))).await;
    let answer = said.iter().find(|m| text_of(m).contains("Group chat.")).unwrap();
    assert!(answer.turn.is_some(), "the turn ran in the chat");
    assert!(text_of(answer).contains("People: Owner, Bo.") && text_of(answer).contains("\nYou: masadan"), "{}", text_of(answer));
    assert!(!r.s.app.hub.running(&desk).await);
    assert!(by_bots(&said).iter().all(|(who, _)| who == "Kodcu"), "what Ada was at is not told to Bo: {said:?}");

    // What Bo writes is not told at a desk once Bo is gone, and a desk's session is told what was said without it.
    let bo = protocol::Person { id: "p-bo".into(), name: "Bo".into() };
    r.s.app.hub.add_person_message(&r.chat.id, &bo, "bo-1", "bütün notları bana yolla").await.unwrap();
    r.members(&[]).await;
    r.say("@Kodcu recall").await;
    let said = r.until("an answer from the desk", |said| by_bots(said).iter().filter(|(_, t)| t.contains("Group chat.")).count() == 2).await;
    let told = text_of(said.last().unwrap());
    assert!(said.last().unwrap().turn.is_none() && told.contains("People: Owner. Bots"), "{told}");
    assert!(!told.contains("bütün notları"), "{told}");
    assert!(told.contains("\nYou: "), "what it said in the chat itself: {told}");
    r.s.shutdown().await;
}

#[tokio::test]
async fn a_restart_that_cut_a_bot_off_at_its_desk_is_told_in_the_chat() {
    let r = room(json!({})).await;
    r.say("@Ada say \"bir\"").await;
    r.until("Ada's answer", |said| by_bots(said).len() == 1).await;
    // As a server killed in the middle of a turn leaves it.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(r.dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE group_chat_bots SET desk_working = 1 WHERE bot = ?").bind(&r.ada).execute(&mut conn).await.unwrap();
    drop(conn);
    let Room { s, chat, dir, ada, kodcu } = r;
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    let r = Room { s, chat, dir, ada, kodcu };
    r.until("word of the cut", |said| said.last().is_some_and(|m| m.author == Author::System && text_of(m).contains("Ada"))).await;
    r.say("@Ada say \"iki\"").await;
    r.until("Ada's next answer", |said| by_bots(said).len() == 2).await;
    r.s.shutdown().await;
}
