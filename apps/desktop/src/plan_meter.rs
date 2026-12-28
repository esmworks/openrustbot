//! How much of the plan is used, at the left of the chat header of a bot on Claude, Antigravity (Gemini), Codex
//! (ChatGPT) or an OpenCode Go model: a ring and the share used of the fullest of the five-hour, weekly and monthly
//! windows, and every window with when it starts over on a press. Nothing shows until the server has heard the plan
//! (an API key never tells one). When the server asked and could not read it, that shows, with the reason on a press.

use crate::Host;
use crate::text::t;
use protocol::Bot;
use protocol::plan::{PlanTone, PlanUsage, PlanWindow};
use rune::{Color, El, TextStyle, col, el, icon, row, spacer, text};
use session_view::palette::Pal;

/// The ring's size in the header.
const RING: f32 = 18.0;

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// A tone's colour: green, amber, red, a shade lighter on a dark background.
fn tone_hex(tone: PlanTone, dark: bool) -> &'static str {
    match (tone, dark) {
        (PlanTone::Fine, true) => "#34d399",
        (PlanTone::Fine, false) => "#059669",
        (PlanTone::Ahead, true) => "#fbbf24",
        (PlanTone::Ahead, false) => "#d97706",
        (PlanTone::Near, true) => "#f87171",
        (PlanTone::Near, false) => "#dc2626",
    }
}

fn tone_color(tone: PlanTone, dark: bool) -> Color {
    crate::shell::hex(tone_hex(tone, dark))
}

/// The share used as an arc on a faint track, starting at twelve o'clock and filling clockwise. The dash is measured
/// along the circle itself, as the SVG renderer does not take `pathLength`.
fn ring_svg(percent: u8, color: &str) -> String {
    let around = 2.0 * std::f32::consts::PI * 8.0;
    let arc = if percent == 0 {
        String::new()
    } else {
        let dash = around * f32::from(percent.min(100)) / 100.0;
        format!(
            "<circle cx=\"10\" cy=\"10\" r=\"8\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2.5\" stroke-linecap=\"round\" \
             stroke-dasharray=\"{dash:.2} {around:.2}\" transform=\"rotate(-90 10 10)\"/>"
        )
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 20\">\
         <circle cx=\"10\" cy=\"10\" r=\"8\" fill=\"none\" stroke=\"{color}\" stroke-opacity=\"0.25\" stroke-width=\"2.5\"/>{arc}</svg>"
    )
}

/// The ring drawn once per share and colour, at a size that stays sharp on any screen.
fn ring(percent: u8, tone: PlanTone, dark: bool) -> El {
    use std::collections::HashMap;
    thread_local! {
        static DRAWN: std::cell::RefCell<HashMap<(u8, &'static str), Option<rune::Pixels>>> = Default::default();
    }
    let color = tone_hex(tone, dark);
    let drawn = DRAWN.with_borrow_mut(|drawn| {
        drawn
            .entry((percent, color))
            .or_insert_with(|| {
                rune::image::svg_rgba(ring_svg(percent, color).as_bytes(), (RING * 3.0) as u32)
                    .ok()
                    .map(|(w, h, rgba)| rune::Pixels::from_rgba(w, h, rgba))
            })
            .clone()
    });
    let mark = el().key("plan-ring").w(RING).h(RING);
    match drawn {
        Some(px) => mark.pixels(&px),
        None => mark.radius(RING / 2.0).border(2.5, tone_color(tone, dark)),
    }
}

/// A window's name: the account's own, a known one in the person's language, else its kind as given.
fn window_name(w: &PlanWindow) -> String {
    if let Some(label) = &w.label {
        return label.clone();
    }
    match w.kind.as_str() {
        "five_hour" => t!("plan_meter_five_hour").into(),
        "seven_day" => t!("plan_meter_seven_day").into(),
        "seven_day_opus" => t!("plan_meter_seven_day_opus").into(),
        "seven_day_sonnet" => t!("plan_meter_seven_day_sonnet").into(),
        "month" => t!("plan_meter_month").into(),
        other => other.into(),
    }
}

/// Whose plan a bot runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Maker {
    Claude,
    Gemini,
    ChatGpt,
    OpenCodeGo,
}

impl Maker {
    /// The plan's name in the header, as its maker calls it.
    fn brand(self) -> &'static str {
        match self {
            Maker::Claude => "Claude",
            Maker::Gemini => "Gemini",
            Maker::ChatGpt => "ChatGPT",
            Maker::OpenCodeGo => "OpenCode Go",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Maker::Claude => t!("plan_meter_title"),
            Maker::Gemini => t!("plan_meter_title_gemini"),
            Maker::ChatGpt => t!("plan_meter_title_chatgpt"),
            Maker::OpenCodeGo => t!("plan_meter_title_opencode_go"),
        }
    }
}

fn maker(bot: &Bot) -> Option<Maker> {
    match crate::models::connection_of(bot).as_str() {
        c if c == crate::models::CLAUDE => Some(Maker::Claude),
        c if c == crate::models::CODEX => Some(Maker::ChatGpt),
        "antigravity" => Some(Maker::Gemini),
        "opencode-go" => Some(Maker::OpenCodeGo),
        // Its other models are free or paid as they are used.
        "opencode" if bot.model.as_deref().and_then(|m| m.split_once('/')).is_some_and(|(provider, _)| provider == protocol::plan::OPENCODE_GO) => {
            Some(Maker::OpenCodeGo)
        }
        _ => None,
    }
}

/// The plan the bot runs on, when the server has told it: its account's, or for OpenCode Go by key its owner's key's
/// (told only to the owner). A bot on a backup account while its
/// own rests still shows its own, used up: that is why it moved.
fn plan_for<'a>(s: &'a Host, bot: &Bot) -> Option<&'a PlanUsage> {
    maker(bot)?;
    if bot.engine.as_deref() == Some("codezal") {
        let owner = bot.owner.as_deref().or_else(|| s.me.as_ref().map(|m| m.id.as_str()))?;
        return s.store.plan(&protocol::plan::opencode_go_plan(owner));
    }
    let own = protocol::plan::own_account(bot.engine.as_deref().unwrap_or(crate::models::CLAUDE)).unwrap_or(protocol::DEFAULT_ACCOUNT);
    s.store.plan(bot.account.as_deref().unwrap_or(own))
}

/// Why the plan could not be read ([`PlanUsage::unread`]); a kind this app does not know reads as a plain failure.
fn why_unread(kind: &str, plan: &str) -> String {
    match kind {
        "slow" => t!("plan_meter_unread_slow", plan = plan),
        "unreachable" => t!("plan_meter_unread_unreachable", plan = plan),
        "busy" => t!("plan_meter_unread_busy", plan = plan),
        _ => t!("plan_meter_unread_failed").to_owned(),
    }
}

/// The header's button: the ring and the share used of the fuller window, or that it is not known when the server could
/// not read the plan; `None` when there is nothing to show.
pub fn chip(s: &Host, p: &Pal, bot: &Bot) -> Option<El> {
    let now = crate::now_ms();
    let (plan, brand) = (plan_for(s, bot)?, maker(bot).map_or("", Maker::brand));
    let (label, mark, words, color) = match plan.headline(now) {
        Some(head) => {
            let (percent, tone) = (head.percent(), head.tone(now));
            let label = t!("plan_meter_label", plan = brand, percent = percent, window = window_name(head));
            (label, ring(percent, tone, p.dark), t!("plan_meter_used", percent = percent), tone_color(tone, p.dark))
        }
        None => {
            plan.unread.as_ref()?;
            let mark = icon(&crate::shell::TRIANGLE_ALERT, RING).color(p.muted);
            (t!("plan_meter_unknown_label", plan = brand), mark, t!("plan_meter_unknown").to_owned(), p.muted)
        }
    };
    Some(
        row()
            .key("plan-meter")
            .role("button")
            .label(label)
            .h(36.0)
            .px(10.0)
            .gap(6.0)
            .radius(18.0)
            .center_y()
            .fill(if s.plan_menu { p.layer3 } else { p.layer1 })
            .border(1.0, p.border)
            .hover(p.layer2)
            .child(mark)
            .child(text(words).font(style(14.0, 500.0)).color(color))
            .on_press(|s: &mut Host| s.plan_menu = !s.plan_menu),
    )
}

/// One window: its name and the share used, a bar of the share, and when it starts over.
fn window_row(p: &Pal, w: &PlanWindow, now: i64) -> El {
    let (percent, tone) = (w.percent(), w.tone(now));
    let color = tone_color(tone, p.dark);
    let used = if percent >= 100 { t!("plan_meter_none").to_owned() } else { t!("plan_meter_used", percent = percent).to_owned() };
    let bar = el().key("plan-track").w_full().h(6.0).radius(3.0).fill(p.layer3).child(
        el().key("plan-bar").w_frac(f32::from(percent.max(1)) / 100.0).h_full().radius(3.0).fill(color),
    );
    col()
        .key(format!("plan-row-{}", w.kind))
        .w_full()
        .gap(6.0)
        .child(
            row()
                .key("plan-row-head")
                .w_full()
                .gap(12.0)
                .center_y()
                .child(text(window_name(w)).font(style(13.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0))
                .child(spacer())
                .child(text(used).font(style(13.0, 500.0)).color(if tone == PlanTone::Fine { p.text } else { color })),
        )
        .child(bar)
        .children(w.resets_at.map(|at| {
            text(t!("plan_meter_resets", time = crate::shell::next_when(at, now))).font(style(12.0, 400.0)).color(p.muted)
        }))
}

/// Under the header's button while it is pressed: every window still running, and when the plan was last heard.
pub fn menu(s: &Host, p: &Pal) -> Option<El> {
    if !s.plan_menu {
        return None;
    }
    let bot = s.open_bot_id().and_then(|id| s.store.bots().iter().find(|b| b.id == id))?;
    let now = crate::now_ms();
    // The plan may turn out to be none while this is open: its button is gone then, and so is what to say.
    let plan = plan_for(s, bot).filter(|plan| plan.unread.is_some() || plan.current(now).next().is_some())?;
    let mut body = col()
        .key("plan-menu")
        .w(320.0)
        .padding(16.0)
        .gap(12.0)
        .radius(16.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .shadow(8.0, 24.0, p.shadow)
        .child(text(maker(bot).map_or(t!("plan_meter_title"), Maker::title)).font(style(14.0, 600.0)).color(p.text));
    for w in plan.current(now) {
        body = body.child(window_row(p, w, now));
    }
    if let Some(kind) = &plan.unread {
        let why = format!("{} {}", why_unread(kind, maker(bot).map_or("", Maker::brand)), t!("plan_meter_unread_again"));
        body = body.child(text(why).font(style(13.0, 400.0)).color(p.text).wrap());
    }
    // A plan never heard has no time it was heard at.
    if plan.at > 0 {
        body = body.child(text(t!("plan_meter_seen", time = crate::shell::day_label(plan.at, now))).font(style(12.0, 400.0)).color(p.muted));
    }
    let body = body
        .on_press(|_: &mut Host| {});
    let scrim = el().key("plan-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).on_press(|s: &mut Host| s.plan_menu = false);
    Some(scrim.child(body.anchored("plan-meter", rune::Side::Bottom, rune::Align::Start, 8.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_shows_the_plan_of_what_it_runs_on() {
        let bot = |engine: &str, model: &str| Bot { engine: Some(engine.into()), model: Some(model.into()), ..Bot::default() };
        assert_eq!(maker(&bot("codex", "gpt-5.5")), Some(Maker::ChatGpt));
        assert_eq!(maker(&bot("codezal", "opencode-go/kimi-k3")), Some(Maker::OpenCodeGo));
        assert_eq!(maker(&bot("codezal", "openrouter/moonshotai/kimi-k2")), None, "a pay-per-use key has no plan");
        assert_eq!(maker(&bot("opencode", "opencode-go/kimi-k3")), Some(Maker::OpenCodeGo));
        assert_eq!(maker(&bot("opencode", "opencode/free")), None, "only Go's models use its plan");
        assert_eq!(maker(&bot("antigravity", "")), Some(Maker::Gemini));
        assert_eq!(maker(&Bot::default()), Some(Maker::Claude));
    }

    #[test]
    fn the_ring_draws_its_share_and_an_empty_one_only_its_track() {
        assert!(ring_svg(64, "#34d399").contains("stroke-dasharray=\"32.17 50.27\""));
        assert!(!ring_svg(0, "#34d399").contains("stroke-dasharray"));
        assert!(rune::image::svg_rgba(ring_svg(64, "#34d399").as_bytes(), 54).is_ok());
    }
}
