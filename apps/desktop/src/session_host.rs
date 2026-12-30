//! What `session-view` asks of the window: how the timeline draws the chat's messages and cards, and what the
//! composer and the dock under it do.

use super::*;

pub(crate) fn has_words(parts: &[protocol::Part]) -> bool {
    parts.iter().any(|p| matches!(p, protocol::Part::Text { text } if !text.trim().is_empty()))
}

/// `ended` is when the message was saved, for a finished turn; `None` for the turn running now. A turn shows only
/// its answer, its cards and its files unless `open` (see `focus`).
pub(crate) fn parts(parts: &[protocol::Part], store: &ChatStore, ended: Option<i64>, open: bool) -> Vec<Part> {
    let last = parts.len().saturating_sub(1);
    let keep = focus::kept(parts, ended.is_none());
    parts
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p {
            protocol::Part::Text { text } if open || keep.get(i).copied().unwrap_or(false) => Some(Part::Text { text: text.as_str().into() }),
            protocol::Part::Text { .. } => None,
            // The running turn's last thought says it is still thinking, as a status that goes once the next part
            // arrives, with its words when the whole turn is open.
            protocol::Part::Thought { started_at, ended_at: None, text } if ended.is_none() && i == last => {
                let text = if open { text.as_str() } else { "" };
                Some(Part::Reasoning { text: text.into(), started: *started_at, completed: None.into() })
            }
            protocol::Part::Thought { text, started_at, ended_at } if open && !text.trim().is_empty() => {
                Some(Part::Reasoning { text: text.as_str().into(), started: *started_at, completed: Some(ended_at.unwrap_or(*started_at)).into() })
            }
            protocol::Part::Thought { .. } => None,
            // The commands and tools a bot runs are how it works: folded away, and drawn as the timeline draws a
            // tool call once the person opens the turn. A running turn says it is working on the line under it.
            protocol::Part::Tool { id, name, status, title, error } if open => {
                let name = tool_rows::shown(name)?;
                let status = match status {
                    protocol::ToolStatus::Running => opencode_kit::model::ToolStatus::Running,
                    protocol::ToolStatus::Failed => opencode_kit::model::ToolStatus::Error,
                    _ => opencode_kit::model::ToolStatus::Completed,
                };
                // The row reads what the step was doing from its input's description.
                let input = title.as_deref().map_or_else(|| serde_json::json!({}), |t| serde_json::json!({ "description": t }));
                // A failed step's card says why in the tool's words.
                let metadata = error.as_deref().map_or_else(|| serde_json::json!({}), opencode_kit::model::tool_error_metadata);
                let payload = opencode_kit::model::ToolPayload::new(&name, input, metadata);
                Some(Part::tool(id.as_str(), &name, status, Vec::new(), payload))
            }
            protocol::Part::Tool { .. } => None,
            // Drawn as cards of their own (`cards::part`); their lines are what a copy of the reply takes.
            protocol::Part::File { id, name, size, .. } => Some(Part::Text { text: cards::file_body(id, name, *size).into() }),
            protocol::Part::Card { id } => store.card(id).map(|c| Part::Text { text: cards::card_body(c, card_lines(c)).into() }),
            // What the turn did stays out of the chat: the answer says what matters, and a line of file names under
            // every bubble only made the chat busy.
            protocol::Part::Proof { .. } => None,
            // Shown over the composer while the message is the chat's last (`replies_bar`).
            // The message that came there is a row of its own (`turn_pieces`).
            protocol::Part::Message { .. } | protocol::Part::Replies { .. } | protocol::Part::Unknown => None,
        })
        .collect()
}

pub(crate) fn card_lines(card: &protocol::Card) -> String {
    use protocol::{CardSpec, CardState, StatusProgress};
    let mut out = vec![];
    let answer = card.answer.clone().unwrap_or_default();
    let given = |id: &str| answer.values.iter().find(|v| v.id == id).map(|v| v.values.clone()).unwrap_or_default();
    match &card.spec {
        CardSpec::Question { questions } => {
            for q in questions {
                out.push(format!("❓ {}", q.question));
                if let Some(d) = &q.detail {
                    out.push(d.clone());
                }
                for (i, o) in q.options.iter().enumerate() {
                    let more = o.description.as_deref().map(|d| format!(" — {d}")).unwrap_or_default();
                    out.push(format!("   {}. {}{more}", i + 1, o.label));
                }
                // A blank line ends the options' list, so what follows is not read as part of the last one.
                out.push(String::new());
                let chosen: Vec<String> = given(&q.id)
                    .iter()
                    .map(|v| q.options.iter().find(|o| &o.id == v).map_or(v.clone(), |o| o.label.clone()))
                    .collect();
                if card.state == CardState::Answered && q.secret {
                    out.push("→ ••••".into());
                } else if !chosen.is_empty() {
                    out.push(format!("→ {}", chosen.join(", ")));
                }
            }
        }
        CardSpec::Form { title, fields, .. } => {
            out.push(format!("📝 {title}"));
            for f in fields {
                let star = if f.required { " *" } else { "" };
                let value = given(&f.id).into_iter().next().or_else(|| f.value.clone()).unwrap_or_default();
                out.push(format!("   {}{star}: {value}", f.label));
            }
        }
        CardSpec::Status { title, text, progress } => {
            let mark = match progress {
                StatusProgress::Done => "✓",
                StatusProgress::Failed => "✗",
                _ => "⏳",
            };
            out.push(format!("{mark} {title}"));
            out.extend(text.clone());
        }
        CardSpec::Page { title, .. } => out.push(format!("▦ {title}")),
        CardSpec::Stats { .. } | CardSpec::Chart { .. } | CardSpec::Timeline { .. } | CardSpec::Items { .. } | CardSpec::Connect { .. } => {
            out.extend(card.spec.summary().into_iter().flat_map(|w| w.lines().map(str::to_owned).collect::<Vec<_>>()));
        }
        CardSpec::Unknown => out.push(t!("main_card_unknown").into()),
    }
    // A blank line, so the timeline's markdown does not run what follows into the last option.
    out.push(String::new());
    if let Some(t) = &answer.text {
        out.push(format!("→ “{t}”"));
    }
    match card.state {
        CardState::Pending if is_secret(card) => out.push(t!("main_card_secret").into()),
        CardState::Pending if cards::pressable(card) => out.push(t!("main_card_press").into()),
        CardState::Pending => out.push(t!("main_card_type").into()),
        CardState::Skipped => out.push(t!("main_card_skipped").into()),
        CardState::Expired => out.push(t!("main_card_expired").into()),
        _ => {}
    }
    out.join("\n").trim_end().to_owned()
}

/// A card that asks one secret question: what is written goes to the card only.
pub(crate) fn is_secret(card: &protocol::Card) -> bool {
    matches!(&card.spec, protocol::CardSpec::Question { questions } if matches!(questions.as_slice(), [q] if q.secret))
}

/// What is written while a card waits, as the card's own answer when it is one: the secret, or an option of a
/// single question by its letter, number or label. Otherwise the words go as a message, which the server gives the card.
pub(crate) fn card_answer(card: &protocol::Card, typed: &str) -> Option<Vec<protocol::CardValue>> {
    let protocol::CardSpec::Question { questions } = &card.spec else { return None };
    let [q] = questions.as_slice() else { return None };
    let typed = typed.trim();
    if q.secret {
        return Some(vec![protocol::CardValue { id: q.id.clone(), values: vec![typed.into()] }]);
    }
    let lower = typed.to_lowercase();
    let chosen = q.options.iter().enumerate().find(|(i, o)| (i + 1).to_string() == typed || cards::letter(*i).eq_ignore_ascii_case(typed) || o.label.to_lowercase() == lower)?;
    Some(vec![protocol::CardValue { id: q.id.clone(), values: vec![chosen.1.id.clone()] }])
}

/// A person's message as their bubble shows it: its files as lines drawn as cards above it (`cards::file_line`).
pub(crate) fn bubble_text(parts: &[protocol::Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            protocol::Part::Text { text } => Some(text.clone()),
            protocol::Part::File { id, name, size, .. } => Some(cards::file_line(id, name, *size)),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn plain(parts: &[protocol::Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            protocol::Part::Text { text } => Some(text.clone()),
            protocol::Part::File { name, size, .. } => Some(format!("📎 {name} ({})", cards::file_size(*size))),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How many of a reply's tables, and of each table's columns, its menu offers to sort by.
pub(crate) const SORTED_TABLES: usize = 3;
pub(crate) const SORTED_COLUMNS: usize = 8;

impl TimelineHost for Host {
    fn knobs(&self) -> &Knobs {
        &self.knobs
    }
    /// An image's menu, or on a message with a table, copying its tables out as Markdown or as CSV and sorting them; on
    /// one with links, previewing them.
    fn context_menu(&mut self, at: session_view::images::menu::MenuAt, press: rune::PointerPress, tx: &mut Tx) {
        if at.image.is_some() {
            return session_view::images::menu::open_default(self, at, press, tx);
        }
        let (Some(chat), Some(id)) = (at.session.as_deref(), at.message.as_deref()) else { return };
        // A bot's reply is named by its turn.
        let id = turn_pieces::turn(id);
        let words: Vec<&str> = self
            .store
            .messages(chat)
            .iter()
            .filter(|m| m.id == id || m.turn.as_deref() == Some(id))
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| if let protocol::Part::Text { text } = p { Some(text.as_str()) } else { None })
            .collect();
        let found = table_copy::tables(&words.join("\n\n"));
        let mut links = link_preview::links(&words.join("\n"));
        links.truncate(link_preview::OFFERED);
        if found.is_empty() && links.is_empty() {
            return;
        }
        let markdown = found.iter().map(|t| t.markdown.as_str()).collect::<Vec<_>>().join("\n\n");
        let csv = found.iter().map(|t| table_copy::csv(&t.rows)).collect::<Vec<_>>().join("\n\n");
        let mut menu = rune::PopupMenu::new();
        if !found.is_empty() {
            menu = menu
                .item(rune::PopupItem::new("table-md", plural!("main_copy_table_markdown", found.len())))
                .item(rune::PopupItem::new("table-csv", plural!("main_copy_table_csv", found.len())));
        }
        for (i, link) in links.iter().enumerate() {
            menu = menu.item(rune::PopupItem::new(format!("link-preview-{i}"), t!("link_preview_menu", host = link_preview::host(link))));
        }
        // Each table's columns to sort it by, where it is: its message, its text part and its place in that part.
        let mut sorts: Vec<(String, usize, usize, usize)> = Vec::new();
        let many = found.len() > 1;
        for m in self.store.messages(chat).iter().filter(|m| m.id == id || m.turn.as_deref() == Some(id)) {
            for (part, p) in m.parts.iter().enumerate() {
                let protocol::Part::Text { text } = p else { continue };
                for (at, table) in table_copy::tables(text).iter().enumerate() {
                    let n = sorts.iter().map(|s| (&s.0, s.1, s.2)).collect::<std::collections::BTreeSet<_>>().len() + 1;
                    if n > SORTED_TABLES {
                        continue;
                    }
                    for (column, name) in table.rows.first().into_iter().flatten().enumerate().take(SORTED_COLUMNS) {
                        let name = name.replace("**", "").replace('`', "");
                        let words = if many { t!("main_sort_table_n_by", n = n, column = name) } else { t!("main_sort_table_by", column = name) };
                        menu = menu.item(rune::PopupItem::new(format!("table-sort-{}", sorts.len()), words));
                        sorts.push((m.id.clone(), part, at, column));
                    }
                }
            }
        }
        let chat = chat.to_owned();
        tx.popup_menu(menu, press, move |s: &mut Host, picked, tx| match picked {
            Some("table-md") => tx.copy(markdown.clone()),
            Some("table-csv") => tx.copy(csv.clone()),
            Some(other) if other.starts_with("link-preview-") => {
                if let Some(link) = other.strip_prefix("link-preview-").and_then(|i| i.parse::<usize>().ok()).and_then(|i| links.get(i)) {
                    s.preview_link(link.clone());
                }
            }
            Some(other) => {
                let Some((message, part, at, column)) = other.strip_prefix("table-sort-").and_then(|i| i.parse::<usize>().ok()).and_then(|i| sorts.get(i)) else { return };
                let text = s.store.messages(&chat).iter().find(|m| &m.id == message).and_then(|m| match m.parts.get(*part) {
                    Some(protocol::Part::Text { text }) => Some(text.clone()),
                    _ => None,
                });
                if let Some(sorted) = text.and_then(|t| table_copy::sorted(&t, *at, *column)) {
                    s.store.reword(&chat, message, *part, sorted);
                    s.rebuild();
                }
            }
            _ => {}
        });
    }
    /// A chat's address, from its menu's copied link, opens that chat; a web or mail address opens in the person's
    /// browser or mail program, and says so when it could not. Other links open nothing.
    fn open_link(&mut self, url: &str, _tx: &mut Tx) {
        if let Some(path) = url.strip_prefix(session_view::style::CODE_LINK) {
            self.open_named(path);
        } else if let Some(path) = chat_media::linked_file(url) {
            // A Markdown link to a file the bot made opens it, as a path in its code does.
            self.open_named(&path);
        } else if let Some(chat) = chat_menu::chat_of_link(url) {
            let chat = chat.to_owned();
            self.open_chat_link(&chat);
        } else if system_open::may_open_link(url) {
            self.open_in_browser(url);
        }
    }
    fn rewrite_markdown(src: &str) -> Option<String> {
        chat_media::rewrite_markdown(src)
    }
    /// A path in a reply's code opens the file it names.
    fn code_links(&self, _session: &str, body: &str, live: bool) -> Option<std::rc::Rc<std::collections::HashMap<String, Option<String>>>> {
        chat_media::code_links(body, live)
    }
    fn reply_actions(&self, p: &Pal, session: &str, message: &str) -> Vec<El> { actions::reply_buttons(self, p, session, message) }
    fn reply_actions_beside(&self, p: &Pal, session: &str, message: &str) -> Vec<El> { reply_more::beside(self, p, session, message) }
    fn reply_actions_version(&self) -> u64 { self.actions.version }
    fn reply_raw(&self, message: &str) -> bool {
        self.actions.raw(message)
    }
    // The prompt's buttons stand under it, so its corner holds none.
    fn user_menu(&self, _p: &Pal, _session: &str, _id: &str, _body: &str, _pending: bool) -> Option<El> {
        None
    }
    fn user_actions(&self, p: &Pal, session: &str, id: &str, body: &str) -> Vec<El> {
        actions::own_buttons(self, p, session, id, body)
    }
    fn user_status(&self, p: &Pal, id: &str) -> Option<El> {
        actions::bot_reaction(self, p, id)
    }
    fn user_status_version(&self, id: &str) -> u64 {
        actions::bot_reaction_version(self, id)
    }
    fn reply_badges(&self, p: &Pal, session: &str, message: &str) -> Vec<El> {
        actions::reply_badges(self, p, session, message)
    }
    fn user_quote(&self, p: &Pal, session: &str, id: &str) -> Option<El> {
        actions::user_quote(self, p, session, id)
    }
    fn user_actions_version(&self) -> u64 {
        self.actions.version
    }
    fn clock(&self) -> f64 {
        self.clock
    }
    fn now_ms(&self) -> i64 {
        self.now_ms
    }
    fn active_session_id(&self) -> Option<&str> {
        self.chat.as_deref()
    }
    fn transcript(&self, session: &str) -> Option<&Transcript> {
        if self.talk.session == session {
            return Some(&self.talk);
        }
        self.side.as_ref().map(|x| &x.talk).filter(|t| t.session == session)
    }
    fn with_transcript<R>(&self, session: &str, f: impl FnOnce(&Transcript) -> R) -> Option<R> {
        self.transcript(session).map(f)
    }
    fn transcript_version(&self, _session: &str) -> Option<u64> {
        Some(self.version)
    }
    fn find_row_version(&self, row_key: &str) -> u64 {
        self.find.row_version(row_key)
    }
    fn find_text_highlights(&self, p: &Pal, row_key: &str) -> Vec<rune::TextHighlight> {
        self.find.text_highlights(p, row_key)
    }
    fn find_markdown_highlights(&self, p: &Pal, row_key: &str) -> Vec<(&[std::ops::Range<usize>], rune_kit::Highlight)> {
        self.find.markdown_highlights(p, row_key)
    }
    fn find_row_hits(&self, row_key: &str) -> Option<(&[Vec<std::ops::Range<usize>>], Option<usize>)> {
        self.find.row_hits(row_key)
    }
    fn reduced_motion(&self) -> bool {
        motion::reduced()
    }
    fn timeline_busy(&self, t: &Transcript) -> bool {
        let quiet = matches!(t.messages.iter().rev().find(|m| !matches!(m, Message::Notice(_))), Some(Message::User { id, .. }) if self.actions.answered.contains(id));
        if quiet { self.is_session_live(&t.session) } else { t.busy() }
    }
    fn smooth_timeline(&self) -> bool {
        !self.reduced_motion()
    }
    fn is_session_live(&self, session: &str) -> bool {
        (self.chat.as_deref() == Some(session) && self.live()) || (self.side.as_ref().is_some_and(|x| x.chat == session) && self.store.live(session).is_some())
    }
    /// The step the running turn is at, in place of a bare "working".
    fn working_label_for(&self, session: &str) -> Option<&'static str> {
        self.doings.words(session)
    }
    /// The bot at work leads the line under its turn, working; as the line fades out once the turn has ended, the bot
    /// that ran it stays on it, glad when it answered. Not where its name is over the turn already.
    fn working_lead(&self, _p: &Pal, session: &str) -> Option<El> {
        let live = self.store.live(session);
        let id = match live {
            Some(live) => live.bot.as_str(),
            None => self.store.messages(session).iter().rev().find_map(|m| match &m.author {
                Author::Bot { id, .. } => Some(id.as_str()),
                _ => None,
            })?,
        };
        // Where the turn already has its bot's face and name over it (a group, two bots, another bot's words), a
        // second face on the line under it reads as another bot.
        if self.store.chats().iter().find(|c| c.id == session).is_some_and(|c| c.group.is_some() || c.from_bot.is_some() || c.bot != id) {
            return None;
        }
        let bot = self.store.bots().iter().find(|b| b.id == id)?;
        Some(shell::working_face(self, bot, session))
    }
    /// For how long the step has gone on, beside its words.
    fn turn_tail_extra(&self, p: &Pal, session: &str, _lane: bool) -> Option<El> {
        let elapsed = self.doings.elapsed(session)?;
        Some(rune::text(format!("· {elapsed}")).font(session_view::style::UI).color(p.muted))
    }
    /// On the chat's last turn when it ended without finishing: carry it on (the server's Continue), and copy
    /// what went wrong. The server's owner reads that as a report instead, on any failed turn, and can send it from
    /// there. A waiting card's choices are on the card.
    fn error_actions(&self, p: &Pal, turn: &Assistant) -> Vec<El> {
        use session_view::dock::{Variant, button};
        let resume = self.carry_on(&turn.id).map(|label| {
            button(p, "resume", label, Variant::Neutral, None, true).on_press(|s: &mut Host, tx: &mut Tx| {
                s.command("continue");
                tx.instant();
            })
        });
        let details = match self.reportable(&turn.id) {
            Some((message, why)) => Some(
                button(p, "error-details", t!("problems_details"), Variant::GhostMuted, None, true)
                    .on_press(move |s: &mut Host| s.ask_report(message.clone(), why.clone())),
            ),
            None => resume.is_some().then(|| {
                let why = turn.error().unwrap_or_default().to_owned();
                button(p, "copy-error", t!("main_copy_error"), Variant::GhostMuted, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(why.clone()))
            }),
        };
        resume.into_iter().chain(details).collect()
    }
    /// How many bot replies came since the person scrolled up from the end, beside the jump button's arrow.
    fn jump_label(&self, session: &str) -> Option<String> {
        let (chat, since) = self.away.as_ref().filter(|(c, _)| c == session)?;
        let n = self.store.messages(chat).iter().filter(|m| matches!(m.author, Author::Bot { .. }) && m.created_at > *since).count();
        (n > 0).then(|| plural!("main_new_messages", n))
    }
    fn host_part(&self, p: &Pal, body: &str) -> Option<El> {
        shell::divider(p, body).or_else(|| actions::earlier_reply(self, p, body)).or_else(|| chat_marks::part(self, p, body)).or_else(|| cards::part(self, p, body)).or_else(|| chat_media::part(self, p, body)).or_else(|| local_server::part(p, body))
    }
    /// A card's state, the bot's colour and the store move with the version.
    fn host_part_version(&self) -> u64 {
        self.version
    }
    /// The chat column's width, so the messages and the box under them line up with the header.
    fn content_width(&self) -> f32 {
        // The whole-window choice is as wide as the chat column was laid out, so text, tables and code are
        // measured at the width they show at; the first frame takes the wide width until then.
        self.prefs.column().unwrap_or_else(|| rune::memo::layout_with("chat", |r| r[2]).filter(|w| *w > 0.0).unwrap_or(1180.0))
    }
    fn bubble_fill(&self, _p: &Pal) -> Option<rune::Color> { chat_look::bubble_fill(self) }
    fn prompt_of_another(&self, chat: &str, id: &str) -> bool { chat_look::prompt_of_another(self, chat, id) }
    fn reply_fill(&self, p: &Pal) -> rune::Color { chat_look::reply_fill(p) }
    fn reply_cap(&self) -> Option<f32> { self.prefs.reply_cap() }
    fn wrap_code_blocks(&self) -> bool { chat_look::WRAP_CODE }
    fn code_wrap_overrides(&self) -> Option<&chat_look::CodeWraps> { Some(&self.code_wrap) }
    fn set_code_wrap_override(&mut self, key: String, wrapped: Option<bool>) { chat_look::set_wrap(&mut self.code_wrap, key, wrapped) }

    fn timeline_detail(&self) -> session_view::detail::Detail {
        use session_view::detail::{Activity, Category, PRESETS, Placement};
        let mut d = PRESETS.iter().find(|p| p.0 == "compact").map(|p| p.2).unwrap_or_default();
        d.set(Category::Notices, Activity { placement: Placement::Separate, expanded: true });
        d
    }
    session_view::delegate_view_state!(view);
}

impl ComposerHost for Host {
    fn composer_edit(&self) -> &TextEdit {
        &self.edit
    }
    fn composer_edit_mut(&mut self) -> &mut TextEdit {
        &mut self.edit
    }
    fn composer_send(&mut self, tx: &mut Tx) {
        // Send while dictating ends the dictation; its words land in the draft, and Send sends them next.
        if self.voice.dictating() {
            self.voice_finish();
            tx.instant();
            return;
        }
        let typed = self.edit.text.trim().to_owned();
        if typed.is_empty() && self.files.is_empty() {
            return;
        }
        if self.still_uploading() || self.cells_on_their_way() {
            self.note_here(t!("main_attach_wait").into());
            self.rebuild();
            return;
        }
        self.send(typed);
        self.typing_told.sent();
        self.edit = TextEdit::new("");
        self.edit.focused = true;
        self.sync_secret();
        tx.instant();
        if let Some(chat) = self.chat.clone() {
            self.to_latest(&chat, tx);
        }
    }
    fn composer_attachments(&self) -> &[Attachment] {
        &self.files
    }
    fn composer_remove_attachment(&mut self, identity: &str) {
        self.files.retain(|f| session_view::images::identity(f) != identity);
    }
    fn composer_paste_attachment(&mut self, attachment: Attachment) -> bool {
        let added = session_view::composer::attachments::push_unique(&mut self.files, attachment.clone());
        if added {
            self.upload_early(&attachment);
        }
        added
    }
    fn composer_attachment_progress(&self, file: &Attachment) -> Option<u32> {
        self.upload_percent(file)
    }
    fn composer_paste_files(&mut self, files: &[PathBuf]) -> bool {
        self.attach(files);
        true
    }
    fn composer_pick_attachment(&mut self, tx: &mut Tx) {
        tx.open_files(rune::FileDialogOptions::new(), |s: &mut Host, picked: rune::FileDialogFilesResult, tx: &mut Tx| {
            match picked {
                Ok(Some(paths)) => s.attach(&paths),
                Ok(None) => {}
                Err(e) => {
                    s.note_here(t!("main_file_pick_failed", why = e));
                    s.rebuild();
                }
            }
            tx.instant();
        });
    }
    fn composer_has_extra_payload(&self) -> bool {
        !self.files.is_empty()
    }
    fn composer_dictating(&self) -> bool {
        self.voice.dictating()
    }
    fn composer_toolbar_items(&self, p: &Pal, _scope: &str, _queues: bool) -> Vec<El> {
        let mut items = vec![session_view::composer::attach_button::<Self>(p)];
        items.extend(voice::buttons(self, p));
        items.push(rune::spacer().key("room").h(28.0).min_w(0.0));
        items
    }
    fn composer_placeholder(&self) -> String {
        if let Some(next) = self.next_placeholder() {
            next
        } else if self.edit.is_secure() {
            t!("main_message_secret").into()
        } else {
            match self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id)) {
                Some(bot) => t!("main_message_placeholder", bot = bot.name),
                None if group::open(self).is_some() => t!("main_message_group").into(),
                None => t!("main_message_plain").into(),
            }
        }
    }
    fn composer_on_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.slash_key(ev, tx) || self.next_key(ev, tx) || self.recall_key(ev, tx) || self.send_key(ev, tx) || on_key(self, ev, tx)
    }
    fn composer_on_change(&mut self, _tx: &mut Tx) {
        self.slash_pick = 0;
        self.slash_closed = false;
        self.typing_here();
    }
    fn composer_stop(&mut self, tx: &mut Tx) {
        self.command("stop");
        tx.instant();
    }
    fn composer_face(&self, p: &Pal) -> Option<Vec<El>> {
        session_view::dock::face(self, p)
    }
    fn composer_face_transition(&self) -> rune::Transition {
        session_view::dock::face_transition(&self.knobs)
    }
    fn composer_face_bare(&self) -> bool {
        session_view::dock::bare(self)
    }
}

impl DockHost for Host {
    fn dock(&self) -> &Dock {
        &self.dock
    }
    fn dock_mut(&mut self) -> &mut Dock {
        &mut self.dock
    }
    fn dock_pending(&self, _id: &str) -> Vec<opencode_kit::model::Pending> {
        // Cards come in a later phase.
        Vec::new()
    }
    fn dock_parent(&self, _id: &str) -> Option<String> {
        None
    }
    fn dock_reply_permission(&mut self, _id: &str, _decision: &str) {}
    fn dock_submit_form(&mut self, _id: &str) {}
    fn dock_dismiss_form(&mut self, _id: &str) {}
    fn dock_waiting(&self, _id: &str) -> bool {
        false
    }
}
