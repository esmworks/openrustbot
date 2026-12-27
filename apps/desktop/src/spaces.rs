//! Team spaces in the app, and the list's two sides. A space is a group of the server's whose bots its members use; a
//! folder keeps one person's own bots. The list shows either the person's own ("Ben": their folders, the rest of their
//! own bots and the group chats they made with those bots alone) or what they share with others ("Takım": the spaces,
//! the bots others shared with them, the group chats with other people in them), so a bot or a chat that others use is
//! never mistaken for one only the person sees. The switch shows only when someone else is on the server and both
//! sides have something, and not while the list is searched.
//!
//! Settings' "Alanlar ve klasörler" lists the spaces: anyone joins, asks to join or leaves one there; the owner and
//! the admins make them, say who sees them and what members may do, add and remove people and answer requests.

use crate::panels::Loaded;
use crate::places::PRIVATE;
use crate::settings::{card, empty, item, tag};
use crate::shell;
use crate::text::{plural, t};
use crate::ui::{Ask, NameFor, YesFor};
use crate::Host;
use protocol::{Bot, Group, SpaceKind};
use rune::tok::type_;
use rune::{El, Icon, TextStyle, Tx, el, icon, row, text};
use rune_kit::Menu;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// A door with an arrow out, for leaving a space.
pub static LOG_OUT: Icon = Icon {
    name: "lb-log-out",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/></g>"#,
};

/// Which of the person's bots the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Their own: folders, the rest of their own bots, group chats with no one else in them.
    Me,
    /// What is shared: spaces, bots shared with them, group chats with other people.
    Team,
}

impl Host {
    /// Whether the person is the server's owner or an admin.
    pub(crate) fn manages(&self) -> bool {
        let Some(me) = &self.me else { return false };
        self.people
            .iter()
            .find(|x| x.id == me.id)
            .is_some_and(|x| matches!(x.role, protocol::account::Role::Owner | protocol::account::Role::Admin))
    }

    pub(crate) fn owns_server(&self) -> bool {
        self.me.as_ref().is_some_and(|me| self.people.iter().any(|x| x.id == me.id && x.role == protocol::account::Role::Owner))
    }

    pub(crate) fn is_mine(&self, bot: &Bot) -> bool {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        bot.owner.as_deref().is_none_or(|o| Some(o) == me)
    }

    /// The space the bot is in, when the person sees it.
    pub(crate) fn space_of(&self, bot: &Bot) -> Option<&Group> {
        let g = bot.group.as_deref()?;
        self.store.groups().iter().find(|x| x.id == g && x.kind.is_some())
    }

    /// Whether the person is in the space.
    pub(crate) fn in_space(&self, space: &Group) -> bool {
        self.me.as_ref().is_some_and(|m| space.members.contains(&m.id))
    }

    /// Whether the list shows the space: one the person is in or looks after, or one whose bots they use. The others
    /// they see are joined from the settings.
    pub(crate) fn lists_space(&self, space: &Group) -> bool {
        self.in_space(space) || self.manages() || self.store.bots().iter().any(|b| b.archived != Some(true) && b.group.as_deref() == Some(space.id.as_str()))
    }

    /// Whether putting `bot` in `to` (a group's id, or empty for none) takes it into or out of a space.
    pub(crate) fn crosses_space(&self, bot: &Bot, to: &str) -> bool {
        let into = self.store.groups().iter().any(|g| g.id == to && g.kind.is_some());
        let now = self.space_of(bot).map(|g| g.id.as_str());
        (into || now.is_some()) && now != Some(to)
    }

    /// The section a bot is listed in: its space, its owner's folder, [`PRIVATE`] for the person's own other bots, or
    /// `shared` for someone else's.
    pub(crate) fn section_of(&self, bot: &Bot) -> String {
        if let Some(space) = self.space_of(bot) {
            return space.id.clone();
        }
        if !self.is_mine(bot) {
            return "shared".into();
        }
        bot.group.clone().filter(|g| self.store.groups().iter().any(|x| &x.id == g && x.kind.is_none())).unwrap_or_else(|| PRIVATE.into())
    }

    /// The side a bot is listed on: in a space or someone else's, the team's; otherwise the person's own.
    pub(crate) fn side_of(&self, bot: &Bot) -> Side {
        if self.space_of(bot).is_some() || !self.is_mine(bot) { Side::Team } else { Side::Me }
    }

    /// The side a group chat is listed on: one the person made with only their bots in it is theirs; one with other
    /// people in it is shared, so it is the team's.
    pub(crate) fn chat_side(&self, chat: &protocol::Chat) -> Side {
        let alone = chat.group.as_ref().zip(self.me.as_ref()).is_some_and(|(g, me)| g.owner.id == me.id && g.people.is_empty());
        if alone { Side::Me } else { Side::Team }
    }

    /// Whether the person may move the bot to `section` (a group's id or [`PRIVATE`]); staying where it is, only its
    /// order changes, which is anyone's own.
    pub(crate) fn may_move_to(&self, bot: &Bot, section: &str) -> bool {
        // The assistant is the person's alone and stays at the head of the list.
        if bot.assistant {
            return false;
        }
        if self.section_of(bot) == section {
            return true;
        }
        let mine = self.is_mine(bot);
        let from_space = self.space_of(bot).is_some();
        if from_space && !mine && !self.manages() {
            return false;
        }
        match self.store.groups().iter().find(|g| g.id == section) {
            Some(g) if g.kind.is_some() => self.manages() || (mine && self.in_space(g)),
            Some(_) => mine,
            // Out of a space, a bot goes back to its owner's own bots.
            None => section == PRIVATE && (mine || (from_space && self.manages())),
        }
    }

    /// The side the list shows; none when it shows everything, as with only one side to show or while searching.
    pub(crate) fn shown_side(&self) -> Option<Side> {
        if !self.drag_on() || !self.sides_both() {
            return None;
        }
        let me = self.me.as_ref().map(|m| m.id.as_str()).unwrap_or_default();
        Some(if self.team_side.iter().any(|p| p == me) { Side::Team } else { Side::Me })
    }

    /// Whether someone besides the person has an account on the server. A server that sends no people at all is an
    /// older one, which keeps showing the switch as it did.
    fn has_others(&self) -> bool {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        self.people.is_empty() || self.people.iter().any(|x| Some(x.id.as_str()) != me)
    }

    /// Whether both sides have something to show. Alone on the server there is no team to share with, so a space or
    /// a group chat there is the person's own and everything stays in one list.
    fn sides_both(&self) -> bool {
        if !self.has_others() {
            return false;
        }
        let live = self.store.bots().iter().filter(|b| b.archived != Some(true));
        let (mut me, mut team) = (false, false);
        for b in live {
            match self.side_of(b) {
                Side::Me => me = true,
                Side::Team => team = true,
            }
        }
        for c in self.store.chats().iter().filter(|c| c.group.is_some()) {
            match self.chat_side(c) {
                Side::Me => me = true,
                Side::Team => team = true,
            }
        }
        let spaces = self.store.groups().iter().any(|g| self.lists_space(g));
        me && (team || spaces)
    }

    /// Shows `side`, and keeps the choice for this person on this computer.
    pub(crate) fn show_side(&mut self, side: Side) {
        let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else { return };
        self.team_side.retain(|p| *p != me);
        if side == Side::Team {
            self.team_side.push(me);
        }
        let _ = std::fs::write(team_side_file(), self.team_side.join("\n"));
    }

    /// Whether something on `side` waits: unread, or a bot waiting for an answer.
    pub(crate) fn side_unread(&self, side: Side) -> bool {
        let bots = self.store.bots().iter().filter(|b| b.archived != Some(true) && self.side_of(b) == side).any(|b| self.bot_unread(&b.id) || self.waiting(&b.id).is_some());
        bots || self.store.chats().iter().any(|c| c.group.is_some() && self.chat_side(c) == side && self.unread(&c.id))
    }

    /// A bot opened from elsewhere (a notice, a search, the keyboard) brings its side with it.
    fn follow_side(&mut self, bot: &str) {
        let Some(shown) = self.shown_side() else { return };
        let Some(side) = self.store.bots().iter().find(|b| b.id == bot).map(|b| self.side_of(b)) else { return };
        if side != shown {
            self.show_side(side);
        }
    }

    /// A chat opened from elsewhere brings its side with it: a group chat its own, a bot's chat its bot's.
    pub(crate) fn follow_chat_side(&mut self, chat: &str) {
        let Some(c) = self.store.chats().iter().find(|c| c.id == chat) else { return };
        if c.group.is_some() {
            let side = self.chat_side(c);
            if self.shown_side().is_some_and(|shown| shown != side) {
                self.show_side(side);
            }
        } else {
            let bot = c.bot.clone();
            self.follow_side(&bot);
        }
    }

    /// A move that opens a bot to people or closes it to them is asked about first.
    pub(crate) fn ask_move(&mut self, bot: String, to: Option<String>) {
        let Some(b) = self.store.bots().iter().find(|x| x.id == bot) else { return };
        let others = |g: &Group| g.members.iter().filter(|m| Some(m.as_str()) != b.owner.as_deref()).count();
        let from = self.space_of(b).cloned();
        let into = to.as_deref().and_then(|t| self.store.groups().iter().find(|g| g.id == t && g.kind.is_some())).cloned();
        let words = match (&from, &into) {
            (_, Some(g)) if from.as_ref().is_none_or(|f| f.id != g.id) && others(g) > 0 => {
                plural!("spaces_enter_words", others(g), space = g.name)
            }
            (Some(g), _) if others(g) > 0 => plural!("spaces_out_words", others(g), space = g.name),
            _ => return self.move_to(bot, to),
        };
        self.menu = None;
        self.asking = Some(Ask::Yes { title: t!("spaces_move_title").into(), words, yes: t!("spaces_move_yes"), then: YesFor::MoveBot(bot, to) });
    }

    fn space_job(&self, work: impl std::future::Future<Output = anyhow::Result<Group>> + Send + 'static) {
        self.act(async move { Ok(Loaded::Groups(vec![work.await?])) });
    }

    pub(crate) fn new_space(&mut self, name: String) {
        let api = self.api.clone();
        self.space_job(async move { api.new_space(&name, SpaceKind::Closed).await });
    }

    fn set_space(&mut self, space: String, kind: Option<SpaceKind>, members_edit: Option<bool>) {
        let api = self.api.clone();
        let change = protocol::EditGroup { kind, members_edit, ..Default::default() };
        self.space_job(async move { api.edit_group(&space, &change).await });
    }

    fn set_space_people(&mut self, space: String, people: Vec<String>) {
        let api = self.api.clone();
        self.space_job(async move { api.set_space_members(&space, people).await });
    }

    fn join_space(&mut self, space: String) {
        let api = self.api.clone();
        self.act(async move {
            let joined = api.join_space(&space).await?;
            Ok(Loaded::Said(match joined.state {
                protocol::JoinState::Requested => t!("spaces_request_sent").into(),
                _ => t!("spaces_joined").into(),
            }))
        });
    }

    pub(crate) fn leave_space(&mut self, space: String) {
        self.menu = None;
        let api = self.api.clone();
        // Not the space the answer carries: leaving a secret one, the feed has already taken it from the list.
        self.act(async move {
            api.leave_space(&space).await?;
            Ok(Loaded::Done)
        });
    }

    fn answer_request(&mut self, space: String, person: String, allow: bool) {
        let api = self.api.clone();
        self.act(async move {
            api.answer_space_request(&space, &person, allow).await?;
            Ok(Loaded::Done)
        });
    }

    pub(crate) fn person_name(&self, id: &str) -> String {
        self.people.iter().find(|x| x.id == id).map_or_else(|| t!("spaces_someone").to_owned(), |x| x.name.clone())
    }
}

/// Beside the saved choices; one person id a line. Ids are the server's, so the choice is kept per server and person.
fn team_side_file() -> std::path::PathBuf {
    crate::prefs::file().with_extension("team")
}

/// The people whose list shows the team's side, as kept on this computer.
pub(crate) fn load_team_side() -> Vec<String> {
    std::fs::read_to_string(team_side_file()).map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

/// The "Ben" / "Takım" switch over the list, when both sides have something; a dot marks the other side when
/// something waits there.
pub(crate) fn switch(s: &Host, p: &Pal) -> Option<El> {
    let shown = s.shown_side()?;
    let mut bar = row().key("side-switch").role("radiogroup").label(t!("spaces_side_label")).mx(8.0).mb(4.0).px(2.0).py(2.0).gap(2.0).radius(10.0).fill(if p.dark { p.bg_base } else { p.layer2 });
    let raised = if p.dark { shell::chosen(p) } else { p.layer1 };
    for (side, key, words, what) in [(Side::Me, "side-me", t!("spaces_side_me"), &shell::USER_ROUND), (Side::Team, "side-team", t!("spaces_side_team"), &shell::USERS)] {
        let on = side == shown;
        let dot = (!on && s.side_unread(side)).then(|| el().key("side-dot").w(6.0).h(6.0).radius(3.0).fill(p.accent));
        bar = bar.child(
            row()
                .key(key)
                .role("radio")
                .label(words)
                .grow(1.0)
                .h(30.0)
                .radius(8.0)
                .gap(6.0)
                .center()
                .fill(if on { raised } else { rune::Color::TRANSPARENT })
                .hover(if on { raised } else { shell::soft(p) })
                .child(icon(what, 14.0).color(if on { p.text } else { p.muted }))
                .child(text(words).font(TextStyle::new(13.0, if on { 600.0 } else { 500.0 })).color(if on { p.text } else { p.muted }))
                .children(dot)
                .on_press(move |s: &mut Host| s.show_side(side)),
        );
    }
    Some(bar)
}

/// The menu of a space's heading in the list.
pub(crate) fn space_menu(s: &Host, m: Menu, space: &Group) -> Menu {
    let id = space.id.clone();
    let bots: Vec<String> = s.store.bots().iter().filter(|b| b.archived != Some(true) && b.group.as_deref() == Some(id.as_str())).map(|b| b.id.clone()).collect();
    let unread = bots.iter().any(|b| s.bot_unread(b));
    let mut m = m.label(space.name.clone()).item(
        crate::ui::item(t!("ui_mark_group_read"), &shell::MAIL_OPEN).disabled(!unread).on_select(move |s: &mut Host| {
            s.menu = None;
            s.mark_read(&bots);
        }),
    );
    if !s.space_candidates(&id).is_empty() {
        let i = id.clone();
        m = m.item(crate::ui::item(t!("spaces_pick_add"), &shell::PLUS).on_select(move |s: &mut Host| s.open_space_pick(i.clone())));
    }
    if s.manages() {
        let (i, n) = (id.clone(), space.name.clone());
        m = m
            .item(crate::ui::item(t!("ui_rename"), &shell::PENCIL).on_select_tx(move |s: &mut Host, tx: &mut Tx| {
                s.ask_name(t!("spaces_rename"), &n, NameFor::RenameGroup(i.clone()), tx)
            }))
            .item(crate::ui::item(t!("spaces_settings"), &shell::SETTINGS_2).on_select(|s: &mut Host| {
                s.menu = None;
                s.open_tab(crate::panels::Tab::Groups);
            }));
    }
    if s.in_space(space) {
        let (i, n) = (id.clone(), space.name.clone());
        m = m.separator().item(crate::ui::item(t!("spaces_leave"), &LOG_OUT).on_select(move |s: &mut Host| {
            s.menu = None;
            s.asking = Some(Ask::Yes { title: t!("spaces_leave").into(), words: t!("spaces_leave_words", name = n), yes: t!("spaces_leave"), then: YesFor::LeaveSpace(i.clone()) });
        }));
    }
    if s.manages() {
        let n = space.name.clone();
        m = m.separator().item(crate::ui::item(t!("ui_delete"), &shell::TRASH).danger(true).on_select(move |s: &mut Host| {
            s.menu = None;
            s.asking = Some(Ask::Yes { title: t!("spaces_delete_title").into(), words: t!("spaces_delete_words", name = n), yes: t!("ui_delete"), then: YesFor::DeleteGroup(id.clone()) });
        }));
    }
    m
}

fn kind_words(kind: Option<SpaceKind>) -> &'static str {
    match kind {
        Some(SpaceKind::Open) => t!("spaces_kind_open"),
        Some(SpaceKind::Closed) => t!("spaces_kind_closed"),
        _ => t!("spaces_kind_secret"),
    }
}

fn kind_hint(kind: SpaceKind) -> &'static str {
    match kind {
        SpaceKind::Open => t!("spaces_kind_hint_open"),
        SpaceKind::Closed => t!("spaces_kind_hint_closed"),
        _ => t!("spaces_kind_hint_secret"),
    }
}

/// A small choice button in a row of them; the chosen one is filled.
fn choice(p: &Pal, key: String, words: &str, on: bool, press: impl Fn(&mut Host) + 'static) -> El {
    button(p, &key, words, if on { Variant::Neutral } else { Variant::GhostMuted }, None, !on).on_press(press)
}

/// The spaces card of "Alanlar ve klasörler".
pub(crate) fn settings_card(s: &Host, p: &Pal) -> El {
    let manages = s.manages();
    let me = s.me.as_ref().map(|m| m.id.clone()).unwrap_or_default();
    let mut rows = Vec::new();
    if manages {
        rows.push(
            row().key("space-new").w_full().px(16.0).py(12.0).gap(8.0).center_y().child(text(t!("spaces_new_hint")).font(type_::LABEL).color(p.muted).grow(1.0).wrap()).child(
                button(p, "space-add", t!("spaces_add"), Variant::Neutral, None, true)
                    .on_press(|s: &mut Host, tx: &mut Tx| s.ask_name(t!("spaces_new"), "", NameFor::NewSpace, tx)),
            ),
        );
    }
    let spaces: Vec<&Group> = s.store.groups().iter().filter(|g| g.kind.is_some()).collect();
    for g in &spaces {
        let bots = s.store.bots().iter().filter(|b| b.archived != Some(true) && b.group.as_deref() == Some(g.id.as_str())).count();
        let member = g.members.contains(&me);
        let asked = g.requests.contains(&me);
        let mut hint = format!("{} · {} · {}", plural!("settings_bots_count", bots), plural!("spaces_people_count", g.members.len()), kind_words(g.kind));
        if asked {
            hint.push_str(" · ");
            hint.push_str(t!("spaces_asked"));
        }
        let id = g.id.clone();
        let (i, n) = (id.clone(), g.name.clone());
        let join = if member {
            button(p, &format!("space-leave-{id}"), t!("spaces_leave"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
                s.asking = Some(Ask::Yes { title: t!("spaces_leave").into(), words: t!("spaces_leave_words", name = n), yes: t!("spaces_leave"), then: YesFor::LeaveSpace(i.clone()) });
            })
        } else if asked {
            button(p, &format!("space-unask-{id}"), t!("spaces_take_back"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.leave_space(i.clone()))
        } else {
            let words = if g.kind == Some(SpaceKind::Closed) && !manages { t!("spaces_ask") } else { t!("spaces_join") };
            button(p, &format!("space-join-{id}"), words, Variant::Neutral, None, true).on_press(move |s: &mut Host| s.join_space(i.clone()))
        };
        let lead = icon(&shell::USERS, 16.0).color(p.muted);
        rows.push(item(p, &format!("space-{id}"), Some(lead), g.name.clone(), Some(hint), vec![join]));
        if manages {
            rows.push(space_settings(s, p, g));
        }
    }
    if spaces.is_empty() {
        rows.push(empty(p, "spaces-none", if manages { t!("spaces_none_manager") } else { t!("spaces_none") }));
    }
    card(p, "spaces", Some(t!("spaces_title")), Some(t!("spaces_hint").into()), rows)
}

/// What the owner or an admin changes of a space: who sees it, whether members change its bots, its people and the
/// requests to join it.
fn space_settings(s: &Host, p: &Pal, g: &Group) -> El {
    let id = g.id.clone();
    let mut out = rune::col().key(format!("space-settings-{id}")).w_full().px(16.0).pb(12.0).gap(10.0);
    // Who sees it.
    let mut kinds = row().key("kinds").gap(6.0).center_y().child(text(t!("spaces_kind")).font(type_::LABEL).color(p.muted).w(140.0));
    for kind in [SpaceKind::Open, SpaceKind::Closed, SpaceKind::Secret] {
        let i = id.clone();
        kinds = kinds.child(choice(p, format!("kind-{}", kind.as_str()), kind_words(Some(kind)), g.kind == Some(kind), move |s: &mut Host| s.set_space(i.clone(), Some(kind), None)));
    }
    out = out.child(kinds).child(text(kind_hint(g.kind.unwrap_or(SpaceKind::Secret))).font(type_::LABEL).color(p.faint).wrap());
    // What members may do.
    let edit = g.members_edit == Some(true);
    let i = id.clone();
    out = out.child(
        row()
            .key("members-edit")
            .gap(6.0)
            .center_y()
            .child(text(t!("spaces_members_edit")).font(type_::LABEL).color(p.muted).w(140.0))
            .child(choice(p, "edit-no".into(), t!("spaces_members_talk"), !edit, {
                let i = i.clone();
                move |s: &mut Host| s.set_space(i.clone(), None, Some(false))
            }))
            .child(choice(p, "edit-yes".into(), t!("spaces_members_change"), edit, move |s: &mut Host| s.set_space(i.clone(), None, Some(true)))),
    );
    // Its people, each with a way out, then those who may still be added.
    let mut people = row().key("members").gap(6.0).center_y().flex_wrap().child(text(t!("spaces_members")).font(type_::LABEL).color(p.muted).w(140.0));
    if g.members.is_empty() {
        people = people.child(text(t!("spaces_no_members")).font(type_::LABEL).color(p.faint));
    }
    for m in &g.members {
        let (i, who) = (id.clone(), m.clone());
        let left: Vec<String> = g.members.iter().filter(|x| *x != m).cloned().collect();
        people = people.child(
            row()
                .key(format!("member-{m}"))
                .gap(4.0)
                .center_y()
                .child(tag(p, "name", &s.person_name(m)))
                .child(
                    el().key("remove")
                        .role("button")
                        .label(t!("spaces_remove_member", name = s.person_name(&who)))
                        .w(20.0)
                        .h(20.0)
                        .radius(6.0)
                        .center()
                        .hover(shell::soft(p))
                        .child(icon(&shell::X, 12.0).color(p.muted))
                        .on_press(move |s: &mut Host| s.set_space_people(i.clone(), left.clone())),
                ),
        );
    }
    out = out.child(people);
    let others: Vec<&protocol::PersonInfo> = s.people.iter().filter(|x| !g.members.contains(&x.id)).collect();
    if !others.is_empty() {
        let mut add = row().key("add-member").gap(6.0).center_y().flex_wrap().child(text(t!("spaces_add_member")).font(type_::LABEL).color(p.muted).w(140.0));
        for x in others {
            let i = id.clone();
            let mut with = g.members.clone();
            with.push(x.id.clone());
            add = add.child(button(p, &format!("add-{}", x.id), &format!("+ {}", x.name), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.set_space_people(i.clone(), with.clone())));
        }
        out = out.child(add);
    }
    // Requests to join, oldest first.
    for r in &g.requests {
        let (a, d) = ((id.clone(), r.clone()), (id.clone(), r.clone()));
        out = out.child(
            row()
                .key(format!("request-{r}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(t!("spaces_request", name = s.person_name(r))).color(p.text).grow(1.0).wrap())
                .child(button(p, &format!("deny-{r}"), t!("spaces_deny"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.answer_request(d.0.clone(), d.1.clone(), false)))
                .child(button(p, &format!("allow-{r}"), t!("spaces_allow"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.answer_request(a.0.clone(), a.1.clone(), true))),
        );
    }
    out
}
