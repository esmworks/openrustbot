//! A person's WhatsApp accounts, linked the way WhatsApp Web links: the server becomes one of an account's linked
//! devices once the person scans a QR code with the phone, or types the pairing code shown when they gave the account's
//! number. A person may link more than one account (their own number and a firm's line); each link has an id.
//!
//! WhatsApp has no bot API for a personal number, so the server speaks the protocol of a linked device through the
//! WhatsApp library (`whatsapp/device.rs`). This part links and keeps the links. What a link reads is the person's
//! choice and starts at nothing (`whatsapp/chats.rs`); the messages of the chats it reads are kept for a while
//! (`whatsapp/inbox.rs`) and what bots write goes out from `whatsapp/drafts.rs`. The device does not announce itself
//! online, since WhatsApp takes an online device as where the person reads and stops notifying the phone, and the chat
//! history the phone offers is turned down.
//!
//! The library keeps each device's keys in a file of its own, `<data>/whatsapp/<person>/<device>.sqlite`, so every
//! device of every link of a person sits in one folder: whatever cleans it keeps the files of all of them. A new link
//! writes a new file and becomes the working device only once WhatsApp accepts it; a code that is never used leaves
//! the device that worked as it was.

pub mod chats;
mod device;
pub mod drafts;
pub mod inbox;
mod media;
pub mod mentions;
pub mod numbers;
pub mod recipients;
pub mod talk;
pub mod tools;
mod unworded;

use crate::App;
use crate::api::{Body, Failure, bad, body};
use async_trait::async_trait;
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use i18n::Key;
use protocol::{LinkWhatsApp, Person, UpdateWhatsApp, WhatsAppLinks, WhatsAppReads, WhatsAppState, WhatsAppStatus};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

/// How long a link waits for the phone: the QR code changes every minute or so within it.
const LINK_FOR: Duration = Duration::from_secs(5 * 60);
/// How long an unlink waits for a device to connect, and then for WhatsApp to take it off the phone's list, before it
/// goes on without.
const LOGOUT_WAIT: Duration = Duration::from_secs(10);
/// How long the server waits for each device to close when it stops.
const STOP_WAIT: Duration = Duration::from_secs(5);
/// The most accounts one person may link.
pub const LINKS_MAX: usize = 5;

/// What a running device tells.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A QR code to show; each replaces the one before.
    Qr(String),
    /// A pairing code to type on the phone.
    PairCode(String),
    /// The pairing code will not work any more.
    PairCodeGone,
    /// This connection gave out every QR code it had (about two and a half minutes of them); `closed` when the library
    /// closed the connection for it, which it does unless a pairing code is still good on it.
    QrsUsedUp { closed: bool },
    /// The device is in and can be used.
    Connected,
    /// The connection dropped; the library tries again on its own.
    Disconnected,
    /// WhatsApp removed the device (from the phone's Linked devices, or for a long absence): its keys are no use.
    LoggedOut,
    /// The device stopped and will not come back by itself, for the reason given (`banned`, `outdated`, `replaced`,
    /// `failed`, `expired`).
    Stopped(&'static str),
}

/// A message the device got, or one the account wrote on another of its devices, as the server keeps it.
pub struct Incoming {
    /// The chat: the other side's number (digits with the country code), or its WhatsApp address when the number is
    /// hidden; a group's address ends `@g.us`.
    pub chat: String,
    pub group: bool,
    /// WhatsApp's id of the message, which names it within its chat.
    pub id: String,
    /// The sender's number (digits), when known.
    pub sender: Option<String>,
    /// The name the sender goes by.
    pub sender_name: String,
    /// Written from the linked account itself.
    pub from_me: bool,
    /// When it was sent, in Unix milliseconds.
    pub at: i64,
    pub text: String,
    /// It names the linked account with an @, which in a group says the words are to the person.
    pub mentions_me: bool,
    /// Whom its words name with an @.
    pub mentions: Vec<mentions::Mention>,
    /// The id of the message it answers.
    pub quoted: Option<String>,
    /// The words of the message it answers, as WhatsApp sends them along.
    pub quoted_words: Option<String>,
    pub file: Option<Attachment>,
    /// Why its content is not here, for a message WhatsApp told of without it.
    pub missing: Option<Missing>,
}

/// Why a message came without its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// Sent to be seen once, which WhatsApp gives to the phone alone.
    ViewOnce,
    /// It could not be read here. The message itself may still come, as WhatsApp is asked for it again.
    Unreadable,
}

impl Missing {
    pub fn word(self) -> &'static str {
        match self {
            Missing::ViewOnce => "view_once",
            Missing::Unreadable => "unreadable",
        }
    }
}

/// A file sent with a message, fetched only when the chat is read.
pub struct Attachment {
    pub name: String,
    pub mime: Option<String>,
    /// Its size as the message gives it.
    pub size: Option<u64>,
    pub fetch: Fetch,
}

/// Fetches a file's bytes from WhatsApp.
pub type Fetch = Box<dyn FnOnce() -> futures_util::future::BoxFuture<'static, anyhow::Result<Vec<u8>>> + Send>;

/// A device running on the library.
#[async_trait]
pub trait Session: Send + Sync {
    /// The linked account's number and the name it goes by, once known.
    fn me(&self) -> (Option<String>, Option<String>);
    /// The groups the account is in: each one's address and subject, as one list gives them (it may leave a subject
    /// out).
    async fn groups(&self) -> anyhow::Result<Vec<(String, Option<String>)>>;
    /// A group's subject, asked of the group itself: one query to WhatsApp, which limits how fast a device asks.
    async fn group_subject(&self, chat: &str) -> anyhow::Result<Option<String>>;
    /// The number (digits) the account of `number` goes by, or none when WhatsApp has no account for it.
    async fn account_of(&self, number: &str) -> anyhow::Result<Option<String>>;
    /// Sends words to a chat (a number's digits or an address), giving back WhatsApp's id of the message.
    async fn send_text(&self, chat: &str, text: &str) -> anyhow::Result<String>;
    /// Asks WhatsApp to take the device off the account, then stops.
    async fn logout(&self);
    /// Stops without telling WhatsApp, so the device can come back later.
    async fn stop(&self);
}

/// Starts devices; the tests give one of their own.
#[async_trait]
pub trait Library: Send + Sync {
    /// Runs the device whose keys are in `store` (a new one when the file is new), telling what happens on `events`
    /// and the messages it gets on `messages`. With a `phone` the link offers a pairing code for that number too.
    async fn start(
        &self,
        store: &Path,
        phone: Option<String>,
        events: mpsc::UnboundedSender<Event>,
        messages: mpsc::UnboundedSender<Incoming>,
    ) -> anyhow::Result<Arc<dyn Session>>;
}

/// The devices running now, by link.
pub struct WhatsApp {
    library: RwLock<Arc<dyn Library>>,
    live: Mutex<HashMap<String, Live>>,
    /// Links, unlinks and what the devices tell are dealt with one at a time, so files and rows agree. Messages are
    /// not: they go their own way, so a slow link never holds them up and a message never holds a link up.
    turns: tokio::sync::Mutex<()>,
    /// Tells a device's events from those of the one it replaced.
    generation: std::sync::atomic::AtomicU64,
    /// When this server began hearing WhatsApp, in Unix milliseconds: what it sent since is known by its id or words,
    /// what an earlier run sent is not, so a late message is taken only when written after this.
    pub hearing_since: std::sync::atomic::AtomicI64,
}

impl Default for WhatsApp {
    fn default() -> Self {
        WhatsApp {
            library: RwLock::new(Arc::new(device::Real)),
            live: Mutex::default(),
            turns: tokio::sync::Mutex::new(()),
            generation: Default::default(),
            hearing_since: crate::now_ms().into(),
        }
    }
}

struct Live {
    generation: u64,
    person: String,
    /// The file name of this device, without `.sqlite`.
    device: String,
    /// A new device waiting for the phone; it is not the working one yet.
    linking: bool,
    state: WhatsAppState,
    qr: Option<String>,
    pair_code: Option<String>,
    link_until: Option<i64>,
    /// The number a new device asked a pairing code for, asked again on a new connection.
    phone: Option<String>,
    session: Arc<dyn Session>,
    driver: Option<AbortHandle>,
    inbox: Option<AbortHandle>,
}

impl Live {
    fn abort(&self) {
        for task in [&self.driver, &self.inbox].into_iter().flatten() {
            task.abort();
        }
    }
}

impl WhatsApp {
    /// Another library, for tests.
    pub fn set_library(&self, library: Arc<dyn Library>) {
        *self.library.write().unwrap_or_else(std::sync::PoisonError::into_inner) = library;
    }

    fn library(&self) -> Arc<dyn Library> {
        self.library.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn live(&self) -> std::sync::MutexGuard<'_, HashMap<String, Live>> {
        self.live.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes a link's running device out, with its tasks stopped.
    fn take(&self, link: &str) -> Option<Live> {
        let live = self.live().remove(link)?;
        live.abort();
        Some(live)
    }

    /// Takes a link's running device out from its own driver, which ends by itself after.
    fn take_from_driver(&self, link: &str, generation: u64) -> Option<Live> {
        let mut live = self.live();
        if live.get(link).is_none_or(|l| l.generation != generation) {
            return None;
        }
        let taken = live.remove(link)?;
        if let Some(inbox) = &taken.inbox {
            inbox.abort();
        }
        Some(taken)
    }

    /// The working device of a link, when it is connected.
    pub(crate) fn session(&self, link: &str) -> Option<Arc<dyn Session>> {
        self.live().get(link).filter(|l| !l.linking && l.state == WhatsAppState::Connected).map(|l| l.session.clone())
    }
}

/// The folder a person's devices are kept in. A person's id is used as it is when it is safe as a file name.
fn folder(app: &App, person: &str) -> PathBuf {
    let safe = !person.is_empty() && person.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let name = if safe { person.to_owned() } else { person.bytes().map(|b| format!("{b:02x}")).collect() };
    app.config.data_dir.join("whatsapp").join(name)
}

fn store_of(app: &App, person: &str, device: &str) -> PathBuf {
    folder(app, person).join(format!("{device}.sqlite"))
}

/// Makes the folder a person's keys go in, readable by the server's user alone.
fn make_folder(app: &App, person: &str) -> std::io::Result<()> {
    let dir = folder(app, person);
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for d in [app.config.data_dir.join("whatsapp"), dir] {
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// Removes a device's files (the database and the journal files beside it).
fn remove_device(app: &App, person: &str, device: &str) {
    let Ok(entries) = std::fs::read_dir(folder(app, person)) else { return };
    let prefix = format!("{device}.");
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Removes the files of a person's folder that belong to no device of theirs: what a link left when the server
/// stopped during it. The working device of every link of the person stays, and so does any device running now.
async fn remove_strays(app: &App, person: &str) -> anyhow::Result<()> {
    let mut keep: Vec<String> = sqlx::query_scalar("SELECT device FROM whatsapp_links WHERE person = ? AND device IS NOT NULL").bind(person).fetch_all(&app.hub.read).await?;
    keep.extend(app.whatsapp.live().values().filter(|l| l.person == person).map(|l| l.device.clone()));
    let Ok(entries) = std::fs::read_dir(folder(app, person)) else { return Ok(()) };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !keep.iter().any(|d| name.starts_with(&format!("{d}."))) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

pub(crate) struct Row {
    pub id: String,
    pub person: String,
    pub device: Option<String>,
    pub number: Option<String>,
    pub name: Option<String>,
    pub error: Option<String>,
    pub reads: WhatsAppReads,
}

const ROW: &str = "SELECT id, person, device, number, name, error, reads FROM whatsapp_links";

type Columns = (String, String, Option<String>, Option<String>, Option<String>, Option<String>, String);

fn from_columns((id, person, device, number, name, error, reads): Columns) -> Row {
    Row { id, person, device, number, name, error, reads: reads_of(&reads) }
}

pub(crate) fn reads_of(word: &str) -> WhatsAppReads {
    match word {
        "all" => WhatsAppReads::All,
        "chosen" => WhatsAppReads::Chosen,
        _ => WhatsAppReads::None,
    }
}

fn reads_word(reads: WhatsAppReads) -> &'static str {
    match reads {
        WhatsAppReads::None => "none",
        WhatsAppReads::All => "all",
        WhatsAppReads::Chosen => "chosen",
        // Refused where it comes in (`patch`); reading nothing is the safe word for it.
        WhatsAppReads::Unknown => "none",
    }
}

pub(crate) async fn row(app: &App, link: &str) -> anyhow::Result<Option<Row>> {
    let r: Option<Columns> = sqlx::query_as(&format!("{ROW} WHERE id = ?")).bind(link).fetch_optional(&app.hub.read).await?;
    Ok(r.map(from_columns))
}

/// The person's links, oldest first.
pub(crate) async fn rows_of(app: &App, person: &str) -> anyhow::Result<Vec<Row>> {
    let r: Vec<Columns> = sqlx::query_as(&format!("{ROW} WHERE person = ? ORDER BY created_at, id")).bind(person).fetch_all(&app.hub.read).await?;
    Ok(r.into_iter().map(from_columns).collect())
}

/// The person's link `link`, or a failure that says there is none.
pub(crate) async fn owned(app: &App, person: &str, link: &str) -> Result<Row, Failure> {
    match row(app, link).await? {
        Some(r) if r.person == person => Ok(r),
        _ => Err(no_link()),
    }
}

pub(crate) fn no_link() -> Failure {
    Failure(axum::http::StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::WhatsappNoLink.into())
}

/// Where a link stands.
pub async fn status(app: &App, link: &str) -> anyhow::Result<WhatsAppStatus> {
    // The running device first: the row is written before the device is said to be connected, so read in this order a
    // connected device always comes with its account.
    let live = app.whatsapp.live().get(link).map(|l| (l.state, l.qr.clone(), l.pair_code.clone(), l.link_until));
    let Some(r) = row(app, link).await? else { return Ok(WhatsAppStatus::default()) };
    let drafts = drafts::waiting(app, link).await?;
    let mut s = WhatsAppStatus { id: r.id, number: r.number, name: r.name, reads: r.reads, drafts, ..Default::default() };
    if let Some((state, qr, pair_code, link_until)) = live {
        s.state = state;
        s.qr = qr;
        s.pair_code = pair_code;
        s.link_until = link_until;
        return Ok(s);
    }
    s.state = match (&r.error, &r.device) {
        (Some(_), _) => WhatsAppState::Error,
        (None, Some(_)) => WhatsAppState::Connecting,
        (None, None) => WhatsAppState::Off,
    };
    s.error = r.error;
    Ok(s)
}

/// Where every link of the person stands.
pub async fn statuses(app: &App, person: &str) -> anyhow::Result<WhatsAppLinks> {
    let mut links = Vec::new();
    for r in rows_of(app, person).await? {
        links.push(status(app, &r.id).await?);
    }
    Ok(WhatsAppLinks { links })
}

/// The number as WhatsApp wants it: digits with the country code. Spaces, dashes, brackets and a leading `+` or `00`
/// are dropped; anything else, or a number too short or too long to be one, is refused.
pub fn phone_number(given: &str) -> Option<String> {
    let mut digits = String::new();
    for c in given.trim().chars() {
        match c {
            '0'..='9' => digits.push(c),
            ' ' | '-' | '(' | ')' | '.' => {}
            '+' if digits.is_empty() => {}
            _ => return None,
        }
    }
    let digits = digits.strip_prefix("00").map(str::to_owned).unwrap_or(digits);
    (8..=15).contains(&digits.len()).then_some(digits).filter(|d| !d.starts_with('0'))
}

/// Starts linking a device: for a new account when `link` is none, else for the person's link `link`, whose working
/// device keeps working until the new one is in.
pub async fn link(app: &Arc<App>, person: &str, link: Option<&str>, phone: Option<String>) -> Result<WhatsAppStatus, Failure> {
    let id = {
        let _turn = app.whatsapp.turns.lock().await;
        let id = match link {
            Some(id) => {
                owned(app, person, id).await?;
                // A link already waiting gives way to this one; a working device is stopped, not logged out, and comes
                // back if this link is not finished.
                if let Some(old) = app.whatsapp.take(id) {
                    old.session.stop().await;
                    if old.linking {
                        remove_device(app, person, &old.device);
                    }
                }
                let mut w = app.hub.writer().await;
                sqlx::query("UPDATE whatsapp_links SET error = NULL WHERE id = ?").bind(id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
                id.to_owned()
            }
            None => {
                if rows_of(app, person).await?.len() >= LINKS_MAX {
                    return Err(bad(i18n::Text::with(Key::WhatsappTooMany, [("max", LINKS_MAX.to_string())])));
                }
                let id = crate::new_id();
                let mut w = app.hub.writer().await;
                sqlx::query("INSERT INTO whatsapp_links (id, person, created_at) VALUES (?, ?, ?)")
                    .bind(&id)
                    .bind(person)
                    .bind(crate::now_ms())
                    .execute(&mut *w)
                    .await
                    .map_err(anyhow::Error::from)?;
                id
            }
        };
        make_folder(app, person).map_err(anyhow::Error::from)?;
        let device = crate::new_id();
        if let Err(e) = run(app, person, &id, &device, Some(LINK_FOR), phone).await {
            tracing::warn!("cannot start linking WhatsApp: {e:#}");
            remove_device(app, person, &device);
            set_error(app, &id, Some("unreachable")).await;
            resume(app, &id).await;
        }
        id
    };
    Ok(status(app, &id).await?)
}

/// Takes the link's device off its WhatsApp and forgets the link, with the messages it kept.
pub async fn unlink(app: &Arc<App>, person: &str, link: &str) -> Result<WhatsAppLinks, Failure> {
    {
        let _turn = app.whatsapp.turns.lock().await;
        let working = owned(app, person, link).await?.device;
        let mut working_out = false;
        if let Some(live) = app.whatsapp.take(link) {
            if live.linking {
                live.session.stop().await;
                remove_device(app, person, &live.device);
            } else {
                working_out = true;
                if tokio::time::timeout(LOGOUT_WAIT, live.session.logout()).await.is_err() {
                    tracing::warn!("WhatsApp did not answer the logout; the device is forgotten here all the same");
                    live.session.stop().await;
                }
            }
        }
        // A working device that is not running (a link waits in its place, or it stopped on an error) is started only
        // to log it out, so it does not stay on the phone's list.
        match working {
            Some(device) if !working_out => log_out_stored(app, person, &device).await,
            Some(device) => remove_device(app, person, &device),
            None => {}
        }
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM whatsapp_links WHERE id = ?").bind(link).execute(&mut *w).await.map_err(anyhow::Error::from)?;
        drop(w);
        inbox::remove_media(app, link);
        // Only an empty folder goes: another link's keys may be in it.
        let _ = std::fs::remove_dir(folder(app, person));
    }
    Ok(statuses(app, person).await?)
}

/// Runs `device` for the link and follows what it tells.
/// With `link_for` the device is a new one being linked, waiting that long for the phone.
async fn run(app: &Arc<App>, person: &str, link: &str, device: &str, link_for: Option<Duration>, phone: Option<String>) -> anyhow::Result<()> {
    let (tx, rx) = mpsc::unbounded_channel();
    let (messages_tx, messages_rx) = mpsc::unbounded_channel();
    let session = app.whatsapp.library().start(&store_of(app, person, device), phone.clone(), tx, messages_tx).await?;
    let generation = app.whatsapp.generation.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let linking = link_for.is_some();
    let link_until = link_for.map(|w| crate::now_ms() + i64::try_from(w.as_millis()).unwrap_or(i64::MAX));
    let state = if linking { WhatsAppState::Linking } else { WhatsAppState::Connecting };
    let live = Live {
        generation,
        person: person.to_owned(),
        device: device.to_owned(),
        linking,
        state,
        qr: None,
        pair_code: None,
        link_until,
        phone,
        session,
        driver: None,
        inbox: None,
    };
    app.whatsapp.live().insert(link.to_owned(), live);
    let driver = tokio::spawn(follow(app.clone(), link.to_owned(), generation, rx, link_for));
    let inbox = tokio::spawn(inbox::follow(app.clone(), link.to_owned(), messages_rx));
    if let Some(live) = app.whatsapp.live().get_mut(link).filter(|l| l.generation == generation) {
        live.driver = Some(driver.abort_handle());
        live.inbox = Some(inbox.abort_handle());
    }
    Ok(())
}

/// Starts the link's working device again, if there is one and it is not running.
async fn resume(app: &Arc<App>, link: &str) {
    if app.whatsapp.live().contains_key(link) {
        return;
    }
    let (person, device) = match row(app, link).await {
        Ok(Some(Row { person, device: Some(d), .. })) => (person, d),
        Ok(_) => return,
        Err(e) => {
            tracing::warn!("cannot read the WhatsApp link: {e:#}");
            return;
        }
    };
    if let Err(e) = run(app, &person, link, &device, None, None).await {
        tracing::warn!("cannot start WhatsApp: {e:#}");
        set_error(app, link, Some("unreachable")).await;
    }
}

async fn set_error(app: &App, link: &str, error: Option<&str>) {
    let mut w = app.hub.writer().await;
    if let Err(e) = sqlx::query("UPDATE whatsapp_links SET error = ? WHERE id = ?").bind(error).bind(link).execute(&mut *w).await {
        tracing::warn!("cannot keep the WhatsApp link's error: {e}");
    }
}

/// Follows one device's events until it ends, and gives up a link the phone does not come to in time.
fn follow(app: Arc<App>, link: String, generation: u64, events: mpsc::UnboundedReceiver<Event>, wait: Option<Duration>) -> futures_util::future::BoxFuture<'static, ()> {
    // Boxed: a device that ends may start the working one again, which follows it in turn.
    Box::pin(following(app, link, generation, events, wait))
}

async fn following(app: Arc<App>, link: String, generation: u64, mut events: mpsc::UnboundedReceiver<Event>, wait: Option<Duration>) {
    let mut deadline = wait.map(|w| tokio::time::Instant::now() + w);
    loop {
        let event = match deadline {
            Some(at) => tokio::select! {
                e = events.recv() => e,
                () = tokio::time::sleep_until(at) => Some(Event::Stopped("expired")),
            },
            None => events.recv().await,
        };
        let Some(event) = event else { return };
        let _turn = app.whatsapp.turns.lock().await;
        let Some((linking, device, person)) =
            app.whatsapp.live().get(&link).filter(|l| l.generation == generation).map(|l| (l.linking, l.device.clone(), l.person.clone()))
        else {
            return;
        };
        let at = Here { app: &app, link: &link, person: &person, generation, device: &device };
        match event {
            Event::Qr(code) if linking => edit(&app, &link, generation, |l| l.qr = Some(code)),
            // A QR code for a device that was linked means WhatsApp no longer knows it.
            Event::Qr(_) => {
                end(&at, Some("loggedOut"), true).await;
                return;
            }
            Event::PairCode(code) => edit(&app, &link, generation, |l| l.pair_code = Some(code)),
            Event::PairCodeGone => edit(&app, &link, generation, |l| l.pair_code = None),
            // The pairing code shown is still good on this connection; only the QR code is not.
            Event::QrsUsedUp { closed: false } => edit(&app, &link, generation, |l| l.qr = None),
            Event::QrsUsedUp { closed: true } if linking => {
                let left = deadline.map(|at| at.saturating_duration_since(tokio::time::Instant::now())).unwrap_or_default();
                if left < Duration::from_secs(5) {
                    end(&at, Some("expired"), true).await;
                } else {
                    reconnect(&at, left).await;
                }
                return;
            }
            Event::QrsUsedUp { closed: true } => {}
            Event::Connected if linking => match promote(&at).await {
                Ok(true) => deadline = None,
                Ok(false) => return,
                Err(e) => {
                    tracing::warn!("cannot keep the new WhatsApp device: {e:#}");
                    deadline = None;
                }
            },
            Event::Connected => connected(&app, &link, generation).await,
            Event::Disconnected if !linking => edit(&app, &link, generation, |l| l.state = WhatsAppState::Connecting),
            Event::Disconnected => {}
            Event::LoggedOut => {
                end(&at, Some("loggedOut"), true).await;
                return;
            }
            Event::Stopped(why) => {
                end(&at, Some(why), linking).await;
                return;
            }
        }
    }
}

/// The device an event is about.
struct Here<'a> {
    app: &'a Arc<App>,
    link: &'a str,
    person: &'a str,
    generation: u64,
    device: &'a str,
}

fn edit(app: &App, link: &str, generation: u64, change: impl FnOnce(&mut Live)) {
    if let Some(live) = app.whatsapp.live().get_mut(link).filter(|l| l.generation == generation) {
        change(live);
    }
}

/// The device is in: its number and name are kept, any error is cleared, and its groups are looked up so the person
/// can pick the ones to read.
async fn connected(app: &Arc<App>, link: &str, generation: u64) {
    let me = app.whatsapp.live().get(link).filter(|l| l.generation == generation).map(|l| (l.session.me(), l.session.clone()));
    let Some(((number, name), session)) = me else { return };
    {
        let mut w = app.hub.writer().await;
        let saved = sqlx::query("UPDATE whatsapp_links SET number = COALESCE(?, number), name = COALESCE(?, name), error = NULL WHERE id = ?")
            .bind(number)
            .bind(name)
            .bind(link)
            .execute(&mut *w)
            .await;
        if let Err(e) = saved {
            tracing::warn!("cannot keep the WhatsApp account: {e}");
        }
    }
    // Only now, so whoever sees it connected sees the account too.
    edit(app, link, generation, |l| l.state = WhatsAppState::Connected);
    let (app, link) = (app.clone(), link.to_owned());
    tokio::spawn(async move {
        // A bot's answer that could not go while the link was down goes now.
        if let Err(e) = talk::catch_up(&app, &link).await {
            tracing::warn!(link, "cannot send a bot's waiting answers to WhatsApp: {e:#}");
        }
        chats::learn_groups(&app, &link, session.as_ref()).await
    });
}

/// A new device is in: it becomes the working one and the one before it is forgotten; false when it is another
/// account's than the link's and was refused.
async fn promote(at: &Here<'_>) -> anyhow::Result<bool> {
    let was = row(at.app, at.link).await?;
    let account = was.as_ref().and_then(|r| r.number.clone());
    let before = was.and_then(|r| r.device);
    let now = at.app.whatsapp.live().get(at.link).filter(|l| l.generation == at.generation).and_then(|l| l.session.me().0);
    if matches!((&account, &now), (Some(account), Some(now)) if account != now) {
        refuse_other(at, before.is_some()).await;
        return Ok(false);
    }
    {
        let mut w = at.app.hub.writer().await;
        sqlx::query("UPDATE whatsapp_links SET device = ?, number = NULL, name = NULL WHERE id = ?").bind(at.device).bind(at.link).execute(&mut *w).await?;
    }
    edit(at.app, at.link, at.generation, |l| {
        l.linking = false;
        l.qr = None;
        l.pair_code = None;
        l.link_until = None;
    });
    if let Some(old) = before.filter(|d| d != at.device) {
        let (app, person) = (at.app.clone(), at.person.to_owned());
        tokio::spawn(async move { log_out_stored(&app, &person, &old).await });
    }
    connected(at.app, at.link, at.generation).await;
    Ok(true)
}

/// A new device of another account than the link's. The link's chats, messages, drafts, routines and the bots'
/// answers still to go are that account's, and they would go on under the other number, so the device is taken off
/// the phone again and the link keeps its own account; another account is linked as a link of its own. With no
/// working device to go back to, the link says why.
async fn refuse_other(at: &Here<'_>, working: bool) {
    let Some(live) = at.app.whatsapp.take_from_driver(at.link, at.generation) else { return };
    if tokio::time::timeout(LOGOUT_WAIT, live.session.logout()).await.is_err() {
        live.session.stop().await;
    }
    remove_device(at.app, at.person, at.device);
    if working {
        resume(at.app, at.link).await;
    } else {
        set_error(at.app, at.link, Some("otherAccount")).await;
    }
}

/// A new device whose QR codes ran out while there is time left: a new connection on the same keys brings new codes,
/// so the person has the whole wait to scan one.
async fn reconnect(at: &Here<'_>, left: Duration) {
    let Some(live) = at.app.whatsapp.take_from_driver(at.link, at.generation) else { return };
    live.session.stop().await;
    if let Err(e) = run(at.app, at.person, at.link, at.device, Some(left), live.phone.clone()).await {
        tracing::warn!("cannot get new WhatsApp codes: {e:#}");
        remove_device(at.app, at.person, at.device);
        resume(at.app, at.link).await;
        if !at.app.whatsapp.live().contains_key(at.link) {
            set_error(at.app, at.link, Some("unreachable")).await;
        }
    }
}

/// Runs a stored device only to take it off the account, then removes its keys. WhatsApp keeps a device on the phone's
/// Linked devices until it logs out or stays away for weeks, and a phone has room for only a few.
async fn log_out_stored(app: &App, person: &str, device: &str) {
    let store = store_of(app, person, device);
    if store.exists() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        // Messages a device gets while it is started only to log out are let go.
        let (messages, _dropped) = mpsc::unbounded_channel();
        match app.whatsapp.library().start(&store, None, tx, messages).await {
            Ok(session) => {
                let came = async {
                    while let Some(e) = rx.recv().await {
                        match e {
                            Event::Connected => return true,
                            Event::LoggedOut | Event::Stopped(_) | Event::Qr(_) => return false,
                            _ => {}
                        }
                    }
                    false
                };
                if tokio::time::timeout(LOGOUT_WAIT, came).await.unwrap_or(false) {
                    if tokio::time::timeout(LOGOUT_WAIT, session.logout()).await.is_err() {
                        session.stop().await;
                    }
                } else {
                    tracing::warn!("a WhatsApp device could not be reached to log it out; its keys are removed all the same");
                    session.stop().await;
                }
            }
            Err(e) => tracing::warn!("cannot start a WhatsApp device to log it out: {e:#}"),
        }
    }
    remove_device(app, person, device);
}

/// The device stopped for good. A link that did not finish leaves the working device to run again; a device WhatsApp
/// no longer knows (`forget`) loses its keys.
async fn end(at: &Here<'_>, why: Option<&str>, forget: bool) {
    let Some(live) = at.app.whatsapp.take_from_driver(at.link, at.generation) else { return };
    let linking = live.linking;
    live.session.stop().await;
    if forget {
        remove_device(at.app, at.person, at.device);
    }
    if linking {
        let working = row(at.app, at.link).await.ok().flatten().and_then(|r| r.device);
        if working.is_some() {
            resume(at.app, at.link).await;
            return;
        }
    } else if forget {
        let mut w = at.app.hub.writer().await;
        if let Err(e) = sqlx::query("UPDATE whatsapp_links SET device = NULL WHERE id = ? AND device = ?").bind(at.link).bind(at.device).execute(&mut *w).await {
            tracing::warn!("cannot forget the WhatsApp device: {e}");
        }
    }
    set_error(at.app, at.link, why).await;
}

/// How often kept messages past their time are removed.
const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);

/// Starts every link's working device, keeps the kept messages within their time, and closes the devices when the
/// server stops.
pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        {
            // Requests may come before this runs: one at a time with them, and a link whose device already runs (a
            // link begun since the server started) is left as it is.
            let _turn = app.whatsapp.turns.lock().await;
            let links: Vec<(String, String, Option<String>)> = match sqlx::query_as("SELECT id, person, device FROM whatsapp_links").fetch_all(&app.hub.read).await {
                Ok(links) => links,
                Err(e) => {
                    tracing::error!("cannot read the WhatsApp links: {e:#}");
                    return;
                }
            };
            let mut people: Vec<&str> = links.iter().map(|(_, p, _)| p.as_str()).collect();
            people.sort_unstable();
            people.dedup();
            // A link the server stopped during left a file no row names.
            for person in people {
                if let Err(e) = remove_strays(&app, person).await {
                    tracing::warn!("cannot tidy the WhatsApp keys: {e:#}");
                }
            }
            for (link, _, device) in &links {
                if device.is_some() && !app.whatsapp.live().contains_key(link) {
                    resume(&app, link).await;
                }
            }
        }
        let mut prune = tokio::time::interval(PRUNE_EVERY);
        loop {
            let stop = tokio::select! {
                _ = prune.tick() => false,
                // Only whether it stops is kept: the value seen holds a lock that must not outlive this.
                stop = stopping.wait_for(|stop| *stop) => stop.is_ok(),
            };
            if stop {
                break;
            }
            inbox::prune(&app, crate::now_ms()).await;
        }
        let _turn = app.whatsapp.turns.lock().await;
        let links: Vec<String> = app.whatsapp.live().keys().cloned().collect();
        for link in links {
            if let Some(live) = app.whatsapp.take(&link) {
                if tokio::time::timeout(STOP_WAIT, live.session.stop()).await.is_err() {
                    tracing::warn!("a WhatsApp device did not close in time");
                }
                if live.linking {
                    remove_device(&app, &live.person, &live.device);
                }
            }
        }
    })
}

fn phone_of(given: &LinkWhatsApp) -> Result<Option<String>, Failure> {
    match given.phone.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => Ok(Some(phone_number(p).ok_or_else(|| bad(Key::WhatsappPhone))?)),
        None => Ok(None),
    }
}

pub async fn get(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<WhatsAppLinks>, Failure> {
    Ok(Json(statuses(&app, &me.id).await?))
}

pub async fn post_new(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, b: Body<LinkWhatsApp>) -> Result<Json<WhatsAppStatus>, Failure> {
    let phone = phone_of(&body(b)?)?;
    Ok(Json(link(&app, &me.id, None, phone).await?))
}

pub async fn post_link(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    UrlPath(id): UrlPath<String>,
    b: Body<LinkWhatsApp>,
) -> Result<Json<WhatsAppStatus>, Failure> {
    let phone = phone_of(&body(b)?)?;
    Ok(Json(link(&app, &me.id, Some(&id), phone).await?))
}

pub async fn patch(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    UrlPath(id): UrlPath<String>,
    b: Body<UpdateWhatsApp>,
) -> Result<Json<WhatsAppStatus>, Failure> {
    let change = body(b)?;
    owned(&app, &me.id, &id).await?;
    if change.reads == Some(WhatsAppReads::Unknown) {
        return Err(bad(Key::WhatsappSetting));
    }
    if let Some(reads) = change.reads {
        {
            let mut w = app.hub.writer().await;
            sqlx::query("UPDATE whatsapp_links SET reads = ? WHERE id = ?").bind(reads_word(reads)).bind(&id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
        }
        chats::forget_unread(&app, &id).await?;
    }
    Ok(Json(status(&app, &id).await?))
}

pub async fn delete(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, UrlPath(id): UrlPath<String>) -> Result<Json<WhatsAppLinks>, Failure> {
    Ok(Json(unlink(&app, &me.id, &id).await?))
}

#[cfg(test)]
mod tests {
    use super::phone_number;

    #[test]
    fn a_number_is_taken_as_digits_with_its_country_code() {
        assert_eq!(phone_number("+90 532 123 45 67").as_deref(), Some("905321234567"));
        assert_eq!(phone_number("0090 (532) 123-45-67").as_deref(), Some("905321234567"));
        assert_eq!(phone_number("15551234567").as_deref(), Some("15551234567"));
    }

    #[test]
    fn a_number_without_its_country_code_or_with_letters_is_refused() {
        assert_eq!(phone_number("05321234567"), None);
        assert_eq!(phone_number("5551234"), None);
        assert_eq!(phone_number("90532abc4567"), None);
        assert_eq!(phone_number("90+5321234567"), None);
    }
}
