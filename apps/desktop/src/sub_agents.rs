//! The sub-agents of the open chat, in one card over the composer. A sub-agent is long work a bot handed to a chat of
//! its own (`thread_start` on the server) so it goes on answering here; its report comes back to this chat when it
//! ends. Each one still working shows as its bot's face at work, its title and a way to stop it; the finished ones fold
//! into one line, since their reports are already in the chat, and open to the list on a press. In a sub-agent's own
//! chat the card leads back to the chat it came from.

use std::cell::RefCell;

use crate::shell::{CHECK, CHEVRON_DOWN, CHEVRON_LEFT, CHEVRON_RIGHT, SQUARE};
use crate::text::t;
use crate::Host;
use protocol::{Chat, ThreadStatus};
use rune::{El, TextStyle, col, icon, row, spacer, text};
use session_view::palette::Pal;

/// How many working sub-agents show one by one, and how many finished ones the opened list holds.
const WORKING_SHOWN: usize = 3;
const FINISHED_SHOWN: usize = 6;

thread_local! {
    /// The chat whose list of finished sub-agents is open: it closes when another chat is opened.
    static OPEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// How a sub-agent stands, in words: a failed or stopped one is not shown as done.
fn state(chat: &Chat) -> &'static str {
    match (chat.running_turn.is_some(), chat.thread_status) {
        (true, _) => t!("sub_agents_running"),
        (false, Some(ThreadStatus::Failed)) => t!("sub_agents_failed"),
        (false, Some(ThreadStatus::Stopped)) => t!("sub_agents_stopped"),
        _ => t!("sub_agents_done"),
    }
}

pub(crate) fn bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.store.chats().iter().find(|c| Some(&c.id) == s.chat.as_ref())?;
    if let Some(parent) = &chat.thread_of {
        return Some(card(p).child(back_line(s, p, chat, parent.clone())));
    }
    let mine: Vec<&Chat> = s.store.chats().iter().rev().filter(|c| c.thread_of.as_deref() == Some(chat.id.as_str())).collect();
    if mine.is_empty() {
        return None;
    }
    let (working, finished): (Vec<&Chat>, Vec<&Chat>) = mine.into_iter().partition(|c| c.running_turn.is_some());
    let mut out = card(p);
    for c in working.iter().take(WORKING_SHOWN) {
        out = out.child(working_line(s, p, c));
    }
    if !finished.is_empty() {
        let open = OPEN.with_borrow(|o| o.as_deref() == Some(chat.id.as_str()));
        out = out.child(finished_line(p, &chat.id, finished.len(), open));
        if open {
            for c in finished.iter().take(FINISHED_SHOWN) {
                out = out.child(finished_item(s, p, c));
            }
        }
    }
    Some(out)
}

fn card(p: &Pal) -> El {
    col().key("sub-agents").mx(16.0).mb(6.0).py(2.0).radius(10.0).fill(p.layer1).border(1.0, p.border)
}

/// A line of the card that opens `open` on a press.
fn line(key: String, open: String) -> El {
    row().key(key).role("button").h(34.0).px(12.0).gap(8.0).center_y().min_w(0.0).on_press(move |s: &mut Host| s.select(&open))
}

fn title(words: &str, p: &Pal) -> El {
    text(words.to_owned()).font(style(13.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0)
}

fn note(words: &str, p: &Pal) -> El {
    text(words.to_owned()).font(style(12.0, 400.0)).color(p.muted)
}

fn face(s: &Host, chat: &Chat, size: f32, working: bool) -> Option<El> {
    let bot = s.store.bots().iter().find(|b| b.id == chat.bot)?;
    if !working {
        return Some(crate::shell::avatar(bot, size));
    }
    let doing = crate::doing::face_in(s, &bot.id, &chat.id);
    Some(crate::shell::acting(bot, size, doing, s.window_focused, &format!("sub-agent-{}", chat.id)))
}

fn stop_button(p: &Pal, chat: &str) -> El {
    let id = chat.to_owned();
    row()
        .key(format!("sub-agent-stop-{id}"))
        .role("button")
        .label(t!("sub_agents_stop_label"))
        .help(t!("sub_agents_stop_label"))
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .radius(6.0)
        .center_y()
        .fill(p.layer3)
        .hover(p.layer2)
        .child(icon(&SQUARE, 11.0).color(p.text))
        .child(text(t!("shell_stop")).font(style(12.0, 500.0)).color(p.text))
        .on_press(move |s: &mut Host| s.stop_thread(id.clone()))
}

fn working_line(s: &Host, p: &Pal, c: &Chat) -> El {
    line(format!("sub-agent-{}", c.id), c.id.clone())
        .label(t!("sub_agents_here", title = c.title, state = state(c)))
        .children(face(s, c, 18.0, true))
        .child(title(&c.title, p))
        .child(note(state(c), p))
        .child(spacer())
        .child(stop_button(p, &c.id))
}

/// The folded finished ones: how many, and a press opens or closes their list.
fn finished_line(p: &Pal, chat: &str, count: usize, open: bool) -> El {
    let id = chat.to_owned();
    row()
        .key("sub-agents-finished")
        .role("button")
        .label(t!("sub_agents_finished"))
        .h(34.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .child(icon(&CHECK, 14.0).color(p.success))
        .child(text(t!("sub_agents_finished")).font(style(13.0, 500.0)).color(p.text))
        .child(
            row()
                .key("sub-agents-count")
                .h(18.0)
                .px(6.0)
                .radius(9.0)
                .center()
                .fill(p.layer3)
                .child(text(count.to_string()).font(style(11.0, 600.0)).color(p.muted)),
        )
        .child(spacer())
        .child(icon(&CHEVRON_DOWN, 14.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 }))
        .on_press(move |_: &mut Host| OPEN.with_borrow_mut(|o| *o = if o.as_deref() == Some(id.as_str()) { None } else { Some(id.clone()) }))
}

fn finished_item(s: &Host, p: &Pal, c: &Chat) -> El {
    line(format!("sub-agent-{}", c.id), c.id.clone())
        .label(t!("sub_agents_here", title = c.title, state = state(c)))
        .hover(p.layer2)
        .radius(8.0)
        .mx(4.0)
        .children(face(s, c, 16.0, false))
        .child(title(&c.title, p))
        .child(note(state(c), p))
        .child(spacer())
        .child(icon(&CHEVRON_RIGHT, 14.0).color(p.muted))
}

/// In a sub-agent's own chat: back to the chat it came from, with what this one is and how it stands.
fn back_line(s: &Host, p: &Pal, chat: &Chat, parent: String) -> El {
    let stop = chat.running_turn.is_some().then(|| stop_button(p, &chat.id));
    line(format!("sub-agent-of-{}", chat.id), parent)
        .label(t!("sub_agents_back"))
        .child(icon(&CHEVRON_LEFT, 14.0).color(p.muted))
        .child(text(t!("sub_agents_back")).font(style(13.0, 500.0)).color(p.text))
        .children(face(s, chat, 16.0, chat.running_turn.is_some()))
        .child(note(&t!("sub_agents_here", title = chat.title, state = state(chat)), p).truncate().shrink().min_w(0.0))
        .child(spacer())
        .children(stop)
}
