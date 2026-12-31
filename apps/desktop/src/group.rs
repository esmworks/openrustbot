//! Group chats: their rows in the list, the page that makes one or changes who is in it, and the members panel beside
//! the chat. A group chat has several bots and people; `@Name` in a message picks the bot that answers (the message box
//! offers the bots' names as `@` is typed). Only the chat's owner changes who is in it.

use crate::panels::{self, Loaded, Screen};
use crate::shell::{self, hex};
use crate::text::{plural, t};
use crate::{Host, Incoming};
use protocol::{Chat, GroupBot, GroupRoute};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The page's fields while a group chat is made or its members are changed.
#[derive(Default)]
pub struct Form {
    /// The chat whose members are changed; none while a new one is made.
    pub chat: Option<String>,
    pub title: TextEdit,
    /// What the chat is about, for its bots.
    pub brief: TextEdit,
    /// Whom a message that names no bot is offered to.
    pub route: GroupRoute,
    pub bots: Vec<String>,
    pub people: Vec<String>,
    /// The person's connections open to the chat.
    pub connections: Vec<String>,
    pub busy: bool,
    pub error: Option<String>,
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// The group chats the person is in, the one with the latest word first.
pub(crate) fn chats(s: &Host) -> Vec<&Chat> {
    let mut out: Vec<&Chat> = s.store.chats().iter().filter(|c| c.group.is_some()).collect();
    let at = |c: &Chat| s.store.messages(&c.id).last().map_or(0, |m| m.created_at);
    out.sort_by_key(|c| std::cmp::Reverse(at(c)));
    out
}

/// Whether the chat on screen is a group chat, and its members.
pub(crate) fn open(s: &Host) -> Option<&Chat> {
    let id = s.chat.as_deref()?;
    s.store.chats().iter().find(|c| c.id == id && c.group.is_some())
}

/// Whether the person is the owner of the group chat.
fn owns(s: &Host, chat: &Chat) -> bool {
    chat.group.as_ref().zip(s.me.as_ref()).is_some_and(|(g, me)| g.owner.id == me.id)
}

/// Names for the `@` menu: the bots of the group chat on screen.
pub(crate) fn bot_names(s: &Host) -> Vec<GroupBot> {
    open(s).and_then(|c| c.group.as_ref()).map(|g| g.bots.clone()).unwrap_or_default()
}

/// A bot's face as the group shows it: its colour under its avatar or first letter.
fn face(bot: &GroupBot, side: f32) -> El {
    let color = shell::bot_color(&protocol::Bot { id: bot.id.clone(), color: bot.color.clone(), ..Default::default() });
    let mark = bot.avatar.clone().filter(|a| !a.is_empty() && !a.contains(':')).unwrap_or_else(|| bot.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default());
    el().key(format!("face-{}", bot.id))
        .w(side)
        .h(side)
        .radius(side / 2.0)
        .fill(color)
        .center()
        .child(text(mark).font(style(side * 0.42, 600.0)).color(hex("#ffffff")))
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

pub(crate) fn person_face(p: &Pal, name: &str, side: f32) -> El {
    el().key("person-face")
        .w(side)
        .h(side)
        .radius(side / 2.0)
        .fill(p.layer3)
        .center()
        .child(text(initials(name)).font(style(side * 0.38, 600.0)).color(p.text))
}

/// "2 kişi, 3 bot".
fn count_line(chat: &Chat) -> String {
    let Some(g) = chat.group.as_ref() else { return String::new() };
    plural!("group_count", g.people.len() + 1, bots = plural!("group_bots", g.bots.len()))
}

/// Where up to three bots' faces sit in a square, as fractions of its side, and how large each is: stacked corner
/// to corner they fill the square a bot's face fills, so a group chat's row lines up with the bots' rows.
fn cluster_layout(n: usize) -> Option<(f32, &'static [(f32, f32)])> {
    match n {
        1 => Some((0.8, &[(0.1, 0.1)])),
        2 => Some((0.68, &[(0.0, 0.0), (0.32, 0.32)])),
        3 => Some((0.58, &[(0.0, 0.0), (0.42, 0.0), (0.21, 0.42)])),
        _ => None,
    }
}

/// A group chat's picture: the faces of its first three bots in a `side` square, the first on top; a mark of
/// people when it has none.
pub(crate) fn cluster(s: &Host, p: &Pal, chat: &Chat, side: f32) -> El {
    let bots: Vec<&GroupBot> = chat.group.as_ref().map(|g| g.bots.iter().take(3).collect()).unwrap_or_default();
    let mut square = el().key("group-mark").w(side).h(side);
    let Some((size, at)) = cluster_layout(bots.len()) else {
        let round = side * 0.7;
        return square.center().child(
            el().key("group-none").w(round).h(round).radius(round / 2.0).fill(p.layer3).center().child(icon(&shell::USERS, 14.0).color(p.muted)),
        );
    };
    let each = (side * size).round();
    // Drawn last to first, so the first lies on top.
    for (i, bot) in bots.iter().enumerate().rev() {
        let (x, y) = at.get(i).copied().unwrap_or_default();
        let known = s.store.bots().iter().find(|b| b.id == bot.id);
        let picture = match known {
            Some(b) => shell::avatar(b, each),
            None => face(bot, each),
        };
        square = square.child(el().key(format!("member-{i}")).pin(Some(side * x), Some(side * y), None, None).child(picture));
    }
    square
}

/// The list's section of group chats, under the bots: a row for each, or a line to make the first.
pub(crate) fn section(s: &Host, p: &Pal) -> Option<El> {
    // A guest is in no group chat and makes none.
    if s.is_guest() {
        return None;
    }
    let mut list = col().key("group-section").w_full().gap(0.0);
    list = list.child(
        row()
            .key("section-groups")
            .px(16.0)
            .pt(12.0)
            .pb(4.0)
            .gap(6.0)
            .center_y()
            .child(text(t!("group_section_title")).font(style(13.0, 600.0)).color(p.muted).truncate().shrink().min_w(0.0))
            .child(spacer())
            .child(
                el().key("new-group")
                    .role("button")
                    .label(t!("group_new"))
                    .w(24.0)
                    .h(24.0)
                    .radius(12.0)
                    .center()
                    .hover(shell::soft(p))
                    .child(icon(&shell::PLUS, 14.0).color(p.muted))
                    .on_press(|s: &mut Host, tx: &mut Tx| {
                        s.open_group_form(None);
                        tx.focus("group-title-input", false);
                    }),
            ),
    );
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    // Those of the side shown: the person's own with their bots alone under "Ben", those with other people under
    // "Takım", where the section shows only when there is one.
    let side = s.shown_side();
    let all: Vec<&Chat> = chats(s).into_iter().filter(|c| side.is_none_or(|x| s.chat_side(c) == x)).collect();
    if side == Some(crate::spaces::Side::Team) && all.is_empty() {
        return None;
    }
    let shown: Vec<&Chat> = all
        .iter()
        .copied()
        .filter(|c| wanted.as_ref().is_none_or(|q| c.title.to_lowercase().contains(q.as_str())))
        .filter(|c| !s.only_unread || s.unread(&c.id))
        .collect();
    // With no bot there is no one to talk with; a search or the unread switch that leaves none hides the section.
    let narrowed = wanted.is_some() || s.only_unread;
    if !s.store.bots().iter().any(|b| b.archived != Some(true)) || (narrowed && shown.is_empty()) {
        return None;
    }
    if all.is_empty() {
        list = list.child(
            row()
                .key("group-first")
                .role("button")
                .label(t!("group_new"))
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .radius(16.0)
                .center_y()
                .hover(p.layer2)
                .child(icon(&shell::USERS, 16.0).color(p.muted))
                .child(text(t!("group_section_hint")).font(style(14.0, 400.0)).color(p.muted).wrap().grow(1.0).min_w(0.0))
                .on_press(|s: &mut Host, tx: &mut Tx| {
                    s.open_group_form(None);
                    tx.focus("group-title-input", false);
                }),
        );
    }
    for chat in shown {
        let selected = s.screen == Screen::Chat && s.chat.as_deref() == Some(chat.id.as_str());
        let unread = s.unread(&chat.id);
        let working = chat.running_turn.is_some() || s.store.live(&chat.id).is_some();
        let last = s.store.messages(&chat.id).last();
        let words = last_words(s, chat);
        let typing = s.store.typing(&chat.id).next().is_some();
        let mut mark = cluster(s, p, chat, 38.0);
        if working {
            mark = mark.child(el().key("working").pin(None, None, Some(-2.0), Some(-2.0)).w(12.0).h(12.0).radius(6.0).fill(hex("#10b981")).border(2.0, p.bg_deep));
        }
        let id = chat.id.clone();
        list = list.child(
            row()
                .key(format!("group-{}", chat.id))
                .role("button")
                .label(chat.title.clone())
                .w_full()
                .px(12.0)
                .py(6.0)
                .gap(12.0)
                .radius(16.0)
                .center_y()
                .fill(if selected { p.layer3 } else { rune::Color::TRANSPARENT })
                .hover(if selected { p.layer3 } else { p.layer2 })
                .child(mark)
                .child(
                    col()
                        .key("words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            row()
                                .key("name-line")
                                .w_full()
                                .gap(8.0)
                                .center_y()
                                .child(text(chat.title.clone()).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
                                .child(spacer())
                                .children(last.map(|m| {
                                    text(shell::short_time(m.created_at, s.now_ms))
                                        .font(style(13.0, if unread { 600.0 } else { 400.0 }))
                                        .color(if unread { p.text } else { p.muted })
                                })),
                        )
                        .child(
                            row()
                                .key("preview")
                                .w_full()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    text(words)
                                        .font(style(14.0, if unread { 500.0 } else { 400.0 }))
                                        .color(if typing { p.success } else if unread { p.text } else { p.muted })
                                        .truncate()
                                        .shrink()
                                        .min_w(0.0)
                                        .grow(1.0),
                                )
                                .children(unread.then(|| el().key("unread").w(10.0).h(10.0).radius(5.0).fill(hex("#0ea5e9")))),
                        ),
                )
                .on_press(move |s: &mut Host| s.select(&id)),
        );
    }
    Some(list)
}

/// Who is typing in the group, else its last message with who wrote it, on one line; who is in it while nothing is said.
pub(crate) fn last_words(s: &Host, chat: &Chat) -> String {
    if let Some(words) = crate::typing_line::words(s, &chat.id) {
        return words;
    }
    s.store
        .messages(&chat.id)
        .last()
        .map(|m| {
            let who = match &m.author {
                protocol::Author::Person { name, .. } | protocol::Author::Bot { name, .. } => format!("{name}: "),
                _ => String::new(),
            };
            let text: String = m.parts.iter().filter_map(|p| if let protocol::Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" ");
            format!("{who}{}", text.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .filter(|w| !w.trim().is_empty())
        .unwrap_or_else(|| count_line(chat))
}

/// The group chats of the side shown in the folded list: each one's faces in a `square`, its title and last words
/// on the card beside it, since the column has no room for them. None while there is no group chat.
pub(crate) fn rail(s: &Host, p: &Pal, square: f32, side: f32) -> Option<El> {
    let shown_side = s.shown_side();
    let shown: Vec<&Chat> = chats(s).into_iter().filter(|c| shown_side.is_none_or(|x| s.chat_side(c) == x)).collect();
    if shown.is_empty() {
        return None;
    }
    let mut list = col().key("rail-groups").gap(4.0).items_center();
    for chat in shown {
        let selected = s.screen == Screen::Chat && s.chat.as_deref() == Some(chat.id.as_str());
        let mut mark = cluster(s, p, chat, side);
        if s.unread(&chat.id) {
            mark = mark.child(el().key("unread").pin(Some(-2.0), Some(-2.0), None, None).w(10.0).h(10.0).radius(5.0).fill(hex("#0ea5e9")).border(2.0, p.bg_deep));
        }
        if chat.running_turn.is_some() || s.store.live(&chat.id).is_some() {
            mark = mark.child(el().key("working").pin(None, None, Some(-2.0), Some(-2.0)).w(12.0).h(12.0).radius(6.0).fill(hex("#10b981")).border(2.0, p.bg_deep));
        }
        let whose = shell::Peek::Group(chat.id.clone());
        let id = chat.id.clone();
        let cell = el()
            .key(whose.key())
            .role("button")
            .label(chat.title.clone())
            .w(square)
            .h(square)
            .radius(16.0)
            .center()
            .fill(if selected { p.layer3 } else { rune::Color::TRANSPARENT })
            .hover(if selected { p.layer3 } else { p.layer2 })
            .child(mark)
            .on_press(move |s: &mut Host| s.select(&id));
        list = list.child(shell::peeks(s, cell, whose, &chat.title));
    }
    Some(list)
}

/// The middle of the chat's header: the group's name and who is in it; pressed, it shows or hides the members.
pub(crate) fn chip(s: &Host, p: &Pal, chat: &Chat) -> El {
    row()
        .key("group-chip")
        .role("button")
        .label(t!("group_members_label", title = chat.title))
        .h(40.0)
        .min_w(0.0)
        .shrink()
        .pl(6.0)
        .pr(12.0)
        .gap(8.0)
        .radius(20.0)
        .center_y()
        .fill(if s.panel_open { p.layer3 } else { p.layer1 })
        .border(1.0, p.border)
        .hover(p.layer2)
        .child(el().key("group-icon").w(28.0).h(28.0).radius(14.0).fill(p.layer3).center().child(icon(&shell::USERS, 16.0).color(p.text)))
        .child(text(chat.title.clone()).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
        .child(text(count_line(chat)).font(style(14.0, 400.0)).color(p.muted).truncate().shrink().min_w(0.0))
        .on_press(|s: &mut Host| s.panel_open = !s.panel_open)
}

/// The members beside the chat: the owner, the other people, the bots, and what the person may do about it.
pub(crate) fn panel(s: &Host, p: &Pal) -> Option<El> {
    let chat = open(s)?;
    let info = chat.group.as_ref()?;
    let mine = owns(s, chat);
    let title = |key: &str, words: &str| el().key(key.to_owned()).pt(12.0).pb(4.0).child(text(words.to_owned()).font(style(13.0, 600.0)).color(p.muted));
    let mut list = col().key("group-panel-list").w_full().px(16.0).pb(16.0).gap(2.0);
    if !brief_of(chat).is_empty() {
        list = list
            .child(title("t-brief", t!("group_brief")))
            .child(text(brief_of(chat).to_owned()).font(style(14.0, 400.0)).color(p.text).w_full().min_w(0.0).wrap_anywhere());
    }
    list = list.child(title("t-people", t!("group_people")));
    let line = |key: String, lead: El, name: &str, note: Option<&str>| {
        row()
            .key(key)
            .w_full()
            .min_h(40.0)
            .gap(10.0)
            .center_y()
            .child(lead)
            .child(text(name.to_owned()).font(style(14.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
            .children(note.map(|n| text(n.to_owned()).font(style(13.0, 400.0)).color(p.muted)))
    };
    list = list.child(line(format!("member-{}", info.owner.id), person_face(p, &info.owner.name, 28.0), &info.owner.name, Some(t!("group_owner"))));
    for person in &info.people {
        list = list.child(line(format!("member-{}", person.id), person_face(p, &person.name, 28.0), &person.name, None));
    }
    list = list.child(title("t-bots", t!("group_bots_title")));
    for bot in &info.bots {
        // The bot's own avatar when the person knows the bot, as everywhere else; its colour and letter otherwise.
        let lead = s.store.bots().iter().find(|b| b.id == bot.id).map(|b| shell::avatar(b, 28.0)).unwrap_or_else(|| face(bot, 28.0));
        list = list.child(line(format!("bot-{}", bot.id), lead, &bot.name, None));
    }
    // Everyone in the chat sees what its bots reach, not only the one who opened it.
    if !info.connections.is_empty() {
        list = list.child(title("t-connections", t!("connect_title")));
    }
    for c in &info.connections {
        list = list.child(line(format!("connection-{}", c.id), crate::discover_apps::logo(p, c.catalog.as_deref(), &c.name, 28.0), &c.name, None));
    }
    list = list.child(
        col().key("group-hint").w_full().min_w(0.0).pt(12.0).child(
            text(t!("group_panel_hint"))
                .font(type_::LABEL)
                .color(p.muted)
                .w_full()
                .min_w(0.0)
                .wrap(),
        ),
    );
    let id = chat.id.clone();
    let mut actions = col().key("group-actions").w_full().px(16.0).pb(16.0).gap(8.0);
    if mine {
        let edit = id.clone();
        let fresh = id.clone();
        actions = actions
            // A new meeting with the same bots: they no longer read what was said before; the messages stay.
            .child(button(p, "group-fresh", t!("chat_menu_start_over"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
                s.asking = Some(crate::ui::Ask::Yes {
                    title: t!("chat_menu_start_over_title").to_owned(),
                    words: t!("group_start_over_words").to_owned(),
                    yes: t!("chat_menu_start_over"),
                    then: crate::ui::YesFor::StartChatOver(fresh.clone()),
                });
            }))
            .child(button(p, "group-edit", t!("group_edit_members"), Variant::Neutral, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
                s.open_group_form(Some(edit.clone()));
                tx.focus("group-title-input", false);
            }))
            .child(button(p, "group-delete", t!("group_delete"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.ask_leave_group(&id, true)));
    } else {
        actions = actions.child(button(p, "group-leave", t!("group_leave"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.ask_leave_group(&id, false)));
    }
    Some(
        col()
            .key("right-panel")
            .w(shell::PANEL_W)
            .h_full()
            .fill(shell::beside(s, p))
            .border_sides([0.0, 0.0, 0.0, 1.0], p.border_muted)
            .child(
                col()
                    .key("group-panel-head")
                    .w_full()
                    .items_center()
                    .gap(6.0)
                    .pt(28.0)
                    .px(20.0)
                    .child(el().key("group-big").w(72.0).h(72.0).radius(36.0).fill(p.layer3).center().child(icon(&shell::USERS, 36.0).color(p.text)))
                    .child(text(chat.title.clone()).font(style(20.0, 600.0)).color(p.text).wrap().align(rune::Align::Center))
                    .child(text(count_line(chat)).font(style(14.0, 400.0)).color(p.muted)),
            )
            .child(list)
            .child(actions),
    )
}

impl Host {
    /// Opens the page: empty, to make a group chat, or filled with a chat's members, to change them.
    pub(crate) fn open_group_form(&mut self, chat: Option<String>) {
        self.mark_seen();
        let mut form = Form { chat: chat.clone(), ..Default::default() };
        if let Some(c) = chat.as_deref().and_then(|id| self.store.chats().iter().find(|c| c.id == id)) {
            form.title = TextEdit::new(c.title.clone());
            if let Some(g) = &c.group {
                form.bots = g.bots.iter().map(|b| b.id.clone()).collect();
                form.people = g.people.iter().map(|x| x.id.clone()).collect();
                form.connections = g.connections.iter().map(|x| x.id.clone()).collect();
                form.brief = TextEdit::new(g.brief.clone().unwrap_or_default());
                form.route = g.route.clone().unwrap_or_default();
            }
        } else if let Some(bot) = self.store.bots().iter().find(|b| b.archived != Some(true)) {
            // A chat of one bot answers everything said in it, so a new group starts with the first bot ticked.
            form.bots.push(bot.id.clone());
        }
        self.group = form;
        self.screen = Screen::Group(chat);
        self.load_connections();
        self.account_menu = false;
        self.chats_menu = false;
        self.model_menu = None;
        self.said = None;
    }

    fn toggle(list: &mut Vec<String>, id: &str) {
        match list.iter().position(|x| x == id) {
            Some(at) => {
                list.remove(at);
            }
            None => list.push(id.to_owned()),
        }
    }

    /// Makes the group chat written on the page, or sends who is in the one it shows.
    fn save_group(&mut self) {
        let f = &self.group;
        if f.busy {
            return;
        }
        let title = f.title.text.trim().to_owned();
        if f.chat.is_none() && title.is_empty() {
            self.group.error = Some(t!("group_need_title").into());
            return;
        }
        if f.bots.is_empty() {
            self.group.error = Some(t!("group_need_bot").into());
            return;
        }
        let (bots, people, chat, api) = (f.bots.clone(), f.people.clone(), f.chat.clone(), self.api.clone());
        // One removed since the page opened has no row to switch it off, and the server would refuse the whole list.
        let all = self.settings.connect.list.as_ref();
        let connections: Vec<String> = f.connections.iter().filter(|id| all.is_none_or(|l| l.connections.iter().any(|c| c.id == **id))).cloned().collect();
        let open: Vec<String> = chat.as_deref().and_then(|id| self.store.chats().iter().find(|c| c.id == id)).map(open_in).unwrap_or_default();
        let renamed = chat.as_deref().and_then(|id| self.store.chats().iter().find(|c| c.id == id)).is_some_and(|c| c.title != title) && !title.is_empty();
        let brief = f.brief.text.trim().to_owned();
        let route = crate::group_route::of(f);
        self.group.busy = true;
        self.group.error = None;
        self.spawn(async move {
            let made = match &chat {
                None => api.create_group_chat(&protocol::CreateGroupChat { title, bots, people }).await,
                Some(id) => {
                    // What is closed is closed before anyone is let in, and what is opened only once those left out
                    // are gone: nobody is in the chat with an account they were not meant to reach.
                    let kept: Vec<String> = open.iter().filter(|c| connections.contains(c)).cloned().collect();
                    let closed = if kept.len() < open.len() { api.set_group_connections(id, kept).await.map(|_| ()) } else { Ok(()) };
                    let set = match closed {
                        Ok(()) => api.set_group_members(id, &protocol::SetGroupMembers { bots, people }).await,
                        Err(e) => Err(e),
                    };
                    match set {
                        Ok(c) if renamed => api.rename_chat(&c.id, &title).await,
                        other => other,
                    }
                }
            };
            // The chat is there though its connections could not be opened: pressing again must not make another.
            let id = made.as_ref().ok().map(|c| c.id.clone());
            let made = match made {
                Ok(c) if opens_others(&c, &connections) => api.set_group_connections(&c.id, connections).await,
                other => other,
            };
            let made = match made {
                Ok(c) if brief_of(&c) != brief => api.set_group_brief(&c.id, &brief).await,
                other => other,
            };
            let made = match made {
                Ok(c) if c.group.as_ref().and_then(|g| g.route.clone()).unwrap_or_default() != route => api.set_group_routing(&c.id, &route).await,
                other => other,
            };
            Some(match made {
                Ok(chat) => Incoming::Opened(chat),
                Err(e) => Incoming::Panel(Loaded::GroupRefused(id, format!("{e:#}"))),
            })
        });
    }

    /// The server refused the page: the button works again, and the reason shows over the page. `made` is the chat
    /// when it was made or changed before that, which the page goes on with.
    pub(crate) fn group_refused(&mut self, made: Option<String>, why: String) {
        if self.group.chat.is_none() && let Some(made) = made {
            self.group.chat = Some(made.clone());
            if matches!(self.screen, Screen::Group(None)) {
                self.screen = Screen::Group(Some(made));
            }
        }
        self.group.busy = false;
        self.group.error = Some(why);
    }

    /// Asks before the owner deletes the group chat for everyone, or a member leaves it.
    pub(crate) fn ask_leave_group(&mut self, chat: &str, delete: bool) {
        let (title, words, yes) = if delete {
            (t!("group_delete_title"), t!("group_delete_words"), t!("group_delete_yes"))
        } else {
            (t!("group_leave"), t!("group_leave_words"), t!("group_leave_yes"))
        };
        self.asking = Some(crate::ui::Ask::Yes { title: title.into(), words: words.into(), yes, then: crate::ui::YesFor::LeaveGroupChat(chat.to_owned()) });
    }
}

/// The connections open to the chat.
fn open_in(chat: &Chat) -> Vec<String> {
    chat.group.iter().flat_map(|g| g.connections.iter().map(|c| c.id.clone())).collect()
}

/// What the chat is about, in its owner's words; empty when they wrote nothing.
fn brief_of(chat: &Chat) -> &str {
    chat.group.as_ref().and_then(|g| g.brief.as_deref()).unwrap_or_default()
}

/// Whether `wanted` are other connections than those open to the chat.
fn opens_others(chat: &Chat, wanted: &[String]) -> bool {
    let open = open_in(chat);
    open.len() != wanted.len() || wanted.iter().any(|w| !open.contains(w))
}

/// The page that makes a group chat or changes who is in one.
pub(crate) fn view(s: &Host, p: &Pal) -> El {
    let f = &s.group;
    let editing = f.chat.is_some();
    let mine = f.chat.as_deref().and_then(|id| s.store.chats().iter().find(|c| c.id == id)).is_none_or(|c| owns(s, c));
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let bots: Vec<&protocol::Bot> = s.store.bots().iter().filter(|b| b.archived != Some(true) && b.paused != Some(true) || f.bots.contains(&b.id)).collect();
    let people: Vec<&protocol::PersonInfo> = s.people.iter().filter(|x| !x.guest && Some(x.id.as_str()) != me).collect();
    let toggle_row = |key: String, lead: El, name: String, on: bool, flip: Box<dyn Fn(&mut Host) + Send + Sync>| {
        row()
            .key(key)
            .role("checkbox")
            .label(name.clone())
            .w_full()
            .min_h(52.0)
            .px(16.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .hover(shell::soft(p))
            .child(lead)
            .child(text(name).font(style(15.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
            .child(spacer())
            .child(shell::switch(p, "group-switch", on))
            .on_press(move |s: &mut Host| flip(s))
    };
    let mut sections = vec![];
    if !mine {
        sections.push(crate::botpage::note(p, "note-readonly", t!("group_readonly")));
    }
    if let Some(why) = &f.error {
        sections.push(crate::botpage::note(p, "group-error", why));
    }
    sections.push(
        crate::botpage::labelled(p, "title", t!("group_name"), None).child(crate::botpage::input(p, "group-title", t!("group_name"), t!("group_name_placeholder"), &f.title, false, |s| &mut s.group.title)),
    );
    if mine {
        sections.push(
            crate::botpage::labelled(p, "brief", t!("group_brief"), Some(t!("group_brief_hint")))
                .child(crate::botpage::input(p, "group-brief", t!("group_brief"), t!("group_brief_placeholder"), &f.brief, true, |s| &mut s.group.brief)),
        );
    }
    sections.push(crate::botpage::section_title(p, "t-bots", t!("group_bots_title")));
    sections.push(
        text(t!("group_bots_hint"))
            .font(type_::LABEL)
            .color(p.muted)
            .wrap(),
    );
    let mut list = col().key("group-bots").w_full().radius(16.0).border(1.0, p.border);
    for (i, bot) in bots.iter().enumerate() {
        if i > 0 {
            list = list.child(el().key(format!("rule-{}", bot.id)).w_full().h(1.0).fill(p.border));
        }
        let id = bot.id.clone();
        let lead = face(&GroupBot { id: bot.id.clone(), name: bot.name.clone(), avatar: bot.avatar.clone(), color: bot.color.clone() }, 28.0);
        let on = f.bots.contains(&id);
        let flip: Box<dyn Fn(&mut Host) + Send + Sync> = if mine { Box::new(move |s: &mut Host| Host::toggle(&mut s.group.bots, &id)) } else { Box::new(|_| {}) };
        list = list.child(toggle_row(format!("gbot-{}", bot.id), lead, bot.name.clone(), on, flip));
    }
    sections.push(list);
    if mine {
        sections.extend(crate::group_route::sections(s, p));
    }
    sections.push(crate::botpage::section_title(p, "t-people", t!("group_people")));
    if people.is_empty() {
        sections.push(panels::faint(p, t!("group_no_people")));
    } else {
        sections.push(text(t!("group_people_hint")).font(type_::LABEL).color(p.muted).wrap());
        let mut list = col().key("group-people").w_full().radius(16.0).border(1.0, p.border);
        for (i, x) in people.iter().enumerate() {
            if i > 0 {
                list = list.child(el().key(format!("rule-{}", x.id)).w_full().h(1.0).fill(p.border));
            }
            let id = x.id.clone();
            let on = f.people.contains(&id);
            let flip: Box<dyn Fn(&mut Host) + Send + Sync> = if mine { Box::new(move |s: &mut Host| Host::toggle(&mut s.group.people, &id)) } else { Box::new(|_| {}) };
            list = list.child(toggle_row(format!("gperson-{}", x.id), person_face(p, &x.name, 28.0), x.name.clone(), on, flip));
        }
        sections.push(list);
    }
    if mine && let Some(all) = &s.settings.connect.list {
        // One that is signed out, or that none of the chosen bots may use, shows only while it is open here, so it can
        // be closed: open, it would do nothing.
        let connected = |c: &protocol::Connection| c.status == protocol::ConnectionStatus::Connected;
        let used = |c: &protocol::Connection| c.all_bots || f.bots.iter().any(|b| c.bots.contains(b));
        let shown: Vec<&protocol::Connection> = all.connections.iter().filter(|c| connected(c) && used(c) || f.connections.contains(&c.id)).collect();
        let unused: Vec<&str> = all.connections.iter().filter(|c| connected(c) && !used(c)).map(|c| c.name.as_str()).collect();
        sections.push(crate::botpage::section_title(p, "t-connections", t!("connect_title")));
        let words = if shown.is_empty() && unused.is_empty() { t!("group_connections_none") } else { t!("group_connections_hint") };
        sections.push(text(words).font(type_::LABEL).color(p.muted).wrap());
        let mut list = col().key("group-connections").w_full().radius(16.0).border(1.0, p.border);
        for (i, c) in shown.iter().enumerate() {
            if i > 0 {
                list = list.child(el().key(format!("rule-{}", c.id)).w_full().h(1.0).fill(p.border));
            }
            let id = c.id.clone();
            let flip: Box<dyn Fn(&mut Host) + Send + Sync> = Box::new(move |s: &mut Host| Host::toggle(&mut s.group.connections, &id));
            list = list.child(toggle_row(format!("gconnection-{}", c.id), crate::discover_apps::logo(p, c.catalog.as_deref(), &c.name, 28.0), c.name.clone(), f.connections.contains(&c.id), flip));
        }
        if !shown.is_empty() {
            sections.push(list);
        }
        if !unused.is_empty() {
            sections.push(text(t!("group_connections_unused", names = unused.join(", "))).font(type_::LABEL).color(p.muted).wrap());
        }
    }
    if mine && s.settings.connect.list.is_none() {
        sections.push(crate::botpage::section_title(p, "t-connections", t!("connect_title")));
        sections.push(crate::discover::reading(p));
    }
    let save = mine.then(|| button(p, "group-save", if editing { t!("group_save") } else { t!("group_create") }, Variant::Submit, None, !f.busy).on_press(|s: &mut Host| s.save_group()));
    let heading = if editing { t!("group_heading_edit") } else { t!("group_new") };
    let header = row()
        .key("bot-page-header")
        .w_full()
        .h(shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .child(crate::botpage::round(p, "group-back", &shell::CHEVRON_LEFT, t!("group_back")).on_press(|s: &mut Host| s.leave_group_form()))
        .child(text(heading).font(style(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .children(save);
    crate::botpage::page(s, p, header, sections)
}

impl Host {
    /// Back to the chat that was open.
    pub(crate) fn leave_group_form(&mut self) {
        self.said = None;
        self.screen = Screen::Chat;
        if self.chat.is_none()
            && let Some(id) = self.store.chats().first().map(|c| c.id.clone())
        {
            self.select(&id);
        }
    }
}
