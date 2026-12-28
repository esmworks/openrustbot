//! A bot's own computer as the app sees it: whether it is asleep, starting or on, whether it has a screen, and who
//! has its mouse and keyboard. Only the bot's owner is told about it, since its screen shows what the bot is signed in
//! to.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The size of every computer's screen, in pixels.
pub const SCREEN_WIDTH: u32 = 1280;
pub const SCREEN_HEIGHT: u32 = 800;

/// Whether the computer runs.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ComputerPhase {
    /// Asleep: stopped, with its files kept.
    #[default]
    Off,
    /// Being made or started (the first start also builds its image, which takes minutes).
    Starting,
    Running,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/bots/{bot}/computer` and the `computer` event.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComputerState {
    pub bot: String,
    pub status: ComputerPhase,
    /// It has a screen: it is made from the server's desktop image, not from one the owner chose.
    pub desktop: bool,
    /// The viewer that took the mouse and keyboard (the id a client gave when it opened the screen); while one has,
    /// the bot's steps on the computer wait for it to be handed back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    /// The bot is doing something on it now.
    pub busy: bool,
    /// A step of the bot's waits for the person in control to hand it back, to go on from there.
    pub waiting: bool,
    /// Its image is being built, the first time a computer is used on this server.
    #[serde(default)]
    pub preparing: bool,
    /// Why the last start failed, while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `POST /api/bots/{bot}/computer/control`: the viewer takes the mouse and keyboard, or gives them back. A viewer
/// takes them only while its screen is open, and gives them back when it closes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComputerControl {
    pub viewer: String,
    pub on: bool,
}

/// The WebSocket of a computer's screen: RFB (the VNC protocol) in binary frames both ways. The viewer's id goes in
/// `?viewer=`; what it sends with the mouse and keyboard reaches the computer only while it has control.
pub fn screen_path(bot: &str) -> String {
    format!("/api/bots/{bot}/computer/screen")
}

/// The bot's own browser on the server as a live screen its owner uses, for a bot whose computer shows no desktop:
/// RFB as on the computer's screen, with the mouse and keyboard always the owner's while it is open.
pub fn browser_screen_path(bot: &str) -> String {
    format!("/api/bots/{bot}/browser/screen")
}

/// `?watch=1` on [`browser_screen_path`]: the owner watches the bot at work in its browser, and takes its mouse and
/// keyboard only when they ask. The server's binary frames are the page's pictures, each a whole JPEG as the browser
/// made it; the app's are RFB's client messages (pointer, key, cut text) with no handshake before them. JSON text
/// frames go both ways: [`BrowserSays`] from the server, [`BrowserSays::Watching`] first of all; [`BrowserAsk`] from the
/// app. A server that sends no [`BrowserSays::Watching`] knows nothing of watching: it speaks RFB's handshake and
/// screen, and the browser is the person's from the start.
pub const BROWSER_WATCH_QUERY: &str = "watch=1";

/// `?watch=1&glance=1` on [`browser_screen_path`]: the app only glances at the bot's browser, for the small picture of
/// its page in the bot's panel while the bot browses. It is spoken as [`BROWSER_WATCH_QUERY`], but the server starts no
/// browser for it, keeps none open for it, takes none of the app's mouse, keys or asks, and does not tell the bot the
/// person looks at its page: they only see it from afar.
pub const BROWSER_GLANCE_QUERY: &str = "watch=1&glance=1";

/// What the server tells the app watching the bot's browser.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserSays {
    /// The person watches; the bot goes on browsing.
    Watching,
    View(BrowserView),
    /// What the person asked could not be done.
    Failed { error: String },
    /// The browser closed: the bot left it unused, or it stopped.
    Closed,
}

/// The bot's browser as the watching app shows it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct BrowserView {
    /// The person holds the browser: its mouse and keyboard are theirs, and the bot's browser steps wait.
    pub held: bool,
    /// The person asked for the browser, and the bot's step in it ends first.
    pub waiting: bool,
    /// The bot's browser tool running now, by its name.
    pub doing: Option<String>,
    pub tabs: Vec<BrowserTab>,
    /// The id of the tab on the screen: the one the bot drives.
    pub shown: String,
    pub back: bool,
    pub forward: bool,
    /// Where the bot's mouse is on the page, in the page's CSS pixels, once it has moved there.
    #[serde(default)]
    pub pointer: Option<[f32; 2]>,
    /// How many times the bot has clicked: a new count is a click where the pointer is.
    #[serde(default)]
    pub clicks: u64,
    /// This server takes [`BrowserAsk::Point`].
    #[serde(default)]
    pub points: bool,
    /// This server takes [`BrowserAsk::Forget`].
    #[serde(default)]
    pub forgets: bool,
    /// The part of the page the person pointed at, which the next message they write there is about.
    #[serde(default)]
    pub pointed: Option<PagePart>,
}

/// A part of a page a person pointed at.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct PagePart {
    /// What it is: `button`, `link`, `input (text)`, else its tag.
    pub what: String,
    /// Its name or words, cut short; empty when it has none, such as a picture without a description.
    pub label: String,
    /// Left, top, width and height in the part of the page in view, in the page's CSS pixels.
    pub place: [f32; 4],
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct BrowserTab {
    pub id: String,
    pub title: String,
    pub url: String,
}

/// What the watching app asks of the bot's browser. All but [`BrowserAsk::Take`] and pointing are done only while the
/// person holds it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserAsk {
    Take,
    Release,
    Back,
    Forward,
    Reload,
    Stop,
    /// An address, or words to search for.
    Open { address: String },
    NewTab,
    Select { tab: String },
    Close { tab: String },
    /// Forgets what the site of this address keeps in the browser: its cookies, the sign-in among them, and what its
    /// pages store. The address is the one the person was asked about, as the page may have gone on since.
    Forget { address: String },
    /// The person used the page the app's browser engine draws, which is theirs and the bot's at once: the bot's next
    /// step in the browser waits for them to pause.
    Touch,
    /// The part of the page at this place, in the page's CSS pixels, is what the person's next message is about. Done
    /// whoever holds the browser, as it changes nothing in the page.
    Point { x: f32, y: f32 },
    /// The next message is about no part of the page after all.
    Unpoint,
}

/// A viewer's id as the server takes it.
pub fn valid_viewer(viewer: &str) -> bool {
    (8..=64).contains(&viewer.len()) && viewer.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The WebSocket the owner's app keeps open while the computer runs, to answer the sites in the computer's browser that
/// ask for a security key (WebAuthn) with the key plugged into the owner's own machine. JSON text frames: [`KeyAsk`]
/// from the server, [`KeyAnswer`] from the app. The latest app to open it is the one asked.
/// `GET`: the desktop app offers its computer as the way out to the web for its person's bots' browsers, as a
/// WebSocket of binary frames (see the `egress` crate).
pub const EGRESS_PATH: &str = "/api/egress";
/// The header the desktop app names its own time zone in when it offers its computer, by its IANA name: a bot's
/// browser that leaves from there keeps that clock, so the address a site sees and the time the page reads agree.
pub const EGRESS_ZONE_HEADER: &str = "x-orb-time-zone";

pub fn keys_path(bot: &str) -> String {
    format!("/api/bots/{bot}/computer/keys")
}

/// From the server on the keys WebSocket.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum KeyAsk {
    /// A site asks for the key; the app asks the owner first.
    Request(KeyRequest),
    /// The site stopped waiting (its page closed, or it timed out): the app stops asking.
    Cancel { id: i64 },
    #[serde(other)]
    Unknown,
}

/// Whether a site makes a new credential on the key or signs in with one.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum KeyCeremony {
    /// `navigator.credentials.create()`
    Create,
    /// `navigator.credentials.get()`
    Get,
}

/// One request of a site. `origin` and `rp_id` are the browser's, checked by the server to belong together.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeyRequest {
    pub id: i64,
    pub kind: KeyCeremony,
    /// The page's origin, `https://host[:port]`.
    pub origin: String,
    /// The relying party the credential belongs to: the origin's host or a domain above it.
    pub rp_id: String,
    /// The options the page passed, as WebAuthn's JSON form (`PublicKeyCredentialCreationOptionsJSON` or
    /// `PublicKeyCredentialRequestOptionsJSON`).
    pub options: String,
}

/// The app's answer to a [`KeyRequest`]: the credential as `PublicKeyCredential.toJSON()` gives it, or why not.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeyAnswer {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<KeyError>,
}

/// A `DOMException` for the page: `name` is one of WebAuthn's (`NotAllowedError`, `InvalidStateError`, ...).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct KeyError {
    pub name: String,
    pub message: String,
}

/// `GET`, as a WebSocket: the desktop app offers its machine's screen to the bots of the person signed in
/// (`MacTell::Offer`), and carries out their steps on it.
pub const THIS_MAC_PATH: &str = "/api/computer/this-mac";

/// The longest side of a picture of this machine's screen sent to a bot, in pixels; the steps' places are in it.
pub const THIS_MAC_PICTURE_MAX: u32 = 1440;

/// A mouse button.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum MacButton {
    #[default]
    Left,
    Right,
    Middle,
}

/// A step a bot takes on this machine's screen. Places are pixels of the last picture of it, from its top left.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MacStep {
    Look,
    Click {
        x: u32,
        y: u32,
        #[serde(default)]
        button: MacButton,
        /// 2 for a double click.
        #[serde(default = "one")]
        count: u8,
        /// Keys held meanwhile: shift, ctrl, alt (option), cmd.
        #[serde(default)]
        modifiers: Vec<String>,
    },
    Type {
        text: String,
    },
    /// A key by its name (`return`, `tab`, `escape`, `left`, `a`, `f5`...), with the keys held meanwhile.
    Key {
        key: String,
        #[serde(default)]
        modifiers: Vec<String>,
    },
    Scroll {
        x: u32,
        y: u32,
        /// Lines; negative goes up or left.
        #[serde(default)]
        down: i32,
        #[serde(default)]
        right: i32,
    },
    Drag {
        from_x: u32,
        from_y: u32,
        to_x: u32,
        to_y: u32,
    },
}

fn one() -> u8 {
    1
}

/// From the server on the WebSocket: a step of one of the bots offered.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MacAsk {
    pub id: i64,
    pub bot: String,
    pub step: MacStep,
}

/// From the server on the WebSocket: the person let the bot use the screen from now on, on a card in its chat; the
/// app keeps it among those that need not ask.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MacAlways {
    pub always: String,
}

/// From the app on the WebSocket.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MacTell {
    /// Each offer replaces the last. With `ask`, every bot of the person's may use the screen once they say yes on a
    /// card in its chat; `bots` use it without asking. With `here`, the app itself asks the person on its machine
    /// instead, and answers a step only once they said yes there: the only offer a server on another machine takes, as
    /// a yes it gave for the person could be anyone's who runs that server.
    Offer {
        bots: Vec<String>,
        #[serde(default)]
        ask: bool,
        #[serde(default)]
        here: bool,
    },
    /// The step was taken: the screen afterwards, a PNG in base64, and its size.
    Done { id: i64, png: String, width: u32, height: u32 },
    Failed { id: i64, why: String },
    #[serde(other)]
    Unknown,
}

/// The WebSocket on which the desktop app lends the server the Chromium engine it runs and draws, on this computer's
/// own server: the server asks for a bot's tab, then drives it over the engine's DevTools port as any browser it runs.
pub const ENGINE_PATH: &str = "/api/computer/engine";

/// From the server on the engine WebSocket.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineAsk {
    /// Opens a tab at `url` in the context named `context`, which keeps its sign-ins in a folder of its own.
    Open { id: i64, context: String, url: String },
    /// Closes the tab; the engine quits once it has none.
    Close { tab: u64 },
    /// Runs the engine bundle at `app`, which the server installed in the app's data folder; sent before the first tab
    /// is asked for, and again when a newer one is installed.
    Use { app: String },
    #[serde(other)]
    Unknown,
}

/// From the app on the engine WebSocket.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineTell {
    /// The app can run the engine: each link starts with it. `own` when the app was given an engine of its own to run
    /// (a development build), so the server need install none.
    Offer {
        #[serde(default)]
        own: bool,
    },
    /// The tab is open: its number in the app, its DevTools target and the engine's DevTools port.
    Opened { id: i64, tab: u64, target: String, port: u16 },
    Failed { id: i64, why: String },
    /// The tab closed in the app, by the person or with the engine.
    Closed { tab: u64 },
    #[serde(other)]
    Unknown,
}
