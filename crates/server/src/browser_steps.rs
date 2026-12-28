//! The browser's further steps, beside opening, reading, clicking and typing (`browser`): scrolling, pointing at
//! something, pressing keys, choosing in a list, filling several fields at once, waiting for the page, giving it files
//! and saying how to answer what it asks. They drive the same page, by the numbers the last read gave, and each gives
//! the page back as it is afterwards.

use crate::App;
use crate::browser::{Session, aim, click, gone, locate, page, prepare_field, script, with_page};
use crate::browser_requests::REACT;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How much of what is in view a scroll tells.
const VIEW_MAX: usize = 3000;
/// How long `browser_wait` waits when it is not told, and at most.
const WAIT: f64 = 20.0;
const WAIT_MAX: f64 = 30.0;
/// How often it looks.
const LOOK: Duration = Duration::from_millis(250);
/// How long a press may take to open a file picker.
const PICKER: Duration = Duration::from_secs(5);
const FILES_MAX: usize = 10;
const UPLOAD_MAX: u64 = 50 * 1024 * 1024;
const FIELDS_MAX: usize = 16;

pub fn tools() -> Vec<Tool> {
    let n = json!({ "type": "integer", "minimum": 1, "description": "The element's number from the last browser_read or browser_open." });
    vec![
        Tool {
            name: "browser_scroll",
            description: "Scroll the page, by screens (pages, 1 when left out), or until element n is in view. Returns \
                          where the view is now, the text in view and the page, whose numbered list favours what is near \
                          the view on a long page. Pages that load more as you scroll show it here.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "direction": { "type": "string", "enum": ["down", "up"] },
                    "pages": { "type": "number", "minimum": 0.25, "maximum": 10 },
                    "n": n.clone()
                }
            }),
        },
        Tool {
            name: "browser_drag",
            description: "Drag an element onto another, as a person does with the mouse: a card to another column, a \
                          file onto a drop area of the page, a slider's handle. Give each by its number or its words. \
                          Returns the page afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "n": n.clone(),
                    "target": crate::browser_tools::target_schema(),
                    "selector": crate::browser_tools::selector_schema(),
                    "to": { "type": "integer", "minimum": 1, "description": "The number of the element to drop it on." },
                    "to_target": { "type": "string", "description": "Instead of to: the words of the element to drop it on." }
                }
            }),
        },
        Tool {
            name: "browser_hover",
            description: "Rest the pointer on an element by its number, for menus, tooltips and row actions that show only \
                          under the pointer. Returns the page afterwards, with new numbers.",
            input_schema: json!({ "type": "object", "properties": { "n": n.clone(), "target": crate::browser_tools::target_schema(), "selector": crate::browser_tools::selector_schema() } }),
        },
        Tool {
            name: "browser_press",
            description: "Press a key where the page has the focus: Enter, Escape, Tab, Backspace, Delete, Space, the \
                          arrows (ArrowDown…), Home, End, PageUp, PageDown, Insert, F1–F24, one character, or a combination such \
                          as Shift+Tab or Control+a. Returns the page afterwards, with new numbers.",
            input_schema: json!({
                "type": "object",
                "properties": { "key": { "type": "string", "maxLength": 40 } },
                "required": ["key"]
            }),
        },
        Tool {
            name: "browser_select",
            description: "Choose options of a list (a select element) by their text or value; several only in a list that \
                          takes several. For a list drawn by the page's own script, click it open and click the option. \
                          Returns the page afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "n": n.clone(),
                    "values": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 }
                },
                "required": ["n", "values"]
            }),
        },
        Tool {
            name: "browser_fill",
            description: "Write into several fields at once, each by its number, replacing what is there (a select takes \
                          the option's text, a date 2027-01-31, a time 14:30). Nothing is sent: press the form's button or browser_press Enter after. \
                          Returns the page afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "fields": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": FIELDS_MAX,
                        "items": {
                            "type": "object",
                            "properties": { "n": n.clone(), "text": { "type": "string" } },
                            "required": ["n", "text"]
                        }
                    }
                },
                "required": ["fields"]
            }),
        },
        Tool {
            name: "browser_wait",
            description: "Wait until text shows on the page, until text is gone (such as \"Loading\"), or until the \
                          address contains something, for at most seconds (20 when left out, 30 at most); with none of \
                          these, wait seconds (2 when left out). Returns the page, and what did not come.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "maxLength": 200 },
                    "gone": { "type": "string", "maxLength": 200 },
                    "url": { "type": "string", "maxLength": 2000 },
                    "seconds": { "type": "number", "minimum": 0.5, "maximum": WAIT_MAX }
                }
            }),
        },
        Tool {
            name: "browser_upload",
            description: "Give the page files: n is the file field, or the button that opens the file picker. Paths are \
                          files in your folders, relative to your working folder or full; in your computer's browser also \
                          full paths on that computer. The files go to the site. Returns the page afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "n": n,
                    "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": FILES_MAX }
                },
                "required": ["n", "paths"]
            }),
        },
        Tool {
            name: "browser_dialog",
            description: "Say how to answer the next question the page asks with a dialog (confirm, prompt): accept true \
                          for yes or OK, false for no; text is what a prompt is answered with. Unless you say so, a page's \
                          question is answered no and you are told what it asked; an alert is just closed. Call this, then \
                          take the step that makes the page ask.",
            input_schema: json!({
                "type": "object",
                "properties": { "accept": { "type": "boolean" }, "text": { "type": "string", "maxLength": 1000 } },
                "required": ["accept"]
            }),
        },
    ]
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let bot = caller.bot.as_str();
    match name {
        "browser_scroll" => {
            let up = args["direction"].as_str() == Some("up");
            let pages = args["pages"].as_f64().unwrap_or(1.0).clamp(0.25, 10.0);
            let to = args["n"].as_u64();
            with_page(app, bot, async |s| {
                s.quiet().await?;
                match to {
                    Some(n) => _ = locate(s, n).await?,
                    None => {
                        let size: Value = serde_json::from_str(&s.eval("JSON.stringify([innerWidth, innerHeight])").await?)?;
                        let (w, h) = (size.pointer("/0").and_then(Value::as_f64).unwrap_or(1280.0), size.pointer("/1").and_then(Value::as_f64).unwrap_or(800.0));
                        let dy = if up { -1.0 } else { 1.0 } * pages * h * 0.8;
                        s.call("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": w / 2.0, "y": h / 2.0, "deltaX": 0, "deltaY": dy })).await?;
                    }
                }
                let loaded = s.settle(REACT).await?;
                let place = s.eval(PLACE).await?;
                let view = s.eval(&VIEW.replace("MAX", &VIEW_MAX.to_string())).await?;
                Ok(format!("{}\n\nIn view now:\n{view}\n\n{}", where_now(&place), page(s, loaded).await?))
            })
            .await
        }
        "browser_drag" => {
            let n = args["n"].as_u64().context("n or target is needed")?;
            let to_n = args["to"].as_u64();
            let to_words = args.get("to_target").and_then(Value::as_str).map(str::to_owned);
            with_page(app, bot, async |s| {
                let to = match (to_n, to_words) {
                    (Some(to), _) => to,
                    (None, Some(words)) => crate::browser_tools::by_words(s, &words).await?,
                    (None, None) => bail!("Give where to drop it: to, or to_target."),
                };
                if locate(s, n).await?.is_none() {
                    bail!("Element {n} has no size to take hold of.");
                }
                let Some((x2, y2)) = locate(s, to).await? else { bail!("Element {to} has no size to drop on.") };
                // Bringing the drop target into view can move the element taken hold of: it is pressed where it is now,
                // and only when it is still in view, or the press would take hold of whatever came there instead.
                let Some((x1, y1)) = in_view(s, n).await? else {
                    bail!(
                        "Element {n} and element {to} do not fit in the view together, so one cannot be dragged onto the \
                         other here; move it nearer in steps, or another way the page offers."
                    );
                };
                s.quiet().await?;
                // A drag the page itself runs (draggable elements) is caught and dropped where asked; one made of
                // pointer moves alone follows the mouse.
                s.dragged = None;
                s.call("Input.setInterceptDrags", json!({ "enabled": true })).await?;
                let dragged = drag(s, (x1, y1), (x2, y2)).await;
                // Whatever happened, the button is let go and the page's drags are its own again: the browser is kept
                // for the next steps, and on the computer the person drags in it too.
                let released = s.call("Input.dispatchMouseEvent", mouse("mouseReleased", x2, y2, 0)).await;
                let _ = s.call("Input.setInterceptDrags", json!({ "enabled": false })).await;
                dragged?;
                released?;
                let loaded = s.settle(REACT).await?;
                page(s, loaded).await
            })
            .await
        }
        "browser_hover" => {
            let n = args["n"].as_u64().context("n is needed")?;
            with_page(app, bot, async |s| {
                let Some((x, y)) = locate(s, n).await? else { bail!("Element {n} has no size to point at.") };
                s.quiet().await?;
                if let Some(glide) = s.point(x, y, false) {
                    tokio::time::sleep(glide).await;
                }
                s.call("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y })).await?;
                let loaded = s.settle(REACT).await?;
                page(s, loaded).await
            })
            .await
        }
        "browser_press" => {
            let key = parse_key(args["key"].as_str().context("key is needed")?)?;
            with_page(app, bot, async |s| {
                s.quiet().await?;
                press(s, &key).await?;
                let loaded = s.settle(REACT).await?;
                page(s, loaded).await
            })
            .await
        }
        "browser_select" => {
            let n = args["n"].as_u64().context("n is needed")?;
            let values: Vec<String> = strings(&args["values"]).context("values are needed")?;
            let quoted = serde_json::to_string(&values)?;
            with_page(app, bot, async |s| {
                let done = s.eval(&script(&SELECT.replace("__N__", &n.to_string()).replace("__WANT__", &quoted))).await?;
                match done.as_str() {
                    "gone" => bail!("{}", gone(n)),
                    "notselect" => bail!("Element {n} is not a list of options; click it open and click the option instead."),
                    "single" => bail!("Element {n} takes one option only."),
                    m if m.starts_with("missing:") => bail!("Element {n} has no option like {}.", &m["missing:".len()..]),
                    m if m.starts_with("many:") => {
                        let (like, all): (String, Vec<String>) = serde_json::from_str(&m["many:".len()..]).unwrap_or_default();
                        bail!("More than one option of element {n} is like {like:?}: {}. Give the whole text of the one you mean.", all.join(", "));
                    }
                    _ => {}
                }
                s.quiet().await?;
                let loaded = s.settle(REACT).await?;
                page(s, loaded).await
            })
            .await
        }
        "browser_fill" => {
            let fields: Vec<(u64, String)> = args["fields"]
                .as_array()
                .context("fields are needed")?
                .iter()
                .map(|f| Some((f["n"].as_u64()?, f["text"].as_str()?.to_owned())))
                .collect::<Option<_>>()
                .context("Each field needs n and text.")?;
            if fields.is_empty() || fields.len() > FIELDS_MAX {
                bail!("Give 1 to {FIELDS_MAX} fields.");
            }
            with_page(app, bot, async |s| {
                s.quiet().await?;
                for (i, (n, text)) in fields.iter().enumerate() {
                    let ready = prepare_field(s, *n, text).await.map_err(|e| {
                        if i == 0 { e } else { e.context(format!("The fields before element {n} were filled")) }
                    })?;
                    if ready {
                        s.call("Input.insertText", json!({ "text": text })).await?;
                    }
                }
                let loaded = s.settle(REACT).await?;
                page(s, loaded).await
            })
            .await
        }
        "browser_wait" => {
            let text = args["text"].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
            let left = args["gone"].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
            let url = args["url"].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
            let some = text.is_some() || left.is_some() || url.is_some();
            let seconds = args["seconds"].as_f64().unwrap_or(if some { WAIT } else { 2.0 }).clamp(0.5, WAIT_MAX);
            with_page(app, bot, async |s| {
                if !some {
                    s.pump(Duration::from_secs_f64(seconds)).await?;
                    return page(s, true).await;
                }
                let check = wait_check(text.as_deref(), left.as_deref())?;
                let end = Instant::now() + Duration::from_secs_f64(seconds);
                let mut last = Value::Null;
                loop {
                    // A page on its way to another address has no document to ask yet: that is not there yet.
                    match s.eval(&check).await {
                        Ok(raw) => last = serde_json::from_str(&raw).unwrap_or(Value::Null),
                        Err(e) if s.is_broken() => return Err(e),
                        Err(_) => {}
                    }
                    let moved = url.as_ref().is_none_or(|u| last.get("url").and_then(Value::as_str).is_some_and(|now| now.contains(u.as_str())));
                    if flag(&last, "shown") && flag(&last, "left") && moved {
                        return page(s, true).await;
                    }
                    if Instant::now() >= end {
                        break;
                    }
                    s.pump(LOOK).await?;
                }
                let mut missed = vec![];
                if let Some(t) = text.as_ref().filter(|_| !flag(&last, "shown")) {
                    missed.push(format!("{t:?} did not show on the page in {seconds} seconds."));
                }
                if let Some(t) = left.as_ref().filter(|_| !flag(&last, "left")) {
                    missed.push(format!("{t:?} was still on the page after {seconds} seconds."));
                }
                if let Some(u) = url.as_ref().filter(|u| !last.get("url").and_then(Value::as_str).is_some_and(|now| now.contains(u.as_str()))) {
                    missed.push(format!("The address did not come to contain {u:?} in {seconds} seconds."));
                }
                Ok(format!("{}\n\n{}", missed.join("\n"), page(s, true).await?))
            })
            .await
        }
        "browser_upload" => {
            let n = args["n"].as_u64().context("n is needed")?;
            let paths = strings(&args["paths"]).context("paths are needed")?;
            if paths.is_empty() || paths.len() > FILES_MAX {
                bail!("Give 1 to {FILES_MAX} files.");
            }
            with_page(app, bot, async |s| {
                // Where the browser runs is known only once the step holds it: asked before, the computer could go to
                // sleep in between and the browser start here, with paths that were never checked against the bot's folders.
                let files = if s.desktop() { computer_files(app, caller, &paths).await? } else { own_files(app, caller, &paths).await? };
                upload(s, n, &files).await
            })
            .await
        }
        "browser_dialog" => {
            let accept = args["accept"].as_bool().context("accept is needed")?;
            let text = args["text"].as_str().map(str::to_owned);
            with_page(app, bot, async |s| {
                s.dialog_answer = Some((accept, text.clone()));
                Ok(match (accept, &text) {
                    (true, Some(t)) => format!("The next question the page asks will be answered yes, with {t:?}. Now take the step that makes it ask."),
                    (true, None) => "The next question the page asks will be answered yes. Now take the step that makes it ask.".into(),
                    (false, _) => "The next question the page asks will be answered no.".into(),
                })
            })
            .await
        }
        "browser_tabs" => crate::browser_tabs::call(app, bot, args).await,
        other if crate::browser_log::is_tool(other) => crate::browser_log::call(app, caller, other, args).await,
        other if crate::browser_login::is_tool(other) => crate::browser_login::call(app, caller, other, args).await,
        other if crate::browser_contact::is_tool(other) => crate::browser_contact::call(app, caller, other, args).await,
        other if crate::browser_card::is_tool(other) => crate::browser_card::call(app, caller, other, args).await,
        other => bail!("unknown tool {other}"),
    }
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(|s| s.as_str().map(str::to_owned)).collect()
}

/// The files the bot named, each in one of its folders, as full paths; too many bytes, a missing file or one outside
/// them refuses all. A path's links are followed first, so one cannot lead out.
async fn own_files(app: &App, caller: &Caller, paths: &[String]) -> anyhow::Result<Vec<String>> {
    let chat = app.hub.chat(&caller.chat).await?.context("This chat is gone.")?;
    let place = crate::group_chats::desks::place(app, &chat).await;
    let roots: Vec<PathBuf> = std::iter::once(&place.workdir).chain(&place.extra).filter_map(|r| std::fs::canonicalize(r).ok()).collect();
    let mut total = 0;
    let mut out = vec![];
    for p in paths {
        let given = PathBuf::from(p);
        let full = if given.is_absolute() { given } else { place.workdir.join(given) };
        let real = std::fs::canonicalize(&full).map_err(|_| anyhow::anyhow!("There is no file {p:?}."))?;
        let meta = std::fs::metadata(&real)?;
        if !meta.is_file() {
            bail!("{p:?} is not a file.");
        }
        if !roots.iter().any(|r| real.starts_with(r)) {
            bail!("{p:?} is outside your folders; only files in them can be given to a page.");
        }
        total += meta.len();
        out.push(real.to_string_lossy().into_owned());
    }
    if total > UPLOAD_MAX {
        bail!("The files come to more than {} MB.", UPLOAD_MAX / 1024 / 1024);
    }
    Ok(out)
}

/// The files for the browser on the bot's computer, as paths there: those in the bot's folders here are copied over,
/// under the same limits as for a browser here; another full path must be a file on the computer.
pub async fn computer_files(app: &App, caller: &Caller, paths: &[String]) -> anyhow::Result<Vec<String>> {
    let mut found = vec![];
    for p in paths {
        let own = own_files(app, caller, std::slice::from_ref(p)).await;
        if own.is_err() && p.starts_with('/') {
            if !crate::computer::upload::is_file(app, &caller.bot, p).await? {
                bail!("{p:?} is a file neither in your folders nor on your computer.");
            }
            found.push(None);
        } else {
            found.extend(own?.into_iter().map(Some));
        }
    }
    // All of them together keep to the limit too, before any is copied.
    let own: Vec<String> = found.iter().flatten().cloned().collect();
    own_files(app, caller, &own).await?;
    let mut out = vec![];
    for (given, own) in paths.iter().zip(found) {
        out.push(match own {
            Some(file) => crate::computer::upload::copy_in(app, &caller.bot, std::path::Path::new(&file)).await?,
            None => given.clone(),
        });
    }
    Ok(out)
}

/// Gives a file field the files: the field itself when the number is one, else the field of the picker a press on
/// the element opens, which is caught before it shows.
async fn upload(s: &mut Session, n: u64, files: &[String]) -> anyhow::Result<String> {
    let what = s.eval_at(n, &script(&format!("const e = find({n}); if (!e) return 'gone'; return e.tagName === 'INPUT' && e.type === 'file' ? 'field' : 'other';"))).await?;
    if what == "gone" {
        bail!("{}", gone(n));
    }
    s.quiet().await?;
    if what == "field" {
        let found = s.evaluate_at(n, json!({ "expression": script(&format!("return find({n});")) })).await?;
        let object = found.pointer("/result/objectId").and_then(Value::as_str).context("The file field could not be reached.")?;
        s.call("DOM.setFileInputFiles", json!({ "files": files, "objectId": object })).await?;
    } else {
        s.chooser = None;
        s.call("Page.setInterceptFileChooserDialog", json!({ "enabled": true })).await?;
        let caught = async {
            let at = aim(s, n).await?;
            click(s, n, at, crate::browser_press::How::default()).await?;
            let end = Instant::now() + PICKER;
            while s.chooser.is_none() && Instant::now() < end {
                s.pump(Duration::from_millis(50)).await?;
            }
            anyhow::Ok(s.chooser.take())
        }
        .await;
        // Pickers show as usual again, whatever happened.
        let _ = s.call("Page.setInterceptFileChooserDialog", json!({ "enabled": false })).await;
        let Some(node) = caught? else {
            bail!("Pressing element {n} opened no file picker; give the number of the file field or of the button that opens one.");
        };
        s.call("DOM.setFileInputFiles", json!({ "files": files, "backendNodeId": node })).await?;
    }
    let loaded = s.settle(REACT).await?;
    let names: Vec<&str> = files.iter().map(|f| f.rsplit('/').next().unwrap_or(f)).collect();
    Ok(format!("The page was given {}.\n\n{}", names.join(", "), page(s, loaded).await?))
}

/// The press, the glide and the drop of a drag from `from` to `to`; the button is let go by the caller.
async fn drag(s: &mut Session, (x1, y1): (f64, f64), (x2, y2): (f64, f64)) -> anyhow::Result<()> {
    if let Some(glide) = s.point(x1, y1, false) {
        tokio::time::sleep(glide).await;
    }
    s.call("Input.dispatchMouseEvent", mouse("mouseMoved", x1, y1, 0)).await?;
    s.call("Input.dispatchMouseEvent", mouse("mousePressed", x1, y1, 1)).await?;
    if let Some(glide) = s.point(x2, y2, false) {
        tokio::time::sleep(glide).await;
    }
    const STEPS: u32 = 10;
    for i in 1..=STEPS {
        let f = f64::from(i) / f64::from(STEPS);
        s.call("Input.dispatchMouseEvent", mouse("mouseMoved", x1 + (x2 - x1) * f, y1 + (y2 - y1) * f, 1)).await?;
    }
    s.pump(Duration::from_millis(100)).await?;
    if let Some(data) = s.dragged.take() {
        for kind in ["dragEnter", "dragOver", "drop"] {
            s.call("Input.dispatchDragEvent", json!({ "type": kind, "x": x2, "y": y2, "data": data })).await?;
        }
    }
    Ok(())
}

fn mouse(kind: &str, x: f64, y: f64, buttons: u8) -> Value {
    json!({ "type": kind, "x": x, "y": y, "button": "left", "buttons": buttons, "clickCount": u8::from(kind != "mouseMoved") })
}

/// Where the middle of element `n` is in the window, without scrolling; none when it is out of the view or has no size.
async fn in_view(s: &mut Session, n: u64) -> anyhow::Result<Option<(f64, f64)>> {
    let found = s
        .eval_at(
            n,
            &script(&format!(
                "const e = find({n}); if (!e) return ''; const r = e.getBoundingClientRect(); const x = r.left + r.width / 2, y = r.top + r.height / 2;
                 return JSON.stringify({{ x, y, seen: r.width > 0 && r.height > 0 && x >= 0 && y >= 0 && x <= innerWidth && y <= innerHeight }});"
            )),
        )
        .await?;
    if found.is_empty() {
        bail!("{}", gone(n));
    }
    let at: Value = serde_json::from_str(&found)?;
    if !flag(&at, "seen") {
        return Ok(None);
    }
    let coordinate = |key: &str| at.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    Ok(Some(crate::browser_frames::to_window(s, n, (coordinate("x"), coordinate("y"))).await?))
}

// ---- Keys -------------------------------------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
struct KeyPress {
    key: String,
    code: String,
    vk: i64,
    /// Alt 1, Control 2, Meta 4, Shift 8, as DevTools counts them.
    modifiers: i64,
    /// What the key writes, when it writes something: not under Control, Alt or Meta.
    text: Option<String>,
}

fn parse_key(spec: &str) -> anyhow::Result<KeyPress> {
    let spec = spec.trim();
    // `+` alone, or ending a combination, is the key itself.
    let (mods, last) = match spec.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None if spec == "+" => ("", "+"),
        None => spec.rsplit_once('+').unwrap_or(("", spec)),
    };
    let mut modifiers = 0;
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        modifiers |= match m.to_lowercase().as_str() {
            "alt" | "option" => 1,
            "control" | "ctrl" => 2,
            "meta" | "cmd" | "command" => 4,
            "shift" => 8,
            other => bail!("{other:?} is not a key to hold; use Alt, Control, Meta or Shift."),
        };
    }
    let named = |key: &str, code: &str, vk: i64, text: Option<&str>| (key.to_owned(), code.to_owned(), vk, text.map(str::to_owned));
    let (key, code, vk, text) = match last.to_lowercase().as_str() {
        "enter" | "return" => named("Enter", "Enter", 13, Some("\r")),
        "tab" => named("Tab", "Tab", 9, None),
        "escape" | "esc" => named("Escape", "Escape", 27, None),
        "backspace" => named("Backspace", "Backspace", 8, None),
        "delete" | "del" => named("Delete", "Delete", 46, None),
        "space" | " " => named(" ", "Space", 32, Some(" ")),
        "arrowup" | "up" => named("ArrowUp", "ArrowUp", 38, None),
        "arrowdown" | "down" => named("ArrowDown", "ArrowDown", 40, None),
        "arrowleft" | "left" => named("ArrowLeft", "ArrowLeft", 37, None),
        "arrowright" | "right" => named("ArrowRight", "ArrowRight", 39, None),
        "home" => named("Home", "Home", 36, None),
        "end" => named("End", "End", 35, None),
        "pageup" => named("PageUp", "PageUp", 33, None),
        "pagedown" => named("PageDown", "PageDown", 34, None),
        "insert" | "ins" => named("Insert", "Insert", 45, None),
        // F13 to F24 follow F12 in the key codes; some apps bind their shortcuts to them.
        f if f.len() >= 2 && f.starts_with('f') && f[1..].parse::<i64>().is_ok_and(|n| (1..=24).contains(&n)) => {
            let n: i64 = f[1..].parse()?;
            (format!("F{n}"), format!("F{n}"), 111 + n, None)
        }
        _ => {
            let mut chars = last.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                bail!("{last:?} is not a key; give a key's name (Enter, Escape, ArrowDown…) or one character.");
            };
            let shifted = modifiers & 8 != 0;
            match c {
                'a'..='z' | 'A'..='Z' => {
                    let up = c.to_ascii_uppercase();
                    let typed = if shifted { up } else { c };
                    (typed.to_string(), format!("Key{up}"), up as i64, Some(typed.to_string()))
                }
                '0'..='9' => (c.to_string(), format!("Digit{c}"), c as i64, Some(c.to_string())),
                _ => (c.to_string(), String::new(), 0, Some(c.to_string())),
            }
        }
    };
    let text = text.filter(|_| modifiers & (1 | 2 | 4) == 0);
    Ok(KeyPress { key, code, vk, modifiers, text })
}

async fn press(s: &mut Session, k: &KeyPress) -> anyhow::Result<()> {
    let mut down = json!({
        "type": if k.text.is_some() { "keyDown" } else { "rawKeyDown" },
        "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk, "nativeVirtualKeyCode": k.vk, "modifiers": k.modifiers
    });
    if let Some(o) = down.as_object_mut() {
        if let Some(t) = &k.text {
            o.insert("text".to_owned(), json!(t));
            o.insert("unmodifiedText".to_owned(), json!(t));
        }
        // Selecting everything is a command of the browser's own, which the key alone does not run everywhere.
        if k.code == "KeyA" && k.modifiers & (2 | 4) != 0 {
            o.insert("commands".to_owned(), json!(["selectAll"]));
        }
    }
    s.call("Input.dispatchKeyEvent", down).await?;
    s.call("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk, "nativeVirtualKeyCode": k.vk, "modifiers": k.modifiers })).await?;
    Ok(())
}

// ---- Scripts ------------------------------------------------------------------------------------------------------

/// Chooses options of list `__N__` by their text or value: whole first, then a part of the text that only one option
/// has, as `browser_fill` does. Several alike are named back rather than the first taken.
const SELECT: &str = r#"const e = find(__N__); if (!e) return 'gone'; if (e.tagName !== 'SELECT') return 'notselect';
  const want = __WANT__; const lower = t => t.toLowerCase(); const all = [...e.options];
  const pick = t => { const whole = all.find(o => o.text.trim() === t || o.value === t); return whole ? [whole] : all.filter(o => lower(o.text).includes(lower(t))); };
  const found = want.map(pick); const missing = want.filter((t, i) => !found[i].length);
  if (missing.length) return 'missing:' + JSON.stringify(missing.join(', '));
  const many = found.findIndex(f => f.length > 1);
  if (many >= 0) return 'many:' + JSON.stringify([want[many], found[many].slice(0, 8).map(o => o.text.trim())]);
  const chosen = found.map(f => f[0]);
  if (!e.multiple && chosen.length > 1) return 'single';
  e.scrollIntoView({ block: 'center' });
  for (const o of e.options) o.selected = chosen.includes(o);
  e.dispatchEvent(new Event('input', { bubbles: true })); e.dispatchEvent(new Event('change', { bubbles: true }));
  return 'done';"#;

/// Where the view is on the page, as JSON.
const PLACE: &str = "JSON.stringify({ y: Math.round(scrollY), view: innerHeight, height: Math.round(document.documentElement.scrollHeight) })";

/// Whether the page's answer has `key` set to true; a missing answer or key is false.
fn flag(answer: &Value, key: &str) -> bool {
    answer.get(key).and_then(Value::as_bool) == Some(true)
}

/// The check `browser_wait` runs, with what it waits for put in in one pass: the words are the bot's, and a word of the
/// script's own among them stays as it is.
fn wait_check(text: Option<&str>, left: Option<&str>) -> anyhow::Result<String> {
    Ok(WAIT_CHECK.replace("ARGS", &serde_json::to_string(&(text, left))?))
}

fn where_now(place: &str) -> String {
    let p: Value = serde_json::from_str(place).unwrap_or(Value::Null);
    let int = |k: &str| p.get(k).and_then(Value::as_i64).unwrap_or(0);
    let (y, view, height) = (int("y"), int("view"), int("height"));
    let end = y + view;
    let at = if y <= 0 {
        " (the top)"
    } else if end >= height - 2 {
        " (the end)"
    } else {
        ""
    };
    format!("The view shows {y}–{} of the page's {height} points{at}.", end.min(height))
}

/// The words in view, in the page's order, up to MAX characters.
const VIEW: &str = r#"(() => {
  const out = []; let size = 0;
  const walk = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const t = walk.currentNode; const words = t.textContent.replace(/\s+/g, ' ').trim();
    if (!words || !t.parentElement) continue;
    const style = getComputedStyle(t.parentElement);
    if (style.visibility === 'hidden' || style.display === 'none') continue;
    const range = document.createRange(); range.selectNodeContents(t); const r = range.getBoundingClientRect();
    if (r.width === 0 || r.bottom <= 0 || r.top >= innerHeight) continue;
    out.push(words); size += words.length;
    if (size > MAX) break;
  }
  return out.join('\n').slice(0, MAX);
})()"#;

/// Whether the text shows and the one to be gone is (either `null` when not asked), and the address, as JSON. Case is
/// ignored.
const WAIT_CHECK: &str = r#"(() => {
  const words = (document.body ? document.body.innerText : '').toLowerCase();
  const [text, left] = ARGS;
  return JSON.stringify({ shown: text === null || words.includes(text.toLowerCase()), left: left === null || !words.includes(left.toLowerCase()), url: location.href });
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_by_name_character_and_combination() {
        let enter = parse_key("Enter").unwrap();
        assert_eq!((enter.vk, enter.text.as_deref()), (13, Some("\r")));
        let all = parse_key("Control+a").unwrap();
        assert_eq!((all.code.as_str(), all.modifiers, all.text), ("KeyA", 2, None));
        let back = parse_key("Shift+Tab").unwrap();
        assert_eq!((back.key.as_str(), back.modifiers), ("Tab", 8));
        assert_eq!(parse_key("Shift+x").unwrap().text.as_deref(), Some("X"));
        assert_eq!(parse_key("F5").unwrap().vk, 116);
        assert_eq!(parse_key("F24").unwrap().vk, 135);
        assert_eq!(parse_key("Insert").unwrap().vk, 45);
        assert!(parse_key("F25").is_err());
        assert_eq!(parse_key("Control++").unwrap().key, "+");
        assert!(parse_key("Hyper+a").is_err() && parse_key("Banana").is_err());
    }

    #[test]
    fn words_waited_for_are_put_in_as_they_are() {
        let check = wait_check(Some("Only 2 LEFT"), Some("ARGS and TEXT")).unwrap();
        assert!(check.contains(r#"const [text, left] = ["Only 2 LEFT","ARGS and TEXT"];"#), "{check}");
        assert!(wait_check(None, None).unwrap().contains("const [text, left] = [null,null];"));
    }

    #[test]
    fn the_place_of_the_view_is_told_in_points() {
        assert_eq!(where_now(r#"{"y":0,"view":800,"height":3000}"#), "The view shows 0–800 of the page's 3000 points (the top).");
        assert_eq!(where_now(r#"{"y":2200,"view":800,"height":3000}"#), "The view shows 2200–3000 of the page's 3000 points (the end).");
    }
}
