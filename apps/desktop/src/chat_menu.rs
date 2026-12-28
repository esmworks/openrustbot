//! The menu under the chat's header: what can be done to the chat on screen, then the bot's chats to move to.
//!
//! The chat on screen can be saved as Markdown, linked to, looked through for the
//! steps its bot took, renamed, started over, given an icon, kept on top of the list, put out of the list until a
//! time, put away in the archive, or deleted. The list below groups the bot's chats by whose they are; a chat put
//! out of the list or in the archive waits in a group of its own at the bottom, unless the bot wrote in it since it
//! was read or a question waits in it, so nothing new is out of sight.

use crate::panels::Loaded;
use crate::shell::{
    ARCHIVE, CHEVRON_DOWN, PANEL_RIGHT, CHEVRON_RIGHT, CLOCK, DOWNLOAD, HISTORY, PIN, SCROLL_TEXT, SQUARE_PEN, TRASH, USER_ROUND, USERS,
    hex, short_time,
};
use crate::text::t;
use crate::ui::{Ask, Undo, YesFor};
use crate::Host;
use protocol::{Author, Chat, ChatMessage, EditChat, Part, ToolStatus};
use rune::{Color, El, Icon, ScrollSpec, TextStyle, col, el, icon, row, text};
use session_view::palette::Pal;

/// What a chat's address starts with after its scheme; the earlier Leaf Bot app called a chat a thread.
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// The steps the action log shows, the newest turns first.
const LOG_TURNS: usize = 30;

/// A part of the menu opened in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sub {
    Snooze,
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}


/// The chat an address opens, when it is a chat's.
pub(crate) fn chat_of_link(url: &str) -> Option<&str> {
    let rest = protocol::account::link_rest(url)?;
    let id = rest.strip_prefix("chat/")?.trim_end_matches('/');
    (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then_some(id)
}

/// Whether the chat is out of the list now.
pub(crate) fn snoozed(c: &Chat, now: i64) -> bool {
    c.snoozed_until.is_some_and(|t| t > now)
}

/// Whether the chat waits apart from the list: in the archive or out of it until a time.
pub(crate) fn away(c: &Chat, now: i64) -> bool {
    c.archived || snoozed(c, now)
}

/// The times a chat can be put out of the list until, from `now` where the clock is `offset` seconds east of UTC:
/// an hour on, tomorrow at nine, and next Monday at nine (a week on, on a Monday).
pub(crate) fn snooze_times(now: i64, offset: i32) -> [i64; 3] {
    let shift = offset as i64 * 1000;
    let day = (now + shift).div_euclid(DAY_MS);
    let nine = |d: i64| d * DAY_MS + 9 * HOUR_MS - shift;
    // 1 January 1970 was a Thursday; Monday is 0.
    let weekday = (day + 3).rem_euclid(7);
    let to_monday = match 7 - weekday {
        7 => 7,
        n => n,
    };
    [now + HOUR_MS, nine(day + 1), nine(day + to_monday)]
}

/// The bot's main chat among `chats` (oldest first): the first of the person's own, as the server takes it for
/// routines, one not in the archive while there is one.
/// `me` leaves out the shared chat of another person's bot: what is sent to the bot from elsewhere on the screen is the
/// person's own to say, not for everyone who reads that one.
pub(crate) fn main_chat<'a>(chats: &'a [Chat], bot: &str, me: Option<&str>) -> Option<&'a Chat> {
    let own = || {
        chats.iter().filter(move |c| {
            c.bot == bot
                && c.owner.as_deref().is_none_or(|o| me.is_none_or(|me| o == me))
                && c.group.is_none()
                && c.routine.is_none()
                && c.task.is_none()
                && c.meeting.is_none()
                && c.thread_of.is_none()
                && c.from_bot.is_none()
        })
    };
    own().find(|c| !c.archived).or_else(|| own().next())
}

/// Where a chat is listed: 0 the person's own, 1 a routine's, 2 one another bot opened, 3 a task's, 4 out of the
/// list until a time, 5 in the archive. `seen` is false while it holds something new to the person.
fn group_of(c: &Chat, seen: bool, now: i64) -> usize {
    if seen && c.archived {
        5
    } else if seen && snoozed(c, now) {
        4
    } else if c.routine.is_some() {
        1
    } else if c.from_bot.is_some() {
        2
    } else if c.task.is_some() {
        3
    } else {
        0
    }
}

/// Whether a chat is in the list. Routines write in the bot's main chat, so a routine's own chat is not, unless it
/// needs the person (something unread or a card waiting, as when a chat app writes into the main chat and the run
/// wrote there instead) or they keep it on top. A chat in which another bot writes to this one is read from the line
/// in the main chat that opens it in place, so the list keeps only the main chat and the person's own beside it; it
/// shows one only while a card there waits for the person, which they could not reach otherwise.
fn listed(c: &Chat, seen: bool, waiting: bool) -> bool {
    if c.from_bot.is_some() {
        return waiting;
    }
    c.routine.is_none() || !seen || c.on_top
}

/// A chat's name in the list: the main one keeps the bot's name as its own, so it is called the main chat.
fn chat_name(c: &Chat, bot_name: &str, main: Option<&str>) -> String {
    if main == Some(c.id.as_str()) && (c.title.is_empty() || c.title == bot_name) {
        return t!("chat_menu_main").to_owned();
    }
    c.title.clone()
}

/// A chat as the menu names it: another person's shared one after them; one another bot opened is called by that bot's name under the "with bots" heading,
/// as the server names it in English when it is made.
fn shown_name(s: &Host, c: &Chat, bot_name: &str, main: Option<&str>) -> String {
    if let Some(owner) = s.store.others_chat(&c.id) {
        return t!("together_chat_of", name = s.person_name(owner));
    }
    match sender(s, c) {
        Some(from) if c.title == format!("From {}", from.name) => from.name.clone(),
        _ => chat_name(c, bot_name, main),
    }
}

/// The bot that opened a chat to write to this one.
fn sender<'a>(s: &'a Host, c: &Chat) -> Option<&'a protocol::Bot> {
    let from = c.from_bot.as_deref()?;
    s.store.bots().iter().find(|b| b.id == from)
}

/// A line of the menu: an icon and words.
fn item(p: &Pal, key: &str, glyph: &'static Icon, label: impl Into<String>, danger: bool) -> El {
    let label = label.into();
    let color = if danger { p.danger } else { p.text };
    row()
        .key(format!("chats-{key}"))
        .role("button")
        .label(label.clone())
        .h(36.0)
        .px(10.0)
        .gap(10.0)
        .radius(10.0)
        .center_y()
        .hover(p.layer3)
        .child(crate::shell::along_line(glyph, 16.0).color(color))
        .child(text(label).font(style(14.0, 500.0)).color(color).grow(1.0))
}

/// A line that opens a part of the menu in place.
fn sub_item(s: &Host, p: &Pal, key: &str, glyph: &'static Icon, label: String, sub: Sub) -> El {
    let open = s.chat_menu_sub == Some(sub);
    item(p, key, glyph, label, false)
        .child(icon(if open { &CHEVRON_DOWN } else { &CHEVRON_RIGHT }, 14.0).mirror_in_rtl().color(p.muted))
        .on_press(move |s: &mut Host| s.chat_menu_sub = if open { None } else { Some(sub) })
}

/// The bot's chats under the header: what can be done to the chat on screen, then its chats by kind.
pub fn chats_menu(s: &Host, p: &Pal) -> Option<El> {
    if !s.chats_menu {
        return None;
    }
    let bot = s.open_bot_id()?.to_owned();
    let bot_name = s.store.bots().iter().find(|b| b.id == bot).map(|b| b.name.clone()).unwrap_or_default();
    let chats = s.chats_of(&bot);
    let main = s.main_chat_of(&bot).map(|c| c.id.clone());
    let now = s.now_ms;
    let mut list = col().key("chats-list").w_full().padding(6.0).gap(2.0);
    let new_bot = bot.clone();
    list = list.child(item(p, "new", &SQUARE_PEN, t!("shell_new_chat"), false).on_press(move |s: &mut Host| {
        s.chats_menu = false;
        s.open_chat(new_bot.clone());
    }));
    // Beside the chat on screen, when the window has room for both.
    if crate::side_chat::fits(s) {
        let bot = bot.clone();
        list = list.child(item(p, "new-beside", &PANEL_RIGHT, t!("chat_menu_new_beside"), false).on_press(move |s: &mut Host| s.new_chat_beside(bot.clone())));
    }
    if let Some(current) = s.chat.as_deref().and_then(|c| chats.iter().find(|x| x.id == c)) {
        list = actions(s, p, list, current, &bot, &bot_name, main.as_deref());
    }
    // A chat is the bot's own, a routine's, one another bot opened or a task's; or waits apart from the list.
    let labels = [
        t!("shell_chats_kind_chats"),
        t!("shell_chats_kind_routine"),
        t!("shell_chats_kind_bots"),
        t!("shell_chats_kind_tasks"),
        t!("chat_menu_snoozed"),
        t!("chat_menu_archived"),
    ];
    let waiting = |c: &Chat| s.store.waiting_card(&c.id).is_some();
    let seen = |c: &Chat| !s.unread(&c.id) && !waiting(c);
    for (n, label) in labels.into_iter().enumerate() {
        let mut these: Vec<&&Chat> = chats.iter().filter(|c| listed(c, seen(c), waiting(c)) && group_of(c, seen(c), now) == n).collect();
        if these.is_empty() {
            continue;
        }
        // Kept on top first; otherwise the latest word first, as they came.
        these.sort_by_key(|c| !c.on_top);
        list = list.child(
            el().key(format!("chats-kind-{n}"))
                .px(10.0)
                .pt(8.0)
                .pb(2.0)
                .child(text(label).font(style(12.0, 600.0)).color(p.muted)),
        );
        for c in these {
            list = list.child(chat_row(s, p, c, &bot_name, main.as_deref()));
        }
    }
    let menu = col()
        .key("chats-menu")
        .w(320.0)
        .radius(16.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(col().key("chats-scroll").w_full().max_h(700.0).scroll(ScrollSpec { stick_bottom: false }).child(list))
        .on_press(|_: &mut Host| {});
    let scrim = el().key("chats-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).on_press(|s: &mut Host| s.close_chats_menu());
    // Under the bot's chip, centred on it as the chip is on the chat.
    Some(scrim.child(menu.anchored("bot-chip", rune::Side::Bottom, rune::Align::Center, 8.0)))
}

/// What can be done to the chat on screen.
fn actions(s: &Host, p: &Pal, mut list: El, chat: &Chat, bot: &str, bot_name: &str, main: Option<&str>) -> El {
    let now = s.now_ms;
    let id = chat.id.clone();
    let name = shown_name(s, chat, bot_name, main);
    list = list
        .child(item(p, "export", &DOWNLOAD, t!("chat_menu_export"), false).on_press(|s: &mut Host| {
            s.close_chats_menu();
            s.export_chat();
        }))
        .child({
            let id = id.clone();
            item(p, "log", &SCROLL_TEXT, t!("chat_menu_action_log"), false).on_press(move |s: &mut Host| {
                s.close_chats_menu();
                s.action_log = Some(id.clone());
            })
        });
    // Where it is kept and whether it stays is its owner's to say.
    if s.store.others_chat(&chat.id).is_some() {
        return list.child(el().key("chats-actions-rule").w_full().h(1.0).my(4.0).fill(p.border));
    }
    if let Some(on) = crate::together::switchable(s, chat) {
        let id = id.clone();
        let label = if on { t!("together_close") } else { t!("together_open") };
        list = list.child(item(p, "together", if on { &USER_ROUND } else { &USERS }, label, false).on_press(move |s: &mut Host| {
            s.close_chats_menu();
            s.set_together(id.clone(), !on);
        }));
    }
    list = list.child({
            let id = id.clone();
            item(p, "fresh", &HISTORY, t!("chat_menu_start_over"), false).on_press(move |s: &mut Host| {
                s.close_chats_menu();
                s.asking = Some(Ask::Yes {
                    title: t!("chat_menu_start_over_title").to_owned(),
                    words: t!("chat_menu_start_over_words").to_owned(),
                    yes: t!("chat_menu_start_over"),
                    then: YesFor::StartChatOver(id.clone()),
                });
            })
        });
    if snoozed(chat, now) {
        let id = id.clone();
        list = list.child(item(p, "wake", &CLOCK, t!("chat_menu_wake"), false).on_press(move |s: &mut Host| {
            s.place_chat(id.clone(), EditChat { snoozed_until: Some(0), ..Default::default() }, None, None);
        }));
    } else {
        list = list.child(sub_item(s, p, "snooze", &CLOCK, t!("chat_menu_snooze").to_owned(), Sub::Snooze));
        if s.chat_menu_sub == Some(Sub::Snooze) {
            let offset = rune::LocalTime::at(now).offset;
            let labels = [t!("chat_menu_snooze_hour"), t!("chat_menu_snooze_tomorrow"), t!("chat_menu_snooze_monday")];
            for (n, (until, label)) in snooze_times(now, offset).into_iter().zip(labels).enumerate() {
                let id = id.clone();
                list = list.child(sub_line(p, &format!("snooze-{n}"), label).on_press(move |s: &mut Host| {
                    let said = t!("chat_menu_snoozed_note", until = when(until, s.now_ms));
                    let back = EditChat { snoozed_until: Some(0), ..Default::default() };
                    s.place_chat(id.clone(), EditChat { snoozed_until: Some(until), ..Default::default() }, Some(said), Some(back));
                }));
            }
        }
    }
    let archived = chat.archived;
    list = list.child({
        let id = id.clone();
        let label = if archived { t!("chat_menu_unarchive") } else { t!("chat_menu_archive") };
        item(p, "archive", &ARCHIVE, label, false).on_press(move |s: &mut Host| {
            let (said, back) = if archived {
                (None, None)
            } else {
                (Some(t!("chat_menu_archived_note").to_owned()), Some(EditChat { archived: Some(false), ..Default::default() }))
            };
            s.place_chat(id.clone(), EditChat { archived: Some(!archived), ..Default::default() }, said, back);
        })
    });
    // A routine's, a task's or a meeting's chat goes with them, not from here.
    let deletable = chat.routine.is_none() && chat.task.is_none() && chat.meeting.is_none() && chat.thread_of.is_none();
    if deletable {
        let bot = bot.to_owned();
        list = list.child(item(p, "delete", &TRASH, t!("chat_menu_delete"), true).on_press(move |s: &mut Host| {
            s.close_chats_menu();
            s.asking = Some(Ask::Yes {
                title: t!("chat_menu_delete").to_owned(),
                words: t!("chat_menu_delete_words", name = name).to_owned(),
                yes: t!("chat_menu_delete_yes"),
                then: YesFor::DeleteChat(bot.clone(), id.clone()),
            });
        }));
    }
    list.child(el().key("chats-actions-rule").w_full().h(1.0).my(4.0).fill(p.border))
}

/// A choice inside a part of the menu opened in place, set in under its line.
fn sub_line(p: &Pal, key: &str, label: &str) -> El {
    row()
        .key(format!("chats-{key}"))
        .role("button")
        .label(label.to_owned())
        .h(32.0)
        .pl(36.0)
        .pr(10.0)
        .radius(10.0)
        .center_y()
        .hover(p.layer3)
        .child(text(label.to_owned()).font(style(14.0, 400.0)).color(p.text))
}


/// One of the bot's chats in the list.
fn chat_row(s: &Host, p: &Pal, c: &Chat, bot_name: &str, main: Option<&str>) -> El {
    let on = s.chat.as_deref() == Some(c.id.as_str());
    let when = s.store.messages(&c.id).last().map(|m| short_time(m.created_at, s.now_ms)).unwrap_or_default();
    let mark = s.store.waiting_card(&c.id).map(|_| text("?").font(style(13.0, 700.0)).color(hex("#fbbf24")));
    let name = shown_name(s, c, bot_name, main);
    let glyph = match (&c.icon, c.on_top) {
        (Some(i), _) => Some(text(i.clone()).font(style(14.0, 400.0))),
        (None, true) => Some(icon(&PIN, 14.0).color(p.muted)),
        (None, false) => None,
    };
    let id = c.id.clone();
    row()
        .key(format!("chats-{}", c.id))
        .role("button")
        .label(name.clone())
        .h(34.0)
        .px(10.0)
        .gap(8.0)
        .radius(10.0)
        .center_y()
        .fill(if on { p.layer3 } else { Color::TRANSPARENT })
        .hover(p.layer3)
        .children(mark)
        .children(glyph)
        .child(text(name).font(style(14.0, if on { 600.0 } else { 400.0 })).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .children(s.unread(&c.id).then(|| el().w(8.0).h(8.0).radius(4.0).fill(hex("#0ea5e9"))))
        .child(text(when).font(style(12.0, 400.0)).color(p.muted))
        .on_press(move |s: &mut Host| {
            s.chats_menu = false;
            s.select(&id);
        })
}

/// A time the chat comes back: the clock today, else the day and the clock.
fn when(ms: i64, now: i64) -> String {
    let t = rune::LocalTime::at(ms);
    let clock = format!("{:02}:{:02}", t.hour, t.minute);
    let n = rune::LocalTime::at(now);
    if (t.year, t.month, t.day) == (n.year, n.month, n.day) {
        return clock;
    }
    format!("{} {clock}", short_time(ms, now))
}

// ---------------------------------------------------------------------------------------------------------------
// The action log

/// One turn of the bot in the log: when it began, what the person asked (none for a routine's run or another
/// bot's message), and the steps it took.
#[derive(Debug, PartialEq)]
pub(crate) struct LogTurn {
    pub at: i64,
    pub asked: Option<String>,
    pub steps: Vec<LogStep>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct LogStep {
    pub name: String,
    pub title: Option<String>,
    pub status: ToolStatus,
}

/// The turns of `messages` (oldest first) that took a step, the newest first, at most [`LOG_TURNS`].
pub(crate) fn log_turns(messages: &[ChatMessage]) -> Vec<LogTurn> {
    let mut out = vec![];
    let mut asked: Option<(i64, String)> = None;
    for m in messages {
        match &m.author {
            Author::Person { .. } => {
                let words = m.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" ");
                asked = Some((m.created_at, words));
            }
            Author::Bot { .. } => {
                let steps: Vec<LogStep> = m
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        Part::Tool { name, status, title, .. } => Some(LogStep { name: step_name(name), title: title.clone().filter(|t| !t.trim().is_empty()), status: *status }),
                        _ => None,
                    })
                    .collect();
                // What the person asked is answered once; a later turn without a message of theirs was not asked.
                let asked = asked.take();
                if !steps.is_empty() {
                    let at = asked.as_ref().map_or(m.created_at, |(at, _)| *at);
                    out.push(LogTurn { at, asked: asked.map(|(_, w)| w).filter(|w| !w.trim().is_empty()), steps });
                }
            }
            _ => {}
        }
    }
    out.reverse();
    out.truncate(LOG_TURNS);
    out
}

/// A step's name as a person reads it: this server's own tools by their name, another server's as `server.tool`.
fn step_name(name: &str) -> String {
    let Some((server, tool)) = name.strip_prefix("mcp__").and_then(|r| r.split_once("__")) else { return name.to_owned() };
    match server {
        "" => name.to_owned(),
        "openrustbot" => tool.to_owned(),
        _ => format!("{server}.{tool}"),
    }
}

/// The action log of the chat it was opened for: each turn that took steps, what was asked and what was done.
pub(crate) fn log_dialog(s: &Host, p: &Pal) {
    let Some(chat) = &s.action_log else { return };
    let turns = log_turns(s.store.messages(chat));
    let mut body = col().key("log-body").w_full().gap(14.0);
    if turns.is_empty() {
        body = body.child(text(t!("chat_menu_log_empty")).font(style(14.0, 400.0)).color(p.muted));
    }
    for (n, turn) in turns.iter().enumerate() {
        let asked = turn.asked.clone().unwrap_or_else(|| t!("chat_menu_log_unasked").to_owned());
        let mut steps = col().key(format!("log-{n}-steps")).w_full().gap(4.0);
        for (k, step) in turn.steps.iter().enumerate() {
            let (mark, color) = match step.status {
                ToolStatus::Completed => ("✓", p.muted),
                ToolStatus::Failed => ("✕", p.danger),
                _ => ("…", p.muted),
            };
            steps = steps.child(
                row()
                    .key(format!("log-{n}-{k}"))
                    .w_full()
                    .gap(8.0)
                    .child(text(mark).font(style(13.0, 600.0)).color(color).w(14.0))
                    .child(text(step.name.clone()).font(style(13.0, 600.0)).color(p.text))
                    .children(step.title.clone().map(|t| text(t).font(style(13.0, 400.0)).color(p.muted).truncate().shrink().min_w(0.0))),
            );
        }
        body = body.child(
            col().key(format!("log-{n}"))
                .w_full()
                .gap(6.0)
                .child(text(short_time(turn.at, s.now_ms)).font(style(12.0, 500.0)).color(p.muted))
                .child(text(asked).font(style(14.0, 500.0)).color(p.text).max_lines(2))
                .child(steps),
        );
    }
    let close = |s: &mut Host| s.action_log = None;
    let dialog = rune_kit::Dialog::new("log-dialog", t!("chat_menu_action_log"))
        .open(true)
        .fit()
        .width(520.0)
        .close_button(true)
        .description(t!("chat_menu_log_about").to_owned())
        .on_close(close)
        .child(col().key("log-scroll").w_full().max_h(480.0).px(20.0).pb(20.0).scroll(ScrollSpec { stick_bottom: false }).child(body));
    crate::ui::mount(p, |k, layer| dialog.build(k, layer));
}

// ---------------------------------------------------------------------------------------------------------------
// What the menu does

impl Host {
    pub(crate) fn close_chats_menu(&mut self) {
        self.chats_menu = false;
        self.chat_menu_sub = None;
    }

    /// Changes how `chat` sits in the list; `said` is the note after it, with `back` to undo it.
    pub(crate) fn place_chat(&mut self, chat: String, change: EditChat, said: Option<String>, back: Option<EditChat>) {
        self.close_chats_menu();
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::ChatPlaced(api.edit_chat(&chat, &change).await?, said, back)) });
    }

    /// A chat placed: the list shows it, and one put away while on screen gives way to the bot's chat in the list.
    pub(crate) fn chat_placed(&mut self, chat: Chat, said: Option<String>, back: Option<EditChat>) {
        let gone = self.chat.as_deref() == Some(chat.id.as_str()) && away(&chat, self.now_ms);
        let (id, bot) = (chat.id.clone(), chat.bot.clone());
        self.store.apply(protocol::ServerMsg::Chat { rev: 0, chat });
        if gone {
            self.open_bot_chat(&bot);
        }
        if let Some(words) = said {
            self.say(words, back.map(|b| Undo::Chat(id, b)));
        }
    }

    pub(crate) fn start_chat_over(&self, chat: String) {
        let api = self.api.clone();
        self.act(async move {
            api.start_chat_over(&chat).await?;
            Ok(Loaded::Told(t!("chat_menu_started_over").to_owned(), None))
        });
    }

    pub(crate) fn delete_chat(&self, bot: String, chat: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_chat(&chat).await?;
            Ok(Loaded::ChatsDeleted(bot, vec![chat]))
        });
    }

    /// Opens the chat an address names, from a link in a message; one that is gone or not the person's says so.
    pub(crate) fn open_chat_link(&mut self, chat: &str) {
        if self.store.chats().iter().any(|c| c.id == chat) {
            self.select(chat);
        } else {
            self.say(t!("chat_menu_link_gone"), None);
        }
    }
}

impl Host {
    /// Whether the chat on screen is the empty one "New chat" made last, with `bot`: pressing it again stays there
    /// rather than leaving one more empty chat in the list. Only the chat on screen counts, as its messages are the
    /// ones the app holds whole and live.
    pub(crate) fn unused_new_chat(&self, bot: &str) -> bool {
        let Some(id) = self.new_chat.as_deref().filter(|id| self.chat.as_deref() == Some(*id)) else { return false };
        self.store.chats().iter().any(|c| c.id == id && c.bot == bot && !c.archived && c.running_turn.is_none())
            && self.store.messages(id).is_empty()
            && self.store.pending(id).next().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: &str) -> Chat {
        Chat { id: id.into(), title: "Bot".into(), bot: "b".into(), ..Default::default() }
    }

    #[test]
    fn a_link_names_its_chat_and_nothing_else() {
        assert_eq!(chat_of_link("openrustbot://chat/c-1_x"), Some("c-1_x"));
        assert_eq!(chat_of_link("openrustbot://chat/../x"), None);
        assert_eq!(chat_of_link("openrustbot://pair?url=x"), None);
        assert_eq!(chat_of_link("leafbot://chat/c-1"), None);
        assert_eq!(chat_of_link("openrustbot://chat/"), None);
        assert_eq!(chat_of_link("openrustbot://chat/a b"), None);
        assert_eq!(chat_of_link("https://example.com/chat/a"), None);
    }

    #[test]
    fn a_snooze_ends_in_an_hour_tomorrow_at_nine_or_on_the_next_monday() {
        // Wednesday 2 December 2026, 15:30 in a place three hours east of UTC (12:30 UTC).
        let wed = 1_796_214_600_000;
        let [hour, tomorrow, monday] = snooze_times(wed, 3 * 3600);
        assert_eq!(hour, wed + HOUR_MS);
        assert_eq!(tomorrow, 1_796_277_600_000, "Thursday 3 December, 09:00 there");
        assert_eq!(monday, 1_796_623_200_000, "Monday 7 December, 09:00 there");
        // On a Monday the next Monday is a week on.
        let mon = monday + 2 * HOUR_MS;
        assert_eq!(snooze_times(mon, 3 * 3600)[2], monday + 7 * DAY_MS);
    }

    #[test]
    fn the_main_chat_is_the_first_own_one_not_in_the_archive() {
        let routine = Chat { routine: Some("r".into()), ..chat("r") };
        let first = Chat { archived: true, ..chat("first") };
        let chats = [routine, first, chat("second"), chat("third")];
        assert_eq!(main_chat(&chats, "b", Some("me")).map(|c| c.id.as_str()), Some("second"));
        let all_away = [Chat { archived: true, ..chat("only") }];
        assert_eq!(main_chat(&all_away, "b", Some("me")).map(|c| c.id.as_str()), Some("only"));
        let shared = Chat { owner: Some("ada".into()), ..chat("shared") };
        assert_eq!(main_chat(std::slice::from_ref(&shared), "b", Some("me")), None, "another person's shared chat");
        assert_eq!(main_chat(&[shared], "b", Some("ada")).map(|c| c.id.as_str()), Some("shared"));
        assert_eq!(chat_name(&chats[2], "Bot", Some("second")), t!("chat_menu_main"));
        assert_eq!(chat_name(&chats[3], "Bot", Some("second")), "Bot");
    }

    #[test]
    fn a_routines_chat_is_listed_only_while_it_needs_the_person() {
        let of = |id: &str| Chat { routine: Some(id.into()), ..chat(id) };
        assert!(!listed(&of("r"), true, false), "its runs write in the main chat");
        assert!(listed(&of("r"), false, false), "unread or a card waiting");
        assert!(listed(&Chat { on_top: true, ..of("r") }, true, false), "kept on top");
        assert!(listed(&chat("plain"), true, false));
    }

    #[test]
    fn a_chat_between_two_bots_is_listed_only_while_a_card_there_waits() {
        let between = Chat { from_bot: Some("other".into()), ..chat("x") };
        assert!(!listed(&between, true, false), "read from the line in the main chat");
        assert!(!listed(&between, false, false), "unread, the line in the main chat says so");
        assert!(!listed(&Chat { on_top: true, ..between.clone() }, true, false));
        assert!(listed(&between, false, true), "a card there waits for the person");
    }

    #[test]
    fn a_chat_put_away_waits_apart_unless_something_new_is_in_it() {
        let now = 1_000;
        let snoozed = Chat { snoozed_until: Some(now + 1), ..chat("s") };
        assert_eq!(group_of(&snoozed, true, now), 4);
        assert_eq!(group_of(&snoozed, false, now), 0, "unread or asked, it stays in sight");
        assert_eq!(group_of(&Chat { snoozed_until: Some(now - 1), ..chat("s") }, true, now), 0, "its time has passed");
        let archived = Chat { archived: true, snoozed_until: Some(now + 1), ..chat("a") };
        assert_eq!(group_of(&archived, true, now), 5);
        assert_eq!(group_of(&Chat { routine: Some("r".into()), ..chat("r") }, true, now), 1);
    }

    fn message(author: Author, parts: Vec<Part>, at: i64) -> ChatMessage {
        ChatMessage {
            id: format!("m{at}"),
            chat: "c".into(),
            author,
            parts,
            created_at: at,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn the_log_has_each_turn_that_took_steps_with_what_was_asked_the_newest_first() {
        let me = || Author::Person { id: "p".into(), name: "Ada".into() };
        let bot = || Author::Bot { id: "b".into(), name: "Bot".into() };
        let said = |t: &str| Part::Text { text: t.into() };
        let tool = |name: &str, status| Part::Tool { id: name.into(), name: name.into(), status, title: None, error: None };
        let messages = [
            message(me(), vec![said("Faturaları bul")], 1),
            message(bot(), vec![tool("mcp__gmail__search", ToolStatus::Completed), said("Buldum")], 2),
            message(me(), vec![said("Teşekkürler")], 3),
            message(bot(), vec![said("Rica ederim")], 4),
            message(bot(), vec![tool("mcp__openrustbot__notes_write", ToolStatus::Failed)], 5),
        ];
        let turns = log_turns(&messages);
        assert_eq!(turns.len(), 2, "a turn without steps is not in it");
        assert_eq!((turns[0].at, turns[0].asked.as_deref()), (5, None), "a run no message asked for");
        assert_eq!(turns[0].steps[0].name, "notes_write", "the bot's own tools by their names");
        assert_eq!((turns[1].at, turns[1].asked.as_deref()), (1, Some("Faturaları bul")));
        assert_eq!(turns[1].steps[0], LogStep { name: "gmail.search".into(), title: None, status: ToolStatus::Completed });
    }
}
