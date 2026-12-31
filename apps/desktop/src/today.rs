//! The pages the list's bottom bar opens: the day (what waits for the person, what their bots did, how their
//! routines ran) here, and the others, each drawn by a module of its own.

use protocol::{CardSpec, RoutineRun, RunStatus, Today};
use rune::tok::type_;
use rune::{El, TextStyle, Tx, col, el, row, spacer, text};
use session_view::palette::Pal;

use crate::botpage::{page, round, section_title};
use crate::panels::{self, Loaded, Screen};
use crate::text::{plural, t};
use crate::{Host, shell};

/// The pages of the bottom bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Today,
    Tasks,
    Meetings,
    Apps,
    Discover,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Today, Tool::Tasks, Tool::Meetings, Tool::Apps, Tool::Discover];

    /// The tools `s`'s person has: a guest records no meeting and connects no app, so those pages are not theirs.
    pub fn of(s: &Host) -> &'static [Tool] {
        if s.is_guest() { &[Tool::Today, Tool::Tasks] } else { &Tool::ALL }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Today => t!("today_tool_today"),
            Tool::Tasks => t!("today_tool_tasks"),
            Tool::Meetings => t!("today_tool_meetings"),
            Tool::Apps => t!("today_tool_apps"),
            Tool::Discover => t!("today_tool_discover"),
        }
    }

    /// Its icon in the bottom bar, and where it is found by name.
    pub fn icon(self) -> &'static rune::Icon {
        match self {
            Tool::Today => &shell::SUN,
            Tool::Tasks => &shell::LIST_TODO,
            Tool::Meetings => &shell::USERS,
            Tool::Apps => &shell::LAYOUT_GRID,
            Tool::Discover => &shell::COMPASS,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tool::Today => "today",
            Tool::Tasks => "tasks",
            Tool::Meetings => "meetings",
            Tool::Apps => "apps",
            Tool::Discover => "discover",
        }
    }
}

/// The local midnight before `now`, in Unix milliseconds: the day starts there for the person, whatever clock the
/// server keeps.
pub fn midnight(now: i64) -> i64 {
    let t = rune::LocalTime::at(now);
    now - ((t.hour * 3600 + t.minute * 60 + t.second) as i64) * 1000 - now.rem_euclid(1000)
}

impl Host {
    /// Opens one of the bottom bar's pages; the day is read again each time it opens.
    pub(crate) fn open_tool(&mut self, tool: Tool) {
        self.mark_seen();
        self.said = None;
        self.chats_menu = false;
        self.model_menu = None;
        self.account_menu = false;
        self.screen = Screen::Tool(tool);
        match tool {
            Tool::Today => self.ask_today(true),
            Tool::Discover => self.open_discover(self.discover.part),
            Tool::Tasks => {
                self.board.read = false;
                self.ask_tasks();
            }
            Tool::Meetings => {
                self.meetings.read = false;
                self.ask_meetings();
            }
            Tool::Apps => {
                self.apps.read = false;
                self.ask_apps();
            }
        }
        self.rebuild();
    }

    fn loose_end_done(&mut self, id: &str) {
        if let Some(day) = &mut self.today {
            day.loose_ends.retain(|x| x.id != id);
        }
        let (api, id) = (self.api.clone(), id.to_owned());
        let since = midnight(self.now_ms);
        self.job(async move {
            api.loose_end_done(&id).await?;
            Ok(Loaded::Today(api.today(since, client::today::local_zone().as_deref()).await?))
        });
    }

    /// Puts one off to the next morning. It leaves the page once the server did, so one it refuses stays there.
    fn put_off_loose_end(&mut self, id: &str) {
        let (api, id) = (self.api.clone(), id.to_owned());
        let since = midnight(self.now_ms);
        self.job(async move {
            api.put_off_loose_end(&id).await?;
            Ok(Loaded::Today(api.today(since, client::today::local_zone().as_deref()).await?))
        });
    }

    fn promise_done(&mut self, id: &str) {
        if let Some(day) = &mut self.today {
            day.promises.retain(|x| x.id != id);
        }
        let (api, id) = (self.api.clone(), id.to_owned());
        let since = midnight(self.now_ms);
        self.job(async move {
            api.promise_done(&id).await?;
            Ok(Loaded::Today(api.today(since, client::today::local_zone().as_deref()).await?))
        });
    }

    /// Reads the day again. `there` is whether the person asked for it: a read the app makes by itself says no zone, as
    /// the person may be somewhere else with their phone.
    pub(crate) fn ask_today(&self, there: bool) {
        let api = self.api.clone();
        let since = midnight(self.now_ms);
        let zone = client::today::local_zone().filter(|_| there);
        self.job(async move { Ok(Loaded::Today(api.today(since, zone.as_deref()).await?)) });
    }

    /// Opens a new routine for the bot with the words the person kept sending, named by their first words.
    fn routine_from_idea(&mut self, bot: &str, text: &str, schedule: Option<&protocol::Schedule>) {
        self.open_routine(None, bot);
        if let Some(schedule) = schedule {
            self.routine_page.take_schedule(schedule);
        }
        let name: String = text.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
        let name: String = name.chars().take(60).collect();
        self.routine_page.name = rune::TextEdit::new(&name);
        self.routine_page.prompt = rune::TextEdit::new(text);
    }

    pub(crate) fn leave_tool(&mut self) {
        self.said = None;
        self.screen = Screen::Chat;
        self.rebuild();
    }
}

/// Whether the page has what it shows.
pub(crate) fn read(s: &Host) -> bool {
    match s.screen {
        Screen::Tool(Tool::Today) => s.today.is_some(),
        Screen::Tool(Tool::Discover) => s.discover.catalog.is_some() && s.settings.connect.list.is_some(),
        Screen::Tool(Tool::Tasks) => s.board.read,
        Screen::Tool(Tool::Meetings) => crate::meetings::read(s),
        Screen::Tool(Tool::Apps) => s.apps.read,
        _ => true,
    }
}

pub fn view(s: &Host, p: &Pal, tool: Tool) -> El {
    let header = row()
        .key("tool-page-header")
        .w_full()
        .h(shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .child(round(p, "tool-back", &shell::CHEVRON_LEFT, t!("today_back")).on_press(|s: &mut Host| s.leave_tool()))
        .child(text(tool.name()).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0));
    if tool == Tool::Tasks {
        return crate::board::view(s, p, header);
    }
    if tool == Tool::Meetings {
        return crate::meetings::view(s, p, header);
    }
    if tool == Tool::Apps {
        return crate::apps::view(s, p, header);
    }
    if tool == Tool::Discover {
        return crate::discover::view(s, p, header);
    }
    let sections = match tool {
        Tool::Today => day(s, p),
        Tool::Tasks | Tool::Meetings | Tool::Apps | Tool::Discover => vec![],
    };
    page(s, p, header, sections)
}

fn day(s: &Host, p: &Pal) -> Vec<El> {
    let Some(d) = &s.today else {
        return vec![panels::faint(p, t!("today_reading"))];
    };
    let mut out = vec![summary(s, p, d)];
    if let Some(second) = crate::second_yes::waiting(p, &d.second) {
        out.push(section_title(p, "today-second-title", t!("second_waiting")));
        out.push(second);
    }
    out.push(section_title(p, "today-waiting-title", t!("today_waiting")));
    out.push(waiting(s, p, d));
    if !d.promises.is_empty() {
        out.push(section_title(p, "today-promises-title", t!("today_promises")));
        out.push(promises(s, p, d));
    }
    if !d.loose_ends.is_empty() {
        out.push(section_title(p, "today-loose-ends-title", t!("today_loose_ends")));
        out.push(loose_ends(s, p, d));
    }
    // What the assistant found while following the person's work, then what the routines they made warn of.
    let (found, warned): (Vec<_>, Vec<_>) = d.alerts.iter().partition(|a| s.follows_work(&a.routine));
    if !found.is_empty() {
        out.push(section_title(p, "today-work-title", t!("work_found")));
        let few = if s.today_work_all { found.len() } else { FIRST_FOUND };
        let mut list = alerts(s, p, "today-work", found.get(..few).unwrap_or(&found));
        if found.len() > FIRST_FOUND {
            let words = if s.today_work_all { t!("settings_notes_fewer").to_owned() } else { t!("settings_notes_all", count = found.len()) };
            list = list.child(crate::settings::note_rows::more(p, "today-work-more", words, |s| s.today_work_all = !s.today_work_all));
        }
        out.push(list);
    }
    if !warned.is_empty() {
        out.push(section_title(p, "today-alerts-title", t!("today_alerts")));
        out.push(alerts(s, p, "today-alerts", &warned));
    }
    if let Some(did) = d.proactive.as_ref().and_then(|d| crate::proactivity::section(s, p, d)) {
        out.push(section_title(p, "today-proactive-title", t!("proactive_today")));
        out.push(did);
    }
    if d.open_flags > 0 {
        // What the bots found missing waits on the person as a question does: the answers are in Memory.
        let line = panels::line("today-flags".into())
            .role("button")
            .label(t!("today_open_settings"))
            .radius(12.0)
            .hover(p.layer2)
            .child(text(plural!("today_open_flags", d.open_flags)).color(p.text))
            .child(spacer())
            .on_press(|s: &mut Host| {
                s.open_settings();
                s.open_tab(crate::panels::Tab::Memory);
            });
        out.push(boxed("today-flags-box", p).child(line));
    }
    if !d.routine_ideas.is_empty() {
        out.push(section_title(p, "today-ideas-title", t!("today_routine_ideas")));
        out.push(routine_ideas(s, p, d));
    }
    if !d.arrivals.is_empty() {
        out.push(section_title(p, "today-arrivals-title", t!("today_arrivals")));
        out.push(arrivals(p, d));
    }
    out.push(section_title(p, "today-bots-title", t!("today_bots")));
    out.push(bots(s, p, d));
    out.push(section_title(p, "today-runs-title", t!("today_routines")));
    out.push(runs(s, p, d));
    if let Some(week) = week(p, d) {
        out.push(section_title(p, "today-week-title", t!("today_week")));
        out.push(week);
    }
    out
}

/// The last seven days, only what was not none; nothing at all when everything was.
fn week(p: &Pal, d: &Today) -> Option<El> {
    let w = &d.week;
    let mut lines: Vec<(String, String, Option<crate::panels::Tab>)> = vec![];
    if w.turns > 0 {
        lines.push(("week-turns".into(), plural!("today_week_turns", w.turns), None));
    }
    if w.runs_done > 0 {
        lines.push(("week-runs-done".into(), plural!("today_week_runs_done", w.runs_done), Some(crate::panels::Tab::Routines)));
    }
    if w.runs_failed > 0 {
        lines.push(("week-runs-failed".into(), plural!("today_week_runs_failed", w.runs_failed), Some(crate::panels::Tab::Routines)));
    }
    if w.cards_answered > 0 {
        lines.push(("week-cards".into(), plural!("today_week_cards", w.cards_answered), None));
    }
    if w.minutes > 0 {
        lines.push(("week-minutes".into(), plural!("today_week_minutes", w.minutes), None));
    }
    if w.mails_received > 0 {
        lines.push(("week-mails".into(), plural!("today_week_mails", w.mails_received), None));
    }
    if w.cost_usd > 0.0 {
        lines.push(("week-cost".into(), t!("today_spent", cost = crate::usage::dollars(w.cost_usd)), Some(crate::panels::Tab::Usage)));
    }
    if lines.is_empty() {
        return None;
    }
    let mut b = boxed("today-week", p);
    for (key, words, tab) in lines {
        let mut line = panels::line(key).child(text(words).color(p.text)).child(spacer());
        if let Some(tab) = tab {
            line = line.role("button").label(t!("today_open_settings")).radius(12.0).hover(p.layer2).on_press(move |s: &mut Host| {
                s.open_settings();
                s.open_tab(tab);
            });
        }
        b = b.child(line);
    }
    Some(b)
}

fn summary(s: &Host, p: &Pal, d: &Today) -> El {
    let turns: u32 = d.bots.iter().map(|b| b.turns).sum();
    let mut parts = vec![];
    if !d.waiting.is_empty() {
        parts.push(plural!("today_sum_waiting", d.waiting.len()));
    }
    if turns > 0 {
        parts.push(plural!("today_sum_turns", turns));
    }
    let runs = d.runs.iter().filter(|r| !s.follows_work(&r.routine)).count();
    if runs > 0 {
        parts.push(plural!("today_sum_runs", runs));
    }
    if d.cost_usd > 0.0 {
        parts.push(t!("today_spent", cost = crate::usage::dollars(d.cost_usd)));
    }
    let words = if parts.is_empty() { t!("today_nothing").to_owned() } else { t!("today_summary", parts = parts.join(", ")) };
    let t = rune::LocalTime::at(s.now_ms);
    let months: [&str; 12] = [
        t!("today_month_1"),
        t!("today_month_2"),
        t!("today_month_3"),
        t!("today_month_4"),
        t!("today_month_5"),
        t!("today_month_6"),
        t!("today_month_7"),
        t!("today_month_8"),
        t!("today_month_9"),
        t!("today_month_10"),
        t!("today_month_11"),
        t!("today_month_12"),
    ];
    col()
        .key("today-summary")
        .w_full()
        .gap(4.0)
        .child(text(t!("today_date", day = t.day, month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default())).font(type_::LABEL).color(p.muted))
        .child(text(words).font(TextStyle::new(15.0, 500.0)).color(p.text).wrap())
}

fn boxed(key: &str, p: &Pal) -> El {
    col().key(key.to_owned()).w_full().px(16.0).py(8.0).radius(16.0).fill(shell::soft(p))
}

fn empty(p: &Pal, key: &str, words: &str) -> El {
    panels::line(key.to_owned()).child(panels::faint(p, words))
}

pub(crate) fn bot_name(s: &Host, bot: &str) -> String {
    s.store.bots().iter().find(|b| b.id == bot).map(|b| b.name.clone()).unwrap_or_else(|| t!("today_deleted_bot").into())
}

/// What a card asks, in one line.
fn asks(spec: &CardSpec) -> String {
    match spec {
        CardSpec::Question { questions } => questions.first().map(|q| q.question.clone()).unwrap_or_default(),
        CardSpec::Form { title, .. } => title.clone(),
        _ => String::new(),
    }
}

/// A row that opens a chat.
pub(crate) fn opens(key: String, chat: String, p: &Pal) -> El {
    panels::line(key)
        .role("button")
        .label(t!("today_open_chat"))
        .radius(12.0)
        .hover(p.layer2)
        .on_press(move |s: &mut Host, _: &mut Tx| s.select(&chat))
}

pub(crate) fn words(p: &Pal, first: String, second: Option<String>, alarm: bool) -> El {
    col()
        .key("row-words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(first).font(TextStyle::new(14.0, 500.0)).color(if alarm { shell::hex("#ef4444") } else { p.text }).truncate())
        .children(second.map(|w| text(w).font(type_::LABEL).color(p.muted).truncate()))
}

fn waiting(s: &Host, p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-waiting", p);
    let routines = s.store.routines();
    let failing: Vec<_> = d.failing.iter().filter_map(|id| routines.iter().find(|r| &r.id == id)).collect();
    if d.waiting.is_empty() && failing.is_empty() {
        return b.child(empty(p, "waiting-none", t!("today_waiting_none")));
    }
    for card in &d.waiting {
        let face = s.store.bots().iter().find(|x| x.id == card.bot).map(|bot| shell::avatar(bot, 28.0));
        let asked = asks(&card.spec);
        b = b.child(
            opens(format!("waiting-{}", card.id), card.place().to_owned(), p)
                .children(face)
                .child(words(p, t!("today_asking", name = bot_name(s, &card.bot)), Some(asked).filter(|a| !a.is_empty()), false))
                .child(text(t!("today_answer")).font(type_::LABEL).color(p.muted)),
        );
    }
    for r in failing {
        let (id, bot) = (r.id.clone(), r.bot.clone());
        b = b.child(
            panels::line(format!("failing-{}", r.id))
                .role("button")
                .label(if r.follows_work { t!("today_open_chat") } else { t!("today_open_routine") })
                .radius(12.0)
                .hover(p.layer2)
                .child(words(p, if r.follows_work { t!("work_failed").to_owned() } else { t!("today_failed_last", name = r.name) }, Some(bot_name(s, &r.bot)), true))
                .child(spacer())
                .on_press(move |s: &mut Host| s.open_routine(Some(&id), &bot)),
        );
    }
    b
}

/// The person's open promises to others: what, to whom and by when, each opening the chat it was kept from, with a
/// way to close it once kept.
fn promises(s: &Host, p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-promises", p);
    let t = rune::LocalTime::at(s.now_ms);
    let today = format!("{:04}-{:02}-{:02}", t.year, t.month, t.day);
    for promise in &d.promises {
        let late = promise.due.as_deref().is_some_and(|due| due < today.as_str());
        let when = match promise.due.as_deref() {
            Some(due) if due == today => t!("today_promise_due_today", to = promise.to),
            Some(due) => t!("today_promise_due", to = promise.to, day = due),
            None => t!("today_promise_to", to = promise.to),
        };
        let id = promise.id.clone();
        let done = session_view::dock::button(p, &format!("promise-done-{}", promise.id), t!("today_promise_done"), session_view::dock::Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| s.promise_done(&id));
        let line = match &promise.chat {
            Some(chat) => opens(format!("promise-{}", promise.id), chat.clone(), p),
            None => panels::line(format!("promise-{}", promise.id)),
        };
        b = b.child(line.child(words(p, promise.what.clone(), Some(when), late)).child(done));
    }
    b
}

/// What the person still has to see to, noticed in their chats: each says what it is and when it is due, in red once
/// that has passed, opens the chat it was noticed in, and closes once seen to or is put off to the next morning.
fn loose_ends(s: &Host, p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-loose-ends", p);
    for l in &d.loose_ends {
        let kind = match l.kind {
            protocol::LooseEndKind::Deadline => t!("today_loose_end_deadline"),
            protocol::LooseEndKind::Reply => t!("today_loose_end_reply"),
            protocol::LooseEndKind::Next | protocol::LooseEndKind::Unknown => t!("today_loose_end_next"),
            protocol::LooseEndKind::Idea => t!("today_loose_end_idea"),
        };
        let second = match l.due {
            Some(due) => {
                let t = rune::LocalTime::at(due);
                let when = if l.all_day {
                    format!("{:04}-{:02}-{:02}", t.year, t.month, t.day)
                } else {
                    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)
                };
                t!("today_loose_end_due", kind = kind, when = when)
            }
            None => kind.to_owned(),
        };
        let late = l.due.is_some_and(|due| due < s.now_ms && !(l.all_day && midnight(due) == midnight(s.now_ms)));
        let id = l.id.clone();
        let done = session_view::dock::button(p, &format!("loose-end-done-{}", l.id), t!("today_loose_end_done"), session_view::dock::Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| s.loose_end_done(&id));
        let id = l.id.clone();
        let later = session_view::dock::button(p, &format!("loose-end-later-{}", l.id), t!("today_put_off"), session_view::dock::Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| s.put_off_loose_end(&id));
        let line = match &l.chat {
            Some(chat) => opens(format!("loose-end-{}", l.id), chat.clone(), p),
            None => panels::line(format!("loose-end-{}", l.id)),
        };
        b = b.child(line.child(words(p, l.title.clone(), Some(second), late)).child(later).child(done));
    }
    b
}

/// How many of the matters the assistant follows show before "show all": it keeps up to twenty.
const FIRST_FOUND: usize = 6;

/// The open alerts the person's routines keep, the soonest due first: each names its routine and when it is due, in
/// red once that has passed, and opens the routine. The person closes one as seen to or as a kind they want none of,
/// or puts it off to the next morning.
fn alerts(s: &Host, p: &Pal, key: &'static str, list: &[&protocol::RoutineAlert]) -> El {
    let mut b = boxed(key, p);
    let routines = s.store.routines();
    for a in list {
        // Where it comes from says more than which routine found it.
        let from = a.source.clone().unwrap_or_else(|| a.routine_name.clone());
        let second = match a.due {
            Some(due) => {
                let t = rune::LocalTime::at(due);
                t!("today_alert_due", routine = from, when = format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute))
            }
            None => from,
        };
        let late = a.due.is_some_and(|due| due < s.now_ms);
        let mut line = panels::line(format!("alert-{}-{}", a.routine, a.key)).radius(12.0).hover(p.layer2);
        if let Some(r) = routines.iter().find(|r| r.id == a.routine) {
            let (id, bot) = (r.id.clone(), r.bot.clone());
            let wrote_in = a.chat.clone().filter(|_| r.follows_work);
            line = line.role("button").label(if r.follows_work { t!("today_open_chat") } else { t!("today_open_routine") }).on_press(move |s: &mut Host| match &wrote_in {
                Some(chat) => s.open_looked_in(chat),
                None => s.open_routine(Some(&id), &bot),
            });
        }
        let button = |key: &str, label: &str, unwanted: bool| {
            let (routine, matter) = (a.routine.clone(), a.key.clone());
            session_view::dock::button(p, &format!("{key}-{routine}-{matter}"), label, session_view::dock::Variant::Ghost, None, true)
                .on_press(move |s: &mut Host| s.close_alert(&routine, &matter, unwanted))
        };
        let (routine, matter) = (a.routine.clone(), a.key.clone());
        let later = session_view::dock::button(p, &format!("alert-later-{}-{}", a.routine, a.key), t!("today_put_off"), session_view::dock::Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| s.put_off_alert(&routine, &matter));
        let said = words(p, a.title.clone(), Some(second), late)
            .children(a.detail.clone().map(|d| text(d).key("alert-detail").font(type_::LABEL).color(p.muted).wrap()));
        b = b.child(line.child(said).child(button("alert-unwanted", t!("today_alert_unwanted"), true)).child(later).child(button("alert-done", t!("today_alert_done"), false)));
    }
    b
}

/// Words the person keeps sending a bot by hand: each opens its chat, and offers a routine that sends them instead.
fn routine_ideas(s: &Host, p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-ideas", p);
    for (i, idea) in d.routine_ideas.iter().enumerate() {
        let mut said = t!("today_routine_idea_days", bot = bot_name(s, &idea.bot), days = idea.days);
        if let Some(schedule) = &idea.schedule {
            said = t!("today_routine_idea_rhythm", said = said, schedule = crate::panels::schedule_words(schedule));
        }
        let (bot, text, schedule) = (idea.bot.clone(), idea.text.clone(), idea.schedule.clone());
        let make = session_view::dock::button(p, &format!("idea-make-{i}"), t!("today_routine_idea_make"), session_view::dock::Variant::Neutral, None, true)
            .on_press(move |s: &mut Host| s.routine_from_idea(&bot, &text, schedule.as_ref()));
        let gone = idea.text.clone();
        let later = session_view::dock::button(p, &format!("idea-later-{i}"), t!("today_routine_idea_later"), session_view::dock::Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| {
                if let Some(d) = s.today.as_mut() {
                    d.routine_ideas.retain(|x| x.text != gone);
                }
            });
        let (no_bot, no_text) = (idea.bot.clone(), idea.text.clone());
        let never = session_view::dock::button(p, &format!("idea-never-{i}"), t!("today_routine_idea_never"), session_view::dock::Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| {
                if let Some(d) = s.today.as_mut() {
                    d.routine_ideas.retain(|x| !(x.bot == no_bot && x.text == no_text));
                }
                let (api, bot, text) = (s.api.clone(), no_bot.clone(), no_text.clone());
                s.act(async move {
                    api.decline_routine_idea(&bot, &text).await?;
                    Ok(crate::panels::Loaded::Done)
                });
            });
        b = b.child(opens(format!("idea-{i}"), idea.chat.clone(), p).child(words(p, idea.text.clone(), Some(said), false)).child(never).child(later).child(make));
    }
    b
}

/// Who joined the server this week, for its managers to greet and set up.
fn arrivals(p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-arrivals", p);
    for a in &d.arrivals {
        let t = rune::LocalTime::at(a.at);
        let when = t!("today_arrival_when", day = format!("{:04}-{:02}-{:02}", t.year, t.month, t.day));
        let line = panels::line(format!("arrival-{}", a.id))
            .role("button")
            .label(t!("today_open_settings"))
            .radius(12.0)
            .hover(p.layer2)
            .child(words(p, a.name.clone(), Some(when), false))
            .on_press(|s: &mut Host| {
                s.open_settings();
                s.open_tab(crate::panels::Tab::People);
            });
        b = b.child(line);
    }
    b
}

fn bots(s: &Host, p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-bots", p);
    if d.bots.is_empty() {
        return b.child(empty(p, "bots-none", t!("today_bots_none")));
    }
    for day in &d.bots {
        let face = s.store.bots().iter().find(|x| x.id == day.bot).map(|bot| shell::avatar(bot, 28.0));
        let detail = (day.failed > 0).then(|| plural!("today_ended_error", day.failed));
        let bot = day.bot.clone();
        b = b.child(
            panels::line(format!("bot-day-{}", day.bot))
                .role("button")
                .label(t!("today_open_bot_chat"))
                .radius(12.0)
                .hover(p.layer2)
                .children(face)
                .child(words(p, bot_name(s, &day.bot), detail, false))
                .child(text(if day.cost_usd > 0.0 { plural!("today_jobs_cost", day.turns, cost = crate::usage::dollars(day.cost_usd)) } else { plural!("today_jobs", day.turns) }).font(type_::LABEL).color(p.muted))
                .on_press(move |s: &mut Host| s.open_bot_chat(&bot)),
        );
    }
    b
}

fn status_words(r: &RoutineRun) -> &'static str {
    match r.status {
        RunStatus::Running => t!("today_status_running"),
        RunStatus::Waiting => t!("routine_steps_status_waiting"),
        RunStatus::Done => t!("today_status_done"),
        RunStatus::Failed => t!("today_status_failed"),
        RunStatus::Stopped => t!("today_status_stopped"),
        RunStatus::Skipped => t!("today_status_skipped"),
        RunStatus::Unknown => t!("today_status_unknown"),
    }
}

fn runs(s: &Host, p: &Pal, d: &Today) -> El {
    let mut b = boxed("today-runs", p);
    let runs: Vec<_> = d.runs.iter().filter(|r| !s.follows_work(&r.routine)).collect();
    if runs.is_empty() {
        return b.child(empty(p, "runs-none", t!("today_runs_none")));
    }
    let routines = s.store.routines();
    for run in runs {
        let Some(r) = routines.iter().find(|r| r.id == run.routine) else { continue };
        let t = rune::LocalTime::at(run.started_at);
        let failed = run.status == RunStatus::Failed;
        let detail = format!("{:02}:{:02} · {} · {}", t.hour, t.minute, bot_name(s, &r.bot), status_words(run));
        b = b.child(
            opens(format!("today-run-{}", run.id), run.chat.clone().unwrap_or_else(|| r.chat.clone()), p)
                .child(words(p, r.name.clone(), Some(detail), failed))
                .child(el()),
        );
    }
    b
}
