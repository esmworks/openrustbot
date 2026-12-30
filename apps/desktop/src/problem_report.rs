//! "Send report": a problem, or an answer that failed in a chat, passed on to those who make OpenRustBot. The window
//! shows the words that would go, all of them, and nothing goes before the owner agrees. Where no report can go, the
//! words can still be read and copied.

use crate::Host;
use crate::panels::Loaded;
use crate::problems::Came;
use crate::text::t;
use protocol::{Author, MessageStatus, TurnReport};
use rune::tok::type_;
use rune::{Tx, col, row, spacer, text};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The words scroll past this height.
const WORDS_H: f32 = 280.0;

pub(crate) fn dialog(p: &Pal, report: &TurnReport) -> Dialog {
    let close = |s: &mut Host| s.asking = None;
    let copied = report.text.clone();
    let send = report.sends.then(|| button(p, "report-send", t!("problems_send_yes"), Variant::Submit, None, true).on_press(|s: &mut Host| s.send_report()));
    let footer = row()
        .key("report-actions")
        .w_full()
        .gap(8.0)
        .child(button(p, "report-copy", t!("problems_copy"), Variant::Ghost, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
            tx.copy(copied.clone());
            s.say(t!("problems_copied"), None);
        }))
        .child(spacer())
        .child(button(p, "report-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(close))
        .children(send);
    let shown = col()
        .key("report-words")
        .w_full()
        .max_h(WORDS_H)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .radius(10.0)
        .fill(p.layer2)
        .child(col().key("report-text").w_full().px(12.0).py(10.0).child(text(report.text.clone()).font(type_::LABEL).color(p.text).wrap()));
    let made = Dialog::new("report-dialog", if report.sends { t!("problems_send_title") } else { t!("problems_details") });
    let made = if report.sends { made.description(t!("problems_send_words")) } else { made };
    made
        .open(true)
        .fit()
        .width(520.0)
        .close_button(false)
        .on_close(close)
        .child(col().key("report-body").w_full().px(20.0).pb(20.0).gap(16.0).child(shown).child(footer))
}

impl Host {
    /// The open chat's failed answer of `turn`, by its message and why it failed, when this person can report it.
    pub(crate) fn reportable(&self, turn: &str) -> Option<(String, String)> {
        let chat = self.chat.as_deref().filter(|_| self.owns_server())?;
        let turn = crate::turn_pieces::turn(turn);
        let m = self.store.messages(chat).iter().find(|m| {
            m.status == MessageStatus::Failed && matches!(m.author, Author::Bot { .. }) && m.turn.as_deref().unwrap_or(&m.id) == turn
        })?;
        Some((m.id.clone(), m.error.clone().unwrap_or_else(|| t!("main_turn_failed").into())))
    }

    /// Shows a failed answer's report. An older server writes none: why it failed can then be read and copied.
    pub(crate) fn ask_report(&self, message: String, why: String) {
        let api = self.api.clone();
        self.job(async move {
            let report = api.turn_report(&message).await.unwrap_or(TurnReport { text: why, sends: false });
            Ok(Loaded::Problems(Came::Report(report)))
        });
    }

    /// Not over another question that opened while the report was on its way.
    pub(crate) fn show_report(&mut self, report: TurnReport) {
        if self.asking.is_none() {
            self.asking = Some(crate::ui::Ask::Report(report));
        }
    }

    fn send_report(&mut self) {
        let Some(crate::ui::Ask::Report(TurnReport { text: words, .. })) = self.asking.take() else { return };
        let api = self.api.clone();
        self.act(async move {
            api.send_problem_report(words).await?;
            Ok(Loaded::Said(t!("problems_sent").into()))
        });
    }
}
