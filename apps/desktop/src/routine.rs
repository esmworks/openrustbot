//! A routine's page: its name, what it does, when it runs, the steps after it, how it has been going and its latest
//! runs. The flow view lays them out as boxes on a canvas; the list view as a form. A new routine starts here too,
//! from the bot's panel. Only what the person changed is sent, so a schedule this app cannot write survives a save.

use protocol::{Routine, RoutineHealth, RoutineRun, RoutineStep, RunStatus, STEP_END, Schedule, StepKind, StepWhen};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Dialog, Select, SelectAppearance, SegmentedControl};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled, round, section_title};
use crate::panels::{self, Loaded, Screen};
use crate::text::{plural, t};
use crate::routine_canvas as canvas;
use crate::routine_flow as flow;
use crate::routine_settings::{self as settings, Draft, Sheet};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};

/// The most steps a routine has after its prompt, as the server keeps it.
pub const STEPS_MAX: usize = 10;
/// How wide the list view and the parts under the canvas are.
const COLUMN_W: f32 = 672.0;
/// How wide the flow view's page may grow.
const FLOW_W: f32 = 1200.0;

/// How the page shows the routine.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum View {
    #[default]
    Flow,
    List,
}

/// The box a window is open on.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Target {
    /// Its name and when it runs.
    #[default]
    Start,
    Prompt,
    Step(usize),
}

/// The menu open on the canvas.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FlowMenu {
    /// A step's "…".
    Step(usize),
    /// The + that puts a step at this place.
    Add(usize),
}

/// A step as its window writes it, until "Tamam" puts it in the list.
#[derive(Default)]
pub struct StepDraft {
    pub kind: StepKind,
    pub prompt: TextEdit,
    pub text: TextEdit,
    pub with_before: bool,
    pub bot: Option<String>,
    pub when_on: bool,
    pub when: TextEdit,
    pub absent: bool,
    pub when_end: bool,
    pub next: Option<String>,
    pub on_error: Option<String>,
    pub url: TextEdit,
    pub fields: TextEdit,
    pub minutes: TextEdit,
    pub question: TextEdit,
    pub days: TextEdit,
    pub on_reject: Option<String>,
    pub extra: crate::routine_steps::Extra,
    pub more: crate::routine_step_more::More,
}

/// The longest a wait waits, and an approval waits for its answer, as the server takes it.
const WAIT_DAYS_MAX: u32 = 30;

/// The window open over the page.
#[derive(Default)]
pub struct Editing {
    pub target: Target,
    pub draft: StepDraft,
    /// The menu open in it: "bot", "next" or "error".
    pub open: Option<&'static str>,
    /// Why "Tamam" did not take it.
    pub problem: Option<String>,
    /// A step just added: closing the window without "Tamam" takes it out again.
    pub fresh: bool,
}

/// The schedules the server runs, in the order the menu lists them.
fn kinds() -> [&'static str; 10] {
    [
        t!("routine_kind_daily"),
        t!("routine_kind_weekdays"),
        t!("routine_kind_weekly"),
        t!("routine_kind_monthly"),
        t!("routine_kind_hourly"),
        t!("routine_kind_interval"),
        t!("routine_kind_cron"),
        t!("routine_kind_once"),
        t!("routine_kind_manual"),
        t!("routine_kind_weeks"),
    ]
}

/// A date and time written `YYYY-MM-DD HH:MM` (or with a `T`), as the server keeps it: `YYYY-MM-DDTHH:MM`.
fn once_at(text: &str) -> Option<String> {
    let (date, time) = text.trim().split_once([' ', 'T'])?;
    let parts: Vec<&str> = date.split('-').collect();
    let [y, m, d] = parts.as_slice() else { return None };
    let ok_date = y.len() == 4
        && y.parse::<u16>().is_ok()
        && m.len() == 2
        && m.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
        && d.len() == 2
        && d.parse::<u8>().is_ok_and(|d| (1..=31).contains(&d));
    let (h, min) = time.trim().split_once(':')?;
    let ok_time = h.len() == 2 && min.len() == 2 && h.parse::<u8>().is_ok_and(|h| h < 24) && min.parse::<u8>().is_ok_and(|m| m < 60);
    (ok_date && ok_time).then(|| format!("{date}T{}", time.trim()))
}

/// Monday first, as a week is read here; the number is cron's (0 is Sunday), as the server keeps it.
fn week_days() -> [(&'static str, u8); 7] {
    [
        (t!("routine_day_mon"), 1),
        (t!("routine_day_tue"), 2),
        (t!("routine_day_wed"), 3),
        (t!("routine_day_thu"), 4),
        (t!("routine_day_fri"), 5),
        (t!("routine_day_sat"), 6),
        (t!("routine_day_sun"), 0),
    ]
}

/// The page as it is being written.
#[derive(Default)]
pub struct RoutinePage {
    pub bot: String,
    /// The routine as the server last gave it; none while it is new.
    pub saved: Option<Routine>,
    pub name: TextEdit,
    pub prompt: TextEdit,
    /// An index into `KINDS`; none for a schedule this app cannot write.
    pub kind: Option<usize>,
    pub time: TextEdit,
    pub minute: TextEdit,
    pub every: TextEdit,
    pub expr: TextEdit,
    pub month_day: TextEdit,
    /// A one-time run's date and time, `YYYY-MM-DD HH:MM`.
    pub once_at: TextEdit,
    pub days: Vec<u8>,
    /// Every how many weeks, and the week that counts from (`YYYY-MM-DD`).
    pub weeks: u8,
    pub weeks_from: TextEdit,
    /// What an approval's answer asks the bot step before it to change.
    pub change: TextEdit,
    /// An interval's days, and the hours it runs between (`HH:MM`, both empty for all day).
    pub window_days: Vec<u8>,
    pub window_from: TextEdit,
    pub window_to: TextEdit,
    pub kind_open: bool,
    pub runs: Option<Vec<RoutineRun>>,
    pub health: Option<RoutineHealth>,
    pub busy: bool,
    /// Where the back arrow goes.
    pub back: Screen,
    /// The steps after the prompt, as they are being written.
    pub steps: Vec<RoutineStep>,
    pub view: View,
    pub editing: Option<Editing>,
    pub menu: Option<FlowMenu>,
    /// Zoom steps from 100%, each 1.2 times.
    pub zoom: i32,
    /// Its settings besides what and when, as they are being written.
    pub set: Draft,
    pub sheet: Option<Sheet>,
    /// The routine's latest rehearsal or advice, and the one put away.
    pub trial: Option<protocol::RoutineTrial>,
    pub trial_hidden: Option<String>,
    /// More ways to rehearse, and the latest rehearsals to compare.
    pub trial_more: crate::routine_trial_options::Options,
    /// The saved version whose changes show under its line in the versions list.
    pub version_diff: Option<String>,
    /// Words a run started from the settings is given, as a call to its address would give them.
    pub run_given: TextEdit,
    /// Where the flow view's boxes sit once dragged, and its notes, as they are being changed.
    pub layout: std::collections::BTreeMap<String, protocol::FlowPoint>,
    pub notes: Vec<canvas::NoteDraft>,
    pub note_spare: TextEdit,
    pub dragging: canvas::Dragging,
    /// The flow view shows its overview, or takes the whole window.
    pub overview: bool,
    pub full: bool,
}

impl RoutinePage {
    fn blank(bot: &str, back: Screen) -> RoutinePage {
        RoutinePage {
            bot: bot.to_owned(),
            kind: Some(0),
            time: TextEdit::new("09:00"),
            minute: TextEdit::new("0"),
            every: TextEdit::new("60"),
            expr: TextEdit::new("0 9 * * 1-5"),
            month_day: TextEdit::new("1"),
            days: vec![1],
            weeks: crate::routine_weeks::blank().0,
            weeks_from: crate::routine_weeks::blank().1,
            window_days: (0..7).collect(),
            back,
            ..Default::default()
        }
    }

    fn of(r: &Routine, back: Screen) -> RoutinePage {
        let mut f = RoutinePage::blank(&r.bot, back);
        f.name = TextEdit::new(&r.name);
        f.prompt = TextEdit::new(&r.prompt);
        f.take_schedule(&r.schedule);
        f.steps = r.steps.clone();
        f.set = Draft::of(&r.settings);
        f.layout = r.layout.clone();
        f.notes = r.notes.iter().map(canvas::NoteDraft::of).collect();
        f.saved = Some(r.clone());
        f
    }

    /// Writes a schedule into the page's fields; one this app cannot write leaves the kind empty.
    pub(crate) fn take_schedule(&mut self, schedule: &Schedule) {
        let f = self;
        f.kind = match schedule {
            Schedule::Daily { time } => {
                f.time = TextEdit::new(time);
                Some(0)
            }
            Schedule::Weekdays { time } => {
                f.time = TextEdit::new(time);
                Some(1)
            }
            Schedule::Weekly { days, time } => {
                f.time = TextEdit::new(time);
                f.days = days.clone();
                Some(2)
            }
            Schedule::Monthly { day, time } => {
                f.time = TextEdit::new(time);
                f.month_day = TextEdit::new(&day.to_string());
                Some(3)
            }
            Schedule::Hourly { minute } => {
                f.minute = TextEdit::new(&minute.to_string());
                Some(4)
            }
            Schedule::Interval { minutes, days, from, to } => {
                f.every = TextEdit::new(&minutes.to_string());
                f.window_days = days.clone().unwrap_or_else(|| (0..7).collect());
                f.window_from = TextEdit::new(from.as_deref().unwrap_or(""));
                f.window_to = TextEdit::new(to.as_deref().unwrap_or(""));
                Some(5)
            }
            Schedule::Cron { expr } => {
                f.expr = TextEdit::new(expr);
                Some(6)
            }
            Schedule::Once { at } => {
                f.once_at = TextEdit::new(at.replace('T', " "));
                Some(7)
            }
            Schedule::Manual {} => Some(8),
            Schedule::Weeks { weeks, days, time, from } => {
                f.time = TextEdit::new(time);
                f.days = days.clone();
                f.weeks = *weeks;
                f.weeks_from = TextEdit::new(from);
                Some(9)
            }
            Schedule::Unknown => None,
        };
    }

    /// The schedule as written, or why it cannot be one. None keeps a schedule this app cannot write.
    pub(crate) fn schedule(&self) -> Result<Option<Schedule>, String> {
        let Some(kind) = self.kind else { return Ok(None) };
        let time_of = |e: &TextEdit| -> Result<String, String> {
            let t = e.text.trim();
            let ok = t.split_once(':').is_some_and(|(h, m)| {
                h.len() == 2
                    && m.len() == 2
                    && h.parse::<u8>().is_ok_and(|h| h < 24)
                    && m.parse::<u8>().is_ok_and(|m| m < 60)
            });
            if ok { Ok(t.to_owned()) } else { Err(t!("routine_time_format").into()) }
        };
        let time = || time_of(&self.time);
        let number = |e: &TextEdit, range: std::ops::RangeInclusive<u32>, why: &str| -> Result<u32, String> {
            e.text.trim().parse::<u32>().ok().filter(|n| range.contains(n)).ok_or_else(|| why.to_owned())
        };
        Ok(Some(match kind {
            0 => Schedule::Daily { time: time()? },
            1 => Schedule::Weekdays { time: time()? },
            2 => {
                if self.days.is_empty() {
                    return Err(t!("routine_pick_day").into());
                }
                let mut days = self.days.clone();
                days.sort_unstable();
                Schedule::Weekly { days, time: time()? }
            }
            3 => Schedule::Monthly {
                day: number(&self.month_day, 1..=31, t!("routine_month_day_range"))? as u8,
                time: time()?,
            },
            4 => Schedule::Hourly { minute: number(&self.minute, 0..=59, t!("routine_minute_range"))? as u8 },
            5 => {
                let minutes = number(&self.every, 5..=7 * 24 * 60, t!("routine_interval_range"))?;
                if self.window_days.is_empty() {
                    return Err(t!("routine_pick_day").into());
                }
                let mut days = self.window_days.clone();
                days.sort_unstable();
                days.dedup();
                let days = (days.len() < 7).then_some(days);
                let (from, to) = match (self.window_from.text.trim().is_empty(), self.window_to.text.trim().is_empty()) {
                    (true, true) => (None, None),
                    (false, false) => {
                        let (from, to) = (time_of(&self.window_from)?, time_of(&self.window_to)?);
                        // A start later than the end is a window over midnight.
                        if from == to {
                            return Err(t!("routine_window_order").into());
                        }
                        (Some(from), Some(to))
                    }
                    _ => return Err(t!("routine_window_order").into()),
                };
                Schedule::Interval { minutes, days, from, to }
            }
            7 => Schedule::Once { at: once_at(&self.once_at.text).ok_or_else(|| t!("routine_once_format").to_owned())? },
            8 => Schedule::Manual {},
            9 => crate::routine_weeks::written(self, time()?)?,
            6 => {
                let expr = self.expr.text.split_whitespace().collect::<Vec<_>>().join(" ");
                if expr.split(' ').count() != 5 {
                    return Err(t!("routine_cron_fields").into());
                }
                Schedule::Cron { expr }
            }
            _ => return Ok(None),
        }))
    }

    /// What a save would change: only the fields that differ from the saved routine.
    fn change(&self) -> Result<protocol::EditRoutine, String> {
        let saved = self.saved.as_ref();
        let (name, prompt) = (self.name.text.trim(), self.prompt.text.trim());
        let schedule = self.schedule()?;
        let set = self.set.settings()?;
        Ok(protocol::EditRoutine {
            name: Some(name.to_owned()).filter(|n| saved.is_none_or(|r| r.name != *n)),
            prompt: Some(prompt.to_owned()).filter(|n| saved.is_none_or(|r| r.prompt != *n)),
            schedule: schedule.filter(|x| saved.is_none_or(|r| r.schedule != *x)),
            steps: Some(self.steps.clone()).filter(|x| saved.map_or(!x.is_empty(), |r| r.steps != *x)),
            settings: Some(set).filter(|x| saved.map_or(*x != protocol::RoutineSettings::default(), |r| r.settings != *x)),
            layout: Some(canvas::kept_layout(&self.layout, &self.steps)).filter(|x| saved.map_or(!x.is_empty(), |r| r.layout != *x)),
            notes: Some(self.notes.iter().map(canvas::NoteDraft::written).collect::<Vec<_>>()).filter(|x| saved.map_or(!x.is_empty(), |r| r.notes != *x)),
            ..Default::default()
        })
    }

    pub(crate) fn dirty(&self) -> bool {
        match &self.saved {
            None => {
                !self.name.text.trim().is_empty()
                    || !self.prompt.text.trim().is_empty()
                    || !self.steps.is_empty()
                    || !self.notes.is_empty()
                    || self.set.settings().map_or(true, |x| x != protocol::RoutineSettings::default())
            }
            Some(_) => self
                .change()
                .map_or(true, |c| {
                    c.name.is_some() || c.prompt.is_some() || c.schedule.is_some() || c.steps.is_some() || c.settings.is_some() || c.layout.is_some() || c.notes.is_some()
                }),
        }
    }

    /// An id no step has: `s1`, `s2`…
    fn new_id(&self) -> String {
        (1..).map(|n| format!("s{n}")).find(|id| !self.steps.iter().any(|s| &s.id == id)).unwrap_or_default()
    }

    /// Drops the routes that no longer lead to a step after theirs, as a move or removal can leave them.
    fn mend_routes(&mut self) {
        let ids: Vec<String> = self.steps.iter().map(|s| s.id.clone()).collect();
        // A route may lead to any other step, an earlier one too (the server stops a run that goes back too often);
        // one to a step that is gone, or to itself, is taken out.
        let kept = |i: usize, target: &Option<String>| target.as_ref().is_some_and(|t| ids.iter().position(|x| x == t).is_some_and(|at| at != i));
        for (i, step) in self.steps.iter_mut().enumerate() {
            let next = step.next.clone();
            if next.as_deref() != Some(STEP_END) && !kept(i, &next) {
                step.next = None;
            }
            if !kept(i, &step.on_error.clone()) {
                step.on_error = None;
            }
            if !kept(i, &step.on_reject.clone()) {
                step.on_reject = None;
            }
            if let Some(w) = step.when.as_mut()
                && w.otherwise == protocol::Otherwise::Goto
                && !kept(i, &w.goto)
            {
                w.otherwise = protocol::Otherwise::Skip;
                w.goto = None;
            }
        }
    }

    fn draft_of(step: &RoutineStep) -> StepDraft {
        StepDraft {
            kind: step.kind,
            prompt: TextEdit::new(&step.prompt),
            text: TextEdit::new(&step.text),
            with_before: step.with_before,
            bot: step.bot.clone(),
            when_on: step.when.is_some(),
            when: TextEdit::new(step.when.as_ref().map_or("", |w| w.contains.as_str())),
            absent: step.when.as_ref().is_some_and(|w| w.absent),
            when_end: step.when.as_ref().is_some_and(|w| w.otherwise == protocol::Otherwise::End),
            next: step.next.clone(),
            on_error: step.on_error.clone(),
            url: TextEdit::new(&step.url),
            fields: TextEdit::new(&step.fields),
            minutes: TextEdit::new(&step.minutes.unwrap_or(60).to_string()),
            question: TextEdit::new(&step.question),
            days: TextEdit::new(&step.days.unwrap_or(7).to_string()),
            on_reject: step.on_reject.clone(),
            extra: crate::routine_steps::Extra::of(step),
            more: crate::routine_step_more::More::of(step),
        }
    }

    /// The step the window wrote, or why it cannot be one.
    fn step_of(id: &str, d: &StepDraft) -> Result<RoutineStep, String> {
        let mut step = RoutineStep { id: id.to_owned(), kind: d.kind, next: d.next.clone(), ..Default::default() };
        match d.kind {
            StepKind::Agent => {
                step.prompt = d.prompt.text.trim().to_owned();
                if step.prompt.is_empty() {
                    return Err(t!("routine_agent_needs_prompt").into());
                }
                step.bot = d.bot.clone();
                step.on_error = d.on_error.clone();
            }
            StepKind::Notify => {
                step.text = d.text.text.trim().to_owned();
                step.with_before = d.with_before;
                if step.text.is_empty() && !step.with_before {
                    return Err(t!("routine_notify_needs_text").into());
                }
            }
            StepKind::Fetch => {
                step.url = d.url.text.trim().to_owned();
                let host = step.url.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
                if !(step.url.starts_with("https://") || step.url.starts_with("http://")) || host.is_empty() || host.contains(['{', '}']) {
                    return Err(t!("routine_steps_fetch_needs_url").into());
                }
                step.on_error = d.on_error.clone();
            }
            StepKind::Extract => {
                step.fields = d.fields.text.trim().to_owned();
                let ok = step.fields.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).all(|l| l.split_once('=').is_some_and(|(n, p)| !n.trim().is_empty() && !p.trim().is_empty()));
                if step.fields.is_empty() || !ok {
                    return Err(t!("routine_steps_extract_needs_fields").into());
                }
                step.on_error = d.on_error.clone();
            }
            StepKind::Wait if d.more.on.is_some() => d.more.write_wait(&mut step)?,
            StepKind::Wait => {
                let minutes = d.minutes.text.trim().parse::<u32>().ok().filter(|m| (1..=WAIT_DAYS_MAX * 24 * 60).contains(m));
                step.minutes = Some(minutes.ok_or_else(|| t!("routine_steps_wait_range", max = WAIT_DAYS_MAX))?);
            }
            StepKind::Approval => {
                step.question = d.question.text.trim().to_owned();
                if step.question.is_empty() {
                    return Err(t!("routine_steps_approval_needs_question").into());
                }
                let days = d.days.text.trim().parse::<u32>().ok().filter(|n| (1..=WAIT_DAYS_MAX).contains(n));
                step.days = Some(days.ok_or_else(|| t!("routine_steps_days_range", max = WAIT_DAYS_MAX))?);
                step.on_reject = d.on_reject.clone();
            }
            StepKind::Command => step.on_error = d.on_error.clone(),
            StepKind::Unknown => return Err(t!("routine_steps_unknown").into()),
        }
        d.extra.write(&mut step)?;
        if d.when_on {
            let (contains, ask) = (d.when.text.trim().to_owned(), d.extra.ask());
            if contains.is_empty() && ask.is_empty() && d.more.when_filter().is_empty() {
                return Err(t!("routine_when_needs_word").into());
            }
            let otherwise = if d.when_end { protocol::Otherwise::End } else { protocol::Otherwise::Skip };
            let mut when = StepWhen { contains, ask, absent: d.absent, otherwise, ..Default::default() };
            d.more.write_when(&mut when);
            step.when = Some(when);
        }
        Ok(step)
    }
}

/// A time to come, as a person reads it: "bugün 09:30", "yarın 09:30", "7 Aralık 09:30".
pub(crate) fn when_words(ms: i64) -> String {
    let months: [&str; 12] = [
        t!("routine_month_1"),
        t!("routine_month_2"),
        t!("routine_month_3"),
        t!("routine_month_4"),
        t!("routine_month_5"),
        t!("routine_month_6"),
        t!("routine_month_7"),
        t!("routine_month_8"),
        t!("routine_month_9"),
        t!("routine_month_10"),
        t!("routine_month_11"),
        t!("routine_month_12"),
    ];
    let t = rune::LocalTime::at(ms);
    let now = rune::LocalTime::at(crate::now_ms());
    let tomorrow = rune::LocalTime::at(crate::now_ms() + 86_400_000);
    let day = |x: &rune::LocalTime| (x.year, x.month, x.day);
    let clock = format!("{:02}:{:02}", t.hour, t.minute);
    if day(&t) == day(&now) {
        t!("routine_today_at", clock = clock)
    } else if day(&t) == day(&tomorrow) {
        t!("routine_tomorrow_at", clock = clock)
    } else {
        t!("routine_date_at", day = t.day, month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default(), clock = clock)
    }
}

impl Host {
    /// Opens the page of a routine the person made, or a new routine's for `bot`.
    pub(crate) fn open_routine_page(&mut self, routine: Option<&str>, bot: &str) {
        self.mark_seen();
        if let Some(id) = routine {
            self.settings.routines_looked.insert(id.to_owned());
        }
        self.said = None;
        self.chats_menu = false;
        self.model_menu = None;
        let back = self.screen.clone();
        let back = if matches!(back, Screen::Routine) { Screen::Chat } else { back };
        let found = routine.and_then(|id| self.store.routines().iter().find(|r| r.id == id));
        self.routine_page = match found {
            Some(r) => RoutinePage::of(r, back),
            None => RoutinePage::blank(bot, back),
        };
        self.screen = Screen::Routine;
        if let Some(id) = routine {
            self.ask_runs(id);
        }
        self.load_routine_tables();
        self.load_routine_whatsapp();
        self.load_routine_watch_tools();
    }

    /// Reads the routine's latest runs and health again.
    pub(crate) fn ask_runs(&self, id: &str) {
        let (api, id) = (self.api.clone(), id.to_owned());
        // The three are asked at once: over a tunnel each answer is a round trip of its own.
        self.job(async move {
            let (runs, health, trials) = tokio::join!(api.routine_runs(&id), api.routine_health(&id), api.routine_trials(&id));
            Ok(Loaded::Runs(id.clone(), runs?.runs, health?, trials?.trials))
        });
    }

    /// A routine changed on the server, as each step of its run moves: the page open on it reads its runs again.
    pub(crate) fn routine_moved(&self, id: &str) {
        if self.screen == Screen::Routine && self.routine_page.saved.as_ref().is_some_and(|r| r.id == id) {
            self.ask_runs(id);
        }
    }

    pub(crate) fn runs_loaded(&mut self, routine: String, runs: Vec<RoutineRun>, health: RoutineHealth, trials: Vec<protocol::RoutineTrial>) {
        let now = self.now_ms;
        let f = &mut self.routine_page;
        if f.saved.as_ref().is_some_and(|r| r.id == routine) {
            f.runs = Some(runs);
            f.health = Some(health);
            // The latest trial shows while it runs, while it is the one shown, or for an hour after it started.
            let shown = f.trial.as_ref().map(|t| t.id.clone());
            f.trial_more.recent = trials.clone();
            f.trial = trials.into_iter().next().filter(|t| {
                t.status == protocol::TrialStatus::Running || shown.as_deref() == Some(&t.id) || now - t.started_at < 3_600_000
            });
        }
    }

    /// Starts a run now; its steps show on the page as the server tells they move.
    pub(crate) fn run_routine_now(&mut self, id: String) {
        self.routine(id, "run");
    }

    /// Takes the failed run up again at the step that failed; its steps move on the page as the server tells.
    fn retry_run(&mut self, run: String) {
        let Some(id) = self.routine_page.saved.as_ref().map(|r| r.id.clone()) else { return };
        let api = self.api.clone();
        self.act(async move {
            api.retry_routine_run(&id, &run).await?;
            Ok(Loaded::Told(t!("routine_run_retried").into(), None))
        });
    }

    /// Answers the run that waits; its steps move on the page as the server tells.
    fn answer_waiting(&mut self, yes: bool) {
        let Some(id) = self.routine_page.saved.as_ref().map(|r| r.id.clone()) else { return };
        let api = self.api.clone();
        self.act(async move {
            api.answer_routine(&id, yes).await?;
            Ok(Loaded::Told(if yes { t!("routine_steps_answered_yes") } else { t!("routine_steps_answered_no") }.into(), None))
        });
    }

    /// Opens a box's window.
    pub(crate) fn open_box(&mut self, target: Target) {
        let f = &mut self.routine_page;
        f.menu = None;
        let draft = match target {
            Target::Step(i) => match f.steps.get(i) {
                Some(step) => RoutinePage::draft_of(step),
                None => return,
            },
            _ => StepDraft::default(),
        };
        f.editing = Some(Editing { target, draft, ..Default::default() });
    }

    /// Puts a new step of `kind` at `at` and opens its window.
    pub(crate) fn add_step(&mut self, at: usize, kind: StepKind) {
        let f = &mut self.routine_page;
        f.menu = None;
        if f.steps.len() >= STEPS_MAX || at > f.steps.len() {
            return;
        }
        let step = RoutineStep { id: f.new_id(), kind, with_before: kind == StepKind::Notify, ..Default::default() };
        f.steps.insert(at, step);
        f.mend_routes();
        self.open_box(Target::Step(at));
        if let Some(e) = &mut self.routine_page.editing {
            e.fresh = true;
        }
    }

    pub(crate) fn move_step(&mut self, from: usize, to: usize) {
        let f = &mut self.routine_page;
        f.menu = None;
        if from < f.steps.len() && to < f.steps.len() && from != to {
            let step = f.steps.remove(from);
            f.steps.insert(to, step);
            f.mend_routes();
        }
    }

    pub(crate) fn remove_step(&mut self, at: usize) {
        let f = &mut self.routine_page;
        f.menu = None;
        if at < f.steps.len() {
            f.steps.remove(at);
            f.mend_routes();
        }
    }

    /// "Tamam" in a box's window: a step takes what was written; the start and prompt are written in place.
    fn take_edit(&mut self) {
        let f = &mut self.routine_page;
        let schedule = f.schedule();
        let Some(e) = &mut f.editing else { return };
        if let Target::Step(i) = e.target {
            let Some(id) = f.steps.get(i).map(|s| s.id.clone()) else { return };
            match RoutinePage::step_of(&id, &e.draft) {
                Ok(step) => {
                    if let Some(slot) = f.steps.get_mut(i) {
                        *slot = step;
                    }
                }
                Err(why) => {
                    e.problem = Some(why);
                    return;
                }
            }
        } else if e.target == Target::Start
            && let Err(why) = schedule
        {
            e.problem = Some(why);
            return;
        }
        f.editing = None;
    }

    /// Closing a box's window without "Tamam": a step just added goes again.
    pub(crate) fn drop_edit(&mut self) {
        let f = &mut self.routine_page;
        if let Some(Editing { target: Target::Step(i), fresh: true, .. }) = f.editing {
            if i < f.steps.len() {
                f.steps.remove(i);
                f.mend_routes();
            }
        }
        f.editing = None;
    }

    /// The zoom at which every box fits the window.
    pub(crate) fn fit_flow(&mut self) {
        let (w, h) = self.flow_room.get();
        // The canvas's room: the page's width less its padding, the window's height less the header and the line
        // over the canvas.
        let room = (w.min(FLOW_W) - 48.0 - 2.0, h - shell::TOP_ROW - 120.0);
        self.routine_page.zoom = flow::fit(self.routine_page.steps.len() + 2, room.0, room.1);
    }

    /// Back where the page was opened from; unsaved words are asked about first.
    pub(crate) fn leave_routine(&mut self) {
        if self.routine_page.dirty() || self.routine_page.set.recipients.changed() {
            self.asking = Some(Ask::Yes {
                title: t!("routine_unsaved_title").into(),
                words: t!("routine_unsaved_words").into(),
                yes: t!("routine_leave"),
                then: YesFor::LeaveRoutine,
            });
            return;
        }
        self.left_routine();
    }

    pub(crate) fn left_routine(&mut self) {
        self.said = None;
        self.screen = std::mem::take(&mut self.routine_page.back);
        if let Screen::Bot(id) = self.screen.clone() {
            self.open_bot(&id);
        }
    }

    fn save_routine(&mut self) {
        let f = &self.routine_page;
        if f.name.text.trim().is_empty() || f.prompt.text.trim().is_empty() {
            self.said = Some(t!("routine_need_name_prompt").into());
            return;
        }
        let change = match f.change() {
            Ok(c) => c,
            Err(why) => {
                self.said = Some(why);
                return;
            }
        };
        let api = self.api.clone();
        self.routine_page.busy = true;
        match self.routine_page.saved.clone() {
            Some(r) => self.job(async move { Ok(Loaded::RoutineSaved(api.edit_routine(&r.id, &change).await?)) }),
            None => {
                let new = protocol::NewRoutine {
                    name: change.name.unwrap_or_default(),
                    prompt: change.prompt.unwrap_or_default(),
                    schedule: change.schedule.unwrap_or(Schedule::Daily { time: "09:00".into() }),
                    timezone: panels::local_zone(),
                    enabled: None,
                    steps: change.steps,
                    settings: change.settings,
                    layout: change.layout,
                    notes: change.notes,
                };
                let bot = self.routine_page.bot.clone();
                self.job(async move { Ok(Loaded::RoutineSaved(api.new_routine(&bot, &new).await?)) });
            }
        }
    }

    pub(crate) fn routine_saved(&mut self, r: Routine) {
        self.store.apply(protocol::ServerMsg::Routine { rev: 0, routine: Box::new(r.clone()) });
        let old = std::mem::take(&mut self.routine_page);
        let fresh = old.saved.is_none();
        self.routine_page = RoutinePage::of(&r, old.back);
        self.routine_page.runs = old.runs.or(Some(Vec::new()));
        self.routine_page.health = old.health;
        self.routine_page.trial = old.trial;
        self.routine_page.trial_hidden = old.trial_hidden;
        self.routine_page.trial_more = old.trial_more;
        self.routine_page.view = old.view;
        self.routine_page.zoom = old.zoom;
        self.routine_page.overview = old.overview;
        self.routine_page.full = old.full;
        if let Some(Sheet::Versions(_)) = old.sheet {
            // What was saved is a new version: read them again.
            self.open_sheet(Sheet::Versions(None));
        }
        if fresh {
            self.ask_runs(&r.id);
        }
        self.load_routine_tables();
        self.load_routine_whatsapp();
        self.load_routine_watch_tools();
        self.said = Some(t!("routine_saved").into());
    }

    fn delete_routine(&mut self) {
        let Some(r) = &self.routine_page.saved else { return };
        self.asking = Some(Ask::Yes {
            title: t!("routine_delete_title").into(),
            words: t!("routine_delete_words", name = r.name),
            yes: t!("routine_delete"),
            then: YesFor::DeleteRoutine(r.id.clone()),
        });
    }

    pub(crate) fn routine_gone(&mut self, id: String) {
        self.store.apply(protocol::ServerMsg::RoutineDeleted { rev: 0, id });
        self.routine_page.saved = None;
        self.routine_page.name = TextEdit::new("");
        self.routine_page.prompt = TextEdit::new("");
        self.left_routine();
        self.say(t!("routine_deleted"), None);
    }
}

/// `leading` is the room the window's own buttons take where a line starts, when the page covers the whole window.
pub fn view(s: &Host, p: &Pal, width: f32, leading: f32) -> El {
    let f = &s.routine_page;
    let gone = f.saved.as_ref().is_some_and(|r| !s.store.routines().iter().any(|x| x.id == r.id));
    let name = f.name.text.trim();
    let heading = if name.is_empty() {
        match &f.saved {
            Some(_) => t!("routine_edit_title").to_owned(),
            None => t!("routine_new_title").to_owned(),
        }
    } else {
        name.to_owned()
    };
    let views = SegmentedControl::new(&[t!("routine_view_list"), t!("routine_view_flow")], Some(if f.view == View::List { 0 } else { 1 }))
        .label(t!("routine_view_label"))
        .icons(&[Some(&shell::LIST), Some(&shell::WORKFLOW)])
        .fit()
        .on_pick(|s: &mut Host, i, _: &mut Tx| {
            s.routine_page.view = if i == 0 { View::List } else { View::Flow };
            s.routine_page.menu = None;
        })
        .build(&ui::tabs_kit(p));
    let header = row()
        .key("routine-page-header")
        .w_full()
        .h(shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .children((leading > 0.0).then(|| el().w(leading)))
        .child(round(p, "routine-back", &shell::CHEVRON_LEFT, t!("routine_back")).on_press(|s: &mut Host| s.leave_routine()))
        .child(
            row()
                .key("routine-title")
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .center_y()
                .child(text(heading).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
                .child(
                    el().key("routine-rename")
                        .role("button")
                        .label(t!("routine_rename"))
                        .w(28.0)
                        .h(28.0)
                        .radius(14.0)
                        .center()
                        .hover(shell::soft(p))
                        .child(icon(&shell::PENCIL, 14.0).color(p.muted))
                        .on_press(|s: &mut Host| s.open_box(Target::Start)),
                ),
        )
        .child(spacer())
        // On the whole window there is no room above the canvas: what was said last shows here, on one line.
        .children(s.said.as_deref().filter(|_| f.full && f.view == View::Flow).map(|w| {
            el().key("said")
                .shrink()
                .min_w(0.0)
                .max_w(520.0)
                .px(12.0)
                .py(6.0)
                .radius(10.0)
                .fill(shell::soft(p))
                .child(text(w.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text).truncate())
        }))
        .child(views)
        .children(f.saved.is_some().then(|| {
            row()
                .key("routine-delete")
                .role("button")
                .label(t!("routine_delete"))
                .h(36.0)
                .px(12.0)
                .radius(18.0)
                .center_y()
                .hover(shell::soft(p))
                .child(text(t!("routine_delete")).font(TextStyle::new(14.0, 500.0)).color(p.danger))
                .on_press(|s: &mut Host| s.delete_routine())
        }))
        .child(
            button(p, "routine-save", t!("routine_save"), Variant::Submit, None, !f.busy && !gone)
                .on_press(|s: &mut Host| s.save_routine()),
        );
    if gone {
        return frame(s, p, header, COLUMN_W, vec![panels::faint(p, t!("routine_gone"))]);
    }
    // On the whole window only the canvas shows, as wide as the window.
    if f.full && f.view == View::Flow {
        let room = (width - 48.0 - 2.0).max(flow::BOX_W + 48.0);
        dialog(s, p);
        settings::sheet(s, p, |popups| when(s, p, popups));
        // What was said last is in the header, so the canvas keeps the window's height and its toolbar stays on screen.
        return framed(s, p, header, width, vec![flow::view(s, p, room)], false);
    }
    let bot = s.store.bots().iter().find(|b| b.id == f.bot).map(|b| b.name.clone()).unwrap_or_default();
    let about = panels::faint(p, t!("routine_about", bot = bot, zone = zone(f)));
    let mut sections = Vec::new();
    match f.view {
        View::Flow => {
            // The canvas takes the page's width, less its padding and border.
            let room = (width.min(FLOW_W) - 48.0 - 2.0).max(flow::BOX_W + 48.0);
            sections.push(about);
            sections.push(flow::view(s, p, room));
            sections.push(panels::faint(
                p,
                t!("routine_flow_hint"),
            ));
        }
        View::List => {
            sections.push(about);
            sections.push(labelled(p, "routine-name", t!("routine_name"), None).child(input(p, "routine-name", t!("routine_name"), t!("routine_name_example"), &f.name, false, |s| &mut s.routine_page.name)));
            let mut head = row().key("routine-prompt-head").w_full().center_y().child(text(t!("routine_what")).font(TextStyle::new(13.0, 500.0)).color(p.text));
            if f.saved.is_some() {
                head = head
                    .child(spacer())
                    .child(
                        el().key("routine-rehearse")
                            .role("button")
                            .label(t!("routine_trial_rehearse"))
                            .child(text(t!("routine_trial_rehearse")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
                            .on_press(|s: &mut Host| s.rehearse()),
                    )
                    .child(el().w(12.0))
                    .child(
                        el().key("routine-versions")
                            .role("button")
                            .label(t!("routine_settings_versions"))
                            .child(text(t!("routine_settings_versions")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
                            .on_press(|s: &mut Host| s.open_sheet(Sheet::Versions(None))),
                    )
                    .child(el().w(12.0))
                    .child(
                        el().key("routine-copy")
                            .role("button")
                            .label(t!("routine_copy"))
                            .child(text(t!("routine_copy")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
                            .on_press(|s: &mut Host| s.copy_routine()),
                    );
            }
            sections.push(col().key("routine-prompt").w_full().gap(6.0).child(head).child(input(
                p,
                "routine-prompt",
                t!("routine_what"),
                t!("routine_what_example"),
                &f.prompt,
                true,
                |s| &mut s.routine_page.prompt,
            )));
            sections.push(section_title(p, "t-steps", t!("routine_steps")));
            sections.push(step_list(s, p));
            let mut popups = Vec::new();
            sections.push(when(s, p, &mut popups));
            sections.push(settings::fields(s, p, f.kind == Some(5), &mut popups));
            sections.extend(settings::outside(s, p, &mut popups));
            ui::mount(p, |_, layer| layer.extend(popups));
        }
    }
    // Right under what the page is about, where it is seen before the steps.
    if let Some(templates) = crate::routine_templates::picker(s, p) {
        sections.insert(1.min(sections.len()), templates);
    }
    if let Some(card) = crate::routine_trial::card(s, p) {
        sections.insert(1.min(sections.len()), card);
    }
    if let Some(card) = waiting(s, p) {
        sections.insert(1.min(sections.len()), card);
    }
    sections.extend(crate::routine_trial_options::panel(s, p));
    if f.saved.is_some() {
        sections.push(section_title(p, "t-health", t!("routine_health")));
        sections.push(health(s, p));
        sections.push(section_title(p, "t-runs", t!("routine_runs")));
        sections.push(runs(s, p));
    }
    dialog(s, p);
    settings::sheet(s, p, |popups| when(s, p, popups));
    frame(s, p, header, if f.view == View::Flow { FLOW_W } else { COLUMN_W }, sections)
}

/// The page under its header, `max` points wide at most, scrolling.
fn frame(s: &Host, p: &Pal, header: El, max: f32, sections: Vec<El>) -> El {
    framed(s, p, header, max, sections, true)
}

/// The page, with what was said last above its sections when `said`.
fn framed(s: &Host, p: &Pal, header: El, max: f32, sections: Vec<El>, said: bool) -> El {
    let mut body = col().key("routine-page-body").w_full().max_w(max).px(24.0).py(24.0).gap(20.0);
    if let Some(words) = s.said.as_ref().filter(|_| said) {
        body = body.child(crate::botpage::note(p, "said", words));
    }
    col().key("stage").grow(1.0).min_w(0.0).h_full().fill(p.bg_base).child(header).child(
        col().key("routine-page-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(col().key("routine-page-center").w_full().items_center().child(body.children(sections))),
    )
}

/// The list view's steps: each a line that opens its window, and a button that adds one.
fn step_list(s: &Host, p: &Pal) -> El {
    let f = &s.routine_page;
    let mut card = col().key("routine-steps").w_full().gap(8.0);
    if f.steps.is_empty() {
        card = card.child(panels::faint(p, t!("routine_steps_empty")));
    }
    for (i, step) in f.steps.iter().enumerate() {
        let (mark, tint, ink) = flow::mark(p, Some(step.kind), false);
        let summary = flow::step_summary(step);
        let tags = flow::step_tags(&f.steps, i).join(" · ");
        card = card.child(
            row()
                .key(format!("step-line-{}", step.id))
                .role("button")
                .label(t!("routine_step_open", n = i + 1))
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .radius(14.0)
                .border(1.0, p.border)
                .fill(p.layer1)
                .hover(p.layer2)
                .child(el().key("mark").w(28.0).h(28.0).radius(8.0).fill(tint).center().child(icon(mark, 16.0).color(ink)))
                .child(
                    col()
                        .key("words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(format!("{}. {}", i + 1, flow::step_title(s, step))).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                        .child(text(if summary.trim().is_empty() { t!("routine_step_blank").to_owned() } else { summary }).font(TextStyle::new(13.0, 400.0)).color(p.muted).truncate())
                        .children((!tags.is_empty()).then(|| text(tags).font(type_::LABEL).color(p.muted).truncate())),
                )
                .on_press(move |s: &mut Host| s.open_box(Target::Step(i))),
        );
    }
    let full = f.steps.len() >= STEPS_MAX;
    let at = f.steps.len();
    card.child(
        row()
            .key("step-add-row")
            .w_full()
            .gap(8.0)
            .child(button(p, "step-add-agent", t!("routine_add_agent"), Variant::Neutral, None, !full).on_press(move |s: &mut Host| s.add_step(at, StepKind::Agent)))
            .child(button(p, "step-add-notify", t!("routine_add_notify"), Variant::Neutral, None, !full).on_press(move |s: &mut Host| s.add_step(at, StepKind::Notify)))
            .child(button(p, "step-add-fetch", t!("routine_steps_fetch"), Variant::Neutral, None, !full).on_press(move |s: &mut Host| s.add_step(at, StepKind::Fetch))),
    )
    .child(
        row()
            .key("step-add-row-2")
            .w_full()
            .gap(8.0)
            .child(button(p, "step-add-extract", t!("routine_steps_extract"), Variant::Neutral, None, !full).on_press(move |s: &mut Host| s.add_step(at, StepKind::Extract)))
            .child(button(p, "step-add-wait", t!("routine_steps_wait"), Variant::Neutral, None, !full).on_press(move |s: &mut Host| s.add_step(at, StepKind::Wait)))
            .child(button(p, "step-add-approval", t!("routine_steps_approval"), Variant::Neutral, None, !full).on_press(move |s: &mut Host| s.add_step(at, StepKind::Approval))),
    )
    .child(crate::routine_steps::add_row(p, at, full))
}

/// The run that waits, with the answers it takes: an approval is approved or turned down, a wait goes on now or
/// stops.
fn waiting(s: &Host, p: &Pal) -> Option<El> {
    let f = &s.routine_page;
    let run = f.runs.as_ref()?.first().filter(|r| r.status == RunStatus::Waiting)?;
    let at = run.steps.iter().rev().find(|x| x.status == protocol::StepStatus::Waiting);
    let step = at.and_then(|x| x.step.as_deref()).and_then(|id| f.saved.as_ref()?.steps.iter().find(|st| st.id == id));
    let approval = step.is_some_and(|st| st.kind == StepKind::Approval) || at.is_some_and(|x| x.reason.is_some());
    let until = run.resume_at.map(when_words).unwrap_or_default();
    let (title, words, yes, no) = if approval {
        (
            t!("routine_steps_waiting_approval").to_owned(),
            at.and_then(|x| x.reason.clone()).unwrap_or_default(),
            t!("routine_steps_approve"),
            t!("routine_steps_reject"),
        )
    } else {
        (t!("routine_steps_waiting_time", until = until.clone()), String::new(), t!("routine_steps_go_on_now"), t!("routine_steps_stop"))
    };
    let mut card = col()
        .key("routine-waiting")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .radius(16.0)
        .border(1.0, p.accent.alpha(0.5))
        .fill(p.accent.alpha(0.08))
        .child(
            row()
                .key("waiting-head")
                .gap(8.0)
                .center_y()
                .child(icon(if approval { &shell::SHIELD_CHECK } else { &shell::CLOCK }, 16.0).color(p.accent))
                .child(text(title).font(TextStyle::new(14.0, 600.0)).color(p.text)),
        );
    if !words.trim().is_empty() {
        card = card.child(text(words).font(TextStyle::new(14.0, 400.0)).color(p.text).wrap());
    }
    if approval && !until.is_empty() {
        card = card.child(text(t!("routine_steps_answer_by", until = until)).font(type_::LABEL).color(p.muted).wrap());
    }
    // An approval after a bot step can send it back with what to change.
    let after_bot = step.is_some_and(|st| st.kind == StepKind::Approval) && approval;
    if after_bot {
        card = card.child(crate::routine_findings::change_field(p, &f.change)).child(crate::routine_findings::change_button(p, !f.change.text.trim().is_empty()));
    }
    Some(card.child(
        row()
            .key("waiting-buttons")
            .gap(8.0)
            .child(button(p, "waiting-yes", yes, Variant::Submit, None, true).on_press(|s: &mut Host| s.answer_waiting(true)))
            .child(button(p, "waiting-no", no, Variant::Neutral, None, true).on_press(|s: &mut Host| s.answer_waiting(false)))
            .child(spacer()),
    ))
}

/// How the last 30 days went, as the server counts them.
fn health(s: &Host, p: &Pal) -> El {
    let card = col().key("routine-health").w_full().px(16.0).py(12.0).gap(6.0).radius(16.0).fill(shell::soft(p));
    let Some(h) = &s.routine_page.health else { return card.child(panels::faint(p, t!("routine_reading"))) };
    let measured = h.ok + h.quiet + h.failed;
    let (status, color) = if measured < 3 {
        (t!("routine_health_few"), p.muted)
    } else if h.failed >= 3 && h.failed * 2 >= measured {
        (t!("routine_health_bad"), p.danger)
    } else {
        (t!("routine_health_good"), p.success)
    };
    let line = |key: &str, words: String| text(words).key(key.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap();
    let mut card = card.child(
        row()
            .key("health-head")
            .gap(8.0)
            .center_y()
            .child(text(t!("routine_last_30")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
            .child(spacer())
            .child(el().key("health-dot").w(8.0).h(8.0).radius(4.0).fill(color))
            .child(text(status).font(TextStyle::new(13.0, 500.0)).color(color)),
    );
    card = card.child(line("health-runs", t!("routine_health_runs", total = h.total, ok = h.ok, quiet = h.quiet, failed = h.failed)));
    let open = h.total.saturating_sub(measured);
    if open > 0 {
        card = card.child(line("health-open", plural!("routine_health_open", open)));
    }
    if h.skipped > 0 {
        card = card.child(line("health-skipped", plural!("routine_health_skipped", h.skipped)));
    }
    if let Some(ms) = h.avg_ms {
        card = card.child(line("health-avg", t!("routine_health_avg", time = duration_words(ms))));
    }
    if h.cost_usd > 0.0 || h.cost_unknown {
        let cost = cost_words(h.cost_usd);
        card = card.child(line("health-cost", if h.cost_unknown { t!("routine_health_cost_more", cost = cost) } else { t!("routine_health_cost", cost = cost) }));
    }
    for line in crate::routine_triggers::problems(p, h) {
        card = card.child(line);
    }
    for line in crate::routine_findings::lines(s, p, h) {
        card = card.child(line);
    }
    card = card.child(match h.since {
        Some(at) => line("health-since", t!("routine_health_since", time = shell::short_time(at, s.now_ms))),
        None => line("health-since", t!("routine_health_none").to_owned()),
    });
    // Advice is made from runs that ended, so there must be some.
    if h.ok + h.quiet + h.failed > 0 {
        card = card.child(
            row().key("health-buttons").pt(4.0).child(
                button(p, "health-advise", t!("routine_trial_advise"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.ask_advice()),
            ),
        );
    }
    card
}

/// Dollars as the person reads them: cents, or less than a cent.
fn cost_words(usd: f64) -> String {
    if usd > 0.0 && usd < 0.01 { "<$0.01".to_owned() } else { format!("${usd:.2}") }
}

fn duration_words(ms: i64) -> String {
    let secs = (ms + 500) / 1000;
    match secs {
        0..60 => t!("routine_secs", secs = secs),
        60..3600 => t!("routine_min_sec", min = secs / 60, sec = secs % 60),
        _ => t!("routine_hour_min", hour = secs / 3600, min = secs % 3600 / 60),
    }
}

/// A box's window: the start's name and schedule, the prompt, or a step's fields.
fn dialog(s: &Host, p: &Pal) {
    let f = &s.routine_page;
    let Some(e) = &f.editing else { return };
    let mut popups = Vec::new();
    let (title, body) = match e.target {
        Target::Start => (
            t!("routine_start").to_owned(),
            col()
                .key("start-fields")
                .w_full()
                .gap(12.0)
                .child(labelled(p, "routine-name", t!("routine_name"), None).child(input(p, "routine-name", t!("routine_name"), t!("routine_name_example"), &f.name, false, |s| &mut s.routine_page.name)))
                .child(when(s, p, &mut popups)),
        ),
        Target::Prompt => (
            t!("routine_what").to_owned(),
            col().key("prompt-fields").w_full().gap(12.0).child(
                labelled(p, "routine-prompt", t!("routine_what"), Some(t!("routine_what_hint")))
                    .child(input(p, "routine-prompt", t!("routine_what"), t!("routine_what_example"), &f.prompt, true, |s| &mut s.routine_page.prompt)),
            ),
        ),
        Target::Step(i) => {
            let Some(step) = f.steps.get(i) else { return };
            (t!("routine_step_titled", n = i + 1, title = flow::step_title(s, step)), step_fields(s, p, i, &e.draft, &mut popups))
        }
    };
    let mut body = col().key("box-window").w_full().px(20.0).pb(20.0).gap(16.0).child(body);
    if let Some(why) = &e.problem {
        body = body.child(text(why.clone()).font(TextStyle::new(13.0, 400.0)).color(p.danger).wrap());
    }
    body = body.child(
        row()
            .key("box-window-buttons")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "box-cancel", t!("routine_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.drop_edit()))
            .child(button(p, "box-ok", t!("routine_ok"), Variant::Submit, None, true).on_press(|s: &mut Host| s.take_edit())),
    );
    let window = Dialog::new("box-dialog", title).open(true).fit().width(560.0).on_close(|s: &mut Host| s.drop_edit()).child(body);
    ui::mount(p, |k, layer| window.build(k, layer));
    // After the window, so its menus open over it.
    ui::mount(p, |_, layer| layer.extend(popups));
}

fn draft(s: &mut Host) -> &mut StepDraft {
    &mut s.routine_page.editing.get_or_insert_with(Default::default).draft
}

/// A box with a check, for a yes or no of a step.
fn check(p: &Pal, key: &str, words: &str, on: bool, flip: fn(&mut StepDraft)) -> El {
    row()
        .key(key.to_owned())
        .role("checkbox")
        .label(words.to_owned())
        .gap(8.0)
        .center_y()
        .child(
            el().key("box")
                .w(18.0)
                .h(18.0)
                .radius(5.0)
                .center()
                .border(1.0, if on { p.text } else { p.border })
                .fill(if on { p.text } else { p.layer1 })
                .children(on.then(|| icon(&shell::CHECK, 12.0).color(p.bg_base))),
        )
        .child(text(words.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text))
        .on_press(move |s: &mut Host| flip(draft(s)))
}

/// A menu of choices in a step's window; `values` stand behind `labels`, one each.
#[allow(clippy::too_many_arguments)]
fn choice(
    s: &Host,
    key: &'static str,
    label: &str,
    labels: Vec<String>,
    values: Vec<Option<String>>,
    current: &Option<String>,
    set: fn(&mut StepDraft, Option<String>),
    popups: &mut Vec<El>,
    p: &Pal,
) -> El {
    let at = values.iter().position(|v| v == current).unwrap_or(0);
    let open = s.routine_page.editing.as_ref().is_some_and(|e| e.open == Some(key));
    let chosen = labels.clone();
    let select = Select::new(format!("step-{key}"), &labels)
        .label(label.to_owned())
        .current(labels.get(at).map(String::as_str))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(open)
        .on_toggle(move |s: &mut Host| {
            let e = s.routine_page.editing.get_or_insert_with(Default::default);
            e.open = if e.open == Some(key) { None } else { Some(key) };
        })
        .on_close(|s: &mut Host| s.routine_page.editing.get_or_insert_with(Default::default).open = None)
        .on_choose(move |s: &mut Host, picked: &str, _: &mut Tx| {
            let value = chosen.iter().position(|l| l == picked).and_then(|i| values.get(i).cloned()).flatten();
            let e = s.routine_page.editing.get_or_insert_with(Default::default);
            set(&mut e.draft, value);
            e.open = None;
        });
    let trigger = select.build(&ui::kit(p), popups);
    labelled(p, &format!("step-{key}-field"), label, None).child(trigger)
}

/// A step's fields: what it does, who does it, when it runs and where the run goes after it.
fn step_fields(s: &Host, p: &Pal, i: usize, d: &StepDraft, popups: &mut Vec<El>) -> El {
    let f = &s.routine_page;
    let mut out = col().key("step-fields").w_full().gap(12.0);
    // The steps a route may lead to: any but this one, an earlier one as a way back.
    let later = crate::routine_step_more::targets(s, i);
    match d.kind {
        StepKind::Agent => {
            out = out.child(labelled(p, "step-prompt", t!("routine_what"), None).child(input(
                p,
                "step-prompt",
                t!("routine_what"),
                t!("routine_step_prompt_example"),
                &d.prompt,
                true,
                |s| &mut draft(s).prompt,
            )));
            let routine_bot = f.bot.clone();
            let others: Vec<&protocol::Bot> = s.store.bots().iter().filter(|b| b.id != routine_bot && b.archived != Some(true) && s.can_change(b)).collect();
            let mut labels = vec![t!("routine_own_bot").to_owned()];
            let mut values = vec![None];
            for b in others {
                labels.push(b.name.clone());
                values.push(Some(b.id.clone()));
            }
            out = out.child(choice(s, "bot", t!("routine_doer"), labels, values, &d.bot, |d, v| d.bot = v, popups, p));
            // Another bot runs on its own model.
            out = out.children(d.bot.is_none().then(|| crate::routine_steps::model_field(p, &d.extra)));
        }
        StepKind::Command => out = out.child(crate::routine_steps::command_fields(p, &d.extra)),
        StepKind::Fetch => {
            out = out.child(
                labelled(p, "step-url", t!("routine_steps_url"), Some(&t!("routine_steps_url_hint", example = "{{ad}}")))
                    .child(input(p, "step-url", t!("routine_steps_url"), "https://", &d.url, false, |s| &mut draft(s).url)),
            );
        }
        StepKind::Extract => {
            out = out.child(
                labelled(p, "step-fields", t!("routine_steps_fields"), Some(&t!("routine_steps_fields_hint", example = "{{fiyat}}")))
                    .child(input(p, "step-fields", t!("routine_steps_fields"), "fiyat=items.0.price", &d.fields, true, |s| &mut draft(s).fields)),
            );
        }
        StepKind::Wait => {
            let time = labelled(p, "step-minutes", t!("routine_steps_minutes"), Some(&t!("routine_steps_wait_range", max = WAIT_DAYS_MAX)))
                .w(240.0)
                .child(input(p, "step-minutes", t!("routine_steps_minutes"), "60", &d.minutes, false, |s| &mut draft(s).minutes));
            out = out.child(crate::routine_step_more::wait_fields(p, d, time));
        }
        StepKind::Approval => {
            out = out
                .child(
                    labelled(p, "step-question", t!("routine_steps_question"), Some(t!("routine_steps_question_hint")))
                        .child(input(p, "step-question", t!("routine_steps_question"), t!("routine_steps_question_example"), &d.question, true, |s| &mut draft(s).question)),
                )
                .child(
                    labelled(p, "step-days", t!("routine_steps_days"), Some(&t!("routine_steps_days_range", max = WAIT_DAYS_MAX)))
                        .w(240.0)
                        .child(input(p, "step-days", t!("routine_steps_days"), "7", &d.days, false, |s| &mut draft(s).days)),
                );
        }
        StepKind::Notify | StepKind::Unknown => {
            out = out
                .child(labelled(p, "step-text", t!("routine_say"), Some(t!("routine_say_hint"))).child(input(
                    p,
                    "step-text",
                    t!("routine_say"),
                    t!("routine_say_example"),
                    &d.text,
                    true,
                    |s| &mut draft(s).text,
                )))
                .child(check(p, "step-with-before", t!("routine_with_before"), d.with_before, |d| d.with_before = !d.with_before));
        }
    }
    // The condition.
    out = out.child(check(p, "step-when-on", t!("routine_when_on"), d.when_on, |d| d.when_on = !d.when_on));
    if d.when_on {
        out = out.child(
            col()
                .key("step-when")
                .w_full()
                .gap(8.0)
                .pl(26.0)
                .child(
                    row()
                        .key("step-when-kind")
                        .gap(16.0)
                        .child(check(p, "step-when-has", t!("routine_when_has"), !d.absent, |d| d.absent = false))
                        .child(check(p, "step-when-lacks", t!("routine_when_lacks"), d.absent, |d| d.absent = true)),
                )
                .child(input(p, "step-when", t!("routine_when_word"), t!("routine_when_word_example"), &d.when, false, |s| &mut draft(s).when))
                .child(crate::routine_step_more::when_filter_field(p, d))
                .child(crate::routine_steps::ask_field(p, &d.extra))
                .child(
                    row()
                        .key("step-when-else")
                        .gap(16.0)
                        .child(text(t!("routine_otherwise")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
                        .child(check(p, "step-when-skip", t!("routine_skip_step"), !d.when_end && d.more.goto.is_none(), |d| {
                            d.when_end = false;
                            d.more.goto = None;
                        }))
                        .child(check(p, "step-when-end", t!("routine_end_run"), d.when_end && d.more.goto.is_none(), |d| {
                            d.when_end = true;
                            d.more.goto = None;
                        })),
                ),
        );
        let mut labels = vec![t!("routine_when_goto_none").to_owned()];
        let mut values = vec![None];
        for (id, name) in &later {
            labels.push(name.clone());
            values.push(Some(id.clone()));
        }
        out = out.child(choice(s, "goto", t!("routine_when_goto"), labels, values, &d.more.goto, |d, v| d.more.goto = v, popups, p));
    }
    // The routes.
    let mut labels = vec![t!("routine_next_step").to_owned(), t!("routine_end_here").to_owned()];
    let mut values = vec![None, Some(STEP_END.to_owned())];
    for (id, name) in &later {
        labels.push(name.clone());
        values.push(Some(id.clone()));
    }
    out = out.child(choice(s, "next", t!("routine_after"), labels, values, &d.next, |d, v| d.next = v, popups, p));
    if d.kind == StepKind::Approval {
        let mut labels = vec![t!("routine_stop_run").to_owned()];
        let mut values = vec![None];
        for (id, name) in &later {
            labels.push(name.clone());
            values.push(Some(id.clone()));
        }
        out = out.child(choice(s, "reject", t!("routine_steps_on_reject"), labels, values, &d.on_reject, |d, v| d.on_reject = v, popups, p));
    }
    if matches!(d.kind, StepKind::Agent | StepKind::Fetch | StepKind::Extract | StepKind::Command) {
        let mut labels = vec![t!("routine_stop_run").to_owned()];
        let mut values = vec![None];
        for (id, name) in &later {
            labels.push(name.clone());
            values.push(Some(id.clone()));
        }
        out = out.child(choice(s, "error", t!("routine_on_error"), labels, values, &d.on_error, |d, v| d.on_error = v, popups, p));
    }
    out
}

fn zone(f: &RoutinePage) -> String {
    f.saved.as_ref().map_or_else(panels::local_zone, |r| r.timezone.clone())
}

/// "Ne zaman": the kind of schedule, then the fields that kind needs. Its menu goes into `popups`, for the caller
/// to put where it opens over what it should.
fn when(s: &Host, p: &Pal, popups: &mut Vec<El>) -> El {
    let f = &s.routine_page;
    let names = kinds();
    let current = f.kind.and_then(|k| names.get(k).copied());
    let select = Select::new("routine-kind", &names)
        .label(t!("routine_when"))
        .current(current)
        .placeholder(t!("routine_unwritable"))
        .appearance(SelectAppearance::Field)
        .width(280.0)
        .menu_width(280.0)
        .open(f.kind_open)
        .on_toggle(|s: &mut Host| s.routine_page.kind_open = !s.routine_page.kind_open)
        .on_close(|s: &mut Host| s.routine_page.kind_open = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut Tx| {
            s.routine_page.kind = kinds().iter().position(|k| *k == chosen);
            s.routine_page.kind_open = false;
        });
    let trigger = select.build(&ui::kit(p), popups);
    let mut out = labelled(p, "routine-when", t!("routine_when"), None).child(trigger);
    let time = || {
        labelled(p, "routine-time", t!("routine_time"), None).w(140.0).child(input(
            p,
            "routine-time",
            t!("routine_time"),
            t!("routine_time_placeholder"),
            &f.time,
            false,
            |s| &mut s.routine_page.time,
        ))
    };
    let fields =
        match f.kind {
            None => vec![panels::faint(
                p,
                t!("routine_unwritable_note"),
            )],
            Some(0 | 1) => vec![time()],
            Some(2) => vec![days(p, f), time()],
            Some(3) => vec![
                row()
                    .key("month-and-time")
                    .gap(16.0)
                    .items_start()
                    .child(labelled(p, "routine-month-day", t!("routine_month_day"), None).w(140.0).child(input(
                        p,
                        "routine-month-day",
                        t!("routine_month_day"),
                        "1",
                        &f.month_day,
                        false,
                        |s| &mut s.routine_page.month_day,
                    )))
                    .child(time()),
            ],
            Some(4) => vec![
                labelled(p, "routine-minute", t!("routine_minute"), Some(t!("routine_minute_hint")))
                    .w(200.0)
                    .child(input(p, "routine-minute", t!("routine_minute"), "0", &f.minute, false, |s| &mut s.routine_page.minute)),
            ],
            Some(5) => vec![
                labelled(p, "routine-every", t!("routine_every"), Some(t!("routine_every_hint")))
                    .w(240.0)
                    .child(input(p, "routine-every", t!("routine_every"), "60", &f.every, false, |s| {
                        &mut s.routine_page.every
                    })),
                day_chips(p, "routine-window-days", t!("routine_window_days"), &f.window_days, |s| &mut s.routine_page.window_days),
                labelled(p, "routine-window", t!("routine_window"), Some(t!("routine_window_hint"))).child(
                    row()
                        .key("routine-window-times")
                        .gap(12.0)
                        .items_start()
                        .child(el().key("routine-window-from").w(120.0).child(input(p, "routine-window-from", t!("routine_window_from"), "09:00", &f.window_from, false, |s| &mut s.routine_page.window_from)))
                        .child(el().key("routine-window-to").w(120.0).child(input(p, "routine-window-to", t!("routine_window_to"), "17:00", &f.window_to, false, |s| &mut s.routine_page.window_to))),
                ),
            ],
            Some(7) => vec![
                labelled(p, "routine-once-at", t!("routine_once_at"), Some(t!("routine_once_hint")))
                    .w(280.0)
                    .child(input(p, "routine-once-at", t!("routine_once_at"), "2027-01-31 09:00", &f.once_at, false, |s| {
                        &mut s.routine_page.once_at
                    })),
            ],
            Some(8) => vec![panels::faint(p, t!("routine_manual_note"))],
            Some(9) => vec![crate::routine_weeks::fields(p, f), days(p, f), time()],
            Some(_) => vec![
                labelled(
                    p,
                    "routine-expr",
                    t!("routine_expr"),
                    Some(t!("routine_expr_hint")),
                )
                .child(input(p, "routine-expr", t!("routine_expr"), "0 9 * * 1-5", &f.expr, false, |s| &mut s.routine_page.expr)),
            ],
        };
    out = out.children(fields);
    out.gap(12.0)
}

fn days(p: &Pal, f: &RoutinePage) -> El {
    day_chips(p, "routine-weekdays", t!("routine_days"), &f.days, |s| &mut s.routine_page.days)
}

/// A chip for each day of the week; a press turns the day on or off in what `pick` gives.
fn day_chips(p: &Pal, key: &str, label: &str, chosen: &[u8], pick: fn(&mut Host) -> &mut Vec<u8>) -> El {
    let mut chips = row().key(format!("{key}-chips")).gap(6.0).flex_wrap();
    for (name, n) in week_days() {
        let on = chosen.contains(&n);
        chips = chips.child(
            el().key(format!("{key}-day-{n}"))
                .role("checkbox")
                .label(name)
                .h(32.0)
                .px(12.0)
                .radius(16.0)
                .center()
                .fill(if on { p.text } else { shell::soft(p) })
                .child(text(name).font(TextStyle::new(13.0, 500.0)).color(if on { p.bg_base } else { p.text }))
                .on_press(move |s: &mut Host| {
                    let d = pick(s);
                    if let Some(i) = d.iter().position(|x| *x == n) {
                        d.remove(i);
                    } else {
                        d.push(n);
                    }
                }),
        );
    }
    labelled(p, key, label, None).child(chips)
}

fn status_words(r: &RoutineRun) -> &'static str {
    match r.status {
        RunStatus::Running => t!("routine_status_running"),
        RunStatus::Waiting => t!("routine_steps_status_waiting"),
        RunStatus::Done => t!("routine_status_done"),
        RunStatus::Failed => t!("routine_status_failed"),
        RunStatus::Stopped => t!("routine_status_stopped"),
        RunStatus::Skipped => t!("routine_status_skipped"),
        RunStatus::Unknown => t!("routine_status_unknown"),
    }
}

/// The latest runs, the newest first; a press opens the routine's chat.
fn runs(s: &Host, p: &Pal) -> El {
    let f = &s.routine_page;
    let mut card = col().key("routine-runs").w_full().px(16.0).py(8.0).radius(16.0).fill(shell::soft(p));
    match &f.runs {
        None => return card.child(panels::line("runs-loading".into()).child(panels::faint(p, t!("routine_reading")))),
        Some(list) if list.is_empty() => {
            return card.child(panels::line("runs-none".into()).child(panels::faint(p, t!("routine_not_run"))));
        }
        Some(_) => {}
    }
    let chat = f.saved.as_ref().map(|r| r.chat.clone()).unwrap_or_default();
    for (i, r) in f.runs.iter().flatten().take(20).enumerate() {
        let failed = matches!(r.status, RunStatus::Failed);
        // The latest run, failed at a step after its own prompt, can go on from there.
        let retried = i == 0 && failed && r.steps.iter().any(|st| st.position > 0 && st.status == protocol::StepStatus::Failed);
        let mut words = col().key("run-words").grow(1.0).min_w(0.0).gap(2.0).child(
            text(match r.repeats {
                Some(n) => format!("{} · {} · {}", shell::short_time(r.started_at, s.now_ms), status_words(r), plural!("routine_status_skipped_times", n)),
                None => format!("{} · {}", shell::short_time(r.started_at, s.now_ms), status_words(r)),
            })
                .font(TextStyle::new(14.0, 500.0))
                .color(if failed { shell::hex("#ef4444") } else { p.text }),
        );
        if let Some(reason) = r.reason.as_deref().filter(|w| !w.trim().is_empty()) {
            words = words.child(text(reason.to_owned()).font(type_::LABEL).color(p.muted).wrap());
        }
        words = words.children(crate::routine_findings::retry_line(p, r));
        // A run writes in the bot's main chat or the routine's own; one from before the choice, in the routine's.
        let chat = r.chat.clone().unwrap_or_else(|| chat.clone());
        let mut line = panels::line(format!("run-{}", r.id))
            .role("button")
            .label(t!("routine_open_chat"))
            .radius(12.0)
            .hover(p.layer2)
            .child(words)
            .child(spacer());
        if retried {
            let run = r.id.clone();
            line = line.child(settings::small_button(p, "run-retry", t!("routine_run_retry"), &shell::HISTORY, true).on_press(move |s: &mut Host| s.retry_run(run.clone())));
        }
        card = card.child(line.on_press(move |s: &mut Host| s.select(&chat)));
    }
    card
}

/// `--open routine:<name>` and `routine-new:<bot>`.
pub(crate) fn open_for_snapshot(s: &mut Host, kind: &str, name: &str) -> bool {
    match kind {
        "routine" => {
            let found = s.store.routines().iter().find(|r| r.name == name).map(|r| (r.id.clone(), r.bot.clone()));
            if let Some((id, bot)) = found {
                s.open_routine(Some(&id), &bot);
            }
            true
        }
        // `routine-list:<name>` in the list view, `routine-settings:<name>` with its settings open,
        // `routine-versions:<name>` with its versions and the newest one's changes open, and `routine-step:<name>#<n>`
        // with its nth step's window open.
        "routine-list" | "routine-settings" | "routine-versions" | "routine-step" => {
            let (name, step) = name.rsplit_once('#').map_or((name, None), |(n, i)| (n, i.parse::<usize>().ok()));
            let found = s.store.routines().iter().find(|r| r.name == name).map(|r| (r.id.clone(), r.bot.clone()));
            if let Some((id, bot)) = found {
                s.open_routine(Some(&id), &bot);
                match kind {
                    "routine-list" => s.routine_page.view = View::List,
                    "routine-settings" => s.open_sheet(Sheet::Settings),
                    "routine-versions" => {
                        s.routine_page.version_diff = Some(String::new());
                        s.open_sheet(Sheet::Versions(None));
                    }
                    _ => s.open_box(Target::Step(step.unwrap_or(1).saturating_sub(1))),
                }
            }
            true
        }
        "routine-new" => {
            if let Some(bot) = s.store.bots().iter().find(|b| b.name == name).map(|b| b.id.clone()) {
                s.open_routine(None, &bot);
            }
            true
        }
        _ => false,
    }
}

/// Whether the page has what it shows: a saved routine's runs.
pub(crate) fn read(s: &Host) -> bool {
    s.routine_page.saved.is_none() || (s.routine_page.runs.is_some() && s.routine_page.health.is_some())
}

#[cfg(test)]
mod tests {
    use super::RoutinePage;
    use crate::panels::Screen;
    use protocol::{Routine, Schedule};
    use rune::TextEdit;

    fn routine(schedule: Schedule) -> Routine {
        Routine {
            id: "r1".into(),
            bot: "b1".into(),
            chat: "c1".into(),
            name: "Sabah".into(),
            prompt: "Özetle".into(),
            schedule,
            timezone: "Europe/Istanbul".into(),
            enabled: true,
            next_run_at: None,
            last_run_at: None,
            steps: Vec::new(),
            settings: Default::default(),
            webhook: None,
            layout: Default::default(),
            notes: Vec::new(),
            follows_work: false,
            looked_at: None,
        }
    }

    #[test]
    fn opening_and_saving_untouched_sends_nothing_even_for_a_schedule_it_cannot_write() {
        for schedule in [
            Schedule::Weekly { days: vec![0, 3], time: "07:30".into() },
            Schedule::Cron { expr: "0 9 * * 1-5".into() },
            Schedule::Interval { minutes: 30, days: None, from: None, to: None },
            Schedule::Interval { minutes: 60, days: Some(vec![1, 2, 3, 4, 5]), from: Some("09:00".into()), to: Some("17:00".into()) },
            Schedule::Once { at: "2027-01-31T09:00".into() },
            Schedule::Manual {},
            Schedule::Weeks { weeks: 2, days: vec![1, 4], time: "08:15".into(), from: "2027-01-04".into() },
            Schedule::Unknown,
        ] {
            let page = RoutinePage::of(&routine(schedule), Screen::Chat);
            let change = page.change().unwrap();
            assert!(change.name.is_none() && change.prompt.is_none() && change.schedule.is_none());
            assert!(!page.dirty());
        }
    }

    #[test]
    fn taking_a_step_out_keeps_ways_back_and_mends_only_routes_to_it() {
        use protocol::{Otherwise, RoutineStep, StepKind, StepWhen};
        let mut page = RoutinePage::default();
        let step = |id: &str| RoutineStep { id: id.into(), kind: StepKind::Notify, text: "x".into(), ..Default::default() };
        page.steps = vec![
            step("s1"),
            RoutineStep { next: Some("s1".into()), when: Some(StepWhen { contains: "a".into(), otherwise: Otherwise::Goto, goto: Some("s3".into()), ..Default::default() }), ..step("s2") },
            step("s3"),
        ];
        page.mend_routes();
        assert_eq!(page.steps[1].next.as_deref(), Some("s1"), "a way back stays");
        page.steps.remove(2);
        page.mend_routes();
        let when = page.steps[1].when.clone().unwrap();
        assert_eq!((when.otherwise, when.goto), (Otherwise::Skip, None), "a goto to a step gone is mended");
        assert_eq!(page.steps[1].next.as_deref(), Some("s1"));
    }

    #[test]
    fn a_step_opened_and_taken_as_it_was_keeps_its_wait_filter_and_way_back() {
        use protocol::{Otherwise, RoutineStep, StepKind, StepWhen, WaitOn};
        let steps = [
            RoutineStep { id: "s1".into(), kind: StepKind::Wait, on: Some(WaitOn::Webhook), filter: "action=opened".into(), days: Some(3), ..Default::default() },
            RoutineStep {
                id: "s2".into(),
                kind: StepKind::Agent,
                prompt: "Özetle".into(),
                next: Some("s1".into()),
                when: Some(StepWhen { filter: "fiyat<100".into(), otherwise: Otherwise::Goto, goto: Some("s1".into()), ..Default::default() }),
                ..Default::default()
            },
            RoutineStep { id: "s3".into(), kind: StepKind::Wait, minutes: Some(45), ..Default::default() },
        ];
        for step in steps {
            assert_eq!(RoutinePage::step_of(&step.id, &RoutinePage::draft_of(&step)).unwrap(), step);
        }
    }

    #[test]
    fn an_interval_s_window_needs_both_ends_in_order() {
        let mut page = RoutinePage::of(&routine(Schedule::Interval { minutes: 30, days: None, from: None, to: None }), Screen::Chat);
        page.window_days = vec![6, 0, 6];
        page.window_from = TextEdit::new("08:00");
        assert!(page.change().is_err(), "a start without an end");
        page.window_to = TextEdit::new("08:00");
        assert!(page.change().is_err(), "an end at the start");
        page.window_to = TextEdit::new("07:00");
        assert_eq!(
            page.change().unwrap().schedule,
            Some(Schedule::Interval { minutes: 30, days: Some(vec![0, 6]), from: Some("08:00".into()), to: Some("07:00".into()) }),
            "an end before the start is a window over midnight"
        );
        page.window_to = TextEdit::new("12:00");
        assert_eq!(
            page.change().unwrap().schedule,
            Some(Schedule::Interval { minutes: 30, days: Some(vec![0, 6]), from: Some("08:00".into()), to: Some("12:00".into()) })
        );
        page.window_days.clear();
        assert!(page.change().is_err(), "no day at all");
    }

    #[test]
    fn days_are_sent_in_crons_numbers_with_sunday_as_zero() {
        let mut page = RoutinePage::of(&routine(Schedule::Daily { time: "09:00".into() }), Screen::Chat);
        page.kind = Some(2);
        page.days = vec![0, 1];
        assert_eq!(page.change().unwrap().schedule, Some(Schedule::Weekly { days: vec![0, 1], time: "09:00".into() }));
        page.time = TextEdit::new("9:00");
        assert!(page.change().is_err());
    }

    #[test]
    fn a_one_time_run_is_written_with_a_space_and_sent_as_the_server_keeps_it() {
        let mut page = RoutinePage::of(&routine(Schedule::Daily { time: "09:00".into() }), Screen::Chat);
        page.kind = Some(7);
        page.once_at = TextEdit::new(" 2027-01-31 09:00 ");
        assert_eq!(page.change().unwrap().schedule, Some(Schedule::Once { at: "2027-01-31T09:00".into() }));
        for wrong in ["31.01.2027 09:00", "2027-1-31 09:00", "2027-01-31 9:00", "2027-13-01 09:00"] {
            page.once_at = TextEdit::new(wrong);
            assert!(page.change().is_err(), "{wrong}");
        }
        page.kind = Some(8);
        assert_eq!(page.change().unwrap().schedule, Some(Schedule::Manual {}));
    }
}
