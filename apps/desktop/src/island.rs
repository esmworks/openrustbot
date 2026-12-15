//! The strip at the top of the screen: a black shape that hangs from the top edge of the main display, over the menu
//! bar, and shows what the bots wait on the person for, so a question is seen and answered without switching to the
//! app; while nothing waits, it shows which bots are at work. It stays out of sight while there is neither.
//!
//! Small, it shows who asks and how many things wait; a card that has just come shows its question for a moment.
//! Pressed, it opens to the card itself, answered there with an option, several options, or words of one's own; a
//! card that asks for more (a form, several questions, a code kept secret) opens its chat in the app instead. While
//! only work goes on, pressing it opens that bot's chat, or a list to pick one from when several work. On a Mac with a
//! camera notch the small shape grows around the notch and keeps its middle clear.
//!
//! It is an overlay of its own, with its own state: the window feeds it what waits ([`feed`]) whenever the server's
//! news has been taken in, which goes on while the window is closed, and it sends answers and openings back through
//! the app's handle. Its surface is transparent and lets clicks through wherever the shape is not.

use crate::Host;
use crate::shell::{self, CHECK, CHEVRON_LEFT, CHEVRON_RIGHT, X};
use crate::text::{plural, t};
use protocol::{Bot, CardSpec, CardValue};
use rune::{
    AppHandle, Color, Cx, El, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlaySpec, TextEdit,
    TextStyle, Tx, col, el, icon, row, spacer, text, text_input,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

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
/// Room on each side of the notch for a face and the count.
const WING: f32 = 54.0;
/// Room on each side of the notch while bots work: a face and a name, and the word that they work.
const WORK_WING: f32 = 128.0;
const OPEN_WIDTH: f32 = 520.0;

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
    fn at_a_press(&self) -> bool {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Compact,
    /// A card that just came, for a moment.
    Peek,
    Open,
    /// The open list of bots at work.
    Workers,
    /// An answer went.
    Sent,
    /// An answer did not go; the app's notice says why, and the card waits again.
    NotSent,
}

/// What the strip asks of the app.
#[derive(Debug, PartialEq)]
enum Out {
    Answer { card: String, values: Vec<CardValue> },
    /// Some words of the person's own are in `values`: the card is answered in words, the way its own box does.
    Words { card: String, values: Vec<CardValue> },
    Open { chat: String },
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
    peek: Option<String>,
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
    let handle = app.overlay(spec.poll(poll).on_key(on_key), state);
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

/// Gives the strip what waits now, when that changed since it was last given.
pub fn feed(s: &Host) {
    if HANDLE.with_borrow(Option::is_none) {
        return;
    }
    let feed = if s.prefs.island && s.connected { gather(s) } else { Feed::default() };
    if LAST.with_borrow(|last| last.as_ref() == Some(&feed)) {
        return;
    }
    LAST.with_borrow_mut(|last| *last = Some(feed.clone()));
    if feed.cards.is_empty() && feed.work.is_empty() {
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
    let (bar, notch) = menu_bar();
    Feed { cards, work, bar, notch }
}

fn waiting(card: &protocol::Card, bot: Bot) -> Option<Waiting> {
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
            peek: None,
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
            && !matches!(self.mode, Mode::Open | Mode::Workers)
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
        if self.mode == Mode::Workers && feed.work.is_empty() {
            self.mode = Mode::Compact;
        }
        self.feed = feed;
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
        self.open_card(None);
        self.settle();
    }

    /// Hides the strip once it has nothing left to show.
    fn settle(&self) {
        show(matches!(self.mode, Mode::Sent | Mode::NotSent) || !self.feed.cards.is_empty() || !self.feed.work.is_empty());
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
        if !matches!(self.mode, Mode::Peek | Mode::Sent | Mode::NotSent) {
            return (false, None);
        }
        if now >= self.until {
            self.mode = Mode::Compact;
            self.peek = None;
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
    changed
}

fn on_key(st: &mut Island, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && matches!(st.mode, Mode::Open | Mode::Workers) {
        st.fold();
        tx.instant();
        return true;
    }
    false
}

// ---- Drawing ------------------------------------------------------------------------------------------------------

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

fn white(a: f32) -> Color {
    Color::WHITE.alpha(a)
}

/// The shape, hanging from the top edge: its top corners sit above the screen, so only the lower ones show round.
fn shape(key: &str, width: f32, height: Option<f32>, radius: f32) -> El {
    let s = col().key(key.to_owned()).hit().w(width).mt(-radius).pt(radius).radius(radius).fill(INK).clip_rounded(radius);
    match height {
        Some(h) => s.h(h + radius),
        None => s,
    }
}

fn view(st: &Island, _: &mut Cx<Island>) -> El {
    let root = col().key("island").w_full().h_full().items_center();
    let f = &st.feed;
    let at_work = f.cards.is_empty() && !f.work.is_empty();
    let body = match st.mode {
        Mode::Sent => Some(sent(f)),
        Mode::NotSent => Some(not_sent(f)),
        _ if f.cards.is_empty() && f.work.is_empty() => None,
        Mode::Open => match st.current() {
            Some((at, card)) => Some(open(st, at, card)),
            None => Some(compact(st, at_work)),
        },
        Mode::Workers => Some(workers(f)),
        Mode::Peek => match st.peek.as_ref().and_then(|p| f.cards.iter().find(|c| &c.card == p)) {
            Some(card) => Some(peek(f, card)),
            None => Some(compact(st, at_work)),
        },
        Mode::Compact => Some(compact(st, at_work)),
    };
    root.children(body)
}

fn small_width(f: &Feed, at_work: bool) -> f32 {
    match (f.notch, at_work) {
        (true, true) => NOTCH_WIDTH + 2.0 * WORK_WING,
        (true, false) => NOTCH_WIDTH + 2.0 * WING,
        (false, true) => 300.0,
        (false, false) => 216.0,
    }
}

fn small_radius(f: &Feed) -> f32 {
    (f.bar / 2.0).min(16.0)
}

fn face(bot: &Bot, size: f32) -> El {
    el().w(size).h(size).center().child(shell::avatar(bot, size))
}

/// The faces of the first few bots, overlapping.
fn faces(bots: &[&Bot], size: f32) -> El {
    let mut out = row().key("faces").center_y();
    for (i, b) in bots.iter().take(3).enumerate() {
        out = out.child(face(b, size).ml(if i == 0 { 0.0 } else { -size / 3.0 }));
    }
    out
}

fn compact(st: &Island, at_work: bool) -> El {
    let f = &st.feed;
    let width = small_width(f, at_work);
    let h = f.bar;
    let size = (h - 10.0).clamp(14.0, 22.0);
    let line = |words: String| text(words).font(style(12.0, 500.0)).color(white(0.9)).truncate().min_w(0.0);
    let (left, right): (El, El) = if at_work {
        let bots: Vec<&Bot> = f.work.iter().map(|w| &w.bot).collect();
        let name = match f.work.as_slice() {
            [one] => one.bot.name.clone(),
            all => plural!("island_working_summary", all.len()),
        };
        (
            row().gap(6.0).center_y().min_w(0.0).child(faces(&bots, size)).child(line(name)),
            row().gap(6.0).center_y().child(working_dot()).child(line(doing(f.work.iter().any(|w| w.screen)).into())),
        )
    } else {
        let bots: Vec<&Bot> = f.cards.iter().map(|c| &c.bot).collect();
        let count = text(f.cards.len().to_string()).font(style(13.0, 700.0)).color(hex_amber());
        if f.notch {
            (faces(&bots, size), count)
        } else {
            (row().gap(6.0).center_y().min_w(0.0).child(faces(&bots, size)).child(line(plural!("island_summary", f.cards.len()))), count)
        }
    };
    let content = row().key("island-small").w_full().h(h).px(12.0).center_y().child(left).child(spacer()).child(right);
    shape("island-shape", width, Some(h), small_radius(f)).child(content).on_press_tx(move |st: &mut Island, tx: &mut Tx| {
        if !st.feed.cards.is_empty() {
            let first = st.feed.cards.first().map(|c| c.card.clone());
            st.press_open(first);
        } else if let [one] = st.feed.work.as_slice() {
            let chat = one.chat.clone();
            st.open_in_app(chat);
        } else {
            st.mode = Mode::Workers;
        }
        tx.instant();
    })
}

fn hex_amber() -> Color {
    shell::hex("#f59e0b")
}

fn working_dot() -> El {
    el().w(6.0).h(6.0).radius(3.0).fill(shell::hex("#10b981"))
}

fn peek(f: &Feed, card: &Waiting) -> El {
    let width = small_width(f, false).max(400.0);
    let h = f.bar + 38.0;
    let who = row()
        .gap(6.0)
        .center_y()
        .min_w(0.0)
        .child(face(&card.bot, 20.0))
        .child(text(card.bot.name.clone()).font(style(13.0, 600.0)).color(Color::WHITE).truncate().min_w(0.0))
        .child(text(t!("island_asks")).font(style(13.0, 400.0)).color(white(0.6)));
    let content = col()
        .key("island-peek")
        .w_full()
        .h(h)
        .px(16.0)
        .pt(f.bar - 4.0)
        .gap(2.0)
        .child(who)
        .child(text(first_line(&card.question)).font(style(13.0, 400.0)).color(white(0.85)).truncate());
    let id = card.card.clone();
    shape("island-shape", width, Some(h), 22.0).child(content).on_press_tx(move |st: &mut Island, tx: &mut Tx| {
        st.press_open(Some(id.clone()));
        tx.instant();
    })
}

/// Where an open shape's content starts: under the menu bar when its middle is the camera notch, which would hide
/// a name or a question running under it.
fn below_bar(f: &Feed) -> f32 {
    if f.notch { f.bar + 6.0 } else { 10.0 }
}

fn first_line(words: &str) -> String {
    words.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_owned()
}

fn sent(f: &Feed) -> El {
    let h = f.bar.max(BAR);
    let check = icon(&CHECK, 14.0).color(shell::hex("#10b981"));
    let words = text(t!("island_sent")).font(style(12.0, 500.0)).color(white(0.9));
    // Beside the notch the mark and the word go on either side of it; on a plain bar they sit together.
    let content = if f.notch {
        row().key("island-sent").w_full().h(h).px(14.0).center_y().child(check).child(spacer()).child(words)
    } else {
        row().key("island-sent").w_full().h(h).px(14.0).gap(6.0).center().child(check).child(words)
    };
    shape("island-shape", small_width(f, false), Some(h), small_radius(f)).child(content)
}

fn not_sent(f: &Feed) -> El {
    let h = f.bar.max(BAR);
    let mark = icon(&X, 14.0).color(shell::hex("#ef4444"));
    let words = text(t!("island_not_sent")).font(style(12.0, 500.0)).color(white(0.9));
    let content = if f.notch {
        row().key("island-not-sent").w_full().h(h).px(14.0).center_y().child(mark).child(spacer()).child(words)
    } else {
        row().key("island-not-sent").w_full().h(h).px(14.0).gap(6.0).center().child(mark).child(words)
    };
    shape("island-shape", small_width(f, false), Some(h), small_radius(f)).child(content)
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
    el().key(key.to_owned()).role("button").label(label).w(26.0).h(26.0).radius(13.0).center().hover(white(0.12)).child(icon(glyph, 15.0).color(white(0.8)))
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
            .child(round_button("island-prev", &CHEVRON_LEFT, t!("island_previous").into()).on_press(|st: &mut Island| st.step(-1)))
            .child(text(format!("{}/{}", at + 1, total)).font(style(12.0, 500.0)).color(white(0.6)))
            .child(round_button("island-next", &CHEVRON_RIGHT, t!("island_next").into()).on_press(|st: &mut Island| st.step(1)));
    }
    head = head.child(round_button("island-close", &X, t!("island_later").into()).on_press(|st: &mut Island| st.fold()));
    let mut body = col()
        .key(format!("island-card-{}", card.card))
        .w_full()
        .px(18.0)
        .pt(below_bar(&st.feed))
        .pb(16.0)
        .gap(12.0)
        .child(head);
    let several = matches!(&card.answer, Answer::Ask(asked) if asked.len() > 1);
    if !several {
        body = body.child(text(card.question.clone()).font(style(15.0, 500.0)).color(Color::WHITE).wrap());
    }
    if let Some(detail) = &card.detail {
        body = body.child(text(detail.clone()).font(style(13.0, 400.0)).color(white(0.6)).wrap());
    }
    let at_a_press = card.answer.at_a_press();
    if let Answer::Ask(asked) = &card.answer {
        for (at, q) in asked.iter().enumerate() {
            let mut one = col().key(format!("island-question-{}", q.id)).w_full().gap(6.0);
            if several {
                one = one.child(text(q.question.clone()).font(style(14.0, 500.0)).color(Color::WHITE).wrap());
            }
            for (id, label) in &q.options {
                let on = st.picked(&q.id).contains(id);
                let (question, option, many) = (q.id.clone(), id.clone(), q.multiple);
                one = one.child(pill(format!("option-{}-{id}", q.id), label.clone(), on).on_press_tx(move |st: &mut Island, tx: &mut Tx| {
                    if at_a_press && st.written(0).is_empty() {
                        st.answer(vec![CardValue { id: question.clone(), values: vec![option.clone()] }], false);
                    } else {
                        st.toggle(&question, &option, many);
                    }
                    tx.instant();
                }));
            }
            body = body.child(one.child(words_box(st, at)));
        }
    }
    let chat = card.chat.clone();
    let mut foot = row()
        .key("island-foot")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(quiet_button("island-later", t!("island_later").into()).on_press(|st: &mut Island| st.fold()))
        .child(spacer())
        .child(quiet_button("island-open", t!("island_open").into()).on_press(move |st: &mut Island| st.open_in_app(chat.clone())));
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
                .on_press_tx(|st: &mut Island, tx: &mut Tx| {
                    if st.send() {
                        tx.instant();
                    }
                }),
        );
    }
    shape("island-shape", OPEN_WIDTH, None, 28.0).child(body.child(foot))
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

fn workers(f: &Feed) -> El {
    let mut list = col().key("island-workers").w_full().px(12.0).pt(below_bar(f)).pb(12.0).gap(2.0);
    for w in &f.work {
        let chat = w.chat.clone();
        list = list.child(
            row()
                .key(format!("worker-{}", w.bot.id))
                .role("button")
                .w_full()
                .px(8.0)
                .py(8.0)
                .gap(10.0)
                .radius(10.0)
                .center_y()
                .hover(white(0.1))
                .child(face(&w.bot, 22.0))
                .child(text(w.bot.name.clone()).font(style(14.0, 500.0)).color(Color::WHITE).truncate().min_w(0.0))
                .child(spacer())
                .child(working_dot())
                .child(text(doing(w.screen)).font(style(12.0, 500.0)).color(white(0.6)))
                .on_press(move |st: &mut Island| st.open_in_app(chat.clone())),
        );
    }
    let foot = row().key("island-foot").w_full().px(12.0).pb(10.0).child(spacer()).child(quiet_button("island-later", t!("island_later").into()).on_press(|st: &mut Island| st.fold()));
    shape("island-shape", 360.0, None, 24.0).child(list).child(foot)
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
        Feed { cards, work: Vec::new(), bar: 24.0, notch: false }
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
