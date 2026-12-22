//! The models of the person's bots on one page, in Settings › Providers: what each runs on, and one model or effort
//! given to several at once. Moving every bot off a model that a plan ran out of, or to a new one, took opening each
//! bot in turn.

use crate::defaults::{has_default, list, models_of, offered, row_of};
use crate::models::{change_for, connection_of, effort_names, efforts_of, label};
use crate::panels::Loaded;
use crate::settings::{card, item};
use crate::shell::switch;
use crate::text::{plural, t};
use crate::Host;
use protocol::{Bot, UpdateBot};
use rune::{El, row, spacer};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::collections::HashSet;

/// What is picked for the bots and not given to them yet; none leaves that part of each bot as it is.
#[derive(Default)]
pub struct Picks {
    source: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    /// The bots whose switch was turned off.
    left_out: HashSet<String>,
}

pub(crate) fn section(s: &Host, p: &Pal) -> Vec<El> {
    let bots = crate::discover::own_bots(s);
    if bots.is_empty() {
        return vec![];
    }
    let picks = &s.settings.defaults.bots;
    let mut rows = vec![model_row(s, p, picks), effort_row(s, p, picks)];
    rows.extend(bots.iter().map(|b| bot_row(s, p, picks, b)));
    let count = s.model_changes().len();
    let apply = button(p, "bot-models-change", &plural!("bot_models_change", count as u64), Variant::Submit, None, count > 0);
    let apply = if count > 0 { apply.on_press(|s: &mut Host| s.change_models()) } else { apply };
    rows.push(row().key("bot-models-apply").w_full().px(16.0).py(12.0).child(spacer()).child(apply));
    vec![card(p, "bot-models", Some(t!("bot_models_title")), Some(t!("bot_models_hint").to_owned()), rows)]
}

fn model_row(s: &Host, p: &Pal, picks: &Picks) -> El {
    let title = t!("bot_models_model");
    let sources = offered(s, t!("bot_models_as_is"), true);
    let source = picks.source.clone().unwrap_or_default();
    let now = sources.iter().find(|(id, _)| *id == source).map(|(_, n)| n.clone());
    let names: Vec<String> = sources.iter().map(|(_, n)| n.clone()).collect();
    let mut lists = vec![list(s, p, "bot-models-source", title, &names, now.as_deref(), None, move |s, chosen| {
        let Some((id, _)) = sources.iter().find(|(_, n)| n == chosen) else { return };
        s.read_models(id);
        let picks = &mut s.settings.defaults.bots;
        picks.source = Some(id.clone()).filter(|id| !id.is_empty());
        picks.model = has_default(id).then(String::new);
    })];
    if !source.is_empty() {
        let models = models_of(s, &source);
        let words = if models.is_none() { t!("defaults_loading") } else { t!("defaults_pick_model") };
        let models = models.unwrap_or_default();
        let now = picks.model.as_ref().and_then(|m| models.iter().find(|(id, _)| id == m)).map(|(_, n)| n.clone());
        let names: Vec<String> = models.iter().map(|(_, n)| n.clone()).collect();
        lists.push(list(s, p, "bot-models-model", title, &names, now.as_deref(), Some(words), move |s, chosen| {
            s.settings.defaults.bots.model = models.iter().find(|(_, n)| n == chosen).map(|(id, _)| id.clone());
        }));
    }
    row_of(p, "bot-models-model-row", title, "", lists)
}

fn effort_row(s: &Host, p: &Pal, picks: &Picks) -> El {
    let title = t!("models_effort");
    let takes = s.picked_takes();
    let mut options = vec![("", t!("bot_models_as_is"))];
    options.extend(effort_names().into_iter().filter(|(e, _)| takes.as_ref().is_none_or(|t| t.iter().any(|x| x == e))));
    let now = options.iter().find(|(e, _)| *e == picks.effort.as_deref().unwrap_or("")).or(options.first()).map(|(_, n)| *n);
    let names: Vec<&str> = options.iter().map(|(_, n)| *n).collect();
    let pick = list(s, p, "bot-models-effort", title, &names, now, None, move |s, chosen| {
        let effort = options.iter().find(|(_, n)| *n == chosen).map(|(e, _)| (*e).to_owned());
        s.settings.defaults.bots.effort = effort.filter(|e| !e.is_empty());
    });
    row_of(p, "bot-models-effort-row", title, t!("bot_models_effort_hint"), vec![pick])
}

/// A bot with what it runs on now, and whether it takes part.
fn bot_row(s: &Host, p: &Pal, picks: &Picks, bot: &Bot) -> El {
    let effort = bot.effort.as_deref().and_then(|e| effort_names().into_iter().find(|(id, _)| *id == e)).map(|(_, name)| name);
    let now = std::iter::once(label(s, bot)).chain(effort.map(str::to_owned)).collect::<Vec<_>>().join(" · ");
    let id = bot.id.clone();
    let on = !picks.left_out.contains(&id);
    let pick = switch(p, "bot-models-in", on).label(bot.name.clone()).on_press(move |s: &mut Host| {
        let out = &mut s.settings.defaults.bots.left_out;
        if !out.remove(&id) {
            out.insert(id.clone());
        }
    });
    item(p, &format!("bot-models-{}", bot.id), None, bot.name.clone(), Some(now), vec![pick])
}

/// What a bot is changed by: the model picked, as its source names it, and the effort, unless its model is known not to
/// take that (`takes`, of the model it will run on). None when it has both already.
fn change(bot: &Bot, model: Option<(&str, &str)>, effort: Option<&str>, takes: Option<&[String]>) -> Option<UpdateBot> {
    let moved = model.and_then(|(source, id)| change_for(bot, source, id, takes));
    let effort = effort.filter(|e| bot.effort.as_deref() != Some(*e) && takes.is_none_or(|t| t.iter().any(|x| x == e)));
    if moved.is_none() && effort.is_none() {
        return None;
    }
    let mut change = moved.unwrap_or_default();
    if let Some(e) = effort {
        change.effort = Some(e.to_owned());
    }
    Some(change)
}

impl Host {
    /// Reads the lists the bots' models are named by.
    pub(crate) fn load_bot_models(&mut self) {
        let sources: HashSet<String> = crate::discover::own_bots(self).into_iter().map(connection_of).collect();
        for source in sources {
            self.read_models(&source);
        }
    }

    /// The efforts the model picked takes; none while no model is picked or they are not known.
    fn picked_takes(&self) -> Option<Vec<String>> {
        let picks = &self.settings.defaults.bots;
        let (source, model) = (picks.source.as_ref()?, picks.model.as_ref()?);
        self.model_lists.get(source)?.as_ref()?.models.iter().find(|m| m.id == *model)?.efforts.clone()
    }

    /// The bots what is picked would change, each with its change.
    fn model_changes(&self) -> Vec<(Bot, UpdateBot)> {
        let picks = &self.settings.defaults.bots;
        // A connection picked without its model is not whole yet.
        if picks.source.is_some() && picks.model.is_none() {
            return vec![];
        }
        let model = picks.source.as_deref().zip(picks.model.as_deref());
        let picked_takes = self.picked_takes();
        crate::discover::own_bots(self)
            .into_iter()
            .filter(|b| !picks.left_out.contains(&b.id))
            .filter_map(|b| {
                let takes = if model.is_some() { picked_takes.clone() } else { Some(efforts_of(self, b)) };
                change(b, model, picks.effort.as_deref(), takes.as_deref()).map(|c| (b.clone(), c))
            })
            .collect()
    }

    /// Gives the bots what is picked, one after another; one that is refused does not hold back the rest.
    fn change_models(&mut self) {
        let changes = self.model_changes();
        self.settings.defaults.bots = Picks::default();
        let api = self.api.clone();
        self.act(async move {
            let (mut done, mut said) = (vec![], vec![]);
            for (bot, change) in changes {
                match api.update_bot(&bot.id, &change).await {
                    Ok(_) => done.push(bot.name),
                    Err(e) => said.push(t!("bot_models_failed", name = bot.name, error = format!("{e:#}"))),
                }
            }
            if !done.is_empty() {
                said.insert(0, t!("bot_models_changed", names = done.join(", ")));
            }
            Ok(Loaded::Said(said.join(" ")))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(engine: &str, model: &str, effort: Option<&str>) -> Bot {
        Bot { id: "b".into(), engine: Some(engine.into()), model: Some(model.into()), effort: effort.map(str::to_owned), ..Default::default() }
    }

    #[test]
    fn a_bot_gets_only_what_was_picked_and_it_does_not_have() {
        let b = bot("claude", "opus", Some("high"));
        assert!(change(&b, None, None, None).is_none());
        assert!(change(&b, Some(("claude", "opus")), Some("high"), None).is_none());
        let effort = change(&b, None, Some("low"), None).unwrap();
        assert_eq!((effort.model, effort.engine, effort.effort.as_deref()), (None, None, Some("low")));
        let moved = change(&b, Some(("openai", "gpt-5")), None, None).unwrap();
        assert_eq!((moved.model.as_deref(), moved.engine.as_deref(), moved.effort), (Some("openai/gpt-5"), Some("codezal"), None));
    }

    #[test]
    fn an_effort_the_model_does_not_take_is_not_given() {
        let b = bot("claude", "opus", Some("max"));
        let takes = ["low".to_owned(), "high".to_owned()];
        assert!(change(&b, None, Some("xhigh"), Some(&takes)).is_none());
        // The one the bot had goes back to the model's own when the new model does not take it, unless another is picked.
        assert_eq!(change(&b, Some(("claude", "haiku")), None, Some(&takes)).unwrap().effort.as_deref(), Some(""));
        assert_eq!(change(&b, Some(("claude", "haiku")), Some("high"), Some(&takes)).unwrap().effort.as_deref(), Some("high"));
        // A model that takes none changes without one.
        assert_eq!(change(&bot("claude", "opus", None), Some(("claude", "haiku")), Some("high"), Some(&[])).unwrap().effort, None);
    }
}
