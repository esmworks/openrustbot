//! Talking to a bot from the strip. It is the live voice of a call (`voice::call`) with nothing of a call to look at:
//! the person speaks, what they ask goes to the bot's main chat as their message, the bot works on it there, and the
//! answer is said and written in the card below the small shape. The card has the last words of either side, what goes
//! on now, a button that opens the chat and one that ends the talk. A card the bot asks something with opens below it
//! and stays, since spoken words approve nothing and the bot goes no further until it is answered.
//!
//! The strip looks at the talk on its own clock, as the window may be closed. Why a talk did not start, or how it
//! ended when the person did not end it, is said here too, where they are looking.

use super::{Island, Mode, NOT_SENT, Out, hex_amber, menu, pressed, quiet_button, style, white};
use crate::text::{plural, t};
use crate::voice::call::Live;
use crate::{Host, Incoming};
use rune::{Color, El, Tx, col, el, row, spacer, text};

/// How often the strip looks at the talk: often enough that the words keep up with the voice.
const EVERY: f64 = 0.2;
/// How long a note stays: it may hold a sentence, or a button to press.
const NOTE: f64 = 2.0 * NOT_SENT;
/// The most of the last words the card shows, in characters: about five lines.
const SHOWN: usize = 240;

/// Says `words` in the strip for a moment; with `settings`, beside a button to the page a live voice is chosen on.
pub(crate) fn say(words: String, settings: bool) {
    super::with_handle(|h| {
        h.update(move |st: &mut Island, tx: &mut Tx| {
            st.note = (words, settings);
            st.mode = Mode::Note;
            st.arm = Some(NOTE);
            st.settle();
            tx.request_poll();
            tx.instant();
        })
    });
}

/// Looks at the talk again. Whether what the strip shows of it changed.
pub(super) fn follow(st: &mut Island, now: f64, tx: &mut Tx) -> bool {
    let Some(live) = &st.feed.live else { return false };
    tx.wake_at(now + EVERY);
    let look = live.look(crate::now_ms());
    if look == st.look {
        return false;
    }
    st.look = look;
    tx.instant();
    true
}

/// The end of `words`, cut at a word, when they are more than the card shows.
fn last_words(words: &str) -> String {
    let over = words.chars().count().saturating_sub(SHOWN);
    if over == 0 {
        return words.to_owned();
    }
    let kept: String = words.chars().skip(over).collect();
    let from = kept.split_once(char::is_whitespace).map_or(kept.as_str(), |(_, rest)| rest);
    format!("… {}", from.trim_start())
}

/// The talk's card.
pub(super) fn view(st: &Island, live: &Live) -> El {
    let look = &st.look;
    let mut body = col().key("island-talk-body").w_full().px(16.0).pt(12.0).pb(6.0).gap(4.0);
    body = body.child(text(look.doing).font(style(12.0, 500.0)).color(white(0.65)));
    // The voice's words stay unwritten when the person only wants to hear them, or reads the answer itself below.
    let written = look.by_person || (st.feed.choices.answers && st.told().is_none());
    if written && !look.words.is_empty() {
        let ink = if look.by_person { white(0.75) } else { Color::WHITE };
        body = body.child(text(last_words(&look.words)).font(style(14.0, 400.0)).color(ink).wrap());
    }
    let waits = st.feed.cards.iter().filter(|c| c.chat == live.chat).count();
    if waits > 0 && st.mode != Mode::Open {
        let first = st.feed.cards.iter().find(|c| c.chat == live.chat).map(|c| c.card.clone());
        body = body.child(
            row()
                .key("island-talk-waits")
                .role("button")
                .py(4.0)
                .gap(6.0)
                .center_y()
                .child(el().w(7.0).h(7.0).radius(3.5).fill(hex_amber()))
                .child(text(plural!("island_summary", waits)).font(style(12.0, 600.0)).color(hex_amber()))
                .on_press(pressed(move |st: &mut Island, tx: &mut Tx| {
                    st.press_open(first.clone());
                    tx.instant();
                })),
        );
    }
    let chat = live.chat.clone();
    let end = el()
        .key("island-talk-end")
        .role("button")
        .px(12.0)
        .py(6.0)
        .radius(8.0)
        .fill(white(0.16))
        .hover(white(0.24))
        .child(text(t!("island_talk_end")).font(style(12.0, 600.0)).color(Color::WHITE))
        .on_press(pressed(|st: &mut Island, _| st.ask(Out::EndTalk)));
    let foot = row()
        .key("island-talk-foot")
        .w_full()
        .px(8.0)
        .pb(8.0)
        .center_y()
        .child(quiet_button("island-talk-open", t!("island_open").into()).on_press(pressed(move |st: &mut Island, _| st.open_in_app(chat.clone()))))
        .child(spacer())
        .child(end);
    menu::dropped("island-talk-card", menu::MENU_WIDTH).child(body).child(foot)
}

/// The card that says why a talk did not start, or how it ended.
pub(super) fn note(st: &Island) -> El {
    let (words, settings) = &st.note;
    let mut body = col().key("island-note").w_full().px(16.0).py(12.0).gap(10.0);
    body = body.child(text(words.clone()).font(style(13.0, 400.0)).color(white(0.9)).wrap());
    if *settings {
        let open = quiet_button("island-voice-settings", t!("island_voice_settings").into()).fill(white(0.12)).on_press(pressed(|st: &mut Island, _| {
            st.ask(Out::VoiceSettings);
            st.fold();
        }));
        body = body.child(row().w_full().child(spacer()).child(open));
    }
    menu::dropped("island-note-card", menu::MENU_WIDTH).child(body)
}

impl Host {
    /// Starts talking to `bot` from the strip, in its main chat, made first when the bot has none.
    pub(crate) fn talk_start(&mut self, bot: String) {
        if self.no_live_voice() {
            return say(t!("island_no_voice").into(), true);
        }
        if self.mic_busy() {
            return say(t!("island_mic_busy").into(), false);
        }
        if let Some(chat) = crate::chat_menu::main_chat(self.store.chats(), &bot).map(|c| c.id.clone()) {
            return self.call_in(chat, true);
        }
        let api = self.api.clone();
        self.spawn(async move {
            Some(Incoming::TalkChat(api.new_chat(&bot, None).await.map(Box::new).map_err(|e| format!("{e:#}"))))
        });
    }

    /// The main chat to talk in was made, or could not be.
    pub(crate) fn talk_chat_made(&mut self, made: Result<protocol::Chat, String>) {
        match made {
            Ok(chat) => {
                let id = chat.id.clone();
                self.store.apply(protocol::ServerMsg::Chat { rev: 0, chat });
                self.call_in(id, true);
            }
            Err(why) => say(t!("call_failed", why = why), false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_show_their_end_from_a_whole_word() {
        assert_eq!(last_words("two came"), "two came");
        let long = format!("{} the end", "word ".repeat(100));
        let shown = last_words(&long);
        assert!(shown.starts_with("… word ") && shown.ends_with("the end"));
        assert!(shown.chars().count() <= SHOWN + 2);
    }
}
