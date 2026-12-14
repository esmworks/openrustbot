//! A routine's settings besides what it does and when: the last day it runs, the values its words name, what a time
//! that came while the server was off does, the last report it builds on, a run as the server starts and the model
//! its runs use. Also the saved versions of what it does, the address that starts it from outside and the command
//! that starts it from a terminal. The list view shows the fields on the page; the flow view in a window.

use protocol::{Missed, RoutineInput, RoutineSettings, RoutineVersion, RunPlace};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::{Dialog, Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::panels::{self, Loaded};
use crate::text::{plural, t};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};

/// The most inputs a routine has, as the server keeps them.
pub const INPUTS_MAX: usize = 20;

/// An input as it is being written.
#[derive(Default)]
pub struct InputRow {
    pub name: TextEdit,
    pub value: TextEdit,
}

/// The settings as they are being written.
#[derive(Default)]
pub struct Draft {
    pub ends: bool,
    pub ends_on: TextEdit,
    pub inputs: Vec<InputRow>,
    pub missed: Missed,
    pub missed_open: bool,
    pub carry_report: bool,
    pub on_startup: bool,
    pub report_only: bool,
    pub skip_at_limit: bool,
    /// The secret its webhook's sender signs with.
    pub hook_secret: TextEdit,
    /// Which webhook calls start a run.
    pub hook_filter: TextEdit,
    /// The chat app its answers also go to (`slack`, `discord`, `teams`), empty for none, and the channel there.
    pub send_app: String,
    pub send_app_open: bool,
    pub send_channel: TextEdit,
    /// Its runs write in its own chat rather than the bot's main chat.
    pub apart: bool,
    /// Each run gets a new chat of its own, not the routine's one.
    pub each: bool,
    pub model: TextEdit,
    pub watch: TextEdit,
    /// The connection tool watched instead of a page.
    pub watch_tool: crate::routine_watch_tool::Draft,
    /// The page read first, with no AI, and the words it must hold.
    pub check: TextEdit,
    pub check_holds: TextEdit,
    /// How many minutes later a time the page held back is looked at again; none skips it.
    pub check_again: Option<u32>,
    pub check_again_open: bool,
    /// A path in the bot's folder that must be there and not empty, and what must have arrived since the last run.
    pub check_file: TextEdit,
    pub arrived_mail: bool,
    pub arrived_whatsapp: bool,
    /// What starts it besides its time.
    pub triggers: crate::routine_triggers::Draft,
    /// A call is posted in its chat as it came, with no run.
    pub hook_post: bool,
    /// The app the person opened in the list of apps that call a web address.
    pub hook_app: Option<&'static str>,
    /// More checks before a run, what a held-back time says, and the gate before a run from outside.
    pub checks: crate::routine_checks::Draft,
    /// The settings as they came, so a field this page does not write is saved as it was.
    base: RoutineSettings,
    /// What an edit of a row that is gone writes into, so a late keystroke has somewhere to go.
    spare: TextEdit,
}

impl Draft {
    pub fn of(s: &RoutineSettings) -> Draft {
        Draft {
            ends: s.ends_on.is_some(),
            ends_on: TextEdit::new(s.ends_on.as_deref().unwrap_or("")),
            inputs: s.inputs.iter().map(|i| InputRow { name: TextEdit::new(&i.name), value: TextEdit::new(&i.value) }).collect(),
            missed: s.missed,
            carry_report: s.carry_report,
            on_startup: s.on_startup,
            report_only: s.report_only,
            skip_at_limit: s.skip_at_limit,
            hook_secret: TextEdit::new(s.hook_secret.as_deref().unwrap_or("")),
            hook_filter: TextEdit::new(s.hook_filter.as_deref().unwrap_or("")),
            send_app: s.send_to.as_ref().map(|p| p.app.clone()).unwrap_or_default(),
            send_app_open: false,
            send_channel: TextEdit::new(s.send_to.as_ref().map_or("", |p| p.channel.as_str())),
            apart: matches!(s.run_in, RunPlace::Own | RunPlace::Each),
            each: s.run_in == RunPlace::Each,
            model: TextEdit::new(s.model.as_deref().unwrap_or("")),
            watch: TextEdit::new(s.watch_url.as_deref().unwrap_or("")),
            watch_tool: crate::routine_watch_tool::Draft::of(s),
            check: TextEdit::new(s.check_url.as_deref().unwrap_or("")),
            check_holds: TextEdit::new(s.check_holds.as_deref().unwrap_or("")),
            check_again: s.check_again_minutes,
            check_file: TextEdit::new(s.check_file.as_deref().unwrap_or("")),
            arrived_mail: s.check_arrived.iter().any(|a| a == "mail"),
            arrived_whatsapp: s.check_arrived.iter().any(|a| a == "whatsapp"),
            triggers: crate::routine_triggers::Draft::of(s),
            hook_post: s.hook_post,
            checks: crate::routine_checks::Draft::of(&s.checks, s.otherwise.as_deref(), s.gate),
            base: s.clone(),
            ..Default::default()
        }
    }

    /// The settings as written, or why they cannot be. A row with neither a name nor a value is left out.
    pub fn settings(&self) -> Result<RoutineSettings, String> {
        let ends_on = if self.ends {
            let d = self.ends_on.text.trim();
            if !date_ok(d) {
                return Err(t!("routine_settings_date_format").into());
            }
            Some(d.to_owned())
        } else {
            None
        };
        let mut inputs: Vec<RoutineInput> = Vec::new();
        for r in &self.inputs {
            let name = r.name.text.trim();
            if name.is_empty() && r.value.text.trim().is_empty() {
                continue;
            }
            if !name_ok(name) {
                return Err(t!("routine_settings_input_name", name = name));
            }
            if inputs.iter().any(|i| i.name == name) {
                return Err(t!("routine_settings_input_twice", name = name));
            }
            inputs.push(RoutineInput { name: name.to_owned(), value: r.value.text.clone() });
        }
        let model = Some(self.model.text.trim().to_owned()).filter(|m| !m.is_empty());
        let watch_url = Some(self.watch.text.trim().to_owned()).filter(|u| !u.is_empty());
        if watch_url.as_deref().is_some_and(|u| !(u.starts_with("https://") || u.starts_with("http://")) || u.contains(char::is_whitespace)) {
            return Err(t!("routine_steps_watch_format").into());
        }
        let watch_tool = self.watch_tool.setting()?;
        if watch_url.is_some() && watch_tool.is_some() {
            return Err(t!("routine_watch_tool_or_page").into());
        }
        let check_url = Some(self.check.text.trim().to_owned()).filter(|u| !u.is_empty());
        if check_url.as_deref().is_some_and(|u| !(u.starts_with("https://") || u.starts_with("http://")) || u.contains(char::is_whitespace)) {
            return Err(t!("routine_steps_check_format").into());
        }
        let check_holds = Some(self.check_holds.text.trim().to_owned()).filter(|w| !w.is_empty() && check_url.is_some());
        let check_file = Some(self.check_file.text.trim().to_owned()).filter(|f| !f.is_empty());
        if check_file.as_deref().is_some_and(|f| f.starts_with('/') || f.split(['/', '\\']).any(|part| part == "..")) {
            return Err(t!("routine_check_file_format").into());
        }
        let check_arrived: Vec<String> = [(self.arrived_mail, "mail"), (self.arrived_whatsapp, "whatsapp")].into_iter().filter(|(on, _)| *on).map(|(_, a)| a.to_owned()).collect();
        let (more, otherwise) = self.checks.written()?;
        let checks = check_url.is_some() || check_file.is_some() || !check_arrived.is_empty() || self.triggers.checks() || !more.is_empty();
        let mut settings = RoutineSettings {
            ends_on,
            inputs,
            missed: self.missed,
            carry_report: self.carry_report,
            on_startup: self.on_startup,
            model,
            watch_url,
            watch_tool,
            check_again_minutes: self.check_again.filter(|_| checks),
            check_file,
            check_arrived,
            check_url,
            check_holds,
            report_only: self.report_only,
            skip_at_limit: self.skip_at_limit,
            hook_secret: Some(self.hook_secret.text.trim().to_owned()).filter(|k| !k.is_empty()),
            hook_filter: Some(self.hook_filter.text.trim().to_owned()).filter(|k| !k.is_empty()),
            send_to: Some(self.send_channel.text.trim())
                .filter(|c| !c.is_empty() && !self.send_app.is_empty())
                .map(|c| protocol::ResultPlace { app: self.send_app.clone(), channel: c.to_owned() }),
            run_in: match (self.each, self.apart) {
                (true, _) => RunPlace::Each,
                (false, true) => RunPlace::Own,
                (false, false) => RunPlace::Chat,
            },
            hook_post: self.hook_post,
            otherwise: otherwise.filter(|_| checks),
            checks: more,
            gate: self.checks.gate,
            ..self.base.clone()
        };
        self.triggers.apply(&mut settings)?;
        Ok(settings)
    }
}

/// `2026-12-31`: a day that is on the calendar.
fn date_ok(d: &str) -> bool {
    let parts: Vec<&str> = d.split('-').collect();
    let [y, m, day] = parts[..] else { return false };
    let num = |s: &str, len: usize| (s.len() == len && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten();
    let (Some(y), Some(m), Some(day)) = (num(y, 4), num(m, 2), num(day, 2)) else { return false };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&day)
}

/// A name the words can write as `{{name}}`: a letter or `_` first, then letters, digits and `_`, as the server
/// takes it.
fn name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_') && name.len() <= 40
}

/// A window open over the routine's page besides a box's.
pub enum Sheet {
    /// Its triggers and settings, from the flow view.
    Settings,
    /// Its saved versions, while they are read and after.
    Versions(Option<Vec<RoutineVersion>>),
}

impl Host {
    pub(crate) fn open_sheet(&mut self, sheet: Sheet) {
        let f = &mut self.routine_page;
        f.menu = None;
        let versions = matches!(sheet, Sheet::Versions(_));
        f.sheet = Some(sheet);
        if versions && let Some(id) = f.saved.as_ref().map(|r| r.id.clone()) {
            let api = self.api.clone();
            self.job(async move {
                let list = api.routine_versions(&id).await?.versions;
                Ok(Loaded::Versions(id, list))
            });
        }
    }

    pub(crate) fn versions_loaded(&mut self, routine: String, list: Vec<RoutineVersion>) {
        let f = &mut self.routine_page;
        if f.saved.as_ref().is_some_and(|r| r.id == routine) && matches!(f.sheet, Some(Sheet::Versions(_))) {
            // A look opened by name shows the newest save's changes.
            if f.version_diff.as_deref() == Some("") {
                f.version_diff = list.first().map(|v| v.id.clone());
            }
            f.sheet = Some(Sheet::Versions(Some(list)));
        }
    }

    /// Writes a saved version's prompt, steps, model and checks into the page, or its prompt alone; a save keeps
    /// them.
    fn restore_version(&mut self, v: RoutineVersion, whole: bool) {
        let f = &mut self.routine_page;
        f.prompt = TextEdit::new(&v.prompt);
        if whole {
            f.steps = v.steps;
            f.set.model = TextEdit::new(v.model.as_deref().unwrap_or(""));
            // A version kept before versions held checks leaves the present ones.
            if let Some(checks) = &v.checks {
                let (otherwise, gate) = (f.set.checks.otherwise.text.clone(), f.set.checks.gate);
                f.set.checks = crate::routine_checks::Draft::of(checks, Some(&otherwise), gate);
            }
        }
        f.sheet = None;
        self.said = Some(t!("routine_settings_restored").into());
    }

    /// Starts a run now with the values written in the inputs, saved or not.
    fn run_with_inputs(&mut self) {
        let Some(id) = self.routine_page.saved.as_ref().map(|r| r.id.clone()) else { return };
        let inputs = match self.routine_page.set.settings() {
            Ok(s) => s.inputs,
            Err(why) => {
                self.said = Some(why);
                return;
            }
        };
        // The server takes values only for the names the saved routine has: a name not saved yet would reach the
        // run as written, so it is saved first.
        let saved = self.routine_page.saved.as_ref().map(|r| r.settings.inputs.iter().map(|i| i.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
        if inputs.iter().any(|i| !saved.contains(&i.name)) {
            self.said = Some(t!("routine_settings_save_first").into());
            return;
        }
        let given = Some(self.routine_page.run_given.text.trim().to_owned()).filter(|g| !g.is_empty());
        let api = self.api.clone();
        self.act(async move {
            api.run_routine_with(&id, inputs, given).await?;
            Ok(Loaded::Told(t!("panels_routine_started").into()))
        });
    }

    /// Makes a copy of the routine, off, and opens it: a variant is tried without touching what runs.
    pub(crate) fn copy_routine(&mut self) {
        let Some(id) = self.routine_page.saved.as_ref().map(|r| r.id.clone()) else { return };
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::RoutineCopied(api.copy_routine(&id).await?)) });
    }

    pub(crate) fn routine_copied(&mut self, r: protocol::Routine) {
        self.store.apply(protocol::ServerMsg::Routine { rev: 0, routine: Box::new(r.clone()) });
        self.open_routine(Some(&r.id), &r.bot);
        self.said = Some(t!("routine_copied").into());
    }

    /// Makes the address that starts the routine from outside, or makes it anew.
    pub(crate) fn new_webhook(&mut self, routine: String) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Webhook(api.new_routine_webhook(&routine).await?)) });
    }

    pub(crate) fn drop_webhook(&mut self, routine: String) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Webhook(api.drop_routine_webhook(&routine).await?)) });
    }

    /// The address changed: only it is taken, so what is being written on the page stays.
    pub(crate) fn webhook_changed(&mut self, r: protocol::Routine) {
        if let Some(saved) = &mut self.routine_page.saved
            && saved.id == r.id
        {
            saved.webhook = r.webhook.clone();
        }
        self.store.apply(protocol::ServerMsg::Routine { rev: 0, routine: Box::new(r) });
    }

    fn ask_webhook(&mut self, renew: bool) {
        let Some(id) = self.routine_page.saved.as_ref().map(|r| r.id.clone()) else { return };
        self.asking = Some(Ask::Yes {
            title: if renew { t!("routine_settings_hook_renew_title") } else { t!("routine_settings_hook_drop_title") }.into(),
            words: t!("routine_settings_hook_old_stops").into(),
            yes: if renew { t!("routine_settings_hook_renew") } else { t!("routine_settings_hook_drop") },
            then: if renew { YesFor::RenewWebhook(id) } else { YesFor::DropWebhook(id) },
        });
    }
}

/// A row's name or value, by its place; a row that is gone writes into the spare.
fn row_edit(i: usize, value: bool) -> impl for<'a> Fn(&'a mut Host) -> &'a mut TextEdit + 'static {
    move |s: &mut Host| {
        let set = &mut s.routine_page.set;
        match set.inputs.get_mut(i) {
            Some(r) => {
                if value { &mut r.value } else { &mut r.name }
            }
            None => &mut set.spare,
        }
    }
}

/// A single-line field in the page's box.
pub(crate) fn boxed(p: &Pal, key: String, label: &str, placeholder: &str, value: &TextEdit, edit: impl for<'a> Fn(&'a mut Host) -> &'a mut TextEdit + 'static) -> El {
    let field = text_input(value, type_::BODY).key(format!("{key}-input")).label(label.to_owned()).color(p.text).placeholder(placeholder, p.faint).single_line().on_edit(edit);
    el().key(format!("{key}-box")).w_full().px(12.0).py(9.0).radius(12.0).fill(p.layer1).border(1.0, p.border).child(field.grow(1.0))
}

/// A card with a title, a line under it and a switch; a press anywhere on it flips the switch.
pub(crate) fn switch_card(p: &Pal, key: &str, title: &str, hint: &str, on: bool, flip: fn(&mut Draft)) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(16.0)
        .radius(16.0)
        .center_y()
        .fill(shell::soft(p))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(hint.to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(shell::switch(p, &format!("{key}-switch"), on))
        .on_press(move |s: &mut Host| flip(&mut s.routine_page.set))
}

/// Whether its runs write in its own chat. A routine with a model of its own or that only tells runs there whatever
/// the switch says, so the switch shows on and says why.
fn apart_card(p: &Pal, d: &Draft) -> El {
    let forced = d.report_only || !d.model.text.trim().is_empty();
    let apart = if forced {
        switch_card(p, "set-apart", t!("routine_settings_apart"), t!("routine_settings_apart_forced"), true, |_| {})
    } else {
        switch_card(p, "set-apart", t!("routine_settings_apart"), t!("routine_settings_apart_hint"), d.apart, |d| {
            d.apart = !d.apart;
            d.each &= d.apart;
        })
    };
    if !(forced || d.apart) {
        return apart;
    }
    col().key("set-apart-group").w_full().gap(10.0).child(apart).child(switch_card(
        p,
        "set-each",
        t!("routine_settings_each"),
        t!("routine_settings_each_hint"),
        d.each,
        |d| d.each = !d.each,
    ))
}

/// A quiet card, as the page's other groups.
pub(crate) fn card(key: &str, p: &Pal) -> El {
    col().key(key.to_owned()).w_full().px(16.0).py(12.0).gap(10.0).radius(16.0).fill(shell::soft(p))
}

pub(crate) fn card_head(p: &Pal, title: &str, hint: &str) -> El {
    col()
        .key("head")
        .w_full()
        .gap(2.0)
        .child(text(title.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(hint.to_owned()).font(type_::LABEL).color(p.muted).wrap())
}

pub(crate) fn small_button(p: &Pal, key: &str, words: &str, what: &'static rune::Icon, live: bool) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(words.to_owned())
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .radius(10.0)
        .center_y()
        .opacity(if live { 1.0 } else { 0.4 })
        .border(1.0, p.border)
        .fill(p.layer1)
        .hover(p.layer2)
        .child(icon(what, 14.0).color(p.text))
        .child(text(words.to_owned()).font(TextStyle::new(13.0, 500.0)).color(p.text))
}

/// The settings' fields. `interval` hides what a missed time does, as a routine every few minutes has no time to
/// miss. Menus go into `popups`, for the caller to put over what they should open over.
pub fn fields(s: &Host, p: &Pal, interval: bool, popups: &mut Vec<El>) -> El {
    let f = &s.routine_page;
    let d = &f.set;
    let mut out = col().key("routine-settings").w_full().gap(12.0);

    out = out.child(crate::routine_triggers::section(s, p, popups));
    out = out.child(switch_card(p, "set-ends", t!("routine_settings_ends"), t!("routine_settings_ends_hint"), d.ends, |d| d.ends = !d.ends));
    if d.ends {
        out = out.child(labelled(p, "set-ends-on", t!("routine_settings_ends_on"), Some(t!("routine_settings_ends_on_hint"))).w(220.0).child(input(
            p,
            "set-ends-on",
            t!("routine_settings_ends_on"),
            "2026-12-31",
            &d.ends_on,
            false,
            |s| &mut s.routine_page.set.ends_on,
        )));
    }

    out = out.child(inputs(s, p));

    if !interval {
        let labels = [t!("routine_settings_missed_run"), t!("routine_settings_missed_skip")];
        let current = match d.missed {
            Missed::Skip => labels[1],
            _ => labels[0],
        };
        let select = Select::new("set-missed", &labels)
            .label(t!("routine_settings_missed"))
            .current(Some(current))
            .appearance(SelectAppearance::Field)
            .width(320.0)
            .menu_width(320.0)
            .open(d.missed_open)
            .on_toggle(|s: &mut Host| s.routine_page.set.missed_open = !s.routine_page.set.missed_open)
            .on_close(|s: &mut Host| s.routine_page.set.missed_open = false)
            .on_choose(|s: &mut Host, chosen: &str, _: &mut Tx| {
                let set = &mut s.routine_page.set;
                set.missed = if chosen == t!("routine_settings_missed_skip") { Missed::Skip } else { Missed::Run };
                set.missed_open = false;
            });
        out = out.child(labelled(p, "set-missed-field", t!("routine_settings_missed"), None).child(select.build(ui::kit(p), popups)));
    }

    out = out.child(send_to(p, d, popups));

    out = out
        .child(switch_card(p, "set-report-only", t!("routine_settings_report_only"), t!("routine_settings_report_only_hint"), d.report_only, |d| {
            d.report_only = !d.report_only
        }))
        .child(apart_card(p, d))
        .child(switch_card(p, "set-carry", t!("routine_settings_carry"), t!("routine_settings_carry_hint"), d.carry_report, |d| d.carry_report = !d.carry_report))
        .child(switch_card(p, "set-startup", t!("routine_settings_startup"), t!("routine_settings_startup_hint"), d.on_startup, |d| d.on_startup = !d.on_startup))
        .child(switch_card(p, "set-skip-at-limit", t!("routine_settings_skip_at_limit"), t!("routine_settings_skip_at_limit_hint"), d.skip_at_limit, |d| {
            d.skip_at_limit = !d.skip_at_limit
        }));

    let bot_model = s.store.bots().iter().find(|b| b.id == f.bot).and_then(|b| b.model.clone());
    let placeholder = match &bot_model {
        Some(m) => t!("routine_settings_model_bot", model = m),
        None => t!("routine_settings_model_default").to_owned(),
    };
    out = out.child(
        labelled(p, "set-model", t!("routine_settings_model"), Some(t!("routine_settings_model_hint")))
            .child(input(p, "set-model", t!("routine_settings_model"), &placeholder, &d.model, false, |s| &mut s.routine_page.set.model)),
    );
    out = out.child(
        labelled(p, "set-watch", t!("routine_steps_watch"), Some(t!("routine_steps_watch_hint")))
            .child(input(p, "set-watch", t!("routine_steps_watch"), "https://", &d.watch, false, |s| &mut s.routine_page.set.watch)),
    );
    out = out.child(crate::routine_watch_tool::field(&d.watch_tool, p, popups));
    out = out.child(
        labelled(p, "set-check", t!("routine_steps_check"), Some(t!("routine_steps_check_hint")))
            .child(input(p, "set-check", t!("routine_steps_check"), "https://", &d.check, false, |s| &mut s.routine_page.set.check)),
    );
    if !d.check.text.trim().is_empty() {
        out = out.child(
            labelled(p, "set-check-holds", t!("routine_steps_check_holds"), Some(t!("routine_steps_check_holds_hint")))
                .child(input(p, "set-check-holds", t!("routine_steps_check_holds"), "", &d.check_holds, false, |s| &mut s.routine_page.set.check_holds)),
        );
    }
    out = out.child(crate::routine_triggers::check_table(&d.triggers, p, popups));
    out = out.child(
        labelled(p, "set-check-file", t!("routine_check_file"), Some(t!("routine_check_file_hint")))
            .child(input(p, "set-check-file", t!("routine_check_file"), "inbox/", &d.check_file, false, |s| &mut s.routine_page.set.check_file)),
    );
    out = out.child(switch_card(p, "set-arrived-mail", t!("routine_check_arrived_mail"), t!("routine_check_arrived_mail_hint"), d.arrived_mail, |d| {
        d.arrived_mail = !d.arrived_mail
    }));
    out = out.child(switch_card(p, "set-arrived-wa", t!("routine_check_arrived_whatsapp"), t!("routine_check_arrived_whatsapp_hint"), d.arrived_whatsapp, |d| {
        d.arrived_whatsapp = !d.arrived_whatsapp
    }));
    let checks = !d.check.text.trim().is_empty() || !d.check_file.text.trim().is_empty() || d.arrived_mail || d.arrived_whatsapp;
    out = out.child(crate::routine_checks::section(s, p));
    if checks || crate::routine_triggers::checks_table(&d.triggers) || d.checks.any() {
        out = out.child(check_again(p, d, popups));
    }
    out.child(crate::routine_hook_apps::gate_switch(p, d.checks.gate))
}

/// The minutes a routine may wait to look at the page again, and none.
const CHECK_AGAIN: [u32; 6] = [5, 10, 15, 30, 60, 180];

fn check_again_label(minutes: Option<u32>) -> String {
    match minutes {
        None => t!("routine_check_again_never").into(),
        Some(m) => t!("routine_check_again_every", minutes = m.to_string()),
    }
}

/// What a time the page held back does: skipped, or looked at again a few minutes later for up to an hour.
fn check_again(p: &Pal, d: &Draft, popups: &mut Vec<El>) -> El {
    let mut choices: Vec<Option<u32>> = std::iter::once(None).chain(CHECK_AGAIN.into_iter().map(Some)).collect();
    if d.check_again.is_some_and(|m| !CHECK_AGAIN.contains(&m)) {
        choices.push(d.check_again);
    }
    let labels: Vec<String> = choices.iter().map(|c| check_again_label(*c)).collect();
    let names: Vec<&str> = labels.iter().map(String::as_str).collect();
    let current = check_again_label(d.check_again);
    let select = Select::new("set-check-again", &names)
        .label(t!("routine_check_again"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.check_again_open)
        .on_toggle(|s: &mut Host| s.routine_page.set.check_again_open = !s.routine_page.set.check_again_open)
        .on_close(|s: &mut Host| s.routine_page.set.check_again_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            let set = &mut s.routine_page.set;
            set.check_again = choices.iter().copied().find(|c| check_again_label(*c) == chosen).flatten();
            set.check_again_open = false;
        });
    labelled(p, "set-check-again-field", t!("routine_check_again"), Some(t!("routine_check_again_until"))).child(select.build(ui::kit(p), popups))
}

/// "Girdiler": a name and a value on each line, and a run with these values.
fn inputs(s: &Host, p: &Pal) -> El {
    let f = &s.routine_page;
    let d = &f.set;
    let mut c = card("set-inputs", p).child(card_head(p, t!("routine_settings_inputs"), &t!("routine_settings_inputs_hint", example = "{{ad}}")));
    for (i, r) in d.inputs.iter().enumerate() {
        c = c.child(
            row()
                .key(format!("set-input-{i}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().key("name").w(170.0).child(boxed(p, format!("set-input-{i}-name"), t!("routine_settings_input_name_label"), t!("routine_settings_input_name_example"), &r.name, row_edit(i, false))))
                .child(el().key("value").grow(1.0).min_w(0.0).child(boxed(p, format!("set-input-{i}-value"), t!("routine_settings_input_value_label"), t!("routine_settings_input_value_example"), &r.value, row_edit(i, true))))
                .child(
                    el().key(format!("set-input-{i}-drop"))
                        .role("button")
                        .label(t!("routine_settings_input_drop"))
                        .w(28.0)
                        .h(28.0)
                        .radius(8.0)
                        .center()
                        .hover(shell::soft(p))
                        .child(icon(&shell::X, 14.0).color(p.muted))
                        .on_press(move |s: &mut Host| {
                            if i < s.routine_page.set.inputs.len() {
                                s.routine_page.set.inputs.remove(i);
                            }
                        }),
                ),
        );
    }
    let full = d.inputs.len() >= INPUTS_MAX;
    let mut buttons = row().key("set-input-buttons").w_full().gap(8.0).child(
        small_button(p, "set-input-add", t!("routine_settings_input_add"), &shell::PLUS, !full).on_press(|s: &mut Host| {
            if s.routine_page.set.inputs.len() < INPUTS_MAX {
                s.routine_page.set.inputs.push(InputRow::default());
            }
        }),
    );
    if f.saved.is_some() {
        c = c.child(boxed(p, "set-run-given".into(), t!("routine_run_given"), t!("routine_run_given_example"), &f.run_given, |s: &mut Host| &mut s.routine_page.run_given));
        buttons = buttons.child(small_button(p, "set-run-with", t!("routine_settings_run_with"), &shell::PLAY, true).on_press(|s: &mut Host| s.run_with_inputs()));
    }
    c.child(buttons.child(spacer()))
}

/// The chat app channel the answers also go to.
fn send_to(p: &Pal, d: &Draft, popups: &mut Vec<El>) -> El {
    const APPS: [(&str, &str); 3] = [("slack", "Slack"), ("discord", "Discord"), ("teams", "Teams")];
    let none = t!("routine_settings_send_none");
    let labels: Vec<&str> = std::iter::once(none).chain(APPS.iter().map(|(_, l)| *l)).collect();
    let current = APPS.iter().find(|(k, _)| *k == d.send_app).map_or(none, |(_, l)| *l);
    let select = Select::new("set-send-app", &labels)
        .label(t!("routine_settings_send"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.send_app_open)
        .on_toggle(|s: &mut Host| s.routine_page.set.send_app_open = !s.routine_page.set.send_app_open)
        .on_close(|s: &mut Host| s.routine_page.set.send_app_open = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut Tx| {
            let set = &mut s.routine_page.set;
            set.send_app = APPS.iter().find(|(_, l)| *l == chosen).map(|(k, _)| (*k).to_owned()).unwrap_or_default();
            set.send_app_open = false;
        });
    let mut out = labelled(p, "set-send", t!("routine_settings_send"), Some(t!("routine_settings_send_hint"))).child(select.build(ui::kit(p), popups));
    if !d.send_app.is_empty() {
        out = out.child(input(p, "set-send-channel", t!("routine_settings_send_channel"), "C0123ABCD", &d.send_channel, false, |s| &mut s.routine_page.set.send_channel));
    }
    out
}

/// Whether the server's address reaches only this computer or its home network, so an app on the internet cannot
/// call it.
fn local_only(base: &str) -> bool {
    let rest = base.split("://").nth(1).unwrap_or(base);
    // An IPv6 address is written in brackets, with colons of its own.
    let host = match rest.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => rest.split(['/', ':']).next().unwrap_or(""),
    };
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Err(_) => host.parse::<std::net::Ipv6Addr>().is_ok_and(|ip| ip.is_loopback()),
    }
}

/// The address that starts a run from outside, and the command that starts one from a terminal; a saved routine's.
pub fn outside(s: &Host, p: &Pal) -> Option<El> {
    let r = s.routine_page.saved.as_ref()?;
    let base = s.api.endpoint().base;
    let mut hook = card("set-hook", p).child(card_head(p, t!("routine_settings_hook"), t!("routine_settings_hook_hint")));
    match &r.webhook {
        None => {
            let id = r.id.clone();
            hook = hook.child(
                row()
                    .key("set-hook-buttons")
                    .w_full()
                    .child(small_button(p, "set-hook-new", t!("routine_settings_hook_new"), &shell::WEBHOOK, true).on_press(move |s: &mut Host| s.new_webhook(id.clone())))
                    .child(spacer()),
            );
        }
        Some(token) => {
            let url = format!("{base}/api/hooks/routines/{}/{token}", r.id);
            let example = format!("curl -X POST --data '{}' {url}", t!("routine_settings_hook_example_body"));
            hook = hook
                .child(
                    el().key("set-hook-url")
                        .w_full()
                        .px(12.0)
                        .py(9.0)
                        .radius(12.0)
                        .fill(p.layer1)
                        .border(1.0, p.border)
                        .min_w(0.0)
                        .child(text(url.clone()).font(TextStyle::new(13.0, 400.0)).color(p.text).truncate().min_w(0.0).selectable(true)),
                )
                .child(text(t!("routine_settings_hook_body")).font(type_::LABEL).color(p.muted).wrap())
                .children(local_only(&base).then(|| text(t!("routine_hook_local_only")).key("set-hook-local").font(type_::LABEL).color(p.warning).wrap()))
                .child(crate::routine_hook_apps::picker(s, p))
                .child(
                    crate::botpage::labelled(p, "set-hook-secret", t!("routine_settings_hook_secret"), Some(t!("routine_settings_hook_secret_hint"))).child(crate::botpage::input(
                        p,
                        "set-hook-secret",
                        t!("routine_settings_hook_secret"),
                        "",
                        &s.routine_page.set.hook_secret,
                        false,
                        |s| &mut s.routine_page.set.hook_secret,
                    )),
                )
                .child(
                    crate::botpage::labelled(p, "set-hook-filter", t!("routine_settings_hook_filter"), Some(t!("routine_settings_hook_filter_hint"))).child(crate::botpage::input(
                        p,
                        "set-hook-filter",
                        t!("routine_settings_hook_filter"),
                        "action=opened",
                        &s.routine_page.set.hook_filter,
                        true,
                        |s| &mut s.routine_page.set.hook_filter,
                    )),
                )
                .child(crate::routine_hook_apps::post_switch(p, s.routine_page.set.hook_post))
                .child(
                    row()
                        .key("set-hook-buttons")
                        .w_full()
                        .gap(8.0)
                        .child(small_button(p, "set-hook-copy", t!("routine_settings_copy"), &shell::COPY, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(url.clone())))
                        .child(small_button(p, "set-hook-example", t!("routine_settings_copy_example"), &shell::TERMINAL, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(example.clone())))
                        .child(spacer())
                        .child(small_button(p, "set-hook-renew", t!("routine_settings_hook_renew"), &shell::HISTORY, true).on_press(|s: &mut Host| s.ask_webhook(true)))
                        .child(small_button(p, "set-hook-drop", t!("routine_settings_hook_drop"), &shell::TRASH, true).on_press(|s: &mut Host| s.ask_webhook(false))),
                );
        }
    }
    // The key is never written into the command: it is read from where the person keeps it.
    let command = format!("curl -X POST -H \"Authorization: Bearer $OPENRUSTBOT_ACCESS_KEY\" {base}/api/routines/{}/run", r.id);
    let run = card("set-command", p).child(card_head(p, t!("routine_settings_command"), t!("routine_settings_command_hint"))).child(
        row()
            .key("set-command-buttons")
            .w_full()
            .child(small_button(p, "set-command-copy", t!("routine_settings_command_copy"), &shell::COPY, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(command.clone())))
            .child(spacer()),
    );
    Some(col().key("routine-outside").w_full().gap(12.0).child(hook).child(run))
}

/// The window over the page: the triggers and settings, or the saved versions.
pub fn sheet(s: &Host, p: &Pal, when: impl FnOnce(&mut Vec<El>) -> El) {
    let f = &s.routine_page;
    let Some(sheet) = &f.sheet else { return };
    let mut popups = Vec::new();
    let (key, title, body) = match sheet {
        Sheet::Settings => {
            let mut body = col().key("sheet-settings").w_full().gap(16.0).child(when(&mut popups)).child(fields(s, p, f.kind == Some(5), &mut popups));
            if let Some(more) = outside(s, p) {
                body = body.child(more);
            }
            ("settings-dialog", t!("routine_settings_title"), body)
        }
        Sheet::Versions(list) => ("versions-dialog", t!("routine_settings_versions"), versions(s, p, list.as_deref())),
    };
    let body = col()
        .key("sheet-window")
        .w_full()
        .px(20.0)
        .pb(20.0)
        .gap(16.0)
        .child(col().key("sheet-scroll").w_full().max_h(560.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body))
        .child(
            row()
                .key("sheet-buttons")
                .w_full()
                .child(spacer())
                .child(button(p, "sheet-done", t!("routine_ok"), Variant::Submit, None, true).on_press(|s: &mut Host| s.routine_page.sheet = None)),
        );
    let window = Dialog::new(key, title).open(true).fit().width(600.0).on_close(|s: &mut Host| s.routine_page.sheet = None).child(body);
    ui::mount(p, |k, layer| window.build(k, layer));
    ui::mount(p, |_, layer| layer.extend(popups));
}

/// The saved versions, the newest first; the newest is what the routine does now.
fn versions(s: &Host, p: &Pal, list: Option<&[RoutineVersion]>) -> El {
    let mut out = col().key("versions").w_full().gap(8.0);
    let Some(list) = list else { return out.child(panels::faint(p, t!("routine_reading"))) };
    if list.is_empty() {
        return out.child(panels::faint(p, t!("routine_settings_versions_none")));
    }
    out = out.child(panels::faint(p, t!("routine_settings_versions_hint")));
    for (n, v) in list.iter().enumerate() {
        let first = v.prompt.lines().next().unwrap_or("").to_owned();
        let mut about = vec![shell::short_time(v.at, s.now_ms)];
        if !v.steps.is_empty() {
            about.push(plural!("routine_settings_version_steps", v.steps.len()));
        }
        if let Some(m) = &v.model {
            about.push(m.clone());
        }
        about.extend(crate::routine_findings::version_words(v));
        let mut line = row()
            .key(format!("version-{}", v.id))
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(10.0)
            .radius(14.0)
            .border(1.0, p.border)
            .fill(p.layer1)
            .center_y()
            .child(
                col()
                    .key("words")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(about.join(" · ")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
                    .child(text(first).font(TextStyle::new(14.0, 400.0)).color(p.text).truncate()),
            );
        // The oldest version kept has none before it to compare with.
        let before = list.get(n + 1);
        if before.is_some() {
            let id = v.id.clone();
            line = line.child(small_button(p, &format!("version-{}-diff", v.id), t!("routine_diff_show"), &shell::HISTORY, true).on_press(move |s: &mut Host| {
                let f = &mut s.routine_page;
                f.version_diff = if f.version_diff.as_deref() == Some(id.as_str()) { None } else { Some(id.clone()) };
            }));
        }
        line = if n == 0 {
            line.child(text(t!("routine_settings_version_now")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
        } else {
            let (v, only) = (v.clone(), v.clone());
            line.child(small_button(p, &format!("version-{}-prompt", v.id), t!("routine_version_prompt_only"), &shell::HISTORY, true).on_press(move |s: &mut Host| s.restore_version(only.clone(), false)))
                .child(small_button(p, &format!("version-{}-restore", v.id), t!("routine_settings_version_restore"), &shell::HISTORY, true).on_press(move |s: &mut Host| s.restore_version(v.clone(), true)))
        };
        out = out.child(line);
        if let Some(before) = before.filter(|_| s.routine_page.version_diff.as_deref() == Some(v.id.as_str())) {
            out = out.child(crate::routine_version_diff::view(s, p, &v.id, before, v));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Draft, date_ok, local_only};

    #[test]
    fn an_address_only_this_computer_or_its_network_reaches_is_told_apart() {
        for local in ["http://127.0.0.1:47391", "http://localhost:3000", "http://192.168.1.20", "http://mac.local:80", "http://[::1]:80"] {
            assert!(local_only(local), "{local}");
        }
        for public in ["https://bot.example.com", "https://167.235.165.52:2266", "http://bot.example.com:8080/x"] {
            assert!(!local_only(public), "{public}");
        }
    }
    use protocol::{Missed, RoutineInput, RoutineSettings, RunPlace};

    #[test]
    fn a_routine_opened_and_untouched_gives_back_the_settings_it_came_with() {
        let kept = RoutineSettings {
            ends_on: Some("2027-01-31".into()),
            inputs: vec![RoutineInput { name: "city".into(), value: " Ankara ".into() }],
            missed: Missed::Skip,
            carry_report: true,
            on_startup: false,
            model: Some("gpt-5".into()),
            watch_url: Some("https://example.com/fiyat".into()),
            watch_tool: None,
            check_url: Some("https://example.com/stok".into()),
            check_holds: Some("var".into()),
            check_table: Some(protocol::TableTrigger { table: "t2".into(), filter: "Adet<5".into() }),
            check_file: Some("inbox/".into()),
            check_arrived: vec!["mail".into(), "whatsapp".into()],
            check_again_minutes: Some(10),
            report_only: true,
            skip_at_limit: true,
            hook_secret: Some("whsec_abc".into()),
            hook_filter: Some("action=opened".into()),
            send_to: Some(protocol::ResultPlace { app: "slack".into(), channel: "C1".into() }),
            run_in: RunPlace::Own,
            email: Some(protocol::EmailTrigger { filter: "from~=@example.com".into(), own: true }),
            table: Some(protocol::TableTrigger { table: "t1".into(), filter: "Status=new".into() }),
            slack: Some(protocol::SlackTrigger { channel: "C0123ABCD".into(), filter: String::new(), reactions: true }),
            teams: Some(protocol::TeamsTrigger { channel: "19:abc@thread.tacv2".into(), filter: "text~=order".into() }),
            calendar: Some(protocol::CalendarTrigger { when: protocol::CalendarWhen::After, minutes: 0, filter: "title~=sync".into() }),
            whatsapp: Some(protocol::WhatsAppTrigger { link: "l1".into(), chat: Some("905321234567".into()), filter: "text~=teklif".into(), answer: true, wait: 0 }),
            hook_post: true,
            checks: vec![protocol::RoutineCheck { kind: protocol::CheckKind::Page, url: "https://example.com".into(), contains: "stokta".into(), ..Default::default() }],
            otherwise: Some("Bugün bir şey yok.".into()),
            gate: true,
        };
        assert_eq!(Draft::of(&kept).settings().unwrap(), kept);
        let group = RoutineSettings {
            whatsapp: Some(protocol::WhatsAppTrigger { link: "l1".into(), chat: Some("120363000000000001@g.us".into()), ..Default::default() }),
            ..Default::default()
        };
        assert_eq!(Draft::of(&group).settings().unwrap(), group);
        assert_eq!(Draft::of(&RoutineSettings::default()).settings().unwrap(), RoutineSettings::default());
    }

    #[test]
    fn a_day_must_be_on_the_calendar() {
        assert!(date_ok("2028-02-29"));
        assert!(!date_ok("2027-02-29"));
        assert!(!date_ok("2027-13-01"));
        assert!(!date_ok("27-01-01"));
    }
}
