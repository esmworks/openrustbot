//! A bot that moves to a backup account before its own is used up: from the share its owner chose, its next turn starts
//! on the first of its accounts with more than that left. A limit met in the middle of a turn stops the work half done;
//! moving between two turns does not. It is back on its own account once that one's plan starts over. When every account
//! is that far, what is left of them is used in the usual order (`turn_trouble::start_account`).
//!
//! Not knowing moves nothing: an account whose plan was not told, or whose window has started over since, is taken as
//! free.

use crate::App;
use crate::hub::ChatRow;
use crate::plan_gate::{WINDOWS, plan_of};
use crate::turn_trouble::{Resting, chain, rest_key, start_account};
use i18n::{Key, Text};
use protocol::plan::PlanUsage;

/// The percent left at which an account of several is taken last.
const NEARLY: u8 = 5;

/// The account a turn of `bot` on `model` starts on.
pub(crate) fn account(app: &App, engine: &str, bot: &protocol::Bot, model: Option<&str>, now: i64) -> String {
    pick(&app.runners.resting, engine, bot, model, now, |a| plan_of(app, engine, a, model))
}

fn pick(resting: &Resting, engine: &str, bot: &protocol::Bot, model: Option<&str>, now: i64, plan: impl Fn(&str) -> Option<PlanUsage>) -> String {
    let start = start_account(resting, engine, bot, model, now);
    let Some(left) = bot.backup_at_left.filter(|_| !bot.backup_accounts.is_empty()) else { return start };
    let free = |a: &String| !resting.is_resting(&rest_key(engine, a, model), now) && !plan(a).is_some_and(|p| spent(&p, model, left, now));
    chain(engine, bot).into_iter().find(free).unwrap_or(start)
}

/// Whether the plan of `account` is not known to be nearly used up for `model`.
pub(crate) fn has_room(app: &App, engine: &str, account: &str, model: Option<&str>, now: i64) -> bool {
    !plan_of(app, engine, account, model).is_some_and(|p| spent(&p, model, NEARLY, now))
}

/// Whether a window of the plan that holds `model` has `left` percent or less left: one every model shares, or the
/// model's own.
fn spent(plan: &PlanUsage, model: Option<&str>, left: u8, now: i64) -> bool {
    let from = 1.0 - f64::from(left) / 100.0;
    // Shares are told in hundredths, and 1 - 0.1 is a little more than 0.9 in binary.
    plan.windows.iter().filter(|w| (WINDOWS.contains(&w.kind.as_str()) || is_of(&w.kind, model)) && w.resets_at.is_some_and(|t| t > now)).any(|w| w.used.is_some_and(|u| u + 1e-9 >= from))
}

/// Whether the window `kind` is `model`'s own: it names the model (`seven_day_opus`, `model:Fable`), as the bot's model
/// does (`claude-opus-4-8`, `fable`).
fn is_of(kind: &str, model: Option<&str>) -> bool {
    let Some((named, model)) = kind.strip_prefix("model:").or_else(|| kind.strip_prefix("seven_day_")).zip(model) else { return false };
    let (named, model) = (named.to_lowercase(), model.to_lowercase());
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && *w != "claude").map(str::to_owned).collect::<Vec<_>>();
    let (named, model) = (words(&named), words(&model));
    !named.is_empty() && named.iter().all(|w| model.contains(w))
}

/// Says in the chat that the bot goes on with the account `to` and why, when it is there because its own is nearly used
/// up; gives `to` back. An agent started anew on the account it was `on` moved nowhere.
pub(crate) async fn told(app: &App, chat: &ChatRow, on: Option<String>, to: Option<String>) -> Option<String> {
    let Some(next) = to.as_deref().filter(|_| to != on) else { return to };
    let model = crate::routine_model::for_limits(app, chat).await;
    let usual = start_account(&app.runners.resting, &chat.engine, &chat.bot, model.as_deref(), crate::now_ms());
    if let Some(left) = chat.bot.backup_at_left.filter(|_| usual != next) {
        let locale = app.locale_of(&chat.owner);
        let label = crate::ai_accounts::label_of(app, next, locale).await;
        let line = Text::with(Key::AccountMovedEarly, [("bot", chat.bot.name.trim().to_owned()), ("label", label), ("left", left.to_string())]).render(locale);
        crate::turn_trouble::say(app, chat, &line).await;
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::plan::PlanWindow;

    fn used(share: f64, resets_at: i64) -> Option<PlanUsage> {
        Some(PlanUsage { windows: vec![PlanWindow { kind: "five_hour".into(), label: None, used: Some(share), resets_at: Some(resets_at) }], ..Default::default() })
    }

    #[test]
    fn a_models_own_weekly_window_moves_the_bots_on_that_model() {
        let resting = Resting::default();
        let bot = protocol::Bot { backup_accounts: vec!["b".into()], backup_at_left: Some(10), ..Default::default() };
        let window = |kind: &str, share: f64| PlanWindow { kind: kind.into(), label: None, used: Some(share), resets_at: Some(1_000) };
        let start = |model: Option<&str>, kind: &str| pick(&resting, "claude", &bot, model, 0, |a| (a != "b").then(|| PlanUsage { windows: vec![window("seven_day", 0.6), window(kind, 0.97)], ..Default::default() }));
        assert_eq!(start(Some("claude-opus-4-8"), "seven_day_opus"), "b");
        assert_eq!(start(Some("fable"), "model:Fable"), "b");
        assert_ne!(start(Some("claude-sonnet-5"), "seven_day_opus"), "b", "another model's window holds it back in nothing");
        assert_ne!(start(None, "seven_day_opus"), "b", "the model is not known");
        assert!(is_of("model:GPT-5.3-Codex-Spark", Some("gpt-5.3-codex-spark")) && !is_of("model:GPT-5.3-Codex-Spark", Some("gpt-5.3-codex")));
    }

    #[test]
    fn a_bot_leaves_its_account_at_the_share_its_owner_chose_and_comes_back_once_it_starts_over() {
        let resting = Resting::default();
        let bot = protocol::Bot { account: Some("own".into()), backup_accounts: vec!["b".into(), "c".into()], backup_at_left: Some(10), ..Default::default() };
        let start = |bot: &protocol::Bot, now: i64, own: f64, b: f64| pick(&resting, "claude", bot, None, now, |a| match a {
            "own" => used(own, 1_000),
            "b" => used(b, 1_000),
            _ => None,
        });
        assert_eq!(start(&bot, 0, 0.89, 0.0), "own");
        assert_eq!(start(&bot, 0, 0.90, 0.0), "b");
        assert_eq!(start(&bot, 0, 0.95, 0.97), "c", "an account whose plan was not told is free");
        assert_eq!(start(&bot, 1_001, 0.95, 0.0), "own", "its plan started over");
        assert_eq!(start(&protocol::Bot { backup_at_left: None, ..bot.clone() }, 0, 0.99, 0.0), "own", "no share chosen: at the limit only");
        // With every account that far, what is left of its own is used; one that rests at its limit is not.
        let two = protocol::Bot { backup_accounts: vec!["b".into()], ..bot.clone() };
        assert_eq!(start(&two, 0, 0.95, 0.95), "own");
        resting.rest("own", 1_000);
        assert_eq!(start(&two, 0, 0.99, 0.95), "b");
    }
}
