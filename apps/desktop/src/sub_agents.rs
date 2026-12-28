//! The sub-agents of the open chat, in one card over the composer. A sub-agent is long work a bot handed to a chat of
//! its own (`thread_start` on the server) so it goes on answering here; its report comes back to this chat when it
//! ends. Only the ones still working show, each as its bot's face at work, its title and a way to stop it; when none is
//! left working the card goes away. A finished, failed or stopped one stays out of it: its report is already in this
//! chat and its own chat is in the sidebar. In a sub-agent's own chat the card leads back to the chat it came from.

use crate::shell::{CHEVRON_LEFT, SQUARE};
use crate::text::t;
use crate::Host;
use protocol::{Chat, ThreadStatus};
use rune::{El, TextStyle, col, icon, row, spacer, text};
use session_view::palette::Pal;

/// How many working sub-agents show one by one.
const WORKING_SHOWN: usize = 3;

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
    let working: Vec<&Chat> = s
        .store
        .chats()
        .iter()
        .rev()
        .filter(|c| c.thread_of.as_deref() == Some(chat.id.as_str()) && c.running_turn.is_some())
        .collect();
    if working.is_empty() {
        return None;
    }
    let mut out = card(p);
    for c in working.iter().take(WORKING_SHOWN) {
        out = out.child(working_line(s, p, c));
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

/// In a sub-agent's own chat: back to the chat it came from, with what this one is and how it stands.
fn back_line(s: &Host, p: &Pal, chat: &Chat, parent: String) -> El {
    let stop = chat.running_turn.is_some().then(|| stop_button(p, &chat.id));
    line(format!("sub-agent-of-{}", chat.id), parent)
        .label(t!("sub_agents_back"))
        .child(icon(&CHEVRON_LEFT, 14.0).mirror_in_rtl().color(p.muted))
        .child(text(t!("sub_agents_back")).font(style(13.0, 500.0)).color(p.text))
        .children(face(s, chat, 16.0, chat.running_turn.is_some()))
        .child(note(&t!("sub_agents_here", title = chat.title, state = state(chat)), p).truncate().shrink().min_w(0.0))
        .child(spacer())
        .children(stop)
}
