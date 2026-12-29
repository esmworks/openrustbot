//! Where a bot goes on when none of its accounts can answer, on its page: a list tried from the top, each a model of a
//! connection and, where that has several, the account it runs on. Each change is kept as it is made.

use crate::bot_models::{MODEL_W, SOURCE_W, list, model_list, row_of};
use crate::botpage::round;
use crate::defaults::{has_default, models_of};
use crate::models::connections;
use crate::panels::Loaded;
use crate::settings::{card, empty, item};
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};
use protocol::{DEFAULT_ACCOUNT, FALLBACKS_MAX, FallbackTarget, Fallbacks};
use rune::{El, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for a bot of someone else's, and on a server that has no such list.
    list: Option<Fallbacks>,
    /// The connection picked for a new line, while its model is still to be picked.
    adding: Option<String>,
    /// Counts the changes sent, so that an answer to an earlier one does not undo a later one on the screen.
    sent: u32,
}

/// The connection a target's model is of, and the model as that connection lists it.
fn source_of(t: &FallbackTarget) -> (&str, &str) {
    let model = t.model.as_deref().unwrap_or_default();
    if t.engine == "codezal" { model.split_once('/').unwrap_or((model, "")) } else { (&t.engine, model) }
}

/// The target a pick of `model` from `source` makes: an agent's by its engine, a provider's by the engine that runs it.
fn target(source: &str, model: &str) -> FallbackTarget {
    let named = |m: String| Some(m).filter(|m| !m.is_empty());
    if has_default(source) {
        FallbackTarget { engine: source.into(), model: named(model.into()), account: None }
    } else {
        FallbackTarget { engine: "codezal".into(), model: named(format!("{source}/{model}")), account: None }
    }
}

/// In a few words, for the row on the bot's page; none where there is nothing to show.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let list = s.bot_rules.fallbacks.list.as_ref().filter(|_| s.bot_rules.fallbacks.bot == bot)?;
    Some(if list.targets.is_empty() { t!("fallbacks_none_row").to_owned() } else { plural!("fallbacks_some", list.targets.len()) })
}

/// The bot's page of it.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let d = &s.bot_rules.fallbacks;
    let targets = &d.list.as_ref().filter(|_| d.bot == bot)?.targets;
    let mut rows: Vec<El> = targets.iter().enumerate().map(|(i, t)| line(s, p, i, t)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "fallbacks-empty", t!("fallbacks_empty")));
    }
    rows.push(if targets.len() < FALLBACKS_MAX { add_row(s, p) } else { empty(p, "fallbacks-full", t!("fallbacks_full")) });
    Some(vec![card(p, "fallbacks-card", None, None, rows)])
}

fn line(s: &Host, p: &Pal, i: usize, t: &FallbackTarget) -> El {
    let (source, model) = source_of(t);
    let from = connections(s, source).into_iter().find(|(id, _)| id == source).map_or_else(|| source.to_owned(), |(_, n)| n);
    let known = models_of(s, source).into_iter().flatten().find(|(id, _)| id == model).map(|(_, n)| n);
    let what = known.unwrap_or_else(|| if model.is_empty() { t!("models_default").to_owned() } else { model.to_owned() });
    let mut controls: Vec<El> = accounts(s, p, i, t).into_iter().collect();
    if i > 0 {
        controls.push(round(p, &format!("fallback-up-{i}"), &shell::ARROW_UP, t!("fallbacks_up")).on_press(move |s: &mut Host| {
            s.change_fallbacks(|l| {
                if i < l.len() {
                    l.swap(i, i - 1);
                }
            });
        }));
    }
    controls.push(button(p, &format!("fallback-remove-{i}"), t!("fallbacks_remove"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
        s.change_fallbacks(|l| {
            if i < l.len() {
                l.remove(i);
            }
        });
    }));
    item(p, &format!("fallback-{i}"), None, format!("{}. {what}", i + 1), Some(from), controls)
}

/// The account a line runs on; none to pick while its service has only the server's own sign-in.
fn accounts(s: &Host, p: &Pal, i: usize, t: &FallbackTarget) -> Option<El> {
    let all = crate::accounts::accounts_for(s.settings.accounts.list.as_ref()?, Some(&t.engine));
    if all.is_empty() && t.account.as_deref().is_none_or(|a| a == DEFAULT_ACCOUNT) {
        return None;
    }
    let any = t!("fallbacks_any_account");
    let now = match &t.account {
        None => any.to_owned(),
        Some(a) => all.iter().find(|(id, _)| id == a).map_or_else(|| t!("fallbacks_account_gone").to_owned(), |(_, n)| n.clone()),
    };
    let names = std::iter::once(any.to_owned()).chain(all.iter().map(|(_, n)| n.clone())).collect();
    Some(list(s, p, format!("fallback-account-{i}"), MODEL_W, t!("fallbacks_account"), names, Some(now), None, None, move |s, chosen| {
        let account = all.iter().find(|(_, n)| n == chosen).map(|(id, _)| id.clone());
        s.change_fallbacks(|l| {
            if let Some(t) = l.get_mut(i) {
                t.account = account;
            }
        });
    }))
}

/// A connection, then one of its models, which adds the line.
fn add_row(s: &Host, p: &Pal) -> El {
    let adding = s.bot_rules.fallbacks.adding.as_deref();
    let all = connections(s, "");
    let now = all.iter().find(|(id, _)| Some(id.as_str()) == adding).map(|(_, n)| n.clone());
    let names = all.into_iter().map(|(_, n)| n).collect();
    let mut lists = vec![list(s, p, "fallback-from".into(), SOURCE_W, t!("bot_models_connection"), names, now, Some(t!("fallbacks_from")), None, |s, chosen| {
        let Some((source, _)) = connections(s, "").into_iter().find(|(_, n)| n == chosen) else { return };
        s.read_models(&source);
        s.bot_rules.fallbacks.adding = Some(source);
    })];
    if let Some(source) = adding {
        lists.push(model_list(s, p, "fallback-model".into(), t!("bot_models_model"), source, None, |s, source, model| {
            s.bot_rules.fallbacks.adding = None;
            let new = target(source, model);
            s.change_fallbacks(|l| {
                if !l.contains(&new) {
                    l.push(new);
                }
            });
        }));
    }
    row_of("fallback-add".into(), None, text(t!("fallbacks_add").to_owned()).color(p.text).truncate().min_w(0.0), lists)
}

impl Host {
    /// The list of the bot whose page opens; its owner alone gets an answer, and a server from before it has none.
    pub(crate) fn load_fallbacks(&mut self, bot: &str) {
        self.bot_rules.fallbacks = Page { bot: bot.to_owned(), ..Default::default() };
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.fallbacks(&bot).await.ok().map(|list| Incoming::Fallbacks(bot, 0, list)) });
    }

    fn change_fallbacks(&mut self, change: impl FnOnce(&mut Vec<FallbackTarget>)) {
        let d = &mut self.bot_rules.fallbacks;
        let Some(list) = &mut d.list else { return };
        let before = list.clone();
        change(&mut list.targets);
        if *list == before {
            return;
        }
        d.sent += 1;
        let (api, bot, list, sent) = (self.api.clone(), d.bot.clone(), list.clone(), d.sent);
        self.spawn(async move {
            Some(match api.set_fallbacks(&bot, &list).await {
                Ok(list) => Incoming::Fallbacks(bot, sent, list),
                // A change the server did not take is taken back on the screen.
                Err(e) => Incoming::FallbacksRefused(bot, sent, before, Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }

    pub(crate) fn fallbacks_read(&mut self, bot: &str, sent: u32, read: Fallbacks) {
        let d = &mut self.bot_rules.fallbacks;
        // An answer that comes after another bot's page opened, or after a later change, is of no use.
        if d.bot != bot || d.sent != sent {
            return;
        }
        let sources: Vec<String> = read.targets.iter().map(|t| source_of(t).0.to_owned()).collect();
        d.list = Some(read);
        for source in sources {
            self.read_models(&source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_and_the_line_it_makes_name_the_same_model() {
        for (source, model, engine, kept) in [("claude", "opus", "claude", Some("opus")), ("opencode", "", "opencode", None), ("openrouter", "z-ai/glm-5", "codezal", Some("openrouter/z-ai/glm-5"))] {
            let made = target(source, model);
            assert_eq!((made.engine.as_str(), made.model.as_deref()), (engine, kept));
            assert_eq!(source_of(&made), (source, model));
        }
    }
}
