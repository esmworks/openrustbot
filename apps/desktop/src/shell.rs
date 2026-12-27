//! The window in three columns, so a bot is found by its face and its last words, talked to in the middle and
//! looked after on the right without leaving the chat: on the left the bots by group, each with its face, its last
//! words and when; in the middle the chat under a header that names the bot and holds its other chats; on the right
//! the bot's panel (what it is for, then its activity or its library: `panel`).
//!
//! The list is 340 points wide and the panel 360, which leaves a chat of up to 860 a readable line on a laptop
//! screen. The icons are Lucide's (ISC): see `THIRD_PARTY_NOTICES.md`. Faces are drawn flat: an outline in a 100 by
//! 100 box with two pill eyes.

use crate::places::{DropAt, Dragged, PRIVATE, Spot};
use crate::spaces::Side;
use crate::text::t;
use crate::{Host, group, panels, ui};
use protocol::{Author, Bot, Chat, ChatMessage};
use rune::tok::type_;
use rune::{
    Align, Color, DragPayload, El, Icon, PointerEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text,
    text_input,
};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub use lively::{Doing, acting, follow_pointer, lively};
pub use panel::right_panel;

pub const PANEL_W: f32 = 360.0;

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub(crate) fn hex(s: &str) -> Color {
    rune::color::hex(s).unwrap_or(Color::WHITE)
}

/// The theme the window is drawn in: the dark shade and the accent the person chose laid over the timeline's own
/// colours, so the chat, the composer and the columns beside them read as one surface.
pub const THEME: &str = "openrustbot";

/// Registers `THEME` in the person's shade and accent. One theme whose colours are replaced when the choice changes,
/// rather than one for every pairing, which would keep dozens of full colour tables for the one shown.
pub fn register_theme(tone: crate::accent::Accent, shade: crate::surface::Surface) {
    use crate::surface::{ink as words, light};
    static SHOWN: Mutex<Option<(crate::accent::Accent, crate::surface::Surface)>> = Mutex::new(None);
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if *shown == Some((tone, shade)) {
        return;
    }
    *shown = Some((tone, shade));
    let (fill, on_dark, on_light) = tone.colors();
    let ground = shade.grounds();
    let g = |l: f32| shade.ground(l).hex();
    let ink = |l: f32| shade.ink(l).hex();
    let c = |l: f32| rune::oklch(l, 0.0, 0.0).hex();
    let a = |l: f32, alpha: f32| rune::oklch(l, 0.0, 0.0).alpha(alpha).hex();
    let map = |pairs: Vec<(&str, String)>| pairs.into_iter().map(|(k, v)| (k.to_owned(), serde_json::Value::String(v))).collect();
    let dark = map(vec![
        ("background-bg-deep", g(ground.side)),
        ("background-bg-base", g(ground.base)),
        ("background-bg-layer-01", g(ground.layer_1)),
        ("background-bg-layer-02", g(ground.layer_2)),
        ("background-bg-layer-03", g(ground.layer_3)),
        ("background-bg-layer-04", g(ground.layer_4)),
        ("background-bg-contrast", g(ground.layer_4)),
        // Code blocks: between the page and the card, so they are set into the card without a hole in it.
        ("background-stronger", g(ground.side)),
        ("border-border-base", a(1.0, 0.1)),
        ("border-border-muted", a(1.0, 0.08)),
        ("border-border-strong", a(1.0, 0.18)),
        ("text-text-base", ink(words::BASE)),
        ("text-text-muted", ink(words::MUTED)),
        ("text-text-faint", ink(words::FAINT)),
        ("icon-icon-base", ink(words::BASE)),
        ("icon-icon-muted", ink(words::MUTED)),
        ("icon-icon-faint", ink(words::FAINT)),
        ("background-bg-accent", fill.into()),
        ("text-text-accent", on_dark.into()),
    ]);
    let light = map(vec![
        ("background-bg-deep", c(light::SIDE)),
        ("background-bg-base", c(light::BASE)),
        ("background-bg-layer-01", c(light::LAYER_1)),
        ("background-bg-layer-02", c(light::LAYER_2)),
        ("background-bg-layer-03", c(light::LAYER_3)),
        ("background-bg-layer-04", c(light::LAYER_4)),
        ("border-border-base", c(light::BORDER)),
        ("text-text-base", c(light::TEXT)),
        ("text-text-muted", c(light::MUTED)),
        ("background-bg-accent", fill.into()),
        ("text-text-accent", on_light.into()),
    ]);
    session_view::themes::register(THEME, THEME, [light, dark]);
}

/// A Lucide icon: its outline drawn with Lucide's stroke.
macro_rules! lucide {
    ($name:ident, $id:literal, $body:literal) => {
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

mod account;
mod chat_column;
mod faces;
mod fit;
mod icons;
mod lively;
mod panel;
mod peek;
mod pinned;
mod rail;
mod sidebar;
mod words;
pub(crate) use account::*;
pub(crate) use chat_column::*;
pub(crate) use faces::*;
pub(crate) use fit::{ITEM_WORDS, Room, SETTINGS_NAV_MIN, SETTINGS_PAGE_MIN, zoom as fit_zoom};
pub(crate) use icons::*;
pub(crate) use peek::{Peek, peek_card, peeks};
use pinned::*;
use rail::*;
pub(crate) use sidebar::*;
pub(crate) use words::*;

/// A quiet card in the panel: a wash of the text's colour, so it stands off the column in either theme.
pub(crate) fn soft(p: &Pal) -> Color {
    p.text.alpha(0.06)
}

/// The fill of what is chosen in a list or a row of tabs. It takes a little of the accent, so where the person is
/// stands apart from what only lies under the pointer: a dark grey with some of it, or a pale tint of its hue.
pub(crate) fn chosen(p: &Pal) -> Color {
    if p.dark {
        return p.layer2.mix(p.bg_accent, 0.06);
    }
    let [_, a, b, _] = p.bg_accent.to_oklab();
    Color::from_oklab([0.905, a * 0.24, b * 0.24, 1.0])
}

/// The ground of the panel at the window's right: the chat's own, so the two read as one page, or the list's when the
/// person wants the chat between two columns alike.
pub(crate) fn beside(s: &crate::Host, p: &Pal) -> Color {
    if s.prefs.panel_as_list { p.bg_deep } else { p.bg_base }
}

/// The fill of a row of the list under the pointer. On the light look the layers are lighter than the list's column,
/// so a row darkens with a wash of the text instead.
pub(crate) fn pointed(p: &Pal) -> Color {
    if p.dark { p.layer2 } else { p.text.alpha(0.05) }
}

/// An on/off switch: the knob's side says the state at a glance.
pub(crate) fn switch(p: &Pal, key: &str, on: bool) -> El {
    // On, the track takes the text's colour and the knob the page's; off, a quiet track and a light knob.
    let knob = el().key("knob").w(16.0).h(16.0).radius(8.0).fill(if on { p.bg_base } else { Color::WHITE });
    let track = row()
        .key(key.to_owned())
        .role("switch")
        .label(if on { t!("shell_on") } else { t!("shell_off") })
        .w(32.0)
        .h(18.0)
        .px(1.0)
        .radius(9.0)
        .center_y()
        .fill(if on { p.text } else { p.text.alpha(0.18) });
    if on { track.child(spacer()).child(knob) } else { track.child(knob).child(spacer()) }
}

#[cfg(test)]
mod tests {
    use super::{chat_to_open, day_label, next_when, preview, short_time};
    use protocol::{Author, Chat, ChatMessage, MessageStatus, Part};

    #[test]
    fn opening_a_bot_shows_the_chat_with_unread_words_else_its_main_one() {
        let main = Chat { id: "main".into(), ..Default::default() };
        let routine = Chat { id: "routine".into(), routine: Some("r".into()), ..Default::default() };
        let chats = [&routine, &main];
        assert_eq!(chat_to_open(&chats, |c| c == "routine", 0).as_deref(), Some("routine"));
        assert_eq!(chat_to_open(&chats, |_| false, 0).as_deref(), Some("main"));
        // With no chat of the person's own, a new one is made rather than a routine's or another bot's opened.
        assert_eq!(chat_to_open(&[&routine], |_| false, 0), None);
        let between = Chat { id: "between".into(), from_bot: Some("b2".into()), ..Default::default() };
        assert_eq!(chat_to_open(&[&between], |_| true, 0), None, "another bot's unread words do not open its chat");
        assert_eq!(chat_to_open(&[], |_| true, 0), None);
    }

    #[test]
    fn opening_a_bot_passes_over_its_chats_put_away_unless_something_new_is_in_them() {
        let archived = Chat { id: "archived".into(), archived: true, ..Default::default() };
        let snoozed = Chat { id: "snoozed".into(), snoozed_until: Some(100), ..Default::default() };
        let older = Chat { id: "older".into(), ..Default::default() };
        let chats = [&archived, &snoozed, &older];
        assert_eq!(chat_to_open(&chats, |_| false, 50).as_deref(), Some("older"));
        assert_eq!(chat_to_open(&chats, |c| c == "archived", 50).as_deref(), Some("archived"), "the dot leads to its words");
        assert_eq!(chat_to_open(&chats[..2], |_| false, 50).as_deref(), Some("archived"), "all put away: the latest");
    }

    fn message(at: i64, text: &str, status: MessageStatus, error: Option<&str>) -> ChatMessage {
        ChatMessage {
            id: format!("m{at}"),
            chat: "c".into(),
            author: Author::Bot { id: "b".into(), name: "Bot".into() },
            parts: if text.is_empty() { vec![] } else { vec![Part::Text { text: text.into() }] },
            created_at: at,
            turn: Some("t".into()),
            client_nonce: None,
            status,
            error: error.map(Into::into),
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn a_row_says_why_the_last_turn_failed_or_the_last_words_before_an_empty_answer() {
        crate::text::for_tests();
        let asked = message(1, "Merhaba", MessageStatus::Done, None);
        let failed = message(2, "", MessageStatus::Failed, Some("Not logged in\n· Please run /login"));
        assert_eq!(preview([&asked, &failed]).as_deref(), Some("Hata: Not logged in · Please run /login"));
        let stopped = message(3, "", MessageStatus::Stopped, None);
        assert_eq!(preview([&stopped, &asked]).as_deref(), Some("Merhaba"));
        assert_eq!(preview([&stopped]), None);
        // A line of what happened is passed over for the words before it.
        let mut line = message(4, "Message sent to Deneme", MessageStatus::Done, None);
        line.author = Author::System;
        line.event = Some(protocol::ChatEvent::BotMessage { bot: "d".into(), chat: "x".into(), sent: true });
        assert_eq!(preview([&asked, &line]).as_deref(), Some("Merhaba"));
    }

    #[test]
    fn a_row_shows_the_hour_today_the_weekday_this_week_and_the_date_before() {
        crate::text::for_tests();
        // 2026-12-04 12:00 UTC is a Friday.
        let now = 1_796_385_600_000;
        let t = rune::LocalTime::at(now - 3_600_000);
        assert_eq!(short_time(now - 3_600_000, now), format!("{:02}:{:02}", t.hour, t.minute));
        assert_eq!(short_time(now - 2 * 86_400_000, now), "Çar");
        let old = rune::LocalTime::at(now - 10 * 86_400_000);
        assert_eq!(short_time(now - 10 * 86_400_000, now), format!("{:02}.{:02}", old.day, old.month));
    }

    #[test]
    fn a_coming_run_says_today_tomorrow_the_weekday_or_the_date() {
        crate::text::for_tests();
        // 2026-12-04 12:00 UTC is a Friday, and half an hour later still the same day, from UTC−12 to UTC+11.
        let now = 1_796_385_600_000;
        let clock = |ms: i64| {
            let t = rune::LocalTime::at(ms);
            format!("{:02}:{:02}", t.hour, t.minute)
        };
        let hour = 3_600_000;
        let day = 24 * hour;
        assert_eq!(next_when(now + hour / 2, now), format!("bugün {}", clock(now + hour / 2)));
        assert_eq!(next_when(now + day, now), format!("yarın {}", clock(now + day)));
        assert_eq!(next_when(now + 3 * day, now), format!("Pazartesi {}", clock(now + 3 * day)));
        let far = rune::LocalTime::at(now + 10 * day);
        assert_eq!(next_when(now + 10 * day, now), format!("{} Aralık {}", far.day, clock(now + 10 * day)));
    }

    #[test]
    fn a_message_is_dated_by_how_long_ago_it_came() {
        crate::text::for_tests();
        let now = 1_796_000_000_000; // 2026-11-29, a Sunday
        let t = rune::LocalTime::at(now);
        let clock = format!("{:02}:{:02}", t.hour, t.minute);
        assert_eq!(day_label(now, now), format!("Bugün {clock}"));
        assert_eq!(day_label(now - 86_400_000, now), format!("Dün {clock}"));
        let week = rune::LocalTime::at(now - 3 * 86_400_000);
        assert!(day_label(now - 3 * 86_400_000, now).ends_with(&format!("{:02}:{:02}", week.hour, week.minute)));
        let old = rune::LocalTime::at(now - 400 * 86_400_000);
        assert!(day_label(now - 400 * 86_400_000, now).contains(&old.year.to_string()), "another year names it");
    }
}
