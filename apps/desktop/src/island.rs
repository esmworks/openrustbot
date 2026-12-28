//! The strip at the top of the screen: a black shape that hangs from the top edge of the main display, over the menu
//! bar, and shows what the bots wait on the person for, so a question is seen and answered without switching to the
//! app; while nothing waits, it shows that bots are at work, or offers to talk to one.
//!
//! Small, it keeps one size, the menu bar's height and a little wider than the camera notch it grows around, and says
//! at a glance whether something waits, bots work, or neither ([`menu`]). What it opens to hangs below it as a card of
//! its own, so the black shape stays a part of the screen's edge: the menu when it is pressed, a card that has just
//! come for a moment, and the card opened from either, answered there with an option, several options, or words of
//! one's own. A card that asks for more (a form, several questions, a code kept secret) opens its chat in the app
//! instead.
//!
//! It is an overlay of its own, with its own state: the window feeds it what waits ([`feed`]) whenever the server's
//! news has been taken in, which goes on while the window is closed, and it sends answers and openings back through
//! the app's handle. Its surface is transparent and lets clicks through wherever the shape is not.

use crate::Host;
use crate::shell::{self, CHECK, CHEVRON_LEFT, CHEVRON_RIGHT, X};
use crate::text::t;
use crate::voice::call::{Live, Look};
use protocol::{Bot, CardSpec, CardValue};
use rune::{
    AppHandle, Color, Cx, El, Haptic, ImpactStrength, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlaySpec, ScrollSpec,
    TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

mod answer;
mod choices;
mod menu;
mod talk;

pub(crate) use choices::{Choices, HEIGHTS, Rest, WIDTHS};
pub(crate) use talk::say;

/// Room for the shape at its largest; the surface is see-through around it.
const ROOM: (f32, f32) = (600.0, 760.0);
/// How long a card that just came is shown in the small shape, in seconds.
const PEEK: f64 = 6.0;
/// How long the shape says an answer went.
const SENT: f64 = 1.4;
/// How long the word that an answer did not go stays: longer, as it asks the person to act.
const NOT_SENT: f64 = 4.0;
/// The menu bar's height when the display says none (hidden, or an app in full screen).
const BAR: f32 = 32.0;
/// Taller than this, the menu bar is the one of a display with a camera notch: about 24 points without one, about 37
/// with one. No interface says so; the height is the sign.
const NOTCH_BAR: f32 = 32.0;
/// The notch's width, with a little room on each side.
const NOTCH_WIDTH: f32 = 204.0;
/// Room on each side of the notch for a face, and for the count or the microphone.
const WING: f32 = 54.0;
/// The small shape on a display with no notch.
const PLAIN_WIDTH: f32 = 148.0;
const OPEN_WIDTH: f32 = 520.0;
/// The least of an open card's long words seen at once, however many options stand below them.
const WORDS_LEAST: f32 = 120.0;
/// Between the open card and the end of the surface, which would cut its lower edge and shadow.
const OPEN_MARGIN: f32 = 24.0;
/// Between the capsule on a plain menu bar and the bar's edges.
const CAPSULE_GAP: f32 = 2.0;

const INK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

/// A card that waits on the person, as the strip shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub card: String,
    pub chat: String,
    pub bot: Bot,
    pub question: String,
    pub detail: Option<String>,
    pub answer: Answer,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// How a card is answered in the strip.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Its questions, each answered with its options or in words of one's own.
    Ask(Vec<Asked>),
    /// More than the strip can take, a form or a code kept secret: the chat opens in the app.
    InApp,
}

/// One question of a card, as the strip asks it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub id: String,
    pub question: String,
    /// Each option's id and label; none for a question answered only in words.
    pub options: Vec<(String, String)>,
    /// More than one option may be chosen.
    pub multiple: bool,
}

impl Answer {
    /// A single question of a single pick is answered by pressing an option; any other waits for Send.
    pub(crate) fn at_a_press(&self) -> bool {
        matches!(self, Answer::Ask(asked) if matches!(asked.as_slice(), [q] if !q.options.is_empty() && !q.multiple))
    }
}

/// A bot at work in a chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub chat: String,
    pub bot: Bot,
    /// It is using this Mac's screen (`this_mac`).
    pub screen: bool,
}

/// What the window gives the strip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub cards: Vec<Waiting>,
    pub work: Vec<Work>,
    /// The menu bar's height, which the small shape matches so it sits in it.
    pub bar: f32,
    /// The middle of the menu bar is the camera notch, which the small shape keeps clear.
    pub notch: bool,
    /// The bot the person talks to from the strip: the one of their latest chat, else their first. With one, the
    /// strip stays at rest instead of out of sight.
    pub talk: Option<Bot>,
    /// The talk started from the strip that goes on now.
    pub live: Option<Live>,
    /// The person's last request in the talk that the bot answered, and the answer.
    pub answer: Option<(String, String)>,
    /// The app's window is in front, so a card that comes is seen there.
    pub front: bool,
    pub(crate) choices: Choices,
    /// The app's icon, for a strip that shows it at rest.
    pub icon: crate::app_icon::AppIcon,
}

impl Feed {
    /// Whether the strip is on screen: with something to show, or at rest where it may rest.
    fn shown(&self) -> bool {
        let rests = self.talk.is_some() && (self.notch || self.choices.plain);
        rests || !self.cards.is_empty() || !self.work.is_empty() || self.live.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Compact,
    /// A card that just came, for a moment.
    Peek,
    Open,
    /// The menu the small shape opens to.
    Menu,
    /// An answer went.
    Sent,
    /// An answer did not go; the app's notice says why, and the card waits again.
    NotSent,
    /// Why a talk did not start or how it ended (`note`), for a moment.
    Note,
    /// A made-up card, for a person who looks at how one comes.
    Sample,
}

/// What the strip asks of the app.
#[derive(Debug, PartialEq)]
enum Out {
    Answer { card: String, values: Vec<CardValue> },
    /// Some words of the person's own are in `values`: the card is answered in words, the way its own box does.
    Words { card: String, values: Vec<CardValue> },
    Open { chat: String },
    /// Talk to this bot.
    Talk { bot: String },
    /// End the talk that goes on.
    EndTalk,
    /// Open the page where a live voice is chosen.
    VoiceSettings,
}

pub struct Island {
    /// None in tests, where what the strip asks of the app is kept in `asked` instead.
    app: Option<AppHandle<Host>>,
    #[cfg(test)]
    asked: Vec<Out>,
    feed: Feed,
    mode: Mode,
    /// How long the peek or the word that an answer went lasts, until `poll` reads the clock and sets `until`.
    arm: Option<f64>,
    /// When the peek or the word that an answer went ends, on the strip's clock.
    until: f64,
    /// The open card, by its id: a card that comes before it must not change the one on screen.
    open: Option<String>,
    /// The talk as it was last looked at.
    look: Look,
    /// What `Mode::Note` says, and whether it offers the page to choose a live voice on.
    note: (String, bool),
    peek: Option<String>,
    /// The request whose answer the person closed.
    read: Option<String>,
    /// The cards answered here or put aside during a talk, which do not open by themselves again.
    aside: HashSet<String>,
    /// Only a card made after the app started is news; one that was there before, or came back after the server did,
    /// was seen or can be found in the app.
    since: i64,
    peeked: HashSet<String>,
    /// The options chosen on the open card, by question.
    picks: Vec<CardValue>,
    /// The words written on the open card, one box for each of its questions, by the question's place.
    drafts: BTreeMap<usize, TextEdit>,
}

thread_local! {
    static HANDLE: RefCell<Option<OverlayHandle<Island>>> = const { RefCell::new(None) };
    static LAST: RefCell<Option<Feed>> = const { RefCell::new(None) };
    static SHOWN: RefCell<bool> = const { RefCell::new(false) };
}

/// Adds the strip to the app, hidden until something waits or a bot works.
pub fn install(app: &mut rune::App<Host>) {
    let spec = OverlaySpec::new("OpenRustBot", ROOM, view).options(OverlayOptions {
        level: OverlayLevel::AboveStatus,
        keys: KeyPolicy::OnDemand,
        input: OverlayInput::Regions,
        ..Default::default()
    });
    let state = Island::new(Some(app.handle()), crate::now_ms());
    let handle = app.overlay(spec.poll(poll).on_key(on_key).on_focus(on_focus), state);
    HANDLE.with_borrow_mut(|h| *h = Some(handle));
}

fn with_handle(f: impl FnOnce(&OverlayHandle<Island>)) {
    HANDLE.with_borrow(|h| {
        if let Some(h) = h {
            f(h);
        }
    });
}

/// Shows the strip while it has something to show, and hides it once it has not.
fn show(shown: bool) {
    if SHOWN.with_borrow(|s| *s) == shown {
        return;
    }
    SHOWN.with_borrow_mut(|s| *s = shown);
    with_handle(|h| {
        if shown {
            h.show();
        } else {
            h.release_keys();
            h.hide();
        }
    });
}

/// Tells the strip that the answer it sent did not reach the server.
pub fn answer_failed() {
    with_handle(|h| {
        h.update(|st: &mut Island, tx: &mut Tx| {
            st.answer_failed();
            st.settle();
            tx.request_poll();
            tx.instant();
        })
    });
}

/// Shows how a card comes, with one that asks nothing.
pub(crate) fn sample() {
    with_handle(|h| {
        h.update(|st: &mut Island, tx: &mut Tx| {
            st.mode = Mode::Sample;
            st.arm = Some(PEEK);
            st.settle();
            tx.request_poll();
            tx.instant();
        })
    });
}

/// Gives the strip what waits now, when that changed since it was last given.
pub fn feed(s: &Host) {
    if HANDLE.with_borrow(Option::is_none) {
        return;
    }
    // A talk keeps the strip on screen while the server is away, as the microphone is on and it is ended there.
    let live = s.strip_live().is_some();
    let feed = if s.prefs.island && (s.connected || live) { gather(s) } else { Feed::default() };
    if LAST.with_borrow(|last| last.as_ref() == Some(&feed)) {
        return;
    }
    LAST.with_borrow_mut(|last| *last = Some(feed.clone()));
    if !feed.shown() {
        // Nothing to show; an answer that just went still says so before the strip goes.
        with_handle(|h| h.update(move |st: &mut Island, tx: &mut Tx| taken(st, feed, tx)));
        return;
    }
    show(true);
    with_handle(|h| h.update(move |st: &mut Island, tx: &mut Tx| taken(st, feed, tx)));
}

fn taken(st: &mut Island, feed: Feed, tx: &mut Tx) {
    st.take(feed);
    st.settle();
    // A peek that just began is timed from the strip's clock, which only `poll` reads.
    tx.request_poll();
    tx.instant();
}

/// The cards that wait on the person, oldest first, and the bots at work while nothing of theirs waits.
fn gather(s: &Host) -> Feed {
    let store = &s.store;
    let bots: HashMap<&str, &Bot> = store.bots().iter().filter(|b| b.archived != Some(true)).map(|b| (b.id.as_str(), b)).collect();
    // A chat bots keep between themselves is not the person's to be called to.
    let chats: HashMap<&str, &Bot> = store
        .chats()
        .iter()
        .filter(|c| c.thread_of.is_none())
        .filter_map(|c| Some((c.id.as_str(), *bots.get(c.bot.as_str())?)))
        .collect();
    let mut cards: Vec<Waiting> = store.waiting_cards().filter_map(|c| waiting(c, (*chats.get(c.chat.as_str())?).clone())).collect();
    cards.sort_by(|a, b| (a.created_at, &a.card).cmp(&(b.created_at, &b.card)));
    let mut work: Vec<Work> = Vec::new();
    for chat in store.chats() {
        let Some(bot) = chats.get(chat.id.as_str()) else { continue };
        let asks = cards.iter().any(|c| c.chat == chat.id);
        if !asks && store.live(&chat.id).is_some() && !work.iter().any(|w| w.bot.id == bot.id) {
            work.push(Work { chat: chat.id.clone(), bot: (*bot).clone(), screen: false });
        }
    }
    let users: Vec<String> = s.screen_users().into_iter().map(|b| b.id).collect();
    for w in &mut work {
        w.screen = users.contains(&w.bot.id);
    }
    let choices = s.prefs.strip.clone();
    // A bot that uses the person's screen is shown whatever they chose, as they should know.
    work.retain(|w| choices.work || w.screen);
    let (bar, notch) = menu_bar();
    let live = s.strip_live();
    let answered = live.as_ref().filter(|_| choices.answers).and_then(|l| Some((&l.chat, l.answer_to()?)));
    let answer = answered.and_then(|(chat, asked)| Some((asked.clone(), answer::to(store.messages(chat), &asked)?)));
    Feed { cards, work, bar, notch, talk: talk_bot(s), live, answer, front: s.window_focused, choices, icon: s.prefs.app_icon }
}

pub(crate) fn waiting(card: &protocol::Card, bot: Bot) -> Option<Waiting> {
    let (question, detail, answer) = match &card.spec {
        CardSpec::Question { questions } => {
            let first = questions.first()?;
            let answer = if questions.iter().any(|q| q.secret) {
                Answer::InApp
            } else {
                Answer::Ask(
                    questions
                        .iter()
                        .map(|q| Asked {
                            id: q.id.clone(),
                            question: q.question.clone(),
                            options: q.options.iter().map(|o| (o.id.clone(), o.label.clone())).collect(),
                            multiple: q.multiple,
                        })
                        .collect(),
                )
            };
            (first.question.clone(), first.detail.clone().or_else(|| card.review.clone()), answer)
        }
        CardSpec::Form { title, .. } => (title.clone(), None, Answer::InApp),
        _ => return None,
    };
    Some(Waiting { card: card.id.clone(), chat: card.place().to_owned(), bot, question, detail, answer, created_at: card.created_at })
}

/// The bot of the person's latest chat with a bot of their own, else their first bot by name.
fn talk_bot(s: &Host) -> Option<Bot> {
    let own = crate::discover::own_bots(s);
    let latest = crate::latest_chat(&s.store).and_then(|c| s.store.chats().iter().find(|x| x.id == c).map(|x| x.bot.clone()));
    latest
        .and_then(|id| own.iter().find(|b| b.id == id).copied())
        .or_else(|| own.iter().min_by_key(|b| b.name.to_lowercase()).copied())
        .cloned()
}

/// The main display's menu bar: its height, and whether it holds a camera notch. Read once, on the window's thread.
fn menu_bar() -> (f32, bool) {
    thread_local! {
        static READ: std::cell::OnceCell<(f32, bool)> = const { std::cell::OnceCell::new() };
    }
    READ.with(|r| {
        *r.get_or_init(|| {
            let Some(d) = rune::displays().into_iter().find(|d| d.primary) else { return (BAR, false) };
            let ((_, work_y), _) = d.work_area();
            let top = ((work_y - d.position.1) as f64 / d.scale.max(1.0)) as f32;
            // A Dock at the top, or no menu bar at all, leaves no sign of the bar's height.
            let bar = if top > 0.0 && top < 60.0 { top } else { BAR };
            (bar, top > NOTCH_BAR && top < 60.0)
        })
    })
}

impl Island {
    fn new(app: Option<AppHandle<Host>>, since: i64) -> Self {
        Island {
            app,
            #[cfg(test)]
            asked: Vec::new(),
            feed: Feed::default(),
            mode: Mode::Compact,
            arm: None,
            until: 0.0,
            open: None,
            look: Look::default(),
            note: Default::default(),
            peek: None,
            read: None,
            aside: HashSet::new(),
            since,
            peeked: HashSet::new(),
            picks: Vec::new(),
            drafts: BTreeMap::new(),
        }
    }

    fn ask(&mut self, out: Out) {
        let Some(app) = &self.app else {
            #[cfg(test)]
            self.asked.push(out);
            return;
        };
        match out {
            Out::Answer { card, values } => app.update(move |s: &mut Host, _| s.answer_card(card, values)),
            Out::Words { card, values } => app.update(move |s: &mut Host, _| s.answer_card_in_words(card, values)),
            Out::Talk { bot } => app.update(move |s: &mut Host, tx: &mut Tx| {
                s.talk_start(bot);
                tx.instant();
            }),
            Out::EndTalk => app.update(move |s: &mut Host, tx: &mut Tx| {
                s.call_end(None);
                tx.instant();
            }),
            Out::VoiceSettings => {
                app.open();
                app.update(move |s: &mut Host, tx: &mut Tx| {
                    s.open_settings();
                    s.settings.tab = crate::panels::Tab::Services;
                    tx.instant();
                });
            }
            Out::Open { chat } => {
                app.open();
                app.update(move |s: &mut Host, tx: &mut Tx| {
                    s.open_waiting(&chat);
                    tx.instant();
                });
            }
        }
    }

    fn take(&mut self, feed: Feed) {
        let newest = feed.cards.iter().rev().find(|c| c.created_at > self.since && !self.peeked.contains(&c.card));
        if let Some(newest) = newest
            && feed.choices.cards
            && !feed.front
            && !matches!(self.mode, Mode::Open | Mode::Menu)
        {
            self.peek = Some(newest.card.clone());
            self.mode = Mode::Peek;
            self.arm = Some(PEEK);
        }
        // A card the person saw come, or that came while they had the strip open, is not news once more.
        self.peeked.extend(feed.cards.iter().filter(|c| c.created_at > self.since).map(|c| c.card.clone()));
        // The open card answered elsewhere: the next one opens in its place, or the strip folds.
        if self.mode == Mode::Open && !self.open.as_ref().is_some_and(|o| feed.cards.iter().any(|c| &c.card == o)) {
            self.open_card(feed.cards.first().map(|c| c.card.clone()));
        }
        if self.mode == Mode::Peek && !self.peek.as_ref().is_some_and(|p| feed.cards.iter().any(|c| &c.card == p)) {
            self.mode = Mode::Compact;
        }
        if feed.live != self.feed.live {
            self.look = Look::default();
            self.aside.clear();
        }
        self.feed = feed;
        self.raise();
    }

    /// While the person talks, a card the bot waits on stays open below the talk until it is answered or put aside:
    /// the bot takes no spoken request meanwhile and spoken words cannot answer it, so a talk with the card out of
    /// sight would seem to do nothing.
    fn raise(&mut self) {
        let Some(live) = self.feed.live.as_ref().filter(|_| matches!(self.mode, Mode::Compact | Mode::Peek)) else { return };
        let waits = self.feed.cards.iter().find(|c| c.chat == live.chat && !self.aside.contains(&c.card));
        if let Some(card) = waits.map(|c| c.card.clone()) {
            self.open_card(Some(card));
        }
    }

    fn open_card(&mut self, card: Option<String>) {
        if card != self.open {
            self.picks.clear();
            self.drafts.clear();
        }
        self.mode = if card.is_some() { Mode::Open } else { Mode::Compact };
        self.open = card;
        if self.mode != Mode::Open {
            with_handle(|h| h.release_keys());
        }
    }

    fn fold(&mut self) {
        self.aside.extend(self.open.clone());
        self.open_card(None);
        self.settle();
    }

    /// Hides the strip once it has nothing left to show.
    fn settle(&self) {
        show(self.feed.shown() || self.held());
    }

    /// Whether what is open keeps the strip on screen with nothing in the feed to show.
    fn held(&self) -> bool {
        matches!(self.mode, Mode::Sent | Mode::NotSent | Mode::Note | Mode::Sample) || (self.mode == Mode::Menu && self.feed.talk.is_some())
    }

    /// The answer to show below the talk: the bot's last one, unless the person closed it.
    fn told(&self) -> Option<&str> {
        self.feed.answer.as_ref().filter(|(asked, _)| self.read.as_ref() != Some(asked)).map(|(_, words)| words.as_str())
    }

    fn current(&self) -> Option<(usize, &Waiting)> {
        let open = self.open.as_ref()?;
        self.feed.cards.iter().enumerate().find(|(_, c)| &c.card == open)
    }

    fn step(&mut self, by: isize) {
        let Some((at, _)) = self.current() else { return };
        let len = self.feed.cards.len() as isize;
        let next = (at as isize + by).rem_euclid(len.max(1)) as usize;
        self.press_open(self.feed.cards.get(next).map(|c| c.card.clone()));
    }

    /// Opens a card at the person's press, and takes the keys for its boxes; a card that opens by itself, when the
    /// one before was answered elsewhere, leaves them with the app the person is in.
    fn press_open(&mut self, card: Option<String>) {
        self.open_card(card);
        if self.current().is_some_and(|(_, c)| matches!(c.answer, Answer::Ask(_))) {
            with_handle(|h| h.request_keys());
        }
    }

    fn written(&self, at: usize) -> &str {
        self.drafts.get(&at).map_or("", |d| d.text.trim())
    }

    fn picked(&self, question: &str) -> &[String] {
        self.picks.iter().find(|v| v.id == question).map_or(&[], |v| v.values.as_slice())
    }

    /// Marks an option: on a question of several picks it turns on or off, on one of a single pick it replaces the last.
    fn toggle(&mut self, question: &str, option: &str, many: bool) {
        if !self.picks.iter().any(|v| v.id == question) {
            self.picks.push(CardValue { id: question.to_owned(), values: Vec::new() });
        }
        let Some(pick) = self.picks.iter_mut().find(|v| v.id == question) else { return };
        let chosen = &mut pick.values;
        match chosen.iter().position(|o| o == option) {
            Some(i) if many => _ = chosen.remove(i),
            Some(_) => {}
            None if many => chosen.push(option.to_owned()),
            None => *chosen = vec![option.to_owned()],
        }
    }

    /// The open card's answer once every question has one: its picks, and the words written for it, which join
    /// the picks of a question of several and take the place of a single one. Whether any words are in it.
    fn gathered(&self) -> Option<(Vec<CardValue>, bool)> {
        let (_, card) = self.current()?;
        let Answer::Ask(asked) = &card.answer else { return None };
        let mut words = false;
        let mut values = Vec::new();
        for (at, q) in asked.iter().enumerate() {
            let mut chosen = self.picked(&q.id).to_vec();
            let written = self.written(at);
            if !written.is_empty() {
                words = true;
                if !q.multiple {
                    chosen.clear();
                }
                chosen.push(written.to_owned());
            }
            if chosen.is_empty() {
                return None;
            }
            values.push(CardValue { id: q.id.clone(), values: chosen });
        }
        Some((values, words))
    }

    /// Sends the open card's answer, once every question has one.
    fn send(&mut self) -> bool {
        let Some((values, words)) = self.gathered() else { return false };
        self.answer(values, words);
        true
    }

    /// Sends `values` for the open card; with words of the person's own among them, the card is answered in words.
    fn answer(&mut self, values: Vec<CardValue>, words: bool) {
        let Some((_, card)) = self.current() else { return };
        let card = card.card.clone();
        self.aside.insert(card.clone());
        self.ask(if words { Out::Words { card, values } } else { Out::Answer { card, values } });
        self.open = None;
        self.picks.clear();
        self.drafts.clear();
        self.mode = Mode::Sent;
        self.arm = Some(SENT);
        with_handle(|h| h.release_keys());
    }

    /// The answer that was said to have gone did not: the strip says so for a moment instead.
    fn answer_failed(&mut self) {
        self.mode = Mode::NotSent;
        self.aside.clear();
        self.arm = Some(NOT_SENT);
    }

    fn open_in_app(&mut self, chat: String) {
        self.ask(Out::Open { chat });
        self.fold();
    }

    /// Moves the strip's clock to `now`: a peek or the word that an answer went is timed from when it began, and ends
    /// once its time is up. Gives when to look again, if a moment is still shown.
    fn tick(&mut self, now: f64) -> (bool, Option<f64>) {
        if let Some(lasts) = self.arm.take() {
            self.until = now + lasts;
        }
        if !matches!(self.mode, Mode::Peek | Mode::Sent | Mode::NotSent | Mode::Note | Mode::Sample) {
            return (false, None);
        }
        if now >= self.until {
            self.mode = Mode::Compact;
            self.peek = None;
            self.raise();
            return (true, None);
        }
        (false, Some(self.until))
    }
}

fn poll(st: &mut Island, now: f64, tx: &mut Tx) -> bool {
    let (changed, next) = st.tick(now);
    if changed {
        st.settle();
    }
    if let Some(next) = next {
        tx.wake_at(next);
    }
    changed | talk::follow(st, now, tx)
}

fn on_key(st: &mut Island, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && matches!(st.mode, Mode::Open | Mode::Menu) {
        st.fold();
        tx.instant();
        return true;
    }
    false
}

/// The menu folds when the person turns to another app; an open card stays, as it may hold words not sent yet.
fn on_focus(st: &mut Island, focused: bool, tx: &mut Tx) {
    if !focused && st.mode == Mode::Menu {
        st.fold();
        tx.instant();
    }
}

// ---- Drawing ------------------------------------------------------------------------------------------------------

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

fn white(a: f32) -> Color {
    Color::WHITE.alpha(a)
}

/// A press in the strip: the trackpad taps back, as the shape itself does not move under the finger.
fn pressed(f: impl Fn(&mut Island, &mut Tx) + 'static) -> impl Fn(&mut Island, &mut Tx) + 'static {
    move |st, tx| {
        if st.feed.choices.haptics {
            tx.haptic(Haptic::Impact(ImpactStrength::Medium));
        }
        f(st, tx);
    }
}

/// The small shape. Around a camera notch its own top corners sit above the screen, so only the lower ones show
/// round; on a plain menu bar it is a capsule inside the bar.
fn shape(f: &Feed) -> El {
    let (width, height) = (small_width(f), small_height(f));
    let radius = if f.notch { (height / 2.0).min(16.0) } else { height / 2.0 };
    let shape = col().key("island-shape").hit().w(width).radius(radius).fill(INK).clip_rounded(radius);
    if f.notch { shape.h(height + radius).mt(-radius).pt(radius) } else { shape.h(height).mt(CAPSULE_GAP) }
}

/// The small shape in its place: around a camera notch, with a shoulder on each side that curves it out into the top
/// edge, as the notch's own corners do.
fn hung(st: &Island) -> El {
    let shape = menu::small(st);
    if !st.feed.notch {
        return shape;
    }
    row().key("island-hung").items_start().child(menu::shoulder(false)).child(shape).child(menu::shoulder(true))
}

fn view(st: &Island, _: &mut Cx<Island>) -> El {
    let root = col().key("island").dir(crate::text::direction()).w_full().h_full().items_center();
    let f = &st.feed;
    if !f.shown() && !st.held() {
        return root;
    }
    // The small shape sits around the camera, whose sides do not turn with the language.
    let root = root.child(hung(st).dir(rune::Direction::Ltr));
    let talk = f.live.as_ref().map(|live| talk::view(st, live));
    let below = match st.mode {
        Mode::Open => st.current().map(|(at, card)| open(st, at, card)),
        Mode::Peek => st.peek.as_ref().and_then(|p| f.cards.iter().find(|c| &c.card == p)).map(|c| peek(c, false)),
        Mode::Sample => Some(peek(&made_up(f), true)),
        Mode::Menu => return root.child(menu::view(st)),
        Mode::Note => return root.child(talk::note(st)),
        Mode::Sent => return root.child(said(&CHECK, "#10b981", t!("island_sent"))).children(talk),
        Mode::NotSent => return root.child(said(&X, "#ef4444", t!("island_not_sent"))).children(talk),
        Mode::Compact => f.live.as_ref().and_then(|live| Some(answer::view(&live.chat, st.told()?))),
    };
    root.children(talk).children(below)
}

/// The small shape's width and height with these choices, on a display with a camera notch or one without: what
/// Settings draws.
pub(crate) fn small_size(choices: &Choices, notch: bool) -> (f32, f32) {
    let f = Feed { bar: if notch { 37.0 } else { 24.0 }, notch, choices: choices.clone(), ..Feed::default() };
    (small_width(&f), small_height(&f))
}

/// The small shape's width in the size the person chose. Around a camera notch only its two sides take the change, as
/// the notch keeps its own; and they keep room for a talk's length, which is wider than a face.
fn small_width(f: &Feed) -> f32 {
    let scale = f32::from(f.choices.width) / 100.0;
    if !f.notch {
        return PLAIN_WIDTH * scale;
    }
    let wing = WING * scale;
    NOTCH_WIDTH + 2.0 * if f.live.is_some() { wing.max(WING) } else { wing }
}

fn small_height(f: &Feed) -> f32 {
    let height = f.bar * f32::from(f.choices.height) / 100.0;
    if f.notch { height } else { height - 2.0 * CAPSULE_GAP }
}

fn face(bot: &Bot, size: f32) -> El {
    el().w(size).h(size).center().child(shell::avatar(bot, size))
}

fn hex_amber() -> Color {
    shell::hex("#f59e0b")
}

fn working_dot() -> El {
    el().w(6.0).h(6.0).radius(3.0).fill(shell::hex("#10b981"))
}

/// A card made up to show how one comes.
fn made_up(f: &Feed) -> Waiting {
    let bot = f.talk.clone().unwrap_or_else(|| Bot { name: "OpenRustBot".into(), ..Bot::default() });
    let question = t!("notch_test_words").to_owned();
    Waiting { card: String::new(), chat: String::new(), bot, question, detail: None, answer: Answer::InApp, created_at: 0 }
}

/// A card that just came. A press opens it, or only folds a `sample`.
fn peek(card: &Waiting, sample: bool) -> El {
    let who = row()
        .gap(6.0)
        .center_y()
        .min_w(0.0)
        .child(text(card.bot.name.clone()).font(style(13.0, 600.0)).color(Color::WHITE).truncate().min_w(0.0))
        .child(text(t!("island_asks")).font(style(13.0, 400.0)).color(white(0.6)));
    let words = col().gap(2.0).grow(1.0).min_w(0.0).child(who).child(text(first_line(&card.question)).font(style(13.0, 400.0)).color(white(0.75)).truncate());
    let content = row().key("island-peek").w_full().px(14.0).py(11.0).gap(10.0).center_y().child(face(&card.bot, 26.0)).child(words);
    let id = card.card.clone();
    menu::dropped("island-peek-card", menu::MENU_WIDTH).child(content).on_press(pressed(move |st: &mut Island, tx: &mut Tx| {
        if sample {
            st.fold();
        } else {
            st.press_open(Some(id.clone()));
        }
        tx.instant();
    }))
}

fn first_line(words: &str) -> String {
    words.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_owned()
}

/// A word on what became of an answer, below the small shape: beside the camera notch there is no room for it.
fn said(mark: &'static rune::Icon, color: &str, words: &str) -> El {
    let content = row()
        .key("island-said")
        .px(14.0)
        .py(9.0)
        .gap(8.0)
        .center_y()
        .child(icon(mark, 14.0).color(shell::hex(color)))
        .child(text(words.to_owned()).font(style(13.0, 500.0)).color(white(0.9)));
    menu::card("island-said-card").child(content)
}

fn pill(key: String, words: String, on: bool) -> El {
    row()
        .key(key)
        .role("button")
        .px(12.0)
        .py(7.0)
        .gap(6.0)
        .radius(10.0)
        .center_y()
        .fill(if on { white(0.28) } else { white(0.1) })
        .hover(white(0.2))
        .children(on.then(|| icon(&CHECK, 13.0).color(Color::WHITE)))
        .child(text(words).font(style(13.0, 500.0)).color(Color::WHITE).wrap())
}

fn quiet_button(key: &str, words: String) -> El {
    el().key(key.to_owned())
        .role("button")
        .px(10.0)
        .py(6.0)
        .radius(8.0)
        .hover(white(0.1))
        .child(text(words).font(style(12.0, 500.0)).color(white(0.7)))
}

fn round_button(key: &str, glyph: &'static rune::Icon, label: String) -> El {
    el().key(key.to_owned()).role("button").label(label).w(26.0).h(26.0).radius(13.0).center().hover(white(0.12)).child(shell::along_line(glyph, 15.0).color(white(0.8)))
}

fn open(st: &Island, at: usize, card: &Waiting) -> El {
    let total = st.feed.cards.len();
    let mut head = row()
        .key("island-head")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(face(&card.bot, 24.0))
        .child(text(card.bot.name.clone()).font(style(14.0, 600.0)).color(Color::WHITE).truncate().min_w(0.0))
        .child(text(t!("island_asks")).font(style(14.0, 400.0)).color(white(0.6)))
        .child(spacer());
    if total > 1 {
        head = head
            .child(round_button("island-prev", &CHEVRON_LEFT, t!("island_previous").into()).on_press(pressed(|st, _| st.step(-1))))
            .child(text(format!("{}/{}", at + 1, total)).font(style(12.0, 500.0)).color(white(0.6)))
            .child(round_button("island-next", &CHEVRON_RIGHT, t!("island_next").into()).on_press(pressed(|st, _| st.step(1))));
    }
    head = head.child(round_button("island-close", &X, t!("island_later").into()).on_press(pressed(|st, _| st.fold())));
    let mut body = col()
        .key(format!("island-card-{}", card.card))
        .w_full()
        .shrink()
        .min_h(0.0)
        .px(18.0)
        .py(16.0)
        .gap(12.0)
        .child(head);
    let several = matches!(&card.answer, Answer::Ask(asked) if asked.len() > 1);
    let question = (!several).then(|| text(card.question.clone()).font(style(15.0, 500.0)).color(Color::WHITE).wrap());
    let detail = card.detail.as_ref().map(|d| text(d.clone()).font(style(13.0, 400.0)).color(white(0.6)).wrap());
    if question.is_some() || detail.is_some() {
        let brief = brief([(!several).then_some(card.question.as_str()), card.detail.as_deref()]);
        let words = col().key("island-words-all").w_full().gap(12.0).children(question).children(detail);
        // Long words give way before the options do, down to their least; brief ones stay whole, and the options give way.
        body = body.child(if brief { words } else { scrolls("island-words").shrink_by(1000.0).min_h(WORDS_LEAST).child(words) });
    }
    let at_a_press = card.answer.at_a_press();
    if let Answer::Ask(asked) = &card.answer {
        let mut questions = col().w_full().gap(12.0);
        for (at, q) in asked.iter().enumerate() {
            let mut one = col().key(format!("island-question-{}", q.id)).w_full().gap(6.0);
            if several {
                one = one.child(text(q.question.clone()).font(style(14.0, 500.0)).color(Color::WHITE).wrap());
            }
            for (id, label) in &q.options {
                let on = st.picked(&q.id).contains(id);
                let (question, option, many) = (q.id.clone(), id.clone(), q.multiple);
                one = one.child(pill(format!("option-{}-{id}", q.id), label.clone(), on).on_press(pressed(move |st, tx| {
                    if at_a_press && st.written(0).is_empty() {
                        st.answer(vec![CardValue { id: question.clone(), values: vec![option.clone()] }], false);
                    } else {
                        st.toggle(&question, &option, many);
                    }
                    tx.instant();
                })));
            }
            questions = questions.child(one.child(words_box(st, at)));
        }
        body = body.child(scrolls("island-questions").child(questions));
    }
    let chat = card.chat.clone();
    let mut foot = row()
        .key("island-foot")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(quiet_button("island-later", t!("island_later").into()).on_press(pressed(|st, _| st.fold())))
        .child(spacer())
        .child(quiet_button("island-open", t!("island_open").into()).on_press(pressed(move |st, _| st.open_in_app(chat.clone()))));
    if matches!(card.answer, Answer::Ask(_)) {
        let ready = st.gathered().is_some();
        foot = foot.child(
            el().key("island-send")
                .role("button")
                .px(14.0)
                .py(7.0)
                .radius(10.0)
                .fill(if ready { Color::WHITE } else { white(0.12) })
                .child(text(t!("island_send")).font(style(13.0, 600.0)).color(if ready { INK } else { white(0.45) }))
                .on_press(pressed(|st, tx| {
                    if st.send() {
                        tx.instant();
                    }
                })),
        );
    }
    let width = if st.feed.live.is_some() { menu::MENU_WIDTH } else { OPEN_WIDTH };
    menu::dropped("island-open-card", width).shrink().min_h(0.0).mb(OPEN_MARGIN).child(body.child(foot))
}

/// Whether a card's words take only a few lines, counted at the narrower card's width.
fn brief(words: [Option<&str>; 2]) -> bool {
    words.into_iter().flatten().flat_map(str::lines).map(|l| 1 + l.chars().count() / 45).sum::<usize>() <= 8
}

/// A part of the open card that gives way when the card is taller than its room: a bot may write words of any length,
/// and the buttons that answer them must stay in reach. Its edge fades where more is hidden.
fn scrolls(key: &str) -> El {
    col().key(key.to_owned()).w_full().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).scroll_edge_fade(20.0)
}

/// The box for the person's own words on the open card's question at `at`; Return sends the card once every
/// question has an answer.
fn words_box(st: &Island, at: usize) -> El {
    let empty = TextEdit::new("");
    let draft = st.drafts.get(&at).unwrap_or(&empty);
    let input = text_input(draft, style(13.0, 400.0))
        .key(format!("island-words-{at}"))
        .label(t!("island_write_placeholder"))
        .single_line()
        .color(Color::WHITE)
        .placeholder(t!("island_write_placeholder"), white(0.4))
        .on_edit(move |st: &mut Island| {
            st.drafts.entry(at).or_insert_with(|| TextEdit::new(""))
        })
        .on_submit(|st: &mut Island, tx: &mut Tx| {
            if st.send() {
                tx.instant();
            }
        });
    el().key(format!("island-write-{at}"))
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(10.0)
        .fill(white(0.08))
        .border(1.0, white(0.14))
        .child(input.grow(1.0))
}

/// What a bot at work is shown doing: using the person's screen, which they should know, or only working.
fn doing(screen: bool) -> &'static str {
    if screen { t!("island_on_screen") } else { t!("island_working") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Card, CardOption, CardQuestion, CardState};

    fn card(questions: Vec<CardQuestion>) -> Card {
        Card {
            id: "c".into(),
            chat: "ch".into(),
            turn: "t".into(),
            bot: "b".into(),
            spec: CardSpec::Question { questions },
            state: CardState::Pending,
            answer: None,
            created_at: 1,
            answered_at: None,
            review: None,
            shown_in: None,
            by_server: false,
        }
    }

    fn question(id: &str, options: &[&str], secret: bool) -> CardQuestion {
        CardQuestion {
            id: id.into(),
            question: format!("{id}?"),
            options: options.iter().map(|o| CardOption { id: (*o).into(), label: o.to_uppercase(), description: None }).collect(),
            secret,
            ..Default::default()
        }
    }

    #[test]
    fn a_card_is_answered_in_the_strip_unless_it_keeps_a_secret() {
        let bot = Bot::default();
        let one = waiting(&card(vec![question("q", &["a", "b"], false)]), bot.clone()).unwrap();
        assert!(one.answer.at_a_press());
        assert!(matches!(&one.answer, Answer::Ask(asked) if asked[0].options[0].1 == "A"));
        let words = waiting(&card(vec![question("q", &[], false)]), bot.clone()).unwrap();
        assert!(!words.answer.at_a_press());
        let secret = waiting(&card(vec![question("q", &[], false), question("r", &[], true)]), bot.clone()).unwrap();
        assert_eq!(secret.answer, Answer::InApp);
        let many = waiting(&card(vec![question("q", &["a"], false), question("r", &[], false)]), bot).unwrap();
        assert!(matches!(&many.answer, Answer::Ask(asked) if asked.len() == 2) && !many.answer.at_a_press());
        assert_eq!(many.question, "q?");
    }

    #[test]
    fn a_card_of_two_questions_goes_once_each_has_an_answer() {
        let mut st = Island::new(None, 0);
        let mut two = asking("c", 1);
        two.answer = Answer::Ask(vec![
            Asked { id: "q".into(), question: "Nasıl?".into(), options: vec![("a".into(), "İyi".into())], multiple: false },
            Asked { id: "r".into(), question: "Not?".into(), options: Vec::new(), multiple: false },
        ]);
        st.take(fed(vec![two]));
        st.open_card(Some("c".into()));
        st.toggle("q", "a", false);
        assert!(!st.send());
        st.drafts = BTreeMap::from([(0, TextEdit::new("")), (1, TextEdit::new(" Kısa bir not "))]);
        assert!(st.send());
        let picks = vec![CardValue { id: "q".into(), values: vec!["a".into()] }, CardValue { id: "r".into(), values: vec!["Kısa bir not".into()] }];
        assert_eq!(st.asked, vec![Out::Words { card: "c".into(), values: picks }]);
    }

    #[test]
    fn the_first_line_of_a_question_is_what_a_peek_shows() {
        assert_eq!(first_line("\n  Hangi gün?  \nAyrıntı"), "Hangi gün?");
        assert_eq!(first_line(""), "");
    }

    fn asking(id: &str, at: i64) -> Waiting {
        Waiting {
            card: id.into(),
            chat: format!("chat-{id}"),
            bot: Bot::default(),
            question: "?".into(),
            detail: None,
            answer: Answer::Ask(vec![Asked { id: "q".into(), question: "?".into(), options: Vec::new(), multiple: false }]),
            created_at: at,
        }
    }

    fn fed(cards: Vec<Waiting>) -> Feed {
        Feed { cards, bar: 24.0, ..Feed::default() }
    }

    /// Feed `f`'s first card open and laid out on the strip's surface.
    fn laid_out(f: Feed) -> rune::Runtime<Island> {
        let mut st = Island::new(None, 0);
        st.take(f);
        st.press_open(Some("c".into()));
        rune::Runtime::new(st, view, ROOM, rune::Env::new(true, 1.0))
    }

    #[test]
    fn the_buttons_of_a_card_with_very_long_words_stay_in_reach() {
        let long = "A bot may write instructions of any length into what it asks the person to allow.\n".repeat(80);
        let ask = |options: usize| {
            let options = (0..options).map(|n| (format!("o{n}"), format!("Option {n}"))).collect();
            let asked = Asked { id: "q".into(), question: "Change the bot?".into(), options, multiple: false };
            Waiting { question: "Change the bot?".into(), detail: Some(long.clone()), answer: Answer::Ask(vec![asked]), ..asking("c", 1) }
        };
        let tall = Feed { notch: true, bar: 37.0, choices: Choices { height: *HEIGHTS.end(), ..Choices::default() }, ..fed(vec![ask(2)]) };
        let talking = Feed { live: Some(Live::silent("chat-c")), ..tall.clone() };
        for f in [tall.clone(), talking] {
            for (press, sent) in [("option-q-o1", Mode::Sent), ("island-foot/island-later", Mode::Compact)] {
                let mut rt = laid_out(f.clone());
                rt.try_click(press).unwrap();
                assert_eq!(rt.state.mode, sent, "{press}");
            }
        }
        // The words that do not fit are read by scrolling, which moves neither the options nor the row below them.
        let mut rt = laid_out(tall.clone());
        rt.frame(0.0);
        let places = |rt: &rune::Runtime<Island>| ["island-words", "option-q-o1"].map(|k| rt.find(k).unwrap());
        let before = places(&rt);
        rt.wheel(before[0].0, before[0].1, -200.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let scrolled = |e: &rune::ElementInfo| e.key.as_deref() == Some("island-words-all") && e.scrolled[1] != 0.0;
        assert!(rt.elements().iter().any(scrolled));
        assert_eq!(places(&rt), before);
        // With more options than fit, they scroll too, and the row below them stays.
        let mut rt = laid_out(Feed { cards: vec![ask(40)], ..tall });
        rt.try_click("island-foot/island-later").unwrap();
        assert_eq!(rt.state.mode, Mode::Compact);
    }

    /// Where the elements keyed `keys` are laid out, as top and height.
    fn heights<const N: usize>(rt: &mut rune::Runtime<Island>, keys: [&str; N]) -> [(f32, f32); N] {
        rt.frame(0.0);
        let all = rt.elements();
        keys.map(|key| all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| (e.target[1], e.target[3])).unwrap())
    }

    #[test]
    fn a_short_question_stays_whole_above_many_options() {
        let asked = |id: usize, options: usize| Asked {
            id: format!("q{id}"),
            question: "Which one?".into(),
            options: (0..options).map(|n| (format!("o{n}"), format!("Option {n}"))).collect(),
            multiple: false,
        };
        let height = |questions: usize, options: usize| {
            let answer = Answer::Ask((0..questions).map(|id| asked(id, options)).collect());
            let card = Waiting { question: "Which one?".into(), detail: Some("Pick what fits.".into()), answer, ..asking("c", 1) };
            let mut rt = laid_out(fed(vec![card]));
            let [words, options] = heights(&mut rt, ["island-words-all", "island-questions"]);
            assert!(words.0 + words.1 <= options.0, "{words:?} {options:?}");
            rt.try_click("island-foot/island-later").unwrap();
            words.1
        };
        assert_eq!(height(1, 25), height(1, 2));
        assert_eq!(height(4, 4), height(2, 1));
    }

    #[test]
    fn words_that_fit_are_shown_whole() {
        let options = ["a", "b"].map(|o| (o.to_owned(), o.to_owned())).to_vec();
        let answer = Answer::Ask(vec![Asked { id: "q".into(), question: "?".into(), options, multiple: false }]);
        let card = Waiting { detail: Some("A line of what is asked.\n".repeat(25)), answer, ..asking("c", 1) };
        let mut rt = laid_out(fed(vec![card]));
        let [seen, whole] = heights(&mut rt, ["island-words", "island-words-all"]);
        assert!(whole.1 > 320.0 && (seen.1 - whole.1).abs() < 0.5, "{seen:?} {whole:?}");
        rt.try_click("option-q-b").unwrap();
        assert_eq!(rt.state.mode, Mode::Sent);
    }

    #[test]
    fn only_a_card_made_after_the_start_peeks_and_only_once() {
        let mut st = Island::new(None, 100);
        // There before the app started: no peek, also not when the server's news comes in several parts.
        st.take(fed(vec![]));
        st.take(fed(vec![asking("old", 50)]));
        assert_eq!(st.mode, Mode::Compact);
        st.take(fed(vec![asking("old", 50), asking("new", 150)]));
        assert_eq!((st.mode, st.peek.as_deref()), (Mode::Peek, Some("new")));
        st.tick(10.0);
        st.tick(10.0 + PEEK);
        assert_eq!(st.mode, Mode::Compact);
        // The server went away and came back: the same card is no news.
        st.take(fed(vec![]));
        st.take(fed(vec![asking("old", 50), asking("new", 150)]));
        assert_eq!(st.mode, Mode::Compact);
    }

    #[test]
    fn a_card_drops_down_only_away_from_the_app_and_when_the_person_wants_it() {
        let front = Feed { front: true, ..fed(vec![asking("c", 1)]) };
        let mut st = Island::new(None, 0);
        st.take(front);
        assert_eq!(st.mode, Mode::Compact);
        st.take(fed(vec![asking("c", 1)]));
        assert_eq!(st.mode, Mode::Compact, "seen in the app, it is not news once the app is left");
        let mut st = Island::new(None, 0);
        st.take(Feed { choices: Choices { cards: false, ..Choices::default() }, ..fed(vec![asking("c", 1)]) });
        assert_eq!(st.mode, Mode::Compact);
    }

    #[test]
    fn on_a_plain_menu_bar_the_strip_rests_only_when_the_person_wants_it() {
        let quiet = Choices { plain: false, ..Choices::default() };
        let rest = Feed { talk: Some(Bot::default()), choices: quiet, ..fed(vec![]) };
        assert!(!rest.shown());
        assert!(Feed { notch: true, ..rest.clone() }.shown());
        assert!(Feed { choices: Choices::default(), ..rest.clone() }.shown());
        assert!(Feed { cards: vec![asking("c", 1)], ..rest }.shown());
    }

    #[test]
    fn narrow_the_strip_still_clears_the_camera_notch_and_holds_a_talks_length() {
        let narrow = Choices { width: *WIDTHS.start(), ..Choices::default() };
        let f = Feed { notch: true, bar: 37.0, choices: narrow, ..Feed::default() };
        assert!(small_width(&f) >= NOTCH_WIDTH + 2.0 * 36.0);
        let live = Feed { live: Some(Live::silent("c")), ..f };
        assert_eq!(small_width(&live), NOTCH_WIDTH + 2.0 * WING);
    }

    #[test]
    fn an_answer_the_person_closed_stays_closed_until_the_next_one() {
        let mut st = Island::new(None, 0);
        st.feed.answer = Some(("1".into(), "Two came.".into()));
        assert_eq!(st.told(), Some("Two came."));
        st.read = Some("1".into());
        assert_eq!(st.told(), None);
        st.feed.answer = Some(("2".into(), "None.".into()));
        assert_eq!(st.told(), Some("None."));
    }

    #[test]
    fn a_peek_lasts_from_the_first_look_at_the_clock_not_from_the_last_one() {
        let mut st = Island::new(None, 0);
        // The strip's clock was last read long ago; the peek is timed from the next reading.
        st.tick(5.0);
        st.take(fed(vec![asking("c", 1)]));
        assert_eq!(st.tick(500.0), (false, Some(500.0 + PEEK)));
        assert_eq!(st.tick(500.0 + PEEK - 0.1).0, false);
        assert_eq!(st.mode, Mode::Peek);
        assert_eq!(st.tick(500.0 + PEEK), (true, None));
        assert_eq!(st.mode, Mode::Compact);
    }

    #[test]
    fn an_answer_goes_to_the_open_card_and_the_strip_says_so_for_a_moment() {
        let mut st = Island::new(None, 0);
        st.take(fed(vec![asking("a", 1), asking("b", 2)]));
        st.open_card(Some("b".into()));
        st.drafts = BTreeMap::from([(0, TextEdit::new("Salı"))]);
        assert!(st.send());
        assert_eq!(st.asked, vec![Out::Words { card: "b".into(), values: vec![CardValue { id: "q".into(), values: vec!["Salı".into()] }] }]);
        assert_eq!(st.mode, Mode::Sent);
        st.tick(1.0);
        assert_eq!(st.tick(1.0 + SENT), (true, None));
        // A card answered elsewhere while open: the next one opens in its place.
        st.open_card(Some("a".into()));
        st.take(fed(vec![asking("b", 2)]));
        assert_eq!((st.mode, st.open.as_deref()), (Mode::Open, Some("b")));
    }

    #[test]
    fn a_card_stays_open_below_a_talk_until_it_is_answered_or_put_aside() {
        let live = Live::silent("chat-a");
        let talking = |cards| Feed { live: Some(live.clone()), ..fed(cards) };
        // Asked before the talk, or of another chat, or asked during it: only the talk's own card opens.
        let mut st = Island::new(None, 100);
        st.take(talking(vec![asking("a", 1), asking("b", 2)]));
        assert_eq!((st.mode, st.open.as_deref()), (Mode::Open, Some("a")));
        st.fold();
        st.take(talking(vec![asking("a", 1), asking("b", 2)]));
        assert_eq!(st.mode, Mode::Compact, "put aside, it does not open by itself again");
        // One answered and still on its way does not open again either; when it did not go, it does.
        st.press_open(Some("a".into()));
        st.answer(Vec::new(), false);
        st.tick(1.0);
        st.tick(1.0 + SENT);
        assert_eq!(st.mode, Mode::Compact);
        st.answer_failed();
        st.tick(5.0);
        st.tick(5.0 + NOT_SENT);
        assert_eq!((st.mode, st.open.as_deref()), (Mode::Open, Some("a")));
    }

    #[test]
    fn an_answer_that_did_not_go_says_so_for_longer() {
        let mut st = Island::new(None, 0);
        st.answer_failed();
        assert_eq!(st.mode, Mode::NotSent);
        assert_eq!(st.tick(1.0), (false, Some(1.0 + NOT_SENT)));
        assert_eq!(st.tick(1.0 + SENT), (false, Some(1.0 + NOT_SENT)), "still shown after the time a sent answer has");
        assert_eq!(st.tick(1.0 + NOT_SENT), (true, None));
        assert_eq!(st.mode, Mode::Compact);
    }
}
