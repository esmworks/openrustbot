//! The screen of the person's own machine, used by a bot as a person would: it looks at it and uses the mouse and
//! keyboard there. Only while the desktop app there offers it over a WebSocket: the app takes each step itself, as only
//! it has the system's leave to see the screen and to move the mouse. With the app closed the bot is offered none of
//! these tools. The app shows while a bot uses the screen and stops it at a press.
//!
//! On the desktop app's own server a bot of the person's own asks on a card in its chat the first time in a turn,
//! unless the person let it use the screen from now on; that choice is kept by the app, on that machine, and the server
//! keeps none of its own.
//!
//! On a server elsewhere whoever runs it could answer such a card, and so reach into a machine that is not theirs.
//! There the app asks the person itself, on the machine, and this side only passes the steps on; an app that would leave
//! the asking to the server is offered to nobody. Each person's links serve their own bots alone. The same holds on one
//! machine's own server for a link from another machine of its owner's: the app there asks.
//!
//! A person may have the app open on several machines. Each keeps its link, and the newest that offers the screen is the
//! one used; when that changes in the middle of a chat's work, the bot has to look before it acts, as the picture it has
//! is of another screen.

use crate::App;
use crate::access::Caller as Person;
use crate::api::AppState;
use crate::cards::Allowed;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use axum::extract::State;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use i18n::{Key, Text};
use protocol::computer::{MacAlways, MacAsk, MacButton, MacStep, MacTell, THIS_MAC_PICTURE_MAX};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// How long a step may take on the machine, the picture after it included.
const STEP_WAIT: Duration = Duration::from_secs(60);
/// How much longer one may take when the app asks the person first: longer than the app waits for their answer, so the
/// bot hears why.
const ASKED_THERE: Duration = Duration::from_secs(150);
/// The longest text typed in one step.
const TYPE_MAX: usize = 4000;
const MODIFIERS: [&str; 4] = ["shift", "ctrl", "alt", "cmd"];
const PING: Duration = Duration::from_secs(25);
/// How long a link says nothing, not even to a ping, before it is taken for gone: a machine that fell asleep leaves its
/// link standing, and would be asked instead of one that is awake.
const SILENT: Duration = Duration::from_secs(80);

type Answer = Result<(Vec<u8>, u32, u32), String>;

/// A link of a person's app while it is open: whether a bot may ask for the screen, whether the app does the asking, the
/// bots that need not ask, and the steps sent and not yet answered.
struct Held {
    number: u64,
    person: String,
    ask: bool,
    here: bool,
    always: HashSet<String>,
    asks: mpsc::UnboundedSender<String>,
    waiting: HashMap<i64, oneshot::Sender<Answer>>,
}

impl Held {
    /// Whether `bot` may use the screen, asking first or not, for `person`.
    fn takes(&self, bot: &str, person: &str) -> bool {
        self.person == person && (self.ask || self.always.contains(bot))
    }
}

/// A chat's turn, in which the person said yes or no once.
type Turn = (String, String);

#[derive(Default)]
pub struct ThisMac {
    /// The links open, the newest last.
    held: Mutex<Vec<Held>>,
    /// By chat, the link whose screen its bot saw last.
    seen: Mutex<HashMap<String, u64>>,
    links: AtomicU64,
    steps: AtomicI64,
    /// By chat, the messages a published page sent that no turn has taken yet: the page opens without a sign-in, so
    /// its words are not the person's, and a turn that takes them never drives the person's screen (`runner`).
    pages: Mutex<HashMap<String, HashSet<String>>>,
    /// Chats whose page messages were handed to the bot without their ids, held while it was paused.
    held_pages: Mutex<HashSet<String>>,
    /// Turns in which the person let the bot use the screen this once, or said no.
    said: Mutex<HashMap<Turn, bool>>,
}

impl ThisMac {
    /// A page sent `message` in the chat.
    pub fn page_spoke(&self, chat: &str, message: &str) {
        self.pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(chat.to_owned()).or_default().insert(message.to_owned());
    }

    /// The words left in the chat are handed to its bot without their messages (`bot_chats_follow::hand_held_words`): a page's
    /// among them make the next turn the page's.
    pub fn handing_held(&self, chat: &str) {
        let had = self.pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat).is_some_and(|w| !w.is_empty());
        if had {
            self.held_pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned());
        }
    }

    /// The person took the message back before a turn took it.
    pub fn taken_back(&self, chat: &str, message: &str) {
        if let Some(waiting) = self.pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(chat) {
            waiting.remove(message);
        }
    }

    /// A turn starts in the chat with the saved messages `taken` and, with `unnamed`, words handed without theirs.
    /// Says whether a page's words are among them.
    pub fn turn_takes(&self, chat: &str, taken: &[String], unnamed: bool) -> bool {
        let mut page = unnamed && self.held_pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat);
        let mut pages = self.pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(waiting) = pages.get_mut(chat) {
            for id in taken {
                page |= waiting.remove(id);
            }
            if waiting.is_empty() {
                pages.remove(chat);
            }
        }
        page
    }

    fn said(&self, turn: &Turn) -> Option<bool> {
        self.said.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(turn).copied()
    }

    fn say(&self, turn: Turn, yes: bool) {
        let mut said = self.said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // The turns of a long day are few; a link that has seen very many forgets the oldest choices with them.
        if said.len() > 1000 {
            said.clear();
        }
        said.insert(turn, yes);
    }

    /// The link whose screen `bot` uses for `person`, and whether the server need not ask before a step on it: the
    /// person let the bot from now on, or their app asks.
    fn link(&self, bot: &str, person: &str) -> Option<(u64, bool)> {
        self.with(|h| h.iter().rev().find(|h| h.takes(bot, person)).map(|h| (h.number, h.here || h.always.contains(bot))))
    }

    /// Whether the chat's bot last saw the screen of another link than `number`.
    fn moved(&self, chat: &str, number: u64) -> bool {
        self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|seen| *seen != number)
    }

    fn saw(&self, chat: &str, number: u64) {
        let mut seen = self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if seen.len() > 1000 {
            seen.clear();
        }
        seen.insert(chat.to_owned(), number);
    }

    /// The person let the bot use the screen from now on: the app of the link asked about keeps it so.
    fn keep_always(&self, bot: &str, number: u64) {
        self.with(|h| {
            if let Some(held) = h.iter_mut().find(|h| h.number == number) {
                held.always.insert(bot.to_owned());
                if let Ok(text) = serde_json::to_string(&MacAlways { always: bot.to_owned() }) {
                    let _ = held.asks.send(text);
                }
            }
        });
    }

    fn with<R>(&self, f: impl FnOnce(&mut Vec<Held>) -> R) -> R {
        f(&mut self.held.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Whether `bot` may use the screen, asking first or not, in a chat of `person`'s: the machine's own person, not
    /// someone the bot is shared with.
    pub fn offers(&self, bot: &str, person: &str) -> bool {
        self.link(bot, person).is_some()
    }

    fn attach(&self, person: &str, asks: mpsc::UnboundedSender<String>) -> u64 {
        let number = self.links.fetch_add(1, Ordering::Relaxed) + 1;
        self.with(|h| h.push(Held { number, person: person.to_owned(), ask: false, here: false, always: HashSet::new(), asks, waiting: HashMap::new() }));
        number
    }

    fn detach(&self, number: u64) {
        self.with(|h| h.retain(|held| held.number != number));
    }

    fn offer(&self, number: u64, always: HashSet<String>, ask: bool, here: bool) {
        self.with(|h| {
            if let Some(held) = h.iter_mut().find(|held| held.number == number) {
                held.always = always;
                held.ask = ask;
                held.here = here;
            }
        });
    }

    fn answer(&self, number: u64, id: i64, answer: Answer) {
        let waiting = self.with(|h| h.iter_mut().find(|held| held.number == number).and_then(|held| held.waiting.remove(&id)));
        if let Some(waiting) = waiting {
            let _ = waiting.send(answer);
        }
    }

    /// Whether a step sent on the link waits for its answer.
    fn waits(&self, number: u64) -> bool {
        self.with(|h| h.iter().any(|held| held.number == number && !held.waiting.is_empty()))
    }

    /// Sends the step to the app of the link `number`, and to no other, as what the person was asked was about that one;
    /// then waits for the screen after it.
    async fn step(&self, bot: &str, person: &str, number: u64, step: MacStep) -> anyhow::Result<(Vec<u8>, u32, u32)> {
        let id = self.steps.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        let sent = self.with(|h| {
            let held = h.iter_mut().find(|held| held.number == number && held.takes(bot, person))?;
            let text = serde_json::to_string(&MacAsk { id, bot: bot.to_owned(), step }).ok()?;
            held.waiting.insert(id, tx);
            held.asks.send(text).ok()?;
            Some(if held.here { STEP_WAIT + ASKED_THERE } else { STEP_WAIT })
        });
        let Some(wait) = sent else {
            bail!("You may not use the person's screen now: they took it back, or their app is closed. Do not try again unless they ask.");
        };
        let answer = tokio::time::timeout(wait, rx).await;
        self.with(|h| {
            if let Some(held) = h.iter_mut().find(|held| held.number == number) {
                held.waiting.remove(&id);
            }
        });
        match answer {
            Ok(Ok(Ok(shot))) => Ok(shot),
            Ok(Ok(Err(why))) => bail!("{why}"),
            Ok(Err(_)) => bail!("The person stopped you using their screen, or their app closed. Do not try again unless they ask."),
            Err(_) => bail!("The person's machine did not take the step in {} seconds.", wait.as_secs()),
        }
    }
}

/// `GET THIS_MAC_PATH`: a person's desktop app offers its machine's screen, as a WebSocket.
pub async fn socket(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Person>, upgrade: WebSocketUpgrade) -> Response {
    // On the app's own server only its owner's machines are used, whoever else is signed in.
    if app.config.local && caller.role != protocol::account::Role::Owner {
        return StatusCode::FORBIDDEN.into_response();
    }
    upgrade
        .on_upgrade(move |socket| async move {
            let person = caller.person.id.clone();
            let (asks, rx) = mpsc::unbounded_channel();
            let number = app.this_mac.attach(&person, asks);
            tracing::info!(person, "a machine's screen is offered to its person's bots");
            carry(&app, &person, number, socket, rx).await;
            app.this_mac.detach(number);
            tracing::info!(person, "a machine's screen is no longer offered");
        })
        .into_response()
}

async fn carry(app: &App, person: &str, number: u64, mut socket: WebSocket, mut asks: mpsc::UnboundedReceiver<String>) {
    let mut stopping = app.stopping.subscribe();
    let mut ping = tokio::time::interval(PING);
    ping.tick().await;
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _ = async { stopping.wait_for(|s| *s).await.map(|_| ()) } => return,
            msg = socket.recv() => {
                heard = tokio::time::Instant::now();
                match msg {
                    Some(Ok(WsMessage::Text(text))) => match serde_json::from_str::<MacTell>(&text) {
                        Ok(MacTell::Offer { bots, ask, here: false }) if app.config.local => app.this_mac.offer(number, own_bots(app, person, bots).await, ask, false),
                        Ok(MacTell::Offer { ask, here, .. }) => app.this_mac.offer(number, HashSet::new(), ask && here, here),
                        Ok(MacTell::Done { id, png, width, height }) => {
                            let answer = base64::engine::general_purpose::STANDARD.decode(png).map(|p| (p, width, height)).map_err(|_| "The picture of the screen did not come whole.".to_owned());
                            app.this_mac.answer(number, id, answer);
                        }
                        Ok(MacTell::Failed { id, why }) => app.this_mac.answer(number, id, Err(why)),
                        Ok(MacTell::Unknown) | Err(_) => {}
                    },
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return,
                    Some(Ok(_)) => {}
                }
            }
            ask = asks.recv() => match ask {
                Some(text) => {
                    if socket.send(WsMessage::Text(text.into())).await.is_err() {
                        return;
                    }
                }
                None => return,
            },
            _ = ping.tick() => {
                // The app reads nothing while it takes a step, and one may wait minutes for the person.
                if heard.elapsed() > SILENT && !app.this_mac.waits(number) {
                    return;
                }
                if socket.send(WsMessage::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// The bots among `bots` that are the person's own: nobody offers another's bot their screen.
async fn own_bots(app: &App, person: &str, bots: Vec<String>) -> HashSet<String> {
    let mut own = HashSet::new();
    for bot in bots {
        if let Ok(Some((owner, _))) = app.hub.bot(&bot).await
            && owner == person
        {
            own.insert(bot);
        }
    }
    own
}

/// Whether the bot is offered the screen's tools in the caller's chat.
pub fn offered(app: &App, caller: &Caller) -> bool {
    app.this_mac.offers(&caller.bot, &caller.person)
}

pub fn is_tool(name: &str) -> bool {
    tools().iter().any(|t| t.name == name)
}

pub fn tools() -> Vec<Tool> {
    let x = json!({ "type": "integer", "minimum": 0, "maximum": THIS_MAC_PICTURE_MAX, "description": "Pixels from the left edge of the last picture of the screen." });
    let y = json!({ "type": "integer", "minimum": 0, "maximum": THIS_MAC_PICTURE_MAX, "description": "Pixels from the top edge of the last picture of the screen." });
    let modifiers = json!({ "type": "array", "items": { "enum": MODIFIERS }, "maxItems": 4, "description": "Keys held meanwhile: shift, ctrl, alt (option), cmd." });
    vec![
        Tool {
            name: "mac_screenshot",
            description: "Look at the screen of the person's own Mac, the one they sit at: their real apps, windows, files \
                          and signed-in accounts, which they let you use. Returns a picture of the main display. Use it only \
                          for what is on their Mac alone (an app, a file, an account signed in there); work that needs \
                          nothing of theirs goes in your browser or on your own computer. Act on it as carefully as you \
                          would on someone's desk while they watch: do only what the chat asked for, never send, buy, \
                          delete or change settings without asking them first, and stop when they take the screen back.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        Tool {
            name: "mac_click",
            description: "Click on the person's Mac screen at x, y (pixels of the last picture). Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": {
                "x": x, "y": y,
                "button": { "enum": ["left", "right", "middle"] },
                "double": { "type": "boolean", "description": "A double click." },
                "modifiers": modifiers,
            }, "required": ["x", "y"] }),
        },
        Tool {
            name: "mac_type",
            description: "Type text on the person's Mac, where the keyboard focus is. A line break presses Return, which sends \
                          the message in a chat app such as Messages, Slack or WhatsApp. Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": { "text": { "type": "string", "maxLength": TYPE_MAX } }, "required": ["text"] }),
        },
        Tool {
            name: "mac_key",
            description: "Press a key on the person's Mac, by its name (return, tab, escape, delete, space, up, down, left, right, home, end, pageup, pagedown, f1-f12, or a letter or digit), with keys held meanwhile; e.g. key \"c\" with [\"cmd\"] to copy. Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": { "key": { "type": "string" }, "modifiers": modifiers }, "required": ["key"] }),
        },
        Tool {
            name: "mac_scroll",
            description: "Scroll on the person's Mac with the pointer at x, y: down (negative for up) and right (negative for left), in lines. Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": { "x": x, "y": y, "down": { "type": "integer" }, "right": { "type": "integer" } }, "required": ["x", "y"] }),
        },
        Tool {
            name: "mac_drag",
            description: "Drag with the left button on the person's Mac, from one place to another. Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": { "from_x": x, "from_y": y, "to_x": x, "to_y": y }, "required": ["from_x", "from_y", "to_x", "to_y"] }),
        },
    ]
}

fn place(args: &Value, key: &str) -> anyhow::Result<u32> {
    let n = args[key].as_u64().with_context(|| format!("{key} is needed"))?;
    if n > u64::from(THIS_MAC_PICTURE_MAX) {
        bail!("{key} is outside the picture of the screen");
    }
    Ok(u32::try_from(n)?)
}

fn modifiers(args: &Value) -> anyhow::Result<Vec<String>> {
    let Some(given) = args["modifiers"].as_array() else { return Ok(vec![]) };
    given
        .iter()
        .map(|m| match m.as_str() {
            Some(m) if MODIFIERS.contains(&m) => Ok(m.to_owned()),
            _ => bail!("modifiers are shift, ctrl, alt and cmd"),
        })
        .collect()
}

/// The step a tool call asks for.
pub fn step(name: &str, args: &Value) -> anyhow::Result<MacStep> {
    Ok(match name {
        "mac_screenshot" => MacStep::Look,
        "mac_click" => MacStep::Click {
            x: place(args, "x")?,
            y: place(args, "y")?,
            button: match args["button"].as_str() {
                None | Some("left") => MacButton::Left,
                Some("right") => MacButton::Right,
                Some("middle") => MacButton::Middle,
                Some(other) => bail!("{other:?} is not a mouse button"),
            },
            count: if args["double"].as_bool() == Some(true) { 2 } else { 1 },
            modifiers: modifiers(args)?,
        },
        "mac_type" => {
            let text = args["text"].as_str().context("text is needed")?;
            if text.chars().count() > TYPE_MAX {
                bail!("At most {TYPE_MAX} characters are typed at once.");
            }
            MacStep::Type { text: text.to_owned() }
        }
        "mac_key" => MacStep::Key { key: args["key"].as_str().context("key is needed")?.to_lowercase(), modifiers: modifiers(args)? },
        "mac_scroll" => MacStep::Scroll {
            x: place(args, "x")?,
            y: place(args, "y")?,
            down: args["down"].as_i64().unwrap_or(0).clamp(-50, 50) as i32,
            right: args["right"].as_i64().unwrap_or(0).clamp(-50, 50) as i32,
        },
        "mac_drag" => MacStep::Drag { from_x: place(args, "from_x")?, from_y: place(args, "from_y")?, to_x: place(args, "to_x")?, to_y: place(args, "to_y")? },
        other => bail!("{other} is not a tool of the screen"),
    })
}

/// Takes the step on the person's machine and gives the screen afterwards.
pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<(String, Vec<u8>)> {
    if !offered(app, caller) {
        bail!("You may not use the person's screen now. Do not try again unless they ask.");
    }
    // A routine's, a task's, another bot's, a page's or a script's turn, or work between turns, has no person
    // watching who asked for it: the screen is theirs, so it is used only in a turn their own message started.
    if !crate::cards::person_here(app, caller).await || app.runners.woken_by_page(&caller.chat) || app.runners.asked(&caller.chat) {
        bail!("The person's screen is used only in a turn their own message in the app started, not in a routine's, \
               another bot's, a page's or a script's with an ask key, nor between turns. Tell them what you would do \
               there instead.");
    }
    // Others write in a shared chat, also into a turn the person started, and their words are not the person's.
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    if chat.guest.is_some() || app.hub.is_together(&chat.id) {
        bail!("Here someone other than the person writes too, so their screen is not used from this chat; they can ask \
               you in a chat of their own.");
    }
    let step = step(name, args)?;
    let name = match app.hub.bot(&caller.bot).await? {
        Some((owner, bot)) if owner == caller.person => bot.name,
        _ => bail!("Only the person's own bots use their screen."),
    };
    let Some((link, need_not_ask)) = app.this_mac.link(&caller.bot, &caller.person) else {
        bail!("The person took their screen back, or their app closed. Do not try again unless they ask.");
    };
    if step != MacStep::Look && app.this_mac.moved(&caller.chat, link) {
        bail!("The person's screen is another one now than in your last picture, or their app was away meanwhile. Look at it first.");
    }
    if !need_not_ask {
        let turn = (caller.chat.clone(), app.hub.running_turn(&caller.chat).await.unwrap_or_default());
        match app.this_mac.said(&turn) {
            Some(true) => {}
            Some(false) => bail!("The person did not let you use their screen in this turn. Do not ask again; go on without it."),
            None => {
                let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
                let question = Text::with(Key::ThisMacAsk, [("bot", name)]).render(locale);
                let detail = Text::from(Key::ThisMacAskDetail).render(locale);
                match crate::cards::allow(app, caller, &question, &detail, Key::ThisMacAllowAlways).await? {
                    Allowed::Once => app.this_mac.say(turn, true),
                    Allowed::Always => app.this_mac.keep_always(&caller.bot, link),
                    Allowed::No => {
                        app.this_mac.say(turn, false);
                        bail!("The person did not let you use their screen. Do not ask again in this turn; go on without it.");
                    }
                    Allowed::Expired => bail!("The person did not answer whether you may use their screen. Go on without it."),
                }
            }
        }
    }
    let (png, width, height) = app.this_mac.step(&caller.bot, &caller.person, link, step).await?;
    app.this_mac.saw(&caller.chat, link);
    Ok((format!("The person's screen ({width}x{height} pixels)."), png))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_call_becomes_the_step_it_names_and_nothing_outside_the_picture() {
        assert_eq!(step("mac_screenshot", &json!({})).unwrap(), MacStep::Look);
        assert_eq!(
            step("mac_click", &json!({ "x": 10, "y": 20, "double": true, "modifiers": ["cmd"] })).unwrap(),
            MacStep::Click { x: 10, y: 20, button: MacButton::Left, count: 2, modifiers: vec!["cmd".into()] }
        );
        assert_eq!(step("mac_key", &json!({ "key": "Return" })).unwrap(), MacStep::Key { key: "return".into(), modifiers: vec![] });
        assert!(step("mac_click", &json!({ "x": THIS_MAC_PICTURE_MAX + 1, "y": 0 })).is_err());
        assert!(step("mac_click", &json!({ "x": 1, "y": 1, "modifiers": ["fn"] })).is_err());
        assert!(step("mac_type", &json!({ "text": "a".repeat(TYPE_MAX + 1) })).is_err());
        assert!(tools().iter().all(|t| is_tool(t.name)));
    }
}
