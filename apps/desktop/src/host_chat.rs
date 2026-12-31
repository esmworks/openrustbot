//! The window acting on the open chat: sending, choosing and opening chats, attaching files, answering cards,
//! marking what was seen, and the page in front of the chat.

use super::*;

/// Masks `chat`'s box while the chat waits on a secret (`asked`). The box starts empty then, so a draft written before
/// is not sent as the secret: it waits in `drafts` and comes back once the card closes, in the secret's place.
fn mask<A>(edit: &mut TextEdit, drafts: &mut std::collections::HashMap<String, (String, Vec<A>)>, chat: &str, asked: bool) {
    if edit.is_secure() == asked {
        return;
    }
    let focused = edit.focused;
    let words = if asked {
        if !edit.text.trim().is_empty() {
            crate::drafts::add_to_draft(drafts, chat, &edit.text, "\n\n");
        }
        String::new()
    } else {
        take_words(drafts, chat)
    };
    *edit = TextEdit::new(&words);
    edit.focused = focused;
    edit.set_secure(asked);
}

/// Takes the words of the draft kept for `chat`; its files stay.
pub(crate) fn take_words<A>(drafts: &mut std::collections::HashMap<String, (String, Vec<A>)>, chat: &str) -> String {
    let Some((words, files)) = drafts.get_mut(chat) else { return String::new() };
    let words = std::mem::take(words);
    if files.is_empty() {
        drafts.remove(chat);
    }
    words
}

impl Host {
    pub(crate) fn send(&mut self, typed: String) {
        let Some(chat) = self.chat.clone() else {
            self.note_here(t!("main_send_offline").into());
            self.rebuild();
            return;
        };
        self.send_in(chat, typed);
    }

    /// Sends `typed` in `chat`. The files waiting in the composer go only with a message in the chat on screen; the
    /// chat beside it has none. The message a reply answers goes with one in its own chat, either of the two.
    pub(crate) fn send_in(&mut self, chat: String, typed: String) {
        self.send_words(chat, typed, true);
    }

    /// Sends `typed` in `chat` from outside the window, where neither the files in its composer nor the message being
    /// replied to there are in sight: they stay for the message written in it.
    pub(crate) fn send_from_outside(&mut self, chat: String, typed: String) {
        self.send_words(chat, typed, false);
    }

    fn send_words(&mut self, chat: String, typed: String, window: bool) {
        let main = window && self.chat.as_deref() == Some(chat.as_str());
        // The chat on screen and the one beside it are read together, each about the other: the bot of either is shown
        // the other's latest messages.
        let beside = if main {
            crate::side_chat::shown(self).map(|x| x.chat.clone())
        } else if window && self.side_chat() == Some(chat.as_str()) {
            self.chat.clone()
        } else {
            None
        };
        // Not connected: the message waits over the composer, with its files, to be sent once the app is.
        if self.me.is_none() {
            let files = if main { std::mem::take(&mut self.files) } else { Vec::new() };
            if !typed.is_empty() || !files.is_empty() {
                let reply = window.then(|| actions::take_reply(self, &chat)).flatten();
                self.outbox.push(outbox::Unsent {
                    chat,
                    nonce: client::nonce(),
                    words: typed,
                    files,
                    reply: reply.map(|r| protocol::Quoted { id: r.message, text: r.text }),
                    beside,
                    error: Some(t!("outbox_waits_for_connection").into()),
                    offline: true,
                });
            }
            self.rebuild();
            return;
        }
        // A waiting card takes its answer first; files stay for the next message, and a secret never goes as one.
        if let Some(card) = self.store.waiting_card(&chat) {
            if is_secret(card) && typed.is_empty() {
                return;
            }
            if let Some(values) = card_answer(card, &typed) {
                let (api, id) = (self.api.clone(), card.id.clone());
                self.spawn(async move { api.answer_card(&id, values).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
                return;
            }
        }
        let files = if main { std::mem::take(&mut self.files) } else { Vec::new() };
        let nonce = client::nonce();
        let reply = window.then(|| actions::take_reply(self, &chat)).flatten();
        self.sent_nonce = Some(nonce.clone());
        // A new message answers what went wrong in this chat before.
        self.chat_notes.clear(&chat);
        self.send_out(outbox::Unsent {
            chat,
            nonce,
            words: typed,
            files,
            reply: reply.map(|r| protocol::Quoted { id: r.message, text: r.text }),
            beside,
            error: None,
            offline: false,
        });
        self.rebuild();
    }

    /// Takes `chat`'s timeline to its end and has it follow from there: a message the person just sent stands
    /// below whatever they were reading, so without this it lands out of sight when they had scrolled even a
    /// little way up.
    pub(crate) fn to_latest(&mut self, chat: &str, tx: &mut Tx) {
        self.ends_mut().set_at_end(chat, true);
        tx.scroll_to_bottom_instant(format!("scroll-{chat}"));
    }

    /// The words of a message taken back return to the composer of its chat, to write again.
    /// The chat shown beside the main one, if any.
    pub(crate) fn side_chat(&self) -> Option<&str> {
        self.side.as_ref().map(|x| x.chat.as_str())
    }

    pub(crate) fn rewound(&mut self, chat: &str, words: String) {
        if self.chat.as_deref() == Some(chat) && !words.is_empty() {
            self.edit.replace_text(words);
            self.edit.focused = true;
        } else if let Some(side) = self.side.as_mut().filter(|x| x.chat == chat && !words.is_empty()) {
            side.edit.replace_text(words);
            side.edit.focused = true;
            self.edit.focused = false;
        } else if !words.is_empty() {
            // The person moved to another chat while the message was taken back: the words wait in its draft.
            crate::drafts::add_to_draft(&mut self.drafts, chat, &words, "\n\n");
        }
        self.rebuild();
    }

    /// Shows `chat`; a draft and its files belong to the chat they were written in, so they are kept with it and come
    /// back when it is opened again.
    pub(crate) fn select(&mut self, chat: &str) {
        // Written in the pane beside, it comes along into the chat's own box.
        if self.side_chat() == Some(chat) {
            self.take_side();
        }
        self.recent_chats.retain(|c| c != chat);
        self.recent_chats.insert(0, chat.to_owned());
        self.recent_chats.truncate(palette::RECENT);
        self.follow_chat_side(chat);
        self.chat_chosen = true;
        self.mark_seen();
        // Opening any chat leaves the one between two bots; `open_between` sets it again after this. Nor does a
        // fresh chat on its way take the screen from one the person chose.
        self.between_back = None;
        self.main_coming = None;
        self.screen = panels::Screen::Chat;
        self.close_chats_menu();
        self.model_menu = None;
        self.plan_menu = false;
        self.account_menu = false;
        // A form's list and a file looked at belong to the chat left behind.
        self.form_open = None;
        if self.preview.is_some() {
            self.close_preview();
        }
        self.stop_looking();
        if self.chat.as_deref() != Some(chat) {
            // A secret being typed (a password a card asks for) is not kept; what was written before it was asked is.
            let written = if self.edit.is_secure() {
                self.chat.as_ref().map(|left| take_words(&mut self.drafts, left)).unwrap_or_default()
            } else {
                self.edit.text.clone()
            };
            let files = std::mem::take(&mut self.files);
            let left = self.chat.replace(chat.to_owned());
            let (words, files) = crate::drafts::swap_draft(&mut self.drafts, left, chat, written, files);
            self.edit = TextEdit::new(&words);
            // A chat opened is one to write in.
            self.edit.focused = true;
            self.files = files;
        }
        if self.ask_draft.as_ref().is_some_and(|(bot, _)| self.open_bot_id() == Some(bot.as_str()))
            && let Some((_, words)) = self.ask_draft.take()
        {
            self.edit = TextEdit::new(crate::routine_findings::with_draft(&self.edit.text, &words));
            self.edit.focused = true;
        }
        if !self.track_entry() {
            self.mark_seen();
        }
        self.read_open_bot_models();
        self.ask_panel();
        self.rebuild();
    }

    /// Coming onto a chat, from another one or from a page over it, places the line over its first new message
    /// before the chat counts as read; leaving one counts what was on screen as read. False when nothing changed.
    pub(crate) fn track_entry(&mut self) -> bool {
        let here = if self.screen == panels::Screen::Chat { self.chat.clone() } else { None };
        if here == self.entered {
            return false;
        }
        if let Some(left) = self.entered.take() {
            self.seen_until_now(left);
        }
        if let Some(chat) = here.clone() {
            self.place_new(&chat);
            self.seen_until_now(chat);
        }
        self.entered = here;
        // What the chat left drew is let go of; the diagrams of the one shown are noted again as it is drawn.
        self.media.chat_changed();
        self.view.diagram.rest();
        self.rebuild();
        true
    }

    /// Chats that were deleted: what is kept to draw them again goes with them.
    pub(crate) fn forget_chats(&mut self, chats: &[String]) {
        session_view::forget_sessions(chats);
        for chat in chats {
            self.view.expanded.forget_session(chat);
            self.view.working.forget_session(chat);
            self.drafts.remove(chat);
            self.reads.forget(chat);
        }
        self.outbox.retain(|u| !chats.contains(&u.chat));
    }

    /// Opens a new chat with `bot` and shows it once the server made it. The new chat made before, while it still
    /// holds nothing, is opened again instead, so pressing "New chat" twice leaves no empty chat in the list.
    pub(crate) fn open_chat(&mut self, bot: String) {
        if self.unused_new_chat(&bot) {
            return;
        }
        let api = self.api.clone();
        self.spawn(async move {
            match api.new_chat(&bot, None).await {
                Ok(chat) => Some(Incoming::Opened(chat)),
                Err(e) => Some(Incoming::Failed(t!("main_chat_open_failed", why = format!("{e:#}")))),
            }
        });
    }

    /// Reads files to go with the next message; a folder or a file over the server's limit is named in a note.
    pub(crate) fn attach(&mut self, paths: &[PathBuf]) {
        use session_view::composer::attachments::{mime_for, name_of, push_unique};
        for path in paths {
            let name = name_of(path);
            let read = std::fs::metadata(path).map_err(|e| e.to_string()).and_then(|m| {
                if m.is_dir() {
                    Err(t!("main_attach_dir").to_owned())
                } else if m.len() > MAX_FILE {
                    Err(t!("main_attach_big", mb = MAX_FILE >> 20))
                } else {
                    std::fs::read(path).map_err(|e| e.to_string())
                }
            });
            match read {
                Ok(bytes) => {
                    let mime = mime_for(path, bytes.get(..4096).unwrap_or(&bytes));
                    let file = Attachment { mime: mime.into(), name, bytes: bytes.into(), media: None };
                    if push_unique(&mut self.files, file.clone()) {
                        self.upload_early(&file);
                    }
                }
                Err(e) => self.note_here(t!("main_attach_failed", name = name, why = e)),
            }
        }
        self.rebuild();
    }

    /// The chats the finder shows for what is typed in it, at most a screenful: the chat's id and its line.
    /// Masks the composer, and the box of the chat beside, while its chat waits on a secret ([`mask`]).
    pub(crate) fn sync_secret(&mut self) {
        let asked = |chat: &str| self.store.waiting_card(chat).is_some_and(is_secret);
        if let Some(chat) = &self.chat {
            mask(&mut self.edit, &mut self.drafts, chat, asked(chat));
        }
        if let Some(side) = &mut self.side {
            mask(&mut side.edit, &mut self.drafts, &side.chat, asked(&side.chat));
        }
    }

    /// Stops the turn of a thread's chat, which ends the thread as stopped; its bot is not woken for it.
    pub(crate) fn stop_thread(&self, chat: String) {
        let api = self.api.clone();
        self.spawn(async move { api.stop(&chat).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
    }

    pub(crate) fn command(&self, what: &'static str) {
        let Some(chat) = self.chat.clone() else { return };
        let api = self.api.clone();
        self.spawn(async move {
            let result = match what {
                "stop" => api.stop(&chat).await,
                _ => api.continue_turn(&chat).await,
            };
            result.err().map(|e| Incoming::Failed(format!("{e:#}")))
        });
    }

    /// The panel shows the open bot's skills and library: asks for them whenever another bot's chat comes up.
    pub(crate) fn ask_panel(&mut self) {
        self.read_what_changed();
        let open = self.open_bot_id().map(str::to_owned);
        if open != self.panel_asked {
            self.panel_skills = None;
            // The box belongs to the bot that was open; the first bot shown after start keeps one opened for it.
            if self.panel_asked.is_some() {
                self.skills_open = false;
                self.skill_form = None;
                self.suggestion_form = None;
            }
            if let Some(bot) = &open {
                self.load_skills(bot.clone());
                if self.library_shown() {
                    self.load_library(bot.clone());
                }
            }
            self.panel_asked = open;
        }
    }

    /// Whatever the open chat shows has been read: stamped up to its latest message, whose time is the server's.
    pub(crate) fn mark_seen(&mut self) {
        if self.screen != panels::Screen::Chat {
            return;
        }
        let Some(chat) = self.chat.clone() else { return };
        self.seen_until_now(chat);
    }

    pub(crate) fn seen_until_now(&mut self, chat: String) {
        self.marked_unread.remove(&chat);
        let last = self.store.messages(&chat).last().map_or(0, |m| m.created_at);
        let at = self.now_ms.max(last);
        if self.window_focused {
            self.tell_read(&chat);
        }
        let seen = self.reads.seen.entry(chat).or_insert(0);
        *seen = (*seen).max(at);
    }

    pub(crate) fn answer_card(&self, card: String, values: Vec<protocol::CardValue>) {
        let api = self.api.clone();
        self.spawn(async move { api.answer_card(&card, values).await.err().map(|e| Incoming::AnswerFailed(format!("{e:#}"))) });
    }

    /// Fetches a file sent in the chat and opens it with the app the computer opens such files with, or saves it
    /// to Downloads and shows it in the Finder.
    pub(crate) fn fetch_file(&self, source: file_preview::Source, name: String, save: bool) {
        let api = self.api.clone();
        self.spawn(async move {
            let run = async {
                let at = file_preview::fetch(&api, &source, &name, save).await?;
                if save {
                    crate::system_open::reveal(&at)?;
                    return anyhow::Ok(None);
                }
                let opened = crate::system_open::open_file(&at)?;
                anyhow::Ok((!opened).then(|| Incoming::Failed(t!("main_file_shown_not_run", name = name))))
            };
            run.await.unwrap_or_else(|e| Some(Incoming::Failed(t!("main_file_open_failed", why = format!("{e:#}")))))
        });
    }

    pub(crate) fn skip_card(&self, card: String) {
        let api = self.api.clone();
        self.spawn(async move { api.skip_card(&card).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
    }

    /// Closes whatever box, menu or list is open over the page; false when none was.
    /// Whether a dialog, menu or sheet is open in front of the page.
    pub(crate) fn front_open(&self) -> bool {
        self.asking.is_some()
            || self.space_pick.is_some()
            || self.menu.is_some()
            || self.shortcuts_open
            || self.skills_open
            || self.place_open
            || self.bot_panel.place_open
            || self.bot_panel.share_open.is_some()
            || self.settings.select_open.is_some()
            || self.settings.defaults.bots.open.is_some()
            || self.form_open.is_some()
            || self.routine_page.kind_open
            || self.routine_page.menu.is_some()
            || self.routine_page.editing.is_some()
            || self.routine_page.set.missed_open
            || self.routine_page.set.triggers.any_open()
            || self.routine_page.sheet.is_some()
            || self.routine_page.full
            || self.model_menu.is_some()
            || self.plan_menu
    }

    pub(crate) fn close_front(&mut self) -> bool {
        let open = self.front_open();
        self.asking = None;
        self.space_pick = None;
        self.model_menu = None;
        self.plan_menu = false;
        self.menu = None;
        self.shortcuts_open = false;
        self.skills_open = false;
        self.skill_form = None;
        self.suggestion_form = None;
        self.place_open = false;
        self.bot_panel.place_open = false;
        self.bot_panel.share_open = None;
        self.settings.select_open = None;
        self.settings.defaults.bots.open = None;
        self.form_open = None;
        self.routine_page.menu = None;
        // A menu open over a window closes alone; Escape again closes the window.
        let menu_was_open = std::mem::take(&mut self.routine_page.kind_open) | std::mem::take(&mut self.routine_page.set.missed_open) | self.routine_page.set.triggers.close_menus();
        // A menu open inside a box's window closes first; then the window.
        if let Some(e) = &mut self.routine_page.editing
            && e.open.is_some()
        {
            e.open = None;
        } else if self.routine_page.editing.is_some() && !menu_was_open {
            self.drop_edit();
        } else if self.routine_page.sheet.is_some() && !menu_was_open {
            self.routine_page.sheet = None;
        } else if self.routine_page.full && !menu_was_open {
            // Last, the canvas over the whole window goes back to the page.
            self.routine_page.full = false;
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_waits_while_its_box_takes_a_secret_and_the_secret_is_never_among_the_drafts() {
        let mut drafts = std::collections::HashMap::<String, (String, Vec<u8>)>::new();
        let mut edit = TextEdit::new("half a thought");
        mask(&mut edit, &mut drafts, "a", true);
        assert!(edit.is_secure() && edit.text.is_empty());
        assert_eq!(drafts["a"].0, "half a thought");
        edit.replace_text("1234");
        mask(&mut edit, &mut drafts, "a", true);
        assert_eq!((edit.text.as_str(), drafts["a"].0.as_str()), ("1234", "half a thought"), "nothing changes while it is typed");
        mask(&mut edit, &mut drafts, "a", false);
        assert!(!edit.is_secure() && drafts.is_empty());
        assert_eq!(edit.text, "half a thought");
    }

    #[test]
    fn the_words_of_a_draft_are_taken_without_its_files() {
        let mut drafts = std::collections::HashMap::from([("a".to_owned(), ("look".to_owned(), vec![1])), ("b".to_owned(), ("hi".to_owned(), vec![]))]);
        assert_eq!((take_words(&mut drafts, "a"), take_words(&mut drafts, "b"), take_words(&mut drafts, "c")), ("look".into(), "hi".into(), String::new()));
        assert_eq!(drafts, std::collections::HashMap::from([("a".to_owned(), (String::new(), vec![1]))]));
    }
}
