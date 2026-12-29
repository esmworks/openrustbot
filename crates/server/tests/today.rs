//! The person's day: what bots wait on them for, what each bot did and how their routines ran, from the time the
//! app gives; another person sees none of it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{CardState, RoutineRun, RunStatus, ServerMsg, Today};
use serde_json::{Value, json};
use sha2::Digest;
use std::time::Duration;

async fn today(s: &Server, since: i64, key: Option<&str>) -> Today {
    let path = format!("/api/today?since={since}");
    let (status, body) = match key {
        None => s.http("GET", &path, None, &[]).await,
        Some(key) => s.http("GET", &path, None, &[("Authorization", &format!("Bearer {key}"))]).await,
    };
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// A second person, signed in with a device session of their own.
async fn another_person(s: &Server, data: &std::path::Path) -> String {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let mut conn = connection(data).await;
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    "d-ada.ada-secret".into()
}

async fn connection(data: &std::path::Path) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
}

async fn routine(s: &Server, bot: &str, name: &str) -> protocol::Routine {
    let body = json!({ "name": name, "prompt": "check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn the_day_shows_what_waits_what_bots_did_and_how_routines_ran_to_its_person_only() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let start = server::now_ms();
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let mut feed = s.connect(None).await;

    // A turn that ended today.
    s.send(&chat, "t1", "merhaba").await;
    feed.until_bot_message().await;

    // A routine run by hand, and another whose last run failed.
    let ran = routine(&s, &bot, "Rapor").await;
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", ran.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    for _ in 0..500 {
        let (_, body) = s.http("GET", &format!("/api/routines/{}/runs", ran.id), None, &[]).await;
        let runs = serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs;
        if runs.iter().any(|r| r.id == run.id && r.status != RunStatus::Running) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let broken = routine(&s, &bot, "Bozuk").await;
    sqlx::query("INSERT INTO routine_runs (id, routine, slot, started_at, ended_at, status, reason) VALUES ('old-run', ?, 1, 1, 2, 'failed', 'x')")
        .bind(&broken.id)
        .execute(&mut connection(dir.path()).await)
        .await
        .unwrap();

    // A question a bot waits on, in a turn still running.
    let turn = s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let url = format!("http://{}/mcp", s.addr);
    let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "ask_user", "arguments": { "questions": [{ "question": "Hangi gün?" }] } } });
    let asked = tokio::spawn(async move { reqwest::Client::new().post(url).bearer_auth(key).json(&ask).send().await.unwrap().json::<Value>().await });
    let card = loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            break *card;
        }
    };
    assert_eq!(card.turn, turn);

    let day = today(&s, start, None).await;
    assert_eq!(day.waiting.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec![card.id.as_str()]);
    assert_eq!(day.bots.len(), 1, "{:?}", day.bots);
    assert!(day.bots[0].bot == bot && day.bots[0].turns >= 1 && day.bots[0].failed == 0, "{:?}", day.bots);
    assert_eq!(day.runs.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec![run.id.as_str()], "the old failed run is not today's");
    assert_eq!(day.failing, vec![broken.id.clone()]);

    // From a later time, only what waits now and what failed last stay.
    let later = today(&s, server::now_ms() + 60_000, None).await;
    assert!(later.bots.is_empty() && later.runs.is_empty(), "{later:?}");
    assert!(later.cost_usd.is_sign_positive() && later.week.cost_usd.is_sign_positive(), "an empty day costs 0, not -0");
    assert_eq!((later.waiting.len(), later.failing.len()), (1, 1));

    // A routine switched off no longer waits on the person.
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", broken.id), Some(r#"{"enabled":false}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(today(&s, start, None).await.failing.is_empty());

    // Another person sees none of it.
    let ada = another_person(&s, dir.path()).await;
    let hers = today(&s, 0, Some(&ada)).await;
    assert!(hers.proactive.as_ref().is_some_and(|p| p.did.is_empty() && p.turns == 0));
    assert_eq!(Today { proactive: None, ..hers }, Today::default());

    // Answered, it no longer waits and counts for the week.
    assert_eq!(today(&s, start, None).await.week.cards_answered, 0);
    let answer = json!({ "values": [{ "id": "q1", "values": ["Pazartesi"] }] }).to_string();
    let (status, body) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer), &[]).await;
    assert_eq!(status, 200, "{body}");
    let day = today(&s, start, None).await;
    assert!(day.waiting.is_empty());
    assert_eq!(day.week.cards_answered, 1);
    asked.await.unwrap().unwrap();
    s.app.hub.end_turn(&chat, &engine::End::Done).await.unwrap();
    s.shutdown().await;
}

#[tokio::test]
async fn words_sent_by_hand_on_three_days_become_a_routine_idea_until_a_routine_sends_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let now = server::now_ms();
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let mut conn = connection(dir.path()).await;
    let owner: String = sqlx::query_scalar("SELECT owner FROM chats WHERE id = ?").bind(&chat).fetch_one(&mut conn).await.unwrap();
    let day = 86_400_000;
    let mut put = async |id: &str, text: &str, at: i64, nonce: Option<&str>| {
        sqlx::query(
            "INSERT INTO messages (id, chat, author_kind, author_id, parts, text, status, client_nonce, created_at, rev)
             VALUES (?, ?, 'person', ?, '[]', ?, 'done', ?, ?, 0)",
        )
        .bind(id)
        .bind(&chat)
        .bind(&owner)
        .bind(text)
        .bind(nonce)
        .bind(at)
        .execute(&mut conn)
        .await
        .unwrap();
    };
    // The same words on three days, spaced and cased differently; others twice, or too short to be a task.
    put("m1", "Summarize my inbox for today", now - 3 * day, None).await;
    put("m2", "summarize my  inbox for today", now - 2 * day, None).await;
    put("m3", "Summarize my inbox for today", now - day, None).await;
    put("m4", "Check the build and tell me", now - 2 * day, None).await;
    put("m5", "Check the build and tell me", now - day, None).await;
    for (i, back) in [3, 2, 1].into_iter().enumerate() {
        put(&format!("m-short-{i}"), "thanks", now - back * day, None).await;
    }
    // A routine's run writes its words as the person's, with the run as the nonce: those are not by hand.
    let other = routine(&s, &bot, "Other").await;
    let mut runs = connection(dir.path()).await;
    for back in [3, 2, 1] {
        let run = format!("run-{back}");
        sqlx::query("INSERT INTO routine_runs (id, routine, slot, started_at, status) VALUES (?, ?, ?, ?, 'done')")
            .bind(&run)
            .bind(&other.id)
            .bind(back)
            .bind(now - back * day)
            .execute(&mut runs)
            .await
            .unwrap();
        put(&format!("m-run-{back}"), "Write the weekly sales report", now - back * day, Some(&run)).await;
        // A later bot step of the run writes its prompt with the step after the run.
        put(&format!("m-step-{back}"), "List the open tickets that are urgent", now - back * day, Some(&format!("{run}:2"))).await;
    }
    let day_of = today(&s, now - day, None).await;
    assert_eq!(day_of.routine_ideas.len(), 1, "{:?}", day_of.routine_ideas);
    let idea = &day_of.routine_ideas[0];
    assert_eq!((idea.bot.as_str(), idea.chat.as_str(), idea.text.as_str(), idea.days), (bot.as_str(), chat.as_str(), "Summarize my inbox for today", 3));

    // Words the person said no to are not offered again, whatever their case and spacing; for another bot they still are.
    let no = json!({ "bot": "another-bot", "text": "Summarize my inbox for today" });
    assert_eq!(s.http("POST", "/api/today/routine-ideas/decline", Some(&no.to_string()), &[]).await.0, 204);
    assert_eq!(today(&s, now - day, None).await.routine_ideas.len(), 1);
    let no = json!({ "bot": bot, "text": "SUMMARIZE my inbox  for today" });
    assert_eq!(s.http("POST", "/api/today/routine-ideas/decline", Some(&no.to_string()), &[]).await.0, 204);
    assert!(today(&s, now - day, None).await.routine_ideas.is_empty());
    sqlx::query("DELETE FROM routine_ideas_declined").execute(&mut connection(dir.path()).await).await.unwrap();

    // Once a routine sends the same words, the idea is gone.
    let body = json!({ "name": "Inbox", "prompt": "summarize my inbox for TODAY", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(today(&s, now - day, None).await.routine_ideas.is_empty());

    // The owner sees who joined this week; someone from long ago, or taken off, is not new.
    s.app.hub.add_imported_person("p-new", "Nur", now - day, None).await.unwrap();
    s.app.hub.add_imported_person("p-old", "Eski", now - 30 * day, None).await.unwrap();
    s.app.hub.add_imported_person("p-gone", "Giden", now - day, Some(now)).await.unwrap();
    let names: Vec<String> = today(&s, now - day, None).await.arrivals.into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["Nur"]);
    s.shutdown().await;
}
