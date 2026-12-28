//! Words for a list row: short times and day labels, a routine's next run, one-line previews, and which of a
//! bot's chats to open.

use super::*;

/// `13:01` today, the weekday this week, else the day and month: short enough for the end of a list row.
pub fn short_time(ms: i64, now: i64) -> String {
    let (t, n) = (rune::LocalTime::at(ms), rune::LocalTime::at(now));
    if (t.year, t.month, t.day) == (n.year, n.month, n.day) {
        return format!("{:02}:{:02}", t.hour, t.minute);
    }
    if now - ms < 6 * 86_400_000 && now >= ms {
        let days = (ms / 1000 + t.offset as i64).div_euclid(86_400);
        return [t!("shell_weekday_short_0"), t!("shell_weekday_short_1"), t!("shell_weekday_short_2"), t!("shell_weekday_short_3"), t!("shell_weekday_short_4"), t!("shell_weekday_short_5"), t!("shell_weekday_short_6")].get(days.rem_euclid(7) as usize).copied().unwrap_or_default().to_owned();
    }
    format!("{:02}.{:02}", t.day, t.month)
}

/// When a message was written, over it in the chat: `Bugün 22:04`, `Dün 09:10`, the weekday within the week, else
/// the date, with the year when it is not this one.
pub fn day_label(ms: i64, now: i64) -> String {
    let (t, n) = (rune::LocalTime::at(ms), rune::LocalTime::at(now));
    let clock = format!("{:02}:{:02}", t.hour, t.minute);
    let day = |at: i64, offset: i32| (at / 1000 + offset as i64).div_euclid(86_400);
    let (when, today) = (day(ms, t.offset), day(now, n.offset));
    let weekdays: [&str; 7] = [t!("shell_weekday_0"), t!("shell_weekday_1"), t!("shell_weekday_2"), t!("shell_weekday_3"), t!("shell_weekday_4"), t!("shell_weekday_5"), t!("shell_weekday_6")];
    let months: [&str; 12] =
        [t!("shell_month_0"), t!("shell_month_1"), t!("shell_month_2"), t!("shell_month_3"), t!("shell_month_4"), t!("shell_month_5"), t!("shell_month_6"), t!("shell_month_7"), t!("shell_month_8"), t!("shell_month_9"), t!("shell_month_10"), t!("shell_month_11")];
    let month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default();
    match today - when {
        0 => t!("shell_day_today", clock = clock),
        1 => t!("shell_day_yesterday", clock = clock),
        2..=6 => t!("shell_day_weekday", day = weekdays.get(when.rem_euclid(7) as usize).copied().unwrap_or_default(), clock = clock),
        _ if t.year == n.year => t!("shell_day_date", day = t.day, month = month, clock = clock),
        _ => t!("shell_day_date_year", day = t.day, month = month, year = t.year, clock = clock),
    }
}

/// When something comes next: `bugün 21:00`, `yarın 09:00`, the weekday within the week, else the date.
pub fn next_when(ms: i64, now: i64) -> String {
    let (t, n) = (rune::LocalTime::at(ms), rune::LocalTime::at(now));
    let clock = format!("{:02}:{:02}", t.hour, t.minute);
    let day = |at: i64, offset: i32| (at / 1000 + offset as i64).div_euclid(86_400);
    let (when, today) = (day(ms, t.offset), day(now, n.offset));
    let weekdays: [&str; 7] = [t!("shell_weekday_0"), t!("shell_weekday_1"), t!("shell_weekday_2"), t!("shell_weekday_3"), t!("shell_weekday_4"), t!("shell_weekday_5"), t!("shell_weekday_6")];
    let months: [&str; 12] =
        [t!("shell_month_0"), t!("shell_month_1"), t!("shell_month_2"), t!("shell_month_3"), t!("shell_month_4"), t!("shell_month_5"), t!("shell_month_6"), t!("shell_month_7"), t!("shell_month_8"), t!("shell_month_9"), t!("shell_month_10"), t!("shell_month_11")];
    match when - today {
        0 => t!("shell_next_today", clock = clock),
        1 => t!("shell_next_tomorrow", clock = clock),
        2..=6 => t!("shell_next_weekday", day = weekdays.get(when.rem_euclid(7) as usize).copied().unwrap_or_default(), clock = clock),
        _ => t!("shell_next_date", day = t.day, month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default(), clock = clock),
    }
}

/// A routine's line under its name: paused, or how often and when it runs next.
pub(super) fn routine_line(r: &protocol::Routine, now: i64) -> String {
    let words = panels::schedule_words(&r.schedule);
    let mut chars = words.chars();
    let words = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or(words);
    match (r.enabled, r.next_run_at) {
        (false, _) => t!("shell_routine_paused", words = words),
        (true, Some(at)) => t!("shell_routine_next", words = words, when = next_when(at, now)),
        (true, None) => words,
    }
}

/// A message's words on one line.
pub(super) fn one_line(m: &ChatMessage) -> String {
    let words = crate::plain(&m.parts);
    let words = if !words.trim().is_empty() {
        words
    } else if m.parts.iter().any(|p| matches!(p, protocol::Part::Card { .. })) {
        t!("shell_asked_question").to_owned()
    } else if let Some(why) = m.error.as_deref().filter(|e| !e.trim().is_empty()) {
        // A turn that failed before it wrote anything still tells the person why.
        t!("shell_error_line", why = why)
    } else {
        words
    };
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a bot row says under its name: its newest message that has words, newest first.
pub(super) fn preview<'a>(messages: impl IntoIterator<Item = &'a ChatMessage>) -> Option<String> {
    let mut messages: Vec<&ChatMessage> = messages.into_iter().collect();
    messages.sort_by_key(|m| std::cmp::Reverse(m.created_at));
    // A line of what happened (a run starting, a message between bots) is not what was last said.
    messages.into_iter().filter(|m| m.event.is_none()).map(one_line).find(|w| !w.is_empty())
}

impl Host {
    /// The bot's chats, the one with the latest word first.
    pub(crate) fn chats_of(&self, bot: &str) -> Vec<&Chat> {
        self.bot_index.chats_of(&self.store, bot)
    }

    /// The bot's latest message in any of its chats.
    pub(super) fn bot_last(&self, bot: &str) -> Option<&ChatMessage> {
        // What other bots write to it, and its answers to them, are theirs to read: lines in the chats say they came.
        self.chats_of(bot)
            .into_iter()
            .filter(|c| c.from_bot.is_none())
            // A routine's runs are read on the routine's page; the bot's row shows what was said with the person.
            .filter(|c| c.routine.is_none())
            .filter_map(|c| self.store.messages(&c.id).last())
            .max_by_key(|m| m.created_at)
    }

    /// The words that stand for the bot in the list: the last ones said, else what it is for.
    pub(super) fn bot_words(&self, bot: &Bot) -> String {
        preview(self.chats_of(&bot.id).into_iter().filter(|c| c.from_bot.is_none()).flat_map(|c| self.store.messages(&c.id)))
            .or_else(|| {
                let about = bot.description.clone().filter(|d| !d.trim().is_empty()).or(bot.instructions.clone());
                about.map(|i| i.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .unwrap_or_else(|| t!("shell_no_messages").into())
    }

    /// Where a menu opens in the window, `x` points from the side a line starts at.
    pub(super) fn from_start(&self, x: f32) -> f32 {
        if crate::text::rtl() { self.window.get().w - x } else { x }
    }

    /// Whether the bot has words the person has not read. An exchange with another bot leaves no dot: the person
    /// reads it from the line in the chat that sent it.
    pub(crate) fn bot_unread(&self, bot: &str) -> bool {
        self.chats_of(bot).iter().any(|c| c.from_bot.is_none() && self.unread(&c.id))
    }

    /// Whether a bot wrote in `chat` after it was last looked at (or after the app started).
    pub(crate) fn unread(&self, chat: &str) -> bool {
        let shown = self.chat.as_deref() == Some(chat) && self.screen == panels::Screen::Chat;
        if shown || crate::side_chat::shown(self).is_some_and(|x| x.chat == chat) || crate::bot_dock::shown().as_deref() == Some(chat) {
            return false;
        }
        if self.marked_unread.contains(chat) {
            return true;
        }
        let since = self.reads.seen.get(chat).copied().unwrap_or(self.started_ms).max(self.started_ms);
        // A line of what happened after a bot's reply (a message between bots) leaves the reply unread.
        self.store.messages(chat).iter().rev().find(|m| m.event.is_none()).is_some_and(|m| matches!(m.author, Author::Bot { .. }) && m.created_at > since)
    }

    /// A question or form one of the bot's chats waits on.
    pub(crate) fn waiting(&self, bot: &str) -> Option<&protocol::Card> {
        self.chats_of(bot)
            .into_iter()
            .filter_map(|c| self.bot_index.waiting_card(&self.store, &c.id))
            .find(|c| matches!(c.spec, protocol::CardSpec::Question { .. } | protocol::CardSpec::Form { .. }))
    }

    /// The bot whose chat is open.
    pub(crate) fn open_bot_id(&self) -> Option<&str> {
        let chat = self.chat.as_deref()?;
        // A group chat is with no one bot; the bot on its row only keeps the row valid.
        self.store.chats().iter().find(|c| c.id == chat && c.group.is_none()).map(|c| c.bot.as_str())
    }

    /// Opens the bot's chat with words the person has not read, else its latest chat that is not a routine's (its main
    /// one), or any it has, or a new one.
    /// Opens a bot's chat after the one open was deleted. With none of the person's own left, the server is making a
    /// fresh one: it opens when it comes, rather than a chat of a routine or of another bot in the meantime.
    pub(crate) fn open_after_delete(&mut self, bot: &str) {
        if self.chats_of(bot).iter().any(|c| own_chat(c)) {
            self.open_bot_chat(bot);
        } else {
            self.main_coming = Some(bot.to_owned());
        }
    }

    pub(crate) fn open_bot_chat(&mut self, bot: &str) {
        let pick = chat_to_open(&self.chats_of(bot), |c| self.unread(c), self.now_ms);
        self.chats_menu = false;
        self.model_menu = None;
        match pick {
            Some(id) => self.select(&id),
            None => self.open_chat(bot.to_owned()),
        }
    }

    /// The chat a question waits in, rather than the bot's main chat.
    pub(crate) fn open_waiting(&mut self, chat: &str) {
        self.chats_menu = false;
        self.model_menu = None;
        self.select(chat);
    }
}

/// A chat the person writes in with the bot: not a routine's, a task's or one another bot writes in.
pub(crate) fn own_chat(c: &Chat) -> bool {
    c.routine.is_none() && c.task.is_none() && c.from_bot.is_none() && c.meeting.is_none() && c.thread_of.is_none() && c.group.is_none()
}

/// Which of a bot's chats (latest first) opening the bot shows. A chat with unread words comes first: the bot's dot
/// says it has some, and a routine's run writes only in its own chat, so opening the main one would leave the dot on
/// with no way to its words. Then the person's own latest chat that is not put away; with none of their own, none,
/// and a new one is made.
pub(crate) fn chat_to_open(chats: &[&Chat], unread: impl Fn(&str) -> bool, now: i64) -> Option<String> {
    let own = |c: &&&Chat| own_chat(c);
    chats
        .iter()
        .find(|c| c.from_bot.is_none() && unread(&c.id))
        .or_else(|| chats.iter().filter(own).find(|c| !crate::chat_menu::away(c, now)))
        .or_else(|| chats.iter().find(own))
        .map(|c| c.id.clone())
}
