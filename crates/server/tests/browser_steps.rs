//! The browser's further steps on a page of ours, in a real headless browser: pointing, keys, lists, several fields,
//! waiting, files from the bot's own folder only, the page's questions, scrolling to the end, and tabs.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

/// The number of the first element whose line in a page read contains `what`.
fn number_of(page: &str, what: &str) -> u64 {
    let line = page.lines().find(|l| l.starts_with('[') && l.contains(what)).unwrap_or_else(|| panic!("no element {what:?} in\n{page}"));
    line[1..line.find(']').unwrap()].parse().unwrap()
}

const PAGE: &str = r##"<html><head><title>Steps</title></head><body><h1>Steps</h1>
<div onmouseenter="document.getElementById('menu').style.display = 'block'"><button>Menu</button><div id="menu" style="display:none"><a href="#edit">Edit row</a></div></div>
<input id="k" placeholder="Keys here" onkeydown="if (event.key === 'Escape') document.getElementById('keyout').textContent = 'Escape pressed'"><p id="keyout">no key</p>
<select id="fruit" multiple onchange="document.getElementById('fruitout').textContent = 'Fruit ' + [...this.selectedOptions].map(o => o.text).join('+')"><option>Apple</option><option value="b">Banana</option><option>Cherry</option></select><p id="fruitout">no fruit</p>
<form onsubmit="event.preventDefault(); document.getElementById('formout').textContent = 'Got ' + first.value + ' ' + last.value + ' ' + city.value">
  <input id="first" placeholder="First"><input id="last" placeholder="Last"><select id="city"><option>Ankara</option><option>İzmir</option></select><button>Save form</button></form><p id="formout">no form</p>
<button onclick="setTimeout(() => document.getElementById('lateout').textContent = 'Ready now', 1500)">Start later</button><p id="lateout"></p>
<input type="file" id="direct" onchange="document.getElementById('fileout').textContent = 'Direct ' + this.files[0].name">
<input type="file" id="hidden" style="display:none" onchange="document.getElementById('fileout').textContent = 'Hidden ' + this.files[0].name + ' ' + this.files[0].size">
<button onclick="document.getElementById('hidden').click()">Choose file</button><p id="fileout">no file</p>
<button onclick="document.getElementById('askout').textContent = confirm('Delete it?') ? 'Deleted' : 'Kept'">Delete</button><p id="askout"></p>
<button onclick="document.getElementById('nameout').textContent = 'Name ' + prompt('Your name?')">Ask name</button><p id="nameout"></p>
<button onclick="window.open('/second')">Open second</button>
<p>Only 2 LEFT</p><select id="plan" onchange="document.getElementById('planout').textContent = 'Plan ' + this.value"><option>Professional</option><option>Pro Plus</option></select><p id="planout">no plan</p>
<div draggable="true" role="button" aria-label="Far card" style="width:80px;height:40px" ondragstart="event.dataTransfer.setData('text/plain', 'far')">Far card</div>
<div style="height:3000px"></div><p>Bottom of the page</p>
<div role="button" aria-label="Far bin" style="width:200px;height:100px" ondragover="event.preventDefault()" ondrop="event.preventDefault(); document.getElementById('farout').textContent = 'Dropped far'">Far bin</div><p id="farout">nothing dropped far</p></body></html>"##;

/// Fields whose value is picked. The date's setter is one a page's framework put on it, which would miss a change.
const PICKED: &str = r##"<html><head><title>Picked</title></head><body>
<input type="date" id="day" aria-label="Day" min="2027-01-01"><input type="time" id="hour" aria-label="Hour"><input type="datetime-local" id="both" aria-label="Both">
<input type="month" id="month" aria-label="Month"><input type="color" id="paint" aria-label="Paint"><input type="range" id="slide" aria-label="Slide" min="0" max="10">
<input type="date" id="shut" aria-label="Shut" readonly><input type="time" id="half" aria-label="Half" step="1800"><p id="out">nothing</p>
<script>
let heard = [];
Object.defineProperty(day, 'value', { configurable: true, get() { return Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').get.call(this); }, set() { heard.push('framework'); } });
for (const e of document.querySelectorAll('input')) for (const kind of ['input', 'change']) e.addEventListener(kind, () => { heard.push(kind); out.textContent = [day, hour, both, month, paint, slide].map(e => e.value).join(' | ') + ' heard ' + heard.join(','); });
</script></body></html>"##;

/// A form in another site's frame (localhost, against the page's 127.0.0.1), whose button opens the picker of a field
/// no one sees.
const FRAMED: &str = r##"<html><head><title>Framed</title></head><body><h1>Apply here</h1><iframe id="form" style="width:420px;height:200px"></iframe>
<script>document.getElementById('form').src = 'http://localhost:' + location.port + '/form';</script></body></html>"##;
const FORM: &str = r##"<html><body><input type="file" id="cv" style="display:none" onchange="document.getElementById('got').textContent = 'Framed ' + this.files[0].name + ' ' + this.files[0].size">
<button onclick="document.getElementById('cv').click()">Attach CV</button><p id="got">nothing attached</p></body></html>"##;

async fn site() -> String {
    let second = "<html><head><title>Second</title></head><body><p>The second page</p></body></html>";
    let app = axum::Router::new()
        .route("/", axum::routing::get(|| async { axum::response::Html(PAGE) }))
        .route("/picked", axum::routing::get(|| async { axum::response::Html(PICKED) }))
        .route("/framed", axum::routing::get(|| async { axum::response::Html(FRAMED) }))
        .route("/form", axum::routing::get(|| async { axum::response::Html(FORM) }))
        .route("/second", axum::routing::get(move || async move { axum::response::Html(second) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

/// A date put in as text left the field empty, and pressed as keys it became another date.
#[tokio::test]
async fn a_bot_sets_fields_whose_value_is_picked() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let base = site().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let (status, body) = s.http("PATCH", &format!("/api/bots/{}", row.bot.id), Some(&json!({ "browser": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (failed, page) = call(&s, &key, "browser_open", json!({ "url": format!("{base}/picked") })).await;
    assert!(!failed, "{page}");
    let n = |what: &str| number_of(&page, &format!("\"{what}\""));

    let fields = json!([
        { "n": n("Day"), "text": "2027-05-01" }, { "n": n("Hour"), "text": "14:30" }, { "n": n("Both"), "text": "2027-05-01 09:15" },
        { "n": n("Month"), "text": "2027-05" }, { "n": n("Paint"), "text": "#1A2B3C" }, { "n": n("Slide"), "text": "7" }
    ]);
    let (failed, filled) = call(&s, &key, "browser_fill", json!({ "fields": fields })).await;
    assert!(!failed && filled.contains("2027-05-01 | 14:30 | 2027-05-01T09:15 | 2027-05 | #1a2b3c | 7 heard input,change"), "{filled}");
    assert!(!filled.contains("framework"), "{filled}");
    // Asked to press keys, a date is still set whole.
    let (failed, typed) = call(&s, &key, "browser_type", json!({ "n": n("Day"), "text": "2027-06-02", "keys": true })).await;
    assert!(!failed && typed.contains("2027-06-02 | 14:30"), "{typed}");
    // One the field does not take leaves it as it was and says how it is written.
    for (field, text, why) in [("Day", "03.07.2027", "Write it as 2027-01-31, from 2027-01-01"), ("Day", "2026-12-31", "from 2027-01-01"), ("Slide", "11", "from 0 to 10"), ("Half", "14:10", "in steps of 1800 seconds"), ("Shut", "2027-05-01", "read-only")] {
        let (failed, said) = call(&s, &key, "browser_type", json!({ "n": n(field), "text": text })).await;
        assert!(failed && said.contains(why), "{field}: {said}");
    }
    let (_, after) = call(&s, &key, "browser_read", json!({})).await;
    assert!(after.contains("2027-06-02 | 14:30 | 2027-05-01T09:15 | 2027-05 | #1a2b3c | 7"), "{after}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_points_presses_chooses_fills_waits_gives_files_answers_scrolls_and_keeps_tabs() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let base = site().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "browser": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");

    let (failed, page) = call(&s, &key, "browser_open", json!({ "url": base })).await;
    assert!(!failed && !page.contains("Edit row"), "{page}");

    // A menu that shows only under the pointer.
    let (failed, page) = call(&s, &key, "browser_hover", json!({ "n": number_of(&page, "button \"Menu\"") })).await;
    assert!(!failed && page.contains("link \"Edit row\""), "{page}");

    // A key where the focus is.
    call(&s, &key, "browser_click", json!({ "n": number_of(&page, "placeholder=\"Keys here\"") })).await;
    let (failed, page) = call(&s, &key, "browser_press", json!({ "key": "Escape" })).await;
    assert!(!failed && page.contains("Escape pressed"), "{page}");

    // Several options of a list that takes several, by text and by value.
    let (failed, page) = call(&s, &key, "browser_select", json!({ "n": number_of(&page, "select"), "values": ["Apple", "b"] })).await;
    assert!(!failed && page.contains("Fruit Apple+Banana"), "{page}");
    let (failed, said) = call(&s, &key, "browser_select", json!({ "n": number_of(&page, "select"), "values": ["Mango"] })).await;
    assert!(failed && said.contains("no option like"), "{said}");

    // Several fields at once, then the form's button.
    let fields = json!([
        { "n": number_of(&page, "placeholder=\"First\""), "text": "Ada" },
        { "n": number_of(&page, "placeholder=\"Last\""), "text": "Lovelace" },
        { "n": number_of(&page, "options: Ankara"), "text": "İzmir" }
    ]);
    let (failed, page) = call(&s, &key, "browser_fill", json!({ "fields": fields })).await;
    assert!(!failed && page.contains("no form"), "filling sends nothing: {page}");
    let (_, page) = call(&s, &key, "browser_click", json!({ "n": number_of(&page, "button \"Save form\"") })).await;
    assert!(page.contains("Got Ada Lovelace İzmir"), "{page}");

    // Waiting for words that come later, and saying what did not come.
    let (_, page) = call(&s, &key, "browser_click", json!({ "n": number_of(&page, "button \"Start later\"") })).await;
    let (failed, waited) = call(&s, &key, "browser_wait", json!({ "text": "ready NOW", "seconds": 10 })).await;
    assert!(!failed && waited.contains("Ready now") && !waited.contains("did not show"), "{waited}");
    let (_, missed) = call(&s, &key, "browser_wait", json!({ "text": "Never here", "seconds": 1 })).await;
    assert!(missed.contains("\"Never here\" did not show on the page in 1 seconds."), "{missed}");
    // Words that are also the check's own are waited for as they are.
    let (failed, waited) = call(&s, &key, "browser_wait", json!({ "text": "2 LEFT", "gone": "Loading", "seconds": 2 })).await;
    assert!(!failed && !waited.contains("did not show"), "{waited}");

    // A part of an option's text that two options have chooses neither, and says which.
    let plan = number_of(&waited, "options: Professional");
    let (failed, said) = call(&s, &key, "browser_select", json!({ "n": plan, "values": ["Pro"] })).await;
    assert!(failed && said.contains("More than one option") && said.contains("Professional, Pro Plus"), "{said}");
    let (failed, chosen) = call(&s, &key, "browser_select", json!({ "n": plan, "values": ["Plus"] })).await;
    assert!(!failed && chosen.contains("Plan Pro Plus"), "{chosen}");

    // A drop target too far to be in view with the card: nothing is taken hold of in the card's stead.
    let (failed, said) = call(&s, &key, "browser_drag", json!({ "target": "Far card", "to_target": "Far bin" })).await;
    assert!(failed && said.contains("do not fit in the view together"), "{said}");
    let (_, read) = call(&s, &key, "browser_read", json!({})).await;
    assert!(read.contains("nothing dropped far"), "{read}");

    // Files from the bot's own folder, into a field and through a button's picker; nothing from elsewhere.
    let own = s.app.config.data_dir.join("workspaces").join(&bot);
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("notes.txt"), "twelve bytes").unwrap();
    std::fs::write(s.app.config.data_dir.join("elsewhere.txt"), "not yours").unwrap();
    let (failed, given) = call(&s, &key, "browser_upload", json!({ "n": number_of(&page, "input (file)"), "paths": ["notes.txt"] })).await;
    assert!(!failed && given.contains("Direct notes.txt"), "{given}");
    let (failed, given) = call(&s, &key, "browser_upload", json!({ "n": number_of(&given, "button \"Choose file\""), "paths": [own.join("notes.txt")] })).await;
    assert!(!failed && given.contains("Hidden notes.txt 12"), "{given}");
    let (failed, said) = call(&s, &key, "browser_upload", json!({ "n": number_of(&given, "input (file)"), "paths": ["../../elsewhere.txt"] })).await;
    assert!(failed && said.contains("outside your folders"), "{said}");

    // A page's question is answered no unless the bot says otherwise first; then yes, once.
    let delete = number_of(&given, "button \"Delete\"");
    let (failed, page) = call(&s, &key, "browser_click", json!({ "n": delete })).await;
    assert!(!failed && page.contains("Kept") && page.contains("The page asked (confirm): \"Delete it?\""), "{page}");
    let (failed, _) = call(&s, &key, "browser_dialog", json!({ "accept": true })).await;
    assert!(!failed);
    let (_, page) = call(&s, &key, "browser_click", json!({ "n": number_of(&page, "button \"Delete\"") })).await;
    assert!(page.contains("Deleted"), "{page}");
    call(&s, &key, "browser_dialog", json!({ "accept": true, "text": "Ada" })).await;
    let (_, page) = call(&s, &key, "browser_click", json!({ "n": number_of(&page, "button \"Ask name\"") })).await;
    assert!(page.contains("Name Ada"), "{page}");

    // Scrolling tells where the view is and what is in it.
    let (failed, page) = call(&s, &key, "browser_scroll", json!({ "pages": 10 })).await;
    assert!(!failed && page.contains("(the end)") && page.contains("In view now:\nBottom of the page"), "{page}");
    let (_, page) = call(&s, &key, "browser_scroll", json!({ "direction": "up", "pages": 10 })).await;
    assert!(page.contains("(the top)"), "{page}");

    // A tab the site's script opens is listed (a link opens in the same tab); the bot goes there, opens and closes its own, and comes back.
    call(&s, &key, "browser_click", json!({ "n": number_of(&page, "button \"Open second\"") })).await;
    let (failed, list) = call(&s, &key, "browser_tabs", json!({ "action": "list" })).await;
    assert!(!failed && list.starts_with("2 tabs open:\n1. Steps — ") && list.contains("(you are on this one)\n2. "), "{list}");
    let (failed, page) = call(&s, &key, "browser_tabs", json!({ "action": "select", "index": 2 })).await;
    assert!(!failed && page.starts_with("You are on tab 2 now.") && page.contains("The second page"), "{page}");
    let (failed, page) = call(&s, &key, "browser_tabs", json!({ "action": "new", "url": format!("{base}/second") })).await;
    assert!(!failed && page.starts_with("You are on the new tab 3 now.") && page.contains("The second page"), "{page}");
    let (failed, list) = call(&s, &key, "browser_tabs", json!({ "action": "close", "index": 3 })).await;
    assert!(!failed && list.contains("2 tabs open:") && list.contains("2. Second — ") && list.trim_end().ends_with("(you are on this one)"), "{list}");
    let (failed, list) = call(&s, &key, "browser_tabs", json!({ "action": "close", "index": 2 })).await;
    assert!(!failed && list.contains("1 tab open:\n1. Steps — ") && list.trim_end().ends_with("(you are on this one)"), "{list}");
    let (_, page) = call(&s, &key, "browser_read", json!({})).await;
    assert!(page.contains("Bottom of the page"), "{page}");
    let (failed, said) = call(&s, &key, "browser_tabs", json!({ "action": "select", "index": 5 })).await;
    assert!(failed && said.contains("There is no tab 5"), "{said}");
    // Kept for the person no longer than an hour, and let go again.
    let (failed, said) = call(&s, &key, "browser_tabs", json!({ "action": "keep", "minutes": 600 })).await;
    assert!(!failed && said.contains("stays open for 60 minutes"), "{said}");
    let (failed, said) = call(&s, &key, "browser_tabs", json!({ "action": "keep", "minutes": 0 })).await;
    assert!(!failed && said.contains("not kept open any more"), "{said}");
    s.shutdown().await;
}

/// Many forms are another site's, shown in a frame, and take a file only through a button of theirs.
#[tokio::test]
async fn a_bot_gives_a_file_through_the_button_of_a_form_in_another_sites_frame() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let base = site().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: bot.clone(), person: row.owner });
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "browser": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let own = s.app.config.data_dir.join("workspaces").join(&bot);
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("cv.txt"), "twelve bytes").unwrap();

    let (failed, page) = call(&s, &key, "browser_open", json!({ "url": format!("{base}/framed") })).await;
    assert!(!failed && page.contains("nothing attached"), "{page}");
    let (failed, page) = call(&s, &key, "browser_upload", json!({ "n": number_of(&page, "button \"Attach CV\""), "paths": ["cv.txt"] })).await;
    assert!(!failed && page.contains("Framed cv.txt 12"), "{page}");
    // The frame's pickers were let go of again, so the next file goes the same way.
    let (failed, page) = call(&s, &key, "browser_upload", json!({ "n": number_of(&page, "button \"Attach CV\""), "paths": ["cv.txt"] })).await;
    assert!(!failed && page.contains("Framed cv.txt 12"), "{page}");
    s.shutdown().await;
}
