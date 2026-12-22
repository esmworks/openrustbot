//! A reply's buttons when they stand beside its card, in narrow reading: after the timeline's Copy, the emoji and
//! Reply, the ones used most, then one button whose menu holds the rest. Beside the card there is room for a few; under
//! it, `actions::reply_buttons` shows them all.

use rune::{El, Tx};
use session_view::palette::Pal;

use crate::actions::{self, button};
use crate::text::t;
use crate::{Host, shell};

/// One of the reply's actions the menu offers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Whole,
    Raw,
    Speak,
    Pin,
    Fork,
    Skill,
    Delete,
}

const ITEMS: [(Item, &str); 7] = [
    (Item::Whole, "whole"),
    (Item::Raw, "raw"),
    (Item::Speak, "speak"),
    (Item::Pin, "pin"),
    (Item::Fork, "fork"),
    (Item::Skill, "skill"),
    (Item::Delete, "delete"),
];

/// The buttons beside reply `id` of `chat`.
pub fn beside(s: &Host, p: &Pal, chat: &str, id: &str) -> Vec<El> {
    let mut out = Vec::new();
    if let (Some(words), Some(saved)) = (actions::reply_words(s, chat, id), actions::stored(s, chat, id)) {
        if s.store.others_chat(chat).is_none() {
            out.push(actions::react_button(p, id));
        }
        out.push(actions::reply_button(p, id, chat, &saved.id, &words));
    }
    if !offered(s, chat, id).is_empty() {
        let (key, chat, id) = (format!("more-{id}"), chat.to_owned(), id.to_owned());
        let anchor = key.clone();
        out.push(button(p, key, t!("actions_more"), &shell::ELLIPSIS).on_press(move |s: &mut Host, tx: &mut Tx| {
            // Read again on the press: the reply may have been pinned or read aloud since the button was drawn.
            let mut menu = rune::PopupMenu::new();
            for item in offered(s, &chat, &id) {
                menu = menu.item(rune::PopupItem::new(word(item), label(s, &chat, &id, item)));
            }
            let (chat, id) = (chat.clone(), id.clone());
            tx.popup_menu(menu, anchor.clone(), move |s: &mut Host, picked, tx| {
                if let Some(item) = picked.and_then(|w| ITEMS.iter().find(|(_, x)| *x == w)).map(|(i, _)| *i) {
                    run(s, &chat, &id, item, tx);
                }
            });
        }));
    }
    out
}

/// What the menu holds for reply `id`, each only where it can be done, in the order shown.
fn offered(s: &Host, chat: &str, id: &str) -> Vec<Item> {
    let mut out = Vec::new();
    // With the preference on, every turn is open and there is nothing to close.
    if actions::turn_hides(s, chat, id) && !s.prefs.all {
        out.push(Item::Whole);
    }
    if actions::reply_words(s, chat, id).is_some() {
        out.push(Item::Raw);
        if actions::speech_available() || crate::read_aloud::through_server(s) {
            out.push(Item::Speak);
        }
    }
    // The rest act on the saved message; the running turn has none yet.
    let Some(saved) = actions::stored(s, chat, id) else { return out };
    // In another person's shared chat, what changes the chat or the bot is theirs.
    if s.store.others_chat(chat).is_some() {
        return out;
    }
    out.push(Item::Pin);
    let archived = actions::bot_archived(s, chat);
    if !archived {
        out.push(Item::Fork);
    }
    if actions::took_steps(saved) && !archived {
        out.push(Item::Skill);
    }
    out.push(Item::Delete);
    out
}

fn word(item: Item) -> &'static str {
    ITEMS.iter().find(|(i, _)| *i == item).map_or("", |(_, w)| w)
}

fn label(s: &Host, chat: &str, id: &str, item: Item) -> String {
    match item {
        Item::Whole if s.actions.whole(id) => t!("actions_only_reply"),
        Item::Whole => t!("actions_whole"),
        Item::Raw if s.actions.raw(id) => t!("actions_show_formatted"),
        Item::Raw => t!("actions_show_markdown"),
        Item::Speak if s.actions.speaking(id) => t!("actions_stop_reading"),
        Item::Speak => t!("actions_read_aloud"),
        Item::Pin if actions::stored(s, chat, id).is_some_and(|m| actions::pinned_in(s, chat, &m.id)) => t!("actions_unpin"),
        Item::Pin => t!("actions_pin"),
        Item::Fork => t!("actions_fork"),
        Item::Skill => t!("actions_save_skill"),
        Item::Delete => t!("actions_delete"),
    }
    .to_owned()
}

/// Does what the menu's `item` says to reply `id` of `chat`, as its button under the reply would.
fn run(s: &mut Host, chat: &str, id: &str, item: Item, tx: &mut Tx) {
    let message = actions::stored(s, chat, id).map(|m| m.id.clone());
    match item {
        Item::Whole => {
            s.actions.toggle_whole(id);
            s.rebuild();
            tx.instant();
        }
        Item::Raw => s.actions.toggle_raw(id),
        Item::Speak => {
            let Some(words) = actions::reply_words(s, chat, id) else { return };
            let voice = actions::reply_bot(s, chat, id).and_then(|b| s.store.bots().iter().find(|x| x.id == b)).and_then(|b| b.voice.clone());
            s.read_aloud(id, &words, voice.as_deref());
            tx.instant();
        }
        Item::Pin => {
            let Some(message) = message else { return };
            let pinned = actions::pinned_in(s, chat, &message);
            actions::set_pin(s, chat.to_owned(), (!pinned).then_some(message));
        }
        Item::Fork => {
            if let Some(message) = message {
                actions::fork(s, message);
            }
        }
        Item::Skill => {
            if let Some(message) = message {
                actions::save_as_skill(s, message);
            }
        }
        Item::Delete => {
            if let Some(message) = message {
                actions::ask_delete(s, message);
            }
        }
    }
}
