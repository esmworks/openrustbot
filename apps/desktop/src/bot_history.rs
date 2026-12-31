//! A bot's versions on its page: when what it does or may do was changed, by whom, what each change took out and put
//! in, and bringing one back. Shown to whoever may edit the bot; the server decides what of it they may bring back.

use protocol::{Bot, BotVersion, BotVersionContent, BotVersionWhole, Delegation};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::faint;
use crate::routine::when_words;
use crate::routine_version_diff::{Line, lines};
use crate::settings::{card, item, value};
use crate::text::{plural, t};
use crate::{Host, Incoming};

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for a bot the person may not edit, and on a server from before versions.
    list: Option<Vec<BotVersion>>,
    /// The version shown whole, once it was read.
    open: Option<BotVersionWhole>,
    /// Being brought back: a second press waits for the answer.
    busy: bool,
}

#[derive(Debug, Clone)]
pub enum Got {
    List(Vec<BotVersion>),
    Whole(BotVersionWhole),
    Back(Bot),
    /// Why one could not be read or brought back; the list is read again, as the bot may have changed.
    Refused(String),
}

fn field_name(field: &str) -> Option<&'static str> {
    Some(match field {
        "description" => t!("botpage_description"),
        "instructions" => t!("botpage_instructions"),
        "instructionsUrl" => t!("bot_history_document"),
        "approval" => t!("botpage_approvals"),
        "reviewer" => t!("bot_form_reviewer"),
        "allowRules" => t!("botpage_allow_title"),
        "askRules" => t!("botpage_ask_title"),
        "blockRules" => t!("botpage_block_title"),
        "secondYes" => t!("second_title"),
        "delegation" => t!("delegation_title"),
        _ => return None,
    })
}

const FIELDS: [&str; 10] = ["description", "instructions", "instructionsUrl", "approval", "reviewer", "allowRules", "askRules", "blockRules", "secondYes", "delegation"];

/// The field as lines to read, one for each rule, so that any two versions of it compare line by line.
fn said(c: &BotVersionContent, field: &str, bot_name: &dyn Fn(&str) -> String) -> String {
    let of = |v: &Option<String>| v.clone().unwrap_or_default();
    match field {
        "description" => of(&c.description),
        "instructions" => of(&c.instructions),
        "instructionsUrl" => of(&c.instructions_url),
        "approval" => match c.approval.as_deref() {
            None | Some("full") => t!("bot_form_mode_full").into(),
            Some("ask") => t!("bot_form_mode_ask").into(),
            Some("auto") => t!("bot_form_mode_auto").into(),
            Some("plan") => t!("bot_form_mode_plan").into(),
            Some(other) => other.to_owned(),
        },
        "reviewer" => of(&c.reviewer),
        "allowRules" => c.allow_rules.join("\n"),
        "askRules" => c.ask_rules.join("\n"),
        "blockRules" => c.block_rules.join("\n"),
        "secondYes" => c.second_yes.join("\n"),
        "delegation" => handover(&c.delegation, bot_name),
        _ => String::new(),
    }
}

fn handover(d: &Delegation, bot_name: &dyn Fn(&str) -> String) -> String {
    let mut out: Vec<String> = d.labels.iter().map(|l| t!("delegation_label", label = l)).collect();
    if d.limited {
        out.push(t!("delegation_limit").into());
    }
    for to in &d.to {
        let whom = to.label.as_deref().map(|l| t!("delegation_label", label = l)).or_else(|| to.bot.as_deref().map(bot_name)).unwrap_or_default();
        out.push(format!("{whom}: {}", crate::delegation::line_summary(Some(to))));
    }
    if let Some(e) = &d.escalate {
        out.push(format!("{}: {}", t!("delegation_instead"), bot_name(&e.bot)));
    }
    out.join("\n")
}

fn who(v: &BotVersion) -> String {
    let name = v.who.clone().unwrap_or_default();
    let from = v.source.clone().unwrap_or_default();
    match v.by.as_str() {
        "person" => name,
        "bot" => t!("bot_history_by_bot", name = name),
        "document" => t!("bot_history_by_document", name = name),
        "team" => t!("bot_history_by_team", name = name, team = from),
        "restored" => t!("bot_history_by_restored", name = name, when = from.parse().map(when_words).unwrap_or_default()),
        _ => t!("bot_history_by_server").into(),
    }
}

/// How many are kept, for the row on the bot's page; none where there is nothing to show.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let h = &s.bot_rules.history;
    h.list.as_ref().filter(|l| h.bot == bot && !l.is_empty()).map(|l| plural!("bot_history_count", l.len()))
}

/// The bot's page of it, the newest first; the newest is the bot as it is now.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let h = &s.bot_rules.history;
    let list = h.list.as_ref().filter(|_| h.bot == bot)?;
    let mut rows = Vec::new();
    for (n, v) in list.iter().enumerate() {
        let open = h.open.as_ref().filter(|o| o.version.id == v.id);
        let fields: Vec<&str> = v.fields.iter().filter_map(|f| field_name(f)).collect();
        let hint = if fields.is_empty() { t!("bot_history_first").to_owned() } else { fields.join(" · ") };
        let id = v.id.clone();
        let show = button(p, &format!("history-{}-show", v.id), if open.is_some() { t!("bot_history_hide") } else { t!("bot_history_show") }, Variant::GhostMuted, None, true)
            .on_press(move |s: &mut Host| s.show_version(&id));
        let mut controls = vec![show];
        if n == 0 {
            controls.insert(0, value(p, t!("bot_history_now").to_owned()));
        }
        rows.push(item(p, &format!("history-{}", v.id), None, [when_words(v.at), who(v)].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · "), Some(hint), controls));
        if let Some(open) = open {
            rows.push(crate::botpage::parts::block(&format!("history-{}-whole", v.id), whole(s, p, open, n > 0 && !h.busy)));
        }
    }
    Some(vec![card(p, "bot-history", None, None, rows)])
}

/// What the version changed, or for the first one kept what it holds, with the way back to it.
fn whole(s: &Host, p: &Pal, v: &BotVersionWhole, back: bool) -> El {
    let name = |id: &str| s.store.bots().iter().find(|b| b.id == id).map_or_else(|| t!("bot_history_bot_gone").into(), |b| b.name.clone());
    let none = BotVersionContent::default();
    let before = v.before.as_ref().unwrap_or(&none);
    let small = TextStyle::new(13.0, 400.0);
    let mut out = col().key("whole").w_full().gap(10.0);
    let mut shown = false;
    for field in FIELDS {
        let (was, is) = (said(before, field, &name), said(&v.content, field, &name));
        let changed = lines(&was, &is);
        if changed.is_empty() {
            continue;
        }
        shown = true;
        let mut part = col().key(field).w_full().gap(4.0).child(text(field_name(field).unwrap_or_default()).font(type_::LABEL).color(p.muted));
        for (i, line) in changed.iter().enumerate() {
            let (mark, words, color) = match line {
                Line::Out(l) => ("−", l, p.danger),
                Line::In(l) => ("+", l, p.success),
            };
            part = part.child(text(format!("{mark} {words}")).key(format!("line-{i}")).font(small).color(color).wrap());
        }
        out = out.child(part);
    }
    if !shown {
        // Only an empty first version, or a change to what this person is not shown.
        out = out.child(faint(p, t!("bot_history_nothing")));
    }
    if back {
        let id = v.version.id.clone();
        out = out.child(button(p, "history-restore", t!("bot_history_restore"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.restore_version_of_bot(&id)));
    }
    out
}

impl Host {
    /// Read quietly: whoever may not edit the bot, or whose server keeps no versions, sees no such row.
    pub(crate) fn load_history(&mut self, bot: &str) {
        let h = &mut self.bot_rules.history;
        if h.bot != bot {
            *h = Page { bot: bot.to_owned(), ..Default::default() };
        }
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.bot_versions(&bot).await.ok().map(|l| Incoming::BotHistory(bot, Box::new(Got::List(l.versions)))) });
    }

    fn show_version(&mut self, id: &str) {
        let h = &mut self.bot_rules.history;
        if h.open.take().is_some_and(|o| o.version.id == id) {
            return;
        }
        let (api, bot, id) = (self.api.clone(), h.bot.clone(), id.to_owned());
        self.spawn(async move {
            let got = api.bot_version(&bot, &id).await.map_or_else(|e| Got::Refused(format!("{e:#}")), Got::Whole);
            Some(Incoming::BotHistory(bot, Box::new(got)))
        });
    }

    fn restore_version_of_bot(&mut self, id: &str) {
        let h = &mut self.bot_rules.history;
        let Some(current) = h.list.as_ref().and_then(|l| l.first()).map(|v| v.id.clone()).filter(|_| !h.busy) else { return };
        h.busy = true;
        let (api, bot, id) = (self.api.clone(), h.bot.clone(), id.to_owned());
        self.spawn(async move {
            let got = api.restore_bot_version(&bot, &id, current).await.map_or_else(|e| Got::Refused(format!("{e:#}")), Got::Back);
            Some(Incoming::BotHistory(bot, Box::new(got)))
        });
    }

    pub(crate) fn history_got(&mut self, bot: &str, got: Got) {
        let here = self.bot_rules.history.bot == bot;
        match got {
            Got::List(list) if here => self.bot_rules.history.list = Some(list),
            Got::Whole(v) if here => self.bot_rules.history.open = Some(v),
            Got::List(_) | Got::Whole(_) => {}
            Got::Back(now) => {
                if self.bot_panel.bot == now.id {
                    self.bot_panel.description = TextEdit::new(now.description.as_deref().unwrap_or(""));
                    self.bot_panel.instructions = TextEdit::new(now.instructions.as_deref().unwrap_or(""));
                }
                self.saved(now);
                self.said = Some(t!("bot_history_restored").into());
                if here {
                    self.bot_rules.history.busy = false;
                    self.bot_rules.history.open = None;
                    self.load_history(bot);
                    // The pages beside this one show what was brought back too.
                    self.load_delegation(bot);
                    self.load_second_rules(bot.to_owned());
                }
            }
            Got::Refused(why) => {
                self.said = Some(t!("ui_failed", error = why));
                if here {
                    self.bot_rules.history.busy = false;
                    self.load_history(bot);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_a_version_can_hold_has_a_name_and_shows_its_change() {
        let full = BotVersionContent {
            description: Some("d".into()),
            instructions: Some("i".into()),
            instructions_url: Some("https://example.com/BOT.md".into()),
            approval: Some("ask".into()),
            reviewer: Some("claude".into()),
            allow_rules: vec!["Edit".into()],
            ask_rules: vec!["Bash".into()],
            block_rules: vec!["Write".into()],
            second_yes: vec!["Bash(git push)".into()],
            delegation: Delegation { limited: true, ..Default::default() },
        };
        for field in FIELDS {
            assert!(field_name(field).is_some(), "{field}");
            assert_ne!(said(&full, field, &|_| String::new()), said(&BotVersionContent::default(), field, &|_| String::new()), "{field}");
        }
    }
}
