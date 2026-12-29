//! A second chat with the open bot beside the one on screen, so a side question does not interrupt the chat in
//! progress. The pane has the chat's own timeline and a box to write in, and a bar with its name, a button that moves
//! it into the chat's place and one that closes it. Files, replies to a message and the slash menu stay with the main
//! chat; moving the side chat there gives them back.
//!
//! A chat opened beside and closed with nothing said in it is deleted, so trying the pane leaves no empty chats behind.
//!
//! It is offered only when the window has room for both: the chat keeps at least [`CHAT_MIN`] points beside the list
//! and the pane takes [`SIDE_W`]. It closes itself once its chat is deleted, put away, or opened in the chat's place.

use crate::chat_menu::away;
use crate::panels::Loaded;
use crate::shell::{ARROW_UP, X};
use crate::slash::{Enter, enter_does};
use crate::text::t;
use crate::Host;
use rune::tok::type_;
use rune::{El, KeyEvent, TextEdit, TextStyle, Tx, auto_grow, col, el, icon, row, spacer, text, text_input};
use opencode_kit::model::Transcript;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The pane's width, in points.
pub(crate) const SIDE_W: f32 = 440.0;
/// The least the chat on screen keeps beside the list while the pane is open.
pub(crate) const CHAT_MIN: f32 = 480.0;
/// The text box of the side chat.
pub(crate) const PROMPT: &str = "side-prompt";
/// The most lines the text box shows before it scrolls.
const LINES: usize = 8;

pub(crate) struct Side {
    pub(crate) chat: String,
    pub(crate) edit: TextEdit,
    pub(crate) talk: Transcript,
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// Whether a window `window` points wide, with a list `sidebar` wide, has room for the chat and the pane.
pub(crate) fn room(window: f32, sidebar: f32) -> bool {
    window >= sidebar + CHAT_MIN + SIDE_W
}

/// Whether the window last drawn had room for the pane.
pub(crate) fn fits(s: &Host) -> bool {
    room(s.window.get().w, s.sidebar_w())
}

/// The chat beside, while it is on screen: a narrower window or another page hides it without closing it, and what
/// arrives there meanwhile is unread.
pub(crate) fn shown(s: &Host) -> Option<&Side> {
    // A file open beside the chat takes the pane's place until it is closed.
    s.side.as_ref().filter(|_| s.screen == crate::panels::Screen::Chat && fits(s) && crate::file_preview::beside(s).is_none())
}

/// Whether `chat` has nothing in it: no message, not even one on its way, and no turn running.
fn unused(store: &client::ChatStore, chat: &str) -> bool {
    store.messages(chat).is_empty() && store.pending(chat).next().is_none() && store.live(chat).is_none()
}

/// Whether the pane stays open on `chat` (none once it is gone) while `main` is the chat on screen.
fn stays(chat: Option<&protocol::Chat>, main: Option<&str>, now: i64) -> bool {
    chat.is_some_and(|c| !away(c, now) && main != Some(c.id.as_str()))
}

/// The pane beside the chat on screen, when a chat is open there and the window has room. Built before the chat's
/// own timeline, so that one lays out at its own width.
pub(crate) fn pane(s: &Host, p: &Pal) -> Option<El> {
    let side = shown(s)?;
    let chat = s.store.chats().iter().find(|c| c.id == side.chat)?;
    let bot = s.store.bots().iter().find(|b| b.id == chat.bot);
    let bot_name = bot.map(|b| b.name.clone()).unwrap_or_default();
    let main = s.main_chat_of(&chat.bot).map(|c| c.id.as_str()) == Some(chat.id.as_str());
    let name = if main && (chat.title.is_empty() || chat.title == bot_name) { t!("chat_menu_main").to_owned() } else { chat.title.clone() };
    let bar = row()
        .key("side-bar")
        .w_full()
        .h(52.0)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .children(chat.icon.clone().map(|i| text(i).font(style(15.0, 400.0))))
        .child(text(name).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
        .child(spacer())
        .child(button(p, "side-to-chat", t!("side_chat_to_chat"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.move_side_to_chat()))
        .child(
            el().key("side-close")
                .role("button")
                .label(t!("side_chat_close"))
                .w(32.0)
                .h(32.0)
                .radius(8.0)
                .center()
                .hover(p.layer2)
                .child(icon(&X, 16.0).color(p.muted))
                .on_press(|s: &mut Host| s.close_side()),
        );
    let body = if !unused(&s.store, &side.chat) {
        session_view::side_timeline_area(s, p, &side.chat, Some(&side.talk), SIDE_W)
    } else {
        col().key("side-empty")
            .w_full()
            .grow(1.0)
            .center()
            .padding(24.0)
            .child(text(t!("side_chat_empty")).font(style(14.0, 400.0)).color(p.muted).wrap())
    };
    let ready = !side.edit.text.trim().is_empty();
    let input = text_input(&side.edit, type_::BODY)
        .key(PROMPT)
        .label(t!("side_chat_prompt"))
        .wrap_anywhere()
        .color(p.text)
        .placeholder(t!("main_message_placeholder", bot = bot_name), p.faint)
        .on_edit(|s: &mut Host| match &mut s.side {
            Some(side) => &mut side.edit,
            None => &mut s.stray_edit,
        })
        .on_input_key(|s: &mut Host, ev: &KeyEvent, tx: &mut Tx| s.side_key(ev, tx))
        .on_submit(|s: &mut Host, tx: &mut Tx| {
            if !tx.key_repeat() {
                s.side_send();
            }
        });
    let send = el()
        .key("side-send")
        .role("button")
        .label(t!("side_chat_send"))
        .w(32.0)
        .h(32.0)
        .radius(16.0)
        .center()
        .fill(if ready { p.accent } else { p.layer2 })
        .child(icon(&ARROW_UP, 16.0).color(if ready { p.bg_base } else { p.muted }))
        .on_press(|s: &mut Host, tx: &mut Tx| {
            s.side_send();
            tx.focus(PROMPT, false);
        });
    let column = col()
        .key("side-column")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(bar)
        .child(col().key("side-body").w_full().grow(1.0).min_h(0.0).child(body))
        .children(crate::actions::reply_bar(s, p, &side.chat))
        .child(write_box(p, input, send));
    Some(row().key("side").w(SIDE_W).h_full().fill(p.bg_base).child(el().key("side-rule").w(1.0).h_full().fill(p.border)).child(column))
}

/// The pane's foot: the field, as tall as its text up to [`LINES`] and scrolling past that, and the send button on its
/// last line. The field gives way to the button, so no text, however long, pushes it out of the pane.
fn write_box(p: &Pal, input: El, send: El) -> El {
    let field = row().key("side-field").grow(1.0).min_w(0.0).min_h(32.0).center_y().child(auto_grow(input, 1, LINES).min_w(0.0));
    row().key("side-composer").w_full().padding(12.0).child(
        row()
            .key("side-box")
            .grow(1.0)
            .min_w(0.0)
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .items_end()
            .radius(14.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .child(field)
            .child(send),
    )
}

impl Host {
    /// Opens `chat` beside the one on screen, its box ready to write in, with what was written there before.
    pub(crate) fn open_side(&mut self, chat: String) {
        if self.chat.as_deref() == Some(chat.as_str()) {
            return;
        }
        self.close_side();
        let words = crate::host_chat::take_words(&mut self.drafts, &chat);
        self.side = Some(Side { chat, edit: TextEdit::new(&words), talk: Transcript::default() });
        self.focus_soon = Some(PROMPT.into());
        self.rebuild();
    }

    /// Puts the writing in the side chat's box, as after a press on a message's Reply there.
    pub(crate) fn focus_side_box(&mut self) {
        self.edit.focused = false;
        self.focus_soon = Some(PROMPT.into());
        self.rebuild();
    }

    /// A new chat with `bot`, opened beside the one on screen.
    pub(crate) fn new_chat_beside(&mut self, bot: String) {
        self.close_chats_menu();
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Beside(api.new_chat(&bot, None).await?)) });
    }

    /// A chat made to open beside the one on screen.
    pub(crate) fn made_beside(&mut self, chat: protocol::Chat) {
        let id = chat.id.clone();
        self.store.apply(protocol::ServerMsg::Chat { rev: 0, chat });
        self.open_side(id);
    }

    pub(crate) fn close_side(&mut self) {
        if let Some(chat) = self.take_side() {
            self.let_go(chat);
        }
    }

    /// Takes the pane away and gives its chat; what is written in its box goes to the chat's draft, a secret nowhere.
    pub(crate) fn take_side(&mut self) -> Option<String> {
        let Side { chat, edit, .. } = self.side.take()?;
        let secret = edit.is_secure() || self.store.waiting_card(&chat).is_some_and(crate::session_host::is_secret);
        if !secret && !edit.text.trim().is_empty() {
            crate::drafts::add_to_draft(&mut self.drafts, &chat, &edit.text, "\n\n");
        }
        Some(chat)
    }

    /// The chat the pane leaves: deleted when nothing was said in it, else what it showed was read there.
    fn let_go(&mut self, chat: String) {
        if !unused(&self.store, &chat) {
            self.seen_until_now(chat);
            return;
        }
        self.forget_chats(std::slice::from_ref(&chat));
        self.store.apply(protocol::ServerMsg::ChatsDeleted { rev: 0, person: String::new(), chats: vec![chat.clone()] });
        let api = self.api.clone();
        // Quietly: the person never saw it as a chat of its own. One the server keeps comes back with the next update.
        self.spawn(async move { api.delete_chat(&chat).await.err().map(|e| crate::Incoming::Failed(format!("{e:#}"))) });
    }

    /// The side chat takes the chat's place, with what was written in its box.
    pub(crate) fn move_side_to_chat(&mut self) {
        let Some(chat) = self.side_chat().map(str::to_owned) else { return };
        self.select(&chat);
        self.focus_soon = Some("prompt".into());
    }

    /// Enter in the side chat's box does what it does in the main one (`send_key`).
    fn side_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(side) = &mut self.side else { return false };
        match enter_does(ev, side.edit.is_secure(), self.prefs.send) {
            Some(Enter::Sends) if !tx.key_repeat() => self.side_send(),
            Some(Enter::Sends) => {}
            Some(Enter::Breaks) => {
                side.edit.insert("\n");
                tx.instant();
            }
            None => return false,
        }
        true
    }

    /// Sends what is written in the side chat's box.
    pub(crate) fn side_send(&mut self) {
        let Some(side) = &mut self.side else { return };
        let typed = side.edit.text.trim().to_owned();
        if typed.is_empty() {
            return;
        }
        let chat = side.chat.clone();
        side.edit = TextEdit::new("");
        side.edit.focused = true;
        self.send_in(chat, typed);
    }

    /// Closes the pane once its chat is gone, put away, or the one on screen.
    pub(crate) fn side_check(&mut self) {
        let Some(side) = &self.side else { return };
        let chat = self.store.chats().iter().find(|c| c.id == side.chat);
        let there = chat.is_some();
        if stays(chat, self.chat.as_deref(), self.now_ms) {
            return;
        }
        if there {
            self.take_side();
        } else {
            self.side = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    /// Where the box and its send button are with `words` written, as x, y, width and height.
    fn laid_out(words: &str) -> [[f32; 4]; 2] {
        fn view(edit: &TextEdit, _: &mut Cx<TextEdit>) -> El {
            let input = text_input(edit, type_::BODY).key(PROMPT).wrap_anywhere().on_edit(|e: &mut TextEdit| e);
            let send = el().key("side-send").w(32.0).h(32.0);
            col().w(SIDE_W).h(600.0).child(spacer()).child(write_box(&session_view::palette::pal(true), input, send))
        }
        let mut rt = Runtime::new(TextEdit::new(words), view, (SIDE_W, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let all = rt.elements();
        ["side-box", "side-send"].map(|key| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().target)
    }

    #[test]
    fn the_box_grows_with_long_words_and_keeps_its_send_button_in_the_pane() {
        let [one, _] = laid_out("Selam");
        let sentence = "Bir soru daha var, bunu da yanda sorayım. ".repeat(5);
        for words in [sentence.clone(), "a".repeat(200), sentence.repeat(20)] {
            let [boxed, send] = laid_out(&words);
            assert!(boxed[3] > one[3], "it grows: {boxed:?}");
            assert!(boxed[3] < 250.0, "it stops growing: {boxed:?}");
            assert_eq!((boxed[0], boxed[2]), (one[0], one[2]), "it keeps its width");
            assert_eq!(send[2], 32.0);
            assert!(send[0] + send[2] <= boxed[0] + boxed[2] - 12.0, "{send:?} in {boxed:?}");
        }
    }

    #[test]
    fn the_pane_opens_only_beside_a_chat_that_keeps_its_room() {
        assert!(room(340.0 + CHAT_MIN + SIDE_W, 340.0));
        assert!(!room(340.0 + CHAT_MIN + SIDE_W - 1.0, 340.0));
        assert!(!room(1200.0, 340.0), "a laptop's narrow window keeps one chat");
    }

    #[test]
    fn a_chat_is_unused_until_something_is_said_in_it() {
        let mut store = client::ChatStore::default();
        assert!(unused(&store, "side"));
        store.add_pending(protocol::ChatMessage {
            id: "pending-1".into(),
            chat: "side".into(),
            author: protocol::Author::Person { id: "me".into(), name: "Me".into() },
            parts: vec![protocol::Part::Text { text: "selam".into() }],
            created_at: 1,
            turn: None,
            client_nonce: Some("1".into()),
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        });
        assert!(!unused(&store, "side"), "a message on its way counts");
        assert!(unused(&store, "other"));
    }

    #[test]
    fn the_pane_closes_once_its_chat_is_deleted_put_away_or_opened_in_the_chats_place() {
        let now = 1_000_000;
        let c = protocol::Chat { id: "side".into(), ..Default::default() };
        assert!(stays(Some(&c), Some("main"), now));
        assert!(!stays(None, Some("main"), now), "deleted");
        assert!(!stays(Some(&protocol::Chat { archived: true, ..c.clone() }), Some("main"), now), "archived");
        assert!(!stays(Some(&protocol::Chat { snoozed_until: Some(now + 1), ..c.clone() }), Some("main"), now), "snoozed");
        assert!(stays(Some(&protocol::Chat { snoozed_until: Some(now - 1), ..c.clone() }), Some("main"), now), "its snooze is over");
        assert!(!stays(Some(&c), Some("side"), now), "it is the chat on screen");
    }
}
