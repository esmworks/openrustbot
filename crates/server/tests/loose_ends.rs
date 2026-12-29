//! A quiet chat is looked over for what the person still has to see to: a deadline gets a reminder before it, bare
//! acknowledgements are not sent to a model, only the person's own lines count, one person's looks stay within a
//! day's number and what they leave out is looked at the next day, one is put off to the person's next morning, what
//! waits for someone's mail wakes the bot when it comes, and the person closes them on Today, a bot with a tool, or a
//! later look.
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
    sqlx::query_scalar("SELECT COALESCE(SUM(looks), 0) FROM loose_end_looks").fetch_one(&s.app.hub.read).await.unwrap()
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

    // The person's looks of the day used up: what was said is looked at when their next day begins.
    exec(dir.path(), &format!("UPDATE loose_end_looks SET looks = {}", server::loose_ends::LOOKS_PER_DAY)).await;
    let idea = op(json!({ "op": "add", "kind": "idea", "title": "A podcast about bots", "from": 1 }));
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n8", &idea).await, 0);
    assert!(today(&s).await.loose_ends.is_empty());
    let hours = server::person_hours::of(&s.app, &row.owner).await.unwrap();
    let waits: Option<i64> = sqlx::query_scalar("SELECT due_at FROM loose_end_scans WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    let tomorrow = hours.next_day(server::now_ms());
    assert_eq!(waits, Some(tomorrow));
    assert_eq!(server::loose_ends::round(&s.app, tomorrow).await.unwrap(), 1, "and it is not lost");
    assert_eq!(today(&s).await.loose_ends[0].title, "A podcast about bots");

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

#[tokio::test]
async fn one_put_off_is_away_until_the_persons_next_morning_and_reminders_keep_their_hours() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    let settings = async |body: serde_json::Value| {
        let (status, text) = s.http("PATCH", "/api/memory", Some(&body.to_string()), &[]).await;
        (status, text)
    };
    // The person's own hours and clock, which are not the server's.
    let (status, text) = settings(json!({ "timezone": "Asia/Tokyo", "remindFrom": 10, "remindUntil": 18 })).await;
    assert_eq!(status, 200, "{text}");
    let kept: protocol::MemorySettings = serde_json::from_str(&text).unwrap();
    assert_eq!((kept.remind_from, kept.remind_until), (Some(10), Some(18)));
    for wrong in [json!({ "remindFrom": 18 }), json!({ "remindUntil": 24 }), json!({ "remindUntil": 9 })] {
        assert_eq!(settings(wrong.clone()).await.0, 400, "{wrong}");
    }

    let hours = server::person_hours::of(&s.app, &row.owner).await.unwrap();
    assert_eq!(hours.zone, "Asia/Tokyo");
    let day = jiff::Timestamp::now().to_zoned_datetime(hours.tz.clone()).checked_add(jiff::Span::new().days(3)).unwrap().date();
    let at = |hour: i8| day.at(hour, 0, 0, 0).to_zoned_datetime(hours.tz.clone()).unwrap().timestamp().as_millisecond();
    let op = json!({ "op": "add", "kind": "deadline", "title": "Send the offer", "due": format!("{day}T12:00"), "from": 1 });
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n1", &format!("Send the offer loose-end-op: {op}")).await, 1);
    let offer = today(&s).await.loose_ends.remove(0);
    assert_eq!(offer.due, Some(at(12)), "read on the person's clock");
    let reminder = async || server::followups::list(&s.app, &row.owner, &row.bot.id).await.unwrap()[0].due_at;
    assert_eq!(reminder().await, at(10), "not at eight, which is before their day");
    assert_eq!(settings(json!({ "remindFrom": 7 })).await.0, 200);
    assert_eq!(reminder().await, at(8), "the reminder still to come follows the new hours");

    // Put off: away from Today, still open for the bots, back in the morning.
    let later = format!("/api/loose-ends/{}/later", offer.id);
    assert_eq!(s.http("POST", &later, None, &[]).await.0, 204);
    assert!(today(&s).await.loose_ends.is_empty());
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let read = server::tools::call(&s.app, &caller, "today_read", json!({})).await.unwrap();
    assert!(read.contains("put off") && read.contains(&offer.id), "{read}");
    assert_eq!(reminder().await, at(8), "a reminder that comes after it stays");
    exec(dir.path(), &format!("UPDATE loose_ends SET snoozed_until = {}", server::now_ms() - 1)).await;
    assert_eq!(today(&s).await.loose_ends.len(), 1);

    // A reminder that would come before the person wants to hear of it waits till then.
    exec(dir.path(), &format!("UPDATE followups SET due_at = {}", server::now_ms() + 60_000)).await;
    assert_eq!(s.http("POST", &later, None, &[]).await.0, 204);
    let hours = server::person_hours::of(&s.app, &row.owner).await.unwrap();
    assert_eq!(reminder().await, hours.next_morning(server::now_ms()));
    // One that is put off follows new hours too, but does not come before it is back.
    let back = at(9);
    exec(dir.path(), &format!("UPDATE loose_ends SET snoozed_until = {back}")).await;
    assert_eq!(settings(json!({ "remindFrom": 6 })).await.0, 200);
    assert_eq!(reminder().await, back);

    // A promise's reminder follows them as well.
    let args = json!({ "what": "send the photos", "to": "Ada", "due": day.to_string() });
    server::tools::call(&s.app, &caller, "promise_track", args).await.unwrap();
    let promised = async || {
        let list = server::followups::list(&s.app, &row.owner, &row.bot.id).await.unwrap();
        list.into_iter().find(|f| f.note.contains("send the photos")).unwrap().due_at
    };
    assert_eq!(promised().await, at(9));
    assert_eq!(settings(json!({ "remindFrom": 11 })).await.0, 200);
    assert_eq!(promised().await, at(11));

    // The person says it is due on another day: that brings it back, though they had put it off.
    let sooner = json!({ "op": "update", "id": offer.id, "title": "Send the offer", "due": format!("{day}T17:00"), "from": 1 });
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n2", &format!("The offer goes out at five loose-end-op: {sooner}")).await, 1);
    assert_eq!(today(&s).await.loose_ends[0].due, Some(at(17)));

    assert_eq!(s.http("POST", &format!("/api/loose-ends/{}/done", offer.id), None, &[]).await.0, 204);
    assert_eq!(s.http("POST", &later, None, &[]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn a_new_chat_left_for_days_is_still_read_and_what_is_left_over_keeps_to_its_share() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let owner = s.app.hub.chat(&chat).await.unwrap().unwrap().owner;
    let mut feed = s.connect(None).await;
    let hours = server::person_hours::of(&s.app, &owner).await.unwrap();
    let used = async |at: i64, looks: i64, late: i64| {
        let day = hours.day(at);
        exec(dir.path(), &format!("INSERT INTO loose_end_looks (person, day, looks, late) VALUES ('{owner}', '{day}', {looks}, {late})")).await;
    };
    let now = server::now_ms();
    used(now, server::loose_ends::LOOKS_PER_DAY, 0).await;
    let op = json!({ "op": "add", "kind": "idea", "title": "A podcast about bots", "from": 1 });
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n1", &format!("An idea loose-end-op: {op}")).await, 0);

    let days = |n: i64| now + n * 86_400_000;
    used(days(3), server::loose_ends::LATE_LOOKS, server::loose_ends::LATE_LOOKS).await;
    assert_eq!(server::loose_ends::round(&s.app, days(3)).await.unwrap(), 0, "the rest of the day's looks are for what is said that day");
    assert_eq!(server::loose_ends::round(&s.app, days(5)).await.unwrap(), 1, "read from where it would have been at first");
    assert_eq!(today(&s).await.loose_ends[0].title, "A podcast about bots");
    s.shutdown().await;
}

#[tokio::test]
async fn what_waits_for_someones_mail_wakes_the_bot_when_it_comes() {
    use axum::extract::{OriginalUri, State};
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    let waits = |title: &str, line: usize| format!("{title} loose-end-op: {}", json!({ "op": "add", "kind": "next", "title": title, "waits": "Ada \"Lovelace\"", "from": line }));

    // A mail that comes in the night waits for the morning.
    exec(dir.path(), &format!("UPDATE people SET timezone = '{}'", noon_zone())).await;
    // With no mailbox to look in, nothing is waited for.
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n1", &waits("Send the plan", 1)).await, 1);
    let list = async || server::followups::list(&s.app, &row.owner, &row.bot.id).await.unwrap();
    assert!(list().await.is_empty());

    type Mail = Arc<Mutex<(bool, Vec<String>)>>;
    async fn gmail(State(m): State<Mail>, OriginalUri(uri): OriginalUri) -> axum::Json<serde_json::Value> {
        let mut m = m.lock().unwrap();
        m.1.push(uri.to_string());
        axum::Json(if m.0 { json!({ "messages": [{ "id": "a" }] }) } else { json!({ "resultSizeEstimate": 0 }) })
    }
    let mail: Mail = Default::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/gmail", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(gmail).with_state(mail.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    s.app.connections.set_gmail(server::connections::GmailAddresses { api, ..s.app.connections.gmail() });
    let sealed = s.app.secrets.seal(&json!({ "token": "tok-0001" }).to_string(), format!("connection:g:{}", row.owner).as_bytes());
    sqlx::query(
        "INSERT INTO connections (id, owner, slug, name, catalog, url, auth, secrets, status, tools, all_bots, created_at, updated_at)
         VALUES ('g', ?, 'gmail', 'Gmail', 'gmail', 'https://example.com/mcp', 'token', ?, 'connected', '[]', 1, 0, 0)",
    )
    .bind(&row.owner)
    .bind(sealed)
    .execute(&mut {
        use sqlx::Connection;
        sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap()
    })
    .await
    .unwrap();

    let before = server::now_ms() / 1000;
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n2", &waits("Send the contract", 1)).await, 1);
    let kept = list().await;
    let watch = kept[0].watch.clone().unwrap();
    assert_eq!((kept.len(), watch.kind, watch.target.as_str(), watch.every_minutes), (1, protocol::WatchKind::Mail, "Ada Lovelace", 5));

    // A look that finds none leaves it; asked is only for mail of theirs since the person said so.
    let look = async || {
        exec(dir.path(), "UPDATE followups SET next_check_at = 1 WHERE status = 'open'").await;
        server::followups::tick(&s.app, server::now_ms()).await.unwrap();
    };
    look().await;
    for _ in 0..100 {
        if list().await[0].watch.as_ref().is_some_and(|w| w.checked_at.is_some()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(list().await[0].watch.as_ref().unwrap().trouble, None);
    let asked = mail.lock().unwrap().1.remove(0);
    let since: i64 = asked.split("after%3A").nth(1).unwrap().split(['+', '&']).next().unwrap().parse().unwrap();
    assert!(asked.contains("from%3A%22Ada+Lovelace%22") && since >= before, "{asked}");

    // Once it came the bot is woken, with no word of the mail.
    mail.lock().unwrap().0 = true;
    look().await;
    let said = loop {
        let text = text_of(&feed.until_bot_message().await.1);
        if text.contains("Send the contract") {
            break text;
        }
    };
    assert!(said.contains("A new mail from Ada Lovelace came."), "{said}");
    assert!(list().await.is_empty());

    // It was about something else: the bot waits on, for what came since that look too, and the wait stays the loose
    // end's, held while it is put off and gone once it is closed.
    mail.lock().unwrap().0 = false;
    let looked: i64 = sqlx::query_scalar("SELECT closed_at FROM followups WHERE status = 'fired'").fetch_one(&s.app.hub.read).await.unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let wait_on = json!({ "note": "Tell them once Ada approved.", "mail": "ada lovelace" });
    server::tools::call(&s.app, &caller, "followup_add", wait_on.clone()).await.unwrap();
    let kept = list().await.remove(0);
    let since: i64 = sqlx::query_scalar("SELECT json_extract(watch, '$.since') FROM followups WHERE id = ?").bind(&kept.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(since <= looked, "{since} {looked}");
    let contract = today(&s).await.loose_ends.into_iter().find(|l| l.title == "Send the contract").unwrap();
    assert_eq!(s.http("POST", &format!("/api/loose-ends/{}/later", contract.id), None, &[]).await.0, 204);
    let next: i64 = sqlx::query_scalar("SELECT next_check_at FROM followups WHERE id = ?").bind(&kept.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(next, server::person_hours::of(&s.app, &row.owner).await.unwrap().next_morning(server::now_ms()));
    assert_eq!(s.http("POST", &format!("/api/loose-ends/{}/done", contract.id), None, &[]).await.0, 204);
    assert!(list().await.is_empty());

    // Closed before it came, it waits for nothing.
    // The bot's words as it was woken are the first line there.
    assert_eq!(say_and_look(&s, &mut feed, &chat, "n3", &waits("Send the invoice", 2)).await, 1);
    assert_eq!(list().await.len(), 1);
    let invoice = today(&s).await.loose_ends.into_iter().find(|l| l.title == "Send the invoice").unwrap();
    assert_eq!(s.http("POST", &format!("/api/loose-ends/{}/done", invoice.id), None, &[]).await.0, 204);
    assert!(list().await.is_empty());
    s.shutdown().await;
}
