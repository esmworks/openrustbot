//! The model menu under the chat header's model button: the bot's connection on the left (Claude, or a provider
//! the person gave a key for) and that connection's models on the right, with a search over them. A pick is saved
//! at once, for every chat of the bot; moving to the other engine starts the chats' sessions anew on the server.

use crate::panels::Loaded;
use crate::shell::{CHECK, SEARCH, SETTINGS_2};
use crate::text::t;
use crate::Host;
use protocol::{Bot, ModelChoice, ModelList, UpdateBot};
use rune::tok::type_;
use rune::{Color, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::{Select, SelectAppearance};
use session_view::palette::Pal;

/// The connection rows' id for Claude; a provider's row is its id.
pub const CLAUDE: &str = "claude";
/// The connection rows' id for Codex.
pub const CODEX: &str = "codex";

/// Whether the connection is one of the other coding agents (OpenCode, Gemini CLI, …), whose id is its engine's.
fn is_agent(source: &str) -> bool {
    protocol::agent_name(source).is_some()
}

/// Whether the source's models are named as they are on the server and its default (no model) is a choice of its
/// own: Claude, Codex and the other coding agents. A provider's models are written `provider/model`.
fn own_models(source: &str) -> bool {
    source == CLAUDE || source == CODEX || is_agent(source)
}

/// The menu while it is open: whose model, and which connection's models show.
pub struct ModelMenu {
    pub bot: String,
    pub viewed: String,
    /// Whether the effort's choices are open.
    pub effort_open: bool,
}

/// The effort choices, in [`protocol::EFFORTS`]' order, by name.
pub(crate) fn effort_names() -> [(&'static str, &'static str); 5] {
    [
        ("low", t!("models_effort_low")),
        ("medium", t!("models_effort_medium")),
        ("high", t!("models_effort_high")),
        ("xhigh", t!("models_effort_xhigh")),
        ("max", t!("models_effort_max")),
    ]
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// The connection a bot runs on: Claude, Codex, another coding agent, or its model's provider.
pub fn connection_of(bot: &Bot) -> String {
    match bot.engine.as_deref() {
        Some("codezal") => bot.model.as_deref().and_then(|m| m.split_once('/')).map_or_else(String::new, |(p, _)| p.to_owned()),
        Some("codex") => CODEX.to_owned(),
        Some(agent) if is_agent(agent) => agent.to_owned(),
        _ => CLAUDE.to_owned(),
    }
}

/// The model's name for the header's button: the listed name when the list is known, else the id without its
/// provider.
pub fn label(s: &Host, bot: &Bot) -> String {
    let model = bot.model.as_deref().filter(|m| !m.is_empty());
    let Some(model) = model else {
        let list = s.model_lists.get(&connection_of(bot)).and_then(|l| l.as_ref());
        return stands_for(list).map_or_else(|| t!("models_default_model").into(), |m| t!("models_default_named", model = m));
    };
    let (source, id) = match (bot.engine.as_deref(), model.split_once('/')) {
        (Some("codezal"), Some((provider, id))) => (provider, id),
        (Some("codex"), _) => (CODEX, model),
        (Some(agent), _) if is_agent(agent) => (agent, model),
        _ => (CLAUDE, model),
    };
    s.model_lists
        .get(source)
        .and_then(|l| l.as_ref())
        .and_then(|l| l.models.iter().find(|m| m.id == id))
        .map_or_else(|| id.rsplit('/').next().unwrap_or(id).to_owned(), |m| m.name.clone())
}

/// The model a source's default stands for now, when its list says.
fn stands_for(list: Option<&ModelList>) -> Option<&str> {
    list?.models.iter().find(|m| m.id.is_empty())?.stands_for.as_deref()
}

impl Host {
    /// Opens the menu on the bot's own connection, with the search empty and the lists read again.
    pub(crate) fn open_model_menu(&mut self, bot: &Bot) {
        self.chats_menu = false;
        self.model_query = TextEdit::new("");
        let viewed = connection_of(bot);
        // The lists are read again on each opening, as a sign-in or a key may have changed them. The open bot's own
        // stays shown until its new one comes, so the header keeps the model's name rather than its bare id.
        let kept = self.model_lists.remove(&viewed).flatten();
        self.model_lists.clear();
        self.model_menu = Some(ModelMenu { bot: bot.id.clone(), viewed: viewed.clone(), effort_open: false });
        self.read_agents();
        // Which subscriptions are signed in, asked each time since a sign-in can change it; a server without the
        // question leaves every engine in the menu.
        let api = self.api.clone();
        self.spawn(async move { api.subscriptions().await.ok().map(|list| crate::Incoming::Panel(Loaded::Subscriptions(list))) });
        // Read again each time, as a provider added or signed in to since must show; the list kept shows meanwhile.
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Providers(api.providers().await?)) });
        match kept {
            Some(list) => {
                self.model_lists.insert(viewed.clone(), Some(list));
                self.fetch_models(&viewed);
            }
            None => self.read_models(&viewed),
        }
    }

    /// Reads the model list of the open chat's bot when it is not known yet, so the header names its model as the
    /// list does ("Opus 5.5") rather than by the id it is saved under ("opus"), and its default by the model it
    /// stands for.
    pub(crate) fn read_open_bot_models(&mut self) {
        let Some(bot) = self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id)) else { return };
        let source = connection_of(bot);
        self.read_models(&source);
    }

    /// Reads which of the other coding agents the server has, once.
    pub(crate) fn read_agents(&mut self) {
        if self.settings.agents.is_none() {
            let api = self.api.clone();
            self.job(async move { Ok(Loaded::Agents(api.agents().await?)) });
        }
    }

    pub(crate) fn view_connection(&mut self, id: String) {
        self.model_query = TextEdit::new("");
        self.read_models(&id);
        if let Some(menu) = &mut self.model_menu {
            menu.viewed = id;
        }
    }

    pub(crate) fn read_models(&mut self, source: &str) {
        let known = self.model_lists.contains_key(source) && self.model_accounts.get(source) == Some(&self.account_on(source));
        if source.is_empty() || known {
            return;
        }
        self.model_lists.insert(source.to_owned(), None);
        self.fetch_models(source);
    }

    /// The added account the bot whose model shows runs on, when it is on `source`: another account may have other models.
    /// On the bot's page it is the one picked there, saved or not.
    fn account_on(&self, source: &str) -> Option<String> {
        if self.model_menu.is_none() && matches!(&self.screen, crate::panels::Screen::Bot(id) if *id == self.bot_panel.bot) {
            return self.bot_panel.accounts.account.clone().filter(|_| self.bot_panel.engine.as_deref().unwrap_or(CLAUDE) == source);
        }
        let shown = match (&self.model_menu, &self.screen) {
            (Some(menu), _) => Some(menu.bot.as_str()),
            (None, crate::panels::Screen::Bot(id)) => Some(id.as_str()),
            _ => self.open_bot_id(),
        }?;
        self.store.bots().iter().find(|b| b.id == shown && connection_of(b) == source)?.account.clone()
    }

    /// Asks the server for a source's models; what comes replaces the list kept for it.
    fn fetch_models(&mut self, source: &str) {
        let api = self.api.clone();
        let source = source.to_owned();
        let account = self.account_on(&source);
        self.model_accounts.insert(source.clone(), account.clone());
        self.spawn(async move {
            let list = match source.as_str() {
                CLAUDE => api.claude_models().await,
                agent if agent == CODEX || is_agent(agent) => api.agent_models(agent, account.as_deref()).await,
                _ => api.provider_models(&source).await,
            };
            let list = list.unwrap_or_else(|e| ModelList { models: vec![], error: Some(t!("models_list_failed", error = format!("{e:#}"))) });
            Some(crate::Incoming::Panel(Loaded::Models(source, account, list)))
        });
    }

    /// Keeps the models of `source` as they came for `account`. Lists asked for one after another may come in any order:
    /// one of an account no longer picked is left.
    pub(crate) fn models_came(&mut self, source: String, account: Option<String>, list: ModelList) {
        if self.model_accounts.get(&source) == Some(&account) {
            self.model_lists.insert(source, Some(list));
        }
    }

    /// Saves how hard the bot's model thinks. The menu stays open.
    fn set_effort(&mut self, effort: &str) {
        let Some(menu) = &mut self.model_menu else { return };
        menu.effort_open = false;
        let Some(bot) = self.store.bots().iter().find(|b| b.id == menu.bot).cloned() else { return };
        if bot.effort.as_deref().unwrap_or("") == effort {
            return;
        }
        let change = UpdateBot { effort: Some(effort.to_owned()), ..Default::default() };
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&bot.id, &change).await?)) });
    }

    /// Saves the bot's model: `model` is Claude's value (empty for Claude's default) or a provider's model id.
    fn pick_model(&mut self, source: &str, model: &str) {
        let Some(menu) = self.model_menu.take() else { return };
        let Some(bot) = self.store.bots().iter().find(|b| b.id == menu.bot).cloned() else { return };
        self.save_model(bot, source, model);
    }

    /// Saves `model` of `source` as the bot's, unless it has it already.
    pub(crate) fn save_model(&mut self, bot: Bot, source: &str, model: &str) {
        let takes = self.model_lists.get(source).cloned().flatten().and_then(|l| l.models.into_iter().find(|m| m.id == model)).and_then(|m| m.efforts);
        let Some(change) = change_for(&bot, source, model, takes.as_deref()) else { return };
        let moved = change.engine.is_some();
        let api = self.api.clone();
        self.act(async move {
            let saved = api.update_bot(&bot.id, &change).await?;
            Ok(if moved { Loaded::EngineMoved(saved) } else { Loaded::Bot(saved) })
        });
    }
}

/// The rows the list shows for a search (`wanted`, in lower case): for Claude its default first, then the listed
/// models it finds. Enter takes the first of them.
fn shown(source: &str, list: Option<&ModelList>, wanted: &str) -> Vec<(String, String)> {
    let finds = |m: &ModelChoice| wanted.is_empty() || m.id.to_lowercase().contains(wanted) || m.name.to_lowercase().contains(wanted);
    let mut rows: Vec<(String, String)> = vec![];
    let default = stands_for(list).map_or_else(|| t!("models_default").to_owned(), |m| t!("models_default_named", model = m));
    if own_models(source) && (wanted.is_empty() || default.to_lowercase().contains(wanted)) {
        rows.push((String::new(), default));
    }
    // Claude's default is listed with an empty id, for its efforts; the row above stands for it.
    rows.extend(list.into_iter().flat_map(|l| &l.models).filter(|m| !m.id.is_empty() && finds(m)).map(|m| (m.id.clone(), m.name.clone())));
    rows
}

/// The bot's change for a model picked from a source: a provider's model is stored as `provider/model` and runs
/// on codezal, Claude's as it is (empty for its default). The engine is named only when it changes; nothing is
/// sent when the bot already has that model. An effort the new model does not take (`takes`, when known) is left
/// to the model.
pub(crate) fn change_for(bot: &Bot, source: &str, model: &str, takes: Option<&[String]>) -> Option<UpdateBot> {
    let (engine, model) = match source {
        CLAUDE => ("claude", model.to_owned()),
        CODEX => ("codex", model.to_owned()),
        agent if is_agent(agent) => (agent, model.to_owned()),
        _ => ("codezal", format!("{source}/{model}")),
    };
    let same_engine = bot.engine.as_deref().unwrap_or("claude") == engine;
    if same_engine && bot.model.as_deref().unwrap_or("") == model {
        return None;
    }
    let dropped = bot.effort.as_ref().is_some_and(|e| takes.is_some_and(|t| !t.contains(e)));
    Some(UpdateBot {
        model: Some(model),
        engine: (!same_engine).then(|| engine.to_owned()),
        effort: dropped.then(String::new),
        ..Default::default()
    })
}

/// Whether the bot runs on this model of this source, for the list's check mark.
fn chosen(bot: &Bot, source: &str, id: &str) -> bool {
    change_for(bot, source, id, None).is_none()
}

/// The efforts the bot's model takes, from its list once read; every effort while that is not known.
pub(crate) fn efforts_of(s: &Host, bot: &Bot) -> Vec<String> {
    let source = connection_of(bot);
    let model = bot.model.as_deref().unwrap_or("");
    let id = if own_models(&source) { model } else { model.split_once('/').map_or("", |(_, id)| id) };
    s.model_lists
        .get(&source)
        .and_then(|l| l.as_ref())
        .and_then(|l| l.models.iter().find(|m| m.id == id))
        .and_then(|m| m.efforts.clone())
        .unwrap_or_else(|| protocol::EFFORTS.iter().map(|e| (*e).to_owned()).collect())
}

/// The effort's row: what the bot's model is told, or nothing when the model takes no effort.
fn effort_row(s: &Host, p: &Pal, bot: &Bot, open: bool) -> Option<El> {
    let takes = efforts_of(s, bot);
    if takes.is_empty() {
        return None;
    }
    let names = effort_names();
    let options: Vec<&str> = names.iter().filter(|(e, _)| takes.iter().any(|t| t == e)).map(|(_, name)| *name).collect();
    // A bot that names no effort runs at medium (the server's default), or at the first it takes.
    let current = bot
        .effort
        .as_deref()
        .filter(|e| takes.iter().any(|t| t == e))
        .or(Some("medium").filter(|m| takes.iter().any(|t| t == m)))
        .and_then(|e| names.iter().find(|(v, _)| *v == e))
        .map_or(options.first().copied().unwrap_or_default(), |(_, name)| *name);
    let select = Select::new("model-effort", &options)
        .label(t!("models_effort"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(220.0)
        .menu_width(220.0)
        .open(open)
        .on_toggle(|s: &mut Host| {
            if let Some(menu) = &mut s.model_menu {
                menu.effort_open = !menu.effort_open;
            }
        })
        .on_close(|s: &mut Host| {
            if let Some(menu) = &mut s.model_menu {
                menu.effort_open = false;
            }
        })
        .on_choose(|s: &mut Host, chosen: &str, _: &mut Tx| {
            let effort = effort_names().iter().find(|(_, name)| *name == chosen).map_or("", |(e, _)| *e);
            s.set_effort(effort);
        });
    let mut trigger = el();
    crate::ui::mount(p, |k, layer| trigger = select.build(k, layer));
    Some(
        row()
            .key("model-effort-row")
            .w_full()
            .px(16.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], p.border)
            .child(text(t!("models_effort")).font(style(14.0, 400.0)).color(p.muted))
            .child(spacer())
            .child(trigger),
    )
}

/// The connections a bot can be put on, as `(id, name)`: Claude, ChatGPT (Codex), the other coding agents the server
/// has, the providers with a key, and `current`, the bot's own agent or provider, even without one, so its model shows.
/// An agent the server lacks, or whose subscription is not signed in, could not answer, so it is left out; OpenCode
/// stays without an account, as it also runs on the keys of other providers it was given.
pub(crate) fn connections(s: &Host, current: &str) -> Vec<(String, String)> {
    let signed_out = |id: &str| id != current && id != "opencode" && s.settings.subs.list.iter().flatten().any(|x| x.id == id && !x.answers());
    let mut rail: Vec<(String, String)> =
        [(CLAUDE, "Claude"), (CODEX, "ChatGPT")].into_iter().filter(|(id, _)| !signed_out(id)).map(|(id, name)| (id.into(), name.into())).collect();
    for agent in s.settings.agents.iter().flatten().filter(|a| (a.installed || a.id == current) && !signed_out(&a.id)) {
        let name = if agent.installed { agent.name.clone() } else { t!("models_not_installed", name = agent.name) };
        rail.push((agent.id.clone(), name));
    }
    for provider in s.settings.providers.iter().flatten() {
        if provider.set || provider.id == current {
            rail.push((provider.id.clone(), rail_name(provider)));
        }
    }
    rail
}

/// The menu, anchored under the model button.
pub fn menu(s: &Host, p: &Pal) -> Option<El> {
    let menu = s.model_menu.as_ref()?;
    let bot = s.store.bots().iter().find(|b| b.id == menu.bot)?;
    let current = connection_of(bot);
    let rail = connections(s, &current);
    let mut listed = col().key("model-rail").w_full().padding(6.0).gap(2.0);
    for (id, name) in rail {
        let on = id == menu.viewed;
        let pick = id.clone();
        listed = listed.child(
            row()
                .key(format!("model-rail-{id}"))
                .role("button")
                .label(name.clone())
                .h(34.0)
                .px(10.0)
                .gap(8.0)
                .radius(10.0)
                .center_y()
                .fill(if on { p.layer3 } else { Color::TRANSPARENT })
                .hover(p.layer3)
                .child(text(name).font(style(14.0, if on { 600.0 } else { 400.0 })).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
                .children((id == current).then(|| el().w(6.0).h(6.0).radius(3.0).fill(p.text)))
                .on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.view_connection(pick.clone());
                    tx.focus("model-search", false);
                }),
        );
    }

    let viewed = menu.viewed.clone();
    let query = s.model_query.text.trim().to_owned();
    let wanted = query.to_lowercase();
    let matches = |m: &ModelChoice| wanted.is_empty() || m.id.to_lowercase().contains(&wanted) || m.name.to_lowercase().contains(&wanted);
    let on_model = |id: &str| chosen(bot, &viewed, id);
    let list = s.model_lists.get(&viewed).cloned().flatten();
    let rows = shown(&viewed, list.as_ref(), &wanted);
    // A model the list lacks (a new release, an endpoint that lists none) is written by hand.
    let typed = (!own_models(&viewed) && !query.is_empty() && !list.as_ref().is_some_and(|l| l.models.iter().any(|m| m.id == query)))
        .then(|| query.clone());

    let mut models = col().key("model-list").w_full().padding(6.0).gap(2.0);
    match &list {
        None if s.model_lists.contains_key(&viewed) => {
            models = models.child(faint(p, "model-reading", t!("models_reading")));
        }
        Some(ModelList { error: Some(why), .. }) => models = models.child(faint(p, "model-error", why)),
        _ => {}
    }
    let first_match = rows.first().filter(|_| !wanted.is_empty()).map(|(id, _)| id.clone());
    for (id, name) in rows {
        let on = on_model(&id);
        let (source, value) = (viewed.clone(), id.clone());
        models = models.child(
            row()
                .key(format!("model-{}", if id.is_empty() { "default" } else { id.as_str() }))
                .role("button")
                .label(name.clone())
                .min_h(34.0)
                .px(10.0)
                .py(7.0)
                .gap(8.0)
                .radius(10.0)
                .center_y()
                .hover(p.layer3)
                .child(text(name).font(style(14.0, 400.0)).color(p.text).wrap().shrink().min_w(0.0).grow(1.0))
                .children(on.then(|| icon(&CHECK, 16.0).color(p.muted)))
                .on_press(move |s: &mut Host| s.pick_model(&source, &value)),
        );
    }
    if let Some(model) = &typed {
        let (source, value) = (viewed.clone(), model.clone());
        models = models.child(
            row()
                .key("model-typed")
                .role("button")
                .label(t!("models_use", model = model))
                .h(34.0)
                .px(10.0)
                .radius(10.0)
                .center_y()
                .hover(p.layer3)
                .child(text(t!("models_use", model = model)).font(style(14.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0))
                .on_press(move |s: &mut Host| s.pick_model(&source, &value)),
        );
    }
    if list.as_ref().is_some_and(|l| l.error.is_none() && !l.models.iter().any(&matches)) && typed.is_none() && !own_models(&viewed) {
        models = models.child(faint(p, "model-none", t!("models_none")));
    }

    let submit_source = viewed.clone();
    let search = row()
        .key("model-search-row")
        .w_full()
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border)
        .child(icon(&SEARCH, 16.0).color(p.muted))
        .child(
            text_input(&s.model_query, type_::BODY)
                .key("model-search")
                .label(t!("models_search"))
                .single_line()
                .color(p.text)
                .placeholder(t!("models_search"), p.faint)
                .on_edit(|s: &mut Host| &mut s.model_query)
                // Enter takes the first model the search found, or the typed id when nothing is listed for it.
                .on_submit(move |s: &mut Host, _| {
                    let typed = s.model_query.text.trim().to_owned();
                    match &first_match {
                        Some(id) => s.pick_model(&submit_source.clone(), &id.clone()),
                        None if !own_models(&submit_source) && !typed.is_empty() => s.pick_model(&submit_source.clone(), &typed),
                        None => {}
                    }
                })
                .grow(1.0),
        );
    let bot_id = bot.id.clone();
    let effort = effort_row(s, p, bot, menu.effort_open);
    let body = col()
        .key("model-menu")
        .w(480.0)
        .radius(16.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(
            el().key("model-note").w_full().px(16.0).py(10.0).border_sides([0.0, 0.0, 1.0, 0.0], p.border).child(
                text(t!("models_note")).font(style(12.0, 400.0)).color(p.muted),
            ),
        )
        .child(
            row()
                .key("model-columns")
                .w_full()
                .h(280.0)
                .child(
                    col().key("model-rail-scroll")
                        .w(170.0)
                        .h_full()
                        .border_sides([0.0, 1.0, 0.0, 0.0], p.border)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .child(listed),
                )
                .child(
                    col()
                        .key("model-right")
                        .grow(1.0)
                        .w(0.0)
                        .h_full()
                        .child(search)
                        .child(col().key("model-list-scroll").w_full().grow(1.0).h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(models)),
                ),
        )
        .children(effort)
        .child(
            row().key("model-foot").w_full().px(8.0).py(6.0).border_sides([1.0, 0.0, 0.0, 0.0], p.border).child(
                row()
                    .key("model-settings")
                    .role("button")
                    .label(t!("models_all_settings"))
                    .h(32.0)
                    .px(10.0)
                    .gap(6.0)
                    .radius(10.0)
                    .center_y()
                    .hover(p.layer3)
                    .child(icon(&SETTINGS_2, 16.0).color(p.muted))
                    .child(text(t!("models_all_settings")).font(style(13.0, 500.0)).color(p.muted))
                    .on_press(move |s: &mut Host| {
                        s.model_menu = None;
                        s.open_bot(&bot_id);
                    }),
            )
            .child(spacer()),
        )
        .on_press(|_: &mut Host| {});
    let scrim = el().key("model-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).on_press(|s: &mut Host| s.model_menu = None);
    Some(scrim.child(body.anchored("model", rune::Side::Bottom, rune::Align::End, 8.0)))
}

/// A provider's row: its name, or for the person's own endpoint its address (`ollama:11434`), which says more.
fn rail_name(provider: &protocol::Provider) -> String {
    let address = provider.base_url.as_deref().filter(|_| provider.id == "custom").and_then(|u| u.split("://").nth(1)).and_then(|rest| rest.split('/').next());
    address.filter(|a| !a.is_empty()).map_or_else(|| provider.name.clone(), str::to_owned)
}

fn faint(p: &Pal, key: &str, words: &str) -> El {
    el().key(key.to_owned()).w_full().px(10.0).py(8.0).child(text(words.to_owned()).font(style(12.0, 400.0)).color(p.muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(engine: &str, model: &str) -> Bot {
        Bot {
            id: "b".into(),
            name: "B".into(),
            group: None,
            avatar: None,
            color: None,
            description: None,
            instructions: None,
            model: (!model.is_empty()).then(|| model.into()),
            effort: None,
            engine: Some(engine.into()),
            browser_profile: None,
            archived: None,
            paused: None,
            owner: None,
            shares: vec![],
            browser: None,
            computer: None,
            computer_image: None,
            project_dir: None,
            voice: None,
            instructions_doc: None,
            reviewer: None,
            approval: None,
            allow_rules: vec![],
            ask_rules: vec![],
            block_rules: vec![],
            account: None,
            backup_accounts: vec![],
            backup_at_left: None,
            locked_dirs: vec![],
            folder_only: false,
            assistant: false,
        }
    }

    #[test]
    fn the_default_is_named_by_the_model_it_stands_for_when_the_list_says() {
        let mut default = ModelChoice { id: String::new(), name: "Default (recommended)".into(), ..Default::default() };
        let plain = ModelList { models: vec![default.clone()], error: None };
        assert_eq!(stands_for(Some(&plain)), None);
        default.stands_for = Some("Opus 5.5".into());
        let named = ModelList { models: vec![default], error: None };
        assert_eq!(stands_for(Some(&named)), Some("Opus 5.5"));
        assert!(shown(CLAUDE, Some(&named), "").first().is_some_and(|(id, name)| id.is_empty() && name.contains("Opus 5.5")));
    }

    #[test]
    fn a_bot_runs_on_claude_or_its_models_provider() {
        assert_eq!(connection_of(&bot("claude", "opus")), CLAUDE);
        assert_eq!(connection_of(&bot("codezal", "openrouter/moonshotai/kimi-k2")), "openrouter");
        let own = protocol::Provider { id: "custom".into(), name: "Own".into(), set: true, base_url: Some("http://ollama:11434/v1".into()) };
        assert_eq!(rail_name(&own), "ollama:11434");
        let named = protocol::Provider { id: "deepseek".into(), name: "DeepSeek".into(), set: true, base_url: None };
        assert_eq!(rail_name(&named), "DeepSeek");
    }

    #[test]
    fn a_picked_model_moves_the_bot_only_when_its_engine_changes() {
        let on_claude = bot("claude", "opus");
        let to_custom = change_for(&on_claude, "custom", "gemma3:12b", None).unwrap();
        assert_eq!((to_custom.model.as_deref(), to_custom.engine.as_deref()), (Some("custom/gemma3:12b"), Some("codezal")));
        let other_claude = change_for(&on_claude, CLAUDE, "sonnet", None).unwrap();
        assert_eq!((other_claude.model.as_deref(), other_claude.engine), (Some("sonnet"), None));
        assert!(change_for(&on_claude, CLAUDE, "opus", None).is_none());
        assert!(chosen(&on_claude, CLAUDE, "opus") && !chosen(&on_claude, CLAUDE, ""));

        let on_router = bot("codezal", "openrouter/moonshotai/kimi-k2");
        let back = change_for(&on_router, CLAUDE, "", None).unwrap();
        assert_eq!((back.model.as_deref(), back.engine.as_deref()), (Some(""), Some("claude")));
        let typed = change_for(&on_router, "openrouter", "z-ai/glm-5", None).unwrap();
        assert_eq!((typed.model.as_deref(), typed.engine), (Some("openrouter/z-ai/glm-5"), None));
        assert!(chosen(&on_router, "openrouter", "moonshotai/kimi-k2"));
        assert!(!chosen(&on_router, "custom", "moonshotai/kimi-k2") && !chosen(&on_router, CLAUDE, "moonshotai/kimi-k2"));
    }

    #[test]
    fn a_codex_models_name_is_kept_as_it_is_and_picking_one_moves_the_bot_to_codex() {
        let on_claude = bot("claude", "opus");
        let to_codex = change_for(&on_claude, CODEX, "gpt-5.6-luna", None).unwrap();
        assert_eq!((to_codex.model.as_deref(), to_codex.engine.as_deref()), (Some("gpt-5.6-luna"), Some("codex")));
        let on_codex = bot("codex", "gpt-5.6-luna");
        assert_eq!(connection_of(&on_codex), CODEX);
        assert!(chosen(&on_codex, CODEX, "gpt-5.6-luna") && !chosen(&on_codex, CLAUDE, "gpt-5.6-luna"));
        // Its default is a row of its own, as Claude's is.
        let back = change_for(&on_codex, CODEX, "", None).unwrap();
        assert_eq!((back.model.as_deref(), back.engine), (Some(""), None));
        let list = ModelList { models: vec![ModelChoice { id: String::new(), name: "Default".into(), efforts: None, ..Default::default() }, ModelChoice { id: "gpt-6-luna".into(), name: "GPT-6-Luna".into(), efforts: None, ..Default::default() }], error: None };
        assert_eq!(shown(CODEX, Some(&list), "").into_iter().map(|(id, _)| id).collect::<Vec<_>>(), ["", "gpt-6-luna"]);
    }

    #[test]
    fn another_coding_agents_models_keep_their_names_and_picking_one_moves_the_bot_to_that_agent() {
        let on_claude = bot("claude", "opus");
        let to_agent = change_for(&on_claude, "opencode", "opencode-go/kimi-k3", None).unwrap();
        assert_eq!((to_agent.model.as_deref(), to_agent.engine.as_deref()), (Some("opencode-go/kimi-k3"), Some("opencode")));
        let on_agent = bot("opencode", "opencode-go/kimi-k3");
        // The slash in the model's name is the agent's own provider, not a connection of ours.
        assert_eq!(connection_of(&on_agent), "opencode");
        assert!(own_models("opencode") && !own_models("openrouter"));
        assert!(chosen(&on_agent, "opencode", "opencode-go/kimi-k3") && !chosen(&on_agent, CLAUDE, "opencode-go/kimi-k3"));
        let back = change_for(&on_agent, "opencode", "", None).unwrap();
        assert_eq!((back.model.as_deref(), back.engine), (Some(""), None));
        // Every agent the protocol names is one the menu can show.
        assert!(protocol::AGENT_ENGINES.iter().all(|(id, _)| is_agent(id)) && !is_agent("codex") && !is_agent("claude"));
    }

    #[test]
    fn the_search_shows_claudes_default_once_and_enter_takes_the_first_row() {
        crate::text::for_tests();
        let m = |id: &str, name: &str| ModelChoice { id: id.into(), name: name.into(), efforts: None, ..Default::default() };
        let list = ModelList { models: vec![m("", "Default (recommended)"), m("opus", "Opus 5.5"), m("fable", "Fable 5.2")], error: None };
        let ids = |wanted: &str| shown(CLAUDE, Some(&list), wanted).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(""), ["", "opus", "fable"]);
        assert_eq!(ids("fa"), ["fable"], "the hidden default is not found by its name");
        assert_eq!(ids("var"), [""]);
    }

    #[test]
    fn an_effort_the_new_model_does_not_take_is_left_to_it() {
        let thinking = Bot { effort: Some("xhigh".into()), ..bot("claude", "opus") };
        let all: Vec<String> = protocol::EFFORTS.iter().map(|e| (*e).to_owned()).collect();
        assert_eq!(change_for(&thinking, CLAUDE, "sonnet", Some(&all)).unwrap().effort, None);
        assert_eq!(change_for(&thinking, CLAUDE, "sonnet", None).unwrap().effort, None, "unknown: kept");
        assert_eq!(change_for(&thinking, CLAUDE, "claude-haiku-4-5", Some(&[])).unwrap().effort.as_deref(), Some(""));
        assert_eq!(change_for(&bot("claude", "opus"), CLAUDE, "claude-haiku-4-5", Some(&[])).unwrap().effort, None);
    }
}
