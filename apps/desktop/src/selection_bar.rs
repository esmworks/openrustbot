//! Over the composer while text of the chat is selected: quote it in the message being written, ask the bot to
//! explain it, or copy it. Selected text is otherwise only copied by hand and pasted with its own quoting.

use crate::actions::button;
use crate::{Host, shell, t};
use rune::tok::TextStyle;
use rune::{El, SelectionChange, Tx, row, text};
use session_view::palette::Pal;

/// What a selection is cut to before it is quoted: a message stays readable, and the server's limit is far above.
const MOST: usize = 4000;

/// The selection as a Markdown quote, each line marked.
pub(crate) fn quoted(selected: &str) -> String {
    let cut: String = selected.replace("\r\n", "\n").trim().chars().take(MOST).collect();
    cut.lines().map(|l| if l.is_empty() { ">".to_owned() } else { format!("> {l}") }).collect::<Vec<_>>().join("\n")
}

/// Follows the selection in the chat; the bar shows once a drag ends with text selected.
pub(crate) fn follow(s: &mut Host, change: &SelectionChange, tx: &mut Tx) {
    let now = change.selection().filter(|_| !change.dragging()).map(|sel| sel.text().trim().to_owned()).filter(|t| !t.is_empty());
    if s.selected != now {
        s.selected = now;
        s.rebuild();
        tx.instant();
    }
}

impl Host {
    fn quote_selected(&mut self) {
        let Some(selected) = self.selected.take() else { return };
        let written = self.edit.text.trim_end().to_owned();
        let quote = quoted(&selected);
        self.edit.replace_text(if written.is_empty() { format!("{quote}\n\n") } else { format!("{written}\n\n{quote}\n\n") });
        self.edit.focused = true;
        self.rebuild();
    }

    fn explain_selected(&mut self) {
        let (Some(selected), Some(chat)) = (self.selected.take(), self.chat.clone()) else { return };
        // A message of its own: the composer's files and the reply it is writing stay there, and a card waiting for
        // an answer is not answered with it.
        let words = format!("{}\n\n{}", t!("selection_explain_prompt"), quoted(&selected));
        let unsent = crate::outbox::Unsent { chat, nonce: client::nonce(), words, files: Vec::new(), reply: None, beside: None, error: None, offline: false };
        if self.me.is_none() {
            // Not connected: it waits over the composer to be sent once the app is.
            self.outbox.push(crate::outbox::Unsent { error: Some(t!("outbox_waits_for_connection").into()), offline: true, ..unsent });
        } else {
            self.sent_nonce = Some(unsent.nonce.clone());
            self.chat_notes.clear(&unsent.chat);
            self.send_out(unsent);
        }
        self.rebuild();
    }
}

pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    let selected = s.selected.as_deref().filter(|_| s.chat.is_some())?;
    let shown: String = selected.split_whitespace().collect::<Vec<_>>().join(" ");
    let copied = selected.to_owned();
    Some(
        row()
            .key("selection-bar")
            // A press anywhere on the bar must leave the chat's selection alone: clearing it on the press would take
            // the bar down before the button under the pointer is released, and the press would land on nothing.
            .keeps_text_selection()
            .mx(16.0)
            .mb(8.0)
            .h(36.0)
            .pl(12.0)
            .pr(6.0)
            .gap(8.0)
            .radius(10.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .label(t!("selection_label").to_owned())
            .child(text(t!("selection_shown", text = shown)).font(TextStyle::new(13.0, 400.0)).color(p.muted).grow(1.0).min_w(0.0).truncate())
            .child(button(p, "selection-quote".into(), t!("selection_quote"), &shell::REPLY).on_press(|s: &mut Host, tx: &mut Tx| {
                s.quote_selected();
                tx.clear_text_selection();
                tx.instant();
            }))
            .child(button(p, "selection-explain".into(), t!("selection_explain"), &shell::SPARKLES).on_press(|s: &mut Host, tx: &mut Tx| {
                s.explain_selected();
                tx.clear_text_selection();
                tx.instant();
            }))
            .child(button(p, "selection-copy".into(), t!("selection_copy"), &shell::COPY).on_press(move |s: &mut Host, tx: &mut Tx| {
                tx.copy(copied.clone());
                tx.clear_text_selection();
                s.selected = None;
                s.rebuild();
                tx.instant();
            }))
            .child(button(p, "selection-close".into(), t!("selection_close"), &shell::X).on_press(|s: &mut Host, tx: &mut Tx| {
                tx.clear_text_selection();
                s.selected = None;
                s.rebuild();
                tx.instant();
            })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_quoted_line_by_line() {
        assert_eq!(quoted("  first\r\n\nsecond  "), "> first\n>\n> second");
        assert_eq!(quoted(&"x".repeat(5000)).chars().count(), 2 + MOST);
    }
}
