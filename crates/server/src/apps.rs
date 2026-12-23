//! Apps: pages a bot makes for the person (a form, a tracker, a calculator, a chart), kept on the server with the data
//! each page stores. A bot writes one HTML file in its folder and shows it in the chat; the person opens it in their
//! browser and keeps it among their apps, or asks the bot to.
//!
//! The page is served at `/p/<token>`, outside `/api`: the token stands for the person for this one page and its
//! data, and for nothing else. The API takes only a bearer key, never a cookie, so the page cannot reach the person's
//! account; the page also runs sandboxed in an origin of its own, so it cannot read another page's data or this
//! server's. What it keeps with `localStorage` (or `window.openrustbot.storage`, or `window.leafbot.state` for a page
//! written for the earlier Leaf Bot) is sent back here and handed to the page again the next time it opens.

pub(crate) mod ask;
mod icon;
mod kit;
mod link_tags;
pub(crate) mod preview;
pub(crate) mod tell;
pub mod tiles;

use crate::mcp::{Caller, Tool};
use crate::api::Failure;
use crate::{App, new_id, now_ms};
use anyhow::{Context, bail};
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use protocol::{CardSpec, PageApp, PageApps};
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The largest page kept.
pub const PAGE_MAX: u64 = 2 << 20;
/// Pages one person has, shown or saved. Past it a new page takes the place of the oldest one not saved, which the
/// person cannot see on their Apps page to delete.
const APPS_MAX: i64 = 300;
const NAME_MAX: usize = 80;
/// What one page keeps: keys, one key's length, one value's, and all of them together.
const KEYS_MAX: i64 = 1000;
const KEY_MAX: usize = 200;
const VALUE_MAX: usize = 1 << 20;
const KEPT_MAX: i64 = 10 << 20;
/// What app_data gives the bot at most.
const DATA_OUT_MAX: usize = 40_000;

/// A page opens only while its person is still a member of this server.
const OWNER_IN: &str = "EXISTS (SELECT 1 FROM people p WHERE p.id = a.owner AND p.removed_at IS NULL)";

/// Where a page opens; the token is its only key.
pub const PAGE_PATH: &str = "/p/{token}";
pub const STATE_PATH: &str = "/p/{token}/state";
pub const TABLES_PATH: &str = "/p/{token}/tables";
pub const ROWS_PATH: &str = "/p/{token}/rows";
pub const ROW_ADD_PATH: &str = "/p/{token}/rows/add";
pub const ROW_UPDATE_PATH: &str = "/p/{token}/rows/update";
pub const ROW_DELETE_PATH: &str = "/p/{token}/rows/delete";

/// Hosts a page may load its libraries from. Nothing else is reached over the network, so a page cannot send what it
/// keeps anywhere but back here.
pub(crate) const LIBRARIES: &str = "https://cdn.jsdelivr.net https://unpkg.com https://cdnjs.cloudflare.com";
/// Where a page's web fonts come from: their style sheets and the files.
pub(crate) const FONT_STYLES: &str = "https://fonts.googleapis.com";
pub(crate) const FONT_FILES: &str = "https://fonts.gstatic.com";

fn link(token: &str) -> String {
    format!("/p/{token}")
}

pub(crate) fn new_token() -> String {
    rand::random::<[u8; 24]>().iter().map(|b| format!("{b:02x}")).collect()
}

const COLS: &str = "a.id, a.bot, a.name, a.token, a.saved_at, a.updated_at, (SELECT COUNT(*) FROM app_state s WHERE s.app = a.id), a.icon";
/// Where `a.path` comes after [`COLS`].
const PATH_COL: usize = 8;

fn page_app(r: &sqlx::sqlite::SqliteRow) -> PageApp {
    PageApp {
        id: r.get(0),
        bot: r.get(1),
        name: r.get(2),
        link: link(&r.get::<String, _>(3)),
        saved_at: r.get(4),
        updated_at: r.get(5),
        kept: r.get(6),
        icon: r.get(7),
    }
}

// ---- The page file -------------------------------------------------------------------------------------------------

/// The page `path` names in the caller's folder: its path there and its text. Only an HTML file inside the folder.
async fn page_file(app: &App, caller: &Caller, path: &str) -> anyhow::Result<(String, String)> {
    let root = app.config.data_dir.join("workspaces").join(&caller.bot);
    let root = tokio::fs::canonicalize(&root).await.context("Your folder has no files yet; write the page there first.")?;
    let given = Path::new(path.trim());
    let full: PathBuf = if given.is_absolute() { given.to_path_buf() } else { root.join(given) };
    let full = tokio::fs::canonicalize(&full).await.with_context(|| format!("There is no file {path} in your folder ({}).", root.display()))?;
    if !full.starts_with(&root) {
        bail!("The page must be a file in your folder ({}).", root.display());
    }
    let html = full.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
    if !html {
        bail!("A page is one .html file, with its CSS and JavaScript inside it.");
    }
    if !tokio::fs::metadata(&full).await?.is_file() {
        bail!("{path} is not a file.");
    }
    let text = tokio::task::spawn_blocking({
        let (root, full) = (root.clone(), full.clone());
        move || read_inside(&root, &full)
    })
    .await??;
    let rel = full.strip_prefix(&root).unwrap_or(&full).to_string_lossy().replace('\\', "/");
    Ok((rel, text))
}

/// The page at `full`, read through one handle, and only when that handle is still the file inside `root`: the bot
/// may change its folder while the page is read, and a link put in place of a file or a folder on the way would
/// otherwise have a file from outside read as its page.
fn read_inside(root: &Path, full: &Path) -> anyhow::Result<String> {
    use std::io::Read;
    let file = std::fs::File::open(full)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        bail!("The page is not a file.");
    }
    let mut bytes = Vec::new();
    // Read to one byte past the limit, so a file that grows after it was looked at is still refused.
    (&file).take(PAGE_MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > PAGE_MAX {
        bail!("The page is larger than {} MB; make it smaller.", PAGE_MAX >> 20);
    }
    let now = std::fs::canonicalize(full).ok().filter(|now| now.starts_with(root));
    let same = match (same_file::Handle::from_file(file), now.map(same_file::Handle::from_path)) {
        (Ok(read), Some(Ok(there))) => read == there,
        _ => false,
    };
    if !same {
        bail!("The page changed in your folder while it was read; show it again.");
    }
    String::from_utf8(bytes).context("The page is not UTF-8 text.")
}

/// The name a page goes by when none is given: its file's, without the extension.
fn name_of_file(rel: &str) -> String {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if stem.eq_ignore_ascii_case("index") {
        // `index.html` says nothing; the folder it is in does.
        rel.rsplit('/').nth(1).unwrap_or(stem).to_owned()
    } else {
        stem.to_owned()
    }
}

fn clean_name(name: Option<&str>) -> anyhow::Result<Option<String>> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else { return Ok(None) };
    if name.chars().count() > NAME_MAX {
        bail!("A name is at most {NAME_MAX} characters.");
    }
    Ok(Some(name.to_owned()))
}

/// Keeps the page `rel` of the caller's bot as it is now: the same file stays the same app, with its data. `save`
/// puts it among the person's apps.
async fn keep(app: &App, caller: &Caller, rel: &str, page: &str, name: Option<String>, icon: Option<String>, save: bool) -> anyhow::Result<PageApp> {
    let now = now_ms();
    let mut w = app.hub.writer().await;
    let found: Option<String> =
        sqlx::query_scalar("SELECT id FROM apps WHERE owner = ? AND bot = ? AND path = ?").bind(&caller.person).bind(&caller.bot).bind(rel).fetch_optional(&mut *w).await?;
    let id = match found {
        Some(id) => {
            // Shown again without an icon, it keeps the one it has.
            sqlx::query("UPDATE apps SET page = ?, name = COALESCE(?, name), icon = COALESCE(?, icon), saved_at = CASE WHEN ? THEN COALESCE(saved_at, ?) ELSE saved_at END, updated_at = ? WHERE id = ?")
                .bind(page)
                .bind(&name)
                .bind(&icon)
                .bind(save)
                .bind(now)
                .bind(now)
                .bind(&id)
                .execute(&mut *w)
                .await?;
            id
        }
        None => {
            let have: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM apps WHERE owner = ?").bind(&caller.person).fetch_one(&mut *w).await?;
            if have >= APPS_MAX {
                let oldest: Option<String> = sqlx::query_scalar("SELECT id FROM apps WHERE owner = ? AND saved_at IS NULL ORDER BY updated_at LIMIT 1")
                    .bind(&caller.person)
                    .fetch_optional(&mut *w)
                    .await?;
                let Some(oldest) = oldest else {
                    bail!("The person keeps {APPS_MAX} apps already; they can delete some on their Apps page.");
                };
                sqlx::query("DELETE FROM apps WHERE id = ?").bind(&oldest).execute(&mut *w).await?;
            }
            let id = new_id();
            sqlx::query("INSERT INTO apps (id, owner, bot, path, name, page, icon, token, saved_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(&id)
                .bind(&caller.person)
                .bind(&caller.bot)
                .bind(rel)
                .bind(name.unwrap_or_else(|| name_of_file(rel)))
                .bind(page)
                .bind(&icon)
                .bind(new_token())
                .bind(save.then_some(now))
                .bind(now)
                .bind(now)
                .execute(&mut *w)
                .await?;
            id
        }
    };
    let row = sqlx::query(&format!("SELECT {COLS} FROM apps a WHERE a.id = ?")).bind(&id).fetch_one(&mut *w).await?;
    Ok(page_app(&row))
}

/// A name as compared: lowercase, with the Turkish dotted and dotless i the same (SQLite's `lower` folds ASCII only).
fn folded(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| *c != '\u{307}').map(|c| if c == 'ı' { 'i' } else { c }).collect()
}

/// One of the person's apps the caller's bot made, by its name or its file.
async fn own_app(app: &App, caller: &Caller, want: &str) -> anyhow::Result<(PageApp, String)> {
    let want = want.trim();
    let rows = own_apps(app, caller, want).await?;
    match rows.as_slice() {
        [one] => Ok((page_app(one), one.get(PATH_COL))),
        [] => bail!("You have no app {want}; apps_list shows yours."),
        _ => bail!("Several of your apps go by {want}; name it by its file."),
    }
}

/// The caller's bot's apps that go by `want`: its name, its file or its id.
async fn own_apps(app: &App, caller: &Caller, want: &str) -> anyhow::Result<Vec<sqlx::sqlite::SqliteRow>> {
    let rows = sqlx::query(&format!("SELECT {COLS}, a.path FROM apps a WHERE a.owner = ? AND a.bot = ?")).bind(&caller.person).bind(&caller.bot).fetch_all(&app.hub.read).await?;
    Ok(going_by(rows, want))
}

/// The rows (read with [`COLS`] and the path) of apps that go by `want`.
fn going_by(rows: Vec<sqlx::sqlite::SqliteRow>, want: &str) -> Vec<sqlx::sqlite::SqliteRow> {
    let name = folded(want);
    rows.into_iter().filter(|r| folded(&r.get::<String, _>(2)) == name || r.get::<String, _>(PATH_COL) == want || r.get::<String, _>(0) == want).collect()
}

/// One of the person's apps a bot may give an icon: its own page, or one another of the person's bots made that the
/// person keeps among their apps. The bot's own wins when both go by the name; several of its own by the name are a
/// question for the bot, not a reason to look among the others.
async fn icon_app(app: &App, caller: &Caller, want: &str) -> anyhow::Result<PageApp> {
    let want = want.trim();
    if !own_apps(app, caller, want).await?.is_empty() {
        return Ok(own_app(app, caller, want).await?.0);
    }
    let rows = sqlx::query(&format!("SELECT {COLS}, a.path FROM apps a WHERE a.owner = ? AND a.bot != ? AND a.saved_at IS NOT NULL"))
        .bind(&caller.person)
        .bind(&caller.bot)
        .fetch_all(&app.hub.read)
        .await?;
    let rows = going_by(rows, want);
    match rows.as_slice() {
        [one] => Ok(page_app(one)),
        [] => bail!("The person has no app {want}; apps_list shows theirs."),
        _ => bail!("Several of the person's apps go by {want}; name it by its file."),
    }
}

/// How to make a page, given to a bot when it asks (`page_guide`), so the kit's reference is not paid for on every turn.
const GUIDE: &str = include_str!("apps/guide.md");

/// What a bot is told about an icon it may give with a page.
const ICON_ABOUT: &str = "Optional: the app's icon on the person's Apps page, as SVG markup drawn whole as a square tile (a \
                          square viewBox, your own rounded background filling it, a simple bold symbol on it). Shown \
                          again without one, the page keeps the icon it has.";

/// An icon a bot gave, as kept, or why it was not taken.
fn checked_icon(raw: &str) -> anyhow::Result<String> {
    icon::checked(raw).map_err(|why| anyhow::anyhow!("{why}"))
}

pub(crate) use icon::checked as checked_icon_markup;

// ---- The tools -----------------------------------------------------------------------------------------------------

pub fn tools() -> Vec<Tool> {
    let mut tools = all_tools();
    // A look needs a browser on the server; without one the bot is not sent to a tool that cannot work.
    if crate::browser::find_binary().is_err() && !crate::browser_shell::pinned_here() {
        tools.retain(|t| t.name != "page_preview");
    }
    tools
}

fn all_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "show_page",
            description: "Show a page you made in this chat: one HTML file in your folder (a small app, a form, a tracker, a \
                          customer list, a calculator, numbers and charts of your tables, which the person may call a \
                          dashboard). Make it when the person asks for an app or a tool: do not ask them what \
                          platform it should run on, it is this page. The person opens it from the card and can keep \
                          it among their apps (Uygulamalar). Put the CSS and JavaScript inside the file; libraries load \
                          only from cdn.jsdelivr.net, unpkg.com or cdnjs.cloudflare.com. The page reads and writes \
                          rows of your own tables (`await openrustbot.table(\"Name\")`), keeps localStorage on the \
                          server (you read it with app_data), and its buttons can write to you \
                          (`openrustbot.tell(text)`). Build it from the kit `openrustbot.ui` (stats, tables, forms, a \
                          stage board, charts) rather than drawing your own. Before you write a page, read page_guide \
                          once in this chat for the kit and the tables API, and when you have page_preview look at the \
                          page with it before you show it. To change the page, write the file again and show it again: the same \
                          file stays the same app and keeps its data.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The .html file, in your folder or relative to it." },
                    "title": { "type": "string", "description": "What the page is, in the person's language (its app's name)." },
                    "icon": { "type": "string", "description": ICON_ABOUT }
                },
                "required": ["path"]
            }),
        },
        Tool {
            name: "page_guide",
            description: "How to make a page for the person: the kit `openrustbot.ui` (figures, tables, forms, a stage \
                          board, charts, buttons that write to you), the tables API a page has, the order to work in and \
                          an example. Read it before you write or change a page, once in a chat.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        Tool {
            name: "page_preview",
            description: "Look at a page you made before you show it: it opens on the server as it will for the person \
                          (your tables, what its app keeps, the same rules), and you get a picture of it with its script \
                          errors, blocked or failed requests, its height and anything wider than the window. The person \
                          sees nothing of it and their app keeps the page it had. Its scripts run for real, so a page \
                          that writes rows, or a button you have pressed that does, writes them now too. Look after you \
                          write or change a page and fix what you see first; look at the phone window too when the \
                          person uses the phone.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The page's .html file in your folder." },
                    "window": { "type": "string", "enum": ["desktop", "phone"], "description": "The window it is opened in: desktop (1100 px, the default) or phone (390 px)." },
                    "dark": { "type": "boolean", "description": "Look at it in dark mode." },
                    "press": { "type": "array", "items": { "type": "string" }, "maxItems": 5, "description": "Press these in turn before the picture, as the person would: a CSS selector or the words on a button, tab, link or card (\"Ekle\", \"#save\"). The picture then shows the window, with the form or window they opened." }
                },
                "required": ["path"]
            }),
        },
        Tool {
            name: "app_save",
            description: "Keep a page you made among the person's apps (Uygulamalar), as the Save button on its card does. Use \
                          it when the person asks to have the page among their apps. Saving the same file again brings the \
                          app up to date and keeps its data.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The .html file, in your folder or relative to it." },
                    "name": { "type": "string", "description": "The app's name, in the person's language." },
                    "icon": { "type": "string", "description": ICON_ABOUT }
                },
                "required": ["path", "name"]
            }),
        },
        Tool {
            name: "app_icon",
            description: "Give one of the person's apps its icon on their Apps page, by the app's name or file: one of yours, \
                          or one another of their bots made that they keep among their apps. SVG markup you draw. Use it \
                          when the person asks for an icon, or for a new one. Draw it whole as a square tile: \
                          a square viewBox (viewBox=\"0 0 64 64\"), your own rounded background filling it, and a simple, \
                          bold symbol of what the app does on it, readable at 76 points. No scripts, no images or fonts \
                          from addresses, no text longer than a letter or two.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "app": { "type": "string", "description": "The app's name or file." },
                    "icon": { "type": "string", "description": "The SVG markup." }
                },
                "required": ["app", "icon"]
            }),
        },
        Tool {
            name: "apps_list",
            description: "The pages you made for the person: each one's name, file, whether it is among their apps, and how \
                          many values it keeps. Then, under by_other_bots, the apps the person keeps that their other \
                          bots made, with the bot's name and whether it has an icon: these are the person's apps too, \
                          and you can give them icons with app_icon.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        Tool {
            name: "app_data",
            description: "Read what one of your pages keeps for the person (its localStorage), by the app's name or file. \
                          With key, only that value.",
            input_schema: json!({
                "type": "object",
                "properties": { "app": { "type": "string" }, "key": { "type": "string" } },
                "required": ["app"]
            }),
        },
    ]
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "show_page" | "page_guide" | "page_preview" | "app_save" | "app_icon" | "apps_list" | "app_data")
}

/// `page_preview`: the page as it would open for the person, pictured, with what went wrong on the way told in words.
/// The file is looked at as a draft: the person's app and what it keeps stay as they are.
pub async fn preview(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<(String, Vec<u8>)> {
    let path = args["path"].as_str().map(str::trim).filter(|v| !v.is_empty()).context("path is needed: the page's .html file")?;
    let press: Vec<String> = args["press"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    if press.len() > preview::PRESSES_MAX {
        bail!("Press at most {} things in one look.", preview::PRESSES_MAX);
    }
    let ask = preview::Ask {
        window: preview::Window::of(args["window"].as_str())?,
        dark: args["dark"].as_bool().unwrap_or(false),
        // Errors are told at the page's own lines, without those of the helper put in its head.
        offset: helper(&Map::new()).matches('\n').count() as u64,
        press,
    };
    let (rel, page) = page_file(app, caller, path).await?;
    // The draft starts from what the kept app of this file keeps, as the person's next opening would.
    let id: Option<String> =
        sqlx::query_scalar("SELECT id FROM apps WHERE owner = ? AND bot = ? AND path = ?").bind(&caller.person).bind(&caller.bot).bind(&rel).fetch_optional(&app.hub.read).await?;
    let kept: Vec<(String, String)> = match &id {
        Some(id) => sqlx::query_as("SELECT key, value FROM app_state WHERE app = ?").bind(id).fetch_all(&app.hub.read).await?,
        None => vec![],
    };
    let draft = preview::Draft { owner: caller.person.clone(), bot: caller.bot.clone(), page, kept: kept.into_iter().map(|(k, v)| (k, Value::String(v))).collect() };
    // The server is reached where its own tools reach it (`App::mcp_url`).
    let port = *app.port.get().context("The server is not listening yet.")?;
    let look = preview::look(app, port, draft, &ask).await?;
    Ok((format!("Looked at {rel} as it would open for the person; they see nothing of it.\n{}", look.told()), look.png))
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let text = |key: &str| args[key].as_str().map(str::trim).filter(|v| !v.is_empty());
    match name {
        // Answered with its picture through `tools::call_content`; an engine that takes words alone gets the words.
        "page_preview" => Ok(preview(app, caller, args).await?.0),
        "page_guide" => Ok(GUIDE.to_owned()),
        "show_page" => {
            let path = text("path").context("path is needed: the page's .html file")?;
            let title = clean_name(text("title"))?;
            let icon = text("icon").map(checked_icon).transpose()?;
            let (rel, page) = page_file(app, caller, path).await?;
            // A card needs a turn; checked first so a refused call leaves no page behind.
            if !app.hub.running(&caller.chat).await {
                bail!("A page is shown while you answer the person in this chat.");
            }
            let kept = keep(app, caller, &rel, &page, title.clone(), icon, false).await?;
            app.hub.add_card(&caller.chat, CardSpec::Page { title: title.unwrap_or_else(|| kept.name.clone()), app: kept.id.clone(), link: kept.link.clone() }).await?;
            let saved = if kept.saved_at.is_some() { " It is among the person's apps, which now show this version." } else { "" };
            let elsewhere = match (crate::telegram::linked(app, &caller.chat).await, crate::chatapp_out::linked(app, &caller.chat).await) {
                (true, _) => Some("Telegram"),
                (false, other) => other,
            };
            let elsewhere = elsewhere.map_or_else(String::new, |channel| {
                let at = crate::access::public_url(app).map_or_else(|| " in the OpenRustBot app".to_owned(), |base| format!(" at {base}{}", kept.link));
                format!(" This chat is linked to {channel}, where the card does not show: if the person writes from there, say in your reply that the page opens{at}.")
            });
            Ok(format!("Showed {rel} in the chat as {}. The person opens it from the card and can keep it among their apps.{saved}{elsewhere}", kept.name))
        }
        "app_save" => {
            let path = text("path").context("path is needed: the page's .html file")?;
            let name = clean_name(text("name"))?.context("name is needed")?;
            let icon = text("icon").map(checked_icon).transpose()?;
            let (rel, page) = page_file(app, caller, path).await?;
            let kept = keep(app, caller, &rel, &page, Some(name), icon, true).await?;
            Ok(format!("Kept {rel} among the person's apps as {}. They open it from their Apps page.", kept.name))
        }
        "app_icon" => {
            let icon = checked_icon(text("icon").context("icon is needed: the SVG markup")?)?;
            let a = icon_app(app, caller, text("app").context("app is needed")?).await?;
            sqlx::query("UPDATE apps SET icon = ?, updated_at = ? WHERE id = ?").bind(&icon).bind(now_ms()).bind(&a.id).execute(&mut *app.hub.writer().await).await?;
            Ok(format!("{} has the new icon; the person sees it on their Apps page.", a.name))
        }
        "apps_list" => {
            let rows = sqlx::query(&format!("SELECT {COLS}, a.path FROM apps a WHERE a.owner = ? AND a.bot = ? ORDER BY a.updated_at DESC"))
                .bind(&caller.person)
                .bind(&caller.bot)
                .fetch_all(&app.hub.read)
                .await?;
            // The person's own apps that their other bots made: named, so this bot can tell the person of them and
            // give them icons, though their pages and data stay with the bot that made them.
            let others: Vec<(String, String, bool)> = sqlx::query_as(
                "SELECT a.name, COALESCE(b.name, ''), a.icon IS NOT NULL FROM apps a LEFT JOIN bots b ON b.id = a.bot
                 WHERE a.owner = ? AND a.bot != ? AND a.saved_at IS NOT NULL ORDER BY a.updated_at DESC",
            )
            .bind(&caller.person)
            .bind(&caller.bot)
            .fetch_all(&app.hub.read)
            .await?;
            if rows.is_empty() && others.is_empty() {
                return Ok("The person has no apps yet, and you have made no page for them.".into());
            }
            let list: Vec<Value> = rows
                .iter()
                .map(|r| {
                    let a = page_app(r);
                    json!({ "name": a.name, "file": r.get::<String, _>(PATH_COL), "saved": a.saved_at.is_some(), "values": a.kept, "icon": a.icon.is_some() })
                })
                .collect();
            let mut out = json!({ "apps": list });
            if !others.is_empty() && let Some(fields) = out.as_object_mut() {
                fields.insert("by_other_bots".into(), others.into_iter().map(|(name, bot, icon)| json!({ "name": name, "bot": bot, "icon": icon })).collect::<Value>());
                // Said in the answer itself: a bot that only read the tool's name, or concluded earlier in the chat
                // that only an app's maker draws its icon, otherwise asks that bot, which may be archived.
                fields.insert("note".into(), json!("These are the person's apps too. Give any of them an icon yourself with app_icon, by its name; you need not ask the bot that made it, even when that bot is archived."));
            }
            Ok(out.to_string())
        }
        "app_data" => {
            let (a, _) = own_app(app, caller, text("app").context("app is needed")?).await?;
            let rows: Vec<(String, String)> = match text("key") {
                Some(key) => sqlx::query_as("SELECT key, value FROM app_state WHERE app = ? AND key = ?").bind(&a.id).bind(key).fetch_all(&app.hub.read).await?,
                None => sqlx::query_as("SELECT key, value FROM app_state WHERE app = ? ORDER BY key").bind(&a.id).fetch_all(&app.hub.read).await?,
            };
            if rows.is_empty() {
                return Ok(format!("{} keeps nothing{} yet.", a.name, text("key").map(|k| format!(" under {k}")).unwrap_or_default()));
            }
            let map: Map<String, Value> = rows.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            let mut out = json!({ "app": a.name, "values": map }).to_string();
            if out.len() > DATA_OUT_MAX {
                let mut end = DATA_OUT_MAX;
                while !out.is_char_boundary(end) {
                    end -= 1;
                }
                out.truncate(end);
                out.push_str("… (cut; ask for one key)");
            }
            Ok(out)
        }
        other => bail!("unknown tool {other}"),
    }
}

// ---- The person's apps ---------------------------------------------------------------------------------------------

/// The person's saved apps, the newest change first.
pub async fn list(app: &App, owner: &str) -> anyhow::Result<PageApps> {
    let rows = sqlx::query(&format!("SELECT {COLS} FROM apps a WHERE a.owner = ? AND a.saved_at IS NOT NULL ORDER BY a.updated_at DESC"))
        .bind(owner)
        .fetch_all(&app.hub.read)
        .await?;
    Ok(PageApps { apps: rows.iter().map(page_app).collect() })
}

/// Puts a page among the person's apps; `None` when they have no such page.
pub async fn save(app: &App, owner: &str, id: &str) -> anyhow::Result<Option<PageApp>> {
    let mut w = app.hub.writer().await;
    let now = now_ms();
    let done = sqlx::query("UPDATE apps SET saved_at = COALESCE(saved_at, ?) WHERE id = ? AND owner = ?").bind(now).bind(id).bind(owner).execute(&mut *w).await?;
    if done.rows_affected() == 0 {
        return Ok(None);
    }
    let row = sqlx::query(&format!("SELECT {COLS} FROM apps a WHERE a.id = ?")).bind(id).fetch_one(&mut *w).await?;
    Ok(Some(page_app(&row)))
}

/// Deletes a page of the person's with what it keeps; its card in the chat then opens nothing.
pub async fn delete(app: &App, owner: &str, id: &str) -> anyhow::Result<bool> {
    let done = sqlx::query("DELETE FROM apps WHERE id = ? AND owner = ?").bind(id).bind(owner).execute(&mut *app.hub.writer().await).await?;
    Ok(done.rows_affected() > 0)
}

// ---- The page, served ----------------------------------------------------------------------------------------------

/// What the page may do: run its scripts in an origin of its own (no cookies, no storage of this server's), load
/// libraries from the hosts above, and send its data back here only.
fn policy(headers: &HeaderMap) -> String {
    // Only a plain host name and port go into the policy: anything else could add directives of its own.
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'[' | b']' | b'-')));
    let connect = host.map_or_else(|| "connect-src 'self'".to_owned(), |host| format!("connect-src 'self' http://{host} https://{host}"));
    [
        "sandbox allow-scripts allow-forms allow-modals allow-popups allow-downloads".to_owned(),
        "default-src 'none'".to_owned(),
        format!("script-src 'unsafe-inline' 'unsafe-eval' {LIBRARIES}"),
        format!("style-src 'unsafe-inline' {LIBRARIES} {FONT_STYLES}"),
        format!("font-src data: {LIBRARIES} {FONT_FILES}"),
        "img-src data: blob:".to_owned(),
        "media-src data: blob:".to_owned(),
        connect,
        "worker-src blob:".to_owned(),
        "form-action 'none'".to_owned(),
        "base-uri 'none'".to_owned(),
        "frame-ancestors 'none'".to_owned(),
    ]
    .join("; ")
}

/// The script put first in the page: `localStorage` (which a sandboxed page cannot have) kept on the server instead,
/// starting from what the page kept before. Each change is sent at once, in order. It also gives the page its bot's
/// tables (see `page_tables`).
fn helper(kept: &Map<String, Value>) -> String {
    // `<` written as an escape, so a kept value cannot close the script.
    let data = Value::Object(kept.clone()).to_string().replace('<', "\\u003c");
    format!(
        r#"<script>(()=>{{const d={data};const u=location.pathname.replace(/\/+$/,'')+'/state';let q=Promise.resolve();
const send=(b)=>{{const body=JSON.stringify(b);q=q.then(()=>fetch(u,{{method:'POST',headers:{{'content-type':'text/plain'}},body,keepalive:body.length<60000}})).then((r)=>{{if(!r.ok)r.text().then((t)=>console.warn('openrustbot: not saved:',t))}}).catch((e)=>console.warn('openrustbot: not saved:',e));return q}};
const has=(k)=>Object.prototype.hasOwnProperty.call(d,k);
const store={{getItem:(k)=>has(String(k))?d[String(k)]:null,setItem:(k,v)=>{{k=String(k);v=String(v);if(d[k]===v)return;d[k]=v;send({{set:k,value:v}})}},removeItem:(k)=>{{k=String(k);if(!has(k))return;delete d[k];send({{remove:k}})}},clear:()=>{{for(const k of Object.keys(d))delete d[k];send({{clear:true}})}},key:(i)=>{{const k=Object.keys(d)[i];return k===undefined?null:k}},get length(){{return Object.keys(d).length}}}};
const s={{}};const session={{getItem:(k)=>Object.prototype.hasOwnProperty.call(s,String(k))?s[String(k)]:null,setItem:(k,v)=>{{s[String(k)]=String(v)}},removeItem:(k)=>{{delete s[String(k)]}},clear:()=>{{for(const k of Object.keys(s))delete s[k]}},key:(i)=>{{const k=Object.keys(s)[i];return k===undefined?null:k}},get length(){{return Object.keys(s).length}}}};
try{{Object.defineProperty(window,'localStorage',{{value:store,configurable:true}})}}catch(e){{}}
try{{Object.defineProperty(window,'sessionStorage',{{value:session,configurable:true}})}}catch(e){{}}
{tables}
{kit}
window.openrustbot={{storage:store,saved:()=>q,...T,ui:UI}};
{leafbot}}})()</script>{style}"#,
        tables = crate::page_tables::HELPER,
        kit = kit::SCRIPT,
        style = kit::STYLE,
        leafbot = LEAFBOT_HELPER
    )
}

/// Script put in the helper after `store`, `q` and `T`: `window.leafbot`, the calls a page written for the earlier Leaf
/// Bot makes, answered from what this page keeps and its bot's tables. Without it such a page waits for the object to
/// appear before it starts, and gives up only seconds later. A kept value is text, as the import writes it: a text
/// value as it is, anything else as JSON, read back as JSON when it is.
const LEAFBOT_HELPER: &str = r#"const lbNo=(w)=>()=>Promise.reject(new Error(w+' is not available on this server.'));const lbList=(v)=>Array.isArray(v)?v:[v];
const lbParse=(t)=>{try{return JSON.parse(t)}catch(e){return t}};
window.leafbot={theme:matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light',
state:{get:async(k)=>{const v=store.getItem(k);return v===null?null:lbParse(v)},set:(k,v)=>{if(v===undefined||v===null)store.removeItem(k);else store.setItem(k,typeof v==='string'?v:JSON.stringify(v));return q.then(()=>null)},remove:(k)=>{store.removeItem(k);return q.then(()=>null)},keys:async()=>Object.keys(d).sort()},
data:{tables:()=>T.tables(),rows:(t)=>T.rows(t),row:(t,id)=>T.rows(t).then((r)=>r.find((x)=>x.id===String(id))||null),add:(t,rows)=>Promise.all(lbList(rows).map((v)=>T.addRow(t,v).then((id)=>({id,values:v})))),update:(t,id,v)=>T.updateRow(t,id,v).then(()=>({id:String(id),values:v})),remove:(t,ids)=>Promise.all(lbList(ids).map((id)=>T.deleteRow(t,id))).then((r)=>({removed:r.length})),define:lbNo('Making a table'),query:lbNo('data.query')},
connectors:{list:async()=>[],call:lbNo('Calling a connected app')},bot:{tell:(t)=>T.tell(t)}};"#;

/// The page with the helper first: right after `<head>`, else after `<html>`, else after the doctype, else at the very
/// start.
fn with_helper(page: &str, helper: &str) -> String {
    let lower = blanked(page);
    let after = |tag: &str| {
        let mut from = 0;
        while let Some(at) = lower[from..].find(tag).map(|i| i + from) {
            let next = lower.as_bytes().get(at + tag.len()).copied();
            if matches!(next, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')) {
                return lower[at..].find('>').map(|i| at + i + 1);
            }
            from = at + tag.len();
        }
        None
    };
    // A page without either still starts with its doctype, if it has one: anything before it opens the page in quirks
    // mode.
    match after("<head").or_else(|| after("<html")).or_else(|| after("<!doctype")) {
        Some(at) => format!("{}{helper}{}", &page[..at], &page[at..]),
        None => format!("{helper}{page}"),
    }
}

/// The page in lower case with its comments blanked, at the same length, so a tag written in one is not taken for the
/// page's.
fn blanked(page: &str) -> String {
    let mut lower = page.to_ascii_lowercase().into_bytes();
    let mut from = 0;
    while let Some(start) = lower.get(from..).and_then(|rest| find(rest, b"<!--")).map(|i| i + from) {
        let end = lower.get(start + 4..).and_then(|rest| find(rest, b"-->")).map_or(lower.len(), |i| start + 4 + i + 3);
        if let Some(comment) = lower.get_mut(start..end) {
            comment.fill(b' ');
        }
        from = end;
    }
    String::from_utf8(lower).unwrap_or_default()
}

fn find(text: &[u8], what: &[u8]) -> Option<usize> {
    text.windows(what.len()).position(|w| w == what)
}

/// The person and the bot a page's token stands for, while the person is still a member of this server; the bot is
/// `None` once it was deleted, and the page then reaches no table.
pub(crate) async fn page_owner(app: &App, token: &str) -> anyhow::Result<Option<(String, Option<String>)>> {
    if let Some(d) = preview::draft(token) {
        return Ok(Some((d.owner, Some(d.bot))));
    }
    Ok(sqlx::query_as(&format!("SELECT a.owner, a.bot FROM apps a WHERE a.token = ? AND {OWNER_IN}")).bind(token).fetch_optional(&app.hub.read).await?)
}

pub(crate) fn plain(status: StatusCode, words: &str) -> Response {
    let mut r = (status, words.to_owned()).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    r
}

/// `GET /p/{token}`: the page, with what it kept.
pub async fn serve_page(State(app): State<Arc<App>>, headers: HeaderMap, UrlPath(token): UrlPath<String>) -> Response {
    if !crate::api::host_allowed(&app, &headers) {
        return plain(StatusCode::FORBIDDEN, "Unknown host.");
    }
    let (page, kept, first) = match preview::draft(&token) {
        // A page a bot is looking at before showing it (`page_preview`), without the ask box.
        Some(d) => (d.page, d.kept, Default::default()),
        None => {
            let found: Option<(String, String, i64, Option<String>, String)> = match sqlx::query_as(&format!("SELECT a.id, a.page, a.updated_at, a.bot, a.name FROM apps a WHERE a.token = ? AND {OWNER_IN}")).bind(&token).fetch_optional(&app.hub.read).await {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("cannot read a page: {e}");
                    return plain(StatusCode::INTERNAL_SERVER_ERROR, "The page cannot be read now.");
                }
            };
            let Some((id, page, updated, bot, name)) = found else { return plain(StatusCode::NOT_FOUND, "This page is not here any more.") };
            // Not opened without what it keeps: a page that found nothing would write its first values over the kept ones.
            let kept: Vec<(String, String)> = match sqlx::query_as("SELECT key, value FROM app_state WHERE app = ?").bind(&id).fetch_all(&app.hub.read).await {
                Ok(kept) => kept,
                Err(e) => {
                    tracing::error!("cannot read what a page keeps: {e}");
                    return plain(StatusCode::INTERNAL_SERVER_ERROR, "The page cannot be read now.");
                }
            };
            // The box asks the page's bot; a page whose bot was deleted has none to ask.
            let bot = match bot {
                Some(bot) => app.hub.bot(&bot).await.ok().flatten().map(|(_, b)| b.name),
                None => None,
            };
            let ask = bot.map(|name| ask::script(&name, updated)).unwrap_or_default();
            let tags = link_tags::of(&page, &name);
            (page, kept.into_iter().map(|(k, v)| (k, Value::String(v))).collect::<Map<String, Value>>(), (tags, ask))
        }
    };
    let (tags, ask) = first;
    let body = with_helper(&page, &format!("{tags}{}{ask}", helper(&kept)));
    let mut r = body.into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    if let Ok(v) = HeaderValue::from_str(&policy(&headers)) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // The token is in the address: no library host learns it from a referrer.
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    r
}

/// One change to what a page keeps.
#[derive(Debug, PartialEq)]
enum Change {
    Set(String, String),
    Remove(String),
    Clear,
}

fn change_of(body: &str) -> Result<Change, &'static str> {
    let v: Value = serde_json::from_str(body).map_err(|_| "not JSON")?;
    let key = |k: &str| -> Result<String, &'static str> {
        let key = v.get(k).and_then(Value::as_str).ok_or("key is text")?;
        if key.is_empty() || key.chars().count() > KEY_MAX {
            return Err("a key is 1 to 200 characters");
        }
        Ok(key.to_owned())
    };
    if v.get("set").is_some() {
        let value = v.get("value").and_then(Value::as_str).ok_or("value is text")?;
        if value.len() > VALUE_MAX {
            return Err("a value is at most 1 MB");
        }
        return Ok(Change::Set(key("set")?, value.to_owned()));
    }
    if v.get("remove").is_some() {
        return Ok(Change::Remove(key("remove")?));
    }
    if v.get("clear") == Some(&json!(true)) {
        return Ok(Change::Clear);
    }
    Err("set, remove or clear")
}

/// `POST /p/{token}/state`: one change to what the page keeps. Sent by the page itself, from its own origin, as
/// plain text so the browser asks nothing first.
pub async fn page_state(State(app): State<Arc<App>>, headers: HeaderMap, UrlPath(token): UrlPath<String>, body: String) -> Response {
    if !crate::api::host_allowed(&app, &headers) {
        return plain(StatusCode::FORBIDDEN, "Unknown host.");
    }
    let change = match change_of(&body) {
        Ok(c) => c,
        Err(why) => return plain(StatusCode::BAD_REQUEST, why),
    };
    // What a draft keeps lasts its look only, in the page.
    if preview::draft(&token).is_some() {
        return plain(StatusCode::NO_CONTENT, "");
    }
    match apply(&app, &token, change).await {
        Ok(Ok(())) => plain(StatusCode::NO_CONTENT, ""),
        Ok(Err(why)) => plain(StatusCode::BAD_REQUEST, why),
        Err(e) => {
            tracing::error!("cannot keep a page's value: {e:#}");
            plain(StatusCode::INTERNAL_SERVER_ERROR, "Not kept now.")
        }
    }
}

async fn apply(app: &App, token: &str, change: Change) -> anyhow::Result<Result<(), &'static str>> {
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    let Some(id) = sqlx::query_scalar::<_, String>(&format!("SELECT a.id FROM apps a WHERE a.token = ? AND {OWNER_IN}")).bind(token).fetch_optional(&mut *tx).await? else {
        return Ok(Err("this page is not here any more"));
    };
    let now = now_ms();
    match change {
        Change::Set(key, value) => {
            let (keys, size): (i64, i64) = sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(length(CAST(key AS BLOB)) + length(CAST(value AS BLOB))), 0) FROM app_state WHERE app = ? AND key <> ?")
                .bind(&id)
                .bind(&key)
                .fetch_one(&mut *tx)
                .await?;
            if keys >= KEYS_MAX {
                return Ok(Err("the page keeps 1000 values already"));
            }
            if size + (key.len() + value.len()) as i64 > KEPT_MAX {
                return Ok(Err("the page keeps 10 MB already"));
            }
            sqlx::query("INSERT INTO app_state (app, key, value, updated_at) VALUES (?, ?, ?, ?) ON CONFLICT (app, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at")
                .bind(&id)
                .bind(&key)
                .bind(&value)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        Change::Remove(key) => {
            sqlx::query("DELETE FROM app_state WHERE app = ? AND key = ?").bind(&id).bind(&key).execute(&mut *tx).await?;
        }
        Change::Clear => {
            sqlx::query("DELETE FROM app_state WHERE app = ?").bind(&id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(Ok(()))
}

// ---- The person's routes -------------------------------------------------------------------------------------------

type Me = axum::Extension<protocol::Person>;

/// `GET /api/apps`: the pages the person keeps among their apps.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(me): Me) -> Result<Json<PageApps>, Failure> {
    Ok(Json(list(&app, &me.id).await?))
}

/// `POST /api/apps/{id}/save`: a page shown in a chat joins the person's apps.
pub async fn save_route(State(app): State<Arc<App>>, axum::Extension(me): Me, UrlPath(id): UrlPath<String>) -> Result<Json<PageApp>, Failure> {
    save(&app, &me.id, &id).await?.map(Json).ok_or_else(no_such_app)
}

/// `DELETE /api/apps/{id}`: the page goes, with what it keeps.
pub async fn delete_route(State(app): State<Arc<App>>, axum::Extension(me): Me, UrlPath(id): UrlPath<String>) -> Result<StatusCode, Failure> {
    if delete(&app, &me.id, &id).await? { Ok(StatusCode::NO_CONTENT) } else { Err(no_such_app()) }
}

fn no_such_app() -> Failure {
    Failure(StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, i18n::Key::NoSuchApp.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_goes_first_in_the_head() {
        let out = with_helper("<!doctype html><html lang=tr><head><title>x</title><script>a()</script></head></html>", "<H>");
        assert_eq!(out, "<!doctype html><html lang=tr><head><H><title>x</title><script>a()</script></head></html>");
        // `<header>` is not the head.
        assert_eq!(with_helper("<HTML><header>x</header>", "<H>"), "<HTML><H><header>x</header>");
        assert_eq!(with_helper("<p>bare</p>", "<H>"), "<H><p>bare</p>");
        assert_eq!(with_helper("<head\n data-x>y", "<H>"), "<head\n data-x><H>y");
        // Without either, after the doctype: before it the page would open in quirks mode.
        assert_eq!(with_helper("<!DOCTYPE html><title>x</title><p>y</p>", "<H>"), "<!DOCTYPE html><H><title>x</title><p>y</p>");
    }

    #[cfg(unix)]
    #[test]
    fn a_page_is_read_only_while_it_is_the_file_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("bot");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("page.html"), "<p>mine</p>").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "not the bot's").unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        assert_eq!(read_inside(&root, &root.join("page.html")).unwrap(), "<p>mine</p>");
        // The file was looked at inside the folder, then a link to one outside it took its place.
        std::fs::remove_file(root.join("page.html")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), root.join("page.html")).unwrap();
        let why = read_inside(&root, &root.join("page.html")).unwrap_err().to_string();
        assert!(why.contains("changed in your folder"), "{why}");
    }

    #[test]
    fn a_kept_value_cannot_close_the_script() {
        let mut kept = Map::new();
        kept.insert("note".into(), Value::String("</script><script>alert(1)</script>".into()));
        let h = helper(&kept);
        assert_eq!(h.matches("</script>").count(), 1, "{h}");
        assert!(h.contains("\\u003c/script>"));
    }

    #[test]
    fn a_page_for_the_earlier_leaf_bot_finds_its_calls_at_once() {
        // Such a page waits for `window.leafbot.state` before it starts: the helper sets it, with the rest.
        let h = helper(&Map::new());
        let at = |what: &str| h.find(what).unwrap_or_else(|| panic!("no {what} in {h}"));
        assert!(at("window.leafbot={") > at("window.openrustbot={"));
        // The kit is set before the page's object, which hands it on.
        assert!(at("const UI=") < at("window.openrustbot={") && at("ui:UI}") > at("window.openrustbot={"));
        for call in ["state:{get:", "set:(k,v)", "data:{tables:", "bot:{tell:"] {
            at(call);
        }
        assert!(h.contains("})()</script><style>") && h.ends_with("</style>"), "{h}");
    }

    #[test]
    fn changes_are_read_and_checked() {
        assert_eq!(change_of(r#"{"set":"a","value":"1"}"#), Ok(Change::Set("a".into(), "1".into())));
        assert_eq!(change_of(r#"{"remove":"a"}"#), Ok(Change::Remove("a".into())));
        assert_eq!(change_of(r#"{"clear":true}"#), Ok(Change::Clear));
        assert!(change_of(r#"{"set":"a","value":1}"#).is_err());
        assert!(change_of(r#"{"set":"","value":"1"}"#).is_err());
        assert!(change_of(r#"{"clear":false}"#).is_err());
        assert!(change_of("nope").is_err());
    }

    #[test]
    fn a_page_is_named_by_its_file_or_its_folder() {
        assert_eq!(name_of_file("harcama.html"), "harcama");
        assert_eq!(name_of_file("apps/teklif/index.html"), "teklif");
        assert_eq!(name_of_file("index.html"), "index");
    }

    #[test]
    fn the_page_runs_sandboxed_and_reaches_only_this_server() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:7777"));
        let p = policy(&h);
        assert!(p.starts_with("sandbox allow-scripts "), "{p}");
        assert!(!p.contains("allow-same-origin"));
        assert!(p.contains("connect-src 'self' http://127.0.0.1:7777 https://127.0.0.1:7777;"), "{p}");
        // A host that carries more than a name and a port adds nothing to the policy.
        h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:1; script-src *"));
        let p = policy(&h);
        assert!(p.contains("connect-src 'self'; ") && !p.contains("script-src *"), "{p}");
    }

    #[test]
    fn a_head_in_a_comment_is_not_the_page_head() {
        let page = "<!doctype html><!-- template: <head> göes here --><html><head><title>x</title>";
        assert_eq!(with_helper(page, "<H>"), "<!doctype html><!-- template: <head> göes here --><html><head><H><title>x</title>");
        // A comment left open hides the rest.
        assert_eq!(with_helper("<!-- <head>", "<H>"), "<H><!-- <head>");
    }

    #[test]
    fn names_match_whatever_case_their_turkish_letters_are_in() {
        assert_eq!(folded("Şirket Giderleri"), folded("şirket giderleri"));
        assert_eq!(folded("İLAÇ TAKİBİ"), folded("ilaç takibi"));
        assert_eq!(folded("IŞIK"), folded("ışık"));
    }
}
