//! The parts of a bot's page that say how it runs: what runs it and its model, how hard it thinks, and its advanced
//! settings, folded away until asked for. Those are what the bot may do without asking, its own browser and computer,
//! and the manager mark, each a card with what it means.
//!
//! The approval mode of a bot that exists is sent as soon as it is picked, like each rule: a permission is not
//! something to leave half-saved behind the Save button. On a bot still to be made it goes with the rest, right after
//! the bot is made, since the server makes a bot with full access.

use crate::botpage::{Rules, input, labelled};
use crate::models::{CLAUDE, CODEX};
use crate::panels::{BotPanel, Loaded};
use crate::text::t;
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};
use protocol::Bot;
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// A list as wide as half the page's column, and one as wide as all of it.
const HALF_W: f32 = 304.0;
const FULL_W: f32 = 624.0;

/// The engines every server offers a new bot; none is the server's default.
fn engines() -> [(&'static str, Option<&'static str>); 4] {
    [(t!("botpage_engine_default"), None), ("Claude", Some("claude")), ("Codex", Some("codex")), ("Codezal", Some("codezal"))]
}

pub(crate) fn engine_name(engine: Option<&str>) -> &str {
    match engine {
        Some("claude") | None => "Claude",
        Some("codezal") => "Codezal",
        Some("codex") => "Codex",
        Some("script") => t!("botpage_engine_script"),
        Some(other) => protocol::agent_name(other).unwrap_or(other),
    }
}

/// Where the models of a bot on `engine` are listed; none for Codezal, whose model is written with its provider.
pub(crate) fn model_source(engine: Option<&str>) -> Option<&str> {
    match engine {
        None | Some("claude") => Some(CLAUDE),
        Some("codex") => Some(CODEX),
        Some("codezal" | "script") => None,
        Some(agent) => Some(agent),
    }
}

/// Whether a bot on `engine` can ask before a step; the server's default engine is Claude.
pub(crate) fn can_ask(engine: Option<&str>) -> bool {
    matches!(engine, None | Some("claude" | "codex" | "script"))
}

/// Whether the engine makes a plan to approve first: Claude alone.
pub(crate) fn can_plan(engine: Option<&str>) -> bool {
    matches!(engine, None | Some("claude" | "script"))
}

/// The efforts the model picked takes: from its list once read, every effort while that is not known, none when
/// the model takes none.
fn efforts_for(s: &Host, f: &BotPanel) -> Vec<String> {
    let all = || protocol::EFFORTS.iter().map(|e| (*e).to_owned()).collect();
    let Some(source) = model_source(f.engine.as_deref()) else { return all() };
    let model = f.model.text.trim();
    s.model_lists
        .get(source)
        .and_then(|l| l.as_ref())
        .and_then(|l| l.models.iter().find(|m| m.id == model))
        .and_then(|m| m.efforts.clone())
        .unwrap_or_else(all)
}

/// A list built on the page's layer, as its trigger.
pub(crate) fn mounted(p: &Pal, select: Select) -> El {
    let mut trigger = el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}

/// What runs the bot, chosen when it is made, and its model, picked from what that connection lists.
pub(crate) fn engine_and_model(s: &Host, p: &Pal, f: &BotPanel, creating: bool) -> El {
    let agents = s.settings.agents.as_deref().unwrap_or_default();
    let engine = if creating {
        // The other coding agents the server has; one it lacks cannot run a bot.
        let mut choices: Vec<(String, Option<String>)> = engines().iter().map(|(l, id)| ((*l).to_owned(), id.map(str::to_owned))).collect();
        choices.extend(agents.iter().filter(|a| a.installed).map(|a| (a.name.clone(), Some(a.id.clone()))));
        let options: Vec<String> = choices.iter().map(|(l, _)| l.clone()).collect();
        let current = choices.iter().find(|(_, id)| *id == f.engine).map_or_else(|| options.first().cloned().unwrap_or_default(), |(l, _)| l.clone());
        let select = Select::new("bot-engine", &options)
            .label(t!("botpage_engine"))
            .current(Some(current.as_str()))
            .appearance(SelectAppearance::Field)
            .width(HALF_W)
            .menu_width(HALF_W)
            .open(f.engine_open)
            .on_toggle(|s: &mut Host| s.bot_panel.engine_open = !s.bot_panel.engine_open)
            .on_close(|s: &mut Host| s.bot_panel.engine_open = false)
            .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
                s.bot_panel.engine_open = false;
                let id = choices.iter().find(|(l, _)| l == chosen).and_then(|(_, id)| id.clone());
                s.pick_engine(id);
            });
        labelled(p, "engine", t!("botpage_engine"), None).child(mounted(p, select))
    } else {
        labelled(p, "engine", t!("botpage_engine"), None).child(
            el().key("engine-box")
                .w_full()
                .px(12.0)
                .py(9.0)
                .radius(12.0)
                .border(1.0, p.border_muted)
                .child(text(engine_name(f.engine.as_deref())).color(p.muted)),
        )
    };
    let engine = engine.child(text(connection_hint(f.engine.as_deref())).font(type_::LABEL).color(p.muted).wrap());
    let model = match model_source(f.engine.as_deref()) {
        Some(source) => model_list(s, p, f, source),
        None => labelled(p, "model", t!("botpage_model"), None)
            .child(input(p, "bot-model", t!("botpage_model"), t!("botpage_engine_default"), &f.model, false, |s| &mut s.bot_panel.model))
            .child(
                text(if f.engine.as_deref() == Some("codezal") { t!("botpage_model_hint_codezal") } else { t!("botpage_model_hint") })
                    .font(type_::LABEL)
                    .color(p.muted)
                    .wrap(),
            ),
    };
    row()
        .key("engine-model")
        .w_full()
        .gap(16.0)
        .items_start()
        .child(engine.w(0.0).grow(1.0).min_w(0.0))
        .child(model.w(0.0).grow(1.0).min_w(0.0))
}

/// What the connection picked is: the server's Claude login, an account of its own, or an agent on the server.
fn connection_hint(engine: Option<&str>) -> &'static str {
    match engine {
        None => t!("bot_form_engine_hint_default"),
        Some("claude") => t!("bot_form_engine_hint_claude"),
        Some("codex") => t!("bot_form_engine_hint_codex"),
        Some("codezal") => t!("bot_form_engine_hint_codezal"),
        Some("script") => t!("bot_form_engine_hint_script"),
        Some(_) => t!("bot_form_engine_hint_agent"),
    }
}

/// The models `source` lists, the connection's default first; a model written before that the list lacks stays.
fn model_list(s: &Host, p: &Pal, f: &BotPanel, source: &str) -> El {
    let list = s.model_lists.get(source).and_then(|l| l.as_ref());
    let mut choices: Vec<(String, String)> = vec![(String::new(), t!("botpage_engine_default").to_owned())];
    choices.extend(list.into_iter().flat_map(|l| &l.models).filter(|m| !m.id.is_empty()).map(|m| (m.id.clone(), m.name.clone())));
    let written = f.model.text.trim().to_owned();
    if !written.is_empty() && !choices.iter().any(|(id, _)| *id == written) {
        choices.push((written.clone(), written.clone()));
    }
    let options: Vec<String> = choices.iter().map(|(_, name)| name.clone()).collect();
    let current = choices.iter().find(|(id, _)| *id == written).map_or_else(|| options.first().cloned().unwrap_or_default(), |(_, name)| name.clone());
    let select = Select::new("bot-model", &options)
        .label(t!("botpage_model"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(HALF_W)
        .menu_width(HALF_W)
        .open(f.model_open)
        .on_toggle(|s: &mut Host| s.bot_panel.model_open = !s.bot_panel.model_open)
        .on_close(|s: &mut Host| s.bot_panel.model_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.model_open = false;
            let id = choices.iter().find(|(_, name)| name == chosen).map_or(String::new(), |(id, _)| id.clone());
            s.bot_panel.model = TextEdit::new(&id);
            // An effort the new model does not take is left to it.
            let takes = efforts_for(s, &s.bot_panel);
            if s.bot_panel.effort.as_ref().is_some_and(|e| !takes.contains(e)) {
                s.bot_panel.effort = None;
            }
        });
    let mut out = labelled(p, "model", t!("botpage_model"), None).child(mounted(p, select));
    let hint = match list {
        None => t!("bot_form_models_reading").to_owned(),
        Some(l) => l.error.clone().unwrap_or_else(|| t!("botpage_model_hint").to_owned()),
    };
    out = out.child(text(hint).font(type_::LABEL).color(p.muted).wrap());
    out
}

/// How hard the model thinks; nothing when the model picked takes no effort.
pub(crate) fn effort(s: &Host, p: &Pal, f: &BotPanel) -> Option<El> {
    let takes = efforts_for(s, f);
    if takes.is_empty() {
        return None;
    }
    let names = crate::models::effort_names();
    let choices: Vec<(Option<&'static str>, &'static str)> =
        names.iter().filter(|(e, _)| takes.iter().any(|t| t == e)).map(|(e, name)| (Some(*e), *name)).collect();
    let options: Vec<String> = choices.iter().map(|(_, name)| (*name).to_owned()).collect();
    // A bot that names no effort runs at medium (the server's default), or at the first it takes.
    let shown = f.effort.clone().or_else(|| Some("medium".into()));
    let current = choices.iter().find(|(e, _)| e.map(str::to_owned) == shown).map_or_else(|| options.first().cloned().unwrap_or_default(), |(_, name)| (*name).to_owned());
    let select = Select::new("bot-effort", &options)
        .label(t!("bot_form_effort"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(FULL_W)
        .menu_width(FULL_W)
        .open(f.effort_open)
        .on_toggle(|s: &mut Host| s.bot_panel.effort_open = !s.bot_panel.effort_open)
        .on_close(|s: &mut Host| s.bot_panel.effort_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.effort_open = false;
            s.bot_panel.effort = choices.iter().find(|(_, name)| *name == chosen).and_then(|(e, _)| e.map(str::to_owned));
        });
    Some(labelled(p, "effort", t!("bot_form_effort"), None).child(mounted(p, select)))
}

/// The voice the bot's replies are read aloud in, from this computer's, and a button to hear it; nothing where this
/// computer names no voices.
pub(crate) fn voice(p: &Pal, f: &BotPanel) -> Option<El> {
    let installed = crate::actions::voices();
    if installed.is_empty() {
        return None;
    }
    let default = t!("bot_form_voice_default");
    let mut options = vec![default.to_owned()];
    let mut details: Vec<Option<String>> = vec![None];
    // One kept from another computer stays chosen, marked as missing here.
    if let Some(v) = f.voice.as_deref().filter(|v| !installed.iter().any(|i| i.name == *v)) {
        options.push(v.to_owned());
        details.push(Some(t!("bot_form_voice_missing").to_owned()));
    }
    for v in installed {
        options.push(v.name.clone());
        details.push(Some(v.locale.clone()));
    }
    let current = f.voice.clone().unwrap_or_else(|| default.to_owned());
    let select = Select::new("bot-voice", &options)
        .details(&details)
        .label(t!("bot_form_voice"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(FULL_W - 120.0)
        .menu_width(FULL_W - 120.0)
        .open(f.voice_open)
        .on_toggle(|s: &mut Host| s.bot_panel.voice_open = !s.bot_panel.voice_open)
        .on_close(|s: &mut Host| s.bot_panel.voice_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.voice_open = false;
            s.bot_panel.voice = Some(chosen.to_owned()).filter(|c| c != default);
        });
    let listen = button(p, "bot-voice-listen", t!("bot_form_voice_listen"), Variant::Neutral, None, true).on_press_tx(
        |s: &mut Host, tx: &mut Tx| {
            let voice = s.bot_panel.voice.clone();
            let sample = crate::actions::voices()
                .iter()
                .find(|v| Some(&v.name) == voice.as_ref())
                .map(|v| v.sample.clone())
                .filter(|w| !w.is_empty())
                .unwrap_or_else(|| t!("bot_form_voice_sample").to_owned());
            if let Err(e) = s.actions.toggle_speech("voice-sample", &sample, voice.as_deref(), s.prefs.speech) {
                s.say(e, None);
            }
            tx.instant();
        },
    );
    Some(
        labelled(p, "voice", t!("bot_form_voice"), Some(t!("bot_form_voice_hint")))
            .child(row().key("voice-row").w_full().gap(8.0).center_y().child(mounted(p, select)).child(listen)),
    )
}

/// A card with a setting's name, what it means and its switch; a press anywhere on it flips the switch.
fn switch_card(p: &Pal, key: &str, title: &str, hint: &str, status: Option<(String, rune::Color)>, on: bool) -> El {
    card(p, key, title, hint, status).role("switch").child(shell::switch(p, &format!("{key}-switch"), on))
}

/// A card that only tells: what the bot has and whether it works here.
fn card(p: &Pal, key: &str, title: &str, hint: &str, status: Option<(String, rune::Color)>) -> El {
    let mut words = col()
        .key(format!("{key}-words"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(hint.to_owned()).font(type_::LABEL).color(p.muted).wrap());
    if let Some((line, color)) = status.filter(|(l, _)| !l.is_empty()) {
        words = words.child(text(line).key(format!("{key}-status")).font(type_::LABEL).color(color).wrap());
    }
    row()
        .key(format!("{key}-row"))
        .label(title.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(16.0)
        .radius(16.0)
        .center_y()
        .fill(shell::soft(p))
        .child(words)
}

/// Settings most bots leave alone, folded away until asked for.
#[allow(clippy::too_many_arguments)]
pub(crate) fn advanced(p: &Pal, f: &BotPanel, bot: Option<&Bot>, now: i64, managers: &[(String, String)], browser_profile: Option<El>, here: bool) -> El {
    let toggle = row()
        .key("advanced-toggle")
        .role("button")
        .label(t!("botpage_advanced"))
        .w_full()
        .py(4.0)
        .gap(12.0)
        .center_y()
        .child(
            col()
                .key("advanced-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(t!("botpage_advanced")).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("bot_form_advanced_hint")).font(type_::LABEL).color(p.muted)),
        )
        .child(icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if f.advanced { std::f32::consts::PI } else { 0.0 }))
        .on_press(|s: &mut Host| s.bot_panel.advanced = !s.bot_panel.advanced);
    let mut out = col().key("advanced").w_full().gap(12.0).child(toggle);
    if !f.advanced {
        return out;
    }
    if let Some(mode) = approval(p, f, bot) {
        out = out.child(mode).children(reviewer(p, f, bot));
    }
    // How far it reaches in the owner's own chats: the whole computer, or its folders as everywhere else.
    if let Some(b) = bot {
        let on = b.folder_only;
        out = out.child(
            switch_card(p, "folder-only", t!("bot_form_folder_only"), t!("bot_form_folder_only_hint"), None, on).on_press(move |s: &mut Host| s.set_folder_only(!on)),
        );
    }
    if let Some(bot) = bot.filter(|b| b.approval.as_deref() == Some("ask")) {
        out = out
            .child(rule_list(p, "allow", t!("botpage_allow_title"), t!("botpage_allow_hint"), &bot.allow_rules, &f.allow_rule, |s| &mut s.bot_panel.allow_rule, Rules::Allow))
            .child(rule_list(p, "ask", t!("botpage_ask_title"), t!("botpage_ask_hint"), &bot.ask_rules, &f.ask_rule, |s| &mut s.bot_panel.ask_rule, Rules::Ask))
            .child(rule_list(p, "block", t!("botpage_block_title"), t!("botpage_block_hint"), &bot.block_rules, &f.block_rule, |s| &mut s.bot_panel.block_rule, Rules::Block));
    }
    // The browser switch and the computer's image and sleep are left out: the bot browses when it needs to, and the
    // rest is a machine's detail most people never need. An instructions document is shown only for a bot that was
    // given one before, so it can still be changed and its new text still be taken; a project folder, also for a bot
    // kept to its folders, which reaches a project of the person's only through it.
    let doc = bot.filter(|b| b.instructions_doc.is_some()).map(|b| crate::instructions_doc::field(p, f, Some(b), now));
    let folder = bot.filter(|b| b.project_dir.is_some() || b.folder_only).map(|_| project_dir(p, f));
    // Folders kept as they are, for a bot that works in a folder of the person's or reaches the whole computer (given
    // only to its owner).
    let locked = bot.filter(|b| b.project_dir.is_some() || !b.locked_dirs.is_empty() || !b.folder_only).map(|b| {
        rule_list(p, "locked", t!("botpage_locked_title"), t!("botpage_locked_hint"), &b.locked_dirs, &f.locked_dir, |s| &mut s.bot_panel.locked_dir, Rules::Locked)
    });
    let own_computer = bot.filter(|_| here).map(|b| {
        let on = b.computer == Some(true);
        switch_card(p, "own-computer", t!("botpage_computer_own"), t!("botpage_computer_own_hint"), None, on)
            .on_press(move |s: &mut Host| s.set_own_computer(!on))
    });
    out = out.children(doc).children(folder).children(locked).children(browser_profile).children(own_computer).children(reset_computer(f, p, bot.is_some()));
    out.child(
        switch_card(p, "manager", t!("botpage_manager"), t!("botpage_manager_hint"), None, f.manager)
            .on_press(|s: &mut Host| s.bot_panel.manager = !s.bot_panel.manager),
    )
    .children(reports_to(p, f, managers))
}

/// The manager bot it reports to, which answers the questions it asks; offered when the bot is not a manager itself
/// and the person has one.
fn reports_to(p: &Pal, f: &BotPanel, managers: &[(String, String)]) -> Option<El> {
    if f.manager || (managers.is_empty() && f.reports_to.is_none()) {
        return None;
    }
    let none = t!("bot_form_reports_to_none");
    let mut choices: Vec<(Option<String>, String)> = vec![(None, none.to_owned())];
    choices.extend(managers.iter().map(|(id, name)| (Some(id.clone()), name.clone())));
    let options: Vec<String> = choices.iter().map(|(_, name)| name.clone()).collect();
    let current = choices.iter().find(|(id, _)| *id == f.reports_to).map_or(none.to_owned(), |(_, name)| name.clone());
    let select = Select::new("bot-reports-to", &options)
        .label(t!("bot_form_reports_to"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(HALF_W)
        .menu_width(HALF_W)
        .open(f.reports_to_open)
        .on_toggle(|s: &mut Host| s.bot_panel.reports_to_open = !s.bot_panel.reports_to_open)
        .on_close(|s: &mut Host| s.bot_panel.reports_to_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.reports_to_open = false;
            s.bot_panel.reports_to = choices.iter().find(|(_, name)| name == chosen).and_then(|(id, _)| id.clone());
        });
    Some(labelled(p, "reports-to", t!("bot_form_reports_to"), Some(t!("bot_form_reports_to_hint"))).w(HALF_W).child(mounted(p, select)))
}

/// Whether the bot works on its own or asks before a step, with what that means; nothing on an engine that cannot
/// ask.
fn approval(p: &Pal, f: &BotPanel, bot: Option<&Bot>) -> Option<El> {
    if !can_ask(f.engine.as_deref()) {
        return None;
    }
    let mode: &'static str = match bot {
        Some(b) => match b.approval.as_deref() {
            Some("ask") => "ask",
            Some("plan") => "plan",
            _ => "full",
        },
        None if f.plan_first => "plan",
        None if f.ask_first => "ask",
        None => "full",
    };
    let mut modes = vec![("full", t!("bot_form_mode_full")), ("ask", t!("bot_form_mode_ask"))];
    if can_plan(f.engine.as_deref()) || mode == "plan" {
        modes.push(("plan", t!("bot_form_mode_plan")));
    }
    let options: Vec<String> = modes.iter().map(|(_, name)| (*name).to_owned()).collect();
    let current = modes.iter().find(|(id, _)| *id == mode).map_or(t!("bot_form_mode_full"), |(_, name)| name);
    let made = bot.is_some();
    let select = Select::new("bot-approval", &options)
        .label(t!("bot_form_mode"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(HALF_W)
        .menu_width(HALF_W)
        .open(f.approval_open)
        .on_toggle(|s: &mut Host| s.bot_panel.approval_open = !s.bot_panel.approval_open)
        .on_close(|s: &mut Host| s.bot_panel.approval_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.approval_open = false;
            let Some(&(picked, _)) = modes.iter().find(|(_, name)| *name == chosen) else { return };
            if made {
                if picked != mode {
                    s.set_approval(picked);
                }
            } else {
                s.bot_panel.ask_first = picked == "ask";
                s.bot_panel.plan_first = picked == "plan";
            }
        });
    let hint = match mode {
        "ask" => t!("bot_form_mode_ask_hint"),
        "plan" => t!("bot_form_mode_plan_hint"),
        _ => t!("bot_form_mode_full_hint"),
    };
    Some(
        labelled(p, "approval", t!("bot_form_mode"), None)
            .w(HALF_W)
            .child(mounted(p, select))
            .child(text(hint).font(type_::LABEL).color(p.muted).wrap()),
    )
}

/// Who looks at a step while its approval card waits; offered while the bot asks first, the only time a card waits,
/// and kept in sight while one is set, so it can be turned off before it starts again with asking.
fn reviewer(p: &Pal, f: &BotPanel, bot: Option<&Bot>) -> Option<El> {
    let asking = bot.map_or(f.ask_first || f.plan_first, |b| matches!(b.approval.as_deref(), Some("ask" | "plan")));
    if !asking && f.reviewer.is_none() {
        return None;
    }
    let choices = [(None, t!("bot_form_reviewer_off")), (Some(REVIEWER_CLAUDE), t!("bot_form_reviewer_claude"))];
    let options: Vec<String> = choices.iter().map(|(_, name)| (*name).to_owned()).collect();
    let current = choices.iter().find(|(id, _)| *id == f.reviewer.as_deref()).map_or(choices[0].1, |(_, name)| name);
    let select = Select::new("bot-reviewer", &options)
        .label(t!("bot_form_reviewer"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(HALF_W)
        .menu_width(HALF_W)
        .open(f.reviewer_open)
        .on_toggle(|s: &mut Host| s.bot_panel.reviewer_open = !s.bot_panel.reviewer_open)
        .on_close(|s: &mut Host| s.bot_panel.reviewer_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.reviewer_open = false;
            s.bot_panel.reviewer = choices.iter().find(|(_, name)| *name == chosen).and_then(|(id, _)| id.map(str::to_owned));
        });
    let hint = if asking { t!("bot_form_reviewer_hint") } else { t!("bot_form_reviewer_idle") };
    Some(labelled(p, "reviewer", t!("bot_form_reviewer"), Some(hint)).w(HALF_W).child(mounted(p, select)))
}

/// The reviewer setting for Claude's small model.
const REVIEWER_CLAUDE: &str = "claude";

/// The folder on the server's computer the bot works in, written or chosen.
fn project_dir(p: &Pal, f: &BotPanel) -> El {
    let field = el().key("project-dir-field").grow(1.0).min_w(0.0).child(input(
        p,
        "project-dir",
        t!("bot_form_project_dir"),
        t!("bot_form_project_dir_placeholder"),
        &f.project_dir,
        false,
        |s| &mut s.bot_panel.project_dir,
    ));
    let pick = button(p, "project-dir-pick", t!("bot_form_project_dir_pick"), Variant::Neutral, None, !f.busy)
        .on_press_tx(|s: &mut Host, tx: &mut Tx| s.pick_project_dir(tx));
    labelled(p, "project-dir", t!("bot_form_project_dir"), Some(t!("bot_form_project_dir_hint")))
        .child(row().key("project-dir-row").w_full().gap(8.0).center_y().child(field).child(pick))
}

/// For a bot that has a computer, a way to start it afresh when it has gone wrong: the computer goes with its files
/// and is made new when next used.
fn reset_computer(f: &BotPanel, p: &Pal, made: bool) -> Option<El> {
    made.then(|| {
        row().key("computer-reset-row").w_full().child(
            button(p, "computer-reset", t!("botpage_computer_reset"), Variant::Neutral, None, !f.busy).on_press(|s: &mut Host| s.ask_reset_computer()),
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn rule_list(p: &Pal, key: &str, title: &str, hint: &str, rules: &[String], edit: &TextEdit, get: fn(&mut Host) -> &mut TextEdit, which: Rules) -> El {
    let mut list = col().key(format!("rules-{key}")).w_full().gap(0.0).radius(16.0).fill(shell::soft(p));
    for (i, rule) in rules.iter().enumerate() {
        let gone = rule.clone();
        list = list.child(
            row()
                .key(format!("rule-{key}-{i}"))
                .w_full()
                .min_h(44.0)
                .px(16.0)
                .py(6.0)
                .gap(12.0)
                .center_y()
                .child(text(rule.clone()).color(p.text).truncate().grow(1.0).min_w(0.0))
                .child(
                    button(p, &format!("rule-{key}-drop-{i}"), t!("botpage_rule_remove"), Variant::Neutral, None, true)
                        .on_press(move |s: &mut Host| s.change_rules(which, gone.clone(), false)),
                ),
        );
    }
    if rules.is_empty() {
        list = list.child(row().key(format!("rules-{key}-empty")).w_full().px(16.0).py(12.0).child(text(t!("botpage_no_rules")).font(type_::LABEL).color(p.muted)));
    }
    let adding = row()
        .key(format!("rule-{key}-add"))
        .w_full()
        .gap(8.0)
        .items_start()
        .child(input(p, &format!("rule-{key}"), title, if matches!(which, Rules::Locked) { t!("botpage_locked_placeholder") } else { t!("botpage_rule_placeholder") }, edit, false, get).w(0.0).grow(1.0).min_w(0.0))
        .child(button(p, &format!("rule-{key}-add-button"), t!("botpage_rule_add"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
            let edit = match which {
                Rules::Allow => &mut s.bot_panel.allow_rule,
                Rules::Ask => &mut s.bot_panel.ask_rule,
                Rules::Block => &mut s.bot_panel.block_rule,
                Rules::Locked => &mut s.bot_panel.locked_dir,
            };
            let written = edit.text.clone();
            *edit = TextEdit::new("");
            s.change_rules(which, written, true);
        }));
    labelled(p, &format!("rules-{key}-box"), title, Some(hint)).child(list).child(adding)
}

/// What is sent right after a bot is made: the settings the server makes a bot without, none when the page left them
/// all as a new bot has them. Asking first goes alone and first, so a computer image or another setting the server
/// turns down cannot leave a bot meant to ask with full access.
pub(crate) fn after_making(f: &BotPanel) -> Vec<protocol::UpdateBot> {
    let image = f.computer_image.text.trim();
    let asking = protocol::UpdateBot {
        approval: if f.plan_first && can_plan(f.engine.as_deref()) {
            Some("plan".to_owned())
        } else {
            (f.ask_first && can_ask(f.engine.as_deref())).then(|| "ask".to_owned())
        },
        ..Default::default()
    };
    // Alone, so a folder the server turns down leaves the other settings given.
    let project = protocol::UpdateBot {
        project_dir: Some(f.project_dir.text.trim().to_owned()).filter(|d| !d.is_empty()),
        ..Default::default()
    };
    // Alone too: an address the server turns down, or one it cannot read, keeps the instructions written.
    let document = protocol::UpdateBot {
        instructions_url: Some(f.instructions_url.text.trim().to_owned()).filter(|u| !u.is_empty()),
        ..Default::default()
    };
    let rest = protocol::UpdateBot {
        manager: f.manager.then_some(true),
        effort: f.effort.clone(),
        browser: f.browser.then_some(true),
        computer_image: (!image.is_empty()).then(|| image.to_owned()),
        reports_to: f.reports_to.clone().filter(|_| !f.manager),
        reviewer: f.reviewer.clone(),
        voice: f.voice.clone(),
        ..Default::default()
    };
    [asking, rest, project, document].into_iter().filter(|c| *c != protocol::UpdateBot::default()).collect()
}

impl Host {
    /// Another engine for the bot being made: the model written for the old one goes, and the new one's list is read.
    pub(crate) fn pick_engine(&mut self, engine: Option<String>) {
        if self.bot_panel.engine == engine {
            return;
        }
        self.bot_panel.model = TextEdit::new("");
        self.bot_panel.effort = None;
        if !can_ask(engine.as_deref()) {
            self.bot_panel.ask_first = false;
        }
        if !can_plan(engine.as_deref()) {
            self.bot_panel.plan_first = false;
        }
        self.bot_panel.engine = engine;
        self.read_form_models();
    }

    /// Asks for the bot's project folder in the system's folder dialog.
    pub(crate) fn pick_project_dir(&mut self, tx: &mut Tx) {
        tx.open_folder(rune::FileDialogOptions::new(), |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            match picked {
                Ok(Some(path)) => s.bot_panel.project_dir = TextEdit::new(&path.display().to_string()),
                Ok(None) => {}
                Err(e) => s.note_here(t!("bot_form_project_dir_pick_failed", why = e)),
            }
            s.rebuild();
            tx.instant();
        });
    }

    /// Reads the model list of the page's engine, once.
    pub(crate) fn read_form_models(&mut self) {
        if let Some(source) = model_source(self.bot_panel.engine.as_deref()) {
            let source = source.to_owned();
            self.read_models(&source);
        }
    }

    /// Switches the bot between full access and asking first, at once.
    pub(crate) fn set_approval(&mut self, mode: &str) {
        let (api, id) = (self.api.clone(), self.bot_panel.bot.clone());
        let change = protocol::UpdateBot { approval: Some(mode.to_owned()), ..Default::default() };
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&id, &change).await?)) });
    }

    /// Keeps the bot to its own folders in the owner's chats too, or lets it reach the whole computer there, at once.
    pub(crate) fn set_folder_only(&mut self, on: bool) {
        let (api, id) = (self.api.clone(), self.bot_panel.bot.clone());
        let change = protocol::UpdateBot { folder_only: Some(on), ..Default::default() };
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&id, &change).await?)) });
    }

    /// Gives the bot a computer of its own on this computer's server, or takes it, at once; its files stay.
    pub(crate) fn set_own_computer(&mut self, on: bool) {
        let (api, id) = (self.api.clone(), self.bot_panel.bot.clone());
        let change = protocol::UpdateBot { computer: Some(on), ..Default::default() };
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&id, &change).await?)) });
    }

    /// Removing the computer takes its files with it, so the owner is asked first.
    pub(crate) fn ask_reset_computer(&mut self) {
        self.asking = Some(Ask::Yes {
            title: t!("botpage_computer_reset").into(),
            words: t!("botpage_computer_reset_words").into(),
            yes: t!("botpage_reset"),
            then: YesFor::ResetComputer(self.bot_panel.bot.clone()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_bot_left_as_it_comes_sends_nothing_after_it_is_made() {
        assert!(after_making(&BotPanel::default()).is_empty());
    }

    #[test]
    fn asking_first_goes_alone_before_the_rest_of_what_a_new_bot_is_given() {
        let f = BotPanel {
            manager: true,
            effort: Some("high".into()),
            ask_first: true,
            browser: true,
            computer_image: TextEdit::new(" ubuntu:24.04 "),
            ..Default::default()
        };
        let changes = after_making(&f);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0], protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() });
        let rest = &changes[1];
        assert_eq!(rest.approval, None);
        assert_eq!(rest.manager, Some(true));
        assert_eq!(rest.effort.as_deref(), Some("high"));
        assert_eq!((rest.browser, rest.computer), (Some(true), None));
        assert_eq!(rest.computer_image.as_deref(), Some("ubuntu:24.04"));
        assert_eq!(rest.project_dir, None);
    }

    #[test]
    fn a_project_folder_goes_alone_so_one_turned_down_leaves_the_rest_given() {
        let f = BotPanel { manager: true, project_dir: TextEdit::new(" /Users/me/app "), ..Default::default() };
        let changes = after_making(&f);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].manager, Some(true));
        assert_eq!(changes[1], protocol::UpdateBot { project_dir: Some("/Users/me/app".into()), ..Default::default() });
    }

    #[test]
    fn asking_first_is_not_sent_for_an_engine_that_cannot_ask() {
        let f = BotPanel { ask_first: true, engine: Some("codezal".into()), ..Default::default() };
        assert!(after_making(&f).is_empty());
        assert!(can_ask(None) && can_ask(Some("codex")) && !can_ask(Some("gemini")));
    }

    #[test]
    fn a_bot_on_codezal_writes_its_model_and_one_on_an_agent_picks_from_its_list() {
        assert_eq!(model_source(None), Some(CLAUDE));
        assert_eq!(model_source(Some("codezal")), None);
        assert_eq!(model_source(Some("gemini")), Some("gemini"));
    }
}
