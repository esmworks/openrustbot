//! A quiet chat is looked over for what the person still has to see to: a deadline gets a reminder before it, bare
//! acknowledgements are not sent to a model, only the person's own lines count, the server's looks stay within a day's
//! number, and the person closes them on Today, a bot with a tool, or a later look.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{LooseEndKind, Today};
use serde_json::json;

/// Runs `sql` through a connection of its own, as the server's own code would have changed the rows.
async fn exec(dir: &std::path::Path, sql: &str) {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query(sql).execute(&mut conn).await.unwrap();
}

async fn today(s: &Server) -> Today {
    let (status, body) = s.http("GET", "/api/today", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn looks_today(s: &Server) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(SUM(scans), 0) FROM loose_end_days").fetch_one(&s.app.hub.read).await.unwrap()
}

/// Says `text` in the chat, waits for the answer, and lets the server look once the chat went quiet.
async fn say_and_look(s: &Server, feed: &mut Feed, chat: &str, nonce: &str, text: &str) -> usize {
    s.send(chat, nonce, text).await;
    feed.until_bot_message().await;
    let mut due = None;
    for _ in 0..100 {
        due = sqlx::query_scalar::<_, Option<i64>>("SELECT due_at FROM loose_end_scans WHERE chat = ?").bind(chat).fetch_optional(&s.app.hub.read).await.unwrap().flatten();
        if due.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let due = due.expect("the chat was marked for a look when its turn ended");
    assert_eq!(server::loose_ends::round(&s.app, due - 1).await.unwrap(), 0, "not before the chat has been quiet a minute");
    server::loose_ends::round(&s.app, due).await.unwrap()
}

#[tokio::test]
async fn a_quiet_chat_is_looked_over_for_loose_ends() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    let op = |v: serde_json::Value| format!("loose-end-op: {v}");
    let later = (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(72)).strftime("%Y-%m-%d").to_string();

    // A deadline the person named: kept, with a reminder before it; a bot's line is no ground for one.
    let said = format!(
        "The electricity bill is due {later} 15:00, sk-ant-api03-abcdefghijklmnopqrstuvwxyz is my key {}",
        op(json!({ "op": "add", "kind": "deadline", "title": "Pay the electricity bill", "due": format!("{later}T15:00"), "from": 1 }))
    );
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n1", &said).await, 1);
    let day = today(&s).await;
    assert_eq!(day.loose_ends.len(), 1, "{:?}", day.loose_ends);
    let bill = &day.loose_ends[0];
    assert_eq!((bill.kind, bill.title.as_str(), bill.all_day, bill.chat.as_deref()), (LooseEndKind::Deadline, "Pay the electricity bill", false, Some(chat.as_str())));
    assert!(bill.due.is_some());
    let reminders = server::followups::list(&s.app, &row.owner, &row.bot.id).await.unwrap();
    assert_eq!(reminders.len(), 1);
    assert!(reminders[0].note.contains("Pay the electricity bill") && reminders[0].note.contains(&bill.id), "{}", reminders[0].note);
    assert_eq!(reminders[0].due_at, bill.due.unwrap() - 4 * 3_600_000, "four hours before, in the afternoon");
    assert_eq!(looks_today(&s).await, 1);

    // Only an acknowledgement: nothing is asked, and nothing is counted.
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n2", "Tamam, teşekkürler!").await, 0);
    assert_eq!(looks_today(&s).await, 1);

    // The line it was learned from must be the person's: line 2 is the bot's answer.
    let from_bot = op(json!({ "op": "add", "kind": "idea", "title": "Something the bot said", "from": 2 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n3", &from_bot).await, 0);
    assert_eq!(today(&s).await.loose_ends.len(), 1);

    // A reply the person owes, kept without a day; the same title again is not kept twice.
    let reply = op(json!({ "op": "add", "kind": "reply", "title": "Answer Ayşe about the quote", "from": 1 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n4", &reply).await, 1);
    let again = op(json!({ "op": "add", "kind": "reply", "title": "answer ayşe about the quote", "from": 1 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n5", &again).await, 0);
    let day = today(&s).await;
    assert_eq!(day.loose_ends.iter().map(|l| l.kind).collect::<Vec<_>>(), [LooseEndKind::Deadline, LooseEndKind::Reply], "the one with a time first");

    // A bot reads them with their ids and closes one it sees done.
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let read = server::tools::call(&s.app, &caller, "today_read", json!({})).await.unwrap();
    assert!(read.contains(&format!("[{}]", day.loose_ends[1].id)) && read.contains("Answer Ayşe"), "{read}");
    server::tools::call(&s.app, &caller, "loose_end_done", json!({ "id": day.loose_ends[1].id })).await.unwrap();
    assert!(server::tools::call(&s.app, &caller, "loose_end_done", json!({ "id": day.loose_ends[1].id })).await.is_err(), "closed already");

    // Only the person's own words close one: a close that names the bot's line is not made.
    let by_bot = op(json!({ "op": "close", "id": bill.id, "from": 2 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n6a", &format!("what about the bill {by_bot}")).await, 0);
    assert_eq!(today(&s).await.loose_ends.len(), 1);

    // A later look closes the bill once the person says it is paid, and its reminder goes with it.
    let paid = op(json!({ "op": "close", "id": bill.id, "from": 1 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n6", &format!("I paid the bill {paid}")).await, 1);
    assert!(today(&s).await.loose_ends.is_empty());
    assert!(server::followups::list(&s.app, &row.owner, &row.bot.id).await.unwrap().is_empty());

    // Closed on Today.
    let next = op(json!({ "op": "add", "kind": "next", "title": "Book the venue", "due": later, "from": 1 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n7", &next).await, 1);
    let venue = today(&s).await.loose_ends.remove(0);
    assert!(venue.all_day, "a day alone");
    assert_eq!(s.http("POST", &format!("/api/loose-ends/{}/done", venue.id), None, &[]).await.0, 204);
    assert_eq!(s.http("POST", &format!("/api/loose-ends/{}/done", venue.id), None, &[]).await.0, 404);
    assert!(server::followups::list(&s.app, &row.owner, &row.bot.id).await.unwrap().is_empty());

    // The day's looks used up: what was said waits.
    exec(dir.path(), &format!("UPDATE loose_end_days SET scans = {}", server::loose_ends::SCANS_PER_DAY)).await;
    let idea = op(json!({ "op": "add", "kind": "idea", "title": "A podcast about bots", "from": 1 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n8", &idea).await, 0);
    assert!(today(&s).await.loose_ends.is_empty());

    // Switched off, a chat is not marked any more.
    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "looseEnds": false }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!serde_json::from_str::<protocol::MemorySettings>(&body).unwrap().loose_ends);
    exec(dir.path(), "DELETE FROM loose_end_scans").await;
    s.send(&chat, "n9", "Remind me to call the bank").await;
    feed.until_bot_message().await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let marked: Option<i64> = sqlx::query_scalar("SELECT due_at FROM loose_end_scans WHERE chat = ?").bind(&chat).fetch_optional(&s.app.hub.read).await.unwrap().flatten();
    assert_eq!(marked, None);
    s.shutdown().await;
}
