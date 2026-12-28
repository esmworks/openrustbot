//! Discord through the Gateway: the bot token identifies a WebSocket session that sends the bot's events; a heartbeat
//! keeps it alive, and a dropped one is resumed from the last event seen. Direct messages arrive as `MESSAGE_CREATE`
//! (the privileged MESSAGE CONTENT intent gives their words) and go out through the REST API.

use crate::App;
use crate::chatapp::{Account, Attachment, CallError, Heard, Held, Kind, Link, Place, handle, load, nap, plain, set_error, show_outage};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// GUILD_MESSAGES (1 << 9), DIRECT_MESSAGES (1 << 12) and MESSAGE_CONTENT (1 << 15). A server's message that
/// mentions the bot or replies to it carries its words even without MESSAGE CONTENT.
const INTENTS: u64 = (1 << 9) | (1 << 12) | (1 << 15);
/// Discord closes a session whose heartbeats stop; this long without any frame at all is a dead socket.
const IDLE: Duration = Duration::from_secs(120);

/// One REST call; the token goes in the header, and no error keeps an address.
async fn rest(http: &reqwest::Client, base: &str, token: &str, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value, CallError> {
    let mut request = http
        .request(method, format!("{base}{path}"))
        .header("Authorization", format!("Bot {token}"))
        .header("User-Agent", "DiscordBot (https://openrustbot.com, 0.1)")
        .timeout(Duration::from_secs(20));
    request = match body {
        Some(b) => request.json(&b),
        None => request.header("Content-Length", "0"),
    };
    answer(request.send().await.map_err(plain)?).await
}

/// What Discord answered: its JSON, or why not.
async fn answer(response: reqwest::Response) -> Result<Value, CallError> {
    let status = response.status().as_u16();
    let text = response.text().await.map_err(plain)?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(v);
    }
    let why = v.get("message").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| format!("HTTP {status}"));
    Err(match status {
        401 => CallError::Gone(why),
        429 => CallError::Wait(v.get("retry_after").and_then(Value::as_f64).unwrap_or(5.0).ceil().clamp(1.0, 60.0) as u64),
        _ => CallError::Other(why),
    })
}

/// Checks the token and names the bot it belongs to.
pub(crate) async fn probe(app: &App, token: &str) -> Result<Account, CallError> {
    let me = rest(&app.http, &app.chatapps.base(Kind::Discord), token, reqwest::Method::GET, "/users/@me", None).await?;
    let id = me.get("id").and_then(Value::as_str).ok_or_else(|| CallError::Other("Discord named no bot".into()))?;
    Ok(Account { id: id.to_owned(), name: me.get("username").and_then(Value::as_str).unwrap_or(id).to_owned() })
}

/// What a post of the bot says besides its words: no mention in them calls anyone, and in a server's channel each
/// post replies to the first message of its chain, which is how a reply to the post finds the chain again.
fn post_body(reply_to: Option<&str>, more: Value) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("allowed_mentions".into(), json!({ "parse": [], "replied_user": false }));
    if let Some(id) = reply_to {
        body.insert("message_reference".into(), json!({ "message_id": id, "fail_if_not_exists": false }));
    }
    if let Value::Object(more) = more {
        body.extend(more);
    }
    Value::Object(body)
}

pub(crate) async fn say(app: &App, token: &str, channel: &str, reply_to: Option<&str>, text: &str) -> Result<(), CallError> {
    post(app, token, channel, reply_to, text).await.map(|_| ())
}

/// [`say`], giving the message's id.
pub(crate) async fn post(app: &App, token: &str, channel: &str, reply_to: Option<&str>, text: &str) -> Result<Option<String>, CallError> {
    let body = post_body(reply_to, json!({ "content": text }));
    let made = rest(&app.http, &app.chatapps.base(Kind::Discord), token, reqwest::Method::POST, &format!("/channels/{channel}/messages"), Some(body)).await?;
    Ok(made.get("id").and_then(Value::as_str).map(str::to_owned))
}

/// Whether the message is the bot's own: a bot let to manage a channel's messages could delete anyone's, and it
/// changes and takes back only what it wrote.
pub(crate) async fn own_message(app: &App, link: &crate::chatapp::Link, channel: &str, id: &str) -> Result<bool, CallError> {
    let path = format!("/channels/{channel}/messages/{id}");
    let got = rest(&app.http, &app.chatapps.base(Kind::Discord), &link.token, reqwest::Method::GET, &path, None).await?;
    Ok(got.pointer("/author/id").and_then(Value::as_str) == Some(link.account_id.as_str()))
}

/// New words for a message the bot posted; still no mention in them calls anyone.
pub(crate) async fn edit(app: &App, token: &str, channel: &str, id: &str, text: &str) -> Result<(), CallError> {
    let body = json!({ "content": text, "allowed_mentions": { "parse": [] } });
    let path = format!("/channels/{channel}/messages/{id}");
    rest(&app.http, &app.chatapps.base(Kind::Discord), token, reqwest::Method::PATCH, &path, Some(body)).await.map(|_| ())
}

pub(crate) async fn take_back(app: &App, token: &str, channel: &str, id: &str) -> Result<(), CallError> {
    let path = format!("/channels/{channel}/messages/{id}");
    rest(&app.http, &app.chatapps.base(Kind::Discord), token, reqwest::Method::DELETE, &path, None).await.map(|_| ())
}

/// The latest messages of a channel, oldest first, as (writer, words); the bot's own name their id, so it can change
/// or take them back.
pub(crate) async fn history(app: &App, link: &crate::chatapp::Link, channel: &str, limit: u64) -> Result<Vec<(String, String)>, CallError> {
    let path = format!("/channels/{channel}/messages?limit={limit}");
    let got = rest(&app.http, &app.chatapps.base(Kind::Discord), &link.token, reqwest::Method::GET, &path, None).await?;
    Ok(lines(&got, link.account_id.as_str(), None))
}

/// Messages of a channel said before the bot was called into it, by message `before`.
const CHANNEL_BEFORE: u64 = 10;
/// How long before the call a message may be and still belong to what the bot was called into.
const CHANNEL_WINDOW: i64 = 2 * 3600;

/// What was said in a server's channel just before message `before` called the bot, oldest first, as (writer,
/// words): at most [`CHANNEL_BEFORE`] messages of the [`CHANNEL_WINDOW`] before it, so a talk of yesterday does not
/// pass for the one the bot is called into. Empty when it cannot be read.
pub(crate) async fn channel_before(app: &App, link: &crate::chatapp::Link, channel: &str, before: &str) -> Vec<(String, String)> {
    let path = format!("/channels/{channel}/messages?before={before}&limit={CHANNEL_BEFORE}");
    match rest(&app.http, &app.chatapps.base(Kind::Discord), &link.token, reqwest::Method::GET, &path, None).await {
        Ok(got) => lines(&got, link.account_id.as_str(), snowflake_secs(before).map(|t| t - CHANNEL_WINDOW)),
        Err(e) => {
            tracing::debug!(bot = link.bot, "cannot read a Discord channel: {e}");
            vec![]
        }
    }
}

/// When a Discord id (a snowflake) was made, in Unix seconds: its high bits count milliseconds from 2015.
fn snowflake_secs(id: &str) -> Option<i64> {
    let n: u64 = id.parse().ok()?;
    i64::try_from(((n >> 22) + 1_420_070_400_000) / 1000).ok()
}

/// The messages Discord gave, newest first, as (writer, words) oldest first; only those made at or after `since`
/// when given.
fn lines(got: &Value, bot: &str, since: Option<i64>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = got
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| since.is_none_or(|since| m.get("id").and_then(Value::as_str).and_then(snowflake_secs).is_some_and(|t| t >= since)))
        .filter_map(|m| {
            let words = said(m, bot).filter(|w| !w.is_empty())?;
            let who = if m.pointer("/author/id").and_then(Value::as_str) == Some(bot) {
                match m.get("id").and_then(Value::as_str) {
                    Some(id) => format!("the bot (message {id})"),
                    None => "the bot".to_owned(),
                }
            } else {
                m.pointer("/author/global_name").or_else(|| m.pointer("/author/username")).and_then(Value::as_str).unwrap_or("someone").to_owned()
            };
            Some((who, words))
        })
        .collect();
    // Discord gives the newest first.
    out.reverse();
    out
}

/// A file to a channel, as a post of its own.
pub(crate) async fn upload(app: &App, token: &str, channel: &str, reply_to: Option<&str>, name: &str, mime: &str, bytes: &[u8]) -> Result<(), CallError> {
    let body = post_body(reply_to, json!({ "attachments": [{ "id": 0, "filename": name }] }));
    let part = reqwest::multipart::Part::bytes(bytes.to_vec()).file_name(name.to_owned()).mime_str(mime).map_err(plain)?;
    let form = reqwest::multipart::Form::new().text("payload_json", body.to_string()).part("files[0]", part);
    let response = app
        .http
        .post(format!("{}/channels/{channel}/messages", app.chatapps.base(Kind::Discord)))
        .header("Authorization", format!("Bot {token}"))
        .header("User-Agent", "DiscordBot (https://openrustbot.com, 0.1)")
        .timeout(Duration::from_secs(120))
        .multipart(form)
        .send()
        .await
        .map_err(plain)?;
    answer(response).await.map(|_| ())
}

/// A server channel's name (`#general`).
pub(crate) async fn channel_name(app: &App, token: &str, channel: &str) -> Option<String> {
    let c = rest(&app.http, &app.chatapps.base(Kind::Discord), token, reqwest::Method::GET, &format!("/channels/{channel}"), None).await.ok()?;
    c.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(|n| format!("#{n}"))
}

/// The "typing" sign, which lasts ten seconds.
pub(crate) async fn typing(http: &reqwest::Client, base: &str, token: &str, channel: &str) -> Result<(), CallError> {
    rest(http, base, token, reqwest::Method::POST, &format!("/channels/{channel}/typing"), None).await.map(|_| ())
}

/// What a dropped session needs to be resumed.
#[derive(Default)]
struct Resume {
    session: Option<String>,
    url: Option<String>,
    seq: Option<i64>,
}

/// A socket that stayed open this long counts as healthy.
const HEALTHY: std::time::Duration = std::time::Duration::from_secs(60);
/// The longest wait, in seconds, between sockets that keep closing soon after they open.
const SHORT_LIVED_MAX: u64 = 300;
/// Tries in a row that do not reach Discord before a session that could be resumed is given up: the address to resume
/// on may be what fails.
const UNREACHED_MAX: u32 = 3;

/// A message a session heard, with what tells whether a server's message calls the bot by its role.
struct Got {
    heard: Heard,
    guild: Option<String>,
    /// The roles the message mentions (`mention_roles`).
    roles: Vec<String>,
}

pub(crate) async fn run(app: Arc<App>, bot: String) {
    let mut stopping = app.stopping.subscribe();
    let mut backoff = 1;
    let mut unreached = 0;
    let mut resume = Resume::default();
    let (inbox, heard) = mpsc::unbounded_channel();
    tokio::spawn(take_in_turn(app.clone(), bot.clone(), heard));
    loop {
        if *stopping.borrow() {
            return;
        }
        let link = match load(&app, &bot, Kind::Discord).await {
            Ok(Some(link)) => link,
            // Disconnected, or the bot deleted.
            Ok(None) => return,
            // The database busy for a moment: read again, rather than stop listening until the server restarts.
            Err(e) => {
                tracing::warn!(bot, "cannot read the Discord link, reading again: {e:#}");
                backoff = (backoff * 2).min(60);
                if nap(&mut stopping, backoff).await {
                    return;
                }
                continue;
            }
        };
        let began = std::time::Instant::now();
        let wait = match session(&app, &link, &mut resume, &inbox, &mut stopping).await {
            // A socket that held for a while was healthy; one that closed soon after opening keeps being refused for
            // a reason that will not pass in a second (another instance on the same app, sending too fast), so the
            // waits grow instead of opening a socket every second.
            Ok(()) if began.elapsed() >= HEALTHY => {
                (backoff, unreached) = (1, 0);
                1
            }
            Ok(()) => {
                unreached = 0;
                let wait = backoff;
                backoff = (backoff * 2).min(SHORT_LIVED_MAX);
                wait
            }
            Err(CallError::Gone(why)) => {
                tracing::warn!(bot, "Discord refused the bot: {why}");
                set_error(&app, &bot, Kind::Discord, Some(&format!("Discord refused the bot: {why}"))).await;
                return;
            }
            Err(CallError::Wait(s)) => s,
            Err(CallError::Other(why)) => {
                tracing::debug!(bot, "cannot reach Discord: {why}");
                // Not reaching Discord says nothing of the session: resumed, it brings the events sent meanwhile, and
                // a new one loses them. Discord says when it cannot be resumed (op 9, close codes 4007 and 4009).
                unreached += 1;
                show_outage(&app, &link, unreached, &why).await;
                if unreached >= UNREACHED_MAX {
                    resume = Resume::default();
                }
                backoff = (backoff * 2).min(60);
                backoff
            }
        };
        if nap(&mut stopping, wait).await {
            return;
        }
    }
}

async fn frame<S>(ws: &mut S, stopping: &mut tokio::sync::watch::Receiver<bool>) -> Option<Result<Value, ()>>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let got = tokio::select! {
            got = tokio::time::timeout(IDLE, ws.next()) => got,
            _ = crate::stopped(stopping) => return None,
        };
        match got {
            Ok(Some(Ok(Message::Text(t)))) => return Some(serde_json::from_str(&t).map_err(|_| ())),
            Ok(Some(Ok(Message::Close(c)))) => return Some(Ok(json!({ "op": -1, "code": c.map(|c| u16::from(c.code)) }))),
            Ok(Some(Ok(_))) => continue,
            _ => return None,
        }
    }
}

/// Takes the messages the sessions hear, one after another and apart from them: a message whose files take a minute
/// to download must not hold up the heartbeat, which keeps the session, nor the reading of what comes after it.
async fn take_in_turn(app: Arc<App>, bot: String, mut heard: mpsc::UnboundedReceiver<Got>) {
    let mut roles = HashMap::new();
    while let Some(Got { mut heard, guild, roles: mentioned }) = heard.recv().await {
        if let (Some(place), Some(guild)) = (heard.place.as_mut(), guild)
            && !mentioned.is_empty()
            && let Some(role) = bot_role(&app, &bot, &guild, &mut roles).await
            && mentioned.contains(&role)
        {
            place.called = true;
            heard.text = heard.text.replace(&format!("<@&{role}>"), "").trim().to_owned();
        }
        if let Err(e) = handle(&app, &bot, Kind::Discord, &heard).await {
            tracing::warn!(bot, "cannot take a Discord message: {e:#}");
        }
    }
}

/// The role Discord gives the bot in a server, named as the bot: its @ suggestions offer it beside the bot itself, and
/// a person who picks it calls the bot too. Kept for each server once read; none where it cannot be read now.
async fn bot_role(app: &App, bot: &str, guild: &str, known: &mut HashMap<String, Option<String>>) -> Option<String> {
    if let Some(role) = known.get(guild) {
        return role.clone();
    }
    if guild.is_empty() || !guild.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let link = load(app, bot, Kind::Discord).await.ok().flatten()?;
    let got = rest(&app.http, &app.chatapps.base(Kind::Discord), &link.token, reqwest::Method::GET, &format!("/guilds/{guild}/roles"), None).await.ok()?;
    let role = got
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r.pointer("/tags/bot_id").and_then(Value::as_str) == Some(link.account_id.as_str()))
        .and_then(|r| r.get("id").and_then(Value::as_str))
        .map(str::to_owned);
    known.insert(guild.to_owned(), role.clone());
    role
}

/// One session, until Discord closes it or the server stops; what it needs to be resumed stays in `resume`, and what
/// it hears goes to `inbox`.
async fn session(app: &Arc<App>, link: &Link, resume: &mut Resume, inbox: &mpsc::UnboundedSender<Got>, stopping: &mut tokio::sync::watch::Receiver<bool>) -> Result<(), CallError> {
    let base = app.chatapps.base(Kind::Discord);
    let url = match &resume.url {
        Some(url) => url.clone(),
        None => {
            let g = rest(&app.http, &base, &link.token, reqwest::Method::GET, "/gateway/bot", None).await?;
            g.get("url").and_then(Value::as_str).ok_or_else(|| CallError::Other("Discord gave no gateway address".into()))?.to_owned()
        }
    };
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/?v=10&encoding=json", url.trim_end_matches('/'))).await.map_err(|e| CallError::Other(crate::chatapp_outage::socket_failed(e)))?;
    let Some(Ok(hello)) = frame(&mut ws, stopping).await else { return Ok(()) };
    if hello.get("op").and_then(Value::as_i64) != Some(10) {
        return Err(CallError::Other("Discord did not say hello".into()));
    }
    let every = Duration::from_millis(hello.pointer("/d/heartbeat_interval").and_then(Value::as_u64).unwrap_or(41_250).max(100));
    let first = every.mul_f64(rand::random::<f64>());
    let send = |v: Value| Message::text(v.to_string());
    let hand = match (&resume.session, resume.seq) {
        (Some(session), Some(seq)) => json!({ "op": 6, "d": { "token": link.token, "session_id": session, "seq": seq } }),
        _ => json!({ "op": 2, "d": {
            "token": link.token,
            "intents": INTENTS,
            "properties": { "os": std::env::consts::OS, "browser": "openrustbot", "device": "openrustbot" },
        } }),
    };
    if ws.send(send(hand)).await.is_err() {
        return Ok(());
    }
    let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + first, every);
    // A beat that came late is not followed by the ones missed, which would find the first not answered yet.
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut acked = true;
    let mut had_error = link.error.is_some();
    loop {
        let v = tokio::select! {
            _ = beat.tick() => {
                // No answer to the last heartbeat: the connection is a zombie; resume on a new one.
                if !acked || ws.send(send(json!({ "op": 1, "d": resume.seq }))).await.is_err() {
                    return Ok(());
                }
                acked = false;
                continue;
            }
            got = frame(&mut ws, stopping) => match got {
                Some(Ok(v)) => v,
                Some(Err(())) => continue,
                None => return Ok(()),
            },
        };
        if let Some(s) = v.get("s").and_then(Value::as_i64) {
            resume.seq = Some(s);
        }
        match v.get("op").and_then(Value::as_i64) {
            Some(0) => match v.get("t").and_then(Value::as_str) {
                Some("READY") => {
                    resume.session = v.pointer("/d/session_id").and_then(Value::as_str).map(str::to_owned);
                    resume.url = v.pointer("/d/resume_gateway_url").and_then(Value::as_str).map(str::to_owned);
                    if had_error {
                        had_error = false;
                        set_error(app, &link.bot, Kind::Discord, None).await;
                    }
                }
                Some("MESSAGE_CREATE") => {
                    let d = v.get("d").unwrap_or(&Value::Null);
                    if let Some(heard) = heard(d, &link.account_id) {
                        let guild = d.get("guild_id").and_then(Value::as_str).map(str::to_owned);
                        let roles = d.get("mention_roles").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
                        let _ = inbox.send(Got { heard, guild, roles });
                    }
                }
                _ => {}
            },
            Some(1) => {
                if ws.send(send(json!({ "op": 1, "d": resume.seq }))).await.is_err() {
                    return Ok(());
                }
            }
            Some(7) => return Ok(()),
            Some(9) => {
                if v.get("d").and_then(Value::as_bool) != Some(true) {
                    *resume = Resume::default();
                }
                // Discord asks for a pause of one to five seconds before the next identify.
                return Err(CallError::Wait(1 + (rand::random::<u8>() % 5) as u64));
            }
            Some(11) => acked = true,
            Some(-1) => return closed(resume, v.get("code").and_then(Value::as_u64)),
            _ => {}
        }
    }
}

/// What a close code means: the ones that say the bot or its setup is wrong stop the listener.
fn closed(resume: &mut Resume, code: Option<u64>) -> Result<(), CallError> {
    match code {
        Some(4004) => Err(CallError::Gone("the token is wrong or was reset".into())),
        Some(4014) => Err(CallError::Gone("turn on MESSAGE CONTENT INTENT on the bot's page in the Developer Portal".into())),
        Some(c @ (4010..=4013)) => Err(CallError::Gone(format!("Discord closed the connection with code {c}"))),
        Some(4007 | 4009) => {
            *resume = Resume::default();
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A person's message the bot can read: a direct message, or a server's message (Discord sends the bot those that
/// mention it or reply to it, and any other when MESSAGE CONTENT is on). Nothing for bots' messages (its own too),
/// webhooks and system messages.
fn heard(d: &Value, bot: &str) -> Option<Heard> {
    let author = d.get("author").unwrap_or(&Value::Null);
    let author_id = author.get("id").and_then(Value::as_str)?;
    if author.get("bot").and_then(Value::as_bool) == Some(true) || !d.get("webhook_id").is_none_or(Value::is_null) || author_id == bot || !matches!(d.get("type").and_then(Value::as_i64).unwrap_or(0), 0 | 19) {
        return None;
    }
    let raw = d.get("content").and_then(Value::as_str).unwrap_or_default();
    // A message forwarded from elsewhere carries its words and files in a copy, with no words of its own.
    let forwarded = d.pointer("/message_snapshots/0/message");
    let mentions = d.get("mentions").and_then(Value::as_array).cloned().unwrap_or_default();
    let place = d.get("guild_id").and_then(Value::as_str).map(|_| {
        let called = mentions.iter().any(|m| m.get("id").and_then(Value::as_str) == Some(bot)) || raw.contains(&format!("<@{bot}>")) || raw.contains(&format!("<@!{bot}>"));
        // A reply to a post of the bot goes on with the post's chain: each post replies to the chain's first message.
        let replied = d.get("referenced_message").filter(|r| r.pointer("/author/id").and_then(Value::as_str) == Some(bot));
        let root = match replied {
            Some(r) => r.pointer("/message_reference/message_id").or_else(|| r.get("id")).and_then(Value::as_str),
            None => d.get("id").and_then(Value::as_str),
        };
        Place { root: root.unwrap_or_default().to_owned(), called, to_someone_else: false, name: None }
    });
    let mut files: Vec<Attachment> = d.get("attachments").and_then(Value::as_array).map(|list| list.iter().filter_map(attachment).collect()).unwrap_or_default();
    files.extend(forwarded.and_then(|f| f.get("attachments")).and_then(Value::as_array).into_iter().flatten().filter_map(attachment));
    let mut text = plain_text(raw, bot, &mentions);
    if let Some(words) = forwarded.and_then(|f| f.get("content")).and_then(Value::as_str).map(|w| plain_text(w, bot, &[])).filter(|w| !w.is_empty()) {
        text = if text.is_empty() { format!("(Forwarded) {words}") } else { format!("{text}\n\n(Forwarded) {words}") };
    }
    Some(Heard {
        user: author_id.to_owned(),
        user_name: author.get("global_name").and_then(Value::as_str).or_else(|| author.get("username").and_then(Value::as_str)).map(str::to_owned),
        channel: d.get("channel_id").and_then(Value::as_str)?.to_owned(),
        id: d.get("id").and_then(Value::as_str)?.to_owned(),
        text,
        has_media: false,
        files,
        service_url: None,
        place,
        // A reply to another's message brings that message along; one to the bot's own is in the chat already.
        quoted: d.get("referenced_message").filter(|r| r.pointer("/author/id").and_then(Value::as_str) != Some(bot)).and_then(|r| {
            let words = said(r, bot).filter(|w| !w.is_empty())?;
            let who = r.pointer("/author/global_name").or_else(|| r.pointer("/author/username")).and_then(Value::as_str).unwrap_or("someone");
            Some((who.to_owned(), words))
        }),
    })
}

fn attachment(a: &Value) -> Option<Attachment> {
    // Discord's voice messages are Ogg Opus; they are named as voice notes so that their words reach the bot.
    const IS_VOICE_MESSAGE: u64 = 1 << 13;
    let voice = a.get("flags").and_then(Value::as_u64).is_some_and(|f| f & IS_VOICE_MESSAGE != 0);
    let name = match (voice, a.get("id").and_then(Value::as_str)) {
        (true, Some(id)) => format!("voice-{}.ogg", id.chars().filter(char::is_ascii_alphanumeric).collect::<String>()),
        _ => a.get("filename").and_then(Value::as_str).unwrap_or("file").to_owned(),
    };
    Some(Attachment {
        name,
        mime: a.get("content_type").and_then(Value::as_str).map(str::to_owned),
        size: a.get("size").and_then(Value::as_u64),
        held: Held::At(a.get("url").and_then(Value::as_str)?.to_owned()),
    })
}

/// A message's words without the bot's own mention, other people's mentions as their names.
/// All a message others wrote says, read back later: its words, those of a message forwarded in it, the title and
/// text of its embeds and the names of its files. A message of only a picture or a link card is not nothing.
fn said(m: &Value, bot: &str) -> Option<String> {
    let mut out: Vec<String> = vec![];
    let words = |m: &Value| m.get("content").and_then(Value::as_str).map(|w| plain_text(w, bot, &[])).filter(|w| !w.is_empty());
    let files = |m: &Value| -> Vec<String> {
        m.get("attachments").and_then(Value::as_array).into_iter().flatten().filter_map(|a| a.get("filename").and_then(Value::as_str)).map(|n| format!("[file: {n}]")).collect()
    };
    out.extend(words(m));
    if let Some(f) = m.pointer("/message_snapshots/0/message") {
        out.extend(words(f).map(|w| format!("(Forwarded) {w}")));
        out.extend(files(f));
    }
    for e in m.get("embeds").and_then(Value::as_array).into_iter().flatten() {
        let part = |k: &str| e.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
        let shown: Vec<&str> = [part("title"), part("description")].into_iter().flatten().collect();
        if !shown.is_empty() {
            let shown: String = shown.join(": ").chars().take(300).collect();
            out.push(format!("[embed: {shown}]"));
        }
    }
    out.extend(files(m));
    Some(out.join("\n"))
}

fn plain_text(raw: &str, bot: &str, mentions: &[Value]) -> String {
    let mut text = raw.replace(&format!("<@{bot}>"), "").replace(&format!("<@!{bot}>"), "");
    for m in mentions {
        let Some(id) = m.get("id").and_then(Value::as_str) else { continue };
        let Some(name) = m.get("global_name").and_then(Value::as_str).or_else(|| m.get("username").and_then(Value::as_str)) else { continue };
        text = text.replace(&format!("<@{id}>"), &format!("@{name}")).replace(&format!("<@!{id}>"), &format!("@{name}"));
    }
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_read_keeps_the_recent_lines_oldest_first_and_names_the_bots_own() {
        // Ids made 2023-01-01 00:00:00 UTC and an hour and three hours before.
        let at = |secs: i64| (((secs * 1000 - 1_420_070_400_000) as u64) << 22).to_string();
        let now = 1_672_531_200;
        assert_eq!(snowflake_secs(&at(now)), Some(now));
        let got = json!([
            { "id": at(now - 3600), "author": { "id": "1" }, "content": "On it" },
            { "id": at(now - 3700), "author": { "id": "8", "global_name": "Bo" }, "content": "Who can look at the build?" },
            { "id": at(now - 3 * 3600), "author": { "id": "8", "global_name": "Bo" }, "content": "Lunch?" },
        ]);
        let shown = lines(&got, "1", Some(now - CHANNEL_WINDOW));
        assert_eq!(shown, vec![("Bo".to_owned(), "Who can look at the build?".to_owned()), (format!("the bot (message {})", at(now - 3600)), "On it".to_owned())]);
    }

    #[test]
    fn a_voice_message_is_named_as_a_voice_note() {
        let voice = json!({ "id": "123", "filename": "voice-message.ogg", "content_type": "audio/ogg", "size": 4, "flags": 8192, "url": "https://cdn.discordapp.com/v.ogg" });
        assert_eq!(attachment(&voice).unwrap().name, "voice-123.ogg");
        let plain = json!({ "id": "124", "filename": "song.ogg", "content_type": "audio/ogg", "size": 4, "flags": 0, "url": "https://cdn.discordapp.com/s.ogg" });
        assert_eq!(attachment(&plain).unwrap().name, "song.ogg");
    }

    #[test]
    fn only_peoples_words_are_read() {
        let dm = json!({ "id": "9", "channel_id": "5", "content": "hi", "author": { "id": "7", "username": "ada" }, "attachments": [] });
        let h = heard(&dm, "1").unwrap();
        assert_eq!((h.user_name.as_deref(), h.place.is_none()), (Some("ada"), true));
        assert!(heard(&json!({ "id": "9", "channel_id": "5", "content": "hi", "author": { "id": "7", "bot": true } }), "1").is_none());
        assert!(heard(&json!({ "id": "9", "channel_id": "5", "type": 7, "content": "", "author": { "id": "7" } }), "1").is_none());
        assert!(heard(&json!({ "id": "9", "channel_id": "5", "content": "x", "webhook_id": "3", "author": { "id": "7" } }), "1").is_none());
        assert!(heard(&json!({ "id": "9", "channel_id": "5", "content": "x", "author": { "id": "1" } }), "1").is_none(), "its own");
    }

    #[test]
    fn a_server_message_knows_its_chain_and_whether_it_calls_the_bot() {
        let m = json!({ "id": "20", "channel_id": "5", "guild_id": "G", "content": "<@1> hello <@8>", "author": { "id": "7" },
            "mentions": [{ "id": "1", "username": "bot" }, { "id": "8", "username": "bo", "global_name": "Bo" }],
            "attachments": [{ "filename": "a.png", "content_type": "image/png", "size": 4, "url": "https://cdn.discordapp.com/a.png" }] });
        let h = heard(&m, "1").unwrap();
        let p = h.place.as_ref().unwrap();
        assert_eq!((p.root.as_str(), p.called, h.text.as_str()), ("20", true, "hello @Bo"));
        assert_eq!(h.files.len(), 1);
        let reply = json!({ "id": "22", "channel_id": "5", "guild_id": "G", "content": "more", "author": { "id": "7" },
            "referenced_message": { "id": "21", "author": { "id": "1" }, "message_reference": { "message_id": "20" } } });
        let p = heard(&reply, "1").unwrap().place.unwrap();
        assert_eq!((p.root.as_str(), p.called), ("20", false));
        assert_eq!(heard(&reply, "1").unwrap().quoted, None, "the bot's own post is in the chat already");
        let elsewhere = json!({ "id": "23", "channel_id": "5", "guild_id": "G", "content": "hm", "author": { "id": "7" },
            "referenced_message": { "id": "19", "author": { "id": "8", "global_name": "Bo" }, "content": "ship it <@1>" } });
        let h = heard(&elsewhere, "1").unwrap();
        assert_eq!(h.place.unwrap().root, "23");
        assert_eq!(h.quoted, Some(("Bo".to_owned(), "ship it".to_owned())));
        // A reply to a picture alone, or to a forwarded message, still brings what it answers.
        let to_picture = json!({ "id": "24", "channel_id": "5", "content": "nice", "author": { "id": "7" },
            "referenced_message": { "id": "18", "author": { "id": "8", "username": "bo" }, "content": "", "attachments": [{ "filename": "plan.png" }],
                "embeds": [{ "title": "Plan", "description": "Q3 roadmap" }] } });
        assert_eq!(heard(&to_picture, "1").unwrap().quoted, Some(("bo".to_owned(), "[embed: Plan: Q3 roadmap]\n[file: plan.png]".to_owned())));
        let forward = json!({ "id": "25", "channel_id": "5", "content": "", "author": { "id": "7" }, "message_reference": { "type": 1 },
            "message_snapshots": [{ "message": { "content": "the build is red", "attachments": [{ "filename": "log.txt", "url": "https://cdn.discordapp.com/log.txt" }] } }] });
        let h = heard(&forward, "1").unwrap();
        assert_eq!((h.text.as_str(), h.files.len()), ("(Forwarded) the build is red", 1));
    }

    #[test]
    fn a_close_code_tells_whether_to_go_on() {
        let mut resume = Resume { session: Some("s".into()), url: None, seq: Some(3) };
        assert!(closed(&mut resume, Some(4004)).is_err());
        assert!(closed(&mut resume, Some(4014)).is_err());
        assert!(closed(&mut resume, Some(1000)).is_ok() && resume.session.is_some());
        assert!(closed(&mut resume, Some(4009)).is_ok() && resume.session.is_none());
    }
}
