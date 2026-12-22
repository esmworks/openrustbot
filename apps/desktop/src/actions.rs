//! The buttons under a message: under a bot's reply after its Copy, and under the person's own prompt. Each shows only
//! where what it does can be done. Also what those buttons leave in view: the emoji on a reply, the line a prompt
//! answers, the message pinned over the chat and the one the next prompt will answer.

use std::collections::HashSet;
use std::io::Write as _;
use std::process::{Child, Command, Stdio};

use opencode_kit::model::{Message, Part};
use protocol::{Author, ChatMessage};
use rune::{El, TextStyle, Tx, icon, row, text};
use session_view::palette::Pal;

use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, Incoming, panels::Loaded, shell};

/// The emoji a reply can be given, in the order offered.
pub const EMOJIS: [&str; 8] = ["👍", "👎", "❤️", "😂", "🙏", "🔥", "👏", "🎉"];

/// The bot's message the next prompt answers, chosen with Reply.
pub struct Replying {
    pub chat: String,
    pub message: String,
    /// The start of its words, as the bar over the composer shows them.
    pub text: String,
}

/// What the buttons show between presses.
#[derive(Default)]
pub struct Actions {
    /// Replies shown as their markdown is written.
    raw: HashSet<String>,
    /// Turns opened to show their tool calls, thinking and in-between words, by the turn as the timeline names it.
    whole: HashSet<String>,
    /// The reply being read aloud, and the process reading it.
    speaking: Option<(String, Child)>,
    /// The reply whose audio is being made by the person's text-to-speech model, before it plays.
    pub(crate) fetching: Option<String>,
    /// The audio file being played, removed once it is done.
    pub(crate) played: Option<std::path::PathBuf>,
    /// The reply, as the timeline names it, whose emoji are offered in place of its own.
    picker: Option<String>,
    pub replying: Option<Replying>,
    /// Prompts left last in their chat because the reply after them was deleted: they wait on nothing.
    pub answered: HashSet<String>,
    /// Moves whenever any button would draw differently, so the rows that hold them are built again.
    pub version: u64,
}

impl Actions {
    pub fn raw(&self, id: &str) -> bool {
        self.raw.contains(id)
    }

    pub fn whole(&self, id: &str) -> bool {
        self.whole.contains(id)
    }

    pub(crate) fn toggle_whole(&mut self, id: &str) {
        if !self.whole.remove(id) {
            self.whole.insert(id.to_owned());
        }
        self.version += 1;
    }

    pub(crate) fn toggle_raw(&mut self, id: &str) {
        if !self.raw.remove(id) {
            self.raw.insert(id.to_owned());
        }
        self.version += 1;
    }

    fn toggle_picker(&mut self, id: &str) {
        self.picker = if self.picker.as_deref() == Some(id) { None } else { Some(id.to_owned()) };
        self.version += 1;
    }

    fn close_picker(&mut self) {
        if self.picker.take().is_some() {
            self.version += 1;
        }
    }

    /// Whether a reply is being read aloud now.
    pub fn reading(&self) -> bool {
        self.speaking.is_some()
    }

    pub(crate) fn speaking(&self, id: &str) -> bool {
        self.speaking.as_ref().is_some_and(|(at, _)| at == id) || self.fetching.as_deref() == Some(id)
    }

    /// Plays an audio file for reply `id`; the file is removed once it is done or stopped.
    pub(crate) fn play(&mut self, id: &str, file: std::path::PathBuf, pace: crate::prefs::Speech) -> std::io::Result<()> {
        self.stop_speech();
        let mut player = Command::new("/usr/bin/afplay");
        if let Some(rate) = pace.playback() {
            // The best quality keeps a voice's pitch as it is played faster or slower.
            player.args(["-r", &rate.to_string(), "-q", "1"]);
        }
        let child = player.arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let child = match child {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_file(&file);
                return Err(e);
            }
        };
        self.speaking = Some((id.to_owned(), child));
        self.played = Some(file);
        self.version += 1;
        Ok(())
    }

    /// Reads `words` aloud for reply `id` in `voice` (the bot's), or stops when that reply is the one being read.
    /// Another reply being read stops first.
    pub(crate) fn toggle_speech(&mut self, id: &str, words: &str, voice: Option<&str>, pace: crate::prefs::Speech) -> Result<(), String> {
        let again = self.speaking(id);
        self.stop_speech();
        if again {
            return Ok(());
        }
        let child = speak(&spoken(words), reading_voice(voice).as_deref(), pace.rate()).map_err(|e| t!("actions_speech_failed", error = e))?;
        self.speaking = Some((id.to_owned(), child));
        self.version += 1;
        Ok(())
    }

    pub(crate) fn stop_speech(&mut self) {
        if let Some((_, mut child)) = self.speaking.take() {
            let _ = child.kill();
            let _ = child.wait();
            self.version += 1;
        }
        if self.fetching.take().is_some() {
            self.version += 1;
        }
        if let Some(file) = self.played.take() {
            let _ = std::fs::remove_file(file);
        }
    }

    /// True when reading aloud ended on its own since the last look, so its button turns back.
    pub fn poll(&mut self) -> bool {
        let done = self.speaking.as_mut().is_some_and(|(_, c)| !matches!(c.try_wait(), Ok(None)));
        if done {
            self.speaking = None;
            if let Some(file) = self.played.take() {
                let _ = std::fs::remove_file(file);
            }
            self.version += 1;
        }
        done
    }
}

impl Drop for Actions {
    fn drop(&mut self) {
        self.stop_speech();
    }
}

/// A 20 pt button with a 14 pt glyph, as the reply's Copy is drawn, naming what it does to a pointer resting on it.
pub(crate) fn button(p: &Pal, key: String, label: &str, glyph: &'static rune::Icon) -> El {
    button_with(p, key, label, icon(glyph, 14.0).color(p.icon_muted))
}

/// [`button`] around a glyph drawn by the caller.
fn button_with(p: &Pal, key: String, label: &str, glyph: El) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .help_above()
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .hover(p.hover)
        .press(p.pressed)
        .child(glyph)
}

/// The buttons after a reply's Copy. `id` is the reply as the timeline names it.
pub fn reply_buttons(s: &Host, p: &Pal, session: &str, id: &str) -> Vec<El> {
    let words = reply_words(s, session, id);
    let mut out = Vec::new();
    if turn_hides(s, session, id) {
        let open = s.actions.whole(id) || s.prefs.all;
        let key = id.to_owned();
        let label = if open { t!("actions_only_reply") } else { t!("actions_whole") };
        let help = if open { t!("actions_hide_steps") } else { t!("actions_show_steps") };
        // With the preference on, every turn is open and the button has nothing to close.
        if !s.prefs.all {
            out.push(
                row()
                    .key(format!("whole-{id}"))
                    .role("button")
                    .label(help.to_owned())
                    .help(help.to_owned())
                    .help_above()
                    .h(20.0)
                    .px(6.0)
                    .center_y()
                    .radius(4.0)
                    .hover(p.hover)
                    .press(p.pressed)
                    .child(text(label).font(TextStyle::new(12.0, 400.0)).color(p.icon_muted))
                    .on_press(move |s: &mut Host, tx: &mut Tx| {
                        s.actions.toggle_whole(&key);
                        s.rebuild();
                        tx.instant();
                    }),
            );
        }
    }
    if let Some(words) = &words {
        let raw = s.actions.raw(id);
        let key = id.to_owned();
        out.push(
            button(p, format!("raw-{id}"), if raw { t!("actions_show_formatted") } else { t!("actions_show_markdown") }, &shell::FILE_CODE).on_press(move |s: &mut Host| s.actions.toggle_raw(&key)),
        );
        if speech_available() || crate::read_aloud::through_server(s) {
            let speaking = s.actions.speaking(id);
            let (key, words) = (id.to_owned(), words.clone());
            let voice = reply_bot(s, session, id).and_then(|b| s.store.bots().iter().find(|x| x.id == b)).and_then(|b| b.voice.clone());
            out.push(
                button(p, format!("speak-{id}"), if speaking { t!("actions_stop_reading") } else { t!("actions_read_aloud") }, if speaking { &shell::SQUARE } else { &shell::VOLUME }).on_press(
                    move |s: &mut Host, tx: &mut Tx| {
                        s.read_aloud(&key, &words, voice.as_deref());
                        tx.instant();
                    },
                ),
            );
        }
    }
    // The rest act on the saved message; the running turn has none yet.
    let Some(saved) = stored(s, session, id) else { return out };
    let chat = session.to_owned();
    let message = saved.id.clone();
    let m = message.clone();
    // In another person's shared chat, what changes the chat or the bot is theirs.
    if s.store.others_chat(&chat).is_some() {
        out.extend(words.map(|words| reply_button(p, id, &chat, &message, &words)));
        return out;
    }
    out.push(button(p, format!("delete-{id}"), t!("actions_delete"), &shell::TRASH).on_press(move |s: &mut Host| ask_delete(s, m.clone())));
    if let Some(words) = words {
        out.push(react_button(p, id));
        out.push(reply_button(p, id, &chat, &message, &words));
    }
    let archived = bot_archived(s, &chat);
    if !archived {
        let m = message.clone();
        out.push(button(p, format!("fork-{id}"), t!("actions_fork"), &shell::GIT_BRANCH).on_press(move |s: &mut Host| fork(s, m.clone())));
    }
    if took_steps(saved) && !archived {
        let m = message.clone();
        out.push(button(p, format!("skill-{id}"), t!("actions_save_skill"), &shell::SPARKLES).on_press(move |s: &mut Host| save_as_skill(s, m.clone())));
    }
    let pinned = pinned_in(s, &chat, &message);
    let m = message;
    out.push(button(p, format!("pin-{id}"), if pinned { t!("actions_unpin") } else { t!("actions_pin") }, &shell::PIN).on_press(move |s: &mut Host| {
        set_pin(s, chat.clone(), (!pinned).then(|| m.clone()));
    }));
    out
}

/// Opens the emoji to put on reply `id`.
pub(crate) fn react_button(p: &Pal, id: &str) -> El {
    let key = id.to_owned();
    button(p, format!("react-{id}"), t!("actions_react"), &shell::SMILE_PLUS).on_press(move |s: &mut Host, tx: &mut Tx| {
        s.actions.toggle_picker(&key);
        tx.instant();
    })
}

/// Makes reply `id`, saved as `message` in `chat`, the one the next prompt answers.
pub(crate) fn reply_button(p: &Pal, id: &str, chat: &str, message: &str, words: &str) -> El {
    let (m, chat, text) = (message.to_owned(), chat.to_owned(), excerpt(words, 160));
    button(p, format!("reply-{id}"), t!("actions_reply"), &shell::REPLY).on_press(move |s: &mut Host, tx: &mut Tx| {
        s.actions.replying = Some(Replying { chat: chat.clone(), message: m.clone(), text: text.clone() });
        s.actions.version += 1;
        if s.side_chat() == Some(chat.as_str()) {
            s.focus_side_box();
        } else {
            s.edit.focused = true;
        }
        tx.instant();
    })
}

/// Whether the bot of `chat` was archived: its replies can no longer be forked or kept as skills.
pub(crate) fn bot_archived(s: &Host, chat: &str) -> bool {
    s.store.chats().iter().find(|c| c.id == chat).and_then(|c| s.store.bots().iter().find(|b| b.id == c.bot)).is_some_and(|b| b.archived == Some(true))
}

/// An answer that took steps can be kept as a skill: the bot proposes it, and nothing is saved until accepted.
pub(crate) fn took_steps(saved: &ChatMessage) -> bool {
    matches!(saved.author, Author::Bot { .. }) && saved.parts.iter().any(|part| matches!(part, protocol::Part::Tool { .. }))
}

/// Whether `message` is the one pinned over `chat`.
pub(crate) fn pinned_in(s: &Host, chat: &str, message: &str) -> bool {
    s.store.chats().iter().find(|c| c.id == chat).and_then(|c| c.pinned.as_ref()).is_some_and(|q| q.id == message)
}

/// What stays in view before a reply's Copy: the emoji the person put on it, or while choosing, the emoji offered.
pub fn reply_badges(s: &Host, p: &Pal, session: &str, id: &str) -> Vec<El> {
    let Some(saved) = stored(s, session, id) else { return Vec::new() };
    let message = saved.id.clone();
    let current = saved.reaction.clone();
    if s.actions.picker.as_deref() == Some(id) {
        let mut out: Vec<El> = EMOJIS
            .iter()
            .map(|&emoji| {
                let chosen = current.as_deref() == Some(emoji);
                let m = message.clone();
                let label = if chosen { t!("actions_remove_reaction").to_owned() } else { t!("actions_reaction", emoji = emoji) };
                let glyph = text(emoji).font(TextStyle::new(13.0, 400.0));
                let b = button_with(p, format!("emoji-{id}-{emoji}"), &label, glyph);
                let b = if chosen { b.fill(p.layer3) } else { b };
                b.on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.actions.close_picker();
                    react(s, m.clone(), (!chosen).then(|| emoji.to_owned()));
                    tx.instant();
                })
            })
            .collect();
        out.push(button(p, format!("emoji-close-{id}"), t!("actions_close"), &shell::X).on_press(move |s: &mut Host, tx: &mut Tx| {
            s.actions.close_picker();
            tx.instant();
        }));
        return out;
    }
    let Some(emoji) = current else { return Vec::new() };
    vec![reaction_chip(p, format!("reaction-{id}"), emoji, message)]
}

/// The emoji the person put on a bot's message, pressed to take it off.
fn reaction_chip(p: &Pal, key: String, emoji: String, message: String) -> El {
    row()
        .key(key)
        .role("button")
        .label(t!("actions_reaction_chip", emoji = emoji))
        .help(t!("actions_remove_reaction").to_owned())
        .help_above()
        .h(20.0)
        .px(6.0)
        .center_y()
        .radius(10.0)
        .fill(p.layer2)
        .hover(p.hover)
        .press(p.pressed)
        .child(text(emoji).font(TextStyle::new(13.0, 400.0)))
        .on_press(move |s: &mut Host| react(s, message.clone(), None))
}

/// The footer under a bot's reply that another reply of the same turn follows, written by the transcript as
/// [`session_view::HOST_FOOTER`]`chat:id` (`id` the reply as the timeline names it). The timeline gives a turn one
/// footer, under its last reply, so this one's Copy, emoji and other buttons go in a line of their own: shown while
/// the reply is hovered, its emoji always.
pub fn earlier_reply(s: &Host, p: &Pal, body: &str) -> Option<El> {
    use session_view::TimelineHost as _;
    let (chat, id) = body.strip_prefix(session_view::HOST_FOOTER)?.split_once(':')?;
    let t = s.transcript(chat)?;
    let at = t.messages.iter().position(|m| matches!(m, Message::Assistant(a) if a.id == id))?;
    Some(session_view::timeline::tail::settled_tail(s, p, t, Some(at), at, false, false, false))
}

/// The emoji the bot put on the person's prompt `id`, in view under it. Only the bot takes it off, so it is no button.
pub fn bot_reaction(s: &Host, p: &Pal, id: &str) -> Option<El> {
    let (chat, message) = shown_prompt(s, id)?;
    let emoji = message.reaction.clone()?;
    let bot = s.store.chats().iter().find(|c| c.id == chat).and_then(|c| s.store.bots().iter().find(|b| b.id == c.bot)).map(|b| b.name.trim().to_owned()).unwrap_or_default();
    let label = t!("actions_bot_reaction", bot = bot, emoji = emoji);
    Some(
        row()
            .key(format!("bot-reaction-{id}"))
            .label(label.clone())
            .help(label)
            .help_above()
            .h(20.0)
            .px(6.0)
            .center_y()
            .radius(10.0)
            .fill(p.layer2)
            .child(text(emoji).font(TextStyle::new(13.0, 400.0))),
    )
}

/// Moves whenever [`bot_reaction`] of prompt `id` shows another emoji.
pub fn bot_reaction_version(s: &Host, id: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let Some(emoji) = shown_prompt(s, id).and_then(|(_, m)| m.reaction.as_deref()) else { return 0 };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    emoji.hash(&mut h);
    h.finish()
}

/// The prompt `id` in a chat on screen, the main one's or the one beside it, with that chat. The timeline asks for
/// the emoji under a prompt by its id alone, and ids are the server's, the same in no two chats.
fn shown_prompt<'a>(s: &'a Host, id: &str) -> Option<(&'a str, &'a ChatMessage)> {
    [s.chat.as_deref(), s.side_chat()].into_iter().flatten().find_map(|chat| {
        s.store.messages(chat).iter().find(|m| m.id == id && matches!(m.author, Author::Person { .. })).map(|m| (chat, m))
    })
}

/// The buttons under the person's own prompt `id`, whose words are `body`.
pub fn own_buttons(s: &Host, p: &Pal, session: &str, id: &str, body: &str) -> Vec<El> {
    let mut out = Vec::new();
    if !body.trim().is_empty() {
        let key = format!("copy-u-{id}");
        let words = session_view::without_host_lines(body);
        let glyph = session_view::copied::glyph(s, &key, 14.0, p.icon_muted);
        out.push(button_with(p, format!("copy-{id}"), t!("actions_copy"), glyph).on_press(move |s: &mut Host, tx: &mut Tx| {
            tx.copy(words.clone());
            session_view::copied::mark_copied(s, key.clone(), tx);
        }));
    }
    let chat = session.to_owned();
    let messages = s.store.messages(&chat);
    let Some(at) = messages.iter().position(|m| m.id == id) else { return out };
    let Some(message) = messages.get(at) else { return out };
    if s.store.others_chat(&chat).is_some() {
        return out;
    }
    let running = s.store.live(&chat).is_some();
    let own = matches!(&message.author, Author::Person { id: who, .. } if s.me.as_ref().is_some_and(|me| &me.id == who));
    let waiting = running && waits_its_turn(messages, at);
    // The server keeps a prompt the running turn still answers and takes back nothing else while a turn runs, but
    // words still waiting for their turn can be written again or let go.
    if own && waiting {
        // Only this message comes back, and nothing else changes: no need to ask first.
        let words = crate::queued_bar::words_of(message);
        let (m, chat) = (id.to_owned(), chat.clone());
        out.push(button(p, format!("edit-waiting-{id}"), t!("actions_edit_waiting"), &shell::PENCIL).on_press(move |s: &mut Host| {
            s.edit_waiting(chat.clone(), m.clone(), words.clone());
        }));
    } else if own && !running {
        let (m, chat) = (id.to_owned(), chat.clone());
        out.push(button(p, format!("rewind-{id}"), t!("actions_rewind"), &shell::HISTORY).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("actions_rewind").into(),
                words: format!("{} {}", t!("actions_rewind_words"), t!("actions_rewind_files")),
                yes: t!("actions_rewind_yes"),
                then: YesFor::Rewind(chat.clone(), m.clone()),
            });
        }));
    }
    let answered = messages.get(at + 1..).is_some_and(|after| after.iter().any(|m| matches!(m.author, Author::Bot { .. })));
    if !running || answered || waiting {
        let m = id.to_owned();
        out.push(button(p, format!("delete-{id}"), t!("actions_delete"), &shell::TRASH).on_press(move |s: &mut Host| ask_delete(s, m.clone())));
    }
    out
}

/// Whether the person's message at `at` waits behind the running turn: it is among the person's messages since the
/// bot last spoke, another of them came before it, and the turn answers that one. Words sent together before a turn
/// starts are read together, so this can take one for waiting that the turn reads; the server then says the bot is on
/// it. Two messages sent in a row long ago, with the bot's answers after them, wait for nothing.
pub(crate) fn waits_its_turn(messages: &[protocol::ChatMessage], at: usize) -> bool {
    let Some(before) = messages.get(..at) else { return false };
    if !matches!(messages.get(at).map(|m| &m.author), Some(Author::Person { .. })) {
        return false;
    }
    if messages.get(at + 1..).is_some_and(|after| after.iter().any(|m| matches!(m.author, Author::Bot { .. }))) {
        return false;
    }
    // A prompt the bot answered with an emoji alone has no reply after it, but was answered all the same.
    before.iter().rev().take_while(|m| !matches!(m.author, Author::Bot { .. }) && m.reaction.is_none()).any(|m| matches!(m.author, Author::Person { .. }))
}

/// The line at the top of prompt `id` naming the bot's message it answers.
pub fn user_quote(s: &Host, p: &Pal, session: &str, id: &str) -> Option<El> {
    let chat = session;
    let m = s.store.messages(chat).iter().chain(s.store.pending(chat)).find(|m| m.id == id)?;
    let quoted = m.reply_to.as_ref()?;
    // On a coloured bubble its words are white; the quote goes with them, a little quieter.
    let ink = if session_view::TimelineHost::bubble_fill(s, p).is_some() { rune::Color::WHITE.alpha(0.75) } else { p.muted };
    Some(
        row()
            .key("reply-quote")
            .mb(6.0)
            .gap(6.0)
            .center_y()
            .label(t!("actions_replied", text = plain(&quoted.text)))
            .child(icon(&shell::REPLY, 12.0).color(ink))
            .child(text(plain(&quoted.text)).font(TextStyle::new(12.0, 400.0)).color(ink).truncate()),
    )
}

/// The message pinned over the open chat: pressing it shows it, the cross unpins it.
pub fn pinned_bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.store.chats().iter().find(|c| Some(&c.id) == s.chat.as_ref())?;
    let pin = chat.pinned.as_ref()?;
    let (chat_id, message) = (chat.id.clone(), pin.id.clone());
    let unpin = chat_id.clone();
    Some(
        row()
            .key("pinned-bar")
            .mx(16.0)
            .mt(8.0)
            .mb(4.0)
            .h(36.0)
            .pl(12.0)
            .pr(6.0)
            .gap(8.0)
            .radius(10.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .child(icon(&shell::PIN, 14.0).color(p.muted))
            .child(
                row()
                    .key("pinned-show")
                    .role("button")
                    .label(t!("actions_go_pinned", text = plain(&pin.text)))
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .center_y()
                    .child(text(plain(&pin.text)).font(TextStyle::new(13.0, 400.0)).color(p.text).truncate())
                    .on_press(move |s: &mut Host, tx: &mut Tx| show_message(s, &chat_id, &message, tx)),
            )
            .children(
                s.store
                    .others_chat(&chat.id)
                    .is_none()
                    .then(|| button(p, "pinned-unpin".into(), t!("actions_unpin"), &shell::X).on_press(move |s: &mut Host| set_pin(s, unpin.clone(), None))),
            ),
    )
}

/// Over the composer of `chat`, the bot's message the next prompt there answers, with a cross that lets it go.
pub fn reply_bar(s: &Host, p: &Pal, chat: &str) -> Option<El> {
    let replying = s.actions.replying.as_ref().filter(|r| r.chat == chat)?;
    Some(
        row()
            .key(format!("reply-bar-{chat}"))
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
            .child(icon(&shell::REPLY, 14.0).color(p.muted))
            .child(text(t!("actions_replied", text = plain(&replying.text))).font(TextStyle::new(13.0, 400.0)).color(p.muted).grow(1.0).min_w(0.0).truncate())
            .child(button(p, "reply-cancel".into(), t!("actions_cancel_reply"), &shell::X).on_press(|s: &mut Host, tx: &mut Tx| {
                s.actions.replying = None;
                tx.instant();
            })),
    )
}

/// The bot's message the next prompt answers, taken for sending when it is in `chat` and still there.
pub(crate) fn take_reply(s: &mut Host, chat: &str) -> Option<Replying> {
    let r = s.actions.replying.take_if(|r| r.chat == chat)?;
    s.store.messages(chat).iter().any(|m| m.id == r.message).then_some(r)
}

/// Whether the turn `id` of `chat`, saved or running, has anything folded away.
pub(crate) fn turn_hides(s: &Host, chat: &str, id: &str) -> bool {
    match stored(s, chat, id) {
        Some(m) => crate::focus::hides(&m.parts, false),
        None => s.store.live(chat).filter(|l| l.turn == id).is_some_and(|l| crate::focus::hides(&l.parts, true)),
    }
}

/// The bot whose reply `id` of `chat` is: the saved message's author, else (a reply still being written) the chat's
/// bot.
pub(crate) fn reply_bot(s: &Host, chat: &str, id: &str) -> Option<String> {
    match stored(s, chat, id).map(|m| &m.author) {
        Some(Author::Bot { id, .. }) => Some(id.clone()),
        _ => s.store.chats().iter().find(|c| c.id == chat).map(|c| c.bot.clone()).or_else(|| s.open_bot_id().map(str::to_owned)),
    }
}

/// The saved bot message the timeline shows as reply `id` of `chat`.
pub(crate) fn stored<'a>(s: &'a Host, chat: &str, id: &str) -> Option<&'a ChatMessage> {
    s.store.messages(chat).iter().find(|m| matches!(m.author, Author::Bot { .. }) && m.turn.as_deref().unwrap_or(&m.id) == id)
}

pub(crate) fn ask_delete(s: &mut Host, message: String) {
    s.asking = Some(Ask::Yes {
        title: t!("actions_delete_title").into(),
        words: t!("actions_delete_words").into(),
        yes: t!("actions_delete"),
        then: YesFor::DeleteMessage(message),
    });
}

fn react(s: &mut Host, message: String, emoji: Option<String>) {
    let api = s.api.clone();
    s.act(async move {
        api.set_reaction(&message, emoji.as_deref()).await?;
        Ok(Loaded::Done)
    });
}

pub(crate) fn set_pin(s: &mut Host, chat: String, message: Option<String>) {
    let api = s.api.clone();
    s.act(async move {
        api.set_pin(&chat, message.as_deref()).await?;
        Ok(Loaded::Done)
    });
}

/// Asks the bot to propose the steps of its answer `message` as a skill, and says where the proposal will show.
pub(crate) fn save_as_skill(s: &mut Host, message: String) {
    let api = s.api.clone();
    s.spawn(async move {
        Some(Incoming::Panel(match api.save_as_skill(&message).await {
            Ok(()) => Loaded::Said(t!("actions_save_skill_started").to_owned()),
            Err(e) => Loaded::Failed(t!("actions_failed", error = format!("{e:#}"))),
        }))
    });
}

/// A new chat holding the chat up to `message`, opened once the server made it.
pub(crate) fn fork(s: &mut Host, message: String) {
    let api = s.api.clone();
    s.spawn(async move {
        Some(match api.fork(&message).await {
            Ok(chat) => Incoming::Opened(chat),
            Err(e) => Incoming::Panel(Loaded::Failed(t!("actions_failed", error = format!("{e:#}")))),
        })
    });
}

/// Scrolls the open chat to its saved message `message`.
fn show_message(s: &mut Host, chat: &str, message: &str, tx: &mut Tx) {
    if s.talk.session != chat {
        return;
    }
    // The timeline names a reply by its turn.
    let shown = s.store.messages(chat).iter().find(|m| m.id == message).map(|m| match m.author {
        Author::Bot { .. } => m.turn.clone().unwrap_or_else(|| m.id.clone()),
        _ => m.id.clone(),
    });
    let Some(shown) = shown else { return };
    let t = &s.talk;
    let at = |mi: usize| t.messages.get(mi).is_some_and(|m| m.id() == shown);
    let rows = session_view::timeline::rows(s, t);
    let key = rows.iter().find_map(|r| {
        use session_view::timeline::RowContent;
        let hit = match &r.content {
            RowContent::User { message, .. } | RowContent::TurnText { message, .. } | RowContent::Error { message, .. } => at(*message),
            RowContent::Turn { start, end, .. } => (*start..*end).any(at),
            _ => false,
        };
        hit.then(|| r.key.clone())
    });
    if let Some(key) = key {
        tx.scroll_into_view_in(format!("scroll-{chat}"), key);
        tx.instant();
    }
}

/// A quoted excerpt as it reads, without the marks that format it.
fn plain(markdown: &str) -> String {
    let words: Vec<String> = unlink(markdown).split_whitespace().map(|w| w.trim_start_matches(['#', '>']).replace(['*', '`'], "")).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

/// The first `max` characters of `words` on one line, with an ellipsis when cut.
fn excerpt(words: &str, max: usize) -> String {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max).collect();
    out.push('…');
    out
}

/// The words of reply `id` of `chat`, joined as they read; `None` for a reply without words.
pub(crate) fn reply_words(s: &Host, chat: &str, id: &str) -> Option<String> {
    let talk = session_view::TimelineHost::transcript(s, chat)?;
    let reply = talk.messages.iter().find_map(|m| match m {
        Message::Assistant(a) if a.id == id => Some(a),
        _ => None,
    })?;
    let words: Vec<std::borrow::Cow<'_, str>> = reply
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Text { text } if !text.with_str(|t| t.starts_with(session_view::HOST_PART)) => Some(text.as_cow()),
            _ => None,
        })
        .collect();
    let words = words.join("\n\n");
    (!words.trim().is_empty()).then_some(words)
}

/// What is read aloud of a reply's markdown: its words without the marks that format them, and without code, which
/// reads as noise.
pub(crate) fn spoken(markdown: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.starts_with('|') && trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
            continue;
        }
        // A rule or a heading's underline (`---`, `===`, `***`) says nothing.
        if trimmed.len() >= 3 && (trimmed.chars().all(|c| matches!(c, '-' | ' ')) || trimmed.chars().all(|c| matches!(c, '=' | ' ')) || trimmed.chars().all(|c| matches!(c, '*' | ' '))) {
            continue;
        }
        let line = trimmed.trim_start_matches(['#', '>', ' ']);
        let line = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)).unwrap_or(line);
        // A task's box: what it says is the task.
        let line = ["[ ] ", "[x] ", "[X] "].iter().find_map(|m| line.strip_prefix(m)).unwrap_or(line);
        out.push_str(&unlink(line).replace(['*', '_', '`', '|'], " "));
        out.push('\n');
    }
    out
}

/// `[words](address)` read as its words.
pub(crate) fn unlink(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|n| open + n) else { break };
        let Some(end) = rest[close..].find(')').map(|n| close + n) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether this computer can read aloud: macOS's `say`, elsewhere Speech Dispatcher's `spd-say`.
pub(crate) fn speech_available() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| if cfg!(target_os = "macos") { std::path::Path::new("/usr/bin/say").exists() } else { on_path("spd-say") })
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(name).is_file()))
}

/// Starts reading `words`, in `voice` when one is given. The words go in on standard input, so a long reply is not
/// bound by the length of a command line.
fn speak(words: &str, voice: Option<&str>, rate: Option<(u32, i32)>) -> std::io::Result<Child> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/say");
        if let Some(v) = voice {
            c.args(["-v", v]);
        }
        if let Some((words_a_minute, _)) = rate {
            c.args(["-r", &words_a_minute.to_string()]);
        }
        c.args(["-f", "-"]);
        c
    } else {
        let mut c = Command::new("spd-say");
        if let Some(v) = voice {
            c.args(["-l", v]);
        }
        if let Some((_, pace)) = rate {
            c.args(["-r", &pace.to_string()]);
        }
        c.args(["-w", "-e"]);
        c
    };
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(words.as_bytes())?;
    }
    Ok(child)
}

/// The voice to read in: the bot's when this computer has it, else the one for the app's language; `None` leaves the
/// computer's own.
fn reading_voice(bot: Option<&str>) -> Option<String> {
    if let Some(bot) = bot.filter(|b| voices().iter().any(|v| v.name == *b)) {
        return Some(bot.to_owned());
    }
    static FOR_LOCALE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FOR_LOCALE.get_or_init(voice_for_locale).clone()
}

/// The language the app is shown in, as `say` and Speech Dispatcher name it (`tr`).
fn app_lang() -> String {
    opencode_i18n::locale().id().split(['-', '_']).next().unwrap_or("").to_lowercase()
}

/// The voice that reads the app's language: on macOS the first installed voice for it, elsewhere the language
/// itself; `None` leaves the computer's own voice.
fn voice_for_locale() -> Option<String> {
    let lang = app_lang();
    if lang.is_empty() {
        return None;
    }
    if !cfg!(target_os = "macos") {
        return Some(lang);
    }
    voices().iter().find(|v| v.lang() == lang).map(|v| v.name.clone())
}

/// A voice this computer reads in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Voice {
    pub name: String,
    /// Such as `tr_TR`.
    pub locale: String,
    /// What it says to show how it sounds, in its language.
    pub sample: String,
}

impl Voice {
    fn lang(&self) -> String {
        self.locale.to_lowercase().split(['_', '-']).next().unwrap_or("").to_owned()
    }
}

/// The voices this computer reads in, those for the app's language first; none but on macOS, where a voice is named
/// (Speech Dispatcher's voices are picked by language).
pub(crate) fn voices() -> &'static [Voice] {
    static LIST: std::sync::OnceLock<Vec<Voice>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        if !cfg!(target_os = "macos") || !speech_available() {
            return vec![];
        }
        let Ok(out) = Command::new("/usr/bin/say").args(["-v", "?"]).output() else { return vec![] };
        let mut list = parse_voices(&String::from_utf8_lossy(&out.stdout));
        let lang = app_lang();
        list.sort_by_key(|v| v.lang() != lang);
        list
    })
}

/// `say -v ?`'s lines (`Yelda    tr_TR    # Merhaba…`), each a voice, once (macOS can list one twice). A voice's name
/// can hold spaces, so the locale is the last word before the `#`.
fn parse_voices(list: &str) -> Vec<Voice> {
    let mut seen = HashSet::new();
    list.lines()
        .filter_map(|line| {
            let (before, sample) = line.split_once('#').unwrap_or((line, ""));
            let (name, locale) = before.trim_end().rsplit_once(char::is_whitespace)?;
            let voice = Voice { name: name.trim().to_owned(), locale: locale.to_owned(), sample: sample.trim().to_owned() };
            Some(voice).filter(|v| !v.name.is_empty())
        })
        .filter(|v| seen.insert(v.name.clone()))
        .collect()
}

/// From `say -v ?`'s lines, the first voice whose locale is in `lang`.
#[cfg(test)]
fn pick_voice(list: &str, lang: &str) -> Option<String> {
    parse_voices(list).into_iter().find(|v| v.lang() == lang).map(|v| v.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_sent_after_the_prompt_a_turn_answers_wait_their_turn() {
        let said = |id: &str, bot: bool| protocol::ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author: if bot { Author::Bot { id: "b".into(), name: "B".into() } } else { Author::Person { id: "p".into(), name: "P".into() } },
            parts: vec![],
            created_at: 0,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        };
        let chat = [said("1", false), said("2", true), said("3", false), said("4", false), said("5", false)];
        assert_eq!((0..5).map(|at| waits_its_turn(&chat, at)).collect::<Vec<_>>(), [false, false, false, true, true]);
        // Two sent in a row days ago and answered since: the running turn's prompt is the only one after the bot.
        let chat = [said("1", false), said("2", false), said("3", true), said("4", false)];
        assert_eq!((0..4).map(|at| waits_its_turn(&chat, at)).collect::<Vec<_>>(), [false, false, false, false]);
        // A thanks the bot answered with an emoji alone: what comes after it is the prompt the running turn answers.
        let thanked = protocol::ChatMessage { reaction: Some("🙏".into()), ..said("2", false) };
        let chat = [said("1", true), thanked, said("3", false)];
        assert_eq!((0..3).map(|at| waits_its_turn(&chat, at)).collect::<Vec<_>>(), [false, false, false]);
    }

    #[test]
    fn a_voice_is_picked_by_its_locale_even_with_spaces_in_its_name() {
        let list = "Albert              en_US    # Hello! My name is Albert.\nGood News          en_US    # Hi\nYelda               tr_TR    # Merhaba! Benim adım Yelda.\n";
        assert_eq!(pick_voice(list, "tr").as_deref(), Some("Yelda"));
        assert_eq!(pick_voice(list, "en").as_deref(), Some("Albert"));
        assert_eq!(pick_voice(list, "de"), None);
        assert_eq!(parse_voices(list)[2].sample, "Merhaba! Benim adım Yelda.", "what it says to be heard");
        assert_eq!(parse_voices(&format!("{list}Yelda               tr_TR    # Merhaba!\n")).len(), 3, "a voice listed twice is one");
        // Newer macOS names a voice with its language in brackets.
        assert_eq!(pick_voice("Yelda (Türkçe (Türkiye)) tr_TR    # Merhaba!\n", "tr").as_deref(), Some("Yelda (Türkçe (Türkiye))"));
    }

    #[test]
    fn read_aloud_skips_code_and_formatting_marks() {
        let md = "# Başlık\n\n**Kalın** ve [bağlantı](https://ornek.com).\n\n```rust\nfn main() {}\n```\n- madde\n";
        let said = spoken(md);
        assert!(said.contains("Başlık"));
        assert!(said.contains("Kalın"));
        assert!(said.contains("bağlantı"));
        assert!(!said.contains("https"));
        assert!(!said.contains("fn main"));
        assert!(!said.contains('*'));
        let said = spoken("Başlık\n======\n+ bir\n- [ ] iki\n- [x] üç\n\n---\nson");
        assert_eq!(said.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>(), ["Başlık", "bir", "iki", "üç", "son"]);
    }

    #[test]
    fn a_quoted_excerpt_reads_without_its_marks() {
        assert_eq!(plain("You wrote: Merhaba **dünya**, [bir bağlantı](https://ornek.com)"), "You wrote: Merhaba dünya, bir bağlantı");
    }
}

/// What a rewind did to the routines the bot made, changed or deleted, in a line; none when it touched none.
pub(crate) fn routines_put_back(routines: &[protocol::RewoundRoutine]) -> Option<String> {
    let back = routines.iter().filter(|r| r.how != "kept").count();
    let kept: Vec<&str> = routines.iter().filter(|r| r.how == "kept").map(|r| r.name.as_str()).collect();
    let mut said = vec![];
    if back > 0 {
        said.push(crate::text::plural!("actions_rewind_routines_back", back));
    }
    if !kept.is_empty() {
        said.push(crate::text::t!("actions_rewind_routines_kept", routines = kept.iter().take(5).copied().collect::<Vec<_>>().join(", ")));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// What a rewind did to the bot's files, in a line; none when it touched none.
pub(crate) fn files_put_back(files: &[protocol::RewoundFile]) -> Option<String> {
    let back = files.iter().filter(|f| f.how != "kept").count();
    let kept: Vec<&str> = files.iter().filter(|f| f.how == "kept").map(|f| f.path.as_str()).collect();
    match (back, kept.is_empty()) {
        (0, true) => None,
        (_, true) => Some(crate::text::plural!("actions_rewind_put_back", back)),
        (_, false) => Some(format!(
            "{} {}",
            crate::text::plural!("actions_rewind_put_back", back),
            crate::text::t!("actions_rewind_kept", files = kept.iter().take(5).copied().collect::<Vec<_>>().join(", "))
        )),
    }
}
