//! The bots at the edge of the screen: a strip of dark glass that stays beside whatever app is in front, with the
//! faces of the bots the person put on it. A press on a face opens a small chat beside the strip, so a word with a bot
//! takes no switch to the app ([`chat`]); the plus adds a bot, and a second press of the mouse on a face takes it off
//! ([`strip`]). Settings has a page for where it stands and what it shows ([`page`]).
//!
//! It is an overlay of its own, with its own state, as the strip at the top of the screen is (`crate::island`): the
//! window feeds it ([`feed`]) whenever the server's news has been taken in, which goes on while the window is closed,
//! and it sends words, answers and openings back through the app's handle. Its surface is transparent and lets clicks
//! through wherever nothing is drawn.

use crate::island::Waiting;
use crate::text::t;
use crate::{Host, Incoming};
use protocol::{Author, Bot, CardValue, ChatMessage};
use rune::{
    Align, AppHandle, Cx, DisplayTarget, El, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions,
    OverlayPlacement, OverlaySpec, ScreenEdge, TextEdit, Tx,
};
use std::cell::RefCell;
use std::collections::HashMap;

mod chat;
mod choices;
pub(crate) mod page;
mod strip;
mod wall;

pub(crate) use choices::Choices;
use choices::{Screen, Side};

/// Room for the strip at its largest with a chat beside it; the surface is see-through around them.
const ROOM: (f32, f32) = (480.0, 680.0);
/// How long the dock stays once the pointer has left it, before it goes out of sight, in seconds.
const LINGER: f64 = 0.7;
/// The most of a chat's latest messages the dock shows; the whole of it is in the app.
const SHOWN: usize = 30;
/// The window level of a menu-bar item, above every app's windows.
const ABOVE: isize = 25;
/// One above the desktop's icons, so the dock takes clicks there and every window covers it.
const DESKTOP: isize = -2_147_483_602;

/// A bot on the dock.
#[derive(Clone, Debug, Default, PartialEq)]
struct Face {
    bot: Bot,
    unread: bool,
    /// It waits on the person.
    asks: bool,
    works: bool,
    /// The person did not put it here: it came with something new.
    guest: bool,
}

/// A line of a chat.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    id: String,
    mine: bool,
    words: String,
}

/// The open chat.
#[derive(Clone, Debug, Default, PartialEq)]
struct Talk {
    bot: String,
    /// None until the first words make one.
    chat: Option<String>,
    lines: Vec<Line>,
    works: bool,
    card: Option<Waiting>,
    /// Why the last words did not go.
    stuck: Option<String>,
}

/// What the window gives the dock.
#[derive(Clone, Debug, Default, PartialEq)]
struct Feed {
    choices: Choices,
    faces: Vec<Face>,
    /// The bots that can be put on the dock.
    others: Vec<Bot>,
    talk: Option<Talk>,
}

/// What is open beside the strip.
#[derive(Clone, Debug, Default, PartialEq)]
enum Beside {
    #[default]
    Nothing,
    /// The bots to add.
    Add,
    /// What can be done with a bot on the dock.
    About(String),
    /// The chat with a bot.
    Chat(String),
}

/// What the dock asks of the app.
#[derive(Debug, PartialEq)]
enum Out {
    /// The person looks at this bot's chat here.
    Look { bot: String },
    /// They no longer look at the one that was open.
    Leave,
    Send { bot: String, words: String },
    Answer { card: String, values: Vec<CardValue> },
    /// The bot's chat in the app, `chat` when one is open here.
    Open { bot: String, chat: Option<String> },
    Add { bot: String },
    Remove { bot: String },
    Settings,
}

pub(crate) struct Dock {
    /// None in tests, where what the dock asks of the app is kept in `asked` instead.
    app: Option<AppHandle<Host>>,
    #[cfg(test)]
    asked: Vec<Out>,
    feed: Feed,
    beside: Beside,
    /// What is being written to each bot, kept while another chat is open.
    drafts: HashMap<String, TextEdit>,
    /// Taken by the box of a chat that closed while it was written in.
    stray: TextEdit,
    /// The card answered here, until the server says so.
    answered: Option<String>,
    /// The pointer is on the strip.
    inside: bool,
    /// When the dock goes out of sight, on its own clock.
    until: Option<f64>,
    /// It is out of sight.
    tucked: bool,
}

/// The chat the dock shows.
struct Looking {
    bot: String,
    chat: Option<String>,
    /// The first words are on their way to a chat still being made.
    making: bool,
}

thread_local! {
    static HANDLE: RefCell<Option<OverlayHandle<Dock>>> = const { RefCell::new(None) };
    static LAST: RefCell<Option<Feed>> = const { RefCell::new(None) };
    static LOOKING: RefCell<Option<Looking>> = const { RefCell::new(None) };
    /// The display and edge the dock was last put at.
    static PLACED: RefCell<Option<(DisplayTarget, Side)>> = const { RefCell::new(None) };
}

fn with_handle(f: impl FnOnce(&OverlayHandle<Dock>)) {
    HANDLE.with_borrow(|h| {
        if let Some(h) = h {
            f(h);
        }
    });
}

/// Changes the dock's state from the app's side.
fn tell(f: impl FnOnce(&mut Dock) + Send + 'static) {
    with_handle(|h| {
        h.update(move |st: &mut Dock, tx: &mut Tx| {
            f(st);
            tx.request_poll();
            tx.instant();
        });
    });
}

/// Adds the dock to the app, hidden until it is switched on and there is a bot.
pub(crate) fn install(app: &mut rune::App<Host>) {
    let spec = OverlaySpec::new("OpenRustBot", ROOM, view).options(OverlayOptions {
        placement: Some(at_edge(Side::Right)),
        level: OverlayLevel::Status,
        keys: KeyPolicy::OnDemand,
        input: OverlayInput::Regions,
        ..Default::default()
    });
    let handle = app.overlay(spec.poll(poll).on_key(on_key).on_focus(on_focus), Dock::new(Some(app.handle())));
    HANDLE.with_borrow_mut(|h| *h = Some(handle));
}

fn at_edge(side: Side) -> OverlayPlacement {
    let edge = if side == Side::Left { ScreenEdge::Left } else { ScreenEdge::Right };
    OverlayPlacement::Edge { edge, margin: 0.0, align: Align::Center, inset: 0.0 }
}

/// The display that was chosen, or the main one while that is not connected.
fn display(screen: &Screen) -> DisplayTarget {
    match screen {
        Screen::Main => DisplayTarget::Primary,
        Screen::Pointer => DisplayTarget::UnderPointer,
        Screen::Named(name) => rune::displays()
            .into_iter()
            .find(|d| d.name.as_deref() == Some(name.as_str()))
            .and_then(|d| d.id)
            .map_or(DisplayTarget::Primary, DisplayTarget::Id),
    }
}

/// Puts the dock on its display and edge, when they changed since.
fn place(choices: &Choices) {
    let at = (display(&choices.screen), choices.side);
    if PLACED.with_borrow(|p| p.as_ref() == Some(&at)) {
        return;
    }
    with_handle(|h| {
        h.set_follow_pointer(choices.screen == Screen::Pointer);
        h.set_display(at.0.clone());
        h.set_placement(Some(at_edge(at.1)));
    });
    PLACED.with_borrow_mut(|p| *p = Some(at));
}

/// The chat the dock shows, which the person reads there.
pub(crate) fn shown() -> Option<String> {
    LOOKING.with_borrow(|l| l.as_ref().and_then(|l| l.chat.clone()))
}

/// Gives the dock what is new, when that changed since it was last given.
pub(crate) fn feed(s: &Host) {
    if HANDLE.with_borrow(Option::is_none) {
        return;
    }
    let feed = if s.prefs.dock.on && s.me.is_some() { gather(s) } else { Feed::default() };
    let shows = feed.choices.on;
    let showed = LAST.with_borrow(|l| l.as_ref().is_some_and(|l| l.choices.on));
    if LAST.with_borrow(|l| l.as_ref() == Some(&feed)) || !(shows || showed) {
        return;
    }
    LAST.with_borrow_mut(|l| *l = Some(feed.clone()));
    if shows {
        place(&feed.choices);
    }
    tell(move |st| st.take(feed));
    if shows != showed {
        with_handle(|h| {
            if shows {
                h.show();
            } else {
                h.release_keys();
                h.hide();
            }
        });
    }
}

/// An answer sent from the dock did not reach the server: its card can be answered again.
pub(crate) fn answer_failed() {
    tell(|st| st.answered = None);
}

fn gather(s: &Host) -> Feed {
    let choices = s.prefs.dock.clone();
    let looked = LOOKING.with_borrow(|l| l.as_ref().map(|l| l.bot.clone()));
    let face = |bot: &Bot, guest: bool| Face {
        unread: choices.dots && s.bot_unread(&bot.id),
        asks: s.waiting(&bot.id).is_some(),
        works: s.chats_of(&bot.id).iter().any(|c| c.thread_of.is_none() && s.store.live(&c.id).is_some()),
        bot: bot.clone(),
        guest,
    };
    let live: Vec<&Bot> = s.store.bots().iter().filter(|b| b.archived != Some(true)).collect();
    let mut faces: Vec<Face> = choices.bots.iter().filter_map(|id| live.iter().find(|b| &b.id == id)).map(|b| face(b, false)).collect();
    let mut others: Vec<Bot> = live.into_iter().filter(|b| !choices.bots.contains(&b.id)).cloned().collect();
    others.sort_by_key(|b| b.name.to_lowercase());
    // One whose chat is open stays, though reading it left it nothing new.
    let comes = |b: &&Bot| looked.as_deref() == Some(b.id.as_str()) || (choices.guests && !s.is_muted(&b.id) && (s.bot_unread(&b.id) || s.waiting(&b.id).is_some()));
    faces.extend(others.iter().filter(comes).map(|b| face(b, true)));
    let talk = LOOKING.with_borrow(|l| l.as_ref().map(|l| talk(s, l)));
    Feed { choices, faces, others, talk }
}

fn talk(s: &Host, at: &Looking) -> Talk {
    let mut out = Talk { bot: at.bot.clone(), chat: at.chat.clone(), works: at.making, ..Talk::default() };
    let Some(chat) = &at.chat else { return out };
    let messages = s.store.messages(chat);
    let latest = messages.get(messages.len().saturating_sub(SHOWN)..).unwrap_or_default();
    out.lines = latest.iter().chain(s.store.pending(chat)).filter_map(line).collect();
    if let Some(live) = s.store.live(chat) {
        out.works = true;
        let said = crate::plain(&live.parts);
        if !said.trim().is_empty() {
            out.lines.push(Line { id: "live".into(), mine: false, words: said });
        }
    }
    out.card = s.store.waiting_card(chat).and_then(|c| {
        let bot = s.store.bots().iter().find(|b| b.id == at.bot)?;
        crate::island::waiting(c, bot.clone())
    });
    out.stuck = s.outbox.iter().filter(|u| &u.chat == chat).filter_map(|u| u.error.clone()).next_back();
    out
}

/// A message as the dock shows it; none for a line of what happened, which is about no words.
fn line(m: &ChatMessage) -> Option<Line> {
    if m.event.is_some() {
        return None;
    }
    let mine = match &m.author {
        Author::Person { .. } => true,
        Author::Bot { .. } => false,
        Author::System | Author::Unknown => return None,
    };
    let said = crate::plain(&m.parts);
    let words = if said.trim().is_empty() { m.error.clone().unwrap_or_default() } else { said };
    (!words.trim().is_empty()).then(|| Line { id: m.id.clone(), mine, words })
}

impl Host {
    /// The person opened `bot`'s chat on the dock: the one it waits on them in, else the one the app would open. What
    /// they looked at there before has been read.
    fn dock_look(&mut self, bot: String) {
        self.dock_leave();
        let waits = self.waiting(&bot).map(|c| c.place().to_owned());
        let chat = waits.or_else(|| crate::shell::chat_to_open(&self.chats_of(&bot), |c| self.unread(c), self.now_ms));
        LOOKING.with_borrow_mut(|l| *l = Some(Looking { bot, chat, making: false }));
        self.rebuild();
        feed(self);
    }

    fn dock_leave(&mut self) {
        if let Some(chat) = LOOKING.with_borrow_mut(Option::take).and_then(|l| l.chat) {
            // The dock shows it over whatever app is in front.
            self.tell_read(&chat);
            self.seen_until_now(chat);
            self.rebuild();
        }
        feed(self);
    }

    fn dock_send(&mut self, bot: String, words: String) {
        // Opened and closed again before the words came: they still go to the bot's chat.
        let known = LOOKING.with_borrow(|l| l.as_ref().filter(|l| l.bot == bot).and_then(|l| l.chat.clone()));
        let chat = known.or_else(|| self.main_chat_of(&bot).map(|c| c.id.clone()));
        if let Some(chat) = chat {
            self.send_from_outside(chat, words);
            feed(self);
            return;
        }
        LOOKING.with_borrow_mut(|l| {
            if let Some(l) = l.as_mut().filter(|l| l.bot == bot) {
                l.making = true;
            }
        });
        feed(self);
        let api = self.api.clone();
        self.spawn(async move {
            let made = api.new_chat(&bot, None).await.map(Box::new).map_err(|e| format!("{e:#}"));
            Some(Incoming::DockChat { bot, made, words })
        });
    }

    /// The chat for a bot's first words was made, or could not be; the words then go back into their box.
    pub(crate) fn dock_chat_made(&mut self, bot: String, made: Result<protocol::Chat, String>, words: String) {
        let chat = made.as_ref().ok().map(|c| c.id.clone());
        LOOKING.with_borrow_mut(|l| {
            if let Some(l) = l.as_mut().filter(|l| l.bot == bot) {
                l.making = false;
                l.chat = chat.or(l.chat.take());
            }
        });
        match made {
            Ok(chat) => {
                let id = chat.id.clone();
                self.store.apply(protocol::ServerMsg::Chat { rev: 0, chat });
                self.send_from_outside(id, words);
            }
            Err(why) => {
                tell(move |st| st.give_back(bot, &words));
                self.note_here(why);
            }
        }
        feed(self);
    }

    /// Changes the dock's choices, shown on it at once and kept.
    fn set_dock(&mut self, change: impl FnOnce(&mut Choices)) {
        change(&mut self.prefs.dock);
        self.save_prefs();
        feed(self);
        self.rebuild();
    }

    /// Switches the dock on or off. The first time on, it starts with the pinned bots, else the one talked to last,
    /// rather than empty.
    fn switch_dock(&mut self, on: bool) {
        let mut first: Vec<String> = Vec::new();
        if on && self.prefs.dock.bots.is_empty() {
            first = self.store.bots().iter().filter(|b| b.archived != Some(true) && self.is_pinned(&b.id)).map(|b| b.id.clone()).collect();
            if first.is_empty() {
                let latest = crate::latest_chat(&self.store);
                first.extend(self.store.chats().iter().find(|c| Some(&c.id) == latest.as_ref()).map(|c| c.bot.clone()));
            }
        }
        self.set_dock(|c| {
            c.on = on;
            c.bots.extend(first);
        });
        if !on {
            self.dock_leave();
        }
    }
}

impl Dock {
    fn new(app: Option<AppHandle<Host>>) -> Self {
        Dock {
            app,
            #[cfg(test)]
            asked: Vec::new(),
            feed: Feed::default(),
            beside: Beside::Nothing,
            drafts: HashMap::new(),
            stray: TextEdit::new(""),
            answered: None,
            inside: false,
            until: None,
            tucked: false,
        }
    }

    fn ask(&mut self, out: Out) {
        let Some(app) = &self.app else {
            #[cfg(test)]
            self.asked.push(out);
            return;
        };
        if matches!(out, Out::Open { .. } | Out::Settings) {
            app.open();
        }
        app.update(move |s: &mut Host, tx: &mut Tx| {
            match out {
                Out::Look { bot } => s.dock_look(bot),
                Out::Leave => s.dock_leave(),
                Out::Send { bot, words } => s.dock_send(bot, words),
                Out::Answer { card, values } => s.answer_card(card, values),
                Out::Open { chat: Some(chat), .. } => s.open_waiting(&chat),
                Out::Open { bot, chat: None } => s.open_bot_chat(&bot),
                Out::Add { bot } => s.set_dock(|c| c.add(&bot)),
                Out::Remove { bot } => s.set_dock(|c| c.remove(&bot)),
                Out::Settings => {
                    s.open_settings();
                    s.open_tab(crate::panels::Tab::BotDock);
                }
            }
            tx.instant();
        });
    }

    fn take(&mut self, feed: Feed) {
        self.feed = feed;
        let known = |id: &str| self.feed.faces.iter().map(|f| &f.bot).chain(&self.feed.others).any(|b| b.id == id);
        let gone = match &self.beside {
            Beside::Chat(bot) | Beside::About(bot) => !known(bot),
            Beside::Add => !self.feed.choices.on,
            Beside::Nothing => false,
        };
        if gone {
            self.show_beside(Beside::Nothing);
        }
        if !self.feed.choices.hide {
            (self.tucked, self.until) = (false, None);
        }
        let waits = self.feed.talk.as_ref().and_then(|t| t.card.as_ref()).map(|c| c.card.as_str());
        if self.answered.as_deref() != waits {
            self.answered = None;
        }
    }

    /// Opens `beside` in place of what is open there. The keys are taken only here, at the person's press.
    fn show_beside(&mut self, beside: Beside) {
        let left = matches!(self.beside, Beside::Chat(_));
        self.beside = beside;
        match &self.beside {
            Beside::Chat(bot) => {
                let bot = bot.clone();
                self.drafts.entry(bot.clone()).or_insert_with(|| TextEdit::new("")).focused = true;
                self.ask(Out::Look { bot });
            }
            _ if left => self.ask(Out::Leave),
            _ => {}
        }
        // Its chat comes above the windows with it, or a dock on the desktop would open one nobody sees.
        let above = !self.feed.choices.under || self.beside != Beside::Nothing;
        let open = self.beside != Beside::Nothing;
        with_handle(|h| {
            h.set_macos_level(if above { ABOVE } else { DESKTOP });
            if open {
                h.request_keys();
            } else {
                h.release_keys();
            }
        });
    }

    /// A press on what opens `beside`: opens it, or closes it when it is open.
    fn toggle(&mut self, beside: Beside) {
        let next = if self.beside == beside { Beside::Nothing } else { beside };
        self.show_beside(next);
    }

    /// The bot whose chat is open.
    fn open_bot(&self) -> Option<&Bot> {
        let Beside::Chat(id) = &self.beside else { return None };
        self.feed.faces.iter().map(|f| &f.bot).chain(&self.feed.others).find(|b| &b.id == id)
    }

    /// The open chat, once the window gave it: right after a press the last one may still be here.
    fn talk(&self) -> Option<&Talk> {
        let Beside::Chat(id) = &self.beside else { return None };
        self.feed.talk.as_ref().filter(|t| &t.bot == id)
    }

    fn send(&mut self) -> bool {
        let Beside::Chat(bot) = &self.beside else { return false };
        let bot = bot.clone();
        // A chat being made takes its first words before any more.
        if self.talk().is_none_or(|t| t.chat.is_none() && t.works) {
            return false;
        }
        let Some(draft) = self.drafts.get_mut(&bot) else { return false };
        let words = draft.text.trim().to_owned();
        if words.is_empty() {
            return false;
        }
        *draft = TextEdit::new("");
        draft.focused = true;
        self.ask(Out::Send { bot, words });
        true
    }

    /// Words that did not go return to their box, before what was written there since.
    fn give_back(&mut self, bot: String, words: &str) {
        let draft = self.drafts.entry(bot).or_insert_with(|| TextEdit::new(""));
        let focused = draft.focused;
        let since = draft.text.trim();
        *draft = TextEdit::new(&if since.is_empty() { words.to_owned() } else { format!("{words}\n\n{since}") });
        draft.focused = focused;
    }

    /// Answers the open chat's card with one of its options.
    fn pick(&mut self, card: String, values: Vec<CardValue>) {
        self.answered = Some(card.clone());
        self.ask(Out::Answer { card, values });
    }

    /// The pointer came to the strip or left it.
    fn point(&mut self, inside: bool) {
        self.inside = inside;
        self.until = None;
        if inside {
            self.tucked = false;
        }
    }

    /// Moves the dock's clock to `now`: with the pointer away and nothing open, it goes out of sight after a moment.
    /// Whether that changed what is drawn, and when to look again.
    fn tick(&mut self, now: f64) -> (bool, Option<f64>) {
        if !self.feed.choices.hide || self.inside || self.beside != Beside::Nothing {
            self.until = None;
            return (false, None);
        }
        if self.tucked {
            return (false, None);
        }
        let until = *self.until.get_or_insert(now + LINGER);
        if now < until {
            return (false, Some(until));
        }
        (self.tucked, self.until) = (true, None);
        (true, None)
    }
}

fn poll(st: &mut Dock, now: f64, tx: &mut Tx) -> bool {
    let (changed, next) = st.tick(now);
    if let Some(next) = next {
        tx.wake_at(next);
    }
    if changed {
        tx.animated();
    }
    changed
}

fn on_key(st: &mut Dock, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || st.beside == Beside::Nothing {
        return false;
    }
    st.show_beside(Beside::Nothing);
    tx.request_poll();
    tx.instant();
    true
}

/// A menu folds when the person turns to another app; a chat stays, as they may write in it about what they see there.
fn on_focus(st: &mut Dock, focused: bool, tx: &mut Tx) {
    if !focused && matches!(st.beside, Beside::Add | Beside::About(_)) {
        st.show_beside(Beside::Nothing);
        tx.request_poll();
        tx.instant();
    }
}

fn view(st: &Dock, _: &mut Cx<Dock>) -> El {
    strip::view(st)
}

/// What a face says beside its bot's name, for a reader of the screen.
fn state(face: &Face) -> Option<&'static str> {
    match face {
        Face { asks: true, .. } => Some(t!("dock_asks")),
        Face { unread: true, .. } => Some(t!("dock_unread")),
        Face { works: true, .. } => Some(t!("dock_works")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(id: &str) -> Face {
        Face { bot: Bot { id: id.into(), name: id.to_uppercase(), ..Bot::default() }, ..Face::default() }
    }

    fn fed(hide: bool, talk: Option<Talk>) -> Feed {
        Feed { choices: Choices { on: true, hide, ..Choices::default() }, faces: vec![face("a"), face("b")], others: Vec::new(), talk }
    }

    fn talk_in(bot: &str, chat: Option<&str>, works: bool) -> Option<Talk> {
        Some(Talk { bot: bot.into(), chat: chat.map(Into::into), works, ..Talk::default() })
    }

    #[test]
    fn a_face_opens_its_chat_and_closes_it_at_the_next_press() {
        let mut st = Dock::new(None);
        st.take(fed(false, None));
        st.toggle(Beside::Chat("a".into()));
        st.toggle(Beside::Chat("b".into()));
        st.toggle(Beside::Chat("b".into()));
        assert_eq!(st.asked, vec![Out::Look { bot: "a".into() }, Out::Look { bot: "b".into() }, Out::Leave]);
        assert_eq!(st.beside, Beside::Nothing);
    }

    #[test]
    fn the_chat_of_a_bot_that_is_gone_closes() {
        let mut st = Dock::new(None);
        st.take(fed(false, None));
        st.toggle(Beside::Chat("a".into()));
        st.take(Feed { faces: vec![face("b")], ..fed(false, None) });
        assert_eq!(st.beside, Beside::Nothing);
        assert_eq!(st.asked.last(), Some(&Out::Leave));
    }

    #[test]
    fn words_go_to_the_open_bot_and_wait_while_its_chat_is_made() {
        let mut st = Dock::new(None);
        st.take(fed(false, None));
        st.toggle(Beside::Chat("a".into()));
        st.drafts.insert("a".into(), TextEdit::new("  selam "));
        assert!(!st.send(), "the window has not given the chat yet");
        st.take(fed(false, talk_in("a", None, false)));
        assert!(st.send());
        assert_eq!(st.asked.last(), Some(&Out::Send { bot: "a".into(), words: "selam".into() }));
        assert!(!st.send(), "nothing is written");
        st.drafts.insert("a".into(), TextEdit::new("orada mısın"));
        st.take(fed(false, talk_in("a", None, true)));
        assert!(!st.send(), "the chat is still being made");
        st.give_back("a".into(), "selam");
        assert_eq!(st.drafts["a"].text, "selam\n\norada mısın");
    }

    #[test]
    fn each_bot_keeps_what_is_being_written_to_it() {
        let mut st = Dock::new(None);
        st.take(fed(false, talk_in("a", Some("ch"), false)));
        st.toggle(Beside::Chat("a".into()));
        st.drafts.insert("a".into(), TextEdit::new("yarım"));
        st.toggle(Beside::Chat("b".into()));
        assert!(!st.send(), "the box of b is empty");
        st.toggle(Beside::Chat("a".into()));
        assert!(st.send());
    }

    #[test]
    fn a_dock_that_hides_goes_a_moment_after_the_pointer_and_not_while_a_chat_is_open() {
        let mut st = Dock::new(None);
        st.take(fed(true, None));
        assert_eq!(st.tick(10.0), (false, Some(10.0 + LINGER)));
        st.point(true);
        assert_eq!(st.tick(10.0 + LINGER), (false, None), "the pointer came back");
        st.point(false);
        st.toggle(Beside::Chat("a".into()));
        assert_eq!(st.tick(20.0), (false, None));
        st.toggle(Beside::Chat("a".into()));
        assert_eq!(st.tick(30.0), (false, Some(30.0 + LINGER)));
        assert_eq!(st.tick(30.0 + LINGER), (true, None));
        assert!(st.tucked);
        st.point(true);
        assert!(!st.tucked);
        // Switched off while out of sight: it comes back and stays.
        st.point(false);
        st.tick(40.0);
        st.tick(50.0);
        st.take(fed(false, None));
        assert!(!st.tucked);
        assert_eq!(st.tick(60.0), (false, None));
    }

    #[test]
    fn a_line_of_what_happened_is_not_shown_and_a_failed_reply_says_why() {
        let said = |parts: Vec<protocol::Part>, error: Option<&str>| ChatMessage {
            id: "m".into(),
            chat: "c".into(),
            author: Author::Bot { id: "b".into(), name: "B".into() },
            parts,
            created_at: 1,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: error.map(Into::into),
            reaction: None,
            reply_to: None,
            event: None,
        };
        assert_eq!(line(&said(vec![], None)), None);
        assert_eq!(line(&said(vec![], Some("limit"))).map(|l| l.words), Some("limit".into()));
        let words = line(&said(vec![protocol::Part::Text { text: "tamam".into() }], None));
        assert_eq!(words, Some(Line { id: "m".into(), mine: false, words: "tamam".into() }));
    }
}
