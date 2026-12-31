//! The models of the person's bots on one page, in Settings › Providers: each bot with its connection, its model and
//! its effort, saved as soon as each is picked, and a row that gives several of them the same. Without it, trying a
//! new model or leaving a plan that ran out means opening the bots one after another.
//!
//! The pickers save as the model menu of a chat does ([`crate::models`]), so a bot changed here and one changed there
//! end up the same.

use crate::defaults::{has_default, models_of};
use crate::models::{change_for, connection_of, connections, effort_names, efforts_of, label};
use crate::panels::Loaded;
use crate::settings::card;
use crate::text::{plural, t};
use crate::ui::{Ask, YesFor};
use crate::{Host, shell, ui};
use protocol::{Bot, UpdateBot};
use rune::{El, Tx, col, row, spacer, text};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::collections::HashMap;

/// The widths of a row's three lists, and what its name keeps before they go to a line of their own.
pub(crate) const SOURCE_W: f32 = 140.0;
pub(crate) const MODEL_W: f32 = 220.0;
const EFFORT_W: f32 = 120.0;
const NAME_W: f32 = 150.0;

#[derive(Default)]
pub struct BotModels {
    /// The open list, by its key.
    pub(crate) open: Option<String>,
    /// The connection picked for a bot, by the bot's id, while its model is still to be picked.
    picking: HashMap<String, String>,
    together: Together,
}

/// What the first row gives every bot.
#[derive(Default, Clone, Debug, PartialEq)]
struct Together {
    /// Empty: each bot keeps its connection and model.
    source: String,
    /// None while it is still to be picked.
    model: Option<String>,
    /// Empty: each bot keeps its effort.
    effort: String,
}

impl Together {
    /// Whether it says something to give.
    fn whole(&self) -> bool {
        if self.source.is_empty() { !self.effort.is_empty() } else { self.model.is_some() }
    }

    /// What each of `bots` is changed by, those it changes nothing for left out. `takes` gives the efforts a model
    /// takes, when they are known: an effort is not given to a model that does not take it.
    fn changes(&self, bots: &[Bot], takes: impl Fn(&Bot) -> Option<Vec<String>>) -> Vec<(Bot, UpdateBot)> {
        let changed = |bot: &Bot| {
            let takes = takes(bot);
            let model = self.model.as_deref().filter(|_| !self.source.is_empty());
            let mut change = model.and_then(|m| change_for(bot, &self.source, m, takes.as_deref())).unwrap_or_default();
            let effort = self.effort.as_str();
            if !effort.is_empty() && bot.effort.as_deref() != Some(effort) && takes.is_none_or(|t| t.iter().any(|e| e == effort)) {
                change.effort = Some(effort.to_owned());
            }
            change
        };
        bots.iter().map(|b| (b.clone(), changed(b))).filter(|(_, change)| *change != UpdateBot::default()).collect()
    }
}

/// The bots the person may change here: their own, but the archived ones, which do nothing.
fn bots(s: &Host) -> Vec<Bot> {
    s.store.bots().iter().filter(|b| s.is_mine(b) && b.archived != Some(true)).cloned().collect()
}

/// The efforts a source's model takes, once its list is read.
fn takes_of(s: &Host, source: &str, model: &str) -> Option<Vec<String>> {
    s.model_lists.get(source)?.as_ref()?.models.iter().find(|m| m.id == model)?.efforts.clone()
}

/// The card; none for a person with no bot of their own.
pub(crate) fn cards(s: &Host, p: &Pal) -> Vec<El> {
    let bots = bots(s);
    if bots.is_empty() {
        return vec![];
    }
    let mut rows = vec![];
    if bots.len() > 1 {
        rows.push(together_row(s, p));
    }
    rows.extend(bots.iter().map(|b| bot_row(s, p, b)));
    vec![card(p, "bot-models", Some(t!("bot_models_title")), Some(t!("bot_models_hint").into()), rows)]
}

pub(crate) fn row_of(key: String, lead: Option<El>, words: El, lists: Vec<El>) -> El {
    let head = row().key("head").grow(1.0).flex_basis(NAME_W).min_w(0.0).gap(12.0).center_y().children(lead).child(words);
    row().key(key).w_full().min_h(56.0).px(16.0).py(8.0).gap(8.0).center_y().flex_wrap().child(head).children(lists)
}

fn bot_row(s: &Host, p: &Pal, bot: &Bot) -> El {
    let state = &s.settings.defaults.bots;
    let saved = connection_of(bot);
    let picking = state.picking.get(&bot.id);
    let source = picking.unwrap_or(&saved).clone();
    let id = bot.id.clone();
    let of_bot = |what: &str| t!("bot_models_of", what = what, bot = bot.name);

    let all = connections(s, &saved);
    let source_name = all.iter().find(|(id, _)| *id == source).map_or_else(|| source.clone(), |(_, n)| n.clone());
    let names: Vec<String> = all.into_iter().map(|(_, n)| n).collect();
    let (bot_id, current) = (id.clone(), saved.clone());
    let mut lists = vec![list(s, p, format!("bot-models-source-{id}"), SOURCE_W, &of_bot(t!("bot_models_connection")), names, Some(source_name), None, None, move |s, chosen| {
        if let Some((source, _)) = connections(s, &current).into_iter().find(|(_, n)| n == chosen) {
            s.pick_bot_source(&bot_id, source);
        }
    })];

    let now = picking.is_none().then(|| label(s, bot));
    let bot_id = id.clone();
    lists.push(model_list(s, p, format!("bot-models-model-{id}"), &of_bot(t!("bot_models_model")), &source, now, move |s, source, model| {
        s.pick_bot_model(&bot_id, source, model);
    }));

    let takes = if picking.is_none() { efforts_of(s, bot) } else { vec![] };
    if !takes.is_empty() {
        let offered: Vec<(&str, &str)> = effort_names().into_iter().filter(|(e, _)| takes.iter().any(|t| t == e)).collect();
        // A bot that names no effort runs at medium (the server's default), or at the first its model takes.
        let named = |effort: &str| offered.iter().find(|(e, _)| *e == effort).map(|(_, n)| (*n).to_owned());
        let now = bot.effort.as_deref().and_then(named).or_else(|| named("medium")).or_else(|| offered.first().map(|(_, n)| (*n).to_owned()));
        let names = offered.iter().map(|(_, n)| (*n).to_owned()).collect();
        let bot_id = id.clone();
        lists.push(list(s, p, format!("bot-models-effort-{id}"), EFFORT_W, &of_bot(t!("models_effort")), names, now, None, None, move |s, chosen| {
            if let Some((effort, _)) = effort_names().into_iter().find(|(_, n)| *n == chosen) {
                s.pick_bot_effort(&bot_id, effort);
            }
        }));
    }
    row_of(format!("bot-models-{id}"), Some(shell::avatar(bot, 28.0)), text(bot.name.clone()).color(p.text).truncate().min_w(0.0), lists)
}

/// The row that gives every bot the same, once the button is pressed: picking alone changes nothing, as one press
/// too many would change them all.
fn together_row(s: &Host, p: &Pal) -> El {
    let d = &s.settings.defaults.bots.together;
    let keeps = t!("bot_models_keeps");
    let all = || std::iter::once((String::new(), t!("bot_models_keeps").to_owned()));
    let sources: Vec<(String, String)> = all().chain(connections(s, "")).collect();
    let now = sources.iter().find(|(id, _)| *id == d.source).map(|(_, n)| n.clone());
    let names = sources.into_iter().map(|(_, n)| n).collect();
    let mut lists = vec![list(s, p, "bot-models-source".into(), SOURCE_W, t!("bot_models_connection"), names, now, None, None, |s, chosen| {
        let source = connections(s, "").into_iter().find(|(_, n)| n == chosen).map_or_else(String::new, |(id, _)| id);
        s.read_models(&source);
        let model = has_default(&source).then(String::new);
        let d = &mut s.settings.defaults.bots.together;
        (d.source, d.model) = (source, model);
    })];
    if !d.source.is_empty() {
        let now = d.model.as_ref().map(|id| models_of(s, &d.source).into_iter().flatten().find(|(m, _)| m == id).map_or_else(|| id.clone(), |(_, n)| n));
        lists.push(model_list(s, p, "bot-models-model".into(), t!("bot_models_model"), &d.source, now, |s, _, model| s.settings.defaults.bots.together.model = Some(model.to_owned())));
    }
    let takes = d.model.as_deref().and_then(|m| takes_of(s, &d.source, m));
    let offered = effort_names().into_iter().filter(|(e, _)| takes.as_ref().is_none_or(|t| t.iter().any(|x| x == e)));
    let mut names = vec![keeps.to_owned()];
    names.extend(offered.map(|(_, n)| n.to_owned()));
    let now = effort_names().into_iter().find(|(e, _)| *e == d.effort).map_or(keeps, |(_, n)| n);
    if names.len() > 1 {
        lists.push(list(s, p, "bot-models-effort".into(), EFFORT_W, t!("models_effort"), names, Some(now.to_owned()), None, None, |s, chosen| {
            s.settings.defaults.bots.together.effort = effort_names().into_iter().find(|(_, n)| *n == chosen).map_or_else(String::new, |(e, _)| e.to_owned());
        }));
    }
    let words = text(t!("bot_models_all").to_owned()).color(p.text).truncate().min_w(0.0);
    let picks = row_of("bot-models-all".into(), None, words, lists);
    if !d.whole() {
        return picks;
    }
    let give = button(p, "bot-models-give", t!("bot_models_give"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.ask_to_give_bots_a_model());
    col().key("bot-models-together").w_full().child(picks).child(row().key("give").w_full().px(16.0).pb(12.0).child(spacer()).child(give))
}

/// The models of `source`, `now` the one shown; `pick` is given the source and the model picked.
pub(crate) fn model_list(s: &Host, p: &Pal, key: String, label: &str, source: &str, now: Option<String>, pick: impl Fn(&mut Host, &str, &str) + Clone + 'static) -> El {
    let models = models_of(s, source);
    let waiting = if models.is_none() { t!("defaults_loading") } else { t!("defaults_pick_model") };
    let names: Vec<String> = models.into_iter().flatten().map(|(_, n)| n).collect();
    let (read, source) = (source.to_owned(), source.to_owned());
    list(s, p, key, MODEL_W, label, names, now, Some(waiting), Some(read), move |s, chosen| {
        let Some((id, _)) = models_of(s, &source).into_iter().flatten().find(|(_, n)| n == chosen) else { return };
        pick(s, &source, &id);
    })
}

/// A list of a row. `read` names the connection whose models it shows, asked for when it opens and they are not known,
/// as for a bot moved to another connection elsewhere.
#[allow(clippy::too_many_arguments)]
pub(crate) fn list(
    s: &Host,
    p: &Pal,
    key: String,
    width: f32,
    label: &str,
    options: Vec<String>,
    now: Option<String>,
    placeholder: Option<&str>,
    read: Option<String>,
    pick: impl Fn(&mut Host, &str) + Clone + 'static,
) -> El {
    let open = s.settings.defaults.bots.open.as_ref() == Some(&key);
    let models = read.is_some();
    let mut select = Select::new(key.clone(), &options)
        .label(label)
        .current(now.as_deref())
        .appearance(SelectAppearance::Field)
        .width(width)
        .menu_min_width(width)
        .open(open)
        .on_toggle(move |s: &mut Host| {
            if let Some(source) = &read {
                s.read_models(source);
            }
            let open = &mut s.settings.defaults.bots.open;
            *open = if open.as_ref() == Some(&key) { None } else { Some(key.clone()) };
        })
        .on_close(|s: &mut Host| s.settings.defaults.bots.open = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.settings.defaults.bots.open = None;
            pick(s, chosen);
        });
    // Only the models' lists are read; a connection or an account is told apart by its whole name.
    if models {
        select = crate::model_names::fitted(select, width, &options, now.as_deref());
    }
    if let Some(words) = placeholder {
        select = select.placeholder(words);
    }
    let mut trigger = rune::el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}

impl Host {
    /// Reads the model lists the bots' rows name.
    pub(crate) fn load_bot_models(&mut self) {
        self.settings.defaults.bots = BotModels::default();
        for bot in bots(self) {
            self.read_models(&connection_of(&bot));
        }
    }

    /// A connection picked for a bot: one with a default model of its own is saved at once, a provider waits for its
    /// model.
    fn pick_bot_source(&mut self, bot: &str, source: String) {
        self.settings.defaults.bots.picking.remove(bot);
        if self.store.bots().iter().any(|b| b.id == bot && connection_of(b) == source) {
            return;
        }
        self.read_models(&source);
        if has_default(&source) {
            self.pick_bot_model(bot, &source, "");
        } else {
            self.settings.defaults.bots.picking.insert(bot.to_owned(), source);
        }
    }

    fn pick_bot_model(&mut self, bot: &str, source: &str, model: &str) {
        self.settings.defaults.bots.picking.remove(bot);
        let Some(bot) = self.store.bots().iter().find(|b| b.id == bot).cloned() else { return };
        self.save_model(bot, source, model);
    }

    fn pick_bot_effort(&mut self, bot: &str, effort: &str) {
        let Some(bot) = self.store.bots().iter().find(|b| b.id == bot && b.effort.as_deref() != Some(effort)).cloned() else { return };
        let change = UpdateBot { effort: Some(effort.to_owned()), ..Default::default() };
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&bot.id, &change).await?)) });
    }

    /// The changes the first row makes, for the bots as they are now.
    fn changes_together(&self) -> Vec<(Bot, UpdateBot)> {
        let d = &self.settings.defaults.bots.together;
        let takes = |b: &Bot| match &d.model {
            Some(model) => takes_of(self, &d.source, model),
            None => Some(efforts_of(self, b)),
        };
        d.changes(&bots(self), takes)
    }

    fn ask_to_give_bots_a_model(&mut self) {
        let changes = self.changes_together();
        if changes.is_empty() {
            self.say(t!("bot_models_same_already"), None);
            return;
        }
        let names = changes.iter().map(|(b, _)| b.name.as_str()).collect::<Vec<_>>().join(", ");
        let moves = changes.iter().any(|(_, c)| c.engine.is_some());
        self.asking = Some(Ask::Yes {
            title: plural!("bot_models_give_title", changes.len()),
            words: if moves { t!("bot_models_give_words_moves", bots = names) } else { t!("bot_models_give_words", bots = names) },
            yes: t!("bot_models_give"),
            then: YesFor::GiveBotsAModel,
        });
    }

    /// Changes the bots one after another, and says at the end how many changed and why any did not: one bot the
    /// server refuses, as one that asks before its steps on an engine that cannot ask, does not keep the others back.
    pub(crate) fn give_bots_a_model(&mut self) {
        let changes = self.changes_together();
        let state = &mut self.settings.defaults.bots;
        state.together = Together::default();
        state.picking.clear();
        let api = self.api.clone();
        self.act(async move {
            let (mut done, mut failed) = (0usize, vec![]);
            for (bot, change) in &changes {
                match api.update_bot(&bot.id, change).await {
                    Ok(_) => done += 1,
                    Err(e) => failed.push(format!("{}: {e:#}", bot.name)),
                }
            }
            let mut said = plural!("bot_models_given", done);
            if !failed.is_empty() {
                said = format!("{said} {}", t!("bot_models_not_given", why = failed.join(" · ")));
            }
            // The bots themselves come back as the server tells every window of them.
            Ok(Loaded::Failed(said))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str, engine: &str, model: &str, effort: Option<&str>) -> Bot {
        let given = serde_json::json!({ "id": id, "name": id, "engine": engine, "model": model, "effort": effort, "createdAt": 0 });
        serde_json::from_value(given).unwrap()
    }

    #[test]
    fn a_model_given_to_all_leaves_out_the_bots_that_have_it() {
        let bots = [bot("a", "claude", "opus", None), bot("b", "claude", "sonnet", Some("max")), bot("c", "codex", "gpt-5", None)];
        let d = Together { source: "claude".into(), model: Some("opus".into()), effort: String::new() };
        assert!(d.whole());
        let changes = d.changes(&bots, |_| Some(vec!["low".into(), "high".into()]));
        assert_eq!(changes.iter().map(|(b, _)| b.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        assert_eq!((changes[0].1.engine.as_deref(), changes[0].1.effort.as_deref()), (None, Some("")), "an effort the model does not take is let go");
        assert_eq!((changes[1].1.engine.as_deref(), changes[1].1.model.as_deref()), (Some("claude"), Some("opus")));
    }

    #[test]
    fn an_effort_given_to_all_keeps_each_bots_model_and_skips_those_whose_model_takes_none() {
        let bots = [bot("a", "claude", "opus", None), bot("b", "codezal", "openai/gpt-5", None), bot("c", "claude", "opus", Some("high"))];
        let d = Together { effort: "high".into(), ..Default::default() };
        assert!(d.whole() && !Together::default().whole());
        let changes = d.changes(&bots, |b| (b.id == "b").then(Vec::new));
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!((changes[0].0.id.as_str(), changes[0].1.effort.as_deref(), changes[0].1.model.as_deref()), ("a", Some("high"), None));
    }

    #[test]
    fn a_provider_without_its_model_gives_nothing() {
        assert!(!Together { source: "openai".into(), model: None, effort: "high".into() }.whole());
    }
}
