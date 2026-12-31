//! Who a bot is shared with, on its page: the levels given to those on the server, and the field that shares it with
//! someone by their address. Whoever accepts such an invite comes in as a guest, with that bot alone.

use crate::panels::{self, Loaded};
use crate::text::t;
use crate::Host;
use protocol::account::Role;
use protocol::{BotShare, PersonInfo, ShareLevel};
use rune::{El, TextEdit, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The address being written.
#[derive(Default)]
pub struct Form {
    pub email: TextEdit,
    pub busy: bool,
    pub error: Option<String>,
}

/// What a guest is, said under their name; none for anyone else.
pub(crate) fn guest_words(x: &PersonInfo) -> Option<&'static str> {
    x.guest.then(|| if x.linked == Some(false) { t!("settings_people_guest_waiting") } else { t!("settings_people_guest") })
}

/// The field under the list of people: for those who may invite to the server.
pub(crate) fn invite(s: &Host, p: &Pal) -> Option<El> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    if !s.people.iter().any(|x| Some(x.id.as_str()) == me && matches!(x.role, Role::Owner | Role::Admin)) {
        return None;
    }
    let f = &s.bot_panel.guest;
    let ready = !f.busy && f.email.text.trim().contains('@');
    let mut out = col()
        .key("guest-invite")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .child(panels::field(p, "guest-email", t!("botpage_guest_email"), &f.email, false, |s| &mut s.bot_panel.guest.email))
        .child(panels::faint(p, t!("botpage_guest_hint")));
    if let Some(e) = &f.error {
        out = out.child(text(e.clone()).color(p.danger).wrap());
    }
    let send = button(p, "guest-send", t!("botpage_guest_send"), Variant::Submit, None, ready).on_press(Host::invite_guest);
    Some(out.child(row().key("guest-actions").w_full().child(spacer()).child(send)))
}

impl Host {
    /// Whether the person is a guest on this server.
    pub(crate) fn is_guest(&self) -> bool {
        self.me.as_ref().is_some_and(|me| self.people.iter().any(|x| x.id == me.id && x.guest))
    }

    /// A guest came for a bot: on their first visit its chat is open, rather than a window with nothing in it.
    pub(crate) fn open_what_a_guest_came_for(&mut self) {
        if self.chat.is_none()
            && self.is_guest()
            && let Some(bot) = self.store.bots().first().map(|b| b.id.clone())
        {
            self.open_bot_chat(&bot);
        }
    }

    pub(crate) fn share_level(&self, person: Option<&str>) -> Option<ShareLevel> {
        self.bot_panel.shares.iter().find(|s| s.person.as_deref() == person).map(|s| s.level)
    }

    pub(crate) fn set_share(&mut self, person: Option<String>, level: Option<ShareLevel>) {
        let shares = &mut self.bot_panel.shares;
        shares.retain(|s| s.person != person);
        if let Some(level) = level {
            shares.push(BotShare { person, level });
        }
        let body = crate::together::with_main_chat(shares.clone());
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move {
            api.set_bot_shares(&bot, &body).await?;
            Ok(Loaded::Said(t!("panels_share_saved").into()))
        });
    }

    fn invite_guest(&mut self) {
        let f = &mut self.bot_panel.guest;
        let email = f.email.text.trim().to_owned();
        if f.busy || !email.contains('@') {
            return;
        }
        f.busy = true;
        f.error = None;
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move {
            let said = api.invite_guest(&bot, &email).await.map(|b| b.shares).map_err(|e| format!("{e:#}"));
            Ok(Loaded::GuestInvited(bot, said))
        });
    }

    pub(crate) fn guest_invited(&mut self, bot: &str, said: Result<Vec<BotShare>, String>) {
        // The page may show another bot by now.
        if self.bot_panel.bot != bot {
            return;
        }
        self.bot_panel.guest.busy = false;
        match said {
            Ok(shares) => {
                self.bot_panel.shares = shares;
                self.bot_panel.guest = Form::default();
                self.said = Some(t!("panels_share_saved").into());
            }
            Err(why) => self.bot_panel.guest.error = Some(why),
        }
    }
}
