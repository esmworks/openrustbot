//! Settings › Kişiler: what the owner does with someone on the server. An invite for someone without an account, such
//! as a person brought from a backup of the earlier app: one from the account's own page would make a new, empty
//! person when accepted, while this one names the person, so they keep their bots and chats. And taking someone off
//! the server, after asking, with what is theirs kept.

use crate::Host;
use crate::panels::{self, Loaded};
use crate::text::t;
use protocol::PersonInfo;
use protocol::account::{NewInvite, Role};
use rune::{El, TextEdit, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Form {
    /// The person whose invite is being written.
    pub open: Option<String>,
    pub email: TextEdit,
    pub busy: bool,
    /// The people whose invite went out while this page was open.
    pub sent: Vec<String>,
    pub error: Option<String>,
}

/// Whether whoever looks may change the person: the owner anyone else but the owner, an admin the members.
pub fn manageable(s: &Host, x: &PersonInfo) -> bool {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let my_role = s.people.iter().find(|p| Some(p.id.as_str()) == me).map(|p| p.role);
    let may = matches!(my_role, Some(Role::Owner | Role::Admin)) && (x.role != Role::Admin || my_role == Some(Role::Owner));
    may && Some(x.id.as_str()) != me && x.role != Role::Owner
}

/// Whether the person may be invited to the account: someone without an account whom the viewer may change. A guest has
/// their invite already, and gets it anew from the bot's page.
pub fn invitable(s: &Host, x: &PersonInfo) -> bool {
    manageable(s, x) && !x.guest && x.linked != Some(true)
}

/// The control that takes the person off the server, after asking.
pub fn remove(s: &Host, p: &Pal, x: &PersonInfo) -> Option<El> {
    if !manageable(s, x) || s.settings.invite.open.as_deref() == Some(x.id.as_str()) {
        return None;
    }
    let (id, name) = (x.id.clone(), x.name.clone());
    Some(button(p, &format!("person-remove-{}", x.id), t!("settings_people_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
        s.asking = Some(crate::ui::Ask::Yes {
            title: t!("settings_people_remove_title", name = name.clone()),
            words: t!("settings_people_remove_words", name = name.clone()),
            yes: t!("settings_people_remove"),
            then: crate::ui::YesFor::RemovePerson(id.clone()),
        });
    }))
}

/// The control that makes the person an admin, or a member again: the owner's alone, since only the owner makes
/// admins, and only for someone with an account, where the role is kept.
pub fn role(s: &Host, p: &Pal, x: &PersonInfo) -> Option<El> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let owner = s.people.iter().any(|q| Some(q.id.as_str()) == me && q.role == Role::Owner);
    if !owner || !manageable(s, x) || x.linked != Some(true) || !matches!(x.role, Role::Admin | Role::Member) {
        return None;
    }
    let name = x.name.clone();
    let (id, to, words, title, said) = match x.role {
        Role::Admin => (x.id.clone(), Role::Member, t!("settings_people_make_member"), t!("settings_people_make_member_title", name = name.as_str()), t!("settings_people_make_member_words", name = name.as_str())),
        _ => (x.id.clone(), Role::Admin, t!("settings_people_make_admin"), t!("settings_people_make_admin_title", name = name.as_str()), t!("settings_people_make_admin_words", name = name.as_str())),
    };
    let yes = words;
    Some(button(p, &format!("person-role-{}", x.id), words, Variant::Ghost, None, true).on_press(move |s: &mut Host| {
        // A role is easy to give by a slip of the mouse and opens the server's settings to someone: it is asked first.
        s.asking = Some(crate::ui::Ask::Yes { title: title.clone(), words: said.clone(), yes, then: crate::ui::YesFor::SetPersonRole(id.clone(), to) });
    }))
}

/// The control that makes a guest a member of the server, for those who manage it.
pub fn member(s: &Host, p: &Pal, x: &PersonInfo) -> Option<El> {
    if !x.guest || x.linked != Some(true) || !manageable(s, x) {
        return None;
    }
    let (id, name) = (x.id.clone(), x.name.clone());
    Some(button(p, &format!("person-member-{}", x.id), t!("settings_people_make_member"), Variant::Ghost, None, true).on_press(move |s: &mut Host| {
        s.asking = Some(crate::ui::Ask::Yes {
            title: t!("settings_people_make_member_title", name = name.as_str()),
            words: t!("settings_people_guest_member_words", name = name.as_str()),
            yes: t!("settings_people_make_member"),
            then: crate::ui::YesFor::SetPersonRole(id.clone(), Role::Member),
        });
    }))
}

/// The control on the person's row.
pub fn control(s: &Host, p: &Pal, x: &PersonInfo) -> Option<El> {
    if !invitable(s, x) {
        return None;
    }
    let f = &s.settings.invite;
    if f.sent.contains(&x.id) {
        return Some(text(t!("settings_people_invite_sent").to_owned()).color(p.muted));
    }
    if f.open.as_deref() == Some(x.id.as_str()) {
        return None;
    }
    let id = x.id.clone();
    Some(button(p, &format!("person-invite-{}", x.id), t!("settings_people_invite_button"), Variant::Neutral, None, !f.busy).on_press(move |s: &mut Host| {
        let f = &mut s.settings.invite;
        f.open = Some(id.clone());
        f.email = TextEdit::new("");
        f.error = None;
    }))
}

/// The form under the person's row, while it is open.
pub fn form(s: &Host, p: &Pal, x: &PersonInfo) -> Option<El> {
    let f = &s.settings.invite;
    if f.open.as_deref() != Some(x.id.as_str()) || !invitable(s, x) {
        return None;
    }
    let ready = !f.busy && f.email.text.trim().contains('@');
    let mut out = col()
        .key(format!("person-invite-form-{}", x.id))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .child(panels::faint(p, t!("settings_people_invite_hint", name = x.name.clone())))
        .child(panels::field(p, "person-invite-email", t!("settings_people_invite_email"), &f.email, false, |s| &mut s.settings.invite.email));
    if let Some(e) = &f.error {
        out = out.child(text(e.clone()).color(p.danger).wrap());
    }
    Some(
        out.child(
            row()
                .key("person-invite-actions")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "person-invite-cancel", t!("settings_people_invite_cancel"), Variant::Ghost, None, !f.busy).on_press(|s: &mut Host| {
                    s.settings.invite.open = None;
                    s.settings.invite.error = None;
                }))
                .child(button(p, "person-invite-send", t!("settings_people_invite_send"), Variant::Submit, None, ready).on_press(Host::send_person_invite)),
        ),
    )
}

impl Host {
    fn send_person_invite(&mut self) {
        let f = &mut self.settings.invite;
        let Some(person) = f.open.clone() else { return };
        let email = f.email.text.trim().to_owned();
        if f.busy || !email.contains('@') {
            return;
        }
        // The server takes the person's role on this server, whatever is sent.
        let role = self.people.iter().find(|x| x.id == person).map_or(Role::Member, |x| x.role);
        f.busy = true;
        f.error = None;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.invite(&NewInvite { email, role, person: Some(person.clone()) }).await {
                Ok(_) => Loaded::PersonInvited(person),
                Err(e) => Loaded::PersonInviteFailed(format!("{e:#}")),
            })
        });
    }

    pub(crate) fn person_invited(&mut self, person: String) {
        let f = &mut self.settings.invite;
        f.busy = false;
        f.open = None;
        f.sent.push(person);
    }

    pub(crate) fn remove_person(&self, person: String) {
        let api = self.api.clone();
        self.act(async move {
            api.remove_person(&person).await?;
            Ok(Loaded::PersonRemoved(person))
        });
    }

    pub(crate) fn set_person_role(&self, person: String, role: Role) {
        let api = self.api.clone();
        self.act(async move {
            api.set_person_role(&person, role).await?;
            Ok(Loaded::PersonRole(person, role))
        });
    }

    pub(crate) fn person_role_set(&mut self, person: &str, role: Role) {
        if let Some(x) = self.people.iter_mut().find(|x| x.id == person) {
            x.role = role;
            x.guest = false;
        }
    }

    pub(crate) fn person_removed(&mut self, person: &str) {
        self.people.retain(|x| x.id != person);
    }

    pub(crate) fn person_invite_failed(&mut self, why: String) {
        let f = &mut self.settings.invite;
        f.busy = false;
        f.error = Some(why);
    }
}
