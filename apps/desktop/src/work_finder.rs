//! Whether the person's assistant follows their work, from what they say in chats and what comes in the apps they
//! connected: a switch in Settings › General, and on the assistant's panel the same switch with when it last looked and
//! looks next. The server keeps a routine behind it (`Routine::follows_work`), but the person made none, so no list
//! of routines holds it and its lines never call it one.

use crate::panels::Loaded;
use crate::settings::{card, item};
use crate::text::t;
use crate::{Host, panels};
use protocol::{Bot, ChatEvent, EditMemorySettings, Routine};
use rune::{El, TextStyle, col, row, spacer, text};
use session_view::palette::Pal;

pub(crate) fn settings_card(s: &Host, p: &Pal) -> Option<El> {
    let on = s.settings.memory.as_ref()?.work_finder;
    let switch = row()
        .key("work-finder-toggle")
        .role("switch")
        .label(t!("general_work_finder").to_owned())
        .child(crate::shell::switch(p, "work-finder-switch", on))
        .on_press(move |s: &mut Host| s.set_work_finder(!on));
    let line = item(p, "work-finder", None, t!("general_work_finder"), Some(t!("general_work_finder_hint").into()), vec![switch]);
    Some(card(p, "work-finder-card", Some(t!("general_work_finder_title")), None, vec![line]))
}

/// The assistant's section of its panel; none for any other bot.
pub(crate) fn panel_section(s: &Host, p: &Pal, bot: &Bot) -> Option<El> {
    if !bot.assistant {
        return None;
    }
    let followed = s.store.routines().iter().find(|r| r.follows_work && r.bot == bot.id);
    let on = followed.is_some_and(|r| r.enabled);
    let small = TextStyle::new(13.0, 400.0);
    let mut head = row().key("work-head").w_full().h(32.0).center_y().child(text(t!("work_title")).font(TextStyle::new(14.0, 600.0)).color(p.text)).child(spacer());
    if let Some(id) = followed.filter(|r| r.enabled).map(|r| r.id.clone()) {
        head = head.child(
            row()
                .key("work-look")
                .role("button")
                .label(t!("work_look_now"))
                .h(32.0)
                .px(10.0)
                .radius(16.0)
                .center_y()
                .hover(p.layer2)
                .child(text(t!("work_look_now")).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .on_press(move |s: &mut Host| s.look_over_work(id.clone())),
        );
    }
    let mut said = col()
        .key("work-words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(if on { t!("work_on") } else { t!("work_off") }).font(TextStyle::new(14.0, 500.0)).color(p.text));
    for (i, (line, alarm)) in lines(followed, s.now_ms, followed.is_some_and(|r| s.routine_trouble(&r.id) == 2)).into_iter().enumerate() {
        said = said.child(text(line).key(format!("work-line-{i}")).font(small).color(if alarm { p.danger } else { p.muted }).wrap());
    }
    let switch = row()
        .key("work-toggle")
        .role("switch")
        .label(t!("general_work_finder").to_owned())
        .child(crate::shell::switch(p, "work-switch", on))
        .on_press(move |s: &mut Host| s.set_work_finder(!on));
    let card = row().key("work").w_full().radius(16.0).fill(crate::shell::soft(p)).px(16.0).py(12.0).gap(12.0).center_y().child(said).child(switch);
    Some(col().key("work-section").w_full().gap(10.0).child(head).child(card))
}

/// What the section says under its name, each with whether it is a warning: when it looked and looks next, or while it
/// is off what it would do.
fn lines(followed: Option<&Routine>, now: i64, failing: bool) -> Vec<(String, bool)> {
    let Some(r) = followed.filter(|r| r.enabled) else { return vec![(t!("work_off_hint").to_owned(), false)] };
    let mut out = Vec::new();
    if failing {
        out.push((t!("work_failed").to_owned(), true));
    }
    out.extend(r.looked_at.map(|at| (t!("work_last", when = crate::shell::next_when(at, now)), false)));
    out.extend(r.next_run_at.map(|at| (t!("work_next", when = crate::shell::next_when(at, now)), false)));
    out
}

/// The words of a chat's line for `event` when it is of the person's work being followed; `going` while it looks.
pub(crate) fn mark(s: &Host, event: &ChatEvent, going: bool) -> Option<&'static str> {
    let (ChatEvent::RoutineRun { routine, .. } | ChatEvent::Routine { routine, .. }) = event else { return None };
    if !s.follows_work(routine) {
        return None;
    }
    Some(match event {
        ChatEvent::RoutineRun { .. } if going => t!("work_mark_going"),
        ChatEvent::RoutineRun { .. } => t!("work_mark_done"),
        ChatEvent::Routine { change: protocol::RoutineChange::Stopped, .. } => t!("work_mark_stopped"),
        _ => t!("work_mark_changed"),
    })
}

impl Host {
    /// Whether this routine is the one behind the following of the person's work.
    pub(crate) fn follows_work(&self, routine: &str) -> bool {
        self.store.routines().iter().any(|r| r.id == routine && r.follows_work)
    }

    /// Has it look now, in the chat it writes in.
    fn look_over_work(&self, routine: String) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::RunStarted(api.run_routine(&routine).await?.chat, t!("work_mark_going").into())) });
    }

    /// Opens a routine's page, or a new routine's for `bot`. What follows the person's work has no page: it shows on
    /// the assistant's panel, beside its chat.
    pub(crate) fn open_routine(&mut self, routine: Option<&str>, bot: &str) {
        if !routine.is_some_and(|id| self.follows_work(id)) {
            return self.open_routine_page(routine, bot);
        }
        self.open_bot_chat(bot);
        self.panel_open = true;
    }

    /// Its times are read on this computer's clock.
    fn set_work_finder(&self, on: bool) {
        let api = self.api.clone();
        let change = EditMemorySettings { work_finder: Some(on), timezone: Some(panels::local_zone()), ..Default::default() };
        self.job(async move { Ok(Loaded::Memory(api.edit_memory_settings(&change).await?)) });
    }

    /// Closes an alert on Today: seen to, or `unwanted` when the person wants none like it.
    pub(crate) fn close_alert(&mut self, routine: &str, key: &str, unwanted: bool) {
        if let Some(day) = &mut self.today {
            day.alerts.retain(|a| a.routine != routine || a.key != key);
        }
        let (api, routine, key) = (self.api.clone(), routine.to_owned(), key.to_owned());
        let since = crate::today::midnight(self.now_ms);
        self.job(async move {
            api.close_alert(&routine, &key, unwanted).await?;
            Ok(Loaded::Today(api.today(since, &panels::local_zone()).await?))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routine(enabled: bool) -> Routine {
        serde_json::from_value(serde_json::json!({
            "id": "r", "bot": "b", "chat": "c", "name": "İş takibi", "prompt": "", "timezone": "Europe/Istanbul", "enabled": enabled,
            "schedule": { "type": "cron", "expr": "50 7,12,17 * * 1-5" }, "lookedAt": 1_000, "nextRunAt": 2_000, "followsWork": true
        }))
        .unwrap()
    }

    #[test]
    fn it_says_when_it_looks_and_never_shows_the_schedule_behind_it() {
        let said = |r: Option<&Routine>, failing| lines(r, 1_000, failing).into_iter().map(|(l, _)| l).collect::<Vec<_>>();
        let on = said(Some(&routine(true)), false);
        assert_eq!(on.len(), 2, "the last look and the next: {on:?}");
        assert!(on.iter().all(|l| !l.contains("50 7")), "{on:?}");
        assert_eq!(said(Some(&routine(true)), true).len(), 3, "a look that did not finish is told of too");
        assert_eq!(said(None, false), [t!("work_off_hint")]);
        assert_eq!(said(Some(&routine(false)), true), [t!("work_off_hint")], "switched off, it says what it would do");
    }
}
