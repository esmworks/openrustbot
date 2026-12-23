//! Apps: a bot writes a page in its folder and shows it in the chat; the page opens at its own address, sandboxed,
//! keeps its data on the server, and the person keeps it among their apps. The page's address opens that page and its
//! data only.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{CardSpec, CardState, PageApps, ServerMsg};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn ok(s: &Server, key: &str, tool: &str, args: Value) -> String {
    let (error, text) = call(s, key, tool, args).await;
    assert!(!error, "{tool}: {text}");
    text
}

async fn refused(s: &Server, key: &str, tool: &str, args: Value) -> String {
    let (error, text) = call(s, key, tool, args).await;
    assert!(error, "{tool} should be refused: {text}");
    text
}

/// A request as a browser sends it, with no key: the status, the headers (lowercase names) and the body.
async fn browser(s: &Server, method: &str, path: &str, body: &str, extra: &[(&str, &str)]) -> (u16, Vec<(String, String)>, String) {
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n", s.addr.port(), body.len());
    for (k, v) in extra {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    let mut stream = tokio::net::TcpStream::connect(s.addr).await.unwrap();
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status = lines.next().unwrap()[9..12].parse().unwrap();
    let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned())).collect();
    (status, headers, body.to_owned())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str()).unwrap_or("")
}

async fn page_card(feed: &mut Feed) -> protocol::Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && matches!(card.spec, CardSpec::Page { .. })
        {
            return *card;
        }
    }
}

async fn saved(s: &Server) -> PageApps {
    let (status, body) = s.http("GET", "/api/apps", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn a_page_a_bot_shows_opens_sandboxed_keeps_its_data_and_joins_the_apps() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let k = key.as_str();
    let mut feed = s.connect(None).await;

    let folder = dir.path().join("workspaces").join(&row.bot.id);
    std::fs::create_dir_all(folder.join("harcama")).unwrap();
    std::fs::write(folder.join("harcama/index.html"), "<!doctype html><html><head><title>Harcama</title></head><body><script>localStorage.setItem('x','1')</script></body></html>").unwrap();
    std::fs::write(folder.join("notes.txt"), "not a page").unwrap();
    std::fs::write(dir.path().join("secret.html"), "<p>outside</p>").unwrap();

    // Only an HTML file in the bot's own folder.
    refused(&s, k, "show_page", json!({ "path": "notes.txt" })).await;
    refused(&s, k, "show_page", json!({ "path": "../../secret.html" })).await;
    refused(&s, k, "show_page", json!({ "path": dir.path().join("secret.html").display().to_string() })).await;
    refused(&s, k, "show_page", json!({ "path": "nope.html" })).await;

    let shown = ok(&s, k, "show_page", json!({ "path": "harcama/index.html", "title": "Harcama takibi" })).await;
    assert!(shown.contains("Harcama takibi"), "{shown}");
    let card = page_card(&mut feed).await;
    assert_eq!(card.state, CardState::Shown, "nothing waits for the person");
    let CardSpec::Page { title, app, link } = card.spec.clone() else { unreachable!() };
    assert_eq!(title, "Harcama takibi");
    assert!(link.starts_with("/p/") && link.len() > 40, "{link}");
    assert!(saved(&s).await.apps.is_empty(), "shown, not yet saved");

    // The page opens without a key, sandboxed, with the helper first in its head.
    let (status, headers, body) = browser(&s, "GET", &link, "", &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(header(&headers, "content-type").starts_with("text/html"));
    let csp = header(&headers, "content-security-policy");
    assert!(csp.starts_with("sandbox allow-scripts") && !csp.contains("allow-same-origin"), "{csp}");
    assert_eq!(header(&headers, "referrer-policy"), "no-referrer");
    assert!(body.starts_with("<!doctype html><html><head><meta property=\"og:type\" content=\"website\"><meta property=\"og:title\" content=\"Harcama takibi\"><script>(()=>{const d={};"), "{body}");
    assert!(body.contains("<title>Harcama</title>"));
    // A wrong token opens nothing.
    assert_eq!(browser(&s, "GET", "/p/0123456789", "", &[]).await.0, 404);

    // What the page keeps comes back the next time it opens. Its own origin is opaque (`Origin: null`).
    let state = format!("{link}/state");
    let null = [("Origin", "null"), ("Content-Type", "text/plain")];
    let (status, headers, _) = browser(&s, "POST", &state, r#"{"set":"giderler","value":"[{\"tutar\":120}]"}"#, &null).await;
    assert_eq!(status, 204);
    assert_eq!(header(&headers, "access-control-allow-origin"), "*");
    assert_eq!(browser(&s, "POST", &state, r#"{"set":"tema","value":"koyu"}"#, &null).await.0, 204);
    assert_eq!(browser(&s, "POST", &state, r#"{"remove":"tema"}"#, &null).await.0, 204);
    assert_eq!(browser(&s, "POST", &state, r#"{"set":"bad","value":3}"#, &null).await.0, 400);
    let (_, _, body) = browser(&s, "GET", &link, "", &[]).await;
    assert!(body.contains(r#"const d={"giderler":"[{\"tutar\":120}]"};"#), "{body}");
    // The API stays closed to the page: it has no key, and its origin is refused there.
    assert_eq!(browser(&s, "GET", "/api/apps", "", &[("Origin", "null")]).await.0, 403);
    assert_eq!(browser(&s, "GET", "/api/apps", "", &[]).await.0, 401);

    // The bot reads what the page keeps.
    let data = ok(&s, k, "app_data", json!({ "app": "Harcama takibi" })).await;
    assert!(data.contains("tutar"), "{data}");
    let list: Value = serde_json::from_str(&ok(&s, k, "apps_list", json!({})).await).unwrap();
    assert_eq!(list["apps"][0]["file"], "harcama/index.html");
    assert_eq!(list["apps"][0]["saved"], false);

    // The person keeps it from the card; the list then has it, with how much it keeps.
    let (status, body) = s.http("POST", &format!("/api/apps/{app}/save"), Some(""), &[]).await;
    assert_eq!(status, 200, "{body}");
    let apps = saved(&s).await.apps;
    assert_eq!(apps.len(), 1);
    assert_eq!((apps[0].name.as_str(), apps[0].kept, apps[0].link.as_str()), ("Harcama takibi", 1, link.as_str()));
    assert_eq!(apps[0].bot.as_deref(), Some(row.bot.id.as_str()));

    // The bot changes the file and shows it again: the same app, the same data, the new page.
    std::fs::write(folder.join("harcama/index.html"), "<html><body>v2</body></html>").unwrap();
    ok(&s, k, "show_page", json!({ "path": "harcama/index.html" })).await;
    let again = page_card(&mut feed).await;
    assert!(matches!(&again.spec, CardSpec::Page { app: a, .. } if *a == app));
    let (_, _, body) = browser(&s, "GET", &link, "", &[]).await;
    assert!(body.contains("v2") && body.contains("giderler"), "{body}");
    assert_eq!(saved(&s).await.apps.len(), 1);

    // app_save keeps another page among the apps directly.
    std::fs::write(folder.join("teklif.html"), "<p>teklif</p>").unwrap();
    refused(&s, k, "app_save", json!({ "path": "teklif.html" })).await;
    ok(&s, k, "app_save", json!({ "path": "teklif.html", "name": "Teklif" })).await;
    assert_eq!(saved(&s).await.apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), vec!["Teklif", "Harcama takibi"]);

    // The bot draws an icon for an app; one that would not draw as a picture is refused with what to change, and
    // showing the page again without one keeps it.
    let why = refused(&s, k, "app_icon", json!({ "app": "Teklif", "icon": "<svg><script>x()</script></svg>" })).await;
    assert!(why.contains("viewBox"), "{why}");
    let drawn = "<svg viewBox=\"0 0 64 64\"><rect width=\"64\" height=\"64\" rx=\"14\" fill=\"#2b8152\"/></svg>";
    ok(&s, k, "app_icon", json!({ "app": "teklif", "icon": drawn })).await;
    ok(&s, k, "app_save", json!({ "path": "teklif.html", "name": "Teklif" })).await;
    let teklif = saved(&s).await.apps.into_iter().find(|a| a.name == "Teklif").unwrap();
    assert!(teklif.icon.as_deref().is_some_and(|i| i.starts_with("<svg xmlns=") && i.contains("#2b8152")), "{:?}", teklif.icon);

    // Only its person deletes it; with it go its data and its address.
    assert_eq!(s.http("DELETE", &format!("/api/apps/{app}"), None, &[("Authorization", "Bearer nope")]).await.0, 401);
    assert_eq!(s.http("DELETE", &format!("/api/apps/{app}"), None, &[]).await.0, 204);
    assert_eq!(s.http("DELETE", &format!("/api/apps/{app}"), None, &[]).await.0, 404);
    assert_eq!(browser(&s, "GET", &link, "", &[]).await.0, 404);
    assert_eq!(browser(&s, "POST", &state, r#"{"set":"a","value":"b"}"#, &null).await.0, 400);
    assert_eq!(saved(&s).await.apps.len(), 1);

    // An unknown host gets nothing, as from the API.
    let mut req = format!("GET {link} HTTP/1.1\r\nConnection: close\r\nHost: evil.example\r\n\r\n");
    let mut stream = tokio::net::TcpStream::connect(s.addr).await.unwrap();
    stream.write_all(req.as_bytes()).await.unwrap();
    req.clear();
    stream.read_to_string(&mut req).await.unwrap();
    assert!(req.starts_with("HTTP/1.1 403"), "{req}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_sees_the_apps_other_bots_made_and_gives_them_icons_but_not_their_data() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let maker = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Kahya", "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let other: protocol::Created = serde_json::from_str(&body).unwrap();
    let helper = s.app.mcp_keys.issue(server::mcp::Caller { chat: other.chat.id.clone(), bot: other.bot.id.clone(), person: row.owner.clone() });

    // Nothing kept yet: the helper says the person has no apps, not only that it made none.
    let none = ok(&s, &helper, "apps_list", json!({})).await;
    assert!(none.contains("The person has no apps yet"), "{none}");

    // The first bot keeps one app and leaves another as a page only it has shown.
    let folder = dir.path().join("workspaces").join(&row.bot.id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("hesap.html"), "<p>hesap</p>").unwrap();
    std::fs::write(folder.join("taslak.html"), "<p>taslak</p>").unwrap();
    ok(&s, &maker, "app_save", json!({ "path": "hesap.html", "name": "Hesap Makinesi" })).await;

    // The helper sees the kept one, with who made it, and not the other bot's own pages.
    let list: Value = serde_json::from_str(&ok(&s, &helper, "apps_list", json!({})).await).unwrap();
    assert_eq!(list["apps"], json!([]));
    assert_eq!(list["by_other_bots"], json!([{ "name": "Hesap Makinesi", "bot": row.bot.name, "icon": false }]));
    assert!(list["note"].as_str().is_some_and(|n| n.contains("app_icon")), "{list}");

    // It draws that app's icon; the person's Apps page shows it.
    let drawn = "<svg viewBox=\"0 0 64 64\"><rect width=\"64\" height=\"64\" rx=\"14\" fill=\"#3a6ea5\"/></svg>";
    ok(&s, &helper, "app_icon", json!({ "app": "hesap makinesi", "icon": drawn })).await;
    let kept = saved(&s).await.apps.into_iter().find(|a| a.name == "Hesap Makinesi").unwrap();
    assert!(kept.icon.as_deref().is_some_and(|i| i.contains("#3a6ea5")), "{:?}", kept.icon);
    let list: Value = serde_json::from_str(&ok(&s, &helper, "apps_list", json!({})).await).unwrap();
    assert_eq!(list["by_other_bots"][0]["icon"], true);

    // What the app keeps stays with the bot that made it.
    let why = refused(&s, &helper, "app_data", json!({ "app": "Hesap Makinesi" })).await;
    assert!(why.contains("You have no app"), "{why}");

    // Two of the helper's own by that name are the helper's to tell apart: the icon is not given to the other bot's
    // app instead.
    let own = dir.path().join("workspaces").join(&other.bot.id);
    std::fs::create_dir_all(&own).unwrap();
    for file in ["bir.html", "iki.html"] {
        std::fs::write(own.join(file), "<p>x</p>").unwrap();
        ok(&s, &helper, "app_save", json!({ "path": file, "name": "Hesap Makinesi" })).await;
    }
    let redrawn = drawn.replace("#3a6ea5", "#a53a3a");
    let why = refused(&s, &helper, "app_icon", json!({ "app": "Hesap Makinesi", "icon": redrawn })).await;
    assert!(why.contains("Several of your apps"), "{why}");
    let kept = saved(&s).await.apps.into_iter().find(|a| a.bot.as_deref() == Some(row.bot.id.as_str())).unwrap();
    assert!(kept.icon.as_deref().is_some_and(|i| i.contains("#3a6ea5")), "{:?}", kept.icon);
    s.shutdown().await;
}

#[tokio::test]
async fn a_dashboard_kept_before_becomes_an_app_once_that_reads_its_tables() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let owner = s.app.owner.id.clone();
    let bot: String = sqlx::query_scalar("SELECT id FROM bots WHERE owner = ?").bind(&owner).fetch_one(&s.app.hub.read).await.unwrap();
    // Written as an earlier version kept it, beside the server's own connection.
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite")))
        .await
        .unwrap();
    let tiles = json!([{ "title": "Toplam", "table": "Orders", "show": "number", "aggregate": "sum", "column": "Total",
                         "period": { "column": "Day", "span": "last7_days" } }]);
    for (id, name, tiles) in [("d-1", "Satış", tiles.to_string()), ("d-2", "Boş", "[]".to_owned()), ("d-3", "Bozuk", "{".to_owned())] {
        sqlx::query("INSERT INTO dashboards (id, owner, bot, name, tiles, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 1, 2)")
            .bind(id)
            .bind(&owner)
            .bind(&bot)
            .bind(name)
            .bind(tiles)
            .execute(&db)
            .await
            .unwrap();
    }

    assert_eq!(server::apps::tiles::convert_kept(&s.app).await.unwrap(), 1, "a dashboard without tiles just goes");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM dashboards").fetch_one(&db).await.unwrap();
    assert_eq!(left, 1, "one whose tiles do not read stays, with nothing lost");
    let list = saved(&s).await;
    let app = list.apps.iter().find(|a| a.name == "Satış").expect("among the person's apps");

    let (status, _, page) = browser(&s, "GET", &app.link, "", &[]).await;
    assert_eq!(status, 200);
    assert!(page.contains("openrustbot.rows(") && page.contains(r#""span":"last7_days""#), "the page reads the tables itself");
    assert!(!page.contains("cdn.jsdelivr.net") && !page.contains("unpkg.com"), "nothing from the network");

    assert_eq!(s.http("DELETE", &format!("/api/apps/{}", app.id), None, &[]).await.0, 204);
    assert_eq!(server::apps::tiles::convert_kept(&s.app).await.unwrap(), 0, "an app deleted since does not come back");
    s.shutdown().await;
}
