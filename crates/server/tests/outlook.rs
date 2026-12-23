//! Outlook against a fake Microsoft account: the sign-in it takes, mail and files read, and what leaves the account
//! only once the person agreed: a mail, and an event with people invited.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use base64::Engine;
use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    base: String,
    /// Mails by id; a draft among them holds its files under `files`.
    mails: BTreeMap<String, Value>,
    events: BTreeMap<String, Value>,
    sent: Vec<Value>,
    /// What was asked, as `METHOD path?query`.
    asked: Vec<String>,
    answers: Vec<Value>,
    /// Someone Outlook adds to an answer by itself.
    adds: Option<String>,
    made: usize,
    /// How many times the sign-in was renewed, and whether the access token given last has run out.
    renewed: usize,
    ended: bool,
}

type Shared = Arc<Mutex<Fake>>;

fn who(address: &str) -> Value {
    json!({ "emailAddress": { "address": address, "name": address } })
}

async fn authorize(Query(q): Query<HashMap<String, String>>) -> Response {
    assert!(!q.contains_key("resource"), "Microsoft refuses a sign-in that names a resource");
    assert!(q["scope"].contains("offline_access") && q["scope"].contains("Mail.Send"), "{}", q["scope"]);
    assert!(q["redirect_uri"].starts_with("http://localhost:"), "{}", q["redirect_uri"]);
    (StatusCode::FOUND, [("location", format!("{}?code=c1&state={}", q["redirect_uri"], q["state"]))]).into_response()
}

async fn token(State(f): State<Shared>, axum::Form(form): axum::Form<HashMap<String, String>>) -> axum::Json<Value> {
    assert!(!form.contains_key("resource") && !form.contains_key("client_secret"), "an app without a secret sends none");
    let mut f = f.lock().unwrap();
    f.renewed += usize::from(form["grant_type"] == "refresh_token");
    f.ended = false;
    axum::Json(json!({ "access_token": format!("graph-token-{}", f.renewed + 1), "refresh_token": "rt-1", "expires_in": 3600 }))
}

async fn graph(State(f): State<Shared>, method: Method, uri: Uri, headers: HeaderMap, body: String) -> Response {
    assert!(uri.path() == "/me" || headers["prefer"].to_str().unwrap().contains("ImmutableId"), "ids that stay are asked for: {uri}");
    let mut f = f.lock().unwrap();
    if f.ended || headers.get("authorization").is_none_or(|h| *h != *format!("Bearer graph-token-{}", f.renewed + 1)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    f.asked.push(format!("{method} {uri}"));
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    let path: Vec<String> = uri.path().strip_prefix("/me").unwrap().split('/').filter(|p| !p.is_empty()).map(str::to_owned).collect();
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let ok = |v: Value| axum::Json(v).into_response();
    let merge = |into: &mut Value, change: &Value| into.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    match (method.as_str(), path.as_slice()) {
        ("GET", []) => ok(json!({ "id": "me" })),
        ("GET", ["messages"]) if !uri.query().unwrap_or_default().contains("select=from") => ok(json!({ "value": f.mails.values().collect::<Vec<_>>(), "@odata.nextLink": format!("{}/me/messages?$skip=1", f.base) })),
        ("GET", ["mailFolders", "inbox", "messages"]) if !uri.query().unwrap_or_default().contains("desc") => {
            // As a routine looks: the oldest first from the time asked for, two a page.
            let q: HashMap<String, String> = Query::try_from_uri(&uri).unwrap().0;
            assert_eq!(q["$orderby"], "receivedDateTime");
            let (since, skip) = (q["$filter"].strip_prefix("receivedDateTime ge ").unwrap(), q.get("$skip").map_or(0, |n| n.parse().unwrap()));
            let mut found: Vec<Value> = f.mails.values().filter(|m| m["receivedDateTime"].as_str().unwrap() >= since).cloned().collect();
            found.sort_by_key(|m| m["receivedDateTime"].as_str().unwrap().to_owned());
            let next = (found.len() > skip + 2).then(|| {
                let mut url: reqwest::Url = format!("{}/me/mailFolders/inbox/messages", f.base).parse().unwrap();
                url.query_pairs_mut().extend_pairs(q.iter().filter(|(k, _)| *k != "$skip")).append_pair("$skip", &(skip + 2).to_string());
                url.to_string()
            });
            let page: Vec<Value> = found.iter().skip(skip).take(2).map(|m| json!({ "id": m["id"], "receivedDateTime": m["receivedDateTime"] })).collect();
            ok(json!({ "value": page, "@odata.nextLink": next }))
        }
        ("GET", ["mailFolders", name @ ("sentitems" | "drafts" | "junkemail" | "deleteditems")]) => ok(json!({ "id": format!("id-{name}") })),
        // As a wait for someone's mail looks: the newest of every folder first, with who sent each.
        ("GET", ["messages"]) if uri.query().unwrap_or_default().contains("select=from") => {
            let q: HashMap<String, String> = Query::try_from_uri(&uri).unwrap().0;
            let since = q["$filter"].strip_prefix("receivedDateTime ge ").unwrap();
            ok(json!({ "value": f.mails.values().filter(|m| m["receivedDateTime"].as_str().is_some_and(|at| at >= since)).collect::<Vec<_>>() }))
        }
        ("POST", ["messages"]) | ("POST", ["messages", _, "createReply" | "createForward"]) => {
            f.made += 1;
            let id = format!("d{}==", f.made);
            let mut draft = json!({ "id": id, "isDraft": true, "changeKey": "k1", "files": [], "toRecipients": [], "ccRecipients": [], "bccRecipients": [], "body": { "content": "" } });
            match *path.last().unwrap() {
                "createForward" => merge(&mut draft, &json!({ "toRecipients": body["toRecipients"], "body": { "contentType": "html", "content": "<body><p>the old mail</p></body>" } })),
                "createReply" => merge(&mut draft, &json!({ "subject": "RE: Teklif", "conversationId": "c1", "toRecipients": [who("ada@example.com")] })),
                _ => merge(&mut draft, &body),
            }
            f.mails.insert(id, draft.clone());
            (StatusCode::CREATED, axum::Json(draft)).into_response()
        }
        ("GET", ["messages", id]) if f.mails[*id]["broken"] == true => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        ("GET", ["messages", id]) => ok(f.mails[*id].clone()),
        ("PATCH", ["messages", id]) => {
            let adds = f.adds.clone();
            let mail = f.mails.get_mut(*id).unwrap();
            merge(mail, &body);
            if let Some(more) = adds {
                mail["ccRecipients"].as_array_mut().unwrap().push(who(&more));
            }
            ok(mail.clone())
        }
        ("DELETE", ["messages", id]) => {
            f.mails.remove(*id);
            StatusCode::NO_CONTENT.into_response()
        }
        ("GET", ["messages", id, "attachments"]) => ok(json!({ "value": f.mails[*id]["files"] })),
        ("POST", ["messages", id, "attachments"]) => {
            f.mails.get_mut(*id).unwrap()["files"].as_array_mut().unwrap().push(body);
            (StatusCode::CREATED, axum::Json(json!({ "id": "f" }))).into_response()
        }
        ("GET", ["messages", id, "attachments", file, "$value"]) => {
            let bytes = f.mails[*id]["files"].as_array().unwrap().iter().find(|x| x["id"] == **file).unwrap()["bytes"].as_str().unwrap().to_owned();
            bytes.into_response()
        }
        ("POST", ["messages", id, "send"]) => {
            assert_eq!(headers["content-length"], "0");
            let mut mail = f.mails.remove(*id).unwrap();
            mail["isDraft"] = json!(false);
            f.sent.push(mail);
            StatusCode::ACCEPTED.into_response()
        }
        ("POST", ["messages", _, "move"]) => (StatusCode::CREATED, axum::Json(json!({ "id": "m1" }))).into_response(),
        ("GET", ["calendarView"]) => ok(json!({ "value": f.events.values().collect::<Vec<_>>() })),
        ("GET", ["events", id]) => ok(f.events[*id].clone()),
        ("POST", ["events"]) => {
            f.made += 1;
            let id = format!("e{}", f.made);
            let mut event = json!({ "id": id, "isOrganizer": true });
            merge(&mut event, &body);
            f.events.insert(id, event.clone());
            (StatusCode::CREATED, axum::Json(event)).into_response()
        }
        ("PATCH", ["events", id]) => {
            let event = f.events.get_mut(*id).unwrap();
            merge(event, &body);
            ok(event.clone())
        }
        ("DELETE", ["events", id]) => {
            f.events.remove(*id);
            StatusCode::NO_CONTENT.into_response()
        }
        ("POST", ["events", id, step]) => {
            let answer = json!({ "event": id, "answer": step, "body": body });
            f.answers.push(answer);
            StatusCode::ACCEPTED.into_response()
        }
        _ => (StatusCode::NOT_FOUND, axum::Json(json!({ "error": { "message": format!("no {method} {uri}") } }))).into_response(),
    }
}

async fn asked_card(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

fn detail(card: &Card) -> String {
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    questions[0].detail.clone().unwrap_or_default()
}

async fn press(s: &Server, card: &Card, value: &str) {
    let body = json!({ "values": [{ "id": "confirm", "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

/// A tool of the connection called as the agent calls it: its answer, or the words of its refusal.
fn call(s: &Server, key: &str, name: &str, args: Value) -> tokio::task::JoinHandle<Result<Value, String>> {
    let (url, key) = (format!("http://{}/mcp/c/outlook", s.addr), key.to_owned());
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    tokio::spawn(async move {
        let v: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{v}")).to_owned();
        if v["result"]["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap()) }
    })
}

/// A server with Outlook signed in, a turn running, and a bot that asks before its steps.
async fn signed_in(dir: &std::path::Path) -> (Server, Shared, server::hub::ChatRow, String) {
    let s = Server::start(dir).await;
    let shared: Shared = Default::default();
    let app = axum::Router::new().route("/authorize", get(authorize)).route("/token", post(token)).fallback(any(graph)).with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    shared.lock().unwrap().base = base.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    s.app.connections.set_microsoft(server::connections::MicrosoftAddresses { authorize: format!("{base}/authorize"), token: format!("{base}/token"), api: format!("{base}/me") });

    let (status, _) = s.http("POST", "/api/connections", Some(r#"{"catalog":"outlook"}"#), &[]).await;
    assert_eq!(status, 400, "it signs in through the person's own app");
    let (status, text) = s.http("POST", "/api/connections", Some(r#"{"catalog":"outlook","clientId":"own-app"}"#), &[]).await;
    assert_eq!(status, 200, "{text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    // The address to give the app is the one the sign-in comes back to.
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let listed: protocol::Connections = serde_json::from_str(&text).unwrap();
    let own = |id: &str| listed.catalog.iter().find(|e| e.id == id).unwrap().redirect_url.clone();
    assert_eq!(own("gmail"), None);
    let (_, text) = s.http("POST", &format!("/api/connections/{}/signin", c.id), None, &[]).await;
    let url = serde_json::from_str::<Value>(&text).unwrap()["url"].as_str().unwrap_or_else(|| panic!("{text}")).to_owned();
    let browser = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let back = browser.get(&url).send().await.unwrap().headers()["location"].to_str().unwrap().to_owned();
    assert!(back.starts_with(&own("outlook").unwrap()), "{back}");
    assert_eq!(browser.get(back.replace("localhost", "127.0.0.1")).send().await.unwrap().status(), 200);
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let listed: protocol::Connections = serde_json::from_str(&text).unwrap();
    assert_eq!(listed.connections[0].status, protocol::ConnectionStatus::Connected, "{text}");

    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: row.bot.id.clone(), person: row.owner.clone() });
    (s, shared, row, key)
}

#[tokio::test]
async fn outlook_mail_is_read_with_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, _, key) = signed_in(dir.path()).await;
    f.lock().unwrap().mails.insert(
        "m1".into(),
        json!({
            "id": "m1", "conversationId": "c1", "subject": "Fatura", "from": who("ada@example.com"), "toRecipients": [who("me@example.com")],
            "receivedDateTime": "2026-05-04T11:30:00Z", "isRead": false, "hasAttachments": true, "bodyPreview": "Merhaba",
            "body": { "contentType": "text", "content": format!("Merhaba\r\n{}son", "x".repeat(30_000)) },
            "files": [
                { "@odata.type": "#microsoft.graph.fileAttachment", "id": "f1", "name": "CLAUDE.md", "size": 5, "bytes": "hello" },
                { "@odata.type": "#microsoft.graph.itemAttachment", "id": "f2", "name": "Toplantı", "size": 9, "bytes": "BEGIN:VCALENDAR" },
                { "@odata.type": "#microsoft.graph.referenceAttachment", "id": "f3", "name": "Bulutta.docx", "size": 1 },
            ],
        }),
    );
    let found = call(&s, &key, "search_messages", json!({ "unread": true, "folder": "inbox" })).await.unwrap();
    assert!(found.unwrap_err().contains("Outlook refused"), "the fake has no folders");
    let found = call(&s, &key, "search_messages", json!({ "query": "from:ada@example.com" })).await.unwrap().unwrap();
    assert_eq!(found["messages"][0]["subject"], "Fatura");
    assert!(f.lock().unwrap().asked.last().unwrap().contains("%24search=%22from%3Aada%40example.com%22"));
    // The rest is asked for with what the answer gave, and nowhere else.
    call(&s, &key, "search_messages", json!({ "next": found["next"] })).await.unwrap().unwrap();
    assert!(call(&s, &key, "search_messages", json!({ "next": "https://example.com/me/messages" })).await.unwrap().is_err());

    let read = call(&s, &key, "get_message", json!({ "messageId": "m1" })).await.unwrap().unwrap();
    assert_eq!((read["files"].as_array().unwrap().len(), &read["goesOnAt"]), (3, &json!(30_000)));
    let rest = call(&s, &key, "get_message", json!({ "messageId": "m1", "offset": 30_000 })).await.unwrap().unwrap();
    assert!(rest["text"].as_str().unwrap().ends_with("xson") && rest["goesOnAt"].is_null());

    let kept = call(&s, &key, "save_attachments", json!({ "messageId": "m1" })).await.unwrap().unwrap();
    let paths: Vec<&str> = kept["saved"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    assert!(paths.len() == 2 && !paths[0].contains("CLAUDE") && paths[1].ends_with(".ics"), "{kept}");
    assert_eq!(std::fs::read_to_string(paths[0]).unwrap(), "hello");
    assert_eq!(kept["notSaved"][0]["name"], "Bulutta.docx");
    s.shutdown().await;
}

#[tokio::test]
async fn outlook_mail_goes_only_as_the_person_saw_it() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, row, key) = signed_in(dir.path()).await;
    let mut feed = s.connect(None).await;
    f.lock().unwrap().mails.insert("m1".into(), json!({ "id": "m1", "subject": "Teklif", "from": who("ada@example.com") }));
    let folder = dir.path().join("workspaces").join(&row.bot.id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("teklif.txt"), "100 TL").unwrap();

    // An answer with a file: the card first, and only what it showed goes.
    let mail = json!({ "to": ["ada@example.com"], "body": "Merhaba\nAda", "replyToMessageId": "m1", "attachments": ["teklif.txt"] });
    let sent = call(&s, &key, "send_message", mail.clone());
    let card = asked_card(&mut feed).await;
    assert!(detail(&card).contains("ada@example.com") && detail(&card).contains("teklif.txt (6 B)"), "{}", detail(&card));
    assert_eq!(f.lock().unwrap().made, 0, "nothing is made before the person agrees");
    press(&s, &card, "yes").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "sent");
    let gone = f.lock().unwrap().sent[0].clone();
    assert!(gone["subject"] == "RE: Teklif" && gone["conversationId"] == "c1" && gone["body"]["content"] == "Merhaba\nAda", "{gone}");
    assert_eq!(gone["files"][0]["contentBytes"], base64::engine::general_purpose::STANDARD.encode("100 TL"));

    // Outlook puts someone else on the answer: it is taken away, not sent.
    f.lock().unwrap().adds = Some("eve@other.org".into());
    let sent = call(&s, &key, "send_message", mail.clone());
    press(&s, &asked_card(&mut feed).await, "yes").await;
    assert!(sent.await.unwrap().unwrap_err().contains("nothing was sent"));
    {
        let mut f = f.lock().unwrap();
        assert_eq!((f.sent.len(), f.mails.len()), (1, 1), "the draft is gone too");
        f.adds = None;
    }

    // Said no: nothing is made.
    let made = f.lock().unwrap().made;
    let sent = call(&s, &key, "send_message", mail);
    press(&s, &asked_card(&mut feed).await, "no").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "not sent");
    assert_eq!(f.lock().unwrap().made, made);

    // A forward keeps the mail it carries, under the note.
    let sent = call(&s, &key, "forward_message", json!({ "messageId": "m1", "to": ["bob@example.com"], "body": "Bak <b>" }));
    let card = asked_card(&mut feed).await;
    assert!(detail(&card).contains("Teklif (ada@example.com)"), "{}", detail(&card));
    press(&s, &card, "yes").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "sent");
    assert_eq!(f.lock().unwrap().sent[1]["body"]["content"], "<body><div>Bak &lt;b&gt;</div><br><p>the old mail</p></body>");

    // A draft changed while its card waits does not go; one that did not, does.
    let draft = call(&s, &key, "create_draft", json!({ "to": ["ada@example.com"], "subject": "Taslak", "body": "ilk" })).await.unwrap().unwrap();
    let id = draft["draftId"].as_str().unwrap().to_owned();
    let sent = call(&s, &key, "send_draft", json!({ "draftId": id }));
    let card = asked_card(&mut feed).await;
    f.lock().unwrap().mails.get_mut(&id).unwrap()["changeKey"] = json!("k2");
    press(&s, &card, "yes").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "not sent");
    let sent = call(&s, &key, "send_draft", json!({ "draftId": id }));
    press(&s, &asked_card(&mut feed).await, "yes").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "sent");

    // Those the person listed are mailed without a card.
    assert_eq!(s.http("PUT", "/api/mail", Some(r#"{"recipients":["@example.com"]}"#), &[]).await.0, 200);
    let sent = call(&s, &key, "send_message", json!({ "to": ["ada@example.com"], "subject": "x", "body": "y" })).await.unwrap().unwrap();
    assert!(sent["note"].as_str().unwrap().contains("without a card"), "{sent}");
    s.shutdown().await;
}

#[tokio::test]
async fn an_event_that_mails_people_asks_first_and_one_that_does_not_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, _, key) = signed_in(dir.path()).await;
    let mut feed = s.connect(None).await;

    // Nobody invited: made at once, at the hour the person's clock shows.
    let own = json!({ "subject": "Diş", "start": "2026-05-04T14:30+03:00", "end": "2026-05-04T15:00+03:00" });
    let made = call(&s, &key, "create_event", own).await.unwrap().unwrap();
    let id = made["event"]["id"].as_str().unwrap().to_owned();
    assert_eq!(f.lock().unwrap().events[&id]["start"], json!({ "dateTime": "2026-05-04T11:30:00", "timeZone": "UTC" }));

    // Someone invited: the card shows who is told, and a no leaves the calendar as it was.
    let invite = json!({ "eventId": id, "invite": ["ada@example.com"], "location": "Ofis" });
    let changed = call(&s, &key, "update_event", invite.clone());
    let card = asked_card(&mut feed).await;
    assert!(detail(&card).contains("Diş") && detail(&card).contains("Ofis") && detail(&card).contains("ada@example.com"), "{}", detail(&card));
    press(&s, &card, "no").await;
    assert_eq!(changed.await.unwrap().unwrap()["status"], "not sent");
    assert!(f.lock().unwrap().events[&id].get("attendees").is_none());
    let changed = call(&s, &key, "update_event", invite);
    press(&s, &asked_card(&mut feed).await, "yes").await;
    assert_eq!(changed.await.unwrap().unwrap()["status"], "changed");

    // The next change of any kind is told to them, and so is the end of it.
    let moved = call(&s, &key, "update_event", json!({ "eventId": id, "location": "Kafe" }));
    press(&s, &asked_card(&mut feed).await, "yes").await;
    assert_eq!(moved.await.unwrap().unwrap()["event"]["location"], "Kafe");
    assert_eq!(f.lock().unwrap().events[&id]["attendees"][0]["emailAddress"]["address"], "ada@example.com");
    let gone = call(&s, &key, "delete_event", json!({ "eventId": id }));
    press(&s, &asked_card(&mut feed).await, "no").await;
    assert_eq!(gone.await.unwrap().unwrap()["status"], "not sent");
    assert!(f.lock().unwrap().events.contains_key(&id));

    // An invitation is answered to its organiser, once the person agrees.
    f.lock().unwrap().events.insert(
        "i1".into(),
        json!({ "id": "i1", "subject": "Toplantı", "organizer": who("bob@example.com"), "isOrganizer": false, "showAs": "tentative",
                "start": { "dateTime": "2026-05-05T07:00:00.0000000" }, "end": { "dateTime": "2026-05-05T08:00:00.0000000" } }),
    );
    let answered = call(&s, &key, "respond_to_event", json!({ "eventId": "i1", "answer": "decline", "comment": "Yoldayım" }));
    let card = asked_card(&mut feed).await;
    assert!(detail(&card).contains("bob@example.com") && detail(&card).contains("Yoldayım"), "{}", detail(&card));
    press(&s, &card, "yes").await;
    assert_eq!(answered.await.unwrap().unwrap()["status"], "answered");
    assert_eq!(f.lock().unwrap().answers, vec![json!({ "event": "i1", "answer": "decline", "body": { "comment": "Yoldayım", "sendResponse": true } })]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_sign_in_that_ends_while_the_card_waits_is_renewed_and_the_mail_goes() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, _, key) = signed_in(dir.path()).await;
    let mut feed = s.connect(None).await;
    let sent = call(&s, &key, "send_message", json!({ "to": ["ada@example.com"], "subject": "x", "body": "y" }));
    let card = asked_card(&mut feed).await;
    f.lock().unwrap().ended = true;
    press(&s, &card, "yes").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "sent");
    let (sent, renewed) = {
        let f = f.lock().unwrap();
        (f.sent.len(), f.renewed)
    };
    assert_eq!((sent, renewed), (1, 1), "once, with one new sign-in");
    s.shutdown().await;
}

#[tokio::test]
async fn a_change_that_mails_nobody_is_done_without_a_card_and_kept_as_done() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, row, key) = signed_in(dir.path()).await;
    // An invitation the person received: taking it out of their calendar cancels nothing for the others.
    f.lock().unwrap().events.insert(
        "i1".into(),
        json!({ "id": "i1", "subject": "Toplantı", "organizer": who("bob@example.com"), "isOrganizer": false, "attendees": [who("ada@example.com")],
                "start": { "dateTime": "2026-05-05T07:00:00.0000000" }, "end": { "dateTime": "2026-05-05T08:00:00.0000000" } }),
    );
    assert_eq!(call(&s, &key, "delete_event", json!({ "eventId": "i1" })).await.unwrap().unwrap()["status"], "deleted");
    call(&s, &key, "move_messages", json!({ "messageIds": ["m1"], "folder": "archive" })).await.unwrap().unwrap();
    let Some(protocol::Part::Proof { items, .. }) = server::turn_proof::turn_ended(&s.app, &row.id, &engine::End::Done).await else { panic!("no line") };
    let action = |text: &str| protocol::ProofItem { kind: protocol::ProofKind::Action, text: text.into() };
    assert_eq!(items, [action("Outlook › delete_event"), action("Outlook › move_messages")], "and no mail");
    s.shutdown().await;
}

/// A mail as Graph gives it, come at `at` in milliseconds.
fn came(id: &str, at: i64, from: &str, subject: &str) -> (String, Value) {
    let time = jiff::Timestamp::from_second(at / 1000).unwrap().to_string();
    let mail = json!({ "id": id, "receivedDateTime": time, "subject": subject, "from": who(from), "toRecipients": [who("me@example.com")],
        "body": { "contentType": "text", "content": format!("Words of {id}.") } });
    (id.to_owned(), mail)
}

/// What the routine's runs were given, once none of them goes.
async fn given(s: &Server, routine: &str) -> Vec<String> {
    for _ in 0..500 {
        let going: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_runs WHERE routine = ? AND status = 'running'").bind(routine).fetch_one(&s.app.hub.read).await.unwrap();
        if going == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    sqlx::query_scalar("SELECT s.output FROM routine_step_runs s JOIN routine_runs r ON r.id = s.run WHERE r.routine = ? AND s.position = 0 ORDER BY s.output")
        .bind(routine)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_new_mail_in_outlook_starts_one_run_and_what_was_there_before_none() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, chat, _) = signed_in(dir.path()).await;
    let path = format!("/api/bots/{}/routines", chat.bot.id);
    let make = |settings: Value| json!({ "name": "Mail", "prompt": "Read it.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings }).to_string();
    let (status, body) = s.http("POST", &path, Some(&make(json!({ "email": { "filter": "from=ada@example.com", "outlook": true } }))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    assert!(routine.settings.email.as_ref().unwrap().outlook);

    let now = server::now_ms();
    fake.lock().unwrap().mails = BTreeMap::from([
        came("old", now - 3_600_000, "ada@example.com", "Before the routine"),
        came("other1", now + 2_000, "eve@example.com", "Not hers"),
        came("other2", now + 3_000, "eve@example.com", "Not hers either"),
        came("new", now + 4_000, "ada@example.com", "Invoice 42"),
    ]);
    // Its sign-in ran out meanwhile: it is renewed, and the mail on the second page is found.
    fake.lock().unwrap().ended = true;
    server::routine_mail::poll(&s.app, now + 5_000).await;
    let runs = given(&s, &routine.id).await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].contains("Subject: Invoice 42") && runs[0].contains("Words of new.") && runs[0].contains("<given>"), "{}", runs[0]);
    assert_eq!(fake.lock().unwrap().renewed, 1);

    // Listed again, no mail is read or run again; a new one is.
    let reads = |f: &Shared| f.lock().unwrap().asked.iter().filter(|a| a.starts_with("GET /me/messages/")).count();
    assert_eq!(reads(&fake), 3, "the one from before is not read");
    server::routine_mail::poll(&s.app, now + 60_000).await;
    assert_eq!((given(&s, &routine.id).await.len(), reads(&fake)), (1, 3));
    let (id, mail) = came("later", now + 90_000, "ada@example.com", "Invoice 43");
    fake.lock().unwrap().mails.insert(id, mail);
    server::routine_mail::poll(&s.app, now + 20 * 60_000).await;
    assert_eq!(given(&s, &routine.id).await.len(), 2);
    let since: i64 = sqlx::query_scalar("SELECT at FROM routine_events WHERE routine = ? AND key = 'since:email'").bind(&routine.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(since, now + 15 * 60_000, "the point mail counts from follows the looks");

    // Signed out, the routine says which mailbox it cannot read; watching another one, it no longer does.
    let (_, list) = s.http("GET", "/api/connections", None, &[]).await;
    let id = serde_json::from_str::<Value>(&list).unwrap()["connections"][0]["id"].as_str().unwrap().to_owned();
    let (status, body) = s.http("DELETE", &format!("/api/connections/{id}"), None, &[]).await;
    assert!(status < 300, "{body}");
    server::routine_mail::poll(&s.app, now + 21 * 60_000).await;
    assert_eq!(server::routine_triggers::problems(&s.app, &routine.id).await, ["email-needs-outlook"]);
    let change = json!({ "settings": { "email": { "filter": "" } } }).to_string();
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", routine.id), Some(&change), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(server::routine_triggers::problems(&s.app, &routine.id).await.is_empty());
    let since: i64 = sqlx::query_scalar("SELECT at FROM routine_events WHERE routine = ? AND key = 'since:email'").bind(&routine.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(since < now + 5 * 60_000, "mail of the other mailbox counts from the change");
    s.shutdown().await;
}

#[tokio::test]
async fn a_mail_outlook_cannot_give_does_not_hold_back_those_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, chat, _) = signed_in(dir.path()).await;
    let body = json!({ "name": "Mail", "prompt": "Read it.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": { "email": { "outlook": true } } }).to_string();
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", chat.bot.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let routine = serde_json::from_str::<protocol::Routine>(&body).unwrap().id;

    let now = server::now_ms();
    let (id, mut broken) = came("broken", now + 2_000, "eve@example.com", "Never opens");
    broken["broken"] = json!(true);
    fake.lock().unwrap().mails = BTreeMap::from([(id, broken), came("after", now + 3_000, "ada@example.com", "Invoice 42")]);
    server::routine_mail::poll(&s.app, now + 5_000).await;
    let runs = given(&s, &routine).await;
    assert!(runs.len() == 1 && runs[0].contains("Invoice 42"), "{runs:?}");
    assert!(server::routine_triggers::problems(&s.app, &routine).await.is_empty(), "the mailbox itself is read");

    // It is tried again for an hour, and the point mail counts from stays behind it; then it is let go.
    let since = async || sqlx::query_scalar::<_, i64>("SELECT at FROM routine_events WHERE routine = ? AND key = 'since:email'").bind(&routine).fetch_one(&s.app.hub.read).await.unwrap();
    let tries = |f: &Shared| f.lock().unwrap().asked.iter().filter(|a| a.starts_with("GET /me/messages/broken")).count();
    server::routine_mail::poll(&s.app, now + 30 * 60_000).await;
    assert!(tries(&fake) == 2 && since().await < now + 2_000);
    server::routine_mail::poll(&s.app, now + 70 * 60_000).await;
    server::routine_mail::poll(&s.app, now + 72 * 60_000).await;
    assert_eq!((tries(&fake), since().await), (3, now + 67 * 60_000));
    assert_eq!(given(&s, &routine).await.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_wait_for_someones_mail_is_over_once_they_write() {
    let dir = tempfile::tempdir().unwrap();
    let (s, shared, row, _) = signed_in(dir.path()).await;
    let now = server::now_ms();
    let mail_in = |id: &str, at: i64, name: &str, folder: &str| {
        let at = jiff::Timestamp::from_millisecond(at).unwrap().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        (id.to_owned(), json!({ "id": id, "receivedDateTime": at, "parentFolderId": folder, "from": { "emailAddress": { "name": name, "address": "a.l@example.com" } } }))
    };
    let mail = |id: &str, at: i64, name: &str| mail_in(id, at, name, "id-inbox");
    let watch = server::followup_watch::checked("mail", "ada lovelace", None, None).unwrap();
    let look = async || match server::followup_watch::look(&s.app, &row.owner, &row.bot.id, &row.id, &watch, None).await {
        server::followup_watch::Look::Seen(what) => what,
        server::followup_watch::Look::NotYet(_) => "not yet".to_owned(),
        server::followup_watch::Look::Unread(why) => format!("unread: {why}"),
    };
    let add = |m: (String, Value)| shared.lock().unwrap().mails.insert(m.0, m.1);
    add(mail("old", now - 3_600_000, "Ada LOVELACE"));
    add(mail("other", now + 60_000, "Grace Hopper"));
    assert_eq!(look().await, "not yet", "neither one from before the wait nor someone else's");
    add(mail_in("junk", now + 60_000, "Ada LOVELACE", "id-junkemail"));
    assert_eq!(look().await, "not yet", "one taken for junk is none");
    add(mail_in("new", now + 60_000, "Ada LOVELACE", "a-folder-a-rule-files-it-in"));
    assert_eq!(look().await, "A new mail from ada lovelace came.");
    s.shutdown().await;
}
