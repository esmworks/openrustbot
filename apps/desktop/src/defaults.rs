//! The top of Settings › Providers for the owner and the admins: the server-wide model choices. What new bots start
//! on, the fallback model that answers when a bot's own account or model cannot, and the advisor models bots may
//! consult. Each is a connection picked from a list and then one of its models, saved as soon as it is whole, so
//! nothing has to be written as `provider/model` by hand. Then how long bots keep their prompt cache and how much
//! context they build up before it is summarised, which together decide most of what a turn costs.

use crate::models::{CLAUDE, CODEX};
use crate::panels::Loaded;
use crate::settings::card;
use crate::text::t;
use crate::{Host, ui};
use protocol::{EditServerSettings, ServerSettings};
use rune::tok::type_;
use rune::{El, Tx, col, row, text};
use rune_kit::{Select, SelectAppearance};
use session_view::palette::Pal;
use std::collections::HashMap;

/// The models the Claude advisor may be, as the server checks them.
const CLAUDE_ADVISORS: [(&str, &str); 3] = [("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet")];
const PICK_W: f32 = 240.0;
/// The context limits offered, in tokens; the first is the server's default.
const LIMITS: [u64; 4] = [200_000, 100_000, 400_000, 1_000_000];

/// The rows, by the key their choices are kept under.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Choice {
    NewBots,
    Fallback,
    Advisor,
}

impl Choice {
    /// The keys of the row's two lists.
    fn keys(self) -> (&'static str, &'static str) {
        match self {
            Choice::NewBots => ("defaults-new-source", "defaults-new-model"),
            Choice::Fallback => ("defaults-fallback-source", "defaults-fallback-model"),
            Choice::Advisor => ("defaults-advisor-source", "defaults-advisor-model"),
        }
    }
}

/// The page's state: a connection picked on a row whose model is still to be picked.
#[derive(Default)]
pub struct Defaults {
    pub(crate) picking: HashMap<Choice, String>,
    /// The engine new bots should start on after a save on its way: a server without the setting answers without
    /// it, and is told so rather than seeming to have taken it.
    pub(crate) sent_engine: Option<String>,
    /// What is picked for the bots there are.
    pub(crate) bots: crate::bot_models::Picks,
}

/// The connection and the model a row has now: the engine and model new bots start on, or a `provider/model`.
fn current(settings: &ServerSettings, choice: Choice) -> (String, String) {
    match choice {
        Choice::NewBots => match settings.new_bot_engine.as_str() {
            "" => (String::new(), String::new()),
            "codezal" => split(&settings.new_bot_model),
            engine => (engine.to_owned(), settings.new_bot_model.clone()),
        },
        Choice::Fallback => split(&settings.fallback_model),
        Choice::Advisor => split(&settings.codezal_advisor_model),
    }
}

fn split(model: &str) -> (String, String) {
    model.split_once('/').map_or_else(|| (String::new(), String::new()), |(p, m)| (p.to_owned(), m.to_owned()))
}

/// The edit that saves `model` of `source` on a row; an empty source turns the row off.
fn edit_for(choice: Choice, source: &str, model: &str) -> EditServerSettings {
    let provider_model = if source.is_empty() { String::new() } else { format!("{source}/{model}") };
    match choice {
        Choice::NewBots => {
            let (engine, model) = match source {
                "" => (String::new(), String::new()),
                CLAUDE | CODEX => (source.to_owned(), model.to_owned()),
                agent if protocol::agent_name(agent).is_some() => (agent.to_owned(), model.to_owned()),
                _ => ("codezal".to_owned(), provider_model),
            };
            EditServerSettings { new_bot_engine: Some(engine), new_bot_model: Some(model), ..Default::default() }
        }
        Choice::Fallback => EditServerSettings { fallback_model: Some(provider_model), ..Default::default() },
        Choice::Advisor => EditServerSettings { codezal_advisor_model: Some(provider_model), ..Default::default() },
    }
}

/// Whether a source's models are its own, with a default of its own: Claude, Codex and the other coding agents. A
/// provider's model has to be named.
pub(crate) fn has_default(source: &str) -> bool {
    source == CLAUDE || source == CODEX || protocol::agent_name(source).is_some()
}

/// The connections a row offers, as `(id, name)`; the first, with an empty id, turns it off.
fn sources(s: &Host, choice: Choice) -> Vec<(String, String)> {
    let first = if choice == Choice::NewBots { t!("defaults_server_default") } else { t!("defaults_off") };
    offered(s, first, choice == Choice::NewBots)
}

/// The connections that can answer, as `(id, name)`, after `first`, which has an empty id. With `engines`, Claude,
/// Codex and the coding agents too, which bots run on and a single question does not.
pub(crate) fn offered(s: &Host, first: &str, engines: bool) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), first.to_owned())];
    if engines {
        out.push((CLAUDE.into(), "Claude".into()));
        out.push((CODEX.into(), "Codex".into()));
        let agents = s.settings.agents.iter().flatten().filter(|a| a.installed);
        out.extend(agents.map(|a| (a.id.clone(), a.name.clone())));
    }
    // Anthropic's own models are Claude bots' already; a provider without a key cannot answer.
    let providers = s.settings.providers.iter().flatten().filter(|x| x.set && x.id != "anthropic");
    out.extend(providers.map(|x| (x.id.clone(), x.name.clone())));
    out
}

/// A source's models as `(id, name)`, with its own default first when it has one; none while the list is read.
pub(crate) fn models_of(s: &Host, source: &str) -> Option<Vec<(String, String)>> {
    let list = s.model_lists.get(source)?.as_ref()?;
    let mut out = vec![];
    if has_default(source) {
        out.push((String::new(), t!("models_default").to_owned()));
    }
    for m in list.models.iter().filter(|m| !m.id.is_empty()) {
        // A list may name two models alike; the id tells them apart.
        let name = if list.models.iter().filter(|x| x.name == m.name).count() > 1 { format!("{} ({})", m.name, m.id) } else { m.name.clone() };
        out.push((m.id.clone(), name));
    }
    Some(out)
}

/// The cards, for whoever manages the server; nothing for anyone else or before the settings are read.
pub(crate) fn cards(s: &Host, p: &Pal) -> Vec<El> {
    let Some(settings) = s.settings.server.as_ref().filter(|_| s.manages()) else { return vec![] };
    let rows = vec![
        pair_row(s, p, settings, Choice::NewBots, t!("defaults_new_bots"), t!("defaults_new_bots_hint")),
        pair_row(s, p, settings, Choice::Fallback, t!("defaults_fallback"), t!("defaults_fallback_hint")),
        claude_advisor_row(s, p, settings),
        pair_row(s, p, settings, Choice::Advisor, t!("defaults_advisor"), t!("defaults_advisor_hint")),
        cache_row(s, p, settings),
        limit_row(s, p, settings),
    ];
    vec![card(p, "defaults", Some(t!("defaults_title")), None, rows)]
}

/// A row's words over its lists.
pub(crate) fn row_of(p: &Pal, key: &str, label: &str, hint: &str, lists: Vec<El>) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .child(text(label.to_owned()).color(p.text).wrap())
        .children((!hint.is_empty()).then(|| text(hint.to_owned()).font(type_::LABEL).color(p.muted).wrap()))
        .child(row().key("lists").w_full().gap(8.0).children(lists))
}

fn pair_row(s: &Host, p: &Pal, settings: &ServerSettings, choice: Choice, label: &str, hint: &str) -> El {
    let (saved_source, saved_model) = current(settings, choice);
    let picking = s.settings.defaults.picking.get(&choice);
    let source = picking.cloned().unwrap_or(saved_source.clone());
    let (source_key, model_key) = choice.keys();
    let all = sources(s, choice);
    let source_name = all.iter().find(|(id, _)| *id == source).map_or_else(|| source.clone(), |(_, n)| n.clone());
    let names: Vec<String> = all.iter().map(|(_, n)| n.clone()).collect();
    let mut lists = vec![list(s, p, source_key, label, &names, Some(&source_name), None, move |s, chosen| {
        let Some((id, _)) = sources(s, choice).into_iter().find(|(_, n)| n == chosen) else { return };
        s.pick_source(choice, id);
    })];
    if !source.is_empty() {
        let shown = match models_of(s, &source) {
            None => list(s, p, model_key, label, &[] as &[String], None, Some(t!("defaults_loading")), |_, _| {}),
            Some(models) => {
                // A connection just picked shows no model until one is chosen; the saved one is named as listed.
                let now = if picking.is_some() {
                    None
                } else {
                    Some(models.iter().find(|(id, _)| *id == saved_model).map_or_else(|| saved_model.clone(), |(_, n)| n.clone()))
                };
                let names: Vec<String> = models.iter().map(|(_, n)| n.clone()).collect();
                let src = source.clone();
                list(s, p, model_key, label, &names, now.as_deref(), Some(t!("defaults_pick_model")), move |s, chosen| {
                    let Some((id, _)) = models_of(s, &src).into_iter().flatten().find(|(_, n)| n == chosen) else { return };
                    s.save_default(choice, &src, &id);
                })
            }
        };
        lists.push(shown);
    }
    row_of(p, source_key, label, hint, lists)
}

fn claude_advisor_row(s: &Host, p: &Pal, settings: &ServerSettings) -> El {
    let mut names = vec![t!("defaults_off").to_owned()];
    names.extend(CLAUDE_ADVISORS.iter().map(|(_, n)| (*n).to_owned()));
    let now = CLAUDE_ADVISORS.iter().find(|(id, _)| *id == settings.claude_advisor_model).map_or(t!("defaults_off"), |(_, n)| n);
    let pick = list(s, p, "defaults-claude-advisor", t!("defaults_claude_advisor"), &names, Some(now), None, |s, chosen| {
        let id = CLAUDE_ADVISORS.iter().find(|(_, n)| *n == chosen).map_or("", |(id, _)| id);
        s.save_server_settings(EditServerSettings { claude_advisor_model: Some(id.to_owned()), ..Default::default() });
    });
    row_of(p, "defaults-claude-advisor-row", t!("defaults_claude_advisor"), t!("defaults_claude_advisor_hint"), vec![pick])
}

fn cache_row(s: &Host, p: &Pal, settings: &ServerSettings) -> El {
    let names = [t!("defaults_cache_minutes"), t!("defaults_cache_hour")];
    let now = if settings.prompt_cache_hour { names[1] } else { names[0] };
    let pick = list(s, p, "defaults-cache", t!("defaults_cache"), &names, Some(now), None, |s, chosen| {
        let hour = chosen == t!("defaults_cache_hour");
        s.save_server_settings(EditServerSettings { prompt_cache_hour: Some(hour), ..Default::default() });
    });
    row_of(p, "defaults-cache-row", t!("defaults_cache"), t!("defaults_cache_hint"), vec![pick])
}

/// A number of tokens as the row shows it: `200K`, `1M`.
fn tokens(n: u64) -> String {
    if n >= 1_000_000 && n.is_multiple_of(1_000_000) { format!("{}M", n / 1_000_000) } else { format!("{}K", n / 1_000) }
}

fn limit_row(s: &Host, p: &Pal, settings: &ServerSettings) -> El {
    let saved = if settings.context_limit_tokens == 0 { LIMITS[0] } else { settings.context_limit_tokens };
    let mut limits = LIMITS.to_vec();
    // One the server keeps that is not offered here stays a choice.
    if !limits.contains(&saved) {
        limits.push(saved);
    }
    let names: Vec<String> = limits.iter().map(|n| tokens(*n)).collect();
    let pick = list(s, p, "defaults-limit", t!("defaults_limit"), &names, Some(&tokens(saved)), None, move |s, chosen| {
        let Some(n) = limits.iter().copied().find(|n| tokens(*n) == chosen) else { return };
        let limit = if n == LIMITS[0] { 0 } else { n };
        s.save_server_settings(EditServerSettings { context_limit_tokens: Some(limit), ..Default::default() });
    });
    row_of(p, "defaults-limit-row", t!("defaults_limit"), t!("defaults_limit_hint"), vec![pick])
}

/// A list open while `key` is the open one; picking closes it and runs `pick` with the name picked.
#[allow(clippy::too_many_arguments)]
pub(crate) fn list<O: AsRef<str>>(
    s: &Host,
    p: &Pal,
    key: &'static str,
    label: &str,
    options: &[O],
    now: Option<&str>,
    placeholder: Option<&str>,
    pick: impl Fn(&mut Host, &str) + Clone + 'static,
) -> El {
    let mut select = Select::new(key, options)
        .label(label)
        .current(now)
        .appearance(SelectAppearance::Field)
        .width(PICK_W)
        .menu_width(PICK_W + 40.0)
        .open(s.settings.select_open == Some(key))
        .on_toggle(move |s: &mut Host| {
            s.settings.select_open = if s.settings.select_open == Some(key) { None } else { Some(key) }
        })
        .on_close(|s: &mut Host| s.settings.select_open = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.settings.select_open = None;
            pick(s, chosen);
        });
    if let Some(words) = placeholder {
        select = select.placeholder(words);
    }
    let mut trigger = rune::el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}

impl Host {
    /// Reads the server's settings, and the model lists the rows name, without a word for someone who may not see
    /// them.
    pub(crate) fn load_defaults(&mut self) {
        let api = self.api.clone();
        self.spawn(async move { api.server_settings().await.ok().map(|x| crate::Incoming::Panel(Loaded::ServerSettings(x))) });
        self.read_agents();
        self.load_bot_models();
    }

    pub(crate) fn server_settings_loaded(&mut self, settings: ServerSettings) {
        if let Some(sent) = self.settings.defaults.sent_engine.take()
            && sent != settings.new_bot_engine
        {
            self.said = Some(t!("defaults_not_kept").into());
        }
        for choice in [Choice::NewBots, Choice::Fallback, Choice::Advisor] {
            let (source, _) = current(&settings, choice);
            self.read_models(&source);
        }
        self.settings.server = Some(settings);
    }

    /// A connection picked on a row: one with a default of its own, or none, is saved at once; a provider waits for
    /// its model.
    fn pick_source(&mut self, choice: Choice, source: String) {
        if source.is_empty() || (choice == Choice::NewBots && has_default(&source)) {
            self.settings.defaults.picking.remove(&choice);
            self.save_default(choice, &source, "");
            return;
        }
        self.read_models(&source);
        self.settings.defaults.picking.insert(choice, source);
    }

    fn save_default(&mut self, choice: Choice, source: &str, model: &str) {
        self.settings.defaults.picking.remove(&choice);
        self.save_server_settings(edit_for(choice, source, model));
    }

    fn save_server_settings(&mut self, edit: EditServerSettings) {
        self.settings.defaults.sent_engine.clone_from(&edit.new_bot_engine);
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::ServerSettings(api.edit_server_settings(&edit).await?)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_reads_its_connection_and_model_from_the_settings() {
        let settings = ServerSettings {
            new_bot_engine: "codezal".into(),
            new_bot_model: "openrouter/moonshotai/kimi-k2".into(),
            fallback_model: "opencode-go/deepseek-v4.1-flash".into(),
            ..Default::default()
        };
        assert_eq!(current(&settings, Choice::NewBots), ("openrouter".into(), "moonshotai/kimi-k2".into()));
        assert_eq!(current(&settings, Choice::Fallback), ("opencode-go".into(), "deepseek-v4.1-flash".into()));
        assert_eq!(current(&settings, Choice::Advisor), (String::new(), String::new()));
        let claude = ServerSettings { new_bot_engine: "claude".into(), new_bot_model: "opus".into(), ..Default::default() };
        assert_eq!(current(&claude, Choice::NewBots), ("claude".into(), "opus".into()));
    }

    #[test]
    fn a_pick_is_saved_as_the_server_writes_it() {
        let claude = edit_for(Choice::NewBots, CLAUDE, "opus");
        assert_eq!((claude.new_bot_engine.as_deref(), claude.new_bot_model.as_deref()), (Some("claude"), Some("opus")));
        let provider = edit_for(Choice::NewBots, "openai", "gpt-5");
        assert_eq!((provider.new_bot_engine.as_deref(), provider.new_bot_model.as_deref()), (Some("codezal"), Some("openai/gpt-5")));
        let off = edit_for(Choice::NewBots, "", "");
        assert_eq!((off.new_bot_engine.as_deref(), off.new_bot_model.as_deref()), (Some(""), Some("")));
        assert_eq!(edit_for(Choice::Fallback, "openai", "gpt-5").fallback_model.as_deref(), Some("openai/gpt-5"));
        assert_eq!(edit_for(Choice::Advisor, "", "").codezal_advisor_model.as_deref(), Some(""));
        // Only the row's own setting is sent.
        assert!(edit_for(Choice::Fallback, "openai", "gpt-5").new_bot_engine.is_none());
    }

    #[test]
    fn a_limit_reads_in_thousands_or_millions_of_tokens() {
        assert_eq!(tokens(200_000), "200K");
        assert_eq!(tokens(1_000_000), "1M");
        assert_eq!(tokens(LIMITS[0]), "200K", "the default comes first");
    }
}
