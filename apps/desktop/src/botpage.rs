//! A bot's page: its face, name and place, instructions, engine and model, who it is shared with and its advanced
//! settings, then for a bot that exists its routines and notes. The same page with nothing written makes a bot.
//! A change waits for Save (or Create), so a half-written instruction never reaches the bot.

pub(crate) mod picture;

use crate::panels::{self, BotPanel, Loaded, Screen};
use crate::ui::{self, Ask, YesFor};
use crate::text::t;
use crate::{Host, Incoming, shell};
use protocol::{Bot, ShareLevel};
use rune::tok::type_;
use rune::{Color, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};
use rune_kit::{SegmentedControl, Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

const PAGE_W: f32 = 672.0;
/// The server keeps an avatar, a group name and a description of at most these many characters; a drawn face's
/// name (`object:watering-can`) may run longer than an emoji.
const AVATAR_MAX: usize = 16;
const FACE_MAX: usize = 32;
const GROUP_MAX: usize = 60;
const DESCRIPTION_MAX: usize = 500;

/// What the avatar becomes: the emoji written, else the bot's picture, else the face picked, else nothing. A picture
/// picked or drawn here is nothing until the server keeps it, which names it then.
pub(crate) fn avatar_value(f: &BotPanel) -> String {
    let emoji = f.emoji.text.trim();
    if !emoji.is_empty() {
        return emoji.to_owned();
    }
    if let Some(picture) = &f.picture.shown {
        return picture.avatar.clone();
    }
    f.face.as_ref().map(|id| format!("object:{id}")).unwrap_or_default()
}

pub(crate) fn filled(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}

/// Why the page cannot be sent as it is, in the words shown to the person.
pub(crate) fn check(f: &BotPanel) -> Result<(), String> {
    if filled(&f.name.text).is_none() {
        return Err(t!("botpage_name_required").into());
    }
    let avatar = avatar_value(f);
    let max = if avatar.starts_with("object:") || avatar.starts_with(picture::PREFIX) { FACE_MAX } else { AVATAR_MAX };
    if avatar.chars().count() > max {
        return Err(t!("botpage_avatar_too_long", max = max));
    }
    if f.description.text.trim().chars().count() > DESCRIPTION_MAX {
        return Err(t!("botpage_description_too_long", max = DESCRIPTION_MAX));
    }
    if f.new_group.text.trim().chars().count() > GROUP_MAX {
        return Err(t!("botpage_group_too_long", max = GROUP_MAX));
    }
    Ok(())
}

/// A new bot as the page has it; a folder still to be made is put in once it is.
pub(crate) fn create_for(f: &BotPanel) -> protocol::CreateBot {
    protocol::CreateBot {
        name: f.name.text.trim().to_owned(),
        group: f.group.clone(),
        avatar: filled(&avatar_value(f)),
        color: f.color.clone(),
        description: filled(&f.description.text),
        instructions: filled(&f.instructions.text),
        model: filled(&f.model.text),
        engine: f.engine.clone(),
        set_up: false,
    }
}

/// The picture picked or drawn on the page, which the save gives the bot after the rest.
fn picture_waits(f: &BotPanel) -> Option<String> {
    if !f.emoji.text.trim().is_empty() {
        return None;
    }
    picture::waiting(f).map(str::to_owned)
}

/// What the page changed of `bot`. Only that is sent, so a field another device changed meanwhile is not written
/// back. The place and the settings of what the bot may reach are the owner's alone: the server refuses them from
/// anyone else.
fn update_for(f: &BotPanel, bot: &Bot, mine: bool) -> protocol::UpdateBot {
    let changed = |now: &str, before: Option<&str>| Some(now.trim().to_owned()).filter(|v| v != before.unwrap_or(""));
    protocol::UpdateBot {
        name: changed(&f.name.text, Some(&bot.name)),
        // A picture waiting to be given names itself when it is: it goes on its own after this change.
        avatar: changed(&avatar_value(f), bot.avatar.as_deref()).filter(|_| picture_waits(f).is_none()),
        color: changed(f.color.as_deref().unwrap_or(""), bot.color.as_deref()),
        description: changed(&f.description.text, bot.description.as_deref()),
        model: changed(&f.model.text, bot.model.as_deref()),
        // Instructions a document gives change only by taking its text.
        instructions: changed(&f.instructions.text, bot.instructions.as_deref())
            .filter(|_| bot.instructions_doc.is_none() && f.instructions_url.text.trim().is_empty()),
        instructions_url: changed(&f.instructions_url.text, bot.instructions_doc.as_ref().map(|d| d.url.as_str())),
        group: changed(f.group.as_deref().unwrap_or(""), bot.group.as_deref()).filter(|_| mine),
        reviewer: changed(f.reviewer.as_deref().unwrap_or(""), bot.reviewer.as_deref()).filter(|_| mine),
        browser: (f.browser != (bot.browser == Some(true)) && mine).then_some(f.browser),
        computer_image: changed(&f.computer_image.text, bot.computer_image.as_deref()).filter(|_| mine),
        project_dir: changed(&f.project_dir.text, bot.project_dir.as_deref()).filter(|_| mine),
        voice: changed(f.voice.as_deref().unwrap_or(""), bot.voice.as_deref()),
        effort: changed(f.effort.as_deref().unwrap_or(""), bot.effort.as_deref()),
        account: crate::accounts::changes(f, bot).0.filter(|_| mine),
        backup_accounts: crate::accounts::changes(f, bot).1.filter(|_| mine),
        browser_profile: crate::browser_profiles::change(f, bot).filter(|_| mine),
        ..Default::default()
    }
}

impl Host {
    /// Opens the page empty, to make a bot.
    pub(crate) fn open_new_bot(&mut self) {
        self.mark_seen();
        self.bot_panel =
            BotPanel { face: Some("mascot-mint".into()), color: crate::mascots::color("mascot-mint").map(str::to_owned), ..Default::default() };
        self.screen = Screen::NewBot;
        self.read_agents();
        self.read_form_models();
        self.account_menu = false;
        self.chats_menu = false;
        self.model_menu = None;
        self.said = None;
    }

    /// Something written on the page has not been saved yet.
    fn page_dirty(&self) -> bool {
        let f = &self.bot_panel;
        if !f.new_group.text.trim().is_empty() || picture_waits(f).is_some() {
            return true;
        }
        if self.screen == Screen::NewBot {
            return [&f.name, &f.description, &f.instructions, &f.model, &f.emoji]
                .iter()
                .any(|t| !t.text.trim().is_empty());
        }
        let Some(bot) = self.store.bots().iter().find(|b| b.id == f.bot) else { return false };
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let mine = bot.owner.as_deref().is_none_or(|o| Some(o) == me);
        update_for(f, bot, mine) != protocol::UpdateBot::default()
    }

    /// Back to the chat that was open; unsaved changes are asked about first.
    pub(crate) fn leave_page(&mut self) {
        if self.page_dirty() {
            self.asking = Some(Ask::Yes {
                title: t!("botpage_unsaved_title").into(),
                words: t!("botpage_unsaved_words").into(),
                yes: t!("botpage_discard"),
                then: YesFor::LeaveBot,
            });
            return;
        }
        self.left_page();
    }

    /// Back to the chat that was open; one of a bot that is gone or archived gives way to another bot's.
    pub(crate) fn left_page(&mut self) {
        self.said = None;
        let shown = self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id));
        if shown.is_some_and(|b| b.archived != Some(true)) {
            self.screen = Screen::Chat;
            return;
        }
        let next = self.store.bots().iter().find(|b| b.archived != Some(true)).map(|b| b.id.clone());
        match next {
            Some(bot) => self.open_bot_chat(&bot),
            None => {
                self.screen = Screen::Chat;
                self.chat = None;
            }
        }
    }

    /// Makes the bot written on the page, or sends what was changed of the one it shows.
    fn save_page(&mut self) {
        let f = &self.bot_panel;
        if f.busy {
            return;
        }
        if let Err(why) = check(f) {
            self.said = Some(why);
            return;
        }
        let (new_group, api) = (filled(&f.new_group.text), self.api.clone());

        let new_picture = picture_waits(f);
        if self.screen == Screen::NewBot {
            let (mut new, settings) = (create_for(f), crate::bot_form::after_making(f));
            self.bot_panel.busy = true;
            self.said = None;
            self.spawn(async move {
                let mut folder = None;
                if let Some(name) = new_group {
                    match api.new_group(&name).await {
                        Ok(g) => folder = Some(g.id),
                        Err(e) => {
                            return Some(Incoming::Panel(Loaded::Refused(t!("botpage_folder_failed", error = format!("{e:#}")).into(), None)));
                        }
                    }
                    new.group = folder.clone();
                }
                let mut made = match api.create_bot(&new).await {
                    Ok(made) => made,
                    Err(e) => {
                        return Some(Incoming::Panel(Loaded::Refused(t!("botpage_create_failed", error = format!("{e:#}")), folder)));
                    }
                };
                // A bot is made with full access and without the rest of its advanced settings; they are given right
                // after, asking first on its own. A failure is said, the loudest when it was asking first.
                let mut warning = None;
                for change in settings {
                    match api.update_bot(&made.bot.id, &change).await {
                        Ok(bot) => made.bot = bot,
                        Err(e) => {
                            let error = format!("{e:#}");
                            warning.get_or_insert(if change.approval.is_some() {
                                t!("bot_form_made_without_asking", error = error)
                            } else {
                                t!("bot_form_made_without_settings", error = error)
                            });
                        }
                    }
                }
                if let Some(url) = new_picture {
                    match api.set_bot_picture(&made.bot.id, url).await {
                        Ok(bot) => made.bot = bot,
                        Err(e) => _ = warning.get_or_insert(t!("botpage_picture_not_kept", error = picture::why(&e))),
                    }
                }
                Some(Incoming::Made(made, warning))
            });
            return;
        }

        let Some(bot) = self.store.bots().iter().find(|b| b.id == f.bot) else { return };
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let mine = bot.owner.as_deref().is_none_or(|o| Some(o) == me);
        let mut change = update_for(f, bot, mine);
        // Into or out of a team space goes only through its question, asked when the place was chosen.
        if change.group.as_deref().is_some_and(|to| self.crosses_space(bot, to)) {
            change.group = None;
        }
        let new_group = new_group.filter(|_| mine);
        if change == protocol::UpdateBot::default() && new_group.is_none() && new_picture.is_none() {
            self.said = Some(t!("botpage_nothing_changed").into());
            return;
        }
        let id = bot.id.clone();
        self.bot_panel.busy = true;
        self.spawn(async move {
            let mut folder = None;
            if let Some(name) = new_group {
                match api.new_group(&name).await {
                    Ok(g) => folder = Some(g.id),
                    Err(e) => return Some(Incoming::Panel(Loaded::Refused(t!("botpage_folder_failed", error = format!("{e:#}")), None))),
                }
                change.group = folder.clone();
            }
            let mut saved = None;
            if change != protocol::UpdateBot::default() {
                match api.update_bot(&id, &change).await {
                    Ok(bot) => saved = Some(bot),
                    Err(e) => return Some(Incoming::Panel(Loaded::Refused(t!("botpage_not_saved", error = format!("{e:#}")), folder))),
                }
            }
            if let Some(url) = new_picture {
                match api.set_bot_picture(&id, url).await {
                    Ok(bot) => saved = Some(bot),
                    Err(e) => return Some(Incoming::Panel(Loaded::Refused(t!("botpage_not_saved", error = picture::why(&e)), folder))),
                }
            }
            Some(Incoming::Panel(match saved {
                Some(bot) => Loaded::Saved(bot),
                None => Loaded::Refused(t!("botpage_nothing_changed").into(), folder),
            }))
        });
    }

    /// A save or a making the server refused: the button works again, and a folder it already made is the one
    /// picked, so trying again does not make a second.
    pub(crate) fn refused(&mut self, why: String, folder: Option<String>) {
        self.bot_panel.busy = false;
        if let Some(f) = &mut self.new_bot_box {
            f.busy = false;
        }
        if let Some(id) = folder {
            self.bot_panel.group = Some(id);
            self.bot_panel.new_group = TextEdit::new("");
        }
        self.said = Some(why);
    }

    /// Takes a saved bot back into the page, so its next save starts from what the server keeps.
    pub(crate) fn saved(&mut self, bot: Bot) {
        self.bot_panel.busy = false;
        if self.bot_panel.bot == bot.id {
            self.bot_panel.group = bot.group.clone();
            self.bot_panel.new_group = TextEdit::new("");
            self.bot_panel.browser = bot.browser == Some(true);
            self.bot_panel.computer_image = TextEdit::new(bot.computer_image.as_deref().unwrap_or(""));
            self.bot_panel.project_dir = TextEdit::new(bot.project_dir.as_deref().unwrap_or(""));
            self.bot_panel.voice = bot.voice.clone();
            self.bot_panel.reviewer = bot.reviewer.clone();
            self.bot_panel.instructions_url = TextEdit::new(bot.instructions_doc.as_ref().map_or("", |d| d.url.as_str()));
            // What a document gave is shown as it now is.
            if bot.instructions_doc.is_some() {
                self.bot_panel.instructions = TextEdit::new(bot.instructions.as_deref().unwrap_or(""));
            }
            self.bot_panel.effort = bot.effort.clone();
            self.bot_panel.accounts = crate::accounts::BotAccounts::of(&bot);
            self.bot_panel.browser_profile = bot.browser_profile.clone();
            self.bot_picture_saved(&bot);
        }
        self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot });
        self.said = Some(t!("botpage_saved").into());
    }

    fn archive_bot(&self) {
        let (api, id) = (self.api.clone(), self.bot_panel.bot.clone());
        let change = protocol::UpdateBot { archived: Some(true), ..Default::default() };
        self.job(async move { Ok(Loaded::Archived(api.update_bot(&id, &change).await?)) });
    }

    /// An archived bot leaves the list, and its page gives way to another bot's chat.
    pub(crate) fn archived(&mut self, bot: Bot) {
        let (id, name) = (bot.id.clone(), bot.name.clone());
        self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot });
        if self.screen == Screen::Bot(id) {
            self.left_page();
        }
        self.note_here(t!("botpage_archived_note", name = name));
    }

    /// Brings an archived bot back into the list.
    pub(crate) fn restore_bot(&self, id: String) {
        let api = self.api.clone();
        let change = protocol::UpdateBot { archived: Some(false), ..Default::default() };
        self.job(async move {
            let bot = api.update_bot(&id, &change).await?;
            Ok(Loaded::Said(t!("botpage_restored", name = bot.name)))
        });
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The page

pub fn view(s: &Host, p: &Pal) -> El {
    let f = &s.bot_panel;
    let creating = s.screen == Screen::NewBot;
    let bot = s.store.bots().iter().find(|b| b.id == f.bot);
    if !creating && bot.is_none() {
        return page(s, p, header(p, t!("botpage_bot").into(), None, None), vec![panels::faint(p, t!("botpage_bot_gone"))]);
    }
    if let Some(notes) = crate::settings::note_rows::bot_page(s, p).filter(|_| !creating) {
        return notes;
    }
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let mine = bot.is_none_or(|b| b.owner.as_deref().is_none_or(|o| Some(o) == me));
    let editable = mine
        || bot.is_some_and(|b| {
            b.shares
                .iter()
                .any(|sh| sh.level == ShareLevel::Edit && (sh.person.is_none() || sh.person.as_deref() == me))
        });

    let heading = match bot {
        Some(b) if !creating => t!("botpage_settings_title", name = b.name),
        _ => filled(&f.name.text).unwrap_or_else(|| t!("botpage_new_bot").into()),
    };
    let is_archived = bot.is_some_and(|b| b.archived == Some(true));
    let archive_label = if is_archived { t!("botpage_restore") } else { t!("botpage_archive") };
    let archive = (!creating && mine).then(|| {
        row()
            .key("bot-archive")
            .role("button")
            .label(archive_label)
            .h(36.0)
            .px(12.0)
            .gap(6.0)
            .radius(18.0)
            .center_y()
            .hover(shell::soft(p))
            .child(icon(&shell::ARCHIVE, 16.0).color(p.muted))
            .child(text(archive_label).font(TextStyle::new(14.0, 500.0)).color(p.muted))
            .on_press(move |s: &mut Host| {
                if is_archived {
                    s.restore_bot(s.bot_panel.bot.clone());
                } else {
                    s.archive_bot();
                }
            })
    });
    let save = editable.then(|| {
        button(p, "bot-save", if creating { t!("botpage_create") } else { t!("botpage_save") }, Variant::Submit, None, !f.busy)
            .on_press(|s: &mut Host| s.save_page())
    });

    let mut sections = Vec::new();
    if !editable {
        sections.push(note(
            p,
            "note-readonly",
            t!("botpage_readonly"),
        ));
    }
    sections.push(face_card(p, f));
    let place = mine.then(|| place(s, p, f));
    sections.push(
        row()
            .key("name-place")
            .w_full()
            .gap(16.0)
            .items_start()
            .child(labelled(p, "name", t!("botpage_name"), None).w(0.0).grow(1.0).min_w(0.0).child(input(
                p,
                "bot-name",
                t!("botpage_name"),
                t!("botpage_name_placeholder"),
                &f.name,
                false,
                |s| &mut s.bot_panel.name,
            )))
            .children(place),
    );
    // A description runs to a few sentences: it wraps, where one line would run out of its box.
    sections.push(labelled(p, "description", t!("botpage_description"), None).child(
        input(p, "bot-description", t!("botpage_description"), t!("botpage_description_placeholder"), &f.description, true, |s| {
            &mut s.bot_panel.description
        })
        .min_h(0.0),
    ));
    match bot.filter(|b| !creating && b.instructions_doc.is_some()) {
        Some(b) => sections.push(crate::instructions_doc::from_doc(p, b.instructions.as_deref().unwrap_or(""))),
        None => sections.push(labelled(p, "instructions", t!("botpage_instructions"), None).child(input(
            p,
            "bot-instructions",
            t!("botpage_instructions"),
            t!("botpage_instructions_placeholder"),
            &f.instructions,
            true,
            |s| &mut s.bot_panel.instructions,
        ))),
    }
    sections.push(crate::bot_form::engine_and_model(s, p, f, creating));
    sections.extend(crate::bot_form::effort(s, p, f));
    if mine && !creating {
        sections.extend(crate::accounts::bot_picker(s, p, f));
    }
    sections.extend(crate::bot_form::voice(p, f));
    if mine && !creating {
        sections.push(shares(s, p));
    }
    if mine {
        let profile = crate::browser_profiles::bot_picker(p, f).filter(|_| !creating);
        let here = s.open == crate::servers::Open::Here;
        sections.push(crate::bot_form::advanced(p, f, bot.filter(|_| !creating), s.now_ms, profile, here));
    }
    if !creating && let Some(l) = &f.limits {
        sections.push(limits(p, f, l));
    }
    if !creating {
        sections.extend(crate::chatapps::list(p, f));
    }
    // The routines are in the side panel beside the chat; the page keeps what is not there.
    if !creating {
        if let Some(n) = &f.notes {
            sections.push(crate::settings::note_rows::bot_section(p, &f.bot, n));
        }
        if let Some(list) = &f.follow_ups {
            sections.push(follow_ups(p, list));
        }
        if let Some(list) = &f.tables {
            sections.push(crate::tables::section(p, f, list));
        }
        sections.extend(crate::bot_mail::section(p, f));
        sections.extend(crate::second_yes::section(p, f));
        sections.extend(crate::conversation_reviews::section(p, f));
    }
    page(s, p, header(p, heading, archive, save), sections)
}

fn header(p: &Pal, heading: String, archive: Option<El>, save: Option<El>) -> El {
    row()
        .key("bot-page-header")
        .w_full()
        .h(shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .child(round(p, "bot-back", &shell::CHEVRON_LEFT, t!("botpage_back")).on_press(|s: &mut Host| s.leave_page()))
        .child(text(heading).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .children(archive)
        .children(save)
}

pub(crate) fn page(s: &Host, p: &Pal, header: El, sections: Vec<El>) -> El {
    page_of(s, p, header, sections, Some(PAGE_W))
}

/// A page whose body takes the whole width, from the left: for a grid that fills what room there is.
pub(crate) fn wide_page(s: &Host, p: &Pal, header: El, sections: Vec<El>) -> El {
    page_of(s, p, header, sections, None)
}

fn page_of(s: &Host, p: &Pal, header: El, sections: Vec<El>, width: Option<f32>) -> El {
    let mut body = col().key("bot-page-body").w_full().px(24.0).py(24.0).gap(20.0);
    if let Some(width) = width {
        body = body.max_w(width);
    }
    if let Some(said) = &s.said {
        body = body.child(note(p, "said", said));
    }
    // The scroll box is a column: a plain box lays its child out as a row, which stretches the page to the viewport's
    // height, so the page spills over it and the box finds nothing to scroll.
    col().key("stage").grow(1.0).min_w(0.0).h_full().fill(p.bg_base).child(header).child(
        col().key("bot-page-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("bot-page-center").w_full().items_center().child(body.children(sections))),
    )
}

pub(crate) fn round(p: &Pal, key: &str, what: &'static Icon, label: &str) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .w(36.0)
        .h(36.0)
        .radius(18.0)
        .center()
        .hover(shell::soft(p))
        .child(icon(what, 20.0).color(p.text))
}

pub(crate) fn note(p: &Pal, key: &str, words: &str) -> El {
    el().key(key.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .radius(16.0)
        .fill(shell::soft(p))
        .child(text(words.to_owned()).color(p.text).wrap_anywhere().w_full())
}

pub(crate) fn section_title(p: &Pal, key: &str, words: &str) -> El {
    el().key(key.to_owned()).pt(8.0).child(text(words.to_owned()).font(TextStyle::new(16.0, 600.0)).color(p.text))
}

/// The bot's daily and monthly spending limits, with what it spent today and this month, in all its chats. A
/// section of its own, titled like the routines and the notes under it.
fn limits(p: &Pal, f: &BotPanel, l: &protocol::Limits) -> El {
    let today = match l.today.limit_usd {
        Some(limit) => t!("botpage_spent_today_limit", spent = crate::usage::dollars(l.today.cost_usd), limit = crate::usage::dollars(limit)),
        None => t!("botpage_spent_today", spent = crate::usage::dollars(l.today.cost_usd)),
    };
    let month = match l.month.limit_usd {
        Some(limit) => t!("botpage_spent_month_limit", spent = crate::usage::dollars(l.month.cost_usd), limit = crate::usage::dollars(limit)),
        None => t!("botpage_spent_month", spent = crate::usage::dollars(l.month.cost_usd)),
    };
    col()
    .key("limits")
    .w_full()
    .gap(6.0)
    .child(section_title(p, "t-limits", t!("botpage_limits")))
    .child(
        text(t!("botpage_limits_hint"))
            .font(type_::LABEL)
            .color(p.muted)
            .wrap(),
    )
    .child(text(format!("{today} · {month}")).font(type_::LABEL).color(p.muted))
    .child(
        row()
            .key("limit-fields")
            .w_full()
            .gap(8.0)
            .child(el().key("limit-day").grow(1.0).child(panels::field(p, "limit-day", t!("botpage_limit_day"), &f.limit_day, false, |s| &mut s.bot_panel.limit_day)))
            .child(el().key("limit-month").grow(1.0).child(panels::field(p, "limit-month", t!("botpage_limit_month"), &f.limit_month, false, |s| &mut s.bot_panel.limit_month)))
            .child(el().key("limit-turn").grow(1.0).child(panels::field(p, "limit-turn", t!("botpage_limit_turn"), &f.limit_turn, false, |s| &mut s.bot_panel.limit_turn)))
            .child(
                el().key("limit-save").self_end().child(
                    session_view::dock::button(p, "limit-save", t!("botpage_save"), session_view::dock::Variant::Neutral, None, true)
                        .on_press(|s: &mut Host| s.save_bot_limits()),
                ),
            ),
    )
    .child(text(t!("botpage_limit_turn_hint")).font(type_::LABEL).color(p.muted).wrap())
}

/// A field's label, and under it whatever the field is.
pub(crate) fn labelled(p: &Pal, key: &str, label: &str, hint: Option<&str>) -> El {
    let mut c = col()
        .key(key.to_owned())
        .w_full()
        .gap(6.0)
        .child(text(label.to_owned()).font(TextStyle::new(13.0, 500.0)).color(p.text));
    if let Some(hint) = hint {
        c = c.child(text(hint.to_owned()).font(type_::LABEL).color(p.muted).wrap());
    }
    c
}

pub(crate) fn input(
    p: &Pal,
    key: &str,
    label: &str,
    placeholder: &str,
    value: &TextEdit,
    lines: bool,
    get: fn(&mut Host) -> &mut TextEdit,
) -> El {
    let mut field = text_input(value, type_::BODY)
        .key(format!("{key}-input"))
        .label(label.to_owned())
        .color(p.text)
        .placeholder(placeholder, p.faint)
        .on_edit(get);
    if !lines {
        field = field.single_line();
    }
    let mut boxed = el()
        .key(format!("{key}-box"))
        .w_full()
        .px(12.0)
        .py(9.0)
        .radius(12.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(field.grow(1.0));
    if lines {
        boxed = boxed.min_h(120.0);
    }
    boxed
}

/// The face as it will look, beside four ways to give it one: a figure, a drawn shape and a colour, a picture,
/// or a description to draw one from. The preview moves as the bot will at rest, so a shape shows how it lives.
fn face_card(p: &Pal, f: &BotPanel) -> El {
    let preview =
        Bot { id: f.bot.clone(), avatar: filled(&avatar_value(f)), color: f.color.clone(), ..Default::default() };
    let color = shell::bot_color(&preview);
    let tabs = SegmentedControl::new(
        &[t!("botpage_tab_avatar"), t!("botpage_tab_shape"), t!("botpage_tab_emoji"), t!("botpage_tab_upload"), t!("botpage_tab_describe")],
        Some(f.avatar_tab),
    )
    .label(t!("botpage_tab_avatar"))
    .as_tabs()
    .fit()
    .on_pick(|s: &mut Host, i, _: &mut Tx| s.bot_panel.avatar_tab = i)
    .build(&ui::kit(p));
    let body = match f.avatar_tab {
        0 => faces(p, f, color, page_fields),
        1 => shapes(p, f, color, page_fields),
        2 => crate::emoji_pick::picker(p, f),
        3 => picture::upload_tab(p, f),
        _ => picture::describe_tab(p, f),
    };
    let face = picture::preview(f, 96.0).unwrap_or_else(|| shell::lively(&preview, 96.0, Some(shell::Doing::Idle), "face-preview"));
    row()
        .key("face-card")
        .w_full()
        .padding(16.0)
        .gap(16.0)
        .radius(24.0)
        .fill(shell::soft(p))
        .child(
            el().key("face-preview")
                .w(144.0)
                .min_h(128.0)
                .center()
                .child(face),
        )
        .child(col().key("face-pick").grow(1.0).min_w(0.0).gap(12.0).child(tabs).child(body))
}

/// The page's own fields, for the pickers it shares with the new bot box.
fn page_fields(s: &mut Host) -> &mut BotPanel {
    &mut s.bot_panel
}

/// A figure or a drawn shape and its colour, for a box that makes a bot from a name and a face: the page's first two
/// ways to give a face, picked as they are there. `get` names the fields they write to.
pub(crate) fn face_picker(p: &Pal, f: &BotPanel, get: fn(&mut Host) -> &mut BotPanel) -> El {
    let preview =
        Bot { id: f.bot.clone(), avatar: filled(&avatar_value(f)), color: f.color.clone(), ..Default::default() };
    let color = shell::bot_color(&preview);
    let tabs = SegmentedControl::new(&[t!("botpage_tab_avatar"), t!("botpage_tab_shape")], Some(f.avatar_tab.min(1)))
        .label(t!("botpage_tab_avatar"))
        .as_tabs()
        .fit()
        .on_pick(move |s: &mut Host, i, _: &mut Tx| get(s).avatar_tab = i)
        .build(&ui::kit(p));
    let body = if f.avatar_tab == 0 { faces(p, f, color, get) } else { shapes(p, f, color, get) };
    col().key("face-pick").w_full().gap(12.0).items_center().child(tabs).child(body)
}

/// The figures a bot can be, seven to a row. Picking one gives the bot that figure's colour.
fn faces(p: &Pal, f: &BotPanel, color: Color, get: fn(&mut Host) -> &mut BotPanel) -> El {
    let ids: Vec<&'static str> = crate::mascots::ids().collect();
    col().key("faces-tab").w_full().gap(12.0).child(face_grid(p, f, color, "faces", &ids, get))
}

/// The drawn shapes, whose eyes move wherever the bot is shown, then the colours they take; a figure keeps its own
/// colour, so these are offered only here.
fn shapes(p: &Pal, f: &BotPanel, color: Color, get: fn(&mut Host) -> &mut BotPanel) -> El {
    let ids: Vec<&'static str> = shell::face_ids().collect();
    let mut colors = row().key("colors").w_full().flex_wrap().gaps(8.0, 8.0);
    for c in shell::COLORS {
        let on = f.color.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(c));
        colors = colors.child(
            el().key(format!("color-{c}"))
                .role("button")
                .label(c.to_owned())
                .w(32.0)
                .h(32.0)
                .radius(16.0)
                .center()
                .border(2.0, if on { p.text } else { Color::TRANSPARENT })
                .child(el().key("dot").w(28.0).h(28.0).radius(14.0).fill(rune::color::hex(c).unwrap_or(Color::WHITE)))
                .on_press(move |s: &mut Host| get(s).color = Some(c.to_owned())),
        );
    }
    col().key("shapes-tab").w_full().gap(12.0).child(face_grid(p, f, color, "shapes", &ids, get)).child(colors)
}

/// Faces to pick from, seven to a row: a figure shows its picture, a drawn shape its outline in `color`.
fn face_grid(p: &Pal, f: &BotPanel, color: Color, key: &str, ids: &[&'static str], get: fn(&mut Host) -> &mut BotPanel) -> El {
    const PER_ROW: usize = 7;
    const TILE: f32 = 54.0;
    let rows = ids.chunks(PER_ROW);
    let mut grid = col().key(key.to_owned()).w_full().gap(6.0);
    for (r, chunk) in rows.enumerate() {
        let mut line = row().key(format!("{key}-{r}")).gap(6.0);
        for &id in chunk {
            let on = f.emoji.text.trim().is_empty() && f.face.as_deref() == Some(id);
            line = line.child(
                el().key(format!("face-{id}"))
                    .role("button")
                    .label(t!("botpage_shape", id = id))
                    .w(TILE)
                    .h(TILE)
                    .radius(12.0)
                    .center()
                    .fill(if on { shell::soft(p) } else { Color::TRANSPARENT })
                    .border(if on { 2.0 } else { 0.0 }, p.border)
                    .hover(shell::soft(p))
                    .child(match crate::mascots::picture(id) {
                        Some(px) => el().w(TILE - 8.0).h(TILE - 8.0).pixels(&px),
                        None => icon(shell::face_icon(id), TILE - 12.0).color(color),
                    })
                    .on_press(move |s: &mut Host| {
                        let f = get(s);
                        f.face = Some(id.to_owned());
                        f.picture.shown = None;
                        // Saved with the bot, for an app that draws its colour without knowing the figure. A drawn
                        // shape keeps the colour the bot has, which the row under the shapes changes.
                        if let Some(own) = crate::mascots::color(id) {
                            f.color = Some(own.to_owned());
                        }
                        f.emoji = TextEdit::new("");
                    }),
            );
        }
        grid = grid.child(line);
    }
    grid
}

/// Where the bot sits in the list: a group or none, or a new one named in a box from the menu's last entry and made
/// when the page is saved.
fn place(s: &Host, p: &Pal, f: &BotPanel) -> El {
    // The folders, and the team spaces the person may put this bot in; a bot still to be made starts outside them.
    let bot = s.store.bots().iter().find(|b| b.id == f.bot);
    let groups: Vec<&protocol::Group> =
        s.store.groups().iter().filter(|g| bot.map_or(g.kind.is_none(), |b| s.may_move_to(b, &g.id))).collect();
    let waiting = filled(&f.new_group.text);
    let mut options = vec![t!("botpage_place_private").to_owned()];
    options.extend(groups.iter().map(|g| g.name.clone()));
    options.extend(waiting.clone());
    options.push(t!("ui_new_folder_ellipsis").to_owned());
    let current = waiting.clone().unwrap_or_else(|| {
        f.group.as_deref().and_then(|g| groups.iter().find(|x| x.id == g)).map_or(t!("botpage_place_private"), |g| g.name.as_str()).to_owned()
    });
    let select = Select::new("bot-place", &options)
        .label(t!("botpage_place"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(304.0)
        .menu_width(304.0)
        .open(f.place_open)
        .on_toggle(|s: &mut Host| s.bot_panel.place_open = !s.bot_panel.place_open)
        .on_close(|s: &mut Host| s.bot_panel.place_open = false)
        .on_choose(|s: &mut Host, chosen: &str, tx: &mut Tx| {
            s.bot_panel.place_open = false;
            if chosen == t!("ui_new_folder_ellipsis") {
                let now = s.bot_panel.new_group.text.clone();
                s.ask_name(t!("ui_new_folder"), &now, ui::NameFor::PageFolder, tx);
                return;
            }
            // The folder named for this page is still to be made, so choosing it keeps it.
            if filled(&s.bot_panel.new_group.text).as_deref() == Some(chosen) {
                return;
            }
            s.bot_panel.new_group = TextEdit::new("");
            let bot = s.store.bots().iter().find(|b| b.id == s.bot_panel.bot);
            s.bot_panel.group = s
                .store
                .groups()
                .iter()
                .filter(|g| bot.map_or(g.kind.is_none(), |b| s.may_move_to(b, &g.id)))
                .find(|g| g.name == chosen)
                .map(|g| g.id.clone());
            // Into or out of a team space opens the bot to people or closes it to them: asked now, and done at once.
            let to = s.bot_panel.group.clone();
            if let Some(b) = s.store.bots().iter().find(|b| b.id == s.bot_panel.bot)
                && s.crosses_space(b, to.as_deref().unwrap_or(""))
            {
                let id = b.id.clone();
                s.ask_move(id, to);
            }
        });
    let mut trigger = el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    labelled(p, "place", t!("botpage_place"), None).w(0.0).grow(1.0).min_w(0.0).child(trigger)
}

/// Who else may use the bot: everyone first, then each person, who either follows everyone or has a level of
/// their own.
fn shares(s: &Host, p: &Pal) -> El {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let owner_id = s.store.bots().iter().find(|b| b.id == s.bot_panel.bot).and_then(|b| b.owner.as_deref()).or(me);
    let owner = s
        .people
        .iter()
        .find(|x| Some(x.id.as_str()) == owner_id)
        .map(|x| x.name.clone())
        .or_else(|| s.me.as_ref().map(|m| m.name.clone()))
        .unwrap_or_default();
    let others: Vec<&protocol::PersonInfo> = s.people.iter().filter(|x| Some(x.id.as_str()) != me).collect();
    let mut list = col().key("shares").w_full().radius(16.0).border(1.0, p.border);
    list = list.child(share_row(s, p, None, t!("botpage_everyone"), None));
    for x in &others {
        list = list.child(el().key(format!("share-rule-{}", x.id)).w_full().h(1.0).fill(p.border));
        list = list.child(share_row(s, p, Some(x.id.clone()), &x.name, Some(person_face(p, &x.name))));
    }
    let mut out = col()
        .key("sharing")
        .w_full()
        .gap(8.0)
        .child(text(t!("botpage_sharing")).font(TextStyle::new(16.0, 600.0)).color(p.text))
        .child(
            text(t!("botpage_sharing_hint", owner = owner))
            .font(type_::LABEL)
            .color(p.muted)
            .wrap(),
        )
        .child(list);
    if others.is_empty() {
        out =
            out.child(panels::faint(p, t!("botpage_no_people")));
    }
    out
}

/// One row of the share list: who, and a list of what they may do.
fn share_row(s: &Host, p: &Pal, person: Option<String>, name: &str, face: Option<El>) -> El {
    let key = person.clone().unwrap_or_else(|| "all".into());
    let levels: [(&str, Option<ShareLevel>); 3] = if person.is_none() {
        [(t!("botpage_level_none"), None), (t!("botpage_level_talk"), Some(ShareLevel::Talk)), (t!("botpage_level_edit"), Some(ShareLevel::Edit))]
    } else {
        [(t!("botpage_level_same"), None), (t!("botpage_level_talk"), Some(ShareLevel::Talk)), (t!("botpage_level_edit"), Some(ShareLevel::Edit))]
    };
    let level = s.share_level(person.as_deref());
    let current = levels.iter().find(|(_, l)| *l == level).map_or(levels[0].0, |(w, _)| *w);
    let options: Vec<String> = levels.iter().map(|(w, _)| (*w).to_owned()).collect();
    let open = s.bot_panel.share_open.as_deref() == Some(key.as_str());
    let (toggle_key, who) = (key.clone(), person.clone());
    let select = Select::new(format!("share-{key}"), &options)
        .label(t!("botpage_share_label", name = name))
        .current(Some(current))
        .width(176.0)
        .menu_width(176.0)
        .open(open)
        .on_toggle(move |s: &mut Host| {
            let now = s.bot_panel.share_open.as_deref() == Some(toggle_key.as_str());
            s.bot_panel.share_open = (!now).then(|| toggle_key.clone());
        })
        .on_close(|s: &mut Host| s.bot_panel.share_open = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.share_open = None;
            let want = levels.iter().find(|(w, _)| *w == chosen).and_then(|(_, l)| *l);
            s.set_share(who.clone(), want);
        });
    let mut trigger = el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    row()
        .key(format!("share-row-{key}"))
        .w_full()
        .min_h(52.0)
        .px(16.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .children(face)
        .child(text(name.to_owned()).color(p.text).truncate().grow(1.0).min_w(0.0))
        .child(trigger)
}

/// A person's initials in a small circle.
fn person_face(p: &Pal, name: &str) -> El {
    let initials: String =
        name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
    el().key("person-face")
        .w(28.0)
        .h(28.0)
        .radius(14.0)
        .fill(p.layer3)
        .center()
        .child(text(initials).font(TextStyle::new(11.0, 600.0)).color(p.text))
}

/// Which approval list a rule belongs to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Rules {
    Allow,
    Ask,
    /// What it is never let do.
    Block,
    /// The folders it reads but changes nothing in.
    Locked,
}

/// What the bot's rules become when `rule` is added to or removed from one list; none when nothing changes.
pub(crate) fn rules_after(bot: &Bot, which: Rules, rule: &str, add: bool) -> Option<Vec<String>> {
    let rule = rule.trim();
    let mut list = match which {
        Rules::Allow => bot.allow_rules.clone(),
        Rules::Ask => bot.ask_rules.clone(),
        Rules::Block => bot.block_rules.clone(),
        Rules::Locked => bot.locked_dirs.clone(),
    };
    let before = list.len();
    if add {
        if rule.is_empty() || list.iter().any(|r| r == rule) {
            return None;
        }
        list.push(rule.to_owned());
    } else {
        list.retain(|r| r != rule);
    }
    (add || list.len() != before).then_some(list)
}

impl Host {
    /// Adds `rule` to a list or takes it off, at once; the server says which rules it cannot take.
    pub(crate) fn change_rules(&mut self, which: Rules, rule: String, add: bool) {
        let Some(bot) = self.store.bots().iter().find(|b| b.id == self.bot_panel.bot) else { return };
        let Some(list) = rules_after(bot, which, &rule, add) else { return };
        let (api, id) = (self.api.clone(), bot.id.clone());
        let change = match which {
            Rules::Allow => protocol::UpdateBot { allow_rules: Some(list), ..Default::default() },
            Rules::Ask => protocol::UpdateBot { ask_rules: Some(list), ..Default::default() },
            Rules::Block => protocol::UpdateBot { block_rules: Some(list), ..Default::default() },
            Rules::Locked => protocol::UpdateBot { locked_dirs: Some(list), ..Default::default() },
        };
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&id, &change).await?)) });
    }
}

impl Host {
    /// Read quietly: the answer is the same for every bot, and a server that does not know it has nothing to say.
    pub(crate) fn load_computer_status(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.computer_status().await {
                Ok(status) => Loaded::ComputerStatus(bot, status),
                Err(_) => Loaded::Done,
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{BotPanel, avatar_value, check, create_for, picture, picture_waits, update_for};
    use protocol::{Bot, UpdateBot};
    use rune::TextEdit;

    fn bot() -> Bot {
        Bot {
            id: "b1".into(),
            name: "Kâtip".into(),
            group: Some("g1".into()),
            avatar: Some("object:star".into()),
            instructions: Some("Kısa yaz.".into()),
            ..Default::default()
        }
    }

    fn page_of(bot: &Bot) -> BotPanel {
        BotPanel {
            bot: bot.id.clone(),
            name: TextEdit::new(&bot.name),
            face: Some("star".into()),
            group: bot.group.clone(),
            instructions: TextEdit::new(bot.instructions.as_deref().unwrap_or("")),
            color: bot.color.clone(),
            description: TextEdit::new(bot.description.as_deref().unwrap_or("")),
            voice: bot.voice.clone(),
            reviewer: bot.reviewer.clone(),
            ..Default::default()
        }
    }

    #[test]
    fn a_colour_picked_and_a_description_cleared_are_sent() {
        let b = Bot { color: Some("#2B8152".into()), description: Some("Yazar".into()), ..bot() };
        let mut f = page_of(&b);
        (f.color, f.description) = (Some("#e91e7a".into()), TextEdit::new(" "));
        let want = UpdateBot { color: Some("#e91e7a".into()), description: Some(String::new()), ..Default::default() };
        assert_eq!(update_for(&f, &b, true), want);
    }

    #[test]
    fn a_rule_is_added_once_and_removed_by_its_text() {
        use super::{Rules, rules_after};
        let bot = Bot { allow_rules: vec!["Edit".into()], ask_rules: vec!["Bash".into()], ..bot() };
        assert_eq!(rules_after(&bot, Rules::Allow, " Bash(git status) ", true), Some(vec!["Edit".into(), "Bash(git status)".into()]));
        assert_eq!(rules_after(&bot, Rules::Allow, "Edit", true), None, "it is there already");
        assert_eq!(rules_after(&bot, Rules::Allow, "  ", true), None);
        assert_eq!(rules_after(&bot, Rules::Allow, "Edit", false), Some(vec![]));
        assert_eq!(rules_after(&bot, Rules::Allow, "Write", false), None, "nothing to remove");
        assert_eq!(rules_after(&bot, Rules::Ask, "Edit", true), Some(vec!["Bash".into(), "Edit".into()]), "the lists are apart");
        assert_eq!(rules_after(&bot, Rules::Block, "Edit", true), Some(vec!["Edit".into()]), "the block list too");
    }

    #[test]
    fn an_effort_picked_is_sent_and_one_put_back_to_the_models_is_sent_empty() {
        let b = Bot { effort: Some("high".into()), ..bot() };
        let mut f = BotPanel { effort: b.effort.clone(), ..page_of(&b) };
        assert_eq!(update_for(&f, &b, true).effort, None, "unchanged");
        f.effort = Some("max".into());
        assert_eq!(update_for(&f, &b, true).effort.as_deref(), Some("max"));
        f.effort = None;
        assert_eq!(update_for(&f, &b, true).effort.as_deref(), Some(""), "left to the model");
    }


    #[test]
    fn the_reviewer_picked_is_sent_by_the_owner_and_none_clears_it() {
        let b = bot();
        let f = BotPanel { reviewer: Some("claude".into()), ..page_of(&b) };
        assert_eq!(update_for(&f, &b, true).reviewer.as_deref(), Some("claude"));
        assert_eq!(update_for(&f, &b, false).reviewer, None, "the owner's alone");
        let reviewed = Bot { reviewer: Some("claude".into()), ..bot() };
        let f = BotPanel { reviewer: None, ..page_of(&reviewed) };
        assert_eq!(update_for(&f, &reviewed, true).reviewer.as_deref(), Some(""));
        assert_eq!(update_for(&page_of(&reviewed), &reviewed, true).reviewer, None, "unchanged, not sent");
    }

    #[test]
    fn instructions_a_document_gives_are_not_sent_but_its_address_is() {
        let linked = Bot {
            instructions: Some("Kısa yaz.".into()),
            instructions_doc: Some(protocol::InstructionsDoc { url: "https://a.example/BOT.md".into(), ..Default::default() }),
            ..bot()
        };
        let mut f = BotPanel { instructions_url: TextEdit::new("https://a.example/BOT.md"), ..page_of(&linked) };
        f.instructions = TextEdit::new("Uzun yaz.");
        assert_eq!(update_for(&f, &linked, true), UpdateBot::default(), "only taking the document's text changes them");
        f.instructions_url = TextEdit::new("");
        let change = update_for(&f, &linked, true);
        assert_eq!((change.instructions_url.as_deref(), change.instructions), (Some(""), None));
        let b = bot();
        let f = BotPanel { instructions_url: TextEdit::new(" https://a.example/BOT.md "), ..page_of(&b) };
        assert_eq!(update_for(&f, &b, true).instructions_url.as_deref(), Some("https://a.example/BOT.md"));
    }

    #[test]
    fn a_voice_picked_is_sent_and_the_computers_own_again_clears_it() {
        let b = bot();
        let mut f = BotPanel { voice: Some("Yelda".into()), ..page_of(&b) };
        assert_eq!(update_for(&f, &b, false).voice.as_deref(), Some("Yelda"), "anyone who may edit the bot");
        let given = Bot { voice: Some("Yelda".into()), ..bot() };
        f.voice = None;
        assert_eq!(update_for(&f, &given, true).voice.as_deref(), Some(""));
        assert_eq!(update_for(&BotPanel { voice: Some("Yelda".into()), ..page_of(&given) }, &given, true).voice, None);
    }

    #[test]
    fn a_page_left_as_it_was_sends_nothing() {
        let b = bot();
        assert_eq!(update_for(&page_of(&b), &b, true), UpdateBot::default());
    }

    #[test]
    fn taking_a_bot_out_of_its_group_sends_an_empty_group_and_a_browser_flip_sends_only_that() {
        let b = bot();
        let mut f = page_of(&b);
        f.group = None;
        assert_eq!(update_for(&f, &b, true), UpdateBot { group: Some(String::new()), ..Default::default() });
        let mut f = page_of(&b);
        f.browser = true;
        assert_eq!(update_for(&f, &b, true), UpdateBot { browser: Some(true), ..Default::default() });
    }

    fn drawn() -> picture::PagePicture {
        picture::PagePicture { avatar: String::new(), new: Some(("data:image/png;base64,AAAA".into(), rune::Pixels::from_rgba(1, 1, vec![0, 0, 0, 255]))) }
    }

    #[test]
    fn a_picture_picked_waits_for_save_and_goes_on_its_own_after_the_rest() {
        let b = bot();
        let mut f = page_of(&b);
        f.picture.shown = Some(drawn());
        assert!(picture_waits(&f).is_some(), "the page has something to save");
        assert_eq!(update_for(&f, &b, true), UpdateBot::default(), "the face is not cleared before the picture names it");
        assert!(create_for(&f).avatar.is_none(), "a new bot is made first and given the picture after");
        assert!(check(&f).is_ok());

        f.emoji = TextEdit::new("🦊");
        assert_eq!(picture_waits(&f), None, "an emoji written wins over the picture");
        assert_eq!(update_for(&f, &b, true).avatar.as_deref(), Some("🦊"));
    }

    #[test]
    fn a_bot_with_a_picture_keeps_it_unsent_and_opens_on_the_pictures() {
        let b = Bot { avatar: Some("picture:0123456789abcdef".into()), ..bot() };
        let opened = picture::opened(b.avatar.as_deref());
        assert_eq!((opened.tab, opened.face.as_deref(), opened.emoji.as_str()), (3, None, ""));
        let mut f = page_of(&b);
        (f.face, f.picture) = (None, opened.picture);
        assert_eq!(avatar_value(&f), "picture:0123456789abcdef");
        assert_eq!(update_for(&f, &b, true), UpdateBot::default());
        assert!(check(&f).is_ok(), "a picture's name is longer than an emoji and still fits");
        f.picture.shown = None;
        f.face = Some("mascot-mint".into());
        assert_eq!(update_for(&f, &b, true).avatar.as_deref(), Some("object:mascot-mint"), "a figure picked replaces it");
    }

    #[test]
    fn someone_editing_a_shared_bot_sends_neither_its_place_nor_its_browser() {
        let b = bot();
        let mut f = page_of(&b);
        (f.group, f.browser) = (None, true);
        f.name = TextEdit::new("Yazman");
        assert_eq!(update_for(&f, &b, false), UpdateBot { name: Some("Yazman".into()), ..Default::default() });
    }

    #[test]
    fn an_emoji_written_over_the_face_is_sent_and_a_new_bot_carries_what_was_written() {
        let b = bot();
        let mut f = page_of(&b);
        f.emoji = TextEdit::new("🦊");
        assert_eq!(update_for(&f, &b, true), UpdateBot { avatar: Some("🦊".into()), ..Default::default() });
        let mut f = BotPanel { face: Some("leaf".into()), engine: Some("codezal".into()), ..Default::default() };
        f.name = TextEdit::new(" Bahçe ");
        let new = create_for(&f);
        assert_eq!(
            (new.name.as_str(), new.avatar.as_deref(), new.engine.as_deref()),
            ("Bahçe", Some("object:leaf"), Some("codezal"))
        );
        assert_eq!((new.group, new.instructions, new.model), (None, None, None));
    }

    #[test]
    fn a_page_without_a_name_or_with_a_long_emoji_is_not_sent() {
        assert!(check(&BotPanel::default()).is_err());
        let mut f = BotPanel { name: TextEdit::new("Ada"), ..Default::default() };
        assert!(check(&f).is_ok());
        f.emoji = TextEdit::new(&"x".repeat(17));
        assert!(check(&f).is_err());
    }

    #[test]
    fn an_emoji_written_wins_over_the_face_picked_and_neither_leaves_no_avatar() {
        let mut f = BotPanel { face: Some("star".into()), ..Default::default() };
        assert_eq!(avatar_value(&f), "object:star");
        f.emoji = TextEdit::new(" 🦊 ");
        assert_eq!(avatar_value(&f), "🦊");
        f = BotPanel::default();
        assert_eq!(avatar_value(&f), "");
    }
}

fn follow_up_time(ms: i64) -> String {
    let t = rune::LocalTime::at(ms);
    format!("{:02}.{:02}.{} {:02}:{:02}", t.day, t.month, t.year, t.hour, t.minute)
}

/// When a follow-up comes up: its time, or for one that waits for something, what it waits for, how often it is
/// looked at and until when, with the trouble of its last look.
fn follow_up_when(f: &protocol::FollowUp) -> String {
    let Some(w) = &f.watch else { return follow_up_time(f.due_at) };
    let what = match (w.kind, &w.holds) {
        (protocol::WatchKind::File, _) => t!("botpage_watch_file", file = w.target.clone()),
        (protocol::WatchKind::Page, Some(h)) => t!("botpage_watch_page_holds", page = w.target.clone(), words = h.replace('\n', "; ")),
        (protocol::WatchKind::Page, None) => t!("botpage_watch_page", page = w.target.clone()),
        // A kind a newer server knows: what it watches, without saying for what.
        (protocol::WatchKind::Unknown, _) => w.target.clone(),
    };
    let mut out = format!("{what} · {}", t!("botpage_watch_every", minutes = w.every_minutes, until = follow_up_time(f.due_at)));
    if let Some(trouble) = &w.trouble {
        out = format!("{out} · {}", t!("botpage_watch_trouble", why = trouble.clone()));
    }
    out
}

/// What the bot keeps for itself to come back to: each wakes it once, in the chat it was set in, at its time. The
/// person can drop one. They are not routines and are not among them.
fn follow_ups(p: &Pal, list: &[protocol::FollowUp]) -> El {
    let mut c = col()
        .key("follow-ups")
        .w_full()
        .gap(8.0)
        .child(section_title(p, "t-follow-ups", t!("botpage_follow_ups")))
        .child(
            text(t!("botpage_follow_ups_hint"))
                .font(type_::LABEL)
                .color(p.muted)
                .wrap(),
        );
    if list.is_empty() {
        return c.child(panels::faint(p, t!("botpage_no_follow_ups")));
    }
    for f in list {
        let id = f.id.clone();
        c = c.child(
            row()
                .key(format!("follow-up-{}", f.id))
                .w_full()
                .gap(10.0)
                .px(12.0)
                .py(10.0)
                .radius(12.0)
                .border(1.0, p.border_muted)
                .center_y()
                .child(
                    col()
                        .key(format!("follow-up-words-{}", f.id))
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(f.note.clone()).color(p.text).wrap())
                        .child(text(follow_up_when(f)).font(type_::LABEL).color(p.muted).wrap()),
                )
                .child(
                    button(p, &format!("follow-up-drop-{}", f.id), t!("botpage_drop"), Variant::Neutral, None, true)
                        .on_press(move |s: &mut Host| s.drop_follow_up(id.clone())),
                ),
        );
    }
    c
}

impl Host {
    /// Read quietly: a bot that is someone else's has none to show.
    pub(crate) fn load_follow_ups(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.followups(&bot).await {
                Ok(l) => Loaded::FollowUps(bot, l.follow_ups),
                Err(_) => Loaded::FollowUps(bot, vec![]),
            })
        });
    }

    pub(crate) fn drop_follow_up(&mut self, id: String) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.act(async move {
            api.drop_followup(&id).await?;
            Ok(Loaded::FollowUps(bot.clone(), api.followups(&bot).await?.follow_ups))
        });
    }
}
