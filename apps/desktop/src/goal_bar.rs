//! The goal of the open chat, over the composer: the form `/goal` opens to set one, and while its bot goes on toward it,
//! how far it is and a way to end it. The bot goes on without the person, so what it works toward, how many turns it may
//! still take and what the command last said stay in sight for as long as it does.

use crate::botpage::{input, labelled};
use crate::shell::{SQUARE, own_chat};
use crate::text::t;
use crate::{Host, Incoming};
use protocol::{ChatGoal, SetChatGoal};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

pub(crate) struct Form {
    /// The chat it was opened in; it shows only there.
    chat: String,
    goal: TextEdit,
    command: TextEdit,
    turns: TextEdit,
    usd: TextEdit,
    /// Sent, and not answered yet.
    asking: bool,
    refused: Option<String>,
}

impl Form {
    fn new(chat: String) -> Self {
        Form { chat, goal: TextEdit::new(""), command: TextEdit::new(""), turns: TextEdit::new("10"), usd: TextEdit::new(""), asking: false, refused: None }
    }

    /// What it asks for, once it can be read; the server says what is wrong with the rest.
    fn read(&self) -> Option<SetChatGoal> {
        let (text, command) = (self.goal.text.trim(), self.command.text.trim());
        let usd = self.usd.text.trim().trim_start_matches('$').replace(',', ".");
        let max_usd = if usd.is_empty() { None } else { Some(usd.parse::<f64>().ok()?) };
        let turns = Some(self.turns.text.trim().parse().ok()?);
        (!text.is_empty() && !command.is_empty()).then(|| SetChatGoal { text: text.to_owned(), command: command.to_owned(), turns, max_usd })
    }
}

fn form(s: &mut Host) -> &mut Form {
    s.goal_form.get_or_insert_with(|| Form::new(String::new()))
}

/// What the goal's line says after its words: how far it is, and what came of the command.
fn state(g: &ChatGoal) -> String {
    let mut turn = format!("{} · {}", t!("goal_text"), t!("goal_turn", turn = g.turn.max(1), turns = g.turns));
    if let Some(most) = g.max_usd {
        turn = format!("{turn} · {}: {}", t!("goal_usd"), crate::usage::dollars(most));
    }
    let last = match (g.waits, g.ended_well) {
        (true, _) => t!("goal_waits"),
        (_, Some(true)) => t!("goal_command_well"),
        (_, Some(false)) => t!("goal_command_not_yet"),
        (_, None) => return turn,
    };
    format!("{turn} · {last}")
}

pub(crate) fn bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.chat.as_deref()?;
    if let Some(f) = s.goal_form.as_ref().filter(|f| f.chat == chat) {
        return Some(form_card(p, f));
    }
    let g = s.store.goal(chat)?;
    let id = chat.to_owned();
    Some(
        row()
            .key("goal")
            .mx(16.0)
            .mb(6.0)
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .radius(10.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .child(
                col()
                    .key("goal-words")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(g.text.split_whitespace().collect::<Vec<_>>().join(" ")).key("goal-text").font(TextStyle::new(13.0, 500.0)).color(p.text).truncate().min_w(0.0))
                    .child(text(state(g)).key("goal-state").font(TextStyle::new(12.0, 400.0)).color(if g.waits { p.warning } else { p.muted }).truncate().min_w(0.0))
                    .child(text(g.command.clone()).key("goal-command").font(TextStyle::new(12.0, 400.0)).color(p.muted).truncate().min_w(0.0)),
            )
            .child(
                row()
                    .key("goal-stop")
                    .role("button")
                    .label(t!("goal_stop_label"))
                    .help(t!("goal_stop_label"))
                    .h(24.0)
                    .px(8.0)
                    .gap(4.0)
                    .radius(6.0)
                    .center_y()
                    .fill(p.layer3)
                    .hover(p.layer2)
                    .child(icon(&SQUARE, 11.0).color(p.text))
                    .child(text(t!("shell_stop")).font(TextStyle::new(12.0, 500.0)).color(p.text))
                    .on_press(move |s: &mut Host| s.end_goal(id.clone())),
            ),
    )
}

fn form_card(p: &Pal, f: &Form) -> El {
    let ready = !f.asking && f.read().is_some();
    let field = |key: &str, label: &'static str, hint: Option<&str>, example: &str, value: &TextEdit, get: fn(&mut Host) -> &mut TextEdit| {
        labelled(p, key, label, hint).child(input(p, key, label, example, value, false, get))
    };
    col()
        .key("goal-form")
        .mx(16.0)
        .mb(6.0)
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .radius(12.0)
        .fill(p.layer2)
        .border(1.0, p.border)
        .child(field("goal-new-text", t!("goal_text"), None, t!("goal_text_example"), &f.goal, |s| &mut form(s).goal))
        .child(field("goal-new-command", t!("goal_command"), Some(t!("goal_command_hint")), "cargo test", &f.command, |s| &mut form(s).command))
        .child(
            row()
                .key("goal-new-limits")
                .w_full()
                .gap(12.0)
                .child(field("goal-new-turns", t!("goal_turns"), None, "10", &f.turns, |s| &mut form(s).turns).grow(1.0).min_w(0.0))
                .child(field("goal-new-usd", t!("goal_usd"), None, t!("goal_usd_none"), &f.usd, |s| &mut form(s).usd).grow(1.0).min_w(0.0)),
        )
        .children(f.refused.as_ref().map(|why| text(t!("ui_failed", error = why)).key("goal-refused").font(type_::LABEL).color(p.danger).wrap()))
        .child(
            row()
                .key("goal-new-buttons")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "goal-new-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.goal_form = None))
                .child(button(p, "goal-new-start", t!("goal_start"), Variant::Submit, None, ready).on_press(|s: &mut Host| s.start_goal())),
        )
}

impl Host {
    /// Whether the open chat is one a goal is set in: the person's own with a bot. A guest's bot does not go on by itself.
    pub(crate) fn may_set_goal(&self) -> bool {
        !self.is_guest() && self.open_bot_id().is_some() && self.chat.as_deref().and_then(|id| self.store.chats().iter().find(|c| c.id == id)).is_some_and(own_chat)
    }

    /// Opens the form in the chat on screen, with the words of the goal it has.
    pub(crate) fn open_goal_form(&mut self) {
        let Some(chat) = self.chat.clone().filter(|_| self.may_set_goal()) else { return };
        let mut form = Form::new(chat.clone());
        if let Some(g) = self.store.goal(&chat) {
            form.goal = TextEdit::new(&g.text);
            form.command = TextEdit::new(&g.command);
            form.turns = TextEdit::new(g.turns.to_string());
            form.usd = TextEdit::new(g.max_usd.map(|v| v.to_string()).unwrap_or_default());
        }
        self.goal_form = Some(form);
        self.edit.focused = false;
    }

    fn start_goal(&mut self) {
        let Some(f) = self.goal_form.as_mut().filter(|f| !f.asking) else { return };
        let Some(goal) = f.read() else { return };
        (f.asking, f.refused) = (true, None);
        let (api, chat) = (self.api.clone(), f.chat.clone());
        self.spawn(async move {
            let refused = api.set_goal(&chat, &goal).await.err().map(|e| format!("{e:#}"));
            Some(Incoming::GoalSet { chat, refused })
        });
    }

    /// The server took the goal, which it then tells every app of, or said why not.
    pub(crate) fn goal_set(&mut self, chat: &str, refused: Option<String>) {
        let Some(f) = self.goal_form.as_mut().filter(|f| f.chat == chat) else { return };
        if refused.is_none() {
            self.goal_form = None;
        } else {
            (f.asking, f.refused) = (false, refused);
        }
    }

    fn end_goal(&self, chat: String) {
        let api = self.api.clone();
        self.spawn(async move { api.end_goal(&chat).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_is_sent_only_once_its_goal_command_and_limits_can_be_read() {
        let mut f = Form::new("c".into());
        assert_eq!(f.read(), None);
        f.goal = TextEdit::new("The tests pass");
        assert_eq!(f.read(), None);
        f.command = TextEdit::new(" cargo test ");
        assert_eq!(f.read(), Some(SetChatGoal { text: "The tests pass".into(), command: "cargo test".into(), turns: Some(10), max_usd: None }));
        f.usd = TextEdit::new("$1,50");
        assert_eq!(f.read().and_then(|g| g.max_usd), Some(1.5));
        f.usd = TextEdit::new("a lot");
        assert_eq!(f.read(), None);
        (f.usd, f.turns) = (TextEdit::new(""), TextEdit::new("many"));
        assert_eq!(f.read(), None);
    }

    #[test]
    fn a_goal_says_how_far_it_is_and_what_the_command_last_said() {
        crate::text::for_tests();
        let g = ChatGoal { turn: 0, turns: 10, ..ChatGoal::default() };
        assert_eq!(state(&g), "Hedef · Tur 1/10");
        assert!(state(&ChatGoal { max_usd: Some(3.0), ..g.clone() }).starts_with("Hedef · Tur 1/10 · En çok dolar: "));
        assert_eq!(state(&ChatGoal { turn: 3, ended_well: Some(false), ..g.clone() }), "Hedef · Tur 3/10 · Komut henüz başarıyla bitmedi");
        assert!(state(&ChatGoal { waits: true, ended_well: Some(false), ..g }).contains("bota yaz"));
    }
}
