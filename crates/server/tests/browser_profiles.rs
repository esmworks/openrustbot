//! Browser profiles: the bots on one profile share their sign-ins, each in a browser of its own; a bot moved to a
//! profile of its own keeps none of them; a sign-out reaches the profile's other bots too.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::http::{HeaderMap, header};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use common::*;
use serde_json::{Value, json};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> String {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    assert_ne!(r["result"]["isError"], true, "{text}");
    r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

fn title(page: &str) -> String {
    page.lines().find_map(|l| l.strip_prefix("Title: ")).unwrap_or_default().to_owned()
}

/// A site that signs in by a cookie the page cannot read, says who is signed in, and signs out.
async fn site() -> String {
    let app = axum::Router::new()
        .route(
            "/signin",
            get(|| async { ([(header::SET_COOKIE, "sid=ann; Path=/; HttpOnly; Max-Age=3600")], Html("<html><head><title>Signed in</title></head><body>Hello</body></html>")) }),
        )
        .route(
            "/signin/bob",
            get(|| async { ([(header::SET_COOKIE, "sid=bob; Path=/; HttpOnly; Max-Age=3600")], Html("<html><head><title>Signed in</title></head><body>Hello</body></html>")) }),
        )
        // Kept in the page's own storage under a host of the site's, with a cookie that names the host.
        .route(
            "/stored",
            get(|| async { ([(header::SET_COOKIE, "seen=1; Path=/; Max-Age=3600")], Html("<html><head><title>-</title></head><body><script>document.title = 'Stored: ' + (localStorage.token || 'nothing'); localStorage.token = 'kept'</script></body></html>")) }),
        )
        .route(
            "/signout",
            get(|| async { ([(header::SET_COOKIE, "sid=; Path=/; Max-Age=0")], Html("<html><head><title>Signed out</title></head><body>Bye</body></html>")) }),
        )
        .route(
            "/whoami",
            get(|headers: HeaderMap| async move {
                let who = headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).and_then(|c| c.split("; ").find_map(|p| p.strip_prefix("sid="))).unwrap_or("nobody").to_owned();
                Html(format!("<html><head><title>Who: {who}</title></head><body>{who}</body></html>")).into_response()
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

async fn patch_bot(s: &Server, bot: &str, change: Value) -> (u16, String) {
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &[]).await;
    (status, body)
}

#[tokio::test]
async fn the_bots_on_a_profile_share_their_sign_ins_and_a_bot_of_its_own_keeps_none() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let base = site().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (first, owner) = (row.bot.id.clone(), row.owner.clone());
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Second", "engine": "script" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let second = serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id;
    let mut keys = vec![];
    for bot in [&first, &second] {
        assert_eq!(patch_bot(&s, bot, json!({ "browser": true })).await.0, 200);
        keys.push(s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: owner.clone() }));
    }
    let (a, b) = (&keys[0], &keys[1]);

    // Both are on the shared profile: what the first signs in to, the second is signed in to at its next page.
    assert_eq!(title(&call(&s, b, "browser_open", json!({ "url": format!("{base}/whoami") })).await), "Who: nobody");
    assert_eq!(title(&call(&s, a, "browser_open", json!({ "url": format!("{base}/signin") })).await), "Signed in");
    assert_eq!(title(&call(&s, b, "browser_open", json!({ "url": format!("{base}/whoami") })).await), "Who: ann");

    // On a profile of its own, the second has none of it.
    let (status, body) = patch_bot(&s, &second, json!({ "browserProfile": "own" })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().browser_profile.as_deref(), Some("own"));
    assert_eq!(title(&call(&s, b, "browser_open", json!({ "url": format!("{base}/whoami") })).await), "Who: nobody");

    // Back on the shared one it is signed in again, and a sign-out on the first reaches it too.
    assert_eq!(patch_bot(&s, &second, json!({ "browserProfile": "shared" })).await.0, 200);
    assert_eq!(title(&call(&s, b, "browser_open", json!({ "url": format!("{base}/whoami") })).await), "Who: ann");
    // A browser closed with the sign-in on it does not bring it back once the first has signed out.
    s.app.browsers.close(&second).await;
    assert_eq!(title(&call(&s, a, "browser_open", json!({ "url": format!("{base}/signout") })).await), "Signed out");
    assert_eq!(title(&call(&s, b, "browser_open", json!({ "url": format!("{base}/whoami") })).await), "Who: nobody");

    // A named profile: made, given, renamed; one that is not the owner's is refused; deleted, its bots go back.
    let (status, body) = s.http("POST", "/api/browser-profiles", Some(&json!({ "name": "Client A" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let profile: protocol::BrowserProfile = serde_json::from_str(&body).unwrap();
    assert_eq!(patch_bot(&s, &second, json!({ "browserProfile": profile.id })).await.0, 200);
    assert_eq!(title(&call(&s, b, "browser_open", json!({ "url": format!("{base}/signin") })).await), "Signed in");
    let folder = dir.path().join("browsers").join(format!("{second}-p-{}", profile.id));
    assert!(folder.is_dir(), "the bot's browser keeps its sign-ins on the profile in a folder of its own");
    assert_eq!(patch_bot(&s, &first, json!({ "browserProfile": "no-such-profile" })).await.0, 400);
    let (status, _) = s.http("PATCH", &format!("/api/browser-profiles/{}", profile.id), Some(&json!({ "name": "Client B" }).to_string()), &[]).await;
    assert_eq!(status, 200);
    let (_, body) = s.http("GET", "/api/browser-profiles", None, &[]).await;
    assert_eq!(serde_json::from_str::<Vec<protocol::BrowserProfile>>(&body).unwrap(), vec![protocol::BrowserProfile { id: profile.id.clone(), name: "Client B".into() }]);
    let (status, _) = s.http("DELETE", &format!("/api/browser-profiles/{}", profile.id), None, &[]).await;
    assert_eq!(status, 204);
    assert!(!folder.exists(), "the sign-ins its browser kept go with the profile");
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.bots.iter().find(|x| x.id == second).unwrap().browser_profile, None);
    assert_eq!(patch_bot(&s, &first, json!({ "browserProfile": "" })).await.0, 200);

    // The jar is the server's alone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let jar = std::fs::read_dir(dir.path().join("cookie-jars")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(std::fs::metadata(jar).unwrap().permissions().mode() & 0o777, 0o600);
    }
    s.shutdown().await;
}

#[tokio::test]
async fn forgetting_one_site_signs_the_profiles_bots_out_of_it_and_of_no_other() {
    use futures_util::{SinkExt, StreamExt};
    use protocol::computer::{BrowserAsk, BrowserSays, BrowserView};
    use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let base = site().await;
    let other = base.replace("127.0.0.1", "localhost");
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (first, owner) = (row.bot.id.clone(), row.owner.clone());
    let (_, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Second", "engine": "script" }).to_string()), &[]).await;
    let second = serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id;
    let mut keys = vec![];
    for bot in [&first, &second] {
        assert_eq!(patch_bot(&s, bot, json!({ "browser": true })).await.0, 200);
        keys.push(s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: owner.clone() }));
    }
    let (a, b) = (&keys[0], &keys[1]);
    let at = async |key: &str, url: String| title(&call(&s, key, "browser_open", json!({ "url": url })).await);
    assert_eq!(at(a, format!("{other}/signin")).await, "Signed in");
    assert_eq!(at(a, format!("{base}/signin")).await, "Signed in");
    assert_eq!(at(b, format!("{base}/whoami")).await, "Who: ann");
    assert_eq!(at(a, format!("{base}/whoami")).await, "Who: ann");

    let path = protocol::computer::browser_screen_path(&first);
    let mut req = format!("ws://127.0.0.1:{}{path}?{}", s.addr.port(), protocol::computer::BROWSER_WATCH_QUERY).into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {KEY}").parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    let ask = |a: BrowserAsk| tungstenite::Message::Text(serde_json::to_string(&a).unwrap().into());
    let mut until = async |what: &str, send: BrowserAsk, ok: &dyn Fn(&BrowserView) -> bool| {
        ws.send(ask(send)).await.unwrap();
        let wait = async {
            loop {
                if let tungstenite::Message::Text(text) = ws.next().await.unwrap().unwrap() {
                    match serde_json::from_str::<BrowserSays>(&text).unwrap() {
                        BrowserSays::View(v) if ok(&v) => return,
                        BrowserSays::Failed { error } => panic!("{what}: {error}"),
                        _ => {}
                    }
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), wait).await.unwrap_or_else(|_| panic!("{what}"));
    };
    until("the person holds the browser", BrowserAsk::Take, &|v| v.held && v.forgets).await;
    // Another bot on the profile signs in again meanwhile: that sign-in is forgotten too.
    assert_eq!(at(b, format!("{base}/signin/bob")).await, "Signed in");
    // The page it is about is read again, and says nobody is signed in.
    let forget = BrowserAsk::Forget { address: format!("{base}/whoami") };
    until("the open page is signed out", forget, &|v| v.tabs.iter().any(|t| t.title == "Who: nobody")).await;
    until("the browser is given back", BrowserAsk::Release, &|v| !v.held).await;

    assert_eq!(at(b, format!("{base}/whoami")).await, "Who: nobody", "the bot that shares the sign-in is signed out too");
    assert_eq!(at(a, format!("{other}/whoami")).await, "Who: ann", "another site's sign-in stays");

    // What a host under the site stores goes with the site.
    let below = other.replace("localhost", "accounts.localhost");
    assert_eq!(at(a, format!("{below}/stored")).await, "Stored: nothing");
    assert_eq!(at(a, format!("{below}/stored")).await, "Stored: kept");
    assert_eq!(at(a, format!("{other}/whoami")).await, "Who: ann");
    until("the person holds it again", BrowserAsk::Take, &|v| v.held).await;
    let forget = BrowserAsk::Forget { address: format!("{other}/whoami") };
    until("the site is signed out", forget, &|v| v.tabs.iter().any(|t| t.title == "Who: nobody")).await;
    until("it is given back again", BrowserAsk::Release, &|v| !v.held).await;
    assert_eq!(at(a, format!("{below}/stored")).await, "Stored: nothing");
    s.shutdown().await;
}
