//! The work the open chat's bot left running in the background, in a card over the composer: a command or a sub-agent
//! that goes on after its turn. Each shows what it does and a way to end it, as Stop in the composer ends only a turn.

use crate::Host;
use crate::shell::SQUARE;
use crate::text::t;
use protocol::BackgroundWork;
use rune::{El, TextStyle, col, icon, row, spacer, text};
use session_view::palette::Pal;

/// How many show one by one.
const SHOWN: usize = 3;

pub(crate) fn bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.chat.as_deref()?;
    let work = s.store.background(chat);
    if work.is_empty() {
        return None;
    }
    let mut out = col().key("background-work").mx(16.0).mb(6.0).py(2.0).radius(10.0).fill(p.layer1).border(1.0, p.border);
    for w in work.iter().take(SHOWN) {
        out = out.child(line(p, chat, w));
    }
    Some(out)
}

/// What a piece of work is called: what its bot said it does, on one line.
fn name(work: &BackgroundWork) -> String {
    let what = work.what.split_whitespace().collect::<Vec<_>>().join(" ");
    if what.is_empty() { t!("background_unnamed").to_owned() } else { what }
}

fn line(p: &Pal, chat: &str, work: &BackgroundWork) -> El {
    row()
        .key(format!("background-{}", work.id))
        .h(34.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .child(text(name(work)).font(TextStyle::new(13.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
        .child(text(t!("background_running").to_owned()).font(TextStyle::new(12.0, 400.0)).color(p.muted))
        .child(spacer())
        .child(stop_button(p, chat, &work.id))
}

fn stop_button(p: &Pal, chat: &str, work: &str) -> El {
    let (chat, work) = (chat.to_owned(), work.to_owned());
    row()
        .key(format!("background-stop-{work}"))
        .role("button")
        .label(t!("background_stop_label"))
        .help(t!("background_stop_label"))
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .radius(6.0)
        .center_y()
        .fill(p.layer3)
        .hover(p.layer2)
        .child(icon(&SQUARE, 11.0).color(p.text))
        .child(text(t!("shell_stop")).font(TextStyle::new(12.0, 500.0)).color(p.text))
        .on_press(move |s: &mut Host| s.stop_background(chat.clone(), work.clone()))
}

impl Host {
    fn stop_background(&self, chat: String, work: String) {
        let api = self.api.clone();
        self.spawn(async move { api.stop_background(&chat, &work).await.err().map(|e| crate::Incoming::Failed(format!("{e:#}"))) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_named_by_what_its_bot_said_and_never_by_nothing() {
        crate::text::for_tests();
        let named = |what: &str| name(&BackgroundWork { id: "b1".into(), what: what.into(), since: None });
        assert_eq!(named("Run the\n  tests"), "Run the tests");
        assert_eq!(named(" "), "Bir komut");
    }
}
