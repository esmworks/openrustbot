//! A bot's shared chat (`Chat::together`): the line over it that says who reads it, and the one question to the owner of
//! a bot shared before its chat came along, whether it opens to those people.

use crate::Host;
use crate::panels::Loaded;
use crate::shell::{USER_ROUND, USERS};
use crate::text::t;
use protocol::Chat;
use rune::{El, Icon, TextStyle, icon, row, text};
use session_view::palette::Pal;

/// What sharing a bot asks for: its main chat comes along, as the page says (`botpage_sharing_hint`).
pub(crate) fn with_main_chat(shares: Vec<protocol::BotShare>) -> protocol::BotShares {
    protocol::BotShares { shares, together: true }
}

impl Host {
    /// The bot's main chat, the person's own.
    pub(crate) fn main_chat_of(&self, bot: &str) -> Option<&Chat> {
        crate::chat_menu::main_chat(self.store.chats(), bot, self.me.as_ref().map(|m| m.id.as_str()))
    }

    pub(crate) fn set_together(&mut self, chat: String, on: bool) {
        let api = self.api.clone();
        self.act(async move {
            api.set_together(&chat, on).await?;
            Ok(Loaded::Said(if on { t!("together_opened") } else { t!("together_closed") }.into()))
        });
    }

    fn shown_chat(&self) -> Option<&Chat> {
        self.store.chats().iter().find(|c| Some(&c.id) == self.chat.as_ref())
    }
}

/// Whether the person may open `chat` to those they share the bot with, or close it: which it is now.
pub(crate) fn switchable(s: &Host, chat: &Chat) -> Option<bool> {
    let plain = crate::shell::own_chat(chat) && s.store.others_chat(&chat.id).is_none();
    let mine = s.store.bots().iter().any(|b| b.id == chat.bot && s.is_mine(b));
    match chat.together {
        Some(true) => Some(true),
        // A chat kept to its owner names nobody: who the bot is shared with is not known here.
        said => (plain && mine && (said == Some(false) || !chat.readers.is_empty())).then_some(false),
    }
}

/// Those who read `chat`, by name: its owner, the others, and the person last.
fn who(s: &Host, chat: &Chat) -> String {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let mut names: Vec<String> = chat.owner.iter().filter(|o| Some(o.as_str()) != me).map(|o| s.person_name(o)).collect();
    if chat.readers.iter().any(|r| r == "*") {
        names.push(t!("together_everyone").into());
        return names.join(", ");
    }
    names.extend(chat.readers.iter().filter(|r| Some(r.as_str()) != me).map(|r| s.person_name(r)));
    if chat.owner.is_some() {
        names.push(t!("together_you").into());
    }
    names.join(", ")
}

/// Under the header of a shared chat: that it is one, and who reads it.
pub(crate) fn line(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.shown_chat().filter(|c| c.together == Some(true) && !c.readers.is_empty())?;
    let words = t!("together_line", who = who(s, chat));
    Some(
        row()
            .key("together-line")
            .label(words.clone())
            .w_full()
            .px(16.0)
            .pb(6.0)
            .gap(6.0)
            .center()
            .child(icon(&USERS, 14.0).color(p.muted))
            .child(text(words).font(TextStyle::new(13.0, 400.0)).color(p.muted).truncate().shrink().min_w(0.0)),
    )
}

/// Asked once, over the composer of the main chat with a bot shared before its chat came along.
pub(crate) fn ask_bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.shown_chat().filter(|c| c.together.is_none() && switchable(s, c) == Some(false))?;
    let said = s.store.chats().iter().any(|c| c.bot == chat.bot && c.together.is_some() && s.store.others_chat(&c.id).is_none());
    if said || s.main_chat_of(&chat.bot).is_none_or(|main| main.id != chat.id) {
        return None;
    }
    let answer = |key: &str, glyph: &'static Icon, words: &str, on: bool| {
        let id = chat.id.clone();
        row()
            .key(key.to_owned())
            .role("button")
            .label(words.to_owned())
            .h(28.0)
            .px(10.0)
            .gap(6.0)
            .radius(8.0)
            .center_y()
            .fill(p.layer3)
            .hover(p.layer2)
            .child(icon(glyph, 14.0).color(p.text))
            .child(text(words.to_owned()).font(TextStyle::new(13.0, 500.0)).color(p.text))
            .on_press(move |s: &mut Host| s.set_together(id.clone(), on))
    };
    Some(
        row()
            .key("together-ask")
            .mx(16.0)
            .mb(8.0)
            .px(12.0)
            .py(8.0)
            .gap(10.0)
            .radius(12.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .child(text(t!("together_ask", who = who(s, chat))).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap().grow(1.0).min_w(0.0))
            .child(answer("together-no", &USER_ROUND, t!("together_no"), false))
            .child(answer("together-yes", &USERS, t!("together_yes"), true)),
    )
}
