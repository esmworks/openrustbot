//! Slack through Socket Mode: the app-level token (`xapp-`) asks `apps.connections.open` for a WebSocket, Slack sends
//! the app's events over it, and each one is acknowledged by its `envelope_id`. The bot token (`xoxb-`) writes
//! messages. Slack closes the socket now and then (`disconnect`); the listener opens a new one.

use crate::App;
use i18n::{Key, Text};
use crate::chatapp::{Account, Attachment, CallError, Heard, Held, Kind, Link, Place, handle, load, nap, plain, set_error, show_outage};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

/// Slack pings about every 30 seconds; a socket silent for much longer is gone.
const IDLE: Duration = Duration::from_secs(150);

/// One Web API method; the token goes in the header, and no error keeps an address.
async fn call(app: &App, method: &str, token: &str, form: &[(&str, &str)]) -> Result<Value, CallError> {
    let response = app
        .http
        .post(format!("{}/{method}", app.chatapps.base(Kind::Slack)))
        .bearer_auth(token)
        .timeout(Duration::from_secs(20))
        .form(form)
        .send()
        .await
        .map_err(plain)?;
    if response.status().as_u16() == 429 {
        let after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(5);
        return Err(CallError::Wait(after.clamp(1, 60)));
    }
    let v: Value = response.json().await.map_err(plain)?;
    if v.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(v);
    }
    let why = v.get("error").and_then(Value::as_str).unwrap_or("Slack gave no reason").to_owned();
    Err(match why.as_str() {
        "invalid_auth" | "not_authed" | "account_inactive" | "token_revoked" | "token_expired" | "invalid_token" => CallError::Gone(why),
        "ratelimited" => CallError::Wait(5),
        _ => CallError::Other(why),
    })
}

/// A Slack message taken into a chat and marked as seen: where it is, and the nonce it was saved under.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Marked {
    channel: String,
    ts: String,
    nonce: String,
}

/// Marks a Slack message taken into `chat` with 👀, as a person sees their message was taken; the mark becomes ✅ or ❌
/// when a turn that took it answers. The app may lack the `reactions:write` permission, so the marks are a courtesy and
/// their failure is only logged.
pub(crate) async fn seen(app: &App, link: &Link, chat: &str, nonce: &str, channel: &str, ts: &str) {
    if link.kind != Kind::Slack {
        return;
    }
    if let Err(e) = call(app, "reactions.add", &link.token, &[("channel", channel), ("timestamp", ts), ("name", "eyes")]).await {
        tracing::debug!(bot = link.bot, "cannot mark a Slack message as seen: {e}");
        return;
    }
    let marked = Marked { channel: channel.to_owned(), ts: ts.to_owned(), nonce: nonce.to_owned() };
    let mut all = app.chatapps.reacted.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let list = all.entry(chat.to_owned()).or_default();
    // One sent into a running turn is answered with it, and no turn says it took it: the oldest go past a few.
    if list.len() >= MARKED_MAX {
        list.remove(0);
    }
    list.push(marked);
}

/// The most messages of a chat kept marked as seen.
const MARKED_MAX: usize = 20;

/// Turns the 👀 on the messages `turn` took into ✅, or ❌ when the turn failed. A message written while it ran waits for
/// the turn that takes it: messages the person wrote one after another are answered together or one by one.
pub(crate) async fn answered(app: &App, chat: &str, turn: Option<&str>, failed: bool) {
    let Some(turn) = turn else { return };
    let marked = app.chatapps.reacted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).cloned().unwrap_or_default();
    if marked.is_empty() {
        return;
    }
    let mut done = Vec::new();
    for m in marked {
        if took(app, chat, turn, &m.nonce).await {
            done.push(m);
        }
    }
    if done.is_empty() {
        return;
    }
    {
        let mut all = app.chatapps.reacted.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(list) = all.get_mut(chat) {
            list.retain(|m| !done.contains(m));
            if list.is_empty() {
                all.remove(chat);
            }
        }
    }
    let Some(route) = crate::chatapp_out::route_of(app, chat).await else { return };
    let token = &route.link.token;
    let mark = if failed { "x" } else { "white_check_mark" };
    for m in &done {
        let _ = call(app, "reactions.remove", token, &[("channel", &m.channel), ("timestamp", &m.ts), ("name", "eyes")]).await;
        if let Err(e) = call(app, "reactions.add", token, &[("channel", &m.channel), ("timestamp", &m.ts), ("name", mark)]).await {
            tracing::debug!(bot = route.link.bot, "cannot mark a Slack message as answered: {e}");
        }
    }
}

/// Whether `turn` of `chat` took the message saved under `nonce`: the newest message it took (`took_through`) is that
/// one or one saved after it.
async fn took(app: &App, chat: &str, turn: &str, nonce: &str) -> bool {
    sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM turns t
           JOIN messages asked ON asked.chat = t.chat AND asked.client_nonce = ?3
           JOIN messages through ON through.id = t.took_through
         WHERE t.id = ?1 AND t.chat = ?2
           AND (through.created_at > asked.created_at OR (through.created_at = asked.created_at AND through.rowid >= asked.rowid))
         LIMIT 1",
    )
    .bind(turn)
    .bind(chat)
    .bind(nonce)
    .fetch_optional(&app.hub.read)
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(chat, "cannot read which messages a turn took: {e:#}");
        None
    })
    .is_some()
}

/// While a turn answers in Slack, which has no "typing" sign for a bot, a line says the bot works, with a button that
/// stops it; the line goes when the answer comes.
pub(crate) async fn working(app: &App, link: &Link, chat: &str, channel: &str, thread: Option<&str>) {
    let locale = app.locale_of(&link.person);
    let words = Text::from(Key::ChatAppWorking).render(locale);
    let stop = Text::from(Key::ChatAppStop).render(locale);
    let blocks = serde_json::json!([
        { "type": "section", "text": { "type": "plain_text", "text": words } },
        { "type": "actions", "elements": [{ "type": "button", "action_id": STOP_ACTION, "value": chat, "style": "danger", "text": { "type": "plain_text", "text": stop } }] }
    ])
    .to_string();
    let mut form = vec![("channel", channel), ("text", words.as_str()), ("blocks", blocks.as_str())];
    if let Some(thread) = thread {
        form.push(("thread_ts", thread));
    }
    match call(app, "chat.postMessage", &link.token, &form).await {
        Ok(posted) => {
            if let Some(ts) = posted.get("ts").and_then(Value::as_str) {
                app.chatapps.working.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned(), (channel.to_owned(), ts.to_owned()));
            }
        }
        Err(e) => tracing::debug!(bot = link.bot, "cannot say in Slack that the bot works: {e}"),
    }
}

/// Takes away the "working" line of `chat`'s turn.
pub(crate) async fn done_working(app: &App, chat: &str) {
    let Some((channel, ts)) = app.chatapps.working.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat) else { return };
    let Some(route) = crate::chatapp_out::route_of(app, chat).await else { return };
    if let Err(e) = call(app, "chat.delete", &route.link.token, &[("channel", &channel), ("ts", &ts)]).await {
        tracing::debug!(bot = route.link.bot, "cannot take away the Slack working line: {e}");
    }
}

/// The stop button's action.
const STOP_ACTION: &str = "stop";

/// A press of a "working" line's stop button: the paired account's stops the turn of the chat it names, when that
/// chat writes to this link.
async fn pressed(app: &Arc<App>, link: &Link, payload: &Value) {
    if payload.get("type").and_then(Value::as_str) != Some("block_actions") {
        return;
    }
    // The link as it is now: it may have been paired since the socket opened.
    let Ok(Some(link)) = load(app, &link.bot, Kind::Slack).await else { return };
    let user = payload.pointer("/user/id").and_then(Value::as_str);
    if user.is_none() || user != link.paired_user.as_deref() {
        return;
    }
    let Some(actions) = payload.get("actions").and_then(Value::as_array) else { return };
    for action in actions {
        if action.get("action_id").and_then(Value::as_str) != Some(STOP_ACTION) {
            continue;
        }
        let Some(chat) = action.get("value").and_then(Value::as_str) else { continue };
        if crate::chatapp_out::route_of(app, chat).await.is_some_and(|r| r.link.bot == link.bot && r.link.kind == Kind::Slack) {
            crate::person_goal::stopped(app, chat).await;
            app.runners.stop(chat).await;
        }
    }
}

/// Checks both tokens and names the bot user they belong to.
pub(crate) async fn probe(app: &App, token: &str, app_token: &str) -> Result<Account, CallError> {
    let who = call(app, "auth.test", token, &[]).await?;
    call(app, "apps.connections.open", app_token, &[]).await.map_err(|e| match e {
        CallError::Gone(why) => CallError::Gone(format!("the app-level token: {why}")),
        other => other,
    })?;
    let user = who.get("user_id").and_then(Value::as_str).ok_or_else(|| CallError::Other("Slack named no bot user".into()))?;
    let team = who.get("team_id").and_then(Value::as_str).unwrap_or_default();
    let user_name = who.get("user").and_then(Value::as_str).unwrap_or(user);
    let name = match who.get("team").and_then(Value::as_str) {
        Some(t) => format!("{user_name} ({t})"),
        None => user_name.to_owned(),
    };
    Ok(Account { id: format!("{team}/{user}"), name })
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Words to a channel; in a thread when `thread` names one.
pub(crate) async fn say(app: &App, token: &str, channel: &str, thread: Option<&str>, text: &str) -> Result<(), CallError> {
    post(app, token, channel, thread, text).await.map(|_| ())
}

/// [`say`], giving the message's time, which is its id on Slack.
pub(crate) async fn post(app: &App, token: &str, channel: &str, thread: Option<&str>, text: &str) -> Result<Option<String>, CallError> {
    // Slack reads `&`, `<` and `>` in a text as markup (`<!channel>` calls everyone); the bot's Markdown goes as
    // Slack's own marks, with those sent as their entities.
    let text = crate::slack_text::mrkdwn(text);
    let mut form = vec![("channel", channel), ("text", text.as_str()), ("unfurl_links", "false"), ("unfurl_media", "false")];
    if let Some(ts) = thread {
        form.push(("thread_ts", ts));
    }
    call(app, "chat.postMessage", token, &form).await.map(|v| v.get("ts").and_then(Value::as_str).map(str::to_owned))
}

/// New words for a message the bot posted. Slack lets a bot's token change only the bot's own messages.
pub(crate) async fn edit(app: &App, token: &str, channel: &str, ts: &str, text: &str) -> Result<(), CallError> {
    let text = crate::slack_text::mrkdwn(text);
    call(app, "chat.update", token, &[("channel", channel), ("ts", ts), ("text", &text)]).await.map(|_| ())
}

/// Takes away a message the bot posted. Slack lets a bot's token delete only the bot's own messages.
pub(crate) async fn take_back(app: &App, token: &str, channel: &str, ts: &str) -> Result<(), CallError> {
    call(app, "chat.delete", token, &[("channel", channel), ("ts", ts)]).await.map(|_| ())
}

/// A file to a channel (in a thread when `thread` names one): Slack gives an address to put its bytes at, then
/// shares what was put there.
pub(crate) async fn upload(app: &App, token: &str, channel: &str, thread: Option<&str>, name: &str, bytes: &[u8]) -> Result<(), CallError> {
    let length = bytes.len().to_string();
    let slot = call(app, "files.getUploadURLExternal", token, &[("filename", name), ("length", &length)]).await?;
    let (Some(url), Some(id)) = (slot.get("upload_url").and_then(Value::as_str), slot.get("file_id").and_then(Value::as_str)) else {
        return Err(CallError::Other("Slack gave no upload address".into()));
    };
    if !upload_host_ok(app, url) {
        return Err(CallError::Other("Slack's upload address is not on Slack".into()));
    }
    let put = app.http.post(url).timeout(Duration::from_secs(120)).body(bytes.to_vec()).send().await.map_err(plain)?;
    if !put.status().is_success() {
        return Err(CallError::Other(format!("Slack's upload answered {}", put.status())));
    }
    let files = serde_json::json!([{ "id": id, "title": name }]).to_string();
    let mut form = vec![("files", files.as_str()), ("channel_id", channel)];
    if let Some(ts) = thread {
        form.push(("thread_ts", ts));
    }
    call(app, "files.completeUploadExternal", token, &form).await.map(|_| ())
}

/// Whether Slack's upload address is Slack's own (or the one tests point Slack at).
fn upload_host_ok(app: &App, url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    let Some(host) = u.host_str() else { return false };
    let test = url::Url::parse(&app.chatapps.base(Kind::Slack)).ok().and_then(|b| b.host_str().map(str::to_owned));
    test.as_deref() == Some(host) || (u.scheme() == "https" && (host == "slack.com" || host.ends_with(".slack.com")))
}

/// A channel's name as Slack shows it (`#general`), when the app may read it (`channels:read`, `groups:read`).
pub(crate) async fn channel_name(app: &App, token: &str, channel: &str) -> Option<String> {
    let v = call(app, "conversations.info", token, &[("channel", channel)]).await.ok()?;
    let c = v.get("channel")?;
    if c.get("is_mpim").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    c.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(|n| format!("#{n}"))
}

/// A person's name, when the app may read it (`users:read`); their id otherwise.
pub(crate) async fn user_name(app: &App, token: &str, user: &str) -> String {
    let named = match call(app, "users.info", token, &[("user", user)]).await {
        Ok(v) => ["display_name", "real_name"].iter().filter_map(|k| v.pointer("/user/profile")?.get(*k)?.as_str()).find(|s| !s.is_empty()).map(str::to_owned),
        Err(_) => None,
    };
    named.unwrap_or_else(|| user.to_owned())
}

/// A socket that stayed open this long counts as healthy.
const HEALTHY: std::time::Duration = std::time::Duration::from_secs(60);
/// The longest wait, in seconds, between sockets that keep closing soon after they open.
const SHORT_LIVED_MAX: u64 = 300;

/// The most events read off the socket and waiting to be taken; past it one is left unacknowledged, for Slack to send
/// again.
const WAITING_MAX: usize = 256;
/// The events of the last sockets remembered, so one Slack sends again while it waits to be taken is not taken twice.
const EVENTS_KEPT: usize = 500;

pub(crate) async fn run(app: Arc<App>, bot: String) {
    let mut stopping = app.stopping.subscribe();
    let mut backoff = 1;
    let mut unreached = 0;
    // Events are taken one after another apart from the socket, which goes on reading and acknowledging: a message
    // whose files take long to download holds up no other, and Slack does not send them all again.
    let (work, inbox) = tokio::sync::mpsc::channel(WAITING_MAX);
    let (done, mut acks) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(take_in_turn(app.clone(), inbox, done));
    let mut events = std::collections::VecDeque::new();
    let mut socket = 0;
    loop {
        if *stopping.borrow() {
            return;
        }
        let link = match load(&app, &bot, Kind::Slack).await {
            Ok(Some(link)) => Arc::new(link),
            // Disconnected, or the bot deleted.
            Ok(None) => return,
            // The database busy for a moment: read again, rather than stop listening until the server restarts.
            Err(e) => {
                tracing::warn!(bot, "cannot read the Slack link, reading again: {e:#}");
                backoff = (backoff * 2).min(60);
                if nap(&mut stopping, backoff).await {
                    return;
                }
                continue;
            }
        };
        socket += 1;
        let began = std::time::Instant::now();
        let wait = match session(&app, &link, Socket { id: socket, work: &work, acks: &mut acks, events: &mut events }, &mut stopping).await {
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
                tracing::warn!(bot, "Slack refused the app's token: {why}");
                set_error(&app, &bot, Kind::Slack, Some(&format!("Slack refused the token: {why}"))).await;
                return;
            }
            Err(CallError::Wait(s)) => s,
            Err(CallError::Other(why)) => {
                tracing::debug!(bot, "cannot reach Slack: {why}");
                unreached += 1;
                show_outage(&app, &link, unreached, &why).await;
                backoff = (backoff * 2).min(60);
                backoff
            }
        };
        if nap(&mut stopping, wait).await {
            return;
        }
    }
}

/// What a socket shares with the listener: its number, where its events go to be taken, the acknowledgements of those
/// taken, and the events of the last sockets.
struct Socket<'a> {
    id: u64,
    work: &'a tokio::sync::mpsc::Sender<Taken>,
    acks: &'a mut tokio::sync::mpsc::UnboundedReceiver<(u64, String)>,
    events: &'a mut std::collections::VecDeque<String>,
}

/// An event read off a socket, to be taken: the socket's number and the envelope to acknowledge once it is.
struct Taken {
    socket: u64,
    envelope: Option<String>,
    event: Value,
    link: Arc<Link>,
    /// The app's own `bot_id`, when Slack said it: a post of the app's own is never offered to its routines.
    own_app: Option<String>,
}

/// One socket, until Slack closes it or the server stops.
async fn session(app: &Arc<App>, link: &Arc<Link>, socket: Socket<'_>, stopping: &mut tokio::sync::watch::Receiver<bool>) -> Result<(), CallError> {
    let opened = call(app, "apps.connections.open", link.app_token.as_deref().unwrap_or_default(), &[]).await?;
    let url = opened.get("url").and_then(Value::as_str).ok_or_else(|| CallError::Other("Slack gave no socket address".into()))?;
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.map_err(|e| CallError::Other(crate::chatapp_outage::socket_failed(e)))?;
    let mut had_error = link.error.is_some();
    let own_app = call(app, "auth.test", &link.token, &[]).await.ok().and_then(|v| v.get("bot_id").and_then(Value::as_str).map(str::to_owned));
    loop {
        enum Next {
            Frame(Result<Option<Result<Message, tokio_tungstenite::tungstenite::Error>>, tokio::time::error::Elapsed>),
            Taken(String),
        }
        let next = tokio::select! {
            frame = tokio::time::timeout(IDLE, ws.next()) => Next::Frame(frame),
            Some((from, envelope)) = socket.acks.recv() => {
                // One read off an earlier socket is sent again on this one.
                if from != socket.id {
                    continue;
                }
                Next::Taken(envelope)
            }
            _ = crate::stopped(stopping) => return Ok(()),
        };
        let frame = match next {
            Next::Taken(envelope) => {
                // Acknowledged once taken: an event cut short by a stop is sent again, and its nonce keeps it from
                // starting a second turn.
                if !ack(&mut ws, &envelope).await {
                    return Ok(());
                }
                continue;
            }
            Next::Frame(frame) => frame,
        };
        let Ok(Some(Ok(frame))) = frame else { return Ok(()) };
        let text = match frame {
            Message::Text(t) => t,
            Message::Close(_) => return Ok(()),
            _ => continue,
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let envelope = v.get("envelope_id").and_then(Value::as_str).map(str::to_owned);
        match v.get("type").and_then(Value::as_str) {
            Some("hello") => {
                if had_error {
                    had_error = false;
                    set_error(app, &link.bot, Kind::Slack, None).await;
                }
            }
            Some("disconnect") => return Ok(()),
            Some("events_api" | "interactive") => {
                // Sent again while it waited or after it was taken: it is acknowledged now and not taken again.
                let event_id = v.pointer("/payload/event_id").and_then(Value::as_str).map(str::to_owned);
                if event_id.as_ref().is_some_and(|id| socket.events.contains(id)) {
                    if let Some(envelope) = &envelope
                        && !ack(&mut ws, envelope).await
                    {
                        return Ok(());
                    }
                    continue;
                }
                match socket.work.try_send(Taken { socket: socket.id, envelope, event: v, link: link.clone(), own_app: own_app.clone() }) {
                    Ok(()) => {
                        if let Some(id) = event_id {
                            if socket.events.len() >= EVENTS_KEPT {
                                socket.events.pop_front();
                            }
                            socket.events.push_back(id);
                        }
                    }
                    // Left unacknowledged: Slack sends it again.
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => tracing::warn!(bot = link.bot, "too many Slack events wait to be taken"),
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return Ok(()),
                }
            }
            _ => {
                if let Some(envelope) = &envelope
                    && !ack(&mut ws, envelope).await
                {
                    return Ok(());
                }
            }
        }
    }
}

/// Tells Slack the envelope was taken; false when the socket is gone.
async fn ack<S: futures_util::Sink<Message> + Unpin>(ws: &mut S, envelope: &str) -> bool {
    ws.send(Message::text(serde_json::json!({ "envelope_id": envelope }).to_string())).await.is_ok()
}

/// Takes the events read off the sockets, one after another, and hands back the envelope of each once it is taken.
async fn take_in_turn(app: Arc<App>, mut inbox: tokio::sync::mpsc::Receiver<Taken>, done: tokio::sync::mpsc::UnboundedSender<(u64, String)>) {
    // Slack sends a mention in a channel twice, as `app_mention` and as the channel's line: the second is left, so
    // its files are not downloaded again (its nonce would start no second turn anyway).
    let mut seen: std::collections::VecDeque<(String, String)> = std::collections::VecDeque::new();
    while let Some(t) = inbox.recv().await {
        take(&app, &t.link, &t.event, t.own_app.as_deref(), &mut seen).await;
        if let Some(envelope) = t.envelope {
            let _ = done.send((t.socket, envelope));
        }
    }
}

/// One event: a press of a button, a channel's message or reaction for the routines, a message to the bot.
async fn take(app: &Arc<App>, link: &Link, v: &Value, own_app: Option<&str>, seen: &mut std::collections::VecDeque<(String, String)>) {
    if v.get("type").and_then(Value::as_str) == Some("interactive") {
        pressed(app, link, v.get("payload").unwrap_or(&Value::Null)).await;
        return;
    }
    let event = v.pointer("/payload/event").unwrap_or(&Value::Null);
    if let Some(post) = channel_post(event, bot_user(link), own_app) {
        offer_to_routines(app, link, &post).await;
    }
    if let Some(r) = channel_reaction(event, bot_user(link)) {
        offer_reaction(app, link, &r).await;
    }
    if let Some(heard) = heard(event, bot_user(link))
        && first_time(seen, &heard)
        && let Err(e) = handle(app, &link.bot, Kind::Slack, &heard).await
    {
        tracing::warn!(bot = link.bot, "cannot take a Slack message: {e:#}");
    }
}

/// Whether this message was not taken yet; the last hundred are remembered.
fn first_time(seen: &mut std::collections::VecDeque<(String, String)>, heard: &Heard) -> bool {
    let key = (heard.channel.clone(), heard.id.clone());
    if seen.contains(&key) {
        return false;
    }
    if seen.len() >= 100 {
        seen.pop_front();
    }
    seen.push_back(key);
    true
}

/// The bot user's id, from the link's `team/user`.
fn bot_user(link: &Link) -> &str {
    link.account_id.rsplit('/').next().unwrap_or_default()
}

/// A message in a channel or private channel as a routine's Slack trigger reads it.
struct ChannelPost {
    channel: String,
    ts: String,
    /// The person or app user who wrote it; none for a post of an incoming webhook or a legacy integration, which
    /// names itself in `name`.
    user: Option<String>,
    name: String,
    text: String,
    /// Another app wrote it, not a person.
    by_app: bool,
}

/// A top-level message of a channel the app is in (a reply in a thread only when it is also sent to the channel),
/// from anyone but the app itself; other apps' messages count, as a routine may watch a channel they post in, those
/// of an incoming webhook (`bot_message`, with no user) too.
fn channel_post(event: &Value, bot: &str, own_app: Option<&str>) -> Option<ChannelPost> {
    if event["type"].as_str()? != "message" || !matches!(event["channel_type"].as_str(), Some("channel" | "group")) {
        return None;
    }
    let subtype = event["subtype"].as_str();
    if !matches!(subtype, None | Some("file_share" | "thread_broadcast" | "bot_message")) {
        return None;
    }
    let ts = event["ts"].as_str()?;
    let alone = event["thread_ts"].as_str().is_none_or(|t| t == ts) || subtype == Some("thread_broadcast");
    let user = event["user"].as_str();
    if !alone || user == Some(bot) || (own_app.is_some() && event["bot_id"].as_str() == own_app) {
        return None;
    }
    // A webhook's post names itself; one with neither a user nor an app is nobody's.
    let name = match user {
        Some(u) => u.to_owned(),
        None => event["username"].as_str().filter(|n| !n.trim().is_empty()).or(event["bot_id"].as_str())?.to_owned(),
    };
    Some(ChannelPost {
        channel: event["channel"].as_str()?.to_owned(),
        ts: ts.to_owned(),
        user: user.map(str::to_owned),
        name,
        text: plain_text(&post_words(event), bot),
        by_app: !event["bot_id"].is_null() || subtype == Some("bot_message"),
    })
}

/// A post's words: its text, else the fallback words of its attachments, where an app's alert often has them.
fn post_words(event: &Value) -> String {
    let text = event["text"].as_str().unwrap_or_default();
    if !text.trim().is_empty() {
        return text.to_owned();
    }
    event["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["fallback"].as_str().or(a["text"].as_str()).filter(|t| !t.trim().is_empty()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Gives the message to the routines of the paired person that watch its channel; the sender is named only then.
async fn offer_to_routines(app: &Arc<App>, link: &Link, post: &ChannelPost) {
    let routines = crate::routine_triggers::for_slack(app, &link.person, &post.channel).await;
    if routines.is_empty() {
        return;
    }
    // The socket's own copy of the link may be older than the pairing.
    let Ok(Some(now)) = load(app, &link.bot, Kind::Slack).await else { return };
    if now.paired_user.is_none() {
        return;
    }
    let from = match &post.user {
        Some(user) => user_name(app, &link.token, user).await,
        None => post.name.clone(),
    };
    crate::routine_triggers::slack_message(app, &routines, &crate::routine_triggers::SlackPost { channel: &post.channel, ts: &post.ts, from: &from, text: &post.text, by_app: post.by_app }).await;
}

/// A reaction someone added to a message of a channel or private channel, as a routine's Slack trigger reads it.
struct ChannelReaction {
    channel: String,
    ts: String,
    user: String,
    emoji: String,
}

/// A reaction added to a message of a channel or private channel, by anyone but the app itself.
fn channel_reaction(event: &Value, bot: &str) -> Option<ChannelReaction> {
    if event["type"].as_str()? != "reaction_added" || event.pointer("/item/type")?.as_str()? != "message" {
        return None;
    }
    let user = event["user"].as_str()?;
    let channel = event.pointer("/item/channel")?.as_str()?;
    if user == bot || !channel.starts_with(['C', 'G']) {
        return None;
    }
    Some(ChannelReaction {
        channel: channel.to_owned(),
        ts: event.pointer("/item/ts")?.as_str()?.to_owned(),
        user: user.to_owned(),
        emoji: event["reaction"].as_str()?.to_owned(),
    })
}

/// Gives the reaction to the paired person's routines that watch its channel's reactions, with the message reacted to
/// when the app may read it.
async fn offer_reaction(app: &Arc<App>, link: &Link, r: &ChannelReaction) {
    let routines: Vec<_> = crate::routine_triggers::for_slack(app, &link.person, &r.channel)
        .await
        .into_iter()
        .filter(|(_, rt)| rt.settings.slack.as_ref().is_some_and(|t| t.reactions))
        .collect();
    if routines.is_empty() {
        return;
    }
    let Ok(Some(now)) = load(app, &link.bot, Kind::Slack).await else { return };
    if now.paired_user.is_none() {
        return;
    }
    let from = user_name(app, &link.token, &r.user).await;
    let form = [("channel", r.channel.as_str()), ("latest", r.ts.as_str()), ("oldest", r.ts.as_str()), ("inclusive", "true"), ("limit", "1")];
    let text = match call(app, "conversations.history", &link.token, &form).await {
        Ok(v) => v
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|m| m.iter().find(|m| m["ts"].as_str() == Some(r.ts.as_str())))
            .and_then(|m| m["text"].as_str())
            .map(|t| plain_text(t, bot_user(link)))
            .unwrap_or_default(),
        Err(_) => String::new(),
    };
    let reaction = crate::routine_triggers::SlackReaction { channel: &r.channel, ts: &r.ts, from: &from, user: &r.user, emoji: &r.emoji, text: &text };
    crate::routine_triggers::slack_reaction(app, &routines, &reaction).await;
}

/// A person's message to the app: a direct message, or a line of a channel, private channel or group DM the app is
/// in (`app_mention` or `message`). Nothing for bots' messages (the app's own too), edits and everything else.
fn heard(event: &Value, bot: &str) -> Option<Heard> {
    let kind = event["type"].as_str()?;
    if !matches!(kind, "message" | "app_mention") || !event["bot_id"].is_null() {
        return None;
    }
    if !matches!(event["subtype"].as_str(), None | Some("file_share" | "thread_broadcast")) {
        return None;
    }
    let user = event["user"].as_str()?;
    if user == bot {
        return None;
    }
    let raw = event["text"].as_str().unwrap_or_default();
    let direct = kind == "message" && event["channel_type"].as_str() == Some("im");
    // An `app_mention` has no `channel_type`; a direct message is never one.
    if kind == "message" && !direct && !matches!(event["channel_type"].as_str(), Some("channel" | "group" | "mpim")) {
        return None;
    }
    let ts = event["ts"].as_str()?;
    let place = (!direct).then(|| {
        let mention = format!("<@{bot}");
        Place {
            root: event["thread_ts"].as_str().unwrap_or(ts).to_owned(),
            called: kind == "app_mention" || raw.contains(&mention),
            to_someone_else: raw.trim_start().starts_with("<@") && !raw.trim_start().starts_with(&mention),
            name: None,
        }
    });
    let files = event["files"].as_array().map(|list| list.iter().filter_map(attachment).collect()).unwrap_or_default();
    Some(Heard {
        user: user.to_owned(),
        user_name: None,
        channel: event["channel"].as_str()?.to_owned(),
        id: ts.to_owned(),
        text: plain_text(raw, bot),
        has_media: false,
        files,
        service_url: None,
        place,
        quoted: None,
    })
}

/// The messages of a thread before `before`, oldest first, as (writer, words): what was said there before the bot was
/// called into it. The last [`THREAD_BEFORE`] of them: Slack gives a thread from its start, page by page.
pub(crate) async fn thread_before(app: &App, link: &Link, channel: &str, root: &str, before: &str) -> Vec<(String, String)> {
    let mut last: std::collections::VecDeque<Value> = std::collections::VecDeque::new();
    let mut taken: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut cursor = String::new();
    for _ in 0..THREAD_PAGES {
        let mut form = vec![("channel", channel), ("ts", root), ("latest", before), ("inclusive", "false"), ("limit", THREAD_PAGE)];
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let got = match call(app, "conversations.replies", &link.token, &form).await {
            Ok(v) => v,
            Err(e) => {
                tracing::debug!(bot = link.bot, "cannot read a Slack thread: {e}");
                break;
            }
        };
        for m in got.get("messages").and_then(Value::as_array).into_iter().flatten() {
            let (Some(ts), Some(text)) = (m.get("ts").and_then(Value::as_str), m.get("text").and_then(Value::as_str)) else { continue };
            // The thread's first message may come again with each page.
            if ts >= before || text.trim().is_empty() || !taken.insert(ts.to_owned()) {
                continue;
            }
            if last.len() >= THREAD_BEFORE {
                last.pop_front();
            }
            last.push_back(m.clone());
        }
        cursor = got.pointer("/response_metadata/next_cursor").and_then(Value::as_str).unwrap_or_default().to_owned();
        if cursor.is_empty() {
            break;
        }
    }
    let bot = bot_user(link);
    let mut names: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for m in &last {
        let text = m.get("text").and_then(Value::as_str).unwrap_or_default();
        let who = match m.get("user").and_then(Value::as_str) {
            Some(u) if u == bot => "the bot".to_owned(),
            Some(u) => match names.get(u) {
                Some(n) => n.clone(),
                None => {
                    let n = user_name(app, &link.token, u).await;
                    names.insert(u.to_owned(), n.clone());
                    n
                }
            },
            None => m.get("username").and_then(Value::as_str).unwrap_or("someone").to_owned(),
        };
        out.push((who, plain_text(text, bot)));
    }
    out
}

/// The latest messages of a channel, oldest first, as (writer, words); the bot's own name their id, so it can change
/// or take them back.
pub(crate) async fn history(app: &App, link: &Link, channel: &str, limit: u64) -> Result<Vec<(String, String)>, CallError> {
    let got = call(app, "conversations.history", &link.token, &[("channel", channel), ("limit", &limit.to_string())]).await?;
    let bot = bot_user(link);
    let mut names: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for m in got.get("messages").and_then(Value::as_array).into_iter().flatten() {
        let Some(text) = said(m, bot) else { continue };
        let who = match m.get("user").and_then(Value::as_str) {
            Some(u) if u == bot => match m.get("ts").and_then(Value::as_str) {
                Some(ts) => format!("the bot (message {ts})"),
                None => "the bot".to_owned(),
            },
            Some(u) => match names.get(u) {
                Some(n) => n.clone(),
                None => {
                    let n = user_name(app, &link.token, u).await;
                    names.insert(u.to_owned(), n.clone());
                    n
                }
            },
            None => m.get("username").and_then(Value::as_str).unwrap_or("someone").to_owned(),
        };
        out.push((who, text));
    }
    // Slack gives the newest first.
    out.reverse();
    Ok(out)
}

/// A message's words read back later, with the names of the files sent with it: a message of a file alone is not
/// nothing.
fn said(m: &Value, bot: &str) -> Option<String> {
    let mut out: Vec<String> = m.get("text").and_then(Value::as_str).map(|t| plain_text(t, bot)).filter(|t| !t.is_empty()).into_iter().collect();
    out.extend(m.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.get("name").or_else(|| f.get("title")).and_then(Value::as_str)).map(|n| format!("[file: {n}]")));
    (!out.is_empty()).then(|| out.join("\n"))
}

/// Messages of a thread given to a bot called into it.
const THREAD_BEFORE: usize = 20;
/// The messages Slack is asked for at once, and the most pages read of a thread: a thread longer than that is read
/// from its start up to there.
const THREAD_PAGE: &str = "200";
const THREAD_PAGES: usize = 10;

/// The file Slack named by `id` and told nothing else of, as it does for one shared in a channel with another
/// workspace.
pub(crate) async fn file_named(app: &App, link: &Link, id: &str) -> Result<Attachment, String> {
    let got = call(app, "files.info", &link.token, &[("file", id)]).await.map_err(|e| e.to_string())?;
    got.get("file").and_then(attachment).ok_or_else(|| "Slack does not hold the file".to_owned())
}

/// A file shared in a message, unless it is one Slack does not hold (an external or deleted file).
fn attachment(f: &Value) -> Option<Attachment> {
    if matches!(f["mode"].as_str(), Some("external" | "tombstone" | "hidden_by_limit")) {
        return None;
    }
    let given = f["name"].as_str().or(f["title"].as_str()).unwrap_or("file");
    let mime = f["mimetype"].as_str();
    // A voice clip is named so that the message carries its words, which the person's speech-to-text model reads.
    let clip = f["subtype"].as_str() == Some("slack_audio") || (given.starts_with("audio_message") && mime.is_some_and(|m| m.starts_with("audio/")));
    let name = if clip { crate::transcribe::voice_name(f["id"].as_str().unwrap_or("clip"), mime, given) } else { given.to_owned() };
    Some(Attachment {
        name,
        mime: mime.map(str::to_owned),
        size: f["size"].as_u64(),
        held: match f["url_private_download"].as_str().or(f["url_private"].as_str()) {
            Some(url) => Held::At(url.to_owned()),
            None => Held::Ask(f["id"].as_str()?.to_owned()),
        },
    })
}

/// Slack's markup as plain words: the bot's own mention goes, other people and channels keep their names or ids,
/// links their address, and Slack's escapes are undone.
fn plain_text(raw: &str, bot: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('>') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let inner = &after[..close];
        let (target, label) = match inner.split_once('|') {
            Some((t, l)) => (t, Some(l)),
            None => (inner, None),
        };
        // A label may carry its own mark already (a user group's is "@design").
        if let Some(id) = target.strip_prefix('@') {
            if id != bot {
                out.push('@');
                out.push_str(label.unwrap_or(id).trim_start_matches('@'));
            }
        } else if let Some(id) = target.strip_prefix('#') {
            out.push('#');
            out.push_str(label.unwrap_or(id).trim_start_matches('#'));
        } else if let Some(special) = target.strip_prefix('!') {
            out.push('@');
            out.push_str(label.unwrap_or(special.split('^').next().unwrap_or(special)).trim_start_matches('@'));
        } else {
            // An address Slack made a link of shows its own words, "mailto:" and all, only when they differ.
            let shown = |t: &str| t.strip_prefix("mailto:").unwrap_or(t).to_owned();
            match label {
                Some(l) if shown(l) != shown(target) => {
                    out.push_str(l);
                    out.push_str(" (");
                    out.push_str(target);
                    out.push(')');
                }
                Some(l) => out.push_str(l),
                None => out.push_str(target),
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    unescaped(out.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_peoples_words_are_read() {
        let e = json!({ "type": "message", "channel_type": "im", "user": "U1", "channel": "D1", "ts": "1.2", "text": "a &lt; b" });
        let dm = heard(&e, "UB").unwrap();
        assert_eq!((dm.text.as_str(), dm.channel.as_str(), dm.place.is_none()), ("a < b", "D1", true));
        assert!(heard(&json!({ "type": "message", "channel_type": "im", "bot_id": "B1", "user": "U1", "channel": "D1", "ts": "1", "text": "x" }), "UB").is_none());
        assert!(heard(&json!({ "type": "message", "subtype": "message_changed", "channel_type": "im", "channel": "D1", "ts": "1" }), "UB").is_none());
        assert!(heard(&json!({ "type": "message", "channel_type": "im", "user": "UB", "channel": "D1", "ts": "1", "text": "x" }), "UB").is_none(), "the app's own");
        assert!(heard(&json!({ "type": "reaction_added", "user": "U1" }), "UB").is_none());
        assert_eq!(crate::slack_text::mrkdwn("<!channel> & co"), "&lt;!channel&gt; &amp; co");
    }

    #[test]
    fn a_channel_line_knows_its_thread_and_whether_it_calls_the_bot() {
        let mention = json!({ "type": "app_mention", "user": "U1", "channel": "C1", "ts": "5.1", "text": "<@UB> sum up <#C2|ops>" });
        let h = heard(&mention, "UB").unwrap();
        let p = h.place.unwrap();
        assert_eq!((p.root.as_str(), p.called, p.to_someone_else), ("5.1", true, false));
        assert_eq!(h.text, "sum up #ops");
        let reply = json!({ "type": "message", "channel_type": "channel", "user": "U1", "channel": "C1", "ts": "5.3", "thread_ts": "5.1", "text": "and the rest?" });
        let p = heard(&reply, "UB").unwrap().place.unwrap();
        assert_eq!((p.root.as_str(), p.called, p.to_someone_else), ("5.1", false, false));
        let other = json!({ "type": "message", "channel_type": "group", "user": "U1", "channel": "G1", "ts": "6", "thread_ts": "5.1", "text": "<@U2> you?" });
        assert!(heard(&other, "UB").unwrap().place.unwrap().to_someone_else);
        assert!(heard(&json!({ "type": "message", "channel_type": "app_home", "user": "U1", "channel": "D1", "ts": "1", "text": "x" }), "UB").is_none());
    }

    #[test]
    fn markup_becomes_plain_words() {
        assert_eq!(plain_text("<@UB>  hi <@U2|ada>, see <https://x.io|docs> and <https://y.io> <!here>", "UB"), "hi @ada, see docs (https://x.io) and https://y.io @here");
        assert_eq!(plain_text("a &lt;b&gt; &amp; <@UB>", "UB"), "a <b> &");
        assert_eq!(plain_text("open < only", "UB"), "open < only");
        assert_eq!(plain_text("<!subteam^S1|@design> and <mailto:a@b.com|a@b.com>", "UB"), "@design and a@b.com");
        assert_eq!(said(&json!({ "text": "", "files": [{ "name": "q3.pdf" }] }), "UB").as_deref(), Some("[file: q3.pdf]"));
        assert_eq!(said(&json!({ "text": " " }), "UB"), None);
    }

    #[test]
    fn files_slack_does_not_hold_are_left() {
        let f = json!({ "name": "a.pdf", "mimetype": "application/pdf", "size": 3, "url_private_download": "https://files.slack.com/a" });
        assert_eq!(attachment(&f).unwrap().held, Held::At("https://files.slack.com/a".into()));
        assert!(attachment(&json!({ "name": "x", "mode": "external", "url_private": "https://x" })).is_none());
        assert!(attachment(&json!({ "name": "x" })).is_none());
        assert!(attachment(&json!({ "id": "F1", "mode": "tombstone" })).is_none());
        // One only named is asked for.
        let named = json!({ "id": "F1", "mode": "file_access", "file_access": "check_file_info", "created": 0, "user": "" });
        assert_eq!(attachment(&named).unwrap().held, Held::Ask("F1".into()));
    }

    #[test]
    fn a_voice_clip_is_named_as_a_voice_note() {
        let clip = json!({ "id": "F9", "name": "audio_message.m4a", "subtype": "slack_audio", "mimetype": "audio/mp4", "url_private": "https://files.slack.com/c" });
        assert_eq!(attachment(&clip).unwrap().name, "voice-F9.m4a");
        let by_name = json!({ "id": "F8", "name": "audio_message.webm", "mimetype": "audio/webm", "url_private": "https://files.slack.com/c" });
        assert_eq!(attachment(&by_name).unwrap().name, "voice-F8.webm");
        // An audio file someone shared on purpose, or a file that only has the clip's name, stays as it is.
        let song = json!({ "id": "F7", "name": "song.mp3", "mimetype": "audio/mpeg", "url_private": "https://files.slack.com/c" });
        assert_eq!(attachment(&song).unwrap().name, "song.mp3");
        let odd = json!({ "id": "F6", "name": "audio_message.pdf", "mimetype": "application/pdf", "url_private": "https://files.slack.com/c" });
        assert_eq!(attachment(&odd).unwrap().name, "audio_message.pdf");
    }
}
