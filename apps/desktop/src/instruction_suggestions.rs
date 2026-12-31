//! Changes suggested to a bot's instructions after its person corrected it or refused it a step: what would go and what
//! would come, why, and the person's own words it rests on. They show over the instructions on the bot's page and with
//! the other proposals on the Memory page. Nothing changes until one is accepted here.

use protocol::{AcceptInstructionSuggestion, Bot, InstructionSuggestion, SuggestionTrigger};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::routine_version_diff::{Line, lines};
use crate::text::{plural, t};
use crate::{Host, Incoming};

#[derive(Default)]
pub(crate) struct Suggested {
    list: Vec<InstructionSuggestion>,
    /// The one whose new text the person is writing over.
    edit: Option<(String, TextEdit)>,
    /// The one being accepted: a second press waits for the answer.
    busy: Option<String>,
}

pub(crate) enum Got {
    List(Vec<InstructionSuggestion>),
    /// It was accepted: the suggestion as it was put in, and the bot as it is now.
    Accepted(Box<(InstructionSuggestion, Bot)>),
    Refused(String),
}

/// How many wait for the bot, for its row on the page.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let n = s.suggested.list.iter().filter(|x| x.bot == bot).count();
    (n > 0).then(|| plural!("suggested_count", n))
}

/// Those of one bot, over its instructions.
pub(crate) fn on_page(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    card(s, p, s.suggested.list.iter().filter(|x| x.bot == bot).map(|x| (x, None)))
}

/// Those of every bot, with whose they are.
pub(crate) fn everywhere(s: &Host, p: &Pal) -> Option<El> {
    let name = |id: &str| s.store.bots().iter().find(|b| b.id == id).map(|b| b.name.clone());
    card(s, p, s.suggested.list.iter().map(|x| (x, name(&x.bot))))
}

fn card<'a>(s: &Host, p: &Pal, list: impl Iterator<Item = (&'a InstructionSuggestion, Option<String>)>) -> Option<El> {
    let rows: Vec<El> =
        list.map(|(x, bot)| col().key(format!("suggested-{}", x.id)).w_full().px(12.0).py(12.0).child(one(s, p, x, bot))).collect();
    (!rows.is_empty()).then(|| crate::settings::card(p, "suggested", Some(t!("suggested_title")), Some(t!("suggested_hint").into()), rows))
}

fn one(s: &Host, p: &Pal, x: &InstructionSuggestion, bot: Option<String>) -> El {
    let key = |what: &str| format!("suggested-{what}-{}", x.id);
    let small = TextStyle::new(13.0, 400.0);
    let from = match x.trigger {
        SuggestionTrigger::Correction => t!("suggested_from_correction"),
        SuggestionTrigger::RefusedApproval => t!("suggested_from_refusal"),
        SuggestionTrigger::Work => t!("suggested_from_work"),
        SuggestionTrigger::Unknown => t!("suggested_from_other"),
    };
    let said = [bot, Some(from.to_owned()), x.work.as_ref().map(crate::run_lessons::from), Some(crate::shell::day_label(x.created_at, s.now_ms))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let mut c = col().key(key("card")).w_full().gap(10.0).child(text(said).font(type_::LABEL).color(p.muted));
    if !x.title.is_empty() {
        c = c.child(text(x.title.clone()).font(TextStyle::new(14.0, 600.0)).color(p.text).wrap());
    }
    c = c.child(text(x.reason.clone()).font(small).color(p.text).wrap()).child(text(format!("“{}”", x.quote)).font(small).color(p.muted).wrap());
    let edit = s.suggested.edit.as_ref().filter(|(id, _)| *id == x.id).map(|(_, words)| words);
    let mut diff = col().key(key("diff")).w_full().gap(4.0);
    let coming = if edit.is_some() { "" } else { x.new.as_str() };
    for (i, line) in lines(&x.old, coming).iter().enumerate() {
        let (mark, words, color) = match line {
            Line::Out(l) => ("−", l, p.danger),
            Line::In(l) => ("+", l, p.success),
        };
        diff = diff.child(text(format!("{mark} {words}")).key(format!("line-{i}")).font(small).color(color).wrap());
    }
    c = c.child(diff);
    if x.stale {
        c = c.child(text(t!("suggested_stale")).font(small).color(p.danger).wrap());
    }
    c = c.children(x.evidence.as_ref().map(|e| crate::behaviour_cases::evidence(p, e)));
    let free = s.suggested.busy.is_none();
    let mut buttons = row().key(key("actions")).w_full().gap(8.0);
    if let Some(chat) = x.chat.clone() {
        buttons = buttons.child(button(p, &key("chat"), t!("suggested_open_chat"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.open_chat_link(&chat)));
    }
    buttons = buttons.child(spacer());
    let id = x.id.clone();
    if let Some(words) = edit {
        c = c.child(labelled(p, "suggested-words", t!("suggested_words"), None).child(input(p, "suggested-words", t!("suggested_words"), "", words, true, |s| {
            &mut s.suggested.edit.get_or_insert_with(Default::default).1
        })));
        let ready = free && !words.text.trim().is_empty();
        buttons = buttons
            .child(button(p, &key("cancel"), t!("suggested_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.suggested.edit = None))
            .child(button(p, &key("save"), t!("suggested_accept"), Variant::Submit, None, ready).on_press(move |s: &mut Host| s.accept_suggested(&id)));
    } else {
        let gone = id.clone();
        buttons = buttons.child(button(p, &key("dismiss"), t!("suggested_dismiss"), Variant::Ghost, None, free).on_press(move |s: &mut Host| s.dismiss_suggested(&gone)));
        if !x.stale {
            let (open, words) = (id.clone(), x.new.clone());
            buttons = buttons
                .child(button(p, &key("edit"), t!("suggested_edit"), Variant::Neutral, None, free).on_press(move |s: &mut Host| s.suggested.edit = Some((open.clone(), TextEdit::new(&words)))))
                .child(button(p, &key("accept"), t!("suggested_accept"), Variant::Submit, None, free).on_press(move |s: &mut Host| s.accept_suggested(&id)));
        }
    }
    c.child(buttons)
}

/// The instructions being written on the page once a change was accepted: what the person has not saved yet stays, with
/// the change in it, so that their next save does not take it out again.
fn follow(field: &str, before: Option<&str>, change: &InstructionSuggestion, now: &str) -> Option<String> {
    if before.is_none_or(|b| b == field) || field == now {
        return Some(now.to_owned());
    }
    (field.matches(change.old.as_str()).count() == 1).then(|| field.replacen(&change.old, &change.new, 1))
}

impl Host {
    /// Read quietly: a server from before them has none.
    pub(crate) fn load_suggested(&mut self) {
        let api = self.api.clone();
        self.spawn(async move { api.instruction_suggestions().await.ok().map(|l| Incoming::Suggested(Got::List(l))) });
    }

    fn accept_suggested(&mut self, id: &str) {
        let Some(mut x) = self.suggested.list.iter().find(|x| x.id == id).cloned().filter(|_| self.suggested.busy.is_none()) else { return };
        let new = self.suggested.edit.as_ref().filter(|(of, _)| of == id).map(|(_, words)| words.text.clone());
        if let Some(words) = &new {
            x.new = words.clone();
        }
        self.suggested.busy = Some(id.to_owned());
        let api = self.api.clone();
        self.spawn(async move {
            Some(Incoming::Suggested(match api.accept_instruction_suggestion(&x.id, &AcceptInstructionSuggestion { new }).await {
                Ok(bot) => Got::Accepted(Box::new((x, bot))),
                Err(e) => Got::Refused(format!("{e:#}")),
            }))
        });
    }

    fn dismiss_suggested(&mut self, id: &str) {
        self.suggested.list.retain(|x| x.id != id);
        let (api, id) = (self.api.clone(), id.to_owned());
        self.spawn(async move { api.dismiss_instruction_suggestion(&id).await.err().map(|e| Incoming::Suggested(Got::Refused(format!("{e:#}")))) });
    }

    pub(crate) fn suggested_got(&mut self, got: Got) {
        match got {
            Got::List(list) => {
                // A text being written over one that was answered elsewhere has nothing to go into any more.
                if self.suggested.edit.as_ref().is_some_and(|(id, _)| !list.iter().any(|x| x.id == *id)) {
                    self.suggested.edit = None;
                }
                self.suggested.list = list;
            }
            Got::Accepted(done) => {
                let (x, bot) = *done;
                self.suggested.busy = None;
                self.suggested.edit = None;
                self.suggested.list.retain(|s| s.id != x.id);
                if self.bot_panel.bot == bot.id {
                    let before = self.store.bots().iter().find(|b| b.id == bot.id).and_then(|b| b.instructions.clone());
                    let now = bot.instructions.as_deref().unwrap_or_default();
                    match follow(&self.bot_panel.instructions.text, before.as_deref(), &x, now) {
                        Some(words) => self.bot_panel.instructions = TextEdit::new(&words),
                        None => self.said = Some(t!("suggested_field_kept").into()),
                    }
                }
                // Those left were made for the instructions as they were.
                self.load_suggested();
            }
            Got::Refused(why) => {
                self.suggested.busy = None;
                self.said = Some(t!("panels_failed", error = why));
                self.load_suggested();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_on_the_page_keeps_an_accepted_change() {
        let x = InstructionSuggestion {
            id: "s".into(),
            bot: "b".into(),
            chat: None,
            source: "m".into(),
            trigger: SuggestionTrigger::Correction,
            title: String::new(),
            reason: String::new(),
            quote: String::new(),
            old: "Be brief.".into(),
            new: "Two sentences.".into(),
            base_version: None,
            stale: false,
            created_at: 0,
            evidence: None,
            work: None,
        };
        let (before, now) = ("Hi. Be brief.", "Hi. Two sentences.");
        assert_eq!(follow(before, Some(before), &x, now).as_deref(), Some(now), "nothing was being written");
        assert_eq!(follow("Hello. Be brief.", Some(before), &x, now).as_deref(), Some("Hello. Two sentences."), "unsaved words stay, with the change");
        assert_eq!(follow("Something else.", Some(before), &x, now), None, "words the change does not fit are left");
    }
}
