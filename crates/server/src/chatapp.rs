//! Slack, Discord and Microsoft Teams: like Telegram, a bot's owner gives it an app's tokens and pairs their own
//! account; what that account writes to the app in a direct message becomes the owner's message in one chat of the
//! bot, and the bot's finished answers go back to that direct message. In a channel or group, a message of that
//! account that mentions the bot starts a conversation of its own there (`chatapp_in.rs`); files sent with a message
//! reach the bot as files, and the bot's files go back as files where the platform takes them (`chatapp_out.rs`).
//!
//! Slack and Discord need no public address: Socket Mode and the Gateway are WebSockets the server opens. One task
//! listens per connected app (`slack.rs`, `discord.rs`). Teams only calls a public HTTPS address (`teams.rs`), so it
//! has no listener: its messages arrive at `POST /api/teams/{bot}/messages`. One more task follows the hub's events
//! and sends the answers, a note when the bot waits on a card and, where the platform has one, the "typing" sign
//! (`chatapp_out.rs`).
//!
//! A pairing is a single-use code the owner sends the app as `pair <code>`; it is shown on the bot's page. A message
//! takes the same path as one from the app (`api::deliver`), with the platform's own message id as the nonce, so a
//! message read twice (Slack retries, Discord replays after a reconnect) starts no second turn. An answer is sent
//! once: the link keeps the time of the last one sent, which also carries over a restart.
//!
//! Tokens are sent in headers and never logged or kept in an error.

use crate::App;
use crate::api::{Failure, bad};
use anyhow::Context;
use i18n::{Key, Text};
use protocol::{ChatAppLink, ConnectChatApp, Person};
use sqlx::Row;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::task::AbortHandle;

/// How long a pairing code stays valid.
const PAIR_FOR_MS: i64 = 15 * 60 * 1000;
/// How often answers the platform did not take are tried again.
const RETRY_EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Slack,
    Discord,
    Teams,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "slack" => Some(Kind::Slack),
            "discord" => Some(Kind::Discord),
            "teams" => Some(Kind::Teams),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Slack => "slack",
            Kind::Discord => "discord",
            Kind::Teams => "teams",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Slack => "Slack",
            Kind::Discord => "Discord",
            Kind::Teams => "Teams",
        }
    }

    /// Characters in one message: Slack takes about 4000 in a text, Discord 2000, Teams about 28 KB of which this
    /// keeps to a readable 4000; this leaves room.
    pub(crate) fn chunk(self) -> usize {
        match self {
            Kind::Slack => 3500,
            Kind::Discord => 1900,
            Kind::Teams => 3800,
        }
    }
}

/// The listeners and "typing" signs running now, and the API addresses tests point at fakes.
#[derive(Default)]
pub struct ChatApps {
    apis: RwLock<HashMap<Kind, String>>,
    listeners: Mutex<HashMap<(String, Kind), AbortHandle>>,
    typing: Mutex<HashMap<String, AbortHandle>>,
    /// Slack: by chat, the messages taken and marked as seen, oldest first, each until a turn that took it answers.
    pub(crate) reacted: Mutex<HashMap<String, Vec<crate::slack::Marked>>>,
    /// Slack: by chat, the "working" line (channel, time) shown while a turn runs, with its stop button.
    pub(crate) working: Mutex<HashMap<String, (String, String)>>,
    /// Teams' sign-in keys of the Bot Framework and the tokens the server asked for.
    pub(crate) teams: crate::teams::Teams,
}

impl ChatApps {
    /// Another REST address for `kind`, for tests.
    pub fn set_api(&self, kind: Kind, base: &str) {
        self.apis.write().unwrap_or_else(std::sync::PoisonError::into_inner).insert(kind, base.trim_end_matches('/').to_owned());
    }

    /// Slack's Web API, Discord's REST API or the Microsoft sign-in address Teams asks tokens from;
    /// `OPENRUSTBOT_SLACK_API`, `OPENRUSTBOT_DISCORD_API` and `OPENRUSTBOT_TEAMS_LOGIN` name others.
    pub(crate) fn base(&self, kind: Kind) -> String {
        self.other_base(kind).unwrap_or_else(|| {
            match kind {
                Kind::Slack => "https://slack.com/api",
                Kind::Discord => "https://discord.com/api/v10",
                Kind::Teams => "https://login.microsoftonline.com",
            }
            .to_owned()
        })
    }

    /// The address named in place of the platform's own ([`ChatApps::base`]), if one is.
    pub(crate) fn other_base(&self, kind: Kind) -> Option<String> {
        if let Some(base) = self.apis.read().unwrap_or_else(std::sync::PoisonError::into_inner).get(&kind).cloned() {
            return Some(base);
        }
        let var = match kind {
            Kind::Slack => "OPENRUSTBOT_SLACK_API",
            Kind::Discord => "OPENRUSTBOT_DISCORD_API",
            Kind::Teams => "OPENRUSTBOT_TEAMS_LOGIN",
        };
        std::env::var(var).ok().map(|b| b.trim_end_matches('/').to_owned())
    }

    pub(crate) fn stop_typing(&self, chat: &str) {
        if let Some(task) = self.typing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat) {
            task.abort();
        }
    }

    /// Keeps the "typing" task of `chat`, in place of one it had.
    pub(crate) fn keep_typing(&self, chat: &str, task: AbortHandle) {
        if let Some(old) = self.typing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned(), task) {
            old.abort();
        }
    }
}

#[derive(Debug)]
pub(crate) enum CallError {
    /// The token is wrong or revoked: no use asking again.
    Gone(String),
    /// Too many requests: try again after this many seconds.
    Wait(u64),
    Other(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Gone(why) | CallError::Other(why) => f.write_str(why),
            CallError::Wait(s) => write!(f, "too many requests; retry after {s} s"),
        }
    }
}

/// What a reqwest error says, without the address (some addresses hold a ticket).
pub(crate) fn plain(e: reqwest::Error) -> CallError {
    CallError::Other(e.without_url().to_string())
}

/// The bot user the tokens belong to.
pub(crate) struct Account {
    pub id: String,
    pub name: String,
}

#[derive(Clone)]
pub(crate) struct Link {
    pub bot: String,
    pub kind: Kind,
    pub token: String,
    pub app_token: Option<String>,
    /// The platform's id of the app (Teams: the Microsoft App ID).
    pub account_id: String,
    /// Teams: the Azure tenant tokens are asked from.
    pub tenant: Option<String>,
    /// Teams: where the connector is, as the last validated message said.
    pub service_url: Option<String>,
    pub name: String,
    pub person: String,
    pub paired_user: Option<String>,
    pub paired_name: Option<String>,
    pub pair_code: Option<String>,
    pub pair_until: Option<i64>,
    pub chat: Option<String>,
    pub dm: Option<String>,
    pub error: Option<String>,
}

impl Link {
    fn view(&self, app: &App) -> ChatAppLink {
        let open = self.pair_until.is_some_and(|until| until > crate::now_ms());
        let code = self.pair_code.as_deref().filter(|_| open);
        ChatAppLink {
            name: self.name.clone(),
            pair_code: code.map(str::to_owned),
            pair_until: code.and(self.pair_until),
            paired: self.paired_user.as_ref().map(|_| self.paired_name.clone().unwrap_or_default()),
            chat: self.chat.clone(),
            error: self.error.clone(),
            endpoint: (self.kind == Kind::Teams).then(|| crate::teams::endpoint(app, &self.bot)),
        }
    }
}

fn bound(bot: &str, kind: Kind, what: &str) -> Vec<u8> {
    format!("{}:{what}:{bot}", kind.as_str()).into_bytes()
}

/// A link, unless there is none or its person was removed from the server: a removed person's paired account is
/// not read, gets no answers, and its listener ends.
pub(crate) async fn load(app: &App, bot: &str, kind: Kind) -> anyhow::Result<Option<Link>> {
    let row = sqlx::query(
        "SELECT bot, token, app_token, account_id, tenant, service_url, name, person, paired_user, paired_name,
                pair_code, pair_until, chat, dm, error
         FROM chat_app_links
         WHERE bot = ? AND kind = ? AND person IN (SELECT id FROM people WHERE removed_at IS NULL)",
    )
    .bind(bot)
    .bind(kind.as_str())
    .fetch_optional(&app.hub.read)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let open = |sealed: Vec<u8>, what: &str| {
        app.secrets.open(&sealed, &bound(bot, kind, what)).with_context(|| format!("the {} token cannot be opened with this server's secret key", kind.label()))
    };
    let token = open(r.get("token"), "token")?;
    let app_token = match r.get::<Option<Vec<u8>>, _>("app_token") {
        Some(sealed) => Some(open(sealed, "app")?),
        None => None,
    };
    Ok(Some(Link {
        bot: r.get("bot"),
        kind,
        token,
        app_token,
        account_id: r.get("account_id"),
        tenant: r.get("tenant"),
        service_url: r.get("service_url"),
        name: r.get("name"),
        person: r.get("person"),
        paired_user: r.get("paired_user"),
        paired_name: r.get("paired_name"),
        pair_code: r.get("pair_code"),
        pair_until: r.get("pair_until"),
        chat: r.get("chat"),
        dm: r.get("dm"),
        error: r.get("error"),
    }))
}

/// The word of `given` that starts with `prefix` (`xoxb-`, `xapp-`).
fn find_prefixed(given: &str, prefix: &str) -> Option<String> {
    given
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | ',' | ';'))
        .find(|w| w.starts_with(prefix) && w.len() >= 20 && w[prefix.len()..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .map(str::to_owned)
}

/// A Discord bot token in what was pasted: the longest word of letters, digits and `. _ -` of 30 characters or more
/// (it may follow `Bot `).
fn find_discord_token(given: &str) -> Option<String> {
    given
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
        .filter(|w| w.len() >= 30)
        .max_by_key(|w| w.len())
        .map(str::to_owned)
}

/// The tokens in what was given, or why none were found.
fn find_tokens(kind: Kind, given: &ConnectChatApp) -> Result<(String, Option<String>), &'static str> {
    match kind {
        Kind::Slack => {
            let both = format!("{} {}", given.token, given.app_token.as_deref().unwrap_or_default());
            let bot = find_prefixed(&both, "xoxb-").ok_or("paste the Bot User OAuth Token, which starts with xoxb-")?;
            let app = find_prefixed(&both, "xapp-").ok_or("paste the App-Level Token that has the connections:write scope, which starts with xapp-")?;
            Ok((bot, Some(app)))
        }
        Kind::Discord => {
            let token = find_discord_token(&given.token).ok_or("paste the bot's token from the Developer Portal's Bot page")?;
            Ok((token, None))
        }
        Kind::Teams => {
            let secret = given.token.trim();
            if secret.is_empty() || secret.len() > 256 || secret.chars().any(char::is_control) {
                return Err("paste the client secret's value from the Azure bot's Certificates & secrets page");
            }
            Ok((secret.to_owned(), None))
        }
    }
}

/// A pairing code: no letter or digit that looks like another.
pub(crate) fn new_code() -> String {
    const SYMBOLS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    rand::random::<[u8; 8]>().iter().filter_map(|b| SYMBOLS.get((*b & 31) as usize).map(|c| *c as char)).collect()
}

/// What follows `pair` when the text is that command (`pair K7M2QX9A`).
fn pair_code_of(text: &str) -> Option<&str> {
    let rest = text.get(..4).filter(|w| w.eq_ignore_ascii_case("pair")).map(|_| &text[4..])?;
    match rest.chars().next() {
        None => Some(""),
        Some(c) if c.is_whitespace() => Some(rest.trim()),
        _ => None,
    }
}

pub async fn get(app: &App, bot: &str, kind: Kind) -> Result<Option<ChatAppLink>, Failure> {
    Ok(load(app, bot, kind).await?.map(|l| l.view(app)))
}

/// Connects `bot` to the app of the tokens in `given`, for `me`, with a new pairing code; it replaces what the bot
/// had. The same app again keeps its pairing.
pub async fn connect(app: &Arc<App>, me: &Person, bot: &str, kind: Kind, given: &ConnectChatApp) -> Result<ChatAppLink, Failure> {
    let label = kind.label().to_owned();
    let (token, app_token) = find_tokens(kind, given).map_err(|hint| bad(Text::with(Key::ChatAppTokenInvalid, [("app", label.clone()), ("hint", hint.to_owned())])))?;
    let refused = |e: CallError| bad(Text::with(Key::ChatAppTokenRefused, [("app", label.clone()), ("why", e.to_string())]));
    let mut tenant = None;
    let account = match kind {
        Kind::Slack => crate::slack::probe(app, &token, app_token.as_deref().unwrap_or_default()).await,
        Kind::Discord => crate::discord::probe(app, &token).await,
        Kind::Teams => {
            let (app_id, given_tenant) = crate::teams::ids(given).map_err(|hint| bad(Text::with(Key::ChatAppTokenInvalid, [("app", label.clone()), ("hint", hint.to_owned())])))?;
            tenant = given_tenant;
            crate::teams::probe(app, &app_id, tenant.as_deref(), &token).await
        }
    }
    .map_err(refused)?;
    let taken: Option<String> = sqlx::query_scalar("SELECT bot FROM chat_app_links WHERE kind = ? AND account_id = ? AND bot <> ?")
        .bind(kind.as_str())
        .bind(&account.id)
        .bind(bot)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    if taken.is_some() {
        return Err(bad(Text::with(Key::ChatAppTokenTaken, [("app", label)])));
    }
    let now = crate::now_ms();
    {
        let mut w = app.hub.writer().await;
        // Another app's channel conversations are not this one's: their answers would go to channels it is not in.
        // Nor are its guests: the owner let them talk with that app, and a person's id can be the same on another.
        for table in ["chat_app_channels", "chat_app_guests"] {
            sqlx::query(&format!(
                "DELETE FROM {table} WHERE bot = ? AND kind = ? AND NOT EXISTS (SELECT 1 FROM chat_app_links WHERE bot = ? AND kind = ? AND account_id = ?)"
            ))
            .bind(bot)
            .bind(kind.as_str())
            .bind(bot)
            .bind(kind.as_str())
            .bind(&account.id)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
        }
        sqlx::query(
            "INSERT INTO chat_app_links (bot, kind, token, app_token, account_id, name, person, pair_code, pair_until,
                                         delivered_at, created_at, tenant)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)
             ON CONFLICT(bot, kind) DO UPDATE SET
                 token = excluded.token, app_token = excluded.app_token, name = excluded.name, tenant = excluded.tenant,
                 service_url = CASE WHEN account_id = excluded.account_id THEN service_url END,
                 person = excluded.person, pair_code = excluded.pair_code, pair_until = excluded.pair_until,
                 error = NULL,
                 paired_user = CASE WHEN account_id = excluded.account_id THEN paired_user END,
                 paired_name = CASE WHEN account_id = excluded.account_id THEN paired_name END,
                 dm = CASE WHEN account_id = excluded.account_id THEN dm END,
                 chat = CASE WHEN account_id = excluded.account_id THEN chat END,
                 delivered_at = CASE WHEN account_id = excluded.account_id THEN delivered_at ELSE excluded.delivered_at END,
                 delivered_ids = CASE WHEN account_id = excluded.account_id THEN delivered_ids ELSE '' END,
                 account_id = excluded.account_id",
        )
        .bind(bot)
        .bind(kind.as_str())
        .bind(app.secrets.seal(&token, &bound(bot, kind, "token")))
        .bind(app_token.map(|t| app.secrets.seal(&t, &bound(bot, kind, "app"))))
        .bind(&account.id)
        .bind(&account.name)
        .bind(&me.id)
        .bind(new_code())
        .bind(now + PAIR_FOR_MS)
        .bind(now)
        .bind(tenant)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    }
    app.chatapps.teams.forget_token(bot);
    start(app, bot, kind);
    Ok(load(app, bot, kind).await?.context("the link just saved is gone")?.view(app))
}

/// A new pairing code; the account paired before stays until another sends it.
pub async fn pair(app: &Arc<App>, bot: &str, kind: Kind) -> Result<ChatAppLink, Failure> {
    let done = {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE chat_app_links SET pair_code = ?, pair_until = ? WHERE bot = ? AND kind = ?")
            .bind(new_code())
            .bind(crate::now_ms() + PAIR_FOR_MS)
            .bind(bot)
            .bind(kind.as_str())
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?
    };
    if done.rows_affected() == 0 {
        return Err(Failure(axum::http::StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Text::with(Key::ChatAppNotLinked, [("app", kind.label().to_owned())])));
    }
    Ok(load(app, bot, kind).await?.context("the link is gone")?.view(app))
}

pub async fn disconnect(app: &App, bot: &str, kind: Kind) -> anyhow::Result<()> {
    if let Some(task) = app.chatapps.listeners.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&(bot.to_owned(), kind)) {
        task.abort();
    }
    app.chatapps.teams.forget_token(bot);
    let chats: Vec<String> = sqlx::query_scalar(
        "SELECT chat FROM chat_app_links WHERE bot = ?1 AND kind = ?2 AND chat IS NOT NULL UNION SELECT chat FROM chat_app_channels WHERE bot = ?1 AND kind = ?2",
    )
    .bind(bot)
    .bind(kind.as_str())
    .fetch_all(&app.hub.read)
    .await?;
    for chat in chats {
        app.chatapps.stop_typing(&chat);
    }
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    sqlx::query("DELETE FROM chat_app_links WHERE bot = ? AND kind = ?").bind(bot).bind(kind.as_str()).execute(&mut *tx).await?;
    // Those the owner let talk with the bot go with the link: a disconnect is how the owner ends every talk there,
    // and the next app connected asks again. Their chats stay the owner's to read, as `!remove` leaves them.
    sqlx::query("DELETE FROM chat_app_guests WHERE bot = ? AND kind = ?").bind(bot).bind(kind.as_str()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Starts listening for `bot`, in place of a listener it had.
fn start(app: &Arc<App>, bot: &str, kind: Kind) {
    let task = match kind {
        Kind::Slack => tokio::spawn(crate::slack::run(app.clone(), bot.to_owned())),
        Kind::Discord => tokio::spawn(crate::discord::run(app.clone(), bot.to_owned())),
        // Teams calls the server; nothing listens.
        Kind::Teams => return,
    };
    if let Some(old) = app.chatapps.listeners.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((bot.to_owned(), kind), task.abort_handle()) {
        old.abort();
    }
}

/// Records why a link stopped listening, or (with none) that it listens again.
pub(crate) async fn set_error(app: &App, bot: &str, kind: Kind, error: Option<&str>) {
    let mut w = app.hub.writer().await;
    if let Err(e) = sqlx::query("UPDATE chat_app_links SET error = ? WHERE bot = ? AND kind = ?").bind(error).bind(bot).bind(kind.as_str()).execute(&mut *w).await {
        tracing::warn!(bot, "cannot keep the {} link's error: {e}", kind.label());
    }
}

/// Shows on the link that its app cannot be reached, after `failed` tries in a row; the listener clears it when it
/// listens again.
pub(crate) async fn show_outage(app: &App, link: &Link, failed: u32, why: &str) {
    if let Some(said) = crate::chatapp_outage::shown(link.kind.label(), failed, why).filter(|s| link.error.as_ref() != Some(s)) {
        set_error(app, &link.bot, link.kind, Some(&said)).await;
    }
}

/// Sleeps, or returns true when the server is stopping.
pub(crate) async fn nap(stopping: &mut tokio::sync::watch::Receiver<bool>, secs: u64) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(secs)) => false,
        _ = crate::stopped(stopping) => true,
    }
}

/// A call that waits out "too many requests" up to three times.
pub(crate) async fn patient<T, F, Fut>(mut call: F) -> Result<T, CallError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, CallError>>,
{
    let mut tries = 0;
    loop {
        match call().await {
            Err(CallError::Wait(s)) if tries < 3 => {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(s)).await;
            }
            other => return other,
        }
    }
}

/// A message to the app, as the listeners read it: a direct message, or one in a channel or group (`place`).
pub(crate) struct Heard {
    pub user: String,
    /// The sender's name when the platform sent it along.
    pub user_name: Option<String>,
    pub channel: String,
    /// The platform's id of the message.
    pub id: String,
    pub text: String,
    /// Files came that are not taken here (Teams'): the person is told to send them in the app.
    pub has_media: bool,
    /// The files to take, where the platform keeps them.
    pub files: Vec<Attachment>,
    /// Teams: the connector address the message came from, validated with it.
    pub service_url: Option<String>,
    /// Where in a channel or group it was written; none in a direct message.
    pub place: Option<Place>,
    /// Another's message it answers, as the platform sent it along (Discord's reply): its writer and words.
    pub quoted: Option<(String, String)>,
}

/// A file sent with a message, as the platform names it.
pub(crate) struct Attachment {
    pub name: String,
    pub mime: Option<String>,
    /// The size the platform gave, when it gave one.
    pub size: Option<u64>,
    pub held: Held,
}

/// Where the platform holds a file sent with a message.
#[derive(Debug, PartialEq)]
pub(crate) enum Held {
    /// Downloaded from this address.
    At(String),
    /// The platform named the file and gave nothing else of it: it is asked for by this id.
    Ask(String),
}

/// Where in a channel or group a message was written.
pub(crate) struct Place {
    /// What ties its conversation together: Slack's thread (`thread_ts`, or the message's own `ts`), the first message
    /// of a Discord reply chain; empty for Teams, whose conversation id names the place.
    pub root: String,
    /// Whether it calls the bot: mentions it.
    pub called: bool,
    /// Whether it opens by addressing someone else; in a conversation the bot is in, such a line is for them.
    pub to_someone_else: bool,
    /// The place's name as it may be shown (`#general`), when known.
    pub name: Option<String>,
}

/// One message: a pairing, a command, or words for the bot. After pairing only the paired account's are read; a
/// stranger is told only that a code is wrong, and only when one was sent in a direct message.
pub(crate) async fn handle(app: &Arc<App>, bot: &str, kind: Kind, heard: &Heard) -> anyhow::Result<()> {
    let Some(mut link) = load(app, bot, kind).await? else { return Ok(()) };
    let stored_url = link.service_url.clone();
    // Answers to this message go where it came from.
    if let Some(url) = &heard.service_url {
        link.service_url = Some(url.clone());
    }
    let text = heard.text.trim();
    let paired = link.paired_user.as_deref() == Some(heard.user.as_str());
    if let Some(place) = &heard.place {
        if !paired {
            return Ok(());
        }
        if heard.service_url.is_some() && heard.service_url != stored_url {
            let mut w = app.hub.writer().await;
            sqlx::query("UPDATE chat_app_links SET service_url = ? WHERE bot = ? AND kind = ?").bind(&heard.service_url).bind(bot).bind(kind.as_str()).execute(&mut *w).await?;
        }
        return crate::chatapp_in::in_channel(app, &link, heard, place).await;
    }
    let locale = app.locale_of(&link.person);
    let l = &link;
    let say = |key: Text, channel: String| async move {
        if let Err(e) = crate::chatapp_out::say_in(app, l, &channel, None, &key.render(locale)).await {
            tracing::warn!(bot, "cannot write to {}: {e}", kind.label());
        }
    };

    if let Some(code) = pair_code_of(text).filter(|_| !paired) {
        let code = code.to_ascii_uppercase();
        let valid = !code.is_empty()
            && link.pair_code.as_deref().is_some_and(|c| crate::telegram::same(c, &code))
            && link.pair_until.is_some_and(|until| until > crate::now_ms());
        if !valid {
            say(Key::ChatAppPairInvalid.into(), heard.channel.clone()).await;
            return Ok(());
        }
        let name = match &heard.user_name {
            Some(n) => n.clone(),
            None => match kind {
                Kind::Slack => crate::slack::user_name(app, &link.token, &heard.user).await,
                Kind::Discord | Kind::Teams => heard.user.clone(),
            },
        };
        {
            let mut w = app.hub.writer().await;
            sqlx::query("UPDATE chat_app_links SET paired_user = ?, paired_name = ?, dm = ?, service_url = COALESCE(?, service_url), pair_code = NULL, pair_until = NULL WHERE bot = ? AND kind = ?")
                .bind(&heard.user)
                .bind(&name)
                .bind(&heard.channel)
                .bind(&heard.service_url)
                .bind(bot)
                .bind(kind.as_str())
                .execute(&mut *w)
                .await?;
        }
        let bot_name = app.hub.bot(bot).await?.map(|(_, b)| b.name).unwrap_or_default();
        say(Text::with(Key::ChatAppPaired, [("bot", bot_name)]), heard.channel.clone()).await;
        return Ok(());
    }
    if !paired {
        return crate::chatapp_guests::from_stranger(app, &link, heard).await;
    }
    // The conversation and connector can move; the newest validated message of the paired account says where.
    if (heard.service_url.is_some() && heard.service_url != stored_url) || link.dm.as_deref() != Some(heard.channel.as_str()) {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE chat_app_links SET dm = ?, service_url = COALESCE(?, service_url) WHERE bot = ? AND kind = ?")
            .bind(&heard.channel)
            .bind(&heard.service_url)
            .bind(bot)
            .bind(kind.as_str())
            .execute(&mut *w)
            .await?;
    }
    if crate::stop_words::stops_chat_app(app, text, link.chat.as_deref()).await {
        if let Some(chat) = &link.chat {
            crate::person_goal::stopped(app, chat).await;
            app.runners.stop(chat).await;
        }
        say(Key::ChatAppStopped.into(), heard.channel.clone()).await;
        return Ok(());
    }
    if crate::chatapp_guests::owner_said(app, &link, &heard.channel, text).await? {
        return Ok(());
    }
    if text.eq_ignore_ascii_case("!new") {
        new_chat(app, &link).await?;
        say(Key::ChatAppNewChat.into(), heard.channel.clone()).await;
        return Ok(());
    }
    if heard.has_media {
        say(Key::ChatAppTextOnly.into(), heard.channel.clone()).await;
    }
    if text.is_empty() && heard.files.is_empty() {
        return Ok(());
    }
    let person = app.hub.person(&link.person).await?.context("the link's person is gone")?;
    let chat = match &link.chat {
        Some(chat) => match app.hub.chat(chat).await? {
            Some(row) if row.owner == link.person => row,
            _ => new_chat(app, &link).await?,
        },
        None => new_chat(app, &link).await?,
    };
    if app.hub.use_of(&person.id, &chat.bot.id).is_none() {
        say(Key::NoLongerShared.into(), heard.channel.clone()).await;
        return Ok(());
    }
    let nonce = format!("{}:{}:{}", kind.as_str(), heard.channel, heard.id);
    // Read before (a replay after a reconnect): its turn started then, and its files are kept.
    if crate::chatapp_in::seen(app, &chat.id, &nonce).await? {
        return Ok(());
    }
    let files = crate::chatapp_in::take_files(app, &link, &heard.channel, None, &heard.files).await;
    if text.is_empty() && files.is_empty() {
        return Ok(());
    }
    match crate::api::deliver(app, &person, &chat, &nonce, text, files, None).await {
        Ok(_) => crate::slack::seen(app, &link, &chat.id, &nonce, &heard.channel, &heard.id).await,
        Err(Failure(_, _, why)) => say(why, heard.channel.clone()).await,
    }
    Ok(())
}

/// A new chat of the bot for the link's person, which the paired account writes into from now on.
async fn new_chat(app: &App, link: &Link) -> anyhow::Result<crate::hub::ChatRow> {
    let made = app.hub.create_chat(&link.person, &link.bot, link.kind.label()).await?;
    {
        let mut w = app.hub.writer().await;
        // The ids sent are of the old chat's answers; a mark moved on starts with none.
        sqlx::query(
            "UPDATE chat_app_links SET chat = ?1, delivered_ids = CASE WHEN ?2 > delivered_at THEN '' ELSE delivered_ids END,
             delivered_at = MAX(delivered_at, ?2) WHERE bot = ?3 AND kind = ?4",
        )
            .bind(&made.id)
            .bind(crate::now_ms())
            .bind(&link.bot)
            .bind(link.kind.as_str())
            .execute(&mut *w)
            .await?;
    }
    app.hub.chat(&made.id).await?.context("the chat just made is gone")
}

/// Starts the listeners of the connected apps and follows the hub's events for the answers, until the server stops.
pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let links: Vec<(String, String)> = match sqlx::query_as("SELECT bot, kind FROM chat_app_links").fetch_all(&app.hub.read).await {
            Ok(links) => links,
            Err(e) => {
                tracing::error!("cannot read the chat app links: {e:#}");
                return;
            }
        };
        for (bot, kind) in &links {
            if let Some(kind) = Kind::parse(kind) {
                start(&app, bot, kind);
            }
        }
        let mut feed = app.hub.feed();
        let mut stopping = app.stopping.subscribe();
        crate::chatapp_out::catch_up(&app).await;
        let mut retry = tokio::time::interval(RETRY_EVERY);
        retry.tick().await;
        loop {
            tokio::select! {
                _ = retry.tick() => crate::chatapp_out::catch_up(&app).await,
                got = feed.recv() => match got {
                    Ok(msg) => crate::chatapp_out::on_event(&app, &msg).await,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => crate::chatapp_out::catch_up(&app).await,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                },
                _ = crate::stopped(&mut stopping) => break,
            }
        }
        let typing: Vec<AbortHandle> = app.chatapps.typing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain().map(|(_, t)| t).collect();
        typing.iter().for_each(AbortHandle::abort);
        let listeners: Vec<AbortHandle> = app.chatapps.listeners.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain().map(|(_, t)| t).collect();
        listeners.iter().for_each(AbortHandle::abort);
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_found_in_what_was_pasted() {
        let given = ConnectChatApp { token: "Bot token: xoxb-1234-abcdefghijklmnop keep it".into(), app_token: Some("xapp-1-A0123-456-abcdefabcdef".into()), ..Default::default() };
        let (bot, app) = find_tokens(Kind::Slack, &given).unwrap();
        assert_eq!((bot.as_str(), app.as_deref()), ("xoxb-1234-abcdefghijklmnop", Some("xapp-1-A0123-456-abcdefabcdef")));
        let both = ConnectChatApp { token: "xoxb-1234-abcdefghijklmnop\nxapp-1-A0123-456-abcdefabcdef".into(), app_token: None, ..Default::default() };
        assert!(find_tokens(Kind::Slack, &both).is_ok());
        assert!(find_tokens(Kind::Slack, &ConnectChatApp { token: "xoxb-1234-abcdefghijklmnop".into(), app_token: None, ..Default::default() }).is_err());
        assert!(find_tokens(Kind::Slack, &ConnectChatApp { token: "hello".into(), app_token: None, ..Default::default() }).is_err());
        let discord = ConnectChatApp { token: "Bot MTIzNDU2Nzg5MDEyMzQ1Njc4.GabcDE.abcdefghijklmnopqrstuvwxyz0123456".into(), app_token: None, ..Default::default() };
        assert_eq!(find_tokens(Kind::Discord, &discord).unwrap().0, "MTIzNDU2Nzg5MDEyMzQ1Njc4.GabcDE.abcdefghijklmnopqrstuvwxyz0123456");
        assert!(find_tokens(Kind::Discord, &ConnectChatApp { token: "short".into(), app_token: None, ..Default::default() }).is_err());
    }

    #[test]
    fn long_text_is_cut_under_each_platforms_limit() {
        let text = "word ".repeat(2000);
        for (kind, limit) in [(Kind::Slack, 4000), (Kind::Discord, 2000), (Kind::Teams, 4000)] {
            let pieces = crate::answer_pieces::pieces(&text, kind.chunk());
            assert!(pieces.len() > 1 && pieces.iter().all(|p| p.chars().count() <= limit));
        }
    }

    #[test]
    fn the_pairing_command_is_told_from_words() {
        assert_eq!(pair_code_of("pair K7M2QX9A"), Some("K7M2QX9A"));
        assert_eq!(pair_code_of("Pair  k7m2qx9a "), Some("k7m2qx9a"));
        assert_eq!(pair_code_of("pair"), Some(""));
        assert_eq!(pair_code_of("pairing"), None);
        assert_eq!(pair_code_of("hello pair x"), None);
        assert_eq!(pair_code_of("pä"), None);
        assert_eq!(new_code().len(), 8);
    }
}
