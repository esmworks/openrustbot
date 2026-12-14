//! Steps that need two people's yes. On the bot's page its owner lists them, written like the always-ask rules; on
//! the day page a manager sees the steps of others' bots that wait for their second yes, and gives or refuses it.

use protocol::{SecondRules, SecondYes};
use rune::tok::type_;
use rune::{El, TextEdit, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::section_title;
use crate::panels::{self, BotPanel, Loaded};
use crate::settings::inline_field;
use crate::text::t;

/// The bot's list on its page.
pub(crate) fn section(p: &Pal, f: &BotPanel) -> Option<El> {
    let list = f.second.as_ref()?;
    let mut c = col()
        .key("second-rules")
        .w_full()
        .gap(8.0)
        .child(section_title(p, "t-second-rules", t!("second_title")))
        .child(text(t!("second_hint")).font(type_::LABEL).color(p.muted).wrap());
    if list.approvers.is_empty() {
        c = c.child(panels::faint(p, t!("second_nobody")));
    } else {
        let names = list.approvers.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        c = c.child(text(t!("second_who", names = names)).font(type_::LABEL).color(p.muted).wrap());
    }
    for (i, rule) in list.rules.iter().enumerate() {
        let gone = rule.clone();
        c = c.child(
            row()
                .key(format!("second-rule-{i}"))
                .w_full()
                .gap(8.0)
                .px(12.0)
                .py(6.0)
                .radius(12.0)
                .border(1.0, p.border_muted)
                .center_y()
                .child(text(rule.clone()).color(p.text).truncate().shrink().min_w(0.0))
                .child(spacer())
                .child(button(p, &format!("second-rule-drop-{i}"), t!("second_remove"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.change_second_rules(&gone, false))),
        );
    }
    if !list.approvers.is_empty() {
        let add = button(p, "second-rule-add", t!("second_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.add_second_rule());
        c = c.child(
            row()
                .key("second-rule-new")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(inline_field(p, "second-rule-field", t!("second_placeholder"), &f.second_rule, |s| &mut s.bot_panel.second_rule, |s| s.add_second_rule()))
                .child(add),
        );
    }
    Some(c)
}

/// The steps waiting for the person's second yes, on the day page; none when nothing waits.
pub(crate) fn waiting(p: &Pal, list: &[SecondYes]) -> Option<El> {
    if list.is_empty() {
        return None;
    }
    let mut c = col().key("today-second").w_full().gap(8.0);
    for w in list {
        let (yes, no) = (w.id.clone(), w.id.clone());
        let mut words = col()
            .key("words")
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(t!("second_asks", name = w.first_name.clone(), bot = w.bot_name.clone())).font(type_::LABEL).color(p.muted).wrap())
            .child(text(w.what.clone()).color(p.text).wrap());
        if let Some(detail) = w.detail.as_ref().filter(|d| !d.is_empty()) {
            words = words.child(text(detail.clone()).font(type_::LABEL).color(p.muted).wrap());
        }
        words = words.child(text(t!("second_rule", rule = w.rule.clone())).font(type_::LABEL).color(p.muted).truncate());
        c = c.child(
            row()
                .key(format!("second-{}", w.id))
                .w_full()
                .gap(8.0)
                .px(16.0)
                .py(10.0)
                .radius(16.0)
                .border(1.0, p.border_muted)
                .center_y()
                .child(words)
                .child(button(p, &format!("second-deny-{}", w.id), t!("second_deny"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.answer_second(&no, false)))
                .child(button(p, &format!("second-allow-{}", w.id), t!("second_allow"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.answer_second(&yes, true))),
        );
    }
    Some(c)
}

impl Host {
    /// Read quietly: a bot that is someone else's has none to show.
    pub(crate) fn load_second_rules(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move { Ok(api.second_rules(&bot).await.map(|r| Loaded::SecondRules(bot, r)).unwrap_or(Loaded::Done)) });
    }

    pub(crate) fn second_rules_loaded(&mut self, bot: String, list: SecondRules) {
        if self.bot_panel.bot == bot {
            self.bot_panel.second = Some(list);
        }
    }

    fn add_second_rule(&mut self) {
        let written = self.bot_panel.second_rule.text.trim().to_owned();
        self.bot_panel.second_rule = TextEdit::new("");
        self.change_second_rules(&written, true);
    }

    /// Adds a rule to the list or takes it off, at once; the server's words answer one it cannot take.
    fn change_second_rules(&mut self, rule: &str, add: bool) {
        let Some(list) = &self.bot_panel.second else { return };
        let mut rules = list.rules.clone();
        if add {
            if rule.is_empty() || rules.iter().any(|r| r == rule) {
                return;
            }
            rules.push(rule.to_owned());
        } else {
            rules.retain(|r| r != rule);
        }
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move {
            let list = api.put_second_rules(&bot, rules).await?;
            Ok(Loaded::SecondRules(bot, list))
        });
    }

    fn answer_second(&mut self, id: &str, allow: bool) {
        // Gone from the page at once; the day is read again to show what still waits.
        if let Some(day) = &mut self.today {
            day.second.retain(|w| w.id != id);
        }
        let (api, id) = (self.api.clone(), id.to_owned());
        let since = crate::today::midnight(self.now_ms);
        self.job(async move {
            api.answer_second(&id, allow).await?;
            Ok(Loaded::Today(api.today(since, &crate::panels::local_zone()).await?))
        });
    }
}
