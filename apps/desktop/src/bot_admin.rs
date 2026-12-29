//! What a bot of a manager's may see and do of the server's own running, on its page: the rights it has, and until when
//! they stand. Each change is kept as it is made. The page is there only while the server has the feature on
//! (Settings › Features) and the person looks after it.

use crate::panels::{Loaded, faint};
use crate::routine::when_words;
use crate::settings::{card, choose, item};
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};
use protocol::{ADMIN_DAYS, AdminRight, BotAdmin, SetBotAdmin};
use rune::{El, row};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for a bot of someone else's, and on a server that has no such rights.
    now: Option<BotAdmin>,
    /// Counts the changes sent, so that an answer to an earlier one does not undo a later one on the screen.
    sent: u32,
    /// Whether all of what it did is shown.
    all: bool,
}

/// How many of its last calls show before all are asked for.
const FIRST: usize = 6;

fn words(right: AdminRight) -> (&'static str, &'static str, &'static str) {
    match right {
        AdminRight::Health | AdminRight::Unknown => ("health", t!("bot_admin_health"), t!("bot_admin_health_hint")),
        AdminRight::Usage => ("usage", t!("bot_admin_usage"), t!("bot_admin_usage_hint")),
        AdminRight::People => ("people", t!("bot_admin_people"), t!("bot_admin_people_hint")),
        AdminRight::Repair => ("repair", t!("bot_admin_repair"), t!("bot_admin_repair_hint")),
        AdminRight::Limits => ("limits", t!("bot_admin_limits"), t!("bot_admin_limits_hint")),
    }
}

fn read<'a>(s: &'a Host, bot: &str) -> Option<&'a BotAdmin> {
    s.bot_rules.admin.now.as_ref().filter(|n| n.offered && s.bot_rules.admin.bot == bot)
}

/// In a few words, for the row on the bot's page; none where there is nothing to give.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let now = read(s, bot)?;
    Some(if now.rights.is_empty() { t!("bot_admin_none_row").to_owned() } else { plural!("bot_admin_some", now.rights.len()) })
}

/// The bot's page of it.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let now = read(s, bot)?;
    let rights = AdminRight::ALL.into_iter().map(|r| right(p, now, r)).collect();
    let mut out = vec![card(p, "bot-admin-rights", None, None, rights)];
    if !now.rights.is_empty() {
        out.push(card(p, "bot-admin-until-card", None, None, vec![until(s, p, now)]));
    }
    if !now.recent.is_empty() {
        out.push(card(p, "bot-admin-did", Some(t!("bot_admin_did")), None, did(s, p, now)));
    } else if !now.rights.is_empty() {
        out.push(faint(p, t!("bot_admin_unused")));
    }
    Some(out)
}

fn right(p: &Pal, now: &BotAdmin, right: AdminRight) -> El {
    let (key, name, hint) = words(right);
    let on = now.rights.contains(&right);
    let toggle = row()
        .key(format!("bot-admin-{key}-toggle"))
        .role("switch")
        .label(name.to_owned())
        .child(shell::switch(p, &format!("bot-admin-{key}-switch"), on))
        .on_press(move |s: &mut Host| {
            s.change_bot_admin(None, |rights| {
                if on { rights.retain(|r| *r != right) } else { rights.push(right) }
            });
        });
    item(p, &format!("bot-admin-{key}"), None, name, Some(hint.into()), vec![toggle])
}

/// What an operation of the bot's is called here; one of a later server by its own name.
fn did_words(op: &str) -> Option<&'static str> {
    Some(match op {
        "health" => t!("bot_admin_did_health"),
        "problems" => t!("bot_admin_did_problems"),
        "usage" => t!("bot_admin_did_usage"),
        "people" => t!("bot_admin_did_people"),
        "access_log" => t!("bot_admin_did_access_log"),
        "repair" => t!("bot_admin_did_repair"),
        "problem_done" => t!("bot_admin_did_problem_done"),
        "limit" => t!("bot_admin_did_limit"),
        _ => return None,
    })
}

/// What it did last, the first few until all are asked for.
fn did(s: &Host, p: &Pal, now: &BotAdmin) -> Vec<El> {
    let shown = if s.bot_rules.admin.all { now.recent.len() } else { FIRST };
    let mut rows: Vec<El> = now.recent.iter().take(shown).map(|a| {
        let what = a.what.as_deref().unwrap_or_default();
        let (op, given) = what.split_once([',', ' ']).map_or((what, ""), |(op, given)| (op, given.trim()));
        let answered = match a.how.as_str() {
            "answer" => t!("bot_admin_did_yes"),
            "refused" => t!("bot_admin_did_no"),
            _ => "",
        };
        let hint = [when_words(a.at).as_str(), answered, given].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        item(p, &format!("bot-admin-did-{}", a.id), None, did_words(op).unwrap_or(op), Some(hint), vec![])
    }).collect();
    if now.recent.len() > shown {
        rows.push(crate::routine_settings::small_button(p, "bot-admin-did-all", t!("bot_admin_did_all"), &shell::HISTORY, true).on_press(|s: &mut Host| s.bot_rules.admin.all = true));
    }
    rows
}

fn until(s: &Host, p: &Pal, now: &BotAdmin) -> El {
    let none = t!("bot_admin_until_none").to_owned();
    let standing = now.expires_at.map(|at| t!("bot_admin_until_set", when = when_words(at)));
    let offered: Vec<(String, u32)> = std::iter::once((none.clone(), 0)).chain(ADMIN_DAYS.iter().map(|d| (plural!("bot_admin_days", *d), *d))).collect();
    let labels: Vec<String> = standing.iter().cloned().chain(offered.iter().map(|(l, _)| l.clone())).collect();
    let control = choose(s, p, "bot-admin-until-select", t!("bot_admin_until"), &labels, standing.as_ref().unwrap_or(&none), move |s, chosen| {
        if let Some((_, days)) = offered.iter().find(|(l, _)| l == chosen) {
            s.change_bot_admin(Some(*days), |_| {});
        }
    });
    item(p, "bot-admin-until", None, t!("bot_admin_until"), None, vec![control])
}

impl Host {
    /// The rights of the bot whose page opens; its owner alone gets an answer, and an earlier server has none.
    pub(crate) fn load_bot_admin(&mut self, bot: &str) {
        self.bot_rules.admin = Page { bot: bot.to_owned(), ..Default::default() };
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.bot_admin(&bot).await.ok().map(|now| Incoming::BotAdmin(bot, 0, now, None)) });
    }

    fn change_bot_admin(&mut self, days: Option<u32>, change: impl FnOnce(&mut Vec<AdminRight>)) {
        let d = &mut self.bot_rules.admin;
        let Some(now) = &mut d.now else { return };
        let before = now.clone();
        change(&mut now.rights);
        d.sent += 1;
        let (api, bot, sent) = (self.api.clone(), d.bot.clone(), d.sent);
        let set = SetBotAdmin { rights: now.rights.clone(), days };
        self.spawn(async move {
            Some(match api.set_bot_admin(&bot, &set).await {
                Ok(now) => Incoming::BotAdmin(bot, sent, now, None),
                // A change the server did not take is taken back on the screen.
                Err(e) => Incoming::BotAdmin(bot, sent, before, Some(Loaded::Failed(t!("ui_failed", error = format!("{e:#}"))))),
            })
        });
    }

    pub(crate) fn bot_admin_read(&mut self, bot: &str, sent: u32, now: BotAdmin) {
        let d = &mut self.bot_rules.admin;
        // An answer that comes after another bot's page opened, or after a later change, is of no use.
        if d.bot == bot && d.sent == sent {
            d.now = Some(now);
        }
    }
}
