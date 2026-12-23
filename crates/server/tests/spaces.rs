//! Team spaces: the owner and the admins make them and say who is in them; a bot put in one opens to its members,
//! who talk with it (or change it, when the space lets them), and closes to whoever leaves. The state, the routes and
//! the live feed agree on who has what.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use openrustbot_account::mail::Memory;
use protocol::account::*;
use protocol::{DeviceToken, Group, ServerMsg, SpaceKind};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Accounts {
    addr: std::net::SocketAddr,
    mail: Arc<Memory>,
    _dir: tempfile::TempDir,
}

impl Accounts {
    async fn start() -> Accounts {
        let dir = tempfile::tempdir().unwrap();
        let mail = Arc::new(Memory::default());
        let app = openrustbot_account::open(openrustbot_account::Config {
            data_dir: dir.path().to_owned(),
            issuer: "https://account.example.com".into(),
            mailer: mail.clone(),
            clock: openrustbot_account::system_clock(),
            apns: None,
            caller_header: axum::http::HeaderName::from_static("x-forwarded-for"),
        })
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(openrustbot_account::serve(app, listener, std::future::pending()));
        Accounts { addr, mail, _dir: dir }
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    async fn http(&self, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> (u16, String) {
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len());
        if let Some(t) = token {
            req.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(&body);
        let mut stream = tokio::net::TcpStream::connect(self.addr).await.unwrap();
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).await.unwrap();
        (out[9..12].parse().unwrap(), out.split_once("\r\n\r\n").map(|(_, b)| b.to_owned()).unwrap_or_default())
    }

    async fn ok<T: serde::de::DeserializeOwned>(&self, method: &str, path: &str, token: &str, body: Option<Value>) -> T {
        let (status, text) = self.http(method, path, Some(token), body).await;
        assert!(status == 200, "{method} {path}: {status} {text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn sign_in(&self, address: &str) -> SignedIn {
        assert_eq!(self.http("POST", "/v1/signin/start", None, Some(json!({ "email": address }))).await.0, 204);
        let code = self.mail.last_to(address).unwrap().subject.split(' ').next().unwrap().to_owned();
        let (status, text) = self.http("POST", "/v1/signin/finish", None, Some(json!({ "email": address, "code": code, "device": "Mac" }))).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn join(&self, server: &str, by: &str, who: &SignedIn) {
        let invite: Invite = self.ok("POST", &format!("/v1/servers/{server}/invites"), by, Some(json!({ "email": who.account.email, "role": "member" }))).await;
        let _: AccountServer = self.ok("POST", &format!("/v1/invites/{}/accept", invite.id), &who.token, None).await;
    }
}

async fn as_(s: &Server, token: &str, method: &str, path: &str, body: Option<Value>) -> (u16, String) {
    let auth = if token.is_empty() { String::new() } else { format!("Bearer {token}") };
    let body = body.map(|b| b.to_string());
    s.http(method, path, body.as_deref(), &[("Authorization", &auth)]).await
}

async fn device(s: &Server, a: &Accounts, server: &str, who: &SignedIn) -> DeviceToken {
    let t: Ticket = a.ok("POST", &format!("/v1/servers/{server}/tickets"), &who.token, None).await;
    let (status, text) = as_(s, "", "POST", "/api/sessions/ticket", Some(json!({ "ticket": t.token, "device": "Mac" }))).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

/// A linked server with Ada as the owner (the access key) and Bob and Carol as members.
async fn three(dir: &std::path::Path) -> (Accounts, Server, DeviceToken, DeviceToken) {
    let a = Accounts::start().await;
    let s = Server::start_with(dir, |c| c.access_poll = Duration::from_millis(100)).await;
    let ada = a.sign_in("ada@example.com").await;
    let bob = a.sign_in("bob@example.com").await;
    let carol = a.sign_in("carol@example.com").await;
    let link: LinkToken = a.ok("POST", "/v1/servers", &ada.token, Some(json!({ "name": "Home" }))).await;
    assert_eq!(as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url(), "token": link.token }))).await.0, 200);
    a.join(&link.server, &ada.token, &bob).await;
    a.join(&link.server, &ada.token, &carol).await;
    let b = device(&s, &a, &link.server, &bob).await;
    let c = device(&s, &a, &link.server, &carol).await;
    (a, s, b, c)
}

async fn state_of(s: &Server, token: &str) -> protocol::ServerState {
    let (status, text) = as_(s, token, "GET", "/api/state", None).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

fn group_in(st: &protocol::ServerState, id: &str) -> Option<Group> {
    st.groups.iter().find(|g| g.id == id).cloned()
}

/// Reads the feed until `found` says yes.
async fn until_msg(feed: &mut Feed, mut found: impl FnMut(&ServerMsg) -> bool) {
    loop {
        if found(&feed.next().await) {
            return;
        }
    }
}

#[tokio::test]
async fn a_space_opens_its_bots_to_its_members_only() {
    let dir = tempfile::tempdir().unwrap();
    let (_a, s, bob, carol) = three(dir.path()).await;
    let (b, c) = (bob.token.as_str(), carol.token.as_str());
    let ada_chat = s.chat().await;
    let ada_bot = s.app.hub.chat(&ada_chat).await.unwrap().unwrap().bot.id.clone();

    // Only the owner and the admins make spaces.
    assert_eq!(as_(&s, b, "POST", "/api/groups", Some(json!({ "name": "Sales", "kind": "closed" }))).await.0, 403);
    let (status, text) = as_(&s, KEY, "POST", "/api/groups", Some(json!({ "name": "Sales", "kind": "closed" }))).await;
    assert_eq!(status, 200, "{text}");
    let space: Group = serde_json::from_str(&text).unwrap();
    assert_eq!(space.kind, Some(SpaceKind::Closed));
    // A folder takes no kind of rules.
    let (_, text) = as_(&s, KEY, "POST", "/api/groups", Some(json!({ "name": "Mine" }))).await;
    let folder: Group = serde_json::from_str(&text).unwrap();
    assert_eq!(as_(&s, KEY, "PATCH", &format!("/api/groups/{}", folder.id), Some(json!({ "membersEdit": true }))).await.0, 400);
    // A new bot starts in its owner's own list.
    assert_eq!(as_(&s, KEY, "POST", "/api/bots", Some(json!({ "name": "X", "group": space.id }))).await.0, 400);

    // Ada puts her bot in the space; Bob sees the space but not the bot, which is nobody's but Ada's yet.
    assert_eq!(as_(&s, KEY, "PATCH", &format!("/api/bots/{ada_bot}"), Some(json!({ "group": space.id }))).await.0, 200);
    let st = state_of(&s, b).await;
    assert!(group_in(&st, &space.id).is_some() && !st.bots.iter().any(|x| x.id == ada_bot));
    assert_eq!(as_(&s, b, "POST", &format!("/api/bots/{ada_bot}/chats"), Some(json!({}))).await.0, 404);

    // Bob asks to join; only he and Ada learn of it.
    let mut bob_feed = s.connect_as(b, None).await;
    let (status, text) = as_(&s, b, "POST", &format!("/api/groups/{}/join", space.id), None).await;
    assert_eq!((status, text.as_str()), (200, r#"{"state":"requested"}"#));
    assert_eq!(group_in(&state_of(&s, b).await, &space.id).unwrap().requests, vec![bob.me.id.clone()]);
    assert!(group_in(&state_of(&s, c).await, &space.id).unwrap().requests.is_empty());
    assert_eq!(group_in(&state_of(&s, KEY).await, &space.id).unwrap().requests, vec![bob.me.id.clone()]);
    assert_eq!(as_(&s, c, "POST", &format!("/api/groups/{}/requests/{}", space.id, bob.me.id), Some(json!({ "allow": true }))).await.0, 403);

    // Ada lets him in: the bot reaches him live, in the space, and he talks with it in a chat of his own.
    let (status, text) = as_(&s, KEY, "POST", &format!("/api/groups/{}/requests/{}", space.id, bob.me.id), Some(json!({ "allow": true }))).await;
    assert_eq!(status, 204, "{text}");
    let space_id = space.id.clone();
    until_msg(&mut bob_feed, |m| matches!(m, ServerMsg::Bot { bot, .. } if bot.id == ada_bot && bot.group.as_deref() == Some(space_id.as_str()))).await;
    let st = state_of(&s, b).await;
    assert_eq!(st.bots.iter().find(|x| x.id == ada_bot).unwrap().group.as_deref(), Some(space.id.as_str()));
    assert_eq!(group_in(&st, &space.id).unwrap().members, vec![bob.me.id.clone()]);
    let (status, text) = as_(&s, b, "POST", &format!("/api/bots/{ada_bot}/chats"), Some(json!({}))).await;
    assert_eq!(status, 200, "{text}");
    let bob_chat: protocol::Chat = serde_json::from_str(&text).unwrap();
    // Carol, outside the space, still has nothing of it.
    assert!(!state_of(&s, c).await.bots.iter().any(|x| x.id == ada_bot));

    // Members talk; with "members edit" they also change the bot, but archiving and the like stay the owner's.
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/bots/{ada_bot}"), Some(json!({ "name": "Seller" }))).await.0, 403);
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/groups/{}", space.id), Some(json!({ "membersEdit": true }))).await.0, 403);
    assert_eq!(as_(&s, KEY, "PATCH", &format!("/api/groups/{}", space.id), Some(json!({ "membersEdit": true }))).await.0, 200);
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/bots/{ada_bot}"), Some(json!({ "name": "Seller" }))).await.0, 200);
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/bots/{ada_bot}"), Some(json!({ "archived": true }))).await.0, 403);
    // Nor does a member take someone else's bot out of the space.
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/bots/{ada_bot}"), Some(json!({ "group": "" }))).await.0, 403);

    // Bob puts a bot of his own in; Carol cannot put hers in a space she is not in.
    let (_, text) = as_(&s, b, "POST", "/api/bots", Some(json!({ "name": "Bob's" }))).await;
    let bobs: protocol::Created = serde_json::from_str(&text).unwrap();
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/bots/{}", bobs.bot.id), Some(json!({ "group": space.id }))).await.0, 200);
    let (_, text) = as_(&s, c, "POST", "/api/bots", Some(json!({ "name": "Carol's" }))).await;
    let carols: protocol::Created = serde_json::from_str(&text).unwrap();
    assert_eq!(as_(&s, c, "PATCH", &format!("/api/bots/{}", carols.bot.id), Some(json!({ "group": space.id }))).await.0, 403);
    // Ada manages the server, so Bob's bot in the space is hers to use and change.
    assert!(state_of(&s, KEY).await.bots.iter().any(|x| x.id == bobs.bot.id));

    // Made secret, the space is gone for Carol, live too.
    let mut carol_feed = s.connect_as(c, None).await;
    assert_eq!(as_(&s, KEY, "PATCH", &format!("/api/groups/{}", space.id), Some(json!({ "kind": "secret" }))).await.0, 200);
    until_msg(&mut carol_feed, |m| matches!(m, ServerMsg::GroupDeleted { id, .. } if *id == space_id)).await;
    assert!(group_in(&state_of(&s, c).await, &space.id).is_none());
    assert_eq!(as_(&s, c, "POST", &format!("/api/groups/{}/join", space.id), None).await.0, 404);
    assert!(group_in(&state_of(&s, b).await, &space.id).is_some());

    // Bob leaves: Ada's bot closes to him, live; his chat with it stays his to read, not to write in.
    assert_eq!(as_(&s, b, "POST", &format!("/api/groups/{}/leave", space.id), None).await.0, 200);
    until_msg(&mut bob_feed, |m| matches!(m, ServerMsg::BotUnshared { id, .. } if *id == ada_bot)).await;
    let st = state_of(&s, b).await;
    assert!(!st.bots.iter().any(|x| x.id == ada_bot) && st.chats.iter().any(|x| x.id == bob_chat.id));
    assert!(group_in(&st, &space.id).is_none(), "a secret space is gone for one who left");
    let (status, _) = as_(&s, b, "POST", &format!("/api/chats/{}/messages", bob_chat.id), Some(json!({ "clientNonce": "n", "text": "hi" }))).await;
    assert_eq!(status, 403);
    // His own bot is still his, and still in the space he left: the others there keep it.
    assert_eq!(st.bots.iter().find(|x| x.id == bobs.bot.id).unwrap().group.as_deref(), Some(space.id.as_str()));

    // The space deleted, its bots go back to their owners' own lists, and nobody else has them.
    assert_eq!(as_(&s, b, "DELETE", &format!("/api/groups/{}", space.id), None).await.0, 404);
    assert_eq!(as_(&s, KEY, "DELETE", &format!("/api/groups/{}", space.id), None).await.0, 204);
    let st = state_of(&s, b).await;
    assert_eq!(st.bots.iter().find(|x| x.id == bobs.bot.id).unwrap().group, None);
    assert!(!state_of(&s, KEY).await.bots.iter().any(|x| x.id == bobs.bot.id));
    let st = state_of(&s, KEY).await;
    assert_eq!(st.bots.iter().find(|x| x.id == ada_bot).unwrap().group, None);
    s.shutdown().await;
}

#[tokio::test]
async fn anyone_joins_an_open_space_and_an_admin_sets_its_people() {
    let dir = tempfile::tempdir().unwrap();
    let (_a, s, bob, carol) = three(dir.path()).await;
    let (b, c) = (bob.token.as_str(), carol.token.as_str());
    let (_, text) = as_(&s, KEY, "POST", "/api/groups", Some(json!({ "name": "All", "kind": "open" }))).await;
    let space: Group = serde_json::from_str(&text).unwrap();
    let (status, text) = as_(&s, b, "POST", &format!("/api/groups/{}/join", space.id), None).await;
    assert_eq!((status, text.as_str()), (200, r#"{"state":"joined"}"#));
    assert_eq!(group_in(&state_of(&s, c).await, &space.id).unwrap().members, vec![bob.me.id.clone()]);

    // Ada says who is in it: Carol in, Bob out; an unknown person is refused.
    let set = |people: Vec<&str>| Some(json!({ "people": people }));
    assert_eq!(as_(&s, b, "PUT", &format!("/api/groups/{}/members", space.id), set(vec![&bob.me.id])).await.0, 403);
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/groups/{}/members", space.id), set(vec!["nobody"])).await.0, 404);
    let (status, text) = as_(&s, KEY, "PUT", &format!("/api/groups/{}/members", space.id), set(vec![&carol.me.id])).await;
    assert_eq!(status, 200, "{text}");
    let got: Group = serde_json::from_str(&text).unwrap();
    assert_eq!(got.members, vec![carol.me.id.clone()]);
    // A folder has no members to set.
    let (_, text) = as_(&s, KEY, "POST", "/api/groups", Some(json!({ "name": "Mine" }))).await;
    let folder: Group = serde_json::from_str(&text).unwrap();
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/groups/{}/members", folder.id), set(vec![])).await.0, 404);
    // Someone else's folder is not there for Bob.
    assert!(group_in(&state_of(&s, b).await, &folder.id).is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn a_folder_becomes_a_space_and_keeps_its_bots_and_chats() {
    let dir = tempfile::tempdir().unwrap();
    let (_a, s, bob, _carol) = three(dir.path()).await;
    let b = bob.token.as_str();
    let ada_chat = s.chat().await;
    let ada_bot = s.app.hub.chat(&ada_chat).await.unwrap().unwrap().bot.id.clone();
    let (_, text) = as_(&s, KEY, "POST", "/api/groups", Some(json!({ "name": "Books" }))).await;
    let folder: Group = serde_json::from_str(&text).unwrap();
    assert_eq!(as_(&s, KEY, "PATCH", &format!("/api/bots/{ada_bot}"), Some(json!({ "group": folder.id }))).await.0, 200);

    // Only those who manage the server make spaces, so Bob's folder stays a folder.
    let (_, text) = as_(&s, b, "POST", "/api/groups", Some(json!({ "name": "Bob's" }))).await;
    let bobs: Group = serde_json::from_str(&text).unwrap();
    assert_eq!(as_(&s, b, "PATCH", &format!("/api/groups/{}", bobs.id), Some(json!({ "kind": "secret" }))).await.0, 403);
    // Nor does anyone turn someone else's folder into one.
    assert_eq!(as_(&s, KEY, "PATCH", &format!("/api/groups/{}", bobs.id), Some(json!({ "kind": "secret" }))).await.0, 404);

    // Ada's folder becomes a secret space with her in it; Bob sees nothing of it yet.
    let (status, text) = as_(&s, KEY, "PATCH", &format!("/api/groups/{}", folder.id), Some(json!({ "kind": "secret" }))).await;
    assert_eq!(status, 200, "{text}");
    let space: Group = serde_json::from_str(&text).unwrap();
    assert_eq!((space.kind, space.members.len()), (Some(SpaceKind::Secret), 1));
    let st = state_of(&s, b).await;
    assert!(group_in(&st, &folder.id).is_none() && !st.bots.iter().any(|x| x.id == ada_bot));

    // Let in, Bob gets the bot live, in the space, and talks with it; Ada's chat with it is still there.
    let mut bob_feed = s.connect_as(b, None).await;
    let people = json!({ "people": [space.members[0].clone(), bob.me.id.clone()] });
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/groups/{}/members", folder.id), Some(people)).await.0, 200);
    let id = folder.id.clone();
    until_msg(&mut bob_feed, |m| matches!(m, ServerMsg::Bot { bot, .. } if bot.id == ada_bot && bot.group.as_deref() == Some(id.as_str()))).await;
    assert_eq!(as_(&s, b, "POST", &format!("/api/bots/{ada_bot}/chats"), Some(json!({}))).await.0, 200);
    assert!(state_of(&s, KEY).await.chats.iter().any(|x| x.id == ada_chat));
    s.shutdown().await;
}
