//! "Send report": a problem passed on to those who make OpenRustBot. The window shows the words that would go, all of
//! them, and nothing goes before the owner agrees.

use crate::Host;
use crate::panels::Loaded;
use crate::text::t;
use rune::tok::type_;
use rune::{col, row, spacer, text};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The words scroll past this height.
const WORDS_H: f32 = 280.0;

pub(crate) fn dialog(p: &Pal, words: &str) -> Dialog {
    let close = |s: &mut Host| s.asking = None;
    let footer = row()
        .key("report-actions")
        .w_full()
        .gap(8.0)
        .child(spacer())
        .child(button(p, "report-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(close))
        .child(button(p, "report-send", t!("problems_send_yes"), Variant::Submit, None, true).on_press(|s: &mut Host| s.send_report()));
    let shown = col()
        .key("report-words")
        .w_full()
        .max_h(WORDS_H)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .radius(10.0)
        .fill(p.layer2)
        .child(col().key("report-text").w_full().px(12.0).py(10.0).child(text(words.to_owned()).font(type_::LABEL).color(p.text).wrap()));
    Dialog::new("report-dialog", t!("problems_send_title"))
        .open(true)
        .fit()
        .width(520.0)
        .close_button(false)
        .description(t!("problems_send_words"))
        .on_close(close)
        .child(col().key("report-body").w_full().px(20.0).pb(20.0).gap(16.0).child(shown).child(footer))
}

impl Host {
    fn send_report(&mut self) {
        let Some(crate::ui::Ask::Report(words)) = self.asking.take() else { return };
        let api = self.api.clone();
        self.act(async move {
            api.send_problem_report(words).await?;
            Ok(Loaded::Said(t!("problems_sent").into()))
        });
    }
}
