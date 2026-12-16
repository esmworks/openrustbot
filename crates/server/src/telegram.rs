//! Telegram: a bot's owner gives it the token of a Telegram bot (made with BotFather) and pairs their own Telegram
//! account by opening a single-use link; from then on what that account writes to the Telegram bot in a private chat,
//! or says to it in a group (naming it, answering it), becomes the owner's message in one chat of the bot, and the
//! bot's finished answers go back where it last wrote (in a group, to its forum topic and as a reply).
//!
//! The server asks Telegram for updates (long polling) rather than taking a webhook: a server at home has no public
//! address for Telegram to call. One task polls per connected bot; one more follows the hub's events and sends the
//! answers, the "typing" sign while a turn runs, and a note when the bot waits on a card.
//!
//! A message from Telegram takes the same path as one from the app (`api::deliver`): the same checks, and its
//! Telegram ids as the nonce, so an update read twice starts no second turn. The chat is the link's own; answers
//! written there from the app go to Telegram too, so both show the same conversation. An answer is sent once: the
//! link keeps the time of the last one sent, which also carries over a restart.
//!
//! Files sent there reach the bot as files, and the bot's files go back (`telegram/files.rs`).
//!
//! The token is part of every request's address, so no request error is logged or kept with its address.

mod files;
mod places;

use crate::App;
use crate::api::{Failure, bad};
use anyhow::Context;
use base64::Engine;
use i18n::{Key, Locale, Text};
use protocol::{Author, CardSpec, CardState, ChatMessage, MessageStatus, Part, Person, ServerMsg, TelegramLink};
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::task::AbortHandle;

/// Telegram's Bot API; `OPENRUSTBOT_TELEGRAM_API` names another (a local Bot API server).
pub const API: &str = "https://api.telegram.org";
/// How long a pairing link stays valid.
const PAIR_FOR_MS: i64 = 15 * 60 * 1000;
/// How long Telegram holds a `getUpdates` request open while nothing comes.
const POLL_SECS: u64 = 50;
/// Telegram takes 4096 UTF-16 units a message; this many characters leaves room.
const CHUNK: usize = 3500;
/// The "typing" sign lasts five seconds; it is sent again before it fades, for as long as a turn could run.
const TYPING_EVERY: Duration = Duration::from_millis(4500);
const TYPING_FOR: Duration = Duration::from_secs(15 * 60);
/// How often answers Telegram did not take are tried again.
const RETRY_EVERY: Duration = Duration::from_secs(60);

/// The polling tasks and the "typing" signs running now.
#[derive(Default)]
pub struct Telegram {
    api: RwLock<Option<String>>,
    pollers: Mutex<HashMap<String, AbortHandle>>,
    typing: Mutex<HashMap<String, AbortHandle>>,
}

impl Telegram {
    /// Another Bot API address, for tests.
    pub fn set_api(&self, base: &str) {
        *self.api.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(base.trim_end_matches('/').to_owned());
    }

    fn base(&self) -> String {
        if let Some(base) = self.api.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
            return base;
        }
        std::env::var("OPENRUSTBOT_TELEGRAM_API").map(|b| b.trim_end_matches('/').to_owned()).unwrap_or_else(|_| API.to_owned())
    }

    fn stop_typing(&self, chat: &str) {
        if let Some(task) = self.typing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat) {
            task.abort();
        }
    }
}

/// What Telegram answered: the call's result, or why not.
async fn answer(response: reqwest::Response) -> Result<Value, CallError> {
    let status = response.status().as_u16();
    let v: Value = response.json().await.map_err(|e| CallError::Other(e.without_url().to_string()))?;
    if v.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(v.get("result").cloned().unwrap_or_default());
    }
    let why = v.get("description").and_then(Value::as_str).unwrap_or("Telegram gave no reason").to_owned();
    Err(match v.get("error_code").and_then(Value::as_u64).unwrap_or(status as u64) {
        401 | 404 => CallError::Gone(why),
        409 => CallError::Conflict(why),
        429 => CallError::Wait(v.pointer("/parameters/retry_after").and_then(Value::as_u64).unwrap_or(5).clamp(1, 60)),
        _ => CallError::Other(why),
    })
}

/// One Telegram bot, by its token, writing in a group's forum topic and as a reply to a message there when placed.
#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    url: String,
    thread: Option<i64>,
    reply: Option<i64>,
}

#[derive(Debug)]
enum CallError {
    /// The token is wrong or revoked: no use asking again.
    Gone(String),
    /// Too many requests: try again after this many seconds.
    Wait(u64),
    /// Something else reads this bot's updates (a webhook, another server).
    Conflict(String),
    Other(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Gone(why) | CallError::Conflict(why) | CallError::Other(why) => f.write_str(why),
            CallError::Wait(s) => write!(f, "too many requests; retry after {s} s"),
        }
    }
}

impl Client {
    fn new(app: &App, token: &str) -> Client {
        Client { http: app.http.clone(), url: format!("{}/bot{token}", app.telegram.base()), thread: None, reply: None }
    }

    /// The client writing into a group's forum topic `thread`, each message a reply to message `reply`.
    fn placed(mut self, thread: Option<i64>, reply: Option<i64>) -> Client {
        (self.thread, self.reply) = (thread, reply);
        self
    }

    /// `body` with the client's topic and reply, for a call that writes into a chat.
    fn place(&self, method: &str, mut body: Value) -> Value {
        if let Some(fields) = body.as_object_mut().filter(|b| b.contains_key("chat_id")) {
            if let Some(thread) = self.thread {
                fields.insert("message_thread_id".into(), json!(thread));
            }
            if let Some(reply) = self.reply.filter(|_| method != "sendChatAction") {
                fields.insert("reply_parameters".into(), json!({ "message_id": reply, "allow_sending_without_reply": true }));
            }
        }
        body
    }

    async fn call(&self, method: &str, body: Value, timeout: Duration) -> Result<Value, CallError> {
        // `without_url`: the address holds the token.
        let response = self
            .http
            .post(format!("{}/{method}", self.url))
            .timeout(timeout)
            .json(&self.place(method, body))
            .send()
            .await
            .map_err(|e| CallError::Other(crate::outbound::why(e)))?;
        answer(response).await
    }

    /// A call with a file in it.
    async fn upload(&self, method: &str, mut form: reqwest::multipart::Form) -> Result<Value, CallError> {
        if let Some(thread) = self.thread {
            form = form.text("message_thread_id", thread.to_string());
        }
        if let Some(reply) = self.reply {
            form = form.text("reply_parameters", json!({ "message_id": reply, "allow_sending_without_reply": true }).to_string());
        }
        let response = self
            .http
            .post(format!("{}/{method}", self.url))
            .timeout(Duration::from_secs(120))
            .multipart(form)
            .send()
            .await
            .map_err(|e| CallError::Other(crate::outbound::why(e)))?;
        answer(response).await
    }

    /// Where a file Telegram named by its `file_path` is downloaded from; the address holds the token.
    fn file_url(&self, path: &str) -> String {
        match self.url.rfind("/bot") {
            Some(at) => format!("{}/file{}/{path}", &self.url[..at], &self.url[at..]),
            None => format!("{}/{path}", self.url),
        }
    }


    /// A call that waits out "too many requests" up to three times.
    async fn send(&self, method: &str, body: Value) -> Result<Value, CallError> {
        let mut tries = 0;
        loop {
            match self.call(method, body.clone(), Duration::from_secs(20)).await {
                Err(CallError::Wait(s)) if tries < 3 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_secs(s)).await;
                }
                other => return other,
            }
        }
    }

    /// A question with a button for each choice, one under another: each is the label shown and the data it sends.
    async fn ask(&self, chat: i64, text: &str, choices: Vec<(String, String)>) -> Result<(), CallError> {
        let keyboard: Vec<Value> = choices.into_iter().map(|(label, data)| json!([{ "text": label, "callback_data": data }])).collect();
        let markup = json!({ "inline_keyboard": keyboard });
        let piece: String = text.chars().take(CHUNK).collect();
        let shown = json!({ "chat_id": chat, "text": crate::telegram_html::html(&piece), "parse_mode": "HTML", "reply_markup": markup });
        match self.send("sendMessage", shown).await {
            Err(CallError::Other(why)) if why.contains("parse") => self.send("sendMessage", json!({ "chat_id": chat, "text": piece, "reply_markup": markup })).await.map(|_| ()),
            other => other.map(|_| ()),
        }
    }

    /// Words to a chat, in pieces Telegram takes.
    async fn say(&self, chat: i64, text: &str) -> Result<(), CallError> {
        self.say_from(chat, text, &mut 0).await
    }

    /// Sends `text` in pieces, past the first `sent` of them, which went before; `sent` counts each that goes.
    async fn say_from(&self, chat: i64, text: &str, sent: &mut usize) -> Result<(), CallError> {
        // Telegram counts a message's length in UTF-16 units, so an emoji weighs two.
        for piece in pieces_in(text, CHUNK, char::len_utf16).into_iter().skip(*sent) {
            // The bot writes Markdown, which Telegram shows as HTML; words it cannot read so go as they are.
            let shown = json!({ "chat_id": chat, "text": crate::telegram_html::html(&piece), "parse_mode": "HTML" });
            match self.send("sendMessage", shown).await {
                Err(CallError::Other(why)) if why.contains("parse") => {
                    tracing::debug!("Telegram could not read an answer's HTML ({why}); sending it as it is");
                    self.send("sendMessage", json!({ "chat_id": chat, "text": piece })).await?;
                }
                other => {
                    other?;
                }
            }
            *sent += 1;
        }
        Ok(())
    }
}

struct Link {
    bot: String,
    token: String,
    username: String,
    name: String,
    person: String,
    paired_user: Option<i64>,
    paired_name: Option<String>,
    language: Option<String>,
    pair_code: Option<String>,
    pair_until: Option<i64>,
    chat: Option<String>,
    tg_chat: Option<i64>,
    cursor: i64,
    delivered_at: i64,
    error: Option<String>,
}

impl Link {
    fn locale(&self) -> Locale {
        Locale::from_accept_language(self.language.as_deref().unwrap_or(""))
    }

    fn view(&self) -> TelegramLink {
        let open = self.pair_until.is_some_and(|until| until > crate::now_ms());
        let code = self.pair_code.as_deref().filter(|_| open);
        TelegramLink {
            username: self.username.clone(),
            name: self.name.clone(),
            pair_link: code.map(|c| format!("https://t.me/{}?start={c}", self.username)),
            pair_until: code.and(self.pair_until),
            paired: self.paired_user.map(|_| self.paired_name.clone().unwrap_or_default()),
            chat: self.chat.clone(),
            error: self.error.clone(),
        }
    }
}

fn bound(bot: &str) -> Vec<u8> {
    format!("telegram:{bot}").into_bytes()
}

/// A link, unless there is none or its person was removed from the server: a removed person's paired account is
/// not read, gets no answers, and its poller ends.
async fn load(app: &App, bot: &str) -> anyhow::Result<Option<Link>> {
    let row = sqlx::query(
        "SELECT bot, token, username, name, person, paired_user, paired_name, language, pair_code, pair_until, chat,
                tg_chat, cursor, delivered_at, error
         FROM telegram_links
         WHERE bot = ? AND person IN (SELECT id FROM people WHERE removed_at IS NULL)",
    )
    .bind(bot)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let sealed: Vec<u8> = r.get("token");
    let token = app.secrets.open(&sealed, &bound(bot)).context("the Telegram token cannot be opened with this server's secret key")?;
    Ok(Some(Link {
        bot: r.get("bot"),
        token,
        username: r.get("username"),
        name: r.get("name"),
        person: r.get("person"),
        paired_user: r.get("paired_user"),
        paired_name: r.get("paired_name"),
        language: r.get("language"),
        pair_code: r.get("pair_code"),
        pair_until: r.get("pair_until"),
        chat: r.get("chat"),
        tg_chat: r.get("tg_chat"),
        cursor: r.get("cursor"),
        delivered_at: r.get("delivered_at"),
        error: r.get("error"),
    }))
}

/// The token in what was pasted: `<digits>:<at least 30 of A-Z a-z 0-9 _ ->`.
pub fn find_token(given: &str) -> Option<String> {
    given
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | ',' | ';'))
        .find(|w| match w.split_once(':') {
            Some((id, key)) => {
                id.len() >= 5
                    && id.bytes().all(|b| b.is_ascii_digit())
                    && key.len() >= 30
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            }
            None => false,
        })
        .map(str::to_owned)
}

fn new_code() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 18]>())
}

/// Compares in the same time whatever matches, so a guess learns nothing from how long the answer takes.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The words of a group message the bot is spoken to in, without its name: one that names the bot (`@username`),
/// answers one of its messages, or is a command for it (`/new@username`); none for words not for it.
fn addressed(m: &Value, text: &str, username: &str) -> Option<String> {
    let handle = format!("@{username}");
    // ASCII case only, as usernames are: full lowercasing changes the length of some letters (`İ` grows a byte), and
    // the index found would no longer point at the name in the text as written.
    let at = text.to_ascii_lowercase().find(&handle.to_ascii_lowercase());
    let answers = m.pointer("/reply_to_message/from/username").and_then(Value::as_str).is_some_and(|u| u.eq_ignore_ascii_case(username));
    let command = text.starts_with('/') && text.split_whitespace().next().is_some_and(|c| c.to_lowercase().ends_with(&handle.to_lowercase()));
    if command {
        return Some(text.to_owned());
    }
    match at {
        // The name is cut out where it stands; `at` is a byte index of the lowercased text, which has the length
        // of the text, and is only used when the name is found as written.
        Some(at)
            if text.get(at..at + handle.len()).is_some_and(|h| h.eq_ignore_ascii_case(&handle))
                && !text[at + handle.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_') =>
        {
            // Only the line the name stood on closes up; the message's other lines keep their breaks.
            let (before, after) = (&text[..at], &text[at + handle.len()..]);
            let start = before.rfind('\n').map_or(0, |i| i + 1);
            let end = after.find('\n').map_or(after.len(), |i| i);
            let line = format!("{}{}", &before[start..], &after[..end]);
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            let rest = format!("{}{line}{}", &before[..start], &after[end..]);
            Some(rest.trim_matches('\n').trim().to_owned())
        }
        _ if answers => Some(text.to_owned()),
        _ => None,
    }
}

/// What follows `/name` (or `/name@thisbot`) when the text is that command.
fn command<'a>(text: &'a str, name: &str, username: &str) -> Option<&'a str> {
    let rest = text.strip_prefix('/')?.strip_prefix(name)?;
    let rest = match rest.strip_prefix('@') {
        Some(after) => after.strip_prefix(username)?,
        None => rest,
    };
    match rest.chars().next() {
        None => Some(""),
        Some(c) if c.is_whitespace() => Some(rest.trim()),
        _ => None,
    }
}

/// Text cut into pieces of at most `max` characters, at a line break where one is near.
pub(crate) fn pieces(text: &str, max: usize) -> Vec<String> {
    pieces_in(text, max, |_| 1)
}

/// Text cut into pieces of at most `max`, each character weighing `size`, at a line break where one is near. A
/// code block cut in two is closed at the end of one piece and opened again, with its own fence line, at the start
/// of the next, so neither half shows as plain text with stray backticks.
pub(crate) fn pieces_in(text: &str, max: usize, size: impl Fn(char) -> usize) -> Vec<String> {
    // Room for the closing fence and the fence line opened again.
    const ROOM: usize = 24;
    let budget = if text.contains("```") { max.saturating_sub(ROOM) } else { max }.max(1);
    let mut out = vec![];
    let mut rest = text.trim();
    let mut open: Option<String> = None;
    while !rest.is_empty() {
        let mut used = 0;
        let mut end = rest.len();
        for (i, c) in rest.char_indices() {
            used += size(c);
            if used > budget {
                end = i;
                break;
            }
        }
        if end == 0 {
            end = rest.chars().next().map_or(rest.len(), char::len_utf8);
        }
        let cut = if end == rest.len() {
            end
        } else {
            rest[..end].rfind('\n').filter(|&i| i > end / 2).unwrap_or(end)
        };
        let body = rest[..cut].trim_end();
        let mut fence = open.clone();
        for line in body.lines() {
            let line = line.trim_start();
            if line.starts_with("```") {
                fence = match fence {
                    Some(_) => None,
                    None => Some(line.chars().take(16).collect()),
                };
            }
        }
        let mut piece = open.as_ref().map(|f| format!("{f}\n")).unwrap_or_default();
        piece.push_str(body);
        if fence.is_some() {
            piece.push_str("\n```");
        }
        if !body.is_empty() {
            out.push(piece);
        }
        rest = &rest[cut..];
        // Inside a code block the next line keeps its indent.
        rest = if fence.is_some() { rest.strip_prefix('\n').unwrap_or(rest) } else { rest.trim_start() };
        open = fence;
    }
    out
}

pub async fn get(app: &App, bot: &str) -> Result<Option<TelegramLink>, Failure> {
    Ok(load(app, bot).await?.map(|l| l.view()))
}

/// Connects `bot` to the Telegram bot of the token in `given`, for `me`, with a new pairing link; it replaces
/// what the bot had. The same Telegram bot again keeps its pairing.
pub async fn connect(app: &Arc<App>, me: &Person, bot: &str, given: &str) -> Result<TelegramLink, Failure> {
    let token = find_token(given).ok_or_else(|| bad(Key::TelegramTokenInvalid))?;
    let client = Client::new(app, &token);
    let account = client
        .call("getMe", json!({}), Duration::from_secs(20))
        .await
        .map_err(|e| bad(Text::with(Key::TelegramTokenRefused, [("why", e.to_string())])))?;
    let id = account.get("id").and_then(Value::as_i64).ok_or_else(|| bad(Text::with(Key::TelegramTokenRefused, [("why", "no id".to_owned())])))?;
    let username = account.get("username").and_then(Value::as_str).unwrap_or_default().to_owned();
    let name = account.get("first_name").and_then(Value::as_str).unwrap_or(&username).to_owned();
    let taken: Option<String> = sqlx::query_scalar("SELECT bot FROM telegram_links WHERE account_id = ? AND bot <> ?")
        .bind(id)
        .bind(bot)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    if taken.is_some() {
        return Err(bad(Key::TelegramTokenTaken));
    }
    // Updates come by polling, which Telegram refuses while a webhook is set.
    if let Err(e) = client.send("deleteWebhook", json!({})).await {
        tracing::warn!(bot, "cannot remove the Telegram bot's webhook: {e}");
    }
    let commands = json!({ "commands": [
        { "command": "new", "description": "Start a new chat" },
        { "command": "stop", "description": "Stop the bot's work" },
    ] });
    if let Err(e) = client.send("setMyCommands", commands).await {
        tracing::warn!(bot, "cannot set the Telegram bot's commands: {e}");
    }
    let now = crate::now_ms();
    {
        let mut w = app.hub.writer().await;
        sqlx::query(
            "INSERT INTO telegram_links (bot, token, account_id, username, name, person, pair_code, pair_until,
                                         delivered_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
             ON CONFLICT(bot) DO UPDATE SET
                 token = excluded.token, username = excluded.username, name = excluded.name,
                 person = excluded.person, pair_code = excluded.pair_code, pair_until = excluded.pair_until,
                 error = NULL,
                 paired_user = CASE WHEN account_id = excluded.account_id THEN paired_user END,
                 paired_name = CASE WHEN account_id = excluded.account_id THEN paired_name END,
                 tg_chat = CASE WHEN account_id = excluded.account_id THEN tg_chat END,
                 chat = CASE WHEN account_id = excluded.account_id THEN chat END,
                 delivered_at = CASE WHEN account_id = excluded.account_id THEN delivered_at ELSE excluded.delivered_at END,
                 cursor = CASE WHEN account_id = excluded.account_id THEN cursor ELSE 0 END,
                 account_id = excluded.account_id",
        )
        .bind(bot)
        .bind(app.secrets.seal(&token, &bound(bot)))
        .bind(id)
        .bind(&username)
        .bind(&name)
        .bind(&me.id)
        .bind(new_code())
        .bind(now + PAIR_FOR_MS)
        .bind(now)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    }
    start(app, bot);
    Ok(load(app, bot).await?.context("the link just saved is gone")?.view())
}

/// A new pairing link; the account paired before stays until another opens it.
pub async fn pair(app: &Arc<App>, bot: &str) -> Result<TelegramLink, Failure> {
    let done = {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE telegram_links SET pair_code = ?, pair_until = ? WHERE bot = ?")
            .bind(new_code())
            .bind(crate::now_ms() + PAIR_FOR_MS)
            .bind(bot)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?
    };
    if done.rows_affected() == 0 {
        return Err(Failure(axum::http::StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::TelegramNotLinked.into()));
    }
    Ok(load(app, bot).await?.context("the link is gone")?.view())
}

pub async fn disconnect(app: &App, bot: &str) -> anyhow::Result<()> {
    if let Some(task) = app.telegram.pollers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(bot) {
        task.abort();
    }
    let chat: Option<Option<String>> = sqlx::query_scalar("SELECT chat FROM telegram_links WHERE bot = ?").bind(bot).fetch_optional(&app.hub.read).await?;
    if let Some(Some(chat)) = chat {
        app.telegram.stop_typing(&chat);
    }
    let mut w = app.hub.writer().await;
    sqlx::query("DELETE FROM telegram_links WHERE bot = ?").bind(bot).execute(&mut *w).await?;
    Ok(())
}

/// Starts polling for `bot`, in place of a poller it had.
fn start(app: &Arc<App>, bot: &str) {
    let task = tokio::spawn(poll(app.clone(), bot.to_owned()));
    if let Some(old) = app.telegram.pollers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(bot.to_owned(), task.abort_handle()) {
        old.abort();
    }
}

/// Starts polling for `bot` unless a poller runs for it already: one started by connecting the bot while the server
/// was starting must not be stopped in the middle of an update (a pairing done but not yet told, then read again
/// by the new poller as a code already used).
fn start_missing(app: &Arc<App>, bot: &str) {
    let running = app.telegram.pollers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(bot).is_some_and(|t| !t.is_finished());
    if !running {
        start(app, bot);
    }
}

async fn set(app: &App, bot: &str, column: &str, value: Option<&str>) {
    let mut w = app.hub.writer().await;
    let sql = format!("UPDATE telegram_links SET {column} = ? WHERE bot = ?");
    if let Err(e) = sqlx::query(&sql).bind(value).bind(bot).execute(&mut *w).await {
        tracing::warn!(bot, "cannot keep the Telegram link's {column}: {e}");
    }
}

async fn poll(app: Arc<App>, bot: String) {
    let mut stopping = app.stopping.subscribe();
    let mut backoff = 1;
    loop {
        if *stopping.borrow() {
            return;
        }
        let link = match load(&app, &bot).await {
            Ok(Some(link)) => link,
            // Disconnected, or the bot deleted.
            Ok(None) => return,
            Err(e) => {
                tracing::warn!(bot, "cannot read the Telegram link: {e:#}");
                set(&app, &bot, "error", Some(&format!("{e:#}"))).await;
                return;
            }
        };
        let client = Client::new(&app, &link.token);
        let asked = json!({ "offset": link.cursor, "timeout": POLL_SECS, "allowed_updates": ["message", "callback_query"] });
        let got = tokio::select! {
            got = client.call("getUpdates", asked, Duration::from_secs(POLL_SECS + 15)) => got,
            _ = crate::stopped(&mut stopping) => return,
        };
        let wait = match got {
            Ok(updates) => {
                backoff = 1;
                if link.error.is_some() {
                    set(&app, &bot, "error", None).await;
                }
                for update in updates.as_array().into_iter().flatten() {
                    let Some(id) = update["update_id"].as_i64() else { continue };
                    if let Err(e) = handle(&app, &bot, &client, update).await {
                        tracing::warn!(bot, "cannot take a Telegram message: {e:#}");
                    }
                    // Kept once handled: an update cut short by a stop is read again, and its nonce keeps it from
                    // starting a second turn.
                    let mut w = app.hub.writer().await;
                    let _ = sqlx::query("UPDATE telegram_links SET cursor = MAX(cursor, ?) WHERE bot = ?").bind(id + 1).bind(&bot).execute(&mut *w).await;
                }
                continue;
            }
            Err(CallError::Gone(why)) => {
                tracing::warn!(bot, "Telegram refused the bot's token: {why}");
                set(&app, &bot, "error", Some(&format!("Telegram refused the token: {why}"))).await;
                return;
            }
            Err(CallError::Wait(s)) => s,
            Err(CallError::Conflict(why)) => {
                set(&app, &bot, "error", Some(&format!("Another program reads this Telegram bot's messages: {why}"))).await;
                30
            }
            Err(CallError::Other(why)) => {
                tracing::debug!(bot, "cannot reach Telegram: {why}");
                backoff = (backoff * 2).min(60);
                backoff
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
            _ = crate::stopped(&mut stopping) => return,
        }
    }
}

/// One update: a pairing, a command, or words for the bot. After pairing only the paired account is read: in its
/// private chat with the bot, and in a group when it speaks to the bot there (names it, answers it, or gives it a
/// command); the others in a group are not read. Pairing is done in the private chat only.
async fn handle(app: &Arc<App>, bot: &str, client: &Client, update: &Value) -> anyhow::Result<()> {
    if let Some(pressed) = update.get("callback_query") {
        return chosen(app, bot, client, pressed).await;
    }
    let m = update.get("message").unwrap_or(&Value::Null);
    let group = match m.pointer("/chat/type").and_then(Value::as_str) {
        Some("private") => false,
        Some("group" | "supergroup") => true,
        _ => return Ok(()),
    };
    let (Some(from), Some(tg_chat), Some(id)) = (m.pointer("/from/id").and_then(Value::as_i64), m.pointer("/chat/id").and_then(Value::as_i64), m.get("message_id").and_then(Value::as_i64)) else {
        return Ok(());
    };
    let Some(link) = load(app, bot).await? else { return Ok(()) };
    let written = m.get("text").and_then(Value::as_str).or_else(|| m.get("caption").and_then(Value::as_str)).unwrap_or("").trim();
    let paired = link.paired_user == Some(from);
    // In a group the bot hears only the paired account, and only words for it.
    let named = if group { addressed(m, written, &link.username) } else { None };
    if group && (!paired || named.is_none()) {
        return Ok(());
    }
    let text = named.as_deref().unwrap_or(written);
    // A group has a chat of its own (one per forum topic), answered there as replies; see `places`.
    let thread = m.get("message_thread_id").and_then(Value::as_i64).filter(|_| group && m.get("is_topic_message").and_then(Value::as_bool) == Some(true));
    let client = &if group { client.clone().placed(thread, Some(id)) } else { client.clone() };
    let title = m.pointer("/chat/title").and_then(Value::as_str).map_or_else(|| "Telegram".to_owned(), |t| format!("Telegram · {t}"));
    let say = |key: Text, locale: Locale| async move {
        if let Err(e) = client.say(tg_chat, &key.render(locale)).await {
            tracing::warn!(bot, "cannot write to Telegram: {e}");
        }
    };

    if let Some(code) = command(text, "start", &link.username).filter(|_| !group) {
        let asked = Locale::from_accept_language(m.pointer("/from/language_code").and_then(Value::as_str).unwrap_or(""));
        let valid = !code.is_empty()
            && link.pair_code.as_deref().is_some_and(|c| same(c, code))
            && link.pair_until.is_some_and(|until| until > crate::now_ms());
        if valid {
            let first = m.pointer("/from/first_name").and_then(Value::as_str).unwrap_or_default();
            let name = match m.pointer("/from/last_name").and_then(Value::as_str) {
                Some(last) => format!("{first} {last}"),
                None => first.to_owned(),
            };
            {
                let mut w = app.hub.writer().await;
                sqlx::query(
                    "UPDATE telegram_links SET paired_user = ?, paired_name = ?, language = ?, tg_chat = ?, pair_code = NULL,
                         pair_until = NULL WHERE bot = ?",
                )
                .bind(from)
                .bind(name)
                .bind(m.pointer("/from/language_code").and_then(Value::as_str))
                .bind(tg_chat)
                .bind(bot)
                .execute(&mut *w)
                .await?;
            }
            let bot_name = app.hub.bot(bot).await?.map(|(_, b)| b.name).unwrap_or_default();
            say(Text::with(Key::TelegramPaired, [("bot", bot_name)]), asked).await;
        } else if !code.is_empty() || !paired {
            say(Key::TelegramPairInvalid.into(), asked).await;
        }
        return Ok(());
    }
    if !paired {
        return Ok(());
    }
    let locale = link.locale();
    if command(text, "stop", &link.username).is_some() {
        let chat = if group { places::group(app, bot, tg_chat, thread).await?.map(|p| p.chat) } else { link.chat.clone() };
        if let Some(chat) = chat {
            app.runners.stop(&chat).await;
        }
        say(Key::TelegramStopped.into(), locale).await;
        return Ok(());
    }
    if command(text, "new", &link.username).is_some() {
        if group {
            places::group_chat(app, &link, tg_chat, thread, &title, id, true).await?;
        } else {
            new_chat(app, &link).await?;
        }
        say(Key::TelegramNewChat.into(), locale).await;
        return Ok(());
    }
    let media = files::found(m, id);
    // A sticker, a location or a contact alone says nothing the bot reads.
    if text.is_empty() && media.is_empty() {
        return Ok(());
    }
    let person = app.hub.person(&link.person).await?.context("the link's person is gone")?;
    let chat = match &link.chat {
        _ if group => places::group_chat(app, &link, tg_chat, thread, &title, id, false).await?,
        Some(chat) => match app.hub.chat(chat).await? {
            Some(row) if row.owner == link.person => row,
            _ => new_chat(app, &link).await?,
        },
        None => new_chat(app, &link).await?,
    };
    if app.hub.use_of(&person.id, &chat.bot.id).is_none() {
        say(Key::NoLongerShared.into(), locale).await;
        return Ok(());
    }
    let nonce = format!("telegram:{tg_chat}:{id}");
    // Read before (an update read twice): its turn started then, and its files are kept.
    if crate::chatapp_in::seen(app, &chat.id, &nonce).await? {
        return Ok(());
    }
    let taken = files::take(app, client, &link, &media).await;
    if text.is_empty() && taken.is_empty() {
        return Ok(());
    }
    if let Err(Failure(_, _, why)) = crate::api::deliver(app, &person, &chat, &nonce, text, taken, None).await {
        say(why, locale).await;
    }
    Ok(())
}

/// A new chat of the bot for the link's person, which the paired account writes into from now on.
async fn new_chat(app: &App, link: &Link) -> anyhow::Result<crate::hub::ChatRow> {
    let made = app.hub.create_chat(&link.person, &link.bot, "Telegram").await?;
    {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE telegram_links SET chat = ?, delivered_at = MAX(delivered_at, ?) WHERE bot = ?")
            .bind(&made.id)
            .bind(crate::now_ms())
            .bind(&link.bot)
            .execute(&mut *w)
            .await?;
    }
    app.hub.chat(&made.id).await?.context("the chat just made is gone")
}

/// Starts the pollers of the connected bots and follows the hub's events for the answers, until the server stops.
pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let bots: Vec<String> = match sqlx::query_scalar("SELECT bot FROM telegram_links").fetch_all(&app.hub.read).await {
            Ok(bots) => bots,
            Err(e) => {
                tracing::error!("cannot read the Telegram links: {e:#}");
                return;
            }
        };
        for bot in &bots {
            start_missing(&app, bot);
        }
        let mut feed = app.hub.feed();
        let mut stopping = app.stopping.subscribe();
        catch_up(&app).await;
        let mut retry = tokio::time::interval(RETRY_EVERY);
        retry.tick().await;
        loop {
            tokio::select! {
                _ = retry.tick() => catch_up(&app).await,
                got = feed.recv() => match got {
                    Ok(msg) => on_event(&app, &msg).await,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => catch_up(&app).await,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                },
                _ = crate::stopped(&mut stopping) => break,
            }
        }
        let typing: Vec<AbortHandle> = app.telegram.typing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain().map(|(_, t)| t).collect();
        typing.iter().for_each(AbortHandle::abort);
    })
}

/// Whether a paired Telegram link writes into `chat`: cards other than questions and forms do not show there.
pub(crate) async fn linked(app: &App, chat: &str) -> bool {
    places::of_chat(app, chat).await.is_some()
}

async fn on_event(app: &App, msg: &ServerMsg) {
    match msg {
        ServerMsg::Message { message, .. } if matches!(message.author, Author::Bot { .. }) => {
            // Also for a chat the link has left (`/new` during a turn).
            app.telegram.stop_typing(&message.chat);
            if let Some((link, _)) = places::of_chat(app, &message.chat).await {
                flush(app, &link.bot).await;
            }
        }
        ServerMsg::TurnStarted { chat, .. } => {
            if let Some((link, place)) = places::of_chat(app, chat).await {
                typing(app, &link, &place, chat);
            }
        }
        // Numbers, a chart or a day's events have no picture there: they go as their words.
        ServerMsg::Card { card, .. } if card.state == CardState::Shown => {
            let Some(words) = card.spec.summary() else { return };
            if let Some((link, place)) = places::of_chat(app, &card.chat).await
                && let Err(e) = place.client(app, &link).say(place.tg_chat, &words).await
            {
                tracing::warn!(bot = link.bot, "cannot show Telegram a card: {e}");
            }
        }
        ServerMsg::Card { card, .. } if card.state == CardState::Pending && buttons(card).is_some() => {
            if let Some((link, place)) = places::of_chat(app, &card.chat).await {
                let bot = app.hub.bot(&card.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_default();
                let Some((question, detail, rows)) = buttons(card) else { return };
                let mut words = Text::with(Key::TelegramCardChoose, [("bot", bot), ("question", question)]).render(link.locale());
                if let Some(detail) = detail {
                    // One Telegram message holds the card: a long command is cut here saying so, not where the
                    // message ends, which would hide that it goes on.
                    let room = CHUNK.saturating_sub(words.chars().count() + 120).max(200);
                    let detail = crate::approvals::cut_told(&detail, room, link.locale());
                    words = format!("{words}\n\n```\n{detail}\n```");
                }
                let client = place.client(app, &link);
                if let Err(e) = client.ask(place.tg_chat, &words, rows).await {
                    tracing::warn!(bot = link.bot, "cannot ask on Telegram: {e}");
                }
            }
        }
        ServerMsg::Card { card, .. } if card.state == CardState::Pending => {
            let question = match &card.spec {
                CardSpec::Question { questions } => questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" "),
                CardSpec::Form { title, .. } => title.clone(),
                _ => return,
            };
            if let Some((link, place)) = places::of_chat(app, &card.chat).await {
                let bot = app.hub.bot(&card.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_default();
                let words = Text::with(if crate::cards::is_secret(card) { Key::ChatAppCardSecret } else { Key::TelegramCardWaiting }, [("bot", bot), ("question", question)]).render(link.locale());
                let client = place.client(app, &link);
                if let Err(e) = client.say(place.tg_chat, &words).await {
                    tracing::warn!(bot = link.bot, "cannot tell Telegram of a card: {e}");
                }
            }
        }
        _ => {}
    }
}

/// A card's question as Telegram asks it: its words, its detail, and each choice's label and button data.
type Asked = (String, Option<String>, Vec<(String, String)>);

/// A card Telegram can ask with buttons: one question with options to choose one of, nothing secret. Its question,
/// its detail and a button for each option, whose data names the card and the option (Telegram takes 64 bytes).
fn buttons(card: &protocol::Card) -> Option<Asked> {
    let CardSpec::Question { questions } = &card.spec else { return None };
    let [q] = questions.as_slice() else { return None };
    if q.options.is_empty() || q.multiple || q.secret {
        return None;
    }
    let rows: Vec<(String, String)> = q.options.iter().map(|o| (o.label.clone(), format!("c:{}:{}", card.id, o.id))).collect();
    rows.iter().all(|(_, data)| data.len() <= 64).then(|| (q.question.clone(), q.detail.clone(), rows))
}

/// A button of a card pressed on Telegram: the card is answered with its option, when the paired account pressed it
/// and the card still waits, and the message says what was chosen.
async fn chosen(app: &Arc<App>, bot: &str, client: &Client, pressed: &Value) -> anyhow::Result<()> {
    let id = pressed.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    let Some(link) = load(app, bot).await? else { return Ok(()) };
    let from = pressed.pointer("/from/id").and_then(Value::as_i64);
    let data = pressed.get("data").and_then(Value::as_str).unwrap_or_default();
    let toast = |text: Option<String>| {
        match text {
            Some(text) => json!({ "callback_query_id": id, "text": text }),
            None => json!({ "callback_query_id": id }),
        }
    };
    let Some((card_id, option)) = data.strip_prefix("c:").and_then(|d| d.rsplit_once(':')).filter(|_| from.is_some() && from == link.paired_user) else {
        let _ = client.send("answerCallbackQuery", toast(None)).await;
        return Ok(());
    };
    let locale = link.locale();
    let card = app.hub.card(card_id).await?;
    let question = card.as_ref().and_then(|c| match &c.spec {
        CardSpec::Question { questions } => questions.first().cloned(),
        _ => None,
    });
    let label = question.as_ref().and_then(|q| q.options.iter().find(|o| o.id == option)).map(|o| o.label.clone());
    let settled = match (&question, &label) {
        (Some(q), Some(_)) => crate::cards::settle(app, &link.person, card_id, Some(&[protocol::CardValue { id: q.id.clone(), values: vec![option.to_owned()] }])).await?.is_ok(),
        _ => false,
    };
    let said = match (settled, label) {
        (true, Some(label)) => Text::with(Key::TelegramCardChosen, [("choice", label)]).render(locale),
        _ => Text::from(Key::TelegramCardClosed).render(locale),
    };
    let _ = client.send("answerCallbackQuery", toast(Some(said.clone()))).await;
    // The buttons go, and the message keeps what was chosen under its question.
    if let (Some(chat), Some(message)) = (pressed.pointer("/message/chat/id").and_then(Value::as_i64), pressed.pointer("/message/message_id").and_then(Value::as_i64)) {
        let asked = pressed.pointer("/message/text").and_then(Value::as_str).unwrap_or_default();
        let _ = client.send("editMessageText", json!({ "chat_id": chat, "message_id": message, "text": format!("{asked}\n\n{said}") })).await;
    }
    Ok(())
}

/// Sends the "typing" sign to the place until the turn's answer comes (or a while passes).
fn typing(app: &App, link: &Link, place: &places::Place, chat: &str) {
    let client = place.client(app, link);
    let tg_chat = place.tg_chat;
    let task = tokio::spawn(async move {
        let until = tokio::time::Instant::now() + TYPING_FOR;
        while tokio::time::Instant::now() < until {
            if client.call("sendChatAction", json!({ "chat_id": tg_chat, "action": "typing" }), Duration::from_secs(10)).await.is_err() {
                return;
            }
            tokio::time::sleep(TYPING_EVERY).await;
        }
    });
    if let Some(old) = app.telegram.typing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned(), task.abort_handle()) {
        old.abort();
    }
}

/// A finished bot message of the place's chat, unless it went already; false when Telegram did not take it.
async fn deliver_answer(app: &App, link: &Link, place: &places::Place, m: &ChatMessage) -> bool {
    if m.created_at <= place.delivered_at {
        return true;
    }
    let mut text = crate::chatapp_out::answer_words(&m.parts);
    if m.status == MessageStatus::Failed {
        let why = Text::with(Key::TelegramFailed, [("why", m.error.clone().unwrap_or_default())]).render(link.locale());
        text = if text.is_empty() { why } else { format!("{text}\n\n{why}") };
    }
    let client = place.client(app, link);
    let tg_chat = place.tg_chat;
    // By where it goes too: one answer can go to more than one place, each cut off at its own piece.
    let cut = format!("telegram:{tg_chat}:{}", m.id);
    let mut sent = crate::chatapp_out::pieces_sent(&cut);
    if !text.is_empty() && let Err(e) = client.say_from(tg_chat, &text, &mut sent).await {
        // Not marked sent: the next answer, or the next round of retries, sends it first, past the pieces that went.
        crate::chatapp_out::note_pieces(&cut, Some(sent));
        tracing::warn!(bot = link.bot, "cannot send an answer to Telegram: {e}");
        return false;
    }
    crate::chatapp_out::note_pieces(&cut, None);
    // The words went; a file that does not is named instead, and the message counts as sent, so its words do not go
    // a second time.
    for part in &m.parts {
        let Part::File { id, name, mime, .. } = part else { continue };
        let sent = match crate::files::get(app, &link.person, id).await {
            Ok(Some((_, path))) => files::send(&client, tg_chat, name, mime, &path).await,
            Ok(None) => Err(CallError::Other("the file is gone".into())),
            Err(e) => Err(CallError::Other(format!("{e:#}"))),
        };
        if let Err(e) = sent {
            tracing::debug!(bot = link.bot, "cannot send a file to Telegram: {e}");
            let note = Text::with(Key::ChatAppFileInApp, [("name", name.clone())]).render(link.locale());
            if let Err(e) = client.say(tg_chat, &note).await {
                tracing::warn!(bot = link.bot, "cannot tell Telegram of a file: {e}");
            }
        }
    }
    places::delivered(app, link, place, m.created_at).await;
    true
}

/// The link's answers not sent yet, oldest first, read from the database; it stops at the first Telegram does not
/// take, so a later answer never passes an earlier one and the mark stays before what is missing.
async fn flush(app: &App, bot: &str) {
    let Ok(Some(link)) = load(app, bot).await else { return };
    if link.paired_user.is_none() {
        return;
    }
    let mut all: Vec<places::Place> = places::private(&link).into_iter().collect();
    all.extend(places::groups(app, bot).await);
    for place in all {
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND author_kind = 'bot' AND created_at > ? ORDER BY created_at")
            .bind(&place.chat)
            .bind(place.delivered_at)
            .fetch_all(&app.hub.read)
            .await
            .unwrap_or_default();
        for id in ids {
            let Ok(Some(m)) = app.hub.message(&id).await else { continue };
            // Read again: another flush may have sent it meanwhile.
            let Some(now) = places::again(app, &link, &place).await else { break };
            if !deliver_answer(app, &link, &now, &m).await {
                break;
            }
        }
    }
}

/// Every link's answers not sent yet: after a restart, when the event stream ran ahead, and now and then for those
/// Telegram did not take.
async fn catch_up(app: &App) {
    let links: Vec<String> = sqlx::query_scalar("SELECT bot FROM telegram_links WHERE paired_user IS NOT NULL")
        .fetch_all(&app.hub.read)
        .await
        .unwrap_or_default();
    for bot in links {
        flush(app, &bot).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_found_in_what_was_pasted() {
        let t = "123456789:AAH-abcdefghijklmnopqrstuvwxyz_0123";
        assert_eq!(find_token(t).as_deref(), Some(t));
        assert_eq!(find_token(&format!("Use this token to access the HTTP API:\n{t}\nKeep it secure")).as_deref(), Some(t));
        assert_eq!(find_token("123:short"), None);
        assert_eq!(find_token("hello world"), None);
    }

    #[test]
    fn commands_are_told_from_words() {
        assert_eq!(command("/start abc", "start", "openrustbot"), Some("abc"));
        assert_eq!(command("/start", "start", "openrustbot"), Some(""));
        assert_eq!(command("/new@openrustbot", "new", "openrustbot"), Some(""));
        assert_eq!(command("/new@otherbot", "new", "openrustbot"), None);
        assert_eq!(command("/newer", "new", "openrustbot"), None);
        assert_eq!(command("start", "start", "openrustbot"), None);
    }

    #[test]
    fn group_words_count_only_when_they_speak_to_the_bot() {
        let plain = json!({});
        assert_eq!(addressed(&plain, "@Leaf_Bot what time is it", "leaf_bot").as_deref(), Some("what time is it"));
        assert_eq!(addressed(&plain, "hey @leaf_bot, look", "leaf_bot").as_deref(), Some("hey , look"));
        assert_eq!(addressed(&plain, "@leaf_bot\nfirst line\n\n  - second", "leaf_bot").as_deref(), Some("first line\n\n  - second"), "the other lines keep their breaks");
        assert_eq!(addressed(&plain, "list:\n@leaf_bot  add  milk\nthanks", "leaf_bot").as_deref(), Some("list:\nadd milk\nthanks"));
        assert_eq!(addressed(&plain, "/new@leaf_bot", "leaf_bot").as_deref(), Some("/new@leaf_bot"));
        assert_eq!(addressed(&plain, "lunch?", "leaf_bot"), None);
        assert_eq!(addressed(&plain, "@leaf_botter hi", "leaf_bot"), None, "another bot whose name begins the same");
        assert_eq!(addressed(&plain, "İstanbul @leaf_bot merhaba", "leaf_bot").as_deref(), Some("İstanbul merhaba"), "a letter that lowercases longer");
        let answering = json!({ "reply_to_message": { "from": { "username": "LEAF_BOT" } } });
        assert_eq!(addressed(&answering, "yes", "leaf_bot").as_deref(), Some("yes"));
        let other = json!({ "reply_to_message": { "from": { "username": "someone" } } });
        assert_eq!(addressed(&other, "yes", "leaf_bot"), None);
    }

    #[test]
    fn long_text_is_cut_at_line_breaks() {
        let text = format!("{}\n{}", "a".repeat(30), "b".repeat(30));
        assert_eq!(pieces(&text, 40), vec!["a".repeat(30), "b".repeat(30)]);
        assert_eq!(pieces(&"ç".repeat(25), 10).len(), 3);
        assert!(pieces("  ", 10).is_empty());
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
    }

    #[test]
    fn a_code_block_cut_in_two_is_closed_and_opened_again() {
        let code: Vec<String> = (0..20).map(|i| format!("    line {i:02}")).collect();
        let text = format!("Here:\n```rust\n{}\n```\nDone.", code.join("\n"));
        let got = pieces(&text, 120);
        assert!(got.len() > 1, "{got:?}");
        for piece in &got {
            assert!(piece.chars().count() <= 120, "{piece:?}");
            assert_eq!(piece.matches("```").count() % 2, 0, "every piece closes what it opens: {piece:?}");
        }
        assert!(got[1].starts_with("```rust\n    line"), "the second piece opens the block again, indent kept: {:?}", got[1]);
        let joined = got.join("\n");
        for line in &code {
            assert!(joined.contains(line.as_str()), "{line} is kept");
        }
    }

    #[test]
    fn an_emoji_weighs_two_for_telegram() {
        let got = pieces_in(&"😀".repeat(30), 20, char::len_utf16);
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|p| p.encode_utf16().count() <= 20));
    }
}
