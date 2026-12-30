//! What is saved in a chat while its bot works keeps its place in the bot's answer, which is one message saved at the
//! end: without it the whole answer would stand under the person's later words and under the pictures it speaks of.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{FileInfo, Part, ServerMsg, ToolStatus};

fn text(t: &str) -> Part {
    Part::Text { text: t.into() }
}

#[tokio::test]
async fn messages_saved_while_a_turn_runs_keep_their_place_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let hub = &s.app.hub;
    let row = hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));
    let owner: String = sqlx::query_scalar("SELECT owner FROM chats WHERE id = ?").bind(&chat).fetch_one(&hub.read).await.unwrap();
    let person = hub.person(&owner).await.unwrap().unwrap();
    let file = FileInfo { id: "f".into(), name: "a.png".into(), mime: "image/png".into(), size: 1 };

    let turn = hub.start_turn(&row, &[]).await.unwrap();
    hub.add_bot_file(&chat, &row.bot, &file).await.unwrap();
    hub.text(&chat, "Here is the page.").await.unwrap();
    hub.tool(&chat, "s", Some("Bash"), ToolStatus::Running).await.unwrap();
    let picture = hub.add_bot_file(&chat, &row.bot, &file).await.unwrap();
    hub.tool(&chat, "s", None, ToolStatus::Completed).await.unwrap();
    hub.text(&chat, "I go on").await.unwrap();
    let asked = hub.add_person_message_with(&chat, &person, "n", "and this too", &[], None).await.unwrap().message;
    hub.text(&chat, " with it.").await.unwrap();
    hub.text(&chat, "\n\nThat too.").await.unwrap();

    let place = |id: &str| Part::Message { id: id.to_owned() };
    let step = Part::Tool { id: "s".into(), name: "Bash".into(), status: ToolStatus::Completed, title: None, error: None };
    let expected = vec![text("Here is the page."), step, place(&picture.id), text("I go on with it."), place(&asked.id), text("That too.")];
    assert_eq!(hub.live_parts(&chat).await.unwrap().1, expected, "the first picture came before any words");
    // A restart now would find the places too.
    hub.save_live(&chat).await.unwrap();
    let kept: String = sqlx::query_scalar("SELECT parts FROM turns WHERE id = ?").bind(&turn).fetch_one(&hub.read).await.unwrap();
    assert_eq!(serde_json::from_str::<Vec<Part>>(&kept).unwrap(), expected);

    let answer = hub.end_turn(&chat, &engine::End::Done).await.unwrap().unwrap();
    assert_eq!(answer.parts, expected);
    // An app that followed along holds the same turn, by the same rules.
    let mut live = vec![];
    loop {
        match feed.next().await {
            ServerMsg::Message { message, .. } if message.turn.is_some() => break,
            ServerMsg::Delta { text, .. } => protocol::turn_parts::add_words(&mut live, &text),
            ServerMsg::TurnPlaced { message, .. } => assert!(protocol::turn_parts::place(&mut live, &message)),
            ServerMsg::Tool { id, name, status: ToolStatus::Running, .. } => live.push(Part::Tool { id, name, status: ToolStatus::Completed, title: None, error: None }),
            _ => {}
        }
    }
    assert_eq!(live, expected);

    // A copy of the chat names its own copies.
    let last: String = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND turn = ?").bind(&chat).bind(&turn).fetch_one(&hub.read).await.unwrap();
    let copy = hub.fork(&owner, &chat, &last, "copy").await.unwrap();
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? ORDER BY created_at, id").bind(&copy.id).fetch_all(&hub.read).await.unwrap();
    let parts: String = sqlx::query_scalar("SELECT parts FROM messages WHERE chat = ? AND turn = ?").bind(&copy.id).bind(&turn).fetch_one(&hub.read).await.unwrap();
    let named: Vec<String> = serde_json::from_str::<Vec<Part>>(&parts).unwrap().into_iter().filter_map(|p| if let Part::Message { id } = p { Some(id) } else { None }).collect();
    assert_eq!(named, ids[1..3]);
    s.shutdown().await;
}
