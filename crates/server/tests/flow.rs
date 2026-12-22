//! The server end to end with the script engine: HTTP, the WebSocket feed and restarts.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{MessageStatus, Part, ServerMsg};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn access_needs_the_key_a_known_host_and_no_web_origin() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    assert_eq!(s.http("GET", "/api/health", None, &[("Authorization", "")]).await.0, 200);
    assert_eq!(s.http("GET", "/api/state", None, &[("Authorization", "")]).await.0, 401);
    assert_eq!(s.http("GET", "/api/state", None, &[("Authorization", "Bearer wrong")]).await.0, 401);
    assert_eq!(s.http("GET", "/api/state", None, &[("Host", "evil.example:80")]).await.0, 403);
    assert_eq!(s.http("GET", "/api/state", None, &[("Origin", "null")]).await.0, 403);
    assert_eq!(s.http("GET", "/api/state", None, &[("Origin", "https://evil.example")]).await.0, 403);
    assert_eq!(s.http("GET", "/api/state", None, &[]).await.0, 200);
    let (status, body) = s.http("POST", "/api/chats/nope/messages", Some(r#"{"clientNonce":"n","text":"x"}"#), &[]).await;
    assert_eq!(status, 404, "{body}");
    s.shutdown().await;
}

/// A client asks an idle feed for a pong to know the socket is alive (the iPhone app does, since its system answers
/// the server's own pings unseen): the server answers while it has nothing to send.
#[tokio::test]
async fn an_idle_feed_answers_a_ping() {
    use futures_util::{SinkExt, StreamExt};
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut feed = s.connect(None).await;
    // Past the `hello` the server sends first.
    let _ = feed.next().await;
    feed.ws.send(tokio_tungstenite::tungstenite::Message::Ping(b"alive?".to_vec().into())).await.unwrap();
    let pong = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let tokio_tungstenite::tungstenite::Message::Pong(data) = feed.ws.next().await.unwrap().unwrap() {
                return data;
            }
        }
    })
    .await
    .expect("a pong in time");
    assert_eq!(pong.as_ref(), b"alive?");
    s.shutdown().await;
}

/// A turn whose end the database refuses (a full disk) is saved once it takes writes again, instead of showing as
/// running until the server restarts.
#[tokio::test]
async fn a_turn_end_the_database_refused_is_saved_when_it_takes_writes_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join(server::db_seal::DB));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("CREATE TRIGGER refuse_end BEFORE UPDATE OF status ON turns WHEN NEW.status != 'running' BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END")
        .execute(&mut conn)
        .await
        .unwrap();
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "hello").await;
    let running = || async { sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM turns WHERE status = 'running'").fetch_one(&s.app.hub.read).await.unwrap() };
    // The turn starts, ends, and its end is refused: the database still says running.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while (running().await == 0 || s.app.hub.running_turn(&chat).await.is_some()) && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(running().await, 1, "the end was refused");
    assert!(!s.app.hub.save_unsaved_ends().await, "still refused");

    sqlx::query("DROP TRIGGER refuse_end").execute(&mut conn).await.unwrap();
    assert!(s.app.hub.save_unsaved_ends().await);
    assert_eq!(running().await, 0);
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.status, MessageStatus::Done, "{answer:?}");
    s.shutdown().await;
}

/// A client only says `subscribe` on the feed: a message far larger than that closes it, and others go on.
#[tokio::test]
async fn a_huge_message_from_a_client_closes_its_feed_and_no_other() {
    use futures_util::{SinkExt, StreamExt};
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut big = s.connect(None).await;
    assert!(matches!(big.next().await, ServerMsg::Hello { .. }));
    let mut other = s.connect(None).await;
    assert!(matches!(other.next().await, ServerMsg::Hello { .. }));
    let _ = big.ws.send(tokio_tungstenite::tungstenite::Message::Text("x".repeat(1024 * 1024).into())).await;
    let closed = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match big.ws.next().await {
                None | Some(Err(_)) | Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_))) => return,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the feed that sent it is closed");
    let chat = s.chat().await;
    assert!(s.send(&chat, "n1", "merhaba").await.created);
    assert!(matches!(other.next().await, ServerMsg::Message { .. }), "the other feed goes on");
}

#[tokio::test]
async fn a_message_streams_the_answer_and_a_resent_nonce_is_handled_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { rev: 0, .. }));

    let sent = s.send(&chat, "n1", "merhaba tool").await;
    assert!(sent.created);
    let again = s.send(&chat, "n1", "merhaba tool").await;
    assert!(!again.created);
    assert_eq!(again.message.id, sent.message.id);

    let (seen, answer) = feed.until_bot_message().await;
    assert!(matches!(&seen[0], ServerMsg::Message { message, .. } if message.client_nonce.as_deref() == Some("n1")));
    assert!(seen.iter().any(|m| matches!(m, ServerMsg::TurnStarted { .. })));
    let streamed: String = seen
        .iter()
        .filter_map(|m| match m {
            ServerMsg::Delta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(streamed, text_of(&answer));
    assert_eq!(text_of(&answer).replace("\n\n", ""), "You wrote: merhaba tool");
    assert!(answer.parts.iter().any(|p| matches!(p, Part::Tool { status: protocol::ToolStatus::Completed, .. })));
    assert_eq!(answer.status, MessageStatus::Done);

    // The resent nonce started no second turn.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let mut late = s.connect(Some(0)).await;
    let mut bot_messages = 0;
    loop {
        match late.next().await {
            ServerMsg::Message { message, .. } if matches!(message.author, protocol::Author::Bot { .. }) => bot_messages += 1,
            ServerMsg::Message { .. } | ServerMsg::Hello { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
        if bot_messages == 1 {
            break;
        }
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_thought_streams_apart_from_the_answer_and_is_kept_ended() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));

    s.send(&chat, "n1", "think first").await;
    let (seen, answer) = feed.until_bot_message().await;
    let thought: String = seen
        .iter()
        .filter_map(|m| match m {
            ServerMsg::Thought { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(thought.contains("for a thought first"), "{thought}");
    let first = |f: fn(&ServerMsg) -> bool| seen.iter().position(f).unwrap();
    assert!(first(|m| matches!(m, ServerMsg::Thought { .. })) < first(|m| matches!(m, ServerMsg::Delta { .. })));
    // Kept, ended, before the answer, and out of the answer's text.
    match &answer.parts[0] {
        Part::Thought { text, started_at, ended_at: Some(ended) } => {
            assert_eq!(text, &thought);
            assert!(ended >= started_at);
        }
        other => panic!("not an ended thought: {other:?}"),
    }
    assert_eq!(text_of(&answer), "You wrote: think first");

    // A thought without words is shown live but not kept.
    s.send(&chat, "n2", "blank tool").await;
    let (seen, answer) = feed.until_bot_message().await;
    assert!(seen.iter().any(|m| matches!(m, ServerMsg::Thought { text, .. } if text.is_empty())));
    assert!(!answer.parts.iter().any(|p| matches!(p, Part::Thought { .. })), "{:?}", answer.parts);
    s.shutdown().await;
}

#[tokio::test]
async fn reconnecting_with_since_brings_only_what_was_missed() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    feed.next().await;
    s.send(&chat, "a", "first").await;
    let (_, first) = feed.until_bot_message().await;
    let first_rev = 2; // the person's message is rev 1, the answer rev 2
    drop(feed);
    s.send(&chat, "b", "second").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;

    let mut feed = s.connect(Some(first_rev)).await;
    let ServerMsg::Hello { rev, .. } = feed.next().await else { panic!("hello first") };
    assert_eq!(rev, 4);
    let mut revs = vec![];
    for _ in 0..2 {
        match feed.next().await {
            ServerMsg::Message { rev, message, .. } => {
                assert_ne!(message.id, first.id);
                revs.push(rev);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(revs, [3, 4]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_rev_kept_from_another_history_is_answered_with_the_servers_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    feed.next().await;
    s.send(&chat, "a", "first").await;
    feed.until_bot_message().await;
    drop(feed);

    // A phone that kept rev 500 from a server that was at this address before.
    let mut feed = s.connect(Some(500)).await;
    let ServerMsg::Hello { rev, .. } = feed.next().await else { panic!("hello first") };
    assert_eq!(rev, 2, "hello names this server's last change, lower than what the client kept");
    s.shutdown().await;
}

#[tokio::test]
async fn a_client_joining_mid_turn_gets_the_parts_so_far() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n", "slow and long enough to join in the middle").await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let mut feed = s.connect(Some(1)).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));
    let ServerMsg::TurnSnapshot { parts, .. } = feed.next().await else { panic!("snapshot after hello") };
    let mut text = match &parts[..] {
        [Part::Text { text }] => text.clone(),
        other => panic!("unexpected parts {other:?}"),
    };
    assert!(!text.is_empty());
    let (rest, answer) = feed.until_bot_message().await;
    for m in rest {
        if let ServerMsg::Delta { text: t, .. } = m {
            text.push_str(&t);
        }
    }
    assert_eq!(text, text_of(&answer), "snapshot + deltas = saved text, nothing twice");
    s.shutdown().await;
}

#[tokio::test]
async fn stop_ends_the_turn_as_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n", "slow text that is long enough to stop").await;
    loop {
        if let ServerMsg::Delta { .. } = feed.next().await {
            break;
        }
    }
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await.0, 204);
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.status, MessageStatus::Stopped);
    assert!(text_of(&answer).len() < "You wrote: slow text that is long enough to stop".len());
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_that_is_only_stop_stops_the_turn_and_starts_none() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n", "slow text that is long enough to stop").await;
    loop {
        if let ServerMsg::Delta { .. } = feed.next().await {
            break;
        }
    }
    s.send(&chat, "d", "Dur!").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.status, MessageStatus::Stopped);
    // The word is in the chat, and no turn answers it.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none());
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT author_kind, text FROM messages WHERE chat = ? ORDER BY rowid").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert!(rows.iter().any(|(_, t)| t == "Dur!"), "the word is kept in the chat: {rows:?}");
    assert_eq!(rows.iter().filter(|(k, _)| k == "bot").count(), 1, "nothing answers the word: {rows:?}");

    // With no turn going, the word is an ordinary message.
    s.send(&chat, "e", "stop").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(text_of(&answer), "You wrote: stop");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_cut_by_a_restart_comes_back_interrupted_and_can_continue() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n", "slow text long enough to outlive a restart").await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let mut feed = s.connect(Some(1)).await;
    feed.next().await;
    let ServerMsg::Message { message, .. } = feed.next().await else { panic!("interrupted message") };
    assert_eq!(message.status, MessageStatus::Interrupted);
    let written = text_of(&message);
    assert!(written.starts_with("You wrote: slow"), "{written:?}");

    // A double tap: the second request may arrive before the first turn opens; it must not ask twice.
    let path = format!("/api/chats/{chat}/continue");
    let (first, second) = tokio::join!(s.http("POST", &path, None, &[]), s.http("POST", &path, None, &[]));
    // Either request may be handled first; one of them continues and the other finds the chat busy or idle.
    assert!([first.0, second.0].contains(&204), "{first:?} {second:?}");
    assert!([204, 409].contains(&first.0) && [204, 409].contains(&second.0), "{first:?} {second:?}");
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.status, MessageStatus::Done);
    assert!(text_of(&answer).contains("Continue from where it stopped"));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let turns: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(turns, 2, "the cut turn and one continue");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_cut_by_a_restart_is_told_to_the_agent_when_the_person_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n", "slow text long enough to outlive a restart").await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n2", "something else").await;
    let mut answer = feed.until_bot_message().await.1;
    // The cut turn's own message is closed as the server starts.
    while answer.status == MessageStatus::Interrupted {
        answer = feed.until_bot_message().await.1;
    }
    assert!(text_of(&answer).contains("cut off part way when the server stopped"), "{}", text_of(&answer));
    // Told once.
    s.send(&chat, "n3", "and more").await;
    let (_, answer) = feed.until_bot_message().await;
    assert!(!text_of(&answer).contains("cut off"), "{}", text_of(&answer));
    s.shutdown().await;
}

#[tokio::test]
async fn many_writers_at_once_never_meet_a_busy_database() {
    let dir = tempfile::tempdir().unwrap();
    let s = Arc::new(Server::start(dir.path()).await);
    let chat = s.chat().await;
    let mut tasks = vec![];
    for i in 0..40 {
        let s = s.clone();
        let chat = chat.clone();
        tasks.push(tokio::spawn(async move {
            if i % 2 == 0 {
                s.send(&chat, &format!("n{i}"), &format!("message {i}")).await;
            } else {
                assert_eq!(s.http("GET", "/api/state", None, &[]).await.0, 200);
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE author_kind = 'person'")
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(rows, 20);
    match Arc::try_unwrap(s) {
        Ok(s) => s.shutdown().await,
        Err(_) => panic!("server still shared"),
    }
}

#[tokio::test]
async fn what_the_person_writes_while_the_bot_works_is_answered_in_one_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "1", "slow say \"bir\"").await;
    s.send(&chat, "2", "say \"iki\"").await;
    s.send(&chat, "3", "say \"üç\"").await;
    let answers = async || -> Vec<String> {
        sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at, id").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap()
    };
    for _ in 0..500 {
        if answers().await.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Time for a third turn, were there one.
    tokio::time::sleep(Duration::from_millis(500)).await;
    // The script answers the last paragraph of what it is given: the two waiting messages went as one.
    assert_eq!(answers().await, vec!["bir".to_owned(), "üç".to_owned()]);
    let turns: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(turns, 2);
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_that_sends_nothing_for_long_is_stopped_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.app.runners.stall_secs.store(1, std::sync::atomic::Ordering::Relaxed);
    let chat = s.chat().await;
    s.send(&chat, "1", "slowest words that take minutes").await;
    let mut error = None;
    for _ in 0..300 {
        error = sqlx::query_scalar::<_, Option<String>>("SELECT error FROM messages WHERE chat = ? AND author_kind = 'bot' AND status = 'failed'")
            .bind(&chat)
            .fetch_optional(&s.app.hub.read)
            .await
            .unwrap()
            .flatten();
        if error.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let error = error.expect("the turn was stopped");
    assert!(error.contains("sent nothing for 1 seconds"), "{error}");
    // The chat takes the next message.
    s.send(&chat, "2", "say \"devam\"").await;
    for _ in 0..300 {
        let said: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
        if said.iter().any(|t| t == "devam") {
            s.shutdown().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the next message got no answer");
}

#[tokio::test]
async fn a_turn_whose_session_is_lost_runs_again_in_a_new_one_told_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot_said = async || -> Vec<(String, String)> {
        sqlx::query_as("SELECT author_kind, text FROM messages WHERE chat = ? AND author_kind <> 'person' ORDER BY created_at, id").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap()
    };
    s.send(&chat, "1", "say \"first answer\"").await;
    for _ in 0..300 {
        if bot_said().await.iter().any(|(_, t)| t == "first answer") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let session: String = sqlx::query_scalar("SELECT session_id FROM chats WHERE id = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    s.send(&chat, "2", "lose-session say \"back again\"").await;
    for _ in 0..300 {
        if bot_said().await.iter().any(|(_, t)| t == "back again") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let said = bot_said().await;
    assert!(said.iter().any(|(k, t)| k == "bot" && t == "back again"), "{said:?}");
    assert!(said.iter().any(|(k, t)| k == "system" && t.contains("could not be found")), "{said:?}");
    // Nothing of the failed run is left, and the chat is on a new session that was told it.
    let failed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND status = 'failed'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(failed, 0);
    let (now, handoff): (String, i64) = sqlx::query_as("SELECT session_id, handoff FROM chats WHERE id = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(now != session && handoff == 0);
    s.shutdown().await;
}

#[tokio::test]
async fn words_waiting_behind_a_turn_when_the_server_stopped_are_answered_when_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "1", "slowest words cut by the restart").await;
    s.send(&chat, "2", "say \"answered after the restart\"").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // A line of the server's own after the words (a retry, an account resting) does not answer them.
    s.app.hub.add_system_message(&chat, "Trying again on another account.").await.unwrap();
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let bot_said = async || -> Vec<(String, String)> {
        sqlx::query_as("SELECT status, text FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at, id").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap()
    };
    for _ in 0..300 {
        if bot_said().await.iter().any(|(_, t)| t == "answered after the restart") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let said = bot_said().await;
    // The cut turn stays cut; the words after it get their answer, once.
    assert_eq!(said.iter().filter(|(st, _)| st == "interrupted").count(), 1, "{said:?}");
    assert_eq!(said.iter().filter(|(_, t)| t == "answered after the restart").count(), 1, "{said:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn words_saved_while_a_turn_opens_that_it_did_not_take_still_wait() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    // The runner takes the first words; the second are saved before the turn opens but reach the runner after.
    let taken = s.app.hub.add_person_message(&chat, &s.app.owner, "1", "taken by the turn").await.unwrap();
    s.app.hub.add_person_message(&chat, &s.app.owner, "2", "written as it opened").await.unwrap();
    s.app.hub.start_turn(&row, &[taken.message.id]).await.unwrap();
    let waiting: Vec<Vec<Part>> = s.app.hub.unanswered_since(&chat, 0).await.unwrap().into_iter().map(|(_, parts, _)| parts).collect();
    assert!(matches!(&waiting[..], [only] if matches!(&only[..], [Part::Text { text }] if text == "written as it opened")), "{waiting:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_whose_same_step_keeps_failing_is_stopped_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "1", "keep failing 8").await;
    let mut error = None;
    for _ in 0..300 {
        error = sqlx::query_scalar::<_, Option<String>>("SELECT error FROM messages WHERE chat = ? AND author_kind = 'bot' AND status = 'failed'")
            .bind(&chat)
            .fetch_optional(&s.app.hub.read)
            .await
            .unwrap()
            .flatten();
        if error.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let error = error.expect("the turn was stopped");
    assert!(error.contains("(Bash make test) failed 5 times in a row"), "{error}");
    // What the step last said went wrong is told with the stop, so the person need not open the step to see it.
    assert!(error.ends_with("The last error was:\nmake: *** [test] Error 1"), "{error}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_failed_step_tells_and_keeps_why_it_failed() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));
    s.send(&chat, "1", "failing 1").await;
    let (seen, answer) = feed.until_bot_message().await;
    let why = Some("make: *** [test] Error 1".to_owned());
    assert!(seen.iter().any(|m| matches!(m, ServerMsg::Tool { status: protocol::ToolStatus::Failed, error, .. } if *error == why)), "{seen:?}");
    assert!(answer.parts.iter().any(|p| matches!(p, Part::Tool { error, .. } if *error == why)), "{:?}", answer.parts);
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_lost_in_the_middle_leaves_no_second_beginning_in_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));
    s.send(&chat, "1", "cut off").await;
    let (seen, answer) = feed.until_bot_message().await;
    assert!(seen.iter().any(|m| matches!(m, ServerMsg::TurnSnapshot { parts, .. } if parts.as_slice() == [Part::Text { text: "You wrote".into() }])), "the apps are told what is left: {seen:?}");
    let [Part::Text { text }] = answer.parts.as_slice() else { panic!("{:?}", answer.parts) };
    assert_eq!(text, "You wrote: cut off");
    s.shutdown().await;
}

#[tokio::test]
async fn a_retry_of_the_models_service_is_told_in_the_chat_apart_from_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "1", "retrying then answer").await;
    for _ in 0..300 {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT author_kind, text FROM messages WHERE chat = ? ORDER BY created_at")
            .bind(&chat)
            .fetch_all(&s.app.hub.read)
            .await
            .unwrap();
        let told = rows.iter().any(|(k, t)| k == "system" && t.contains("being asked again (try 1 of 10)"));
        let answered = rows.iter().any(|(k, t)| k == "bot" && t.contains("You wrote") && !t.contains("asked again"));
        if told && answered {
            s.shutdown().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the retry was not told apart from the answer");
}

#[tokio::test]
async fn continue_starts_no_turn_for_a_paused_or_archived_bot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/chats/{chat}/continue");
    let bot_path = format!("/api/bots/{bot}");
    let patch = |body: &'static str| s.http("PATCH", &bot_path, Some(body), &[]);

    assert_eq!(patch(r#"{"paused":true}"#).await.0, 200);
    let (status, body) = s.http("POST", &path, None, &[]).await;
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("paused"), "{body}");

    assert_eq!(patch(r#"{"paused":false}"#).await.0, 200);
    assert_eq!(patch(r#"{"archived":true}"#).await.0, 200);
    let (status, body) = s.http("POST", &path, None, &[]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("archived"), "{body}");

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none(), "no turn was started");
    s.shutdown().await;
}
