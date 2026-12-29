//! What the person's bots start by themselves: in Settings › General how much and within which limits, and on Today
//! what they did, with the button that pauses it till the next morning. The server holds them to it (`proactivity`).

use crate::panels::{self, Loaded};
use crate::settings::{card, choose, item};
use crate::shell;
use crate::text::{plural, t};
use crate::Host;
use protocol::{EditMemorySettings, MemorySettings, PROACTIVE_TURNS, ProactiveDay, ProactiveKind, ProactiveTurn, Proactivity};
use rune::{El, TextStyle, col, row, text};
use session_view::palette::Pal;

const LEVELS: [Proactivity; 3] = [Proactivity::Off, Proactivity::Remind, Proactivity::Assist];
/// What a day may cost, in US dollars; 0 is no limit.
const COSTS: [f64; 6] = [0.0, 0.5, 1.0, 2.0, 5.0, 10.0];
/// Today shows this many of what they did; the chats hold the rest.
const SHOWN: usize = 8;

fn level_word(level: Proactivity) -> &'static str {
    match level {
        Proactivity::Off => t!("proactive_off"),
        Proactivity::Remind | Proactivity::Unknown => t!("proactive_remind"),
        Proactivity::Assist => t!("proactive_assist"),
    }
}

fn level_hint(level: Proactivity) -> &'static str {
    match level {
        Proactivity::Off => t!("proactive_off_hint"),
        Proactivity::Remind | Proactivity::Unknown => t!("proactive_remind_hint"),
        Proactivity::Assist => t!("proactive_assist_hint"),
    }
}

fn cost_word(usd: f64) -> String {
    if usd == 0.0 { t!("proactive_cost_none").to_owned() } else { format!("${usd:.2}") }
}

/// The choices of a list with `now` among them, as a limit set elsewhere may be none that is offered.
fn with_now(now: f64) -> Vec<f64> {
    let mut all = COSTS.to_vec();
    if !all.contains(&now) {
        all.push(now);
        all.sort_by(f64::total_cmp);
    }
    all
}

/// None until the setting is read. A server that keeps no level has only the assistant's switch.
pub(crate) fn settings_card(s: &Host, p: &Pal) -> Option<El> {
    let memory = s.settings.memory.as_ref()?;
    let Some(level) = memory.proactivity else { return crate::work_finder::settings_card(s, p) };
    let labels: Vec<String> = LEVELS.iter().map(|l| level_word(*l).to_owned()).collect();
    let mut lines = vec![item(
        p,
        "proactive-level",
        None,
        t!("proactive_level"),
        Some(level_hint(level).into()),
        vec![choose(s, p, "proactive-level-select", t!("proactive_level"), &labels, level_word(level), |s, chosen| {
            if let Some(level) = LEVELS.into_iter().find(|l| level_word(*l) == chosen) {
                s.save_memory(EditMemorySettings { proactivity: Some(level), timezone: client::today::local_zone(), ..Default::default() });
            }
        })],
    )];
    if level != Proactivity::Off {
        lines.push(turns_line(s, p, memory));
        lines.push(cost_line(s, p, memory));
        lines.push(crate::memory_settings::loose_ends_line(p, memory));
        lines.extend(crate::memory_settings::reminder_hours(s, p, memory));
    }
    Some(card(p, "proactive-card", Some(t!("proactive_title")), None, lines))
}

fn turns_line(s: &Host, p: &Pal, memory: &MemorySettings) -> El {
    let now = memory.proactive_turns.unwrap_or(20);
    let mut all = PROACTIVE_TURNS.to_vec();
    if !all.contains(&now) {
        all.push(now);
        all.sort_unstable();
    }
    let labels: Vec<String> = all.iter().map(u32::to_string).collect();
    let control = choose(s, p, "proactive-turns-select", t!("proactive_turns"), &labels, &now.to_string(), |s, chosen| {
        if let Ok(n) = chosen.parse() {
            s.save_memory(EditMemorySettings { proactive_turns: Some(n), ..Default::default() });
        }
    });
    item(p, "proactive-turns", None, t!("proactive_turns"), Some(t!("proactive_turns_hint").into()), vec![control])
}

fn cost_line(s: &Host, p: &Pal, memory: &MemorySettings) -> El {
    let now = memory.proactive_usd.unwrap_or(0.0);
    let all = with_now(now);
    let labels: Vec<String> = all.iter().map(|c| cost_word(*c)).collect();
    let control = choose(s, p, "proactive-cost-select", t!("proactive_cost"), &labels, &cost_word(now), move |s, chosen| {
        if let Some(usd) = all.iter().find(|c| cost_word(**c) == chosen) {
            s.save_memory(EditMemorySettings { proactive_usd: Some(*usd), ..Default::default() });
        }
    });
    item(p, "proactive-cost", None, t!("proactive_cost"), Some(t!("proactive_cost_hint").into()), vec![control])
}

fn kind_word(kind: ProactiveKind) -> &'static str {
    match kind {
        ProactiveKind::Reminder => t!("proactive_did_reminder"),
        ProactiveKind::FollowUp | ProactiveKind::Unknown => t!("proactive_did_follow_up"),
        ProactiveKind::Goal => t!("proactive_did_goal"),
        ProactiveKind::Look => t!("proactive_did_look"),
    }
}

/// How the day stands: the turns, their cost, the chats looked over, and what waits.
fn stands(d: &ProactiveDay) -> String {
    let mut out = vec![t!("proactive_used", turns = d.turns, max = d.turns_max)];
    if d.cost_usd > 0.0 || d.cost_max_usd.is_some() {
        out.push(match d.cost_max_usd {
            Some(max) => t!("proactive_spent_of", usd = format!("${:.2}", d.cost_usd), max = format!("${max:.2}")),
            None => t!("proactive_spent", usd = format!("${:.2}", d.cost_usd)),
        });
    }
    if d.looks > 0 {
        out.push(plural!("proactive_looks", d.looks));
    }
    if d.held > 0 {
        out.push(plural!("proactive_held", d.held));
    }
    out.join(" · ")
}

/// The section on Today; none while there is nothing to say.
pub(crate) fn section(s: &Host, p: &Pal, d: &ProactiveDay) -> Option<El> {
    if d.did.is_empty() && d.looks == 0 && d.held == 0 && d.paused_until.is_none() {
        return None;
    }
    let paused = d.paused_until.is_some();
    let said = match d.paused_until {
        Some(until) => t!("proactive_paused", when = shell::next_when(until, s.now_ms)),
        None => stands(d),
    };
    let mut head = panels::line("proactive-stands".into()).child(row().key("proactive-words").grow(1.0).min_w(0.0).child(text(said).font(TextStyle::new(14.0, 400.0)).color(p.muted).wrap()));
    // Switched off, only what was done before is left to show.
    if d.level != Proactivity::Off {
        let words = if paused { t!("proactive_go_on") } else { t!("proactive_pause") };
        head = head.child(
            session_view::dock::button(p, "proactive-pause", words, session_view::dock::Variant::Ghost, None, true).on_press(move |s: &mut Host| s.pause_proactive(!paused)),
        );
    }
    let mut b = col().key("today-proactive").w_full().px(16.0).py(8.0).radius(16.0).fill(shell::soft(p)).child(head);
    for (i, t) in d.did.iter().take(SHOWN).enumerate() {
        b = b.child(did(s, p, i, t));
    }
    if let Some(more) = d.did.len().checked_sub(SHOWN).filter(|n| *n > 0) {
        b = b.child(panels::line("proactive-more".into()).child(panels::faint(p, plural!("proactive_more", more))));
    }
    Some(b)
}

fn did(s: &Host, p: &Pal, i: usize, t: &ProactiveTurn) -> El {
    let bot = crate::today::bot_name(s, &t.bot);
    let kind = kind_word(t.kind);
    let (first, kind) = if t.what.is_empty() { (kind.to_owned(), None) } else { (t.what.clone(), Some(kind)) };
    let at = rune::LocalTime::at(t.at);
    let second = kind.into_iter().map(str::to_owned).chain([bot, format!("{:02}:{:02}", at.hour, at.minute)]).collect::<Vec<_>>().join(" · ");
    let line = match &t.chat {
        Some(chat) => crate::today::opens(format!("proactive-{i}"), chat.clone(), p),
        None => panels::line(format!("proactive-{i}")),
    };
    line.child(crate::today::words(p, first, Some(second), false))
}

impl Host {
    /// Pauses what bots start by themselves till the next morning, or lets it go on.
    fn pause_proactive(&self, paused: bool) {
        let api = self.api.clone();
        let since = crate::today::midnight(self.now_ms);
        let zone = client::today::local_zone();
        self.job(async move {
            api.edit_memory_settings(&EditMemorySettings { proactive_paused: Some(paused), timezone: zone.clone(), ..Default::default() }).await?;
            Ok(Loaded::Today(api.today(since, zone.as_deref()).await?))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_set_elsewhere_stays_among_the_choices() {
        assert_eq!(with_now(1.0), COSTS);
        assert_eq!(with_now(3.0), [0.0, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0]);
    }

    #[test]
    fn a_day_says_only_what_there_is_to_say() {
        let day = ProactiveDay { turns: 3, turns_max: 20, ..Default::default() };
        assert_eq!(stands(&day).split(" · ").count(), 1);
        let full = ProactiveDay { cost_usd: 0.2, cost_max_usd: Some(1.0), looks: 2, held: 1, ..day };
        assert_eq!(stands(&full).split(" · ").count(), 4);
    }
}
