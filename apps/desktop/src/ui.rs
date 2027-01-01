//! What the screens draw alike, built once: the menus a right press opens, the boxes that ask for a name or a
//! yes, and the short note with an undo at the bottom of the window. They come from rune-kit in the app's own
//! colours and are laid on one top layer the window draws last, so every surface opens them the same way.

use std::cell::RefCell;
use std::collections::HashSet;

use protocol::Bot;
use rune::tok::type_;
use rune::{El, PointerPress, TextEdit, Tx, col, el, row, spacer, text_input};
use rune_kit::{Dialog, Kit, Menu, MenuEntry, MenuItem, Toast, ToastRegion};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::{Loaded, Screen};
use crate::text::{plural, t};
use crate::{Host, shell};

thread_local! {
    static LAYER: RefCell<Vec<El>> = const { RefCell::new(Vec::new()) };
}

/// How long a note with an undo stays.
const TOAST_MS: i64 = 10_000;

pub(crate) fn kit(p: &Pal) -> std::sync::Arc<Kit> {
    session_view::palette::kit(p)
}

/// `kit` for a switch between tabs. Its chosen side takes the colour of what is chosen: the kit draws it in the page's
/// own shade, which on the dark look is darker than the groove and reads as the side that is off. On the light look
/// the groove is a grey, as the white one is lost on the page.
pub(crate) fn tabs_kit(p: &Pal) -> std::sync::Arc<Kit> {
    let mut k = Kit::clone(&kit(p));
    k.c.bg_base = crate::shell::chosen(p);
    if !p.dark {
        k.c.layer_01 = p.layer3;
    }
    std::sync::Arc::new(k)
}

/// Builds onto the window's top layer.
pub(crate) fn mount(p: &Pal, f: impl FnOnce(&Kit, &mut Vec<El>)) {
    LAYER.with(|l| f(&kit(p), &mut l.borrow_mut()));
}

/// The open menu, box and note, after whatever the screens put on the top layer: the window's last children.
pub(crate) fn top(s: &Host, p: &Pal) -> Vec<El> {
    menu(s, p);
    crate::cards::form_menu(s, p);
    crate::palette::shortcuts(s, p);
    crate::skills::dialog(s, p);
    crate::chat_menu::log_dialog(s, p);
    crate::keys::dialog(s, p);
    crate::new_bot::dialog(s, p);
    crate::space_pick::dialog(s, p);
    // Last, so a box that asks over another box is the one in front.
    asking(s, p);
    crate::screen_leave::dialog(s, p);
    let mut out = LAYER.with(|l| std::mem::take(&mut *l.borrow_mut()));
    out.extend(toast(s, p));
    out
}

// ---------------------------------------------------------------------------------------------------------------
// State

/// What a right press opened a menu on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MenuFor {
    Bot(String),
    Group(String),
    /// The bot list's empty room.
    List,
    /// What the list's plus makes: a bot, a group chat or a folder.
    New,
}

#[derive(Clone, Debug)]
pub(crate) struct OpenMenu {
    pub(crate) on: MenuFor,
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// Whether its "Şuraya taşı" list is open.
    pub(crate) sub: bool,
}

impl OpenMenu {
    pub(crate) fn at(on: MenuFor, at: PointerPress) -> OpenMenu {
        OpenMenu { on, x: at.x, y: at.y, sub: false }
    }
}

/// What a name written in the box is for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NameFor {
    RenameBot(String),
    RenameGroup(String),
    /// A new folder, and the bot to move into it once it is made.
    NewFolder(Option<String>),
    /// A new folder for the bot page's place, made when the page is saved.
    PageFolder,
    /// A new team space.
    NewSpace,
    /// A new browser profile, for the bot page to pick.
    NewBrowserProfile,
    RenameBrowserProfile(String),
    /// A folder of a bot's library, in `parent` or at the top.
    NewLibraryFolder { bot: String, parent: Option<String> },
    RenameLibraryFolder { bot: String, folder: String },
    /// One account of a service, by its connection's id.
    RenameConnection(String),
}

/// What a yes in the box does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum YesFor {
    /// Delete a group chat for everyone (its owner), or leave it (a member).
    LeaveGroupChat(String),
    DeleteGroup(String),
    /// An archived bot, for good.
    DeleteBot(String),
    /// Move a bot into a space or out of one, which opens it to people or closes it to them.
    MoveBot(String, Option<String>),
    /// Leave a team space.
    LeaveSpace(String),
    /// Make one's own folder a team space.
    FolderToSpace(String),
    DeleteRoutine(String),
    /// A routine's outside address, made anew so the old one stops working.
    RenewWebhook(String),
    DropWebhook(String),
    /// Leave the routine page without saving.
    LeaveRoutine,
    /// Leave the bot page without saving.
    LeaveBot,
    DeleteProvider(String),
    /// A Claude account of the server's, by id.
    DeleteAiAccount(String),
    /// Sign a server CLI out of its subscription, by the subscription's id.
    SignOutSubscription(String),
    DeleteBrowserProfile(String),
    /// What the site of this address keeps in the bot's browser.
    ForgetSite(String),
    DeleteConnection(String),
    DeleteVaultKey(String),
    DeleteVaultLogin(String),
    DeleteServerVault(protocol::VaultKind, String),
    DeleteBotWebhook(String),
    RemoveGithubRepo(String),
    /// Its address, or with true its secret.
    RenewBotWebhook(String, bool),
    DeleteVaultContact(String),
    DeleteVaultCard(String),
    DeleteVaultApi(String),
    DeleteVaultManager(String),
    RemovePhone(String),
    DeleteSkill(String, String),
    ChangeSharedSkill(protocol::SkillLayer, String, crate::skills::shared::Change),
    /// Every skill of a bot, by their names.
    DeleteSkills(String, Vec<String>),
    /// A folder of a bot's library, by bot and folder.
    DeleteLibraryFolder(String, String),
    /// A bot's chats but the one written in last.
    DeleteOtherChats(String),
    /// Stop the work a waiting message waits behind, to have the message read now.
    SendNow(String),
    DeleteTask(String),
    DeleteMeeting(String),
    DeleteTable(String),
    DeleteApp(String),
    /// A bot's computer and the files in it, by the bot's id.
    ResetComputer(String),
    /// A saved server, by id: this app forgets it and its key.
    ForgetServer(String),
    /// Take someone off the server, by their id.
    RemovePerson(String),
    /// Make a person an admin, or a member again.
    SetPersonRole(String, protocol::account::Role),
    DisconnectChatApp(crate::chatapps::App),
    DisconnectTelegram,
    /// Quit and open the downloaded version of the app.
    RestartForUpdate,
    /// Restart into the update once no bot is at work.
    RestartWhenIdle,
    /// Starts this computer's server again, so it encrypts or decrypts its database.
    RestartForSeal,
    /// A message, by id.
    DeleteMessage(String),
    /// The person's message `.1` of chat `.0` and all after it; its words come back to the composer.
    Rewind(String, String),
    /// A chat's bot starts over; its messages stay.
    StartChatOver(String),
    /// Chat `.1` of bot `.0`.
    DeleteChat(String, String),
    /// One of the person's WhatsApp accounts, by id: its device off the phone and the account forgotten.
    UnlinkWhatsApp(String),
    /// The model or effort picked for all the person's bots.
    GiveBotsAModel,
}

pub(crate) enum Ask {
    Name { title: &'static str, edit: TextEdit, then: NameFor },
    Yes { title: String, words: String, yes: &'static str, then: YesFor },
    /// What changed since the version the person last opened.
    WhatsNew(crate::whats_new::Notes),
    /// The code a connection is signed in with, while the person enters it at the service.
    Code(crate::connect_code::CodeBox),
    /// A code of the authenticator app, its setup, or what is shown once after it.
    Factor(Box<crate::second_factor::Window>),
    /// The report of a problem or a failed answer, before it goes.
    Report(protocol::TurnReport),
}

/// What the note's "Geri al" puts back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Undo {
    Unarchive(String),
    /// A chat's place in the list, as it was.
    Chat(String, protocol::EditChat),
    /// The routines "Pause all" switched off.
    Routines(Vec<String>),
    /// A ready routine switched on from a service's page.
    DeleteRoutine(String),
}

pub(crate) struct Note {
    pub(crate) words: String,
    /// A line under the words, saying what follows from them.
    pub(crate) detail: Option<String>,
    pub(crate) undo: Option<Undo>,
    pub(crate) until: i64,
}

// ---------------------------------------------------------------------------------------------------------------
// What the menus do

impl Host {
    pub(crate) fn can_change(&self, bot: &Bot) -> bool {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        bot.owner.as_deref().is_none_or(|o| Some(o) == me)
    }

    /// Runs a change asked for from a menu or box; a failure becomes the note at the bottom.
    pub(crate) fn act(&self, work: impl std::future::Future<Output = anyhow::Result<Loaded>> + Send + 'static) {
        self.spawn(async move {
            Some(crate::Incoming::Panel(match work.await {
                Ok(loaded) => loaded,
                Err(e) => Loaded::Failed(t!("ui_failed", error = format!("{e:#}"))),
            }))
        });
    }

    pub(crate) fn say(&mut self, words: impl Into<String>, undo: Option<Undo>) {
        self.toast = Some(Note { words: words.into(), detail: None, undo, until: self.now_ms + TOAST_MS });
    }

    /// Pauses or resumes a bot from the list.
    pub(crate) fn pause_from_list(&mut self, id: String, paused: bool) {
        self.menu = None;
        let api = self.api.clone();
        let change = protocol::UpdateBot { paused: Some(paused), ..Default::default() };
        self.act(async move { Ok(Loaded::Paused(api.update_bot(&id, &change).await?)) });
    }

    /// A bot's other chats deleted: the list forgets them, and a chat of them that was open gives way to the one
    /// that stays.
    pub(crate) fn chats_deleted(&mut self, bot: String, chats: Vec<String>) {
        let open = self.chat.as_ref().is_some_and(|c| chats.contains(c));
        let count = chats.len();
        self.forget_chats(&chats);
        self.store.apply(protocol::ServerMsg::ChatsDeleted { rev: 0, person: String::new(), chats });
        if open {
            self.open_after_delete(&bot);
        }
        self.say(if count == 0 { t!("ui_no_other_chats").to_owned() } else { plural!("ui_chats_deleted", count) }, None);
    }

    /// A bot paused or resumed: the list shows it, and a note says what that means.
    pub(crate) fn paused_from_list(&mut self, bot: Bot) {
        let (name, paused) = (bot.name.clone(), bot.paused == Some(true));
        self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot });
        let (words, detail) = if paused {
            (t!("ui_paused", name = name), Some(t!("ui_paused_detail").to_owned()))
        } else {
            (t!("ui_resumed", name = name), None)
        };
        self.toast = Some(Note { words, detail, undo: None, until: self.now_ms + TOAST_MS });
    }

    pub(crate) fn ask_name(&mut self, title: &'static str, now: &str, then: NameFor, tx: &mut Tx) {
        self.menu = None;
        self.asking = Some(Ask::Name { title, edit: TextEdit::new(now), then });
        tx.focus("name-dialog-input", false);
    }

    /// Writes a bot's change and takes the server's answer into the list.
    fn change_bot(&self, id: String, change: protocol::UpdateBot) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&id, &change).await?)) });
    }

    pub(crate) fn move_to(&mut self, id: String, group: Option<String>) {
        self.menu = None;
        // An empty id takes the bot out of its folder.
        let change = protocol::UpdateBot { group: Some(group.unwrap_or_default()), ..Default::default() };
        self.change_bot(id, change);
    }

    fn archive_from_list(&mut self, id: String) {
        self.menu = None;
        let api = self.api.clone();
        let change = protocol::UpdateBot { archived: Some(true), ..Default::default() };
        self.act(async move { Ok(Loaded::ArchivedFromList(api.update_bot(&id, &change).await?)) });
    }

    /// An archived bot leaves the list with a note that brings it back.
    pub(crate) fn archived_from_list(&mut self, bot: Bot) {
        let (id, name) = (bot.id.clone(), bot.name.clone());
        let open = self.open_bot_id() == Some(id.as_str());
        self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot });
        if open || self.screen == Screen::Bot(id.clone()) {
            if let Some(next) = self.store.bots().iter().find(|b| b.archived != Some(true)).map(|b| b.id.clone()) {
                self.open_bot_chat(&next);
            } else {
                self.chat = None;
                self.screen = Screen::Chat;
            }
        }
        self.say(t!("ui_archived", name = name), Some(Undo::Unarchive(id)));
    }

    fn undo(&mut self, undo: Undo) {
        self.toast = None;
        match undo {
            Undo::Unarchive(id) => {
                let change = protocol::UpdateBot { archived: Some(false), ..Default::default() };
                self.change_bot(id, change);
            }
            Undo::Chat(id, change) => self.place_chat(id, change, None, None),
            Undo::Routines(ids) => self.resume_routines(ids),
            Undo::DeleteRoutine(id) => self.delete_starter(id),
        }
    }

    /// The chats a bot wrote in since they were looked at, or that were marked so.
    fn unread_chats(&self, bot: &str) -> Vec<String> {
        self.chats_of(bot).into_iter().filter(|c| self.unread(&c.id)).map(|c| c.id.clone()).collect()
    }

    pub(crate) fn mark_read(&mut self, bots: &[String]) {
        self.menu = None;
        for bot in bots {
            for chat in self.chats_of(bot).into_iter().map(|c| c.id.clone()).collect::<Vec<_>>() {
                self.marked_unread.remove(&chat);
                self.tell_read(&chat);
                let last = self.store.messages(&chat).last().map_or(0, |m| m.created_at);
                let seen = self.reads.seen.entry(chat).or_insert(0);
                *seen = (*seen).max(last.max(self.now_ms));
            }
        }
    }

    /// The bot's main chat shows as unread until it is opened again.
    fn mark_unread(&mut self, bot: &str) {
        self.menu = None;
        let chats = self.chats_of(bot);
        let main = chats.iter().find(|c| c.routine.is_none() && c.task.is_none() && c.from_bot.is_none()).or(chats.first());
        if let Some(chat) = main.map(|c| c.id.clone()) {
            self.marked_unread.insert(chat);
        }
    }

    fn bots_in(&self, group: Option<&str>) -> Vec<String> {
        self.store
            .bots()
            .iter()
            .filter(|b| b.archived != Some(true) && b.group.as_deref() == group)
            .map(|b| b.id.clone())
            .collect()
    }

    /// Swaps a folder with the one beside it in the list.
    fn move_group(&mut self, id: String, by: isize) {
        self.menu = None;
        let groups = self.store.groups();
        let Some(at) = groups.iter().position(|g| g.id == id) else { return };
        let Some(other) = at.checked_add_signed(by).and_then(|i| groups.get(i)) else { return };
        let Some(this) = groups.get(at) else { return };
        let (a, b) = (this.clone(), other.clone());
        let api = self.api.clone();
        // Equal positions would keep their order; the moved one takes the other's place and gives its own.
        let (pa, pb) =
            if a.position == b.position { (b.position + by as i64, a.position) } else { (b.position, a.position) };
        self.act(async move {
            let one = protocol::EditGroup { position: Some(pa), ..Default::default() };
            let two = protocol::EditGroup { position: Some(pb), ..Default::default() };
            Ok(Loaded::Groups(vec![api.edit_group(&a.id, &one).await?, api.edit_group(&b.id, &two).await?]))
        });
    }

    /// The name box's answer.
    fn name_given(&mut self) {
        let Some(Ask::Name { edit, then, .. }) = self.asking.take() else { return };
        let name = edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let api = self.api.clone();
        match then {
            NameFor::RenameBot(id) => {
                self.change_bot(id, protocol::UpdateBot { name: Some(name), ..Default::default() });
            }
            NameFor::RenameGroup(id) => self.act(async move {
                let group = api.edit_group(&id, &protocol::EditGroup { name: Some(name), ..Default::default() }).await?;
                Ok(Loaded::Groups(vec![group]))
            }),
            NameFor::NewSpace => self.new_space(name),
            NameFor::NewBrowserProfile => self.new_browser_profile(name),
            NameFor::RenameBrowserProfile(id) => self.rename_browser_profile(id, name),
            NameFor::NewLibraryFolder { bot, parent } => {
                self.change_library_folders(bot, protocol::LibraryFolderChange::Create { name, parent, items: Vec::new() });
            }
            NameFor::RenameLibraryFolder { bot, folder } => {
                self.change_library_folders(bot, protocol::LibraryFolderChange::Rename { folder, name });
            }
            NameFor::RenameConnection(id) => self.rename_connection(id, name),
            NameFor::PageFolder => {
                self.bot_panel.new_group = TextEdit::new(&name);
                self.bot_panel.group = None;
            }
            NameFor::NewFolder(bot) => self.act(async move {
                let group = api.new_group(&name).await?;
                let moved = match bot {
                    Some(bot) => {
                        let change = protocol::UpdateBot { group: Some(group.id.clone()), ..Default::default() };
                        Some(api.update_bot(&bot, &change).await?)
                    }
                    None => None,
                };
                Ok(Loaded::Folder(group, moved))
            }),
        }
    }

    pub(crate) fn yes_given(&mut self) {
        let Some(Ask::Yes { then, .. }) = self.asking.take() else { return };
        let api = self.api.clone();
        match then {
            YesFor::MoveBot(bot, to) => self.move_to(bot, to),
            YesFor::LeaveSpace(id) => self.leave_space(id),
            YesFor::FolderToSpace(id) => self.folder_to_space(id),
            YesFor::DeleteGroup(id) => self.act(async move {
                api.delete_group(&id).await?;
                Ok(Loaded::GroupGone(id))
            }),
            YesFor::DeleteBot(id) => self.delete_bot(id),
            YesFor::DeleteRoutine(id) => self.act(async move {
                api.delete_routine(&id).await?;
                Ok(Loaded::RoutineGone(id))
            }),
            YesFor::LeaveGroupChat(chat) => self.act(async move {
                api.delete_group_chat(&chat).await?;
                Ok(Loaded::Done)
            }),
            YesFor::RenewWebhook(id) => self.new_webhook(id),
            YesFor::DropWebhook(id) => self.drop_webhook(id),
            YesFor::LeaveRoutine => self.left_routine(),
            YesFor::LeaveBot => self.left_page(),
            YesFor::DeleteProvider(id) => self.delete_provider(id),
            YesFor::DeleteAiAccount(id) => self.delete_ai_account(id),
            YesFor::SignOutSubscription(id) => self.sign_out_subscription(id),
            YesFor::DeleteBrowserProfile(id) => self.delete_browser_profile(id),
            YesFor::ForgetSite(address) => self.forget_site(address),
            YesFor::DeleteConnection(id) => self.delete_connection(id),
            YesFor::GiveBotsAModel => self.give_bots_a_model(),
            YesFor::UnlinkWhatsApp(link) => self.unlink_whatsapp(link),
            YesFor::DeleteVaultKey(id) => self.delete_vault_key(id),
            YesFor::DeleteVaultLogin(id) => self.delete_vault_login(id),
            YesFor::DeleteServerVault(kind, id) => self.delete_server_vault(kind, id),
            YesFor::RemoveGithubRepo(id) => self.remove_github(id),
            YesFor::DeleteBotWebhook(id) => self.delete_bot_webhook(id),
            YesFor::RenewBotWebhook(id, secret) => self.renew_bot_webhook(id, secret),
            YesFor::DeleteVaultContact(id) => self.delete_vault_contact(id),
            YesFor::DeleteVaultCard(id) => self.delete_vault_card(id),
            YesFor::DeleteVaultApi(id) => self.delete_vault_api(id),
            YesFor::DeleteVaultManager(id) => self.delete_vault_manager(id),
            YesFor::RemovePhone(id) => self.remove_phone(id),
            YesFor::ChangeSharedSkill(layer, name, change) => self.change_shared_skill(layer, name, change),
            YesFor::DeleteSkill(bot, name) => self.delete_skill(bot, name),
            YesFor::DeleteSkills(bot, names) => self.delete_skills(bot, names),
            YesFor::DeleteLibraryFolder(bot, folder) => self.change_library_folders(bot, protocol::LibraryFolderChange::Delete { folder }),
            YesFor::DeleteOtherChats(bot) => self.act(async move {
                let deleted = api.delete_other_chats(&bot).await?;
                Ok(Loaded::ChatsDeleted(bot, deleted.chats))
            }),
            YesFor::DeleteTask(id) => self.task_deleted(id),
            YesFor::StartChatOver(chat) => self.start_chat_over(chat),
            YesFor::DeleteChat(bot, chat) => self.delete_chat(bot, chat),
            YesFor::DeleteMeeting(id) => self.meeting_deleted(id),
            YesFor::DeleteTable(id) => self.table_deleted(id),
            YesFor::DeleteApp(id) => self.app_deleted(id),
            YesFor::ResetComputer(bot) => {
                self.act(async move {
                    api.reset_computer(&bot).await?;
                    Ok(Loaded::Said(t!("ui_computer_reset").into()))
                });
            }
            YesFor::ForgetServer(id) => self.forget_server(&id),
            YesFor::RemovePerson(person) => self.remove_person(person),
            YesFor::SetPersonRole(person, role) => self.set_person_role(person, role),
            YesFor::DisconnectChatApp(app) => self.disconnect_chat_app(app),
            YesFor::DisconnectTelegram => self.disconnect_telegram(),
            YesFor::RestartForUpdate => self.restart_for_update(),
            YesFor::RestartWhenIdle => {
                self.updates.when_idle = true;
                self.restart_if_idle();
            }
            YesFor::RestartForSeal => self.restart_for_seal(),
            YesFor::DeleteMessage(id) => self.act(async move {
                api.delete_message(&id).await?;
                Ok(Loaded::Done)
            }),
            YesFor::SendNow(id) => self.send_now(id),
            YesFor::Rewind(chat, id) => self.act(async move {
                let back = api.rewind(&id).await?;
                Ok(Loaded::RewoundFiles(chat, back.text, back.files, back.routines))
            }),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Menus

pub(crate) fn item(label: &str, what: &'static rune::Icon) -> MenuItem {
    MenuItem::new(label.to_owned()).icon(what)
}

fn menu(s: &Host, p: &Pal) {
    let Some(open) = &s.menu else { return };
    let base =
        Menu::new("list-menu").at(open.x, open.y).open(true).min_width(220.0).on_close(|s: &mut Host| s.menu = None);
    let built = match &open.on {
        MenuFor::Bot(id) => s.store.bots().iter().find(|b| &b.id == id).map(|b| bot_menu(s, base, b, open.sub)),
        MenuFor::Group(id) => s.store.groups().iter().position(|g| &g.id == id).map(|at| group_menu(s, base, at)),
        MenuFor::List => Some(list_menu(s, base)),
        MenuFor::New => Some(new_items(s, base)),
    };
    if let Some(m) = built {
        mount(p, |k, layer| {
            let _ = m.build(k, layer);
        });
    }
}

fn bot_menu(s: &Host, m: Menu, bot: &Bot, sub: bool) -> Menu {
    let id = bot.id.clone();
    let mine = s.can_change(bot);
    let mut m = m.label(bot.name.clone());
    let i = id.clone();
    // The assistant stays where it is: neither unpinned, moved nor archived.
    let stays = bot.assistant;
    m = if stays {
        m
    } else if s.is_pinned(&id) {
        m.item(item(t!("ui_unpin"), &shell::PIN_OFF).on_select(move |s: &mut Host| s.toggle_pin(i.clone())))
    } else {
        m.item(item(t!("ui_pin"), &shell::PIN).on_select(move |s: &mut Host| s.toggle_pin(i.clone())))
    };
    // Where the bot may go: the person's own list and folders for their own bot, and the spaces they may put it in.
    let here = s.section_of(bot);
    let mut places = Vec::new();
    if mine && !stays {
        let i = id.clone();
        let on = here == crate::places::PRIVATE;
        places.push(MenuEntry::item(MenuItem::new(t!("ui_private")).checked(on).disabled(on).on_select(move |s: &mut Host| s.ask_move(i.clone(), None))));
    }
    for g in s.store.groups().iter().filter(|g| s.may_move_to(bot, &g.id)) {
        let (i, to) = (id.clone(), g.id.clone());
        let on = here == g.id;
        let mark = if g.kind.is_some() { &shell::USERS } else { &shell::FOLDER };
        places.push(MenuEntry::item(
            MenuItem::new(g.name.clone()).icon(mark).checked(on).disabled(on).on_select(move |s: &mut Host| s.ask_move(i.clone(), Some(to.clone()))),
        ));
    }
    if mine && !stays {
        places.push(MenuEntry::Separator);
        let i = id.clone();
        places.push(MenuEntry::item(item(t!("ui_new_folder_ellipsis"), &shell::FOLDER_PLUS).on_select_tx(
            move |s: &mut Host, tx: &mut Tx| s.ask_name(t!("ui_new_folder"), "", NameFor::NewFolder(Some(i.clone())), tx),
        )));
    }
    if places.len() > 1 || (places.len() == 1 && !mine) {
        m = m.item(item(t!("ui_move_to"), &shell::FOLDER_INPUT).submenu(places, sub).on_submenu(|s: &mut Host, open: bool| {
            if let Some(m) = &mut s.menu {
                m.sub = open;
            }
        }));
    }
    if !stays {
        m = m.separator();
    }
    let i = id.clone();
    m = m.item(item(t!("ui_new_chat"), &shell::MESSAGE_SQUARE_PLUS).on_select(move |s: &mut Host| {
        s.menu = None;
        s.open_chat(i.clone());
    }));
    if mine {
        let (i, name) = (id.clone(), bot.name.clone());
        m = m.item(item(t!("ui_rename_bot"), &shell::PENCIL).on_select_tx(move |s: &mut Host, tx: &mut Tx| {
            s.ask_name(t!("ui_rename_bot"), &name, NameFor::RenameBot(i.clone()), tx)
        }));
    }
    let (i, name) = (id.clone(), bot.name.clone());
    m = m.item(item(t!("ui_delete_other_chats_ellipsis"), &shell::TRASH).on_select(move |s: &mut Host| {
        s.menu = None;
        s.asking = Some(Ask::Yes {
            title: t!("ui_delete_other_chats").into(),
            words: t!("ui_delete_other_chats_words", name = name),
            yes: t!("ui_delete"),
            then: YesFor::DeleteOtherChats(i.clone()),
        });
    }));
    let i = id.clone();
    m = if s.unread_chats(&id).is_empty() {
        m.item(item(t!("ui_mark_unread"), &shell::CIRCLE_DOT).on_select(move |s: &mut Host| s.mark_unread(&i)))
    } else {
        m.item(
            item(t!("ui_mark_read"), &shell::MAIL_OPEN).on_select(move |s: &mut Host| s.mark_read(&[i.clone()])),
        )
    };
    let i = id.clone();
    m = if s.is_muted(&id) {
        m.item(item(t!("ui_unmute"), &shell::BELL).on_select(move |s: &mut Host| {
            s.menu = None;
            s.set_mute(i.clone(), false);
        }))
    } else {
        m.item(item(t!("ui_mute"), &shell::BELL_OFF).on_select(move |s: &mut Host| {
            s.menu = None;
            s.set_mute(i.clone(), true);
        }))
    };
    let i = id.clone();
    m = m.item(item(t!("ui_bot_settings"), &shell::SETTINGS_2).on_select(move |s: &mut Host| {
        s.menu = None;
        s.open_bot(&i);
    }));
    for (to, name) in crate::servers::linked::names(s, &id) {
        let i = id.clone();
        m = m.item(item(&t!("linked_open_on", server = name), &shell::SERVER).on_select(move |s: &mut Host| s.open_bot_on(&i, to.clone())));
    }
    if mine {
        let i = id.clone();
        m = if bot.paused == Some(true) {
            m.item(item(t!("ui_resume"), &shell::PLAY).on_select(move |s: &mut Host| s.pause_from_list(i.clone(), false)))
        } else {
            m.item(item(t!("ui_pause"), &shell::PAUSE).on_select(move |s: &mut Host| s.pause_from_list(i.clone(), true)))
        };
        if !stays {
            let i = id.clone();
            m = m.separator().item(
                item(t!("ui_archive"), &shell::ARCHIVE).danger(true).on_select(move |s: &mut Host| s.archive_from_list(i.clone())),
            );
        }
    }
    m
}

fn group_menu(s: &Host, m: Menu, at: usize) -> Menu {
    let groups = s.store.groups();
    let Some(g) = groups.get(at) else { return m };
    if g.kind.is_some() {
        return crate::spaces::space_menu(s, m, g);
    }
    let (id, name) = (g.id.clone(), g.name.clone());
    let bots = s.bots_in(Some(&id));
    let unread = bots.iter().any(|b| !s.unread_chats(b).is_empty());
    let (i, n) = (id.clone(), name.clone());
    let mut m = m.label(name.clone()).item(item(t!("ui_rename"), &shell::PENCIL).on_select_tx(
        move |s: &mut Host, tx: &mut Tx| s.ask_name(t!("ui_rename_group"), &n, NameFor::RenameGroup(i.clone()), tx),
    ));
    m = m.item(
        item(t!("ui_mark_group_read"), &shell::MAIL_OPEN)
            .disabled(!unread)
            .on_select(move |s: &mut Host| s.mark_read(&bots)),
    );
    if s.manages() {
        let i = id.clone();
        m = m.item(item(t!("spaces_convert"), &shell::USERS).on_select(move |s: &mut Host| s.ask_folder_to_space(i.clone())));
    }
    let (up, down) = (id.clone(), id.clone());
    m = m
        .item(
            item(t!("ui_move_up"), &shell::ARROW_UP)
                .disabled(at == 0)
                .on_select(move |s: &mut Host| s.move_group(up.clone(), -1)),
        )
        .item(
            item(t!("ui_move_down"), &shell::ARROW_DOWN)
                .disabled(at + 1 >= groups.len())
                .on_select(move |s: &mut Host| s.move_group(down.clone(), 1)),
        );
    m.separator().item(item(t!("ui_delete"), &shell::TRASH).danger(true).on_select(move |s: &mut Host| {
        s.menu = None;
        s.asking = Some(Ask::Yes {
            title: t!("ui_delete_folder").into(),
            words: t!("ui_delete_folder_words", name = name),
            yes: t!("ui_delete"),
            then: YesFor::DeleteGroup(id.clone()),
        });
    }))
}

/// A bot, a group chat with several bots, a folder to keep bots in, or for the owner and the admins a team space.
fn new_items(s: &Host, m: Menu) -> Menu {
    let m = m.item(item(t!("ui_new_bot"), &shell::PLUS).on_select_tx(|s: &mut Host, tx: &mut Tx| {
        s.open_new_bot_box(tx);
    }))
    .item(item(t!("ui_new_group_chat"), &shell::USERS).on_select_tx(|s: &mut Host, tx: &mut Tx| {
        s.menu = None;
        s.open_group_form(None);
        tx.focus("group-title-input", false);
    }))
    .item(
        item(t!("ui_new_folder"), &shell::FOLDER_PLUS)
            .on_select_tx(|s: &mut Host, tx: &mut Tx| s.ask_name(t!("ui_new_folder"), "", NameFor::NewFolder(None), tx)),
    );
    if !s.manages() {
        return m;
    }
    m.item(
        item(t!("spaces_new"), &shell::USERS)
            .on_select_tx(|s: &mut Host, tx: &mut Tx| s.ask_name(t!("spaces_new"), "", NameFor::NewSpace, tx)),
    )
}

fn list_menu(s: &Host, m: Menu) -> Menu {
    let bots: Vec<String> = s.store.bots().iter().filter(|b| b.archived != Some(true)).map(|b| b.id.clone()).collect();
    let unread = bots.iter().any(|b| !s.unread_chats(b).is_empty());
    let m = if s.is_guest() { m } else { new_items(s, m).separator() };
    m.item(
        item(t!("ui_mark_all_read"), &shell::MAIL_OPEN)
            .disabled(!unread)
            .on_select(move |s: &mut Host| s.mark_read(&bots)),
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Boxes

fn asking(s: &Host, p: &Pal) {
    let Some(ask) = &s.asking else { return };
    let close = |s: &mut Host| s.asking = None;
    let dialog = match ask {
        Ask::Name { title, edit, .. } => {
            let ready = !edit.text.trim().is_empty();
            let input = text_input(edit, type_::BODY)
                .key("name-dialog-input")
                .label((*title).to_owned())
                .single_line()
                .color(p.text)
                .placeholder(t!("ui_name"), p.faint)
                .max_len(60)
                .on_edit(|s: &mut Host| match &mut s.asking {
                    Some(Ask::Name { edit, .. }) => edit,
                    _ => &mut s.stray_edit,
                })
                .on_submit(|s: &mut Host, _| s.name_given())
                .grow(1.0);
            let field = el()
                .key("name-dialog-box")
                .w_full()
                .px(12.0)
                .py(9.0)
                .radius(12.0)
                .fill(p.layer1)
                .border(1.0, p.border)
                .child(input);
            let footer = row()
                .key("name-dialog-actions")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "name-dialog-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(close))
                .child(
                    button(p, "name-dialog-save", t!("ui_save"), Variant::Submit, None, ready)
                        .on_press(|s: &mut Host| s.name_given()),
                );
            Dialog::new("name-dialog", *title)
                .open(true)
                .fit()
                .width(384.0)
                .close_button(false)
                .on_close(close)
                .child(col().key("name-dialog-body").w_full().px(20.0).pb(20.0).gap(16.0).child(field).child(footer))
        }
        Ask::WhatsNew(notes) => crate::whats_new::dialog(p, notes),
        Ask::Code(code) => crate::connect_code::dialog(p, code),
        Ask::Factor(window) => crate::second_factor::dialog(p, window),
        Ask::Report(report) => crate::problem_report::dialog(p, report),
        Ask::Yes { title, words, yes, .. } => {
            let footer = row()
                .key("yes-dialog-actions")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "yes-dialog-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(close))
                .child(
                    button(p, "yes-dialog-yes", yes, Variant::Submit, None, true)
                        .on_press(|s: &mut Host| s.yes_given()),
                );
            Dialog::new("yes-dialog", title.clone())
                .open(true)
                .fit()
                .width(420.0)
                .close_button(false)
                .description(words.clone())
                .on_close(close)
                .child(col().key("yes-dialog-body").w_full().px(20.0).pb(20.0).child(footer))
        }
    };
    mount(p, |k, layer| dialog.build(k, layer));
}

// ---------------------------------------------------------------------------------------------------------------
// The note

fn toast(s: &Host, p: &Pal) -> Option<El> {
    let note = s.toast.as_ref().filter(|n| n.until > s.now_ms)?;
    let k = &kit(p);
    let mut t = Toast::new("toast", note.words.clone()).on_close(|s: &mut Host| s.toast = None);
    if let Some(detail) = &note.detail {
        t = t.description(detail.clone());
    }
    if let Some(undo) = note.undo.clone() {
        t = t.action(k, t!("ui_undo"), true, move |s: &mut Host, _: &mut Tx| s.undo(undo.clone()));
    }
    Some(ToastRegion::new().toast(t.build(k)).build(k))
}

/// `--open menu:bot:<name>`, `menu:bot-move:<name>`, `menu:group:<name>`, `menu:list`, `search:<words>`,
/// `unread`, `name:<bot>`, `delete:<folder>`, `space-pick:<space>`, `whats-new:<version>` and `toast:<bot>`: a surface opened
/// at start, for headless checks.
pub(crate) fn open_for_snapshot(s: &mut Host, what: &str) {
    let bot = |s: &Host, name: &str| s.store.bots().iter().find(|b| b.name == name).map(|b| b.id.clone());
    let group = |s: &Host, name: &str| s.store.groups().iter().find(|g| g.name == name).map(|g| g.id.clone());
    let at = PointerPress { x: 120.0, y: 160.0 };
    let (kind, arg) = what.split_once(':').unwrap_or((what, ""));
    match kind {
        "menu" => {
            let (on, name) = arg.split_once(':').unwrap_or((arg, ""));
            let target = match on {
                "bot" | "bot-move" => bot(s, name).map(MenuFor::Bot),
                "group" => group(s, name).map(MenuFor::Group),
                _ => Some(MenuFor::List),
            };
            s.menu = target.map(|t| OpenMenu { sub: on == "bot-move", ..OpenMenu::at(t, at) });
        }
        // `server:here` or `server:<name>` moves to that server; the capture waits for its window.
        "whats-new" => s.whats_new_since(arg),
        // `problem:<id>`: Settings › Problems with that line open.
        "problem" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Problems);
            s.settings.problems.open = arg.parse().ok();
        }
        "server" => {
            let to = match arg {
                "here" => Some(crate::servers::Open::Here),
                name => s.servers.remotes.iter().find(|r| r.name == name).map(|r| crate::servers::Open::Remote(r.id.clone())),
            };
            if let Some(to) = to {
                s.open_server(to);
            }
        }
        // `server-add:<address or pairing link>` fills the add form and sends it; the capture waits for the answer.
        "server-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Connection);
            s.open_server_form();
            s.settings.server_address = TextEdit::new(arg);
            s.add_server();
        }
        // `connection-add:gmail`, `connection-add:<address>` or `key-add` opens that form, filled in where it can be.
        "connection-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Connections);
            if arg == "gmail" {
                s.settings.connect.adding = crate::connect::Adding::Gmail;
            } else {
                s.settings.connect.adding = crate::connect::Adding::Address;
                s.settings.connect.url = TextEdit::new(arg);
            }
        }
        "key-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            crate::vault_keys::open_form(s, None);
        }
        // `link:<address>` is opened as a link from outside the app would be.
        "link" => s.open_outside_link(arg),
        // `import` opens Settings › Import; with a path, that backup is the one chosen, or that export (a .zip) is read.
        "import" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Import);
            if arg.ends_with(".zip") {
                s.read_transfer(arg.into());
            } else if !arg.is_empty() {
                s.settings.import.file = Some(arg.into());
            }
        }
        // `login-import:<file>` opens the vault's import with that passwords file read.
        "login-import" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            s.settings.connect.logins.import = Some(Default::default());
            if !arg.is_empty() {
                s.read_vault_import(arg.into());
            }
        }
        "manager-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            crate::vault_managers::open_form(s);
        }
        "api-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            crate::vault_apis::open_form(s);
        }
        "card-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            crate::vault_payment::open_form(s, None);
        }
        "contact-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            crate::vault_contacts::open_form(s, None);
        }
        "login-add" => {
            s.open_settings();
            s.open_tab(crate::panels::Tab::Vault);
            crate::vault_logins::open_form(s, None);
        }
        "discover" => crate::discover::open_for_snapshot(s, arg),
        "goal" => s.open_goal_form(),
        "search" => s.bot_search = Some(TextEdit::new(arg)),
        "unread" => s.only_unread = true,
        "shortcuts" => s.shortcuts_open = true,
        "skills" => s.open_skills(),
        "skill-new" => {
            s.skills_open = true;
            s.skill_form = Some(Default::default());
        }
        "palette" => {
            s.toggle_finder();
            s.finder = TextEdit::new(arg);
            s.finder.focused = true;
        }
        "name" => {
            if let Some(id) = bot(s, arg) {
                s.asking = Some(Ask::Name {
                    title: t!("ui_rename_bot"),
                    edit: TextEdit::new(arg),
                    then: NameFor::RenameBot(id),
                });
            }
        }
        "delete" => {
            if let Some(id) = group(s, arg) {
                s.asking = Some(Ask::Yes {
                    title: t!("ui_delete_folder").into(),
                    words: t!("ui_delete_folder_words", name = arg),
                    yes: t!("ui_delete"),
                    then: YesFor::DeleteGroup(id),
                });
            }
        }
        "space-pick" => {
            if let Some(id) = group(s, arg) {
                s.open_space_pick(id);
            }
        }
        "toast" => {
            if let Some(id) = bot(s, arg) {
                s.say(t!("ui_archived", name = arg), Some(Undo::Unarchive(id)));
            }
        }
        _ => {}
    }
}

/// The ids of chats a person marked unread, kept until they are opened.
pub(crate) type Marked = HashSet<String>;
