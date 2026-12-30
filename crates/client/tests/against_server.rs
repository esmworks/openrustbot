//! The client against a real server running the script engine.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use client::{Api, ChatStore, Endpoint, Update};
use protocol::{Author, MessageStatus, ServerMsg};
use std::time::Duration;

const KEY: &str = "client-test-key-0123456789abcdef0123";

/// A server on the script engine; the agent engines point nowhere, so no test can start one.
fn config(dir: &std::path::Path) -> server::Config {
    server::Config {
        data_dir: dir.to_owned(),
        listen: "127.0.0.1:0".parse().unwrap(),
        engine: server::EngineChoice::Script,
        extra_hosts: vec![],
        idle_close: Duration::from_secs(60),
        access_key: Some(KEY.into()),
        codezal: engine::codezal::CodezalConfig { bin: "/nonexistent/codezal".into(), transcript: None, hidden: vec![] },
        codex: engine::codex::CodexConfig { bin: "/nonexistent/codex".into(), login_home: None, transcript: None, own_sandbox: true, hidden: vec![] },
        agents: engine::agents::AgentsConfig::default(),
        secret_key: None,
        public_url: None,
        access_poll: Duration::from_secs(60),
        card_waits: Default::default(),
        reaction_wait: server::reactions::WAIT,
        live_origin: None,
        assistants: false,
        local: false,
        relay: None,
        reports: None,
    }
}

async fn start(dir: &std::path::Path) -> (Endpoint, tokio::sync::oneshot::Sender<()>, tokio::task::JoinHandle<()>) {
    let app = server::open(config(dir)).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        server::serve_on(app, listener, async {
            let _ = rx.await;
        })
        .await
        .unwrap();
    });
    (Endpoint { base, key: KEY.into() }, tx, task)
}

#[tokio::test]
async fn sends_a_message_and_follows_the_answer_into_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, stop, task) = start(dir.path()).await;
    let api = Api::new(endpoint.clone());
    let chat = api.state().await.unwrap().chats[0].id.clone();
    let mut feed = client::connect(endpoint.clone(), None);
    assert_eq!(feed.recv().await.unwrap(), Update::Connected);

    api.send(&chat, &client::nonce(), "selam").await.unwrap();
    let mut store = ChatStore::default();
    let answer = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(Update::Event(e)) = feed.recv().await {
                store.apply(e);
            }
            if let Some(m) = store.messages(&chat).iter().find(|m| matches!(m.author, Author::Bot { .. })) {
                return m.clone();
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(answer.status, MessageStatus::Done);
    assert!(store.live(&chat).is_none());
    assert_eq!(store.last_rev, Some(2));

    // A file goes up first, then with a message; the name keeps its letters.
    let file = api.upload("not defteri ü.txt", "text/plain", b"kalem".to_vec()).await.unwrap();
    assert_eq!((file.name.as_str(), file.size), ("not defteri ü.txt", 5));
    let sent = api.send_with_files(&chat, &client::nonce(), "", vec![file.id.clone()], None, None).await.unwrap();
    assert!(matches!(sent.message.parts.as_slice(), [protocol::Part::File { id, .. }] if *id == file.id));
    // A larger file goes in pieces, telling how far it is, and arrives whole.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let told = seen.clone();
    let big = vec![7u8; 600 * 1024];
    let file = api.upload_with_progress("big.bin", "application/octet-stream", big, move |sent, total| told.lock().unwrap().push((sent, total))).await.unwrap();
    assert_eq!(file.size, 600 * 1024);
    let seen = seen.lock().unwrap().clone();
    assert!(seen.len() == 3 && seen.last() == Some(&(600 * 1024, 600 * 1024)), "{seen:?}");
    let tr = Api::new(endpoint.clone()).with_language("tr");
    let err = tr.send_with_files(&chat, &client::nonce(), "", vec!["nope".into()], None, None).await.unwrap_err().to_string();
    assert!(err.contains("Böyle bir dosya yok."), "{err}");

    let wrong = Api::new(Endpoint { key: "nope".into(), ..endpoint });
    let err = wrong.state().await.unwrap_err().to_string();
    assert!(err.contains("401"), "{err}");

    let _ = stop.send(());
    task.await.unwrap();
}

#[tokio::test]
async fn the_feed_reconnects_after_a_restart_and_brings_only_new_events() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, stop, task) = start(dir.path()).await;
    let port = endpoint.base.rsplit(':').next().unwrap().to_owned();
    let api = Api::new(endpoint.clone());
    let chat = api.state().await.unwrap().chats[0].id.clone();
    let mut feed = client::connect(endpoint.clone(), None);
    api.send(&chat, "a", "one").await.unwrap();
    let mut revs = vec![];
    while revs.len() < 2 {
        if let Some(Update::Event(ServerMsg::Message { rev, .. })) = feed.recv().await {
            revs.push(rev);
        }
    }
    let _ = stop.send(());
    task.await.unwrap();

    // Same data, same port: the feed must find the server again on its own.
    let app = server::open(config(dir.path())).await.unwrap();
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await.unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        server::serve_on(app, listener, async {
            let _ = rx.await;
        })
        .await
        .unwrap();
    });
    api.send(&chat, "b", "two").await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        while revs.len() < 4 {
            if let Some(Update::Event(ServerMsg::Message { rev, .. })) = feed.recv().await {
                revs.push(rev);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(revs, [1, 2, 3, 4], "nothing twice, nothing lost");
    let _ = tx.send(());
    task.await.unwrap();
}

#[tokio::test]
async fn the_panels_change_a_bot_its_notes_routines_and_providers() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, stop, task) = start(dir.path()).await;
    let api = Api::new(endpoint);
    let state = api.state().await.unwrap();
    let bot = state.bots[0].id.clone();

    let chat = api.new_chat(&bot, Some("Plan")).await.unwrap();
    assert_eq!((chat.bot.as_str(), chat.title.as_str()), (bot.as_str(), "Plan"));

    let made = api.create_bot(&protocol::CreateBot { name: "Kahve".into(), ..Default::default() }).await.unwrap();
    assert_eq!((made.bot.name.as_str(), made.chat.bot.as_str()), ("Kahve", made.bot.id.as_str()));
    assert!(api.state().await.unwrap().bots.iter().any(|b| b.id == made.bot.id));
    let renamed = api.rename_chat(&made.chat.id, "Sabah kahvesi").await.unwrap();
    assert_eq!((renamed.id.as_str(), renamed.title.as_str()), (made.chat.id.as_str(), "Sabah kahvesi"));

    // An archived bot stays in the person's list, marked, so a client can offer it back.
    let archive = |on| protocol::UpdateBot { archived: Some(on), ..Default::default() };
    assert_eq!(api.update_bot(&made.bot.id, &archive(true)).await.unwrap().archived, Some(true));
    let listed = api.state().await.unwrap().bots.into_iter().find(|b| b.id == made.bot.id).unwrap();
    assert_eq!(listed.archived, Some(true));
    assert_ne!(api.update_bot(&made.bot.id, &archive(false)).await.unwrap().archived, Some(true));

    let change = protocol::UpdateBot { instructions: Some("Kısa yaz.".into()), model: Some("haiku".into()), ..Default::default() };
    let changed = api.update_bot(&bot, &change).await.unwrap();
    assert_eq!((changed.instructions.as_deref(), changed.model.as_deref()), (Some("Kısa yaz."), Some("haiku")));

    let everyone = protocol::BotShares { shares: vec![protocol::BotShare { person: None, level: protocol::ShareLevel::Talk }], ..Default::default() };
    assert_eq!(api.set_bot_shares(&bot, &everyone).await.unwrap().shares, everyone.shares);
    assert_eq!(api.bot_shares(&bot).await.unwrap(), everyone);

    let note = api.new_note(Some(&bot), &protocol::NewNote { text: "Faturalar ayın 5inde.".into(), essential: false }).await.unwrap();
    api.edit_note(&note.id, &protocol::EditNote { essential: Some(true), ..Default::default() }).await.unwrap();
    let notes = api.notes(Some(&bot)).await.unwrap();
    assert!(notes.notes.iter().any(|n| n.id == note.id && n.essential) && notes.essential_bytes > 0);
    api.forget_note(&note.id).await.unwrap();
    assert!(api.notes(Some(&bot)).await.unwrap().notes.is_empty());
    api.new_note(None, &protocol::NewNote { text: "Adım Ada.".into(), essential: true }).await.unwrap();
    assert_eq!(api.notes(None).await.unwrap().notes.len(), 1);

    let daily = protocol::Schedule::Daily { time: "08:30".into() };
    let routine = protocol::NewRoutine { name: "Özet".into(), prompt: "Özetle".into(), schedule: daily, timezone: "Europe/Istanbul".into(), enabled: Some(true), steps: None, settings: None, layout: None, notes: None };
    let routine = api.new_routine(&bot, &routine).await.unwrap();
    let off = api.edit_routine(&routine.id, &protocol::EditRoutine { enabled: Some(false), ..Default::default() }).await.unwrap();
    assert!(!off.enabled);
    api.run_routine(&routine.id).await.unwrap();
    api.delete_routine(&routine.id).await.unwrap();

    let set = protocol::SetProvider { key: Some("test-key-not-real".into()), base_url: None };
    assert!(api.set_provider("openrouter", &set).await.unwrap().set);
    assert!(api.providers().await.unwrap().iter().any(|p| p.id == "openrouter" && p.set));
    api.delete_provider("openrouter").await.unwrap();
    assert!(api.providers().await.unwrap().iter().all(|p| !p.set));

    let group = api.new_group("İş").await.unwrap();
    let renamed = api.edit_group(&group.id, &protocol::EditGroup { name: Some("Muhasebe".into()), ..Default::default() }).await.unwrap();
    assert_eq!(renamed.name, "Muhasebe");
    let moved = api.update_bot(&bot, &protocol::UpdateBot { group: Some(group.id.clone()), ..Default::default() }).await.unwrap();
    assert_eq!(moved.group.as_deref(), Some(group.id.as_str()));
    // An empty group takes the bot out of its group.
    let out = api.update_bot(&bot, &protocol::UpdateBot { group: Some(String::new()), ..Default::default() }).await.unwrap();
    assert_eq!(out.group, None);
    api.update_bot(&bot, &protocol::UpdateBot { group: Some(group.id.clone()), ..Default::default() }).await.unwrap();
    // Removing a group keeps its bots, now in no group.
    api.delete_group(&group.id).await.unwrap();
    let state = api.state().await.unwrap();
    assert!(state.groups.is_empty() && state.bots.iter().all(|b| b.group.is_none()));

    // The day and the usage report are asked with their values in a query, a zone with a `+` among them.
    api.today(0, Some("Etc/GMT+3")).await.unwrap();
    assert_eq!(api.usage(7, Some(&bot)).await.unwrap().days, 7);

    // The owner's access key is no device session, so there is none to end.
    assert!(api.sessions().await.unwrap().sessions.iter().all(|s| !s.current));
    let _ = stop.send(());
    task.await.unwrap();
}

#[tokio::test]
async fn a_backup_file_goes_to_the_server_as_it_is_read_and_its_import_is_followed() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, stop, task) = start(&dir.path().join("data")).await;
    let api = Api::new(endpoint).with_language("tr");
    // Larger than one read of the file, so the body is sent in pieces.
    let file = dir.path().join("eski.ybk");
    std::fs::write(&file, vec![b'x'; 3 << 20]).unwrap();

    let upload = api.upload_leafbot_backup(&file).await.unwrap().upload;
    api.start_leafbot_import(&protocol::StartLeafbotImport { upload, password: "parola".into() }).await.unwrap();
    let shown = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let shown = api.leafbot_import().await.unwrap();
            if shown.state != protocol::LeafbotImportState::Running {
                return shown;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!((shown.state, shown.error.as_deref()), (protocol::LeafbotImportState::Failed, Some("Bu dosya eski Leaf Bot uygulamasının bir yedeği değil.")));
    let _ = stop.send(());
    task.await.unwrap();
}

#[tokio::test]
async fn a_call_the_server_refuses_fails_with_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, stop, task) = start(dir.path()).await;
    let api = Api::new(endpoint.clone());
    let chat = api.state().await.unwrap().chats[0].id.clone();
    let (line, feed) = client::CallLine::new();
    let refused = api.voice_call(&chat, feed, |_| {}).await.unwrap_err();
    assert!(refused.to_string().starts_with("Calls are off"), "{refused}");
    drop(line);
    let _ = stop.send(());
    task.await.unwrap();
}

#[tokio::test]
async fn a_chat_read_here_is_told_to_the_persons_other_devices() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, stop, task) = start(dir.path()).await;
    let api = Api::new(endpoint.clone());
    let chat = api.state().await.unwrap().chats[0].id.clone();
    let mut other = client::connect(endpoint, None);
    assert_eq!(other.recv().await.unwrap(), Update::Connected);
    api.read_chat(&chat, 7).await.unwrap();
    loop {
        if let Update::Event(ServerMsg::ChatsRead { reads, .. }) = other.recv().await.unwrap() {
            assert_eq!(reads, [protocol::ChatRead { chat, at: 7 }]);
            break;
        }
    }
    assert!(client::not_there(&api.read_chat("nothing", 7).await.unwrap_err()));
    assert!(client::no_such_route(&api.read_chat("nothing/more", 7).await.unwrap_err()));
    drop(other);
    let _ = stop.send(());
    task.await.unwrap();
}
