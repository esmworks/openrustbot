//! Toplantılar: meetings the person gave a transcript of, and the minutes their bot wrote. The list is on the left; a
//! meeting pressed (or a new one) opens beside it with its summary, decisions, action items (each can become a task
//! with one press), open questions and the transcript.

use protocol::{ActionItem, Meeting, MeetingStatus, NewMeeting};
use rune::tok::type_;
use rune::{El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, spacer, text};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled, round};
use crate::panels::Loaded;
use crate::text::{plural, t};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};

/// The bot that is chosen when none is: the first the server finds usable.
fn auto_bot() -> &'static str {
    t!("meetings_auto_bot")
}
/// How long the page waits before it reads meetings being written again.
const POLL_MS: u64 = 2_000;
/// What of a transcript the page shows; the bot has all of it.
const SHOWN_CHARS: usize = 6_000;
/// The biggest file read as a transcript.
const FILE_MAX: u64 = 4 * 1024 * 1024;

#[derive(Default)]
pub struct Meetings {
    /// Whether the list was read since the page opened.
    pub read: bool,
    pub list: Vec<Meeting>,
    /// The meeting open beside the list, with its transcript once read.
    pub open: Option<String>,
    pub detail: Option<Meeting>,
    /// A new meeting is being written beside the list.
    pub new: bool,
    pub title: TextEdit,
    /// When it took place, `GG.AA.YYYY SS:DD`; empty is now.
    pub when: TextEdit,
    pub transcript: TextEdit,
    /// A transcript read from a file: its name and text. It stands in for the typed one.
    pub file: Option<(String, String)>,
    pub bot: Option<String>,
    pub menu: bool,
    pub show_transcript: bool,
    pub busy: bool,
    /// A meeting to open once the list is read (for headless checks).
    pub want: Option<String>,
    /// A poll is waiting to read the meetings again.
    polling: bool,
}

impl Host {
    pub(crate) fn ask_meetings(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Meetings(api.meetings().await?.meetings)) });
    }

    fn ask_meeting(&self, id: &str) {
        let (api, id) = (self.api.clone(), id.to_owned());
        self.job(async move { Ok(Loaded::MeetingOpened(api.meeting(&id).await?)) });
    }

    pub(crate) fn meetings_loaded(&mut self, list: Vec<Meeting>) {
        self.meetings.read = true;
        self.meetings.list = list;
        if let Some(title) = self.meetings.want.take() {
            let id = self.meetings.list.iter().find(|m| m.title == title).map(|m| m.id.clone());
            if let Some(id) = id {
                self.open_meeting(&id);
            }
        }
        self.poll_meetings();
    }

    /// A meeting as the server has it now: the one open beside the list is replaced, the list's row too.
    pub(crate) fn meeting_opened(&mut self, meeting: Meeting) {
        self.meetings.busy = false;
        if let Some(row) = self.meetings.list.iter_mut().find(|m| m.id == meeting.id) {
            *row = Meeting { transcript: None, ..meeting.clone() };
        }
        let made = self.meetings.new;
        if made {
            self.meetings.list.insert(0, Meeting { transcript: None, ..meeting.clone() });
            self.meetings.new = false;
            self.meetings.open = Some(meeting.id.clone());
        }
        if self.meetings.open.as_deref() == Some(meeting.id.as_str()) {
            self.meetings.detail = Some(meeting);
        }
        self.poll_meetings();
    }

    pub(crate) fn meeting_gone(&mut self, id: String) {
        self.meetings.busy = false;
        self.meetings.list.retain(|m| m.id != id);
        if self.meetings.open.as_deref() == Some(id.as_str()) {
            self.close_meeting();
        }
        self.say(t!("meetings_deleted"), None);
    }

    /// While minutes are being written the page reads again every few seconds, so they show up when done.
    fn poll_meetings(&mut self) {
        let writing = self.meetings.list.iter().any(|m| m.status == MeetingStatus::Writing)
            || self.meetings.detail.as_ref().is_some_and(|m| m.status == MeetingStatus::Writing);
        if !writing || self.meetings.polling || self.screen != crate::panels::Screen::Tool(crate::today::Tool::Meetings) {
            return;
        }
        self.meetings.polling = true;
        self.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(POLL_MS)).await;
            Some(crate::Incoming::Panel(Loaded::MeetingsPoll))
        });
    }

    pub(crate) fn meetings_poll(&mut self) {
        self.meetings.polling = false;
        if self.screen != crate::panels::Screen::Tool(crate::today::Tool::Meetings) {
            return;
        }
        self.ask_meetings();
        if let Some(id) = self.meetings.open.clone()
            && self.meetings.detail.as_ref().is_some_and(|m| m.status == MeetingStatus::Writing)
        {
            self.ask_meeting(&id);
        }
    }

    pub(crate) fn open_meeting(&mut self, id: &str) {
        let m = &mut self.meetings;
        m.open = Some(id.to_owned());
        m.new = false;
        m.menu = false;
        m.show_transcript = false;
        // The row has everything but the transcript, which is read when it is wanted.
        m.detail = m.list.iter().find(|x| x.id == id).cloned();
        self.ask_meeting(id);
    }

    fn close_meeting(&mut self) {
        let m = &mut self.meetings;
        m.open = None;
        m.detail = None;
        m.new = false;
        m.menu = false;
    }

    fn new_meeting_form(&mut self) {
        let m = &mut self.meetings;
        m.open = None;
        m.detail = None;
        m.new = true;
        m.title = TextEdit::new("");
        m.when = TextEdit::new("");
        m.transcript = TextEdit::new("");
        m.file = None;
        m.bot = None;
        m.menu = false;
    }

    fn create_meeting(&mut self) {
        let m = &self.meetings;
        let title = m.title.text.trim().to_owned();
        if title.is_empty() {
            self.say(t!("meetings_need_title"), None);
            return;
        }
        let transcript = m.file.as_ref().map_or_else(|| m.transcript.text.clone(), |(_, t)| t.clone());
        if transcript.trim().is_empty() {
            self.say(t!("meetings_need_transcript"), None);
            return;
        }
        let when = m.when.text.trim().to_owned();
        let held_at = if when.is_empty() {
            None
        } else {
            match parse_local(&when) {
                Some(ms) => Some(ms),
                None => {
                    self.say(t!("meetings_bad_time"), None);
                    return;
                }
            }
        };
        let new = NewMeeting { title, held_at, bot: m.bot.clone(), transcript };
        self.meetings.busy = true;
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::MeetingOpened(api.new_meeting(&new).await?)) });
    }

    fn make_tasks(&mut self, id: &str, actions: Vec<u32>) {
        self.meetings.busy = true;
        let (api, id) = (self.api.clone(), id.to_owned());
        self.act(async move { Ok(Loaded::MeetingOpened(api.meeting_tasks(&id, actions).await?)) });
    }

    fn rewrite_minutes(&mut self, id: &str) {
        self.meetings.busy = true;
        let (api, id) = (self.api.clone(), id.to_owned());
        self.act(async move { Ok(Loaded::MeetingOpened(api.rewrite_minutes(&id).await?)) });
    }

    fn ask_delete_meeting(&mut self, id: &str) {
        let Some(m) = self.meetings.list.iter().find(|m| m.id == id) else { return };
        self.asking = Some(Ask::Yes {
            title: t!("meetings_delete_title").into(),
            words: t!("meetings_delete_words", title = m.title),
            yes: t!("meetings_delete"),
            then: YesFor::DeleteMeeting(m.id.clone()),
        });
    }

    pub(crate) fn meeting_deleted(&self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_meeting(&id).await?;
            Ok(Loaded::MeetingGone(id))
        });
    }

    /// Reads the file a person picked as the transcript: a text, WebVTT or SRT file.
    fn pick_transcript(&mut self, tx: &mut Tx) {
        tx.open_files(rune::FileDialogOptions::new(), |s: &mut Host, picked: rune::FileDialogFilesResult, tx: &mut Tx| {
            match picked {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.first() {
                        s.read_transcript(path);
                    }
                }
                Ok(None) => {}
                Err(e) => s.say(t!("meetings_file_pick_failed", error = e), None),
            }
            tx.instant();
        });
    }

    fn read_transcript(&mut self, path: &std::path::Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::metadata(path) {
            Ok(meta) if meta.len() > FILE_MAX => return self.say(t!("meetings_file_too_big"), None),
            Err(e) => return self.say(t!("meetings_file_read_failed", error = e), None),
            Ok(_) => {}
        }
        match std::fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if self.meetings.title.text.trim().is_empty() {
                    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.meetings.title = TextEdit::new(&stem);
                }
                self.meetings.file = Some((name, text));
            }
            Err(e) => self.say(t!("meetings_file_read_failed", error = e), None),
        }
    }
}

/// `GG.AA.YYYY SS:DD` (the time optional, 09:00) in the computer's time zone, as Unix milliseconds.
fn parse_local(words: &str) -> Option<i64> {
    let (day, clock) = words.split_once(' ').map_or((words, "09:00"), |(d, c)| (d, c.trim()));
    let mut d = day.split('.');
    let (dd, mm, yy): (i64, i64, i64) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let (h, mi) = clock.split_once(':')?;
    let (h, mi): (i64, i64) = (h.parse().ok()?, mi.parse().ok()?);
    if d.next().is_some() || !(1..=12).contains(&mm) || !(1..=31).contains(&dd) || !(0..24).contains(&h) || !(0..60).contains(&mi) || !(1970..3000).contains(&yy) {
        return None;
    }
    // The date as if it were UTC, moved by the zone's offset at about that moment.
    let guess = (days_from_civil(yy, mm, dd) * 86_400 + h * 3600 + mi * 60) * 1000;
    let offset = i64::from(rune::LocalTime::at(guess).offset);
    Some(guess - offset * 1000)
}

/// Days since 1970-01-01 of a calendar date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn when(ms: i64) -> String {
    let t = rune::LocalTime::at(ms);
    format!("{:02}.{:02}.{} {:02}:{:02}", t.day, t.month, t.year, t.hour, t.minute)
}

/// `2026-12-10` as `10.12.2026`.
fn day(iso: &str) -> String {
    match iso.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d] => format!("{d}.{m}.{y}"),
        _ => iso.to_owned(),
    }
}

pub fn view(s: &Host, p: &Pal, header: El) -> El {
    let header = header.child(button(p, "meeting-new", t!("meetings_new"), Variant::Submit, None, true).on_press(|s: &mut Host| s.new_meeting_form()));
    let m = &s.meetings;
    let body = if !m.read {
        el().key("meetings-reading").px(24.0).py(24.0).child(crate::panels::faint(p, t!("meetings_reading")))
    } else if m.list.is_empty() {
        col()
            .key("meetings-empty")
            .grow(1.0)
            .min_w(0.0)
            .px(24.0)
            .py(24.0)
            .gap(6.0)
            .child(text(t!("meetings_none")).font(TextStyle::new(15.0, 600.0)).color(p.text))
            .child(
                text(t!("meetings_none_hint"))
                    .color(p.muted)
                    .wrap(),
            )
    } else {
        let mut list = col().key("meetings-list").w_full().max_w(720.0).gap(8.0).px(16.0).py(16.0);
        for meeting in &m.list {
            list = list.child(card(s, p, meeting));
        }
        col().key("meetings-scroll")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list)
    };
    let mut stage = row().key("meetings-stage").w_full().grow(1.0).min_h(0.0).child(body);
    if m.new || m.detail.is_some() {
        stage = stage.child(side(s, p));
    }
    col().key("stage").grow(1.0).min_w(0.0).h_full().fill(p.bg_base).child(header).child(stage)
}

fn status_words(m: &Meeting) -> Option<(&'static str, bool)> {
    match m.status {
        MeetingStatus::Writing => Some((t!("meetings_writing"), false)),
        MeetingStatus::Failed => Some((t!("meetings_failed"), true)),
        _ => None,
    }
}

fn bot_name(s: &Host, id: Option<&str>) -> Option<String> {
    id.and_then(|b| s.store.bots().iter().find(|x| x.id == b)).map(|b| b.name.clone())
}

fn card(s: &Host, p: &Pal, m: &Meeting) -> El {
    let open = s.meetings.open.as_deref() == Some(m.id.as_str());
    let bot = m.bot.as_deref().and_then(|b| s.store.bots().iter().find(|x| x.id == b));
    let mut foot = row().key("meeting-foot").w_full().gap(6.0).center_y().flex_wrap().child(text(when(m.held_at)).font(type_::LABEL).color(p.faint));
    if let Some((words, bad)) = status_words(m) {
        foot = foot.child(text(words).font(type_::LABEL).color(if bad { shell::hex("#ef4444") } else { p.muted }));
    }
    if let Some(a) = m.minutes.as_ref().map(|x| x.actions.len()).filter(|n| *n > 0) {
        foot = foot.child(text(plural!("meetings_actions_count", a)).font(type_::LABEL).color(p.faint));
    }
    foot = foot.child(spacer());
    if let Some(bot) = bot {
        foot = foot.child(shell::avatar(bot, 20.0));
    }
    let id = m.id.clone();
    let mut c = col()
        .key(format!("meeting-{}", m.id))
        .role("button")
        .label(m.title.clone())
        .w_full()
        .gap(6.0)
        .px(14.0)
        .py(12.0)
        .radius(12.0)
        .fill(p.bg_base)
        .border(1.0, if open { p.border } else { p.border_muted })
        .hover(p.layer2)
        .child(text(m.title.clone()).font(TextStyle::new(14.0, 600.0)).color(p.text).wrap());
    if let Some(summary) = m.minutes.as_ref().map(|x| x.summary.as_str()).filter(|x| !x.is_empty()) {
        let short: String = summary.chars().take(180).collect();
        c = c.child(text(short).color(p.muted).wrap());
    }
    c.child(foot).on_press(move |s: &mut Host| s.open_meeting(&id))
}

fn heading(p: &Pal, words: &str) -> El {
    text(words.to_owned()).font(TextStyle::new(13.0, 600.0)).color(p.text)
}

fn link(p: &Pal, key: String, words: &str, color: rune::Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(words.to_owned())
        .h(32.0)
        .px(10.0)
        .radius(8.0)
        .center_y()
        .hover(shell::soft(p))
        .child(text(words.to_owned()).font(type_::LABEL).color(color))
}

fn side(s: &Host, p: &Pal) -> El {
    let m = &s.meetings;
    let title = m.detail.as_ref().map_or(t!("meetings_new"), |d| d.title.as_str()).to_owned();
    let head = row()
        .key("meeting-side-head")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(title).font(TextStyle::new(15.0, 600.0)).color(p.text).wrap().grow(1.0).min_w(0.0))
        .child(round(p, "meeting-close", &shell::X, t!("meetings_close")).on_press(|s: &mut Host| s.close_meeting()));
    let c = col().key("meeting-side-body").w_full().gap(16.0).px(20.0).py(20.0).child(head);
    let c = match &m.detail {
        Some(d) => detail(s, p, c, d),
        None => form(s, p, c),
    };
    col().key("meeting-side")
        .w(440.0)
        .h_full()
        .border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(c)
}

fn form(s: &Host, p: &Pal, mut c: El) -> El {
    let m = &s.meetings;
    c = c
        .child(labelled(p, "meeting-title", t!("meetings_title"), None).child(input(p, "meeting-title", t!("meetings_title"), t!("meetings_title_example"), &m.title, false, |s| &mut s.meetings.title)))
        .child(
            labelled(p, "meeting-when", t!("meetings_time"), Some(t!("meetings_time_hint")))
                .child(input(p, "meeting-when", t!("meetings_time"), "05.12.2026 14:30", &m.when, false, |s| &mut s.meetings.when)),
        );
    let mut names: Vec<(Option<String>, String)> = vec![(None, auto_bot().to_owned())];
    let me = s.me.as_ref().map(|x| x.id.clone());
    for b in s.store.bots() {
        if b.archived != Some(true) && b.paused != Some(true) && (b.owner == me || b.owner.is_none()) {
            names.push((Some(b.id.clone()), b.name.clone()));
        }
    }
    let labels: Vec<&str> = names.iter().map(|(_, n)| n.as_str()).collect();
    let current = names.iter().find(|(id, _)| *id == m.bot).map_or(auto_bot(), |(_, n)| n.as_str());
    let pick = names.clone();
    let select = Select::new("meeting-bot", &labels)
        .label(t!("meetings_bot").to_owned())
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(260.0)
        .menu_width(280.0)
        .open(m.menu)
        .on_toggle(|s: &mut Host| s.meetings.menu = !s.meetings.menu)
        .on_close(|s: &mut Host| s.meetings.menu = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.meetings.menu = false;
            s.meetings.bot = pick.iter().find(|(_, n)| n == chosen).and_then(|(id, _)| id.clone());
        });
    let mut trigger = None;
    ui::mount(p, |k, layer| trigger = Some(select.build(k, layer)));
    c = c.child(labelled(p, "meeting-bot-field", t!("meetings_bot"), None).children(trigger));
    let transcript = match &m.file {
        Some((name, text_)) => row()
            .key("meeting-file")
            .w_full()
            .gap(8.0)
            .center_y()
            .px(12.0)
            .py(10.0)
            .radius(12.0)
            .border(1.0, p.border_muted)
            .child(text(format!("{name} · {} KB", text_.len().div_ceil(1024))).color(p.text).truncate().grow(1.0).min_w(0.0))
            .child(link(p, "meeting-file-remove".into(), t!("meetings_remove"), p.muted).on_press(|s: &mut Host| s.meetings.file = None)),
        None => input(p, "meeting-transcript", t!("meetings_transcript"), t!("meetings_transcript_placeholder"), &m.transcript, true, |s| &mut s.meetings.transcript).h(200.0),
    };
    c = c.child(labelled(p, "meeting-transcript-field", t!("meetings_transcript"), Some(t!("meetings_transcript_hint"))).child(transcript));
    c.child(
        row()
            .key("meeting-make-row")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(button(p, "meeting-file-pick", t!("meetings_from_file"), Variant::Neutral, None, !m.busy).on_press(|s: &mut Host, tx: &mut Tx| s.pick_transcript(tx)))
            .child(spacer())
            .child(button(p, "meeting-make", if m.busy { t!("meetings_sending") } else { t!("meetings_write") }, Variant::Submit, None, !m.busy).on_press(|s: &mut Host| s.create_meeting())),
    )
}

fn detail(s: &Host, p: &Pal, mut c: El, d: &Meeting) -> El {
    let m = &s.meetings;
    let mut meta = row().key("meeting-meta").w_full().gap(8.0).center_y().flex_wrap().child(text(when(d.held_at)).font(type_::LABEL).color(p.muted));
    if let Some(name) = bot_name(s, d.bot.as_deref()) {
        meta = meta.child(text(t!("meetings_written_by", name = name)).font(type_::LABEL).color(p.muted));
    }
    c = c.child(meta);
    match d.status {
        MeetingStatus::Writing => c = c.child(crate::panels::faint(p, t!("meetings_writing_long"))),
        MeetingStatus::Failed => {
            let id = d.id.clone();
            c = c
                .child(text(t!("meetings_failed_why", error = d.error.clone().unwrap_or_default())).color(shell::hex("#ef4444")).wrap())
                .child(button(p, "meeting-retry", t!("meetings_retry"), Variant::Neutral, None, !m.busy).on_press(move |s: &mut Host| s.rewrite_minutes(&id)));
        }
        _ => {}
    }
    if let Some(min) = &d.minutes {
        if !min.summary.is_empty() {
            c = c.child(col().key("meeting-summary").w_full().gap(6.0).child(heading(p, t!("meetings_summary"))).child(text(min.summary.clone()).color(p.text).wrap()));
        }
        c = c.child(lines(p, "meeting-decisions", t!("meetings_decisions"), &min.decisions));
        c = c.child(actions(s, p, d, &min.actions));
        c = c.child(lines(p, "meeting-questions", t!("meetings_questions"), &min.questions));
    }
    let mut foot = row().key("meeting-foot-row").w_full().gap(4.0).center_y().flex_wrap();
    if d.status == MeetingStatus::Ready {
        let id = d.id.clone();
        foot = foot.child(link(p, "meeting-rewrite".into(), t!("meetings_rewrite"), p.text).on_press(move |s: &mut Host| s.rewrite_minutes(&id)));
    }
    if let Some(chat) = d.chat.clone() {
        foot = foot.child(link(p, "meeting-chat".into(), t!("meetings_open_chat"), p.text).on_press(move |s: &mut Host| s.select(&chat)));
    }
    let gone = d.id.clone();
    foot = foot.child(link(p, "meeting-delete".into(), t!("meetings_delete_title"), shell::hex("#ef4444")).on_press(move |s: &mut Host| s.ask_delete_meeting(&gone)));
    c = c.child(foot);
    if let Some(t) = &d.transcript {
        let more = if m.show_transcript { t!("meetings_hide_transcript") } else { t!("meetings_show_transcript") };
        c = c.child(link(p, "meeting-transcript-toggle".into(), more, p.text).on_press(|s: &mut Host| s.meetings.show_transcript = !s.meetings.show_transcript));
        if m.show_transcript {
            let shown: String = t.chars().take(SHOWN_CHARS).collect();
            let cut = if t.chars().count() > SHOWN_CHARS { t!("meetings_transcript_cut", shown = shown) } else { shown };
            c = c.child(el().key("meeting-transcript").w_full().px(12.0).py(10.0).radius(12.0).border(1.0, p.border_muted).child(text(cut).color(p.muted).wrap()));
        }
    }
    c
}

fn lines(p: &Pal, key: &str, title: &str, items: &[String]) -> El {
    let mut c = col().key(key.to_owned()).w_full().gap(6.0).child(heading(p, title));
    if items.is_empty() {
        return c.child(crate::panels::faint(p, t!("meetings_none_item")));
    }
    for (i, item) in items.iter().enumerate() {
        c = c.child(
            row()
                .key(format!("{key}-{i}"))
                .w_full()
                .gap(8.0)
                .child(text("•").color(p.faint))
                .child(text(item.clone()).color(p.text).wrap().grow(1.0).min_w(0.0)),
        );
    }
    c
}

fn actions(s: &Host, p: &Pal, d: &Meeting, items: &[ActionItem]) -> El {
    let busy = s.meetings.busy;
    let mut c = col().key("meeting-actions").w_full().gap(8.0).child(heading(p, t!("meetings_actions")));
    if items.is_empty() {
        return c.child(crate::panels::faint(p, t!("meetings_none_item")));
    }
    for (i, a) in items.iter().enumerate() {
        let mut who = Vec::new();
        if !a.owner.is_empty() {
            who.push(a.owner.clone());
        }
        if let Some(due) = &a.due {
            who.push(t!("meetings_due", date = day(due)));
        }
        let mut words = col().key(format!("action-words-{i}")).grow(1.0).min_w(0.0).gap(2.0).child(text(a.text.clone()).color(p.text).wrap());
        if !who.is_empty() {
            words = words.child(text(who.join(" · ")).font(type_::LABEL).color(p.muted));
        }
        let end = match (&a.task, a.task_number) {
            (Some(_), Some(n)) => text(t!("meetings_task_number", n = n)).font(type_::LABEL).color(p.muted),
            _ => {
                let id = d.id.clone();
                button(p, &format!("action-task-{i}"), t!("meetings_make_task"), Variant::Neutral, None, !busy).on_press(move |s: &mut Host| s.make_tasks(&id, vec![i as u32]))
            }
        };
        c = c.child(
            row()
                .key(format!("action-{i}"))
                .w_full()
                .gap(10.0)
                .px(12.0)
                .py(10.0)
                .radius(12.0)
                .border(1.0, p.border_muted)
                .center_y()
                .child(words)
                .child(end),
        );
    }
    if items.iter().any(|a| a.task.is_none()) && items.len() > 1 {
        let id = d.id.clone();
        c = c.child(
            row().key("action-all-row").w_full().child(spacer()).child(
                button(p, "action-all", t!("meetings_make_all"), Variant::Neutral, None, !busy).on_press(move |s: &mut Host| s.make_tasks(&id, vec![])),
            ),
        );
    }
    c
}

/// A headless check: `--open meeting:<title>` opens that meeting once the list is read, `meeting-new` the form.
pub(crate) fn open_for_snapshot(s: &mut Host, kind: &str, name: &str) -> bool {
    match kind {
        "meeting" => {
            s.meetings.want = Some(name.to_owned());
            s.open_tool(crate::today::Tool::Meetings);
        }
        "meeting-new" => {
            s.open_tool(crate::today::Tool::Meetings);
            s.new_meeting_form();
            s.meetings.title = TextEdit::new(name);
        }
        _ => return false,
    }
    true
}

/// Whether the page has what it shows.
pub(crate) fn read(s: &Host) -> bool {
    let m = &s.meetings;
    m.read && m.want.is_none() && m.open.as_deref().is_none_or(|id| m.detail.as_ref().is_some_and(|d| d.id == id && d.transcript.is_some()))
}
