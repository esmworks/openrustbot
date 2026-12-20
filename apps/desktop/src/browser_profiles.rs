//! The browser profile a bot is on, picked on its page. Every bot starts on its owner's shared profile, so a site
//! signed in to on one bot's computer is signed in on the others; a bot can be given a profile of its own instead, or
//! a named one shared with only some bots (one client's accounts, another's). The named profiles are made, renamed and
//! deleted from the same place; a deleted one's bots go back to the shared profile.

use crate::bot_form::mounted;
use crate::panels::{BotPanel, Loaded};
use crate::text::t;
use crate::ui::{Ask, NameFor, YesFor};
use crate::Host;
use protocol::{BrowserProfile, OWN_BROWSER_PROFILE};
use rune::{El, Tx, row};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;


/// What the list offers, in order: the shared profile (none), the bot's own, the named ones, and a new one.
#[derive(Clone)]
enum Choice {
    Shared,
    Own,
    Named(String),
    New,
}

fn choices(list: &[BrowserProfile]) -> Vec<(Choice, String)> {
    let mut out = vec![(Choice::Shared, t!("browser_profile_shared").to_owned()), (Choice::Own, t!("browser_profile_own").to_owned())];
    for p in list {
        // Two with the same name, or a name like one of the fixed choices, are told apart by a number.
        let taken = |n: &str| out.iter().any(|(_, x)| x == n);
        let mut name = p.name.clone();
        let mut i = 2;
        while taken(&name) {
            name = format!("{} ({i})", p.name);
            i += 1;
        }
        out.push((Choice::Named(p.id.clone()), name));
    }
    out.push((Choice::New, t!("browser_profile_new").to_owned()));
    out
}

/// What the page changed of the bot's profile, as the update the server takes: empty for the shared one.
pub fn change(f: &BotPanel, bot: &protocol::Bot) -> Option<String> {
    (f.browser_profile != bot.browser_profile).then(|| f.browser_profile.clone().unwrap_or_default())
}

/// The picker as a row of the bot's settings, `width` wide, with the named profile picked renamed or deleted beside
/// it; nothing until the list is read.
pub fn bot_picker(p: &Pal, f: &BotPanel, width: f32) -> Option<El> {
    let list = f.browser_profiles.as_ref()?;
    let all = choices(list);
    let current = all
        .iter()
        .find(|(c, _)| match (c, f.browser_profile.as_deref()) {
            (Choice::Shared, None) => true,
            (Choice::Own, Some(OWN_BROWSER_PROFILE)) => true,
            (Choice::Named(id), Some(now)) => id == now,
            _ => false,
        })
        .map_or_else(|| t!("browser_profile_shared").to_owned(), |(_, n)| n.clone());
    let options: Vec<String> = all.iter().map(|(_, n)| n.clone()).collect();
    let select = Select::new("bot-browser-profile", &options)
        .label(t!("browser_profile_label"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(width)
        .menu_width(width)
        .open(f.browser_profile_open)
        .on_toggle(|s: &mut Host| s.bot_panel.browser_profile_open = !s.bot_panel.browser_profile_open)
        .on_close(|s: &mut Host| s.bot_panel.browser_profile_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, tx: &mut Tx| {
            s.bot_panel.browser_profile_open = false;
            match all.iter().find(|(_, n)| n == chosen).map(|(c, _)| c) {
                Some(Choice::Shared) => s.bot_panel.browser_profile = None,
                Some(Choice::Own) => s.bot_panel.browser_profile = Some(OWN_BROWSER_PROFILE.to_owned()),
                Some(Choice::Named(id)) => s.bot_panel.browser_profile = Some(id.clone()),
                Some(Choice::New) => s.ask_name(t!("browser_profile_new_title"), "", NameFor::NewBrowserProfile, tx),
                None => {}
            }
        });
    let mut controls = Vec::new();
    if let Some(named) = list.iter().find(|x| f.browser_profile.as_deref() == Some(x.id.as_str())) {
        let (rename, delete) = (named.clone(), named.clone());
        controls.push(
            row()
                .key("browser-profile-actions")
                .gap(4.0)
                .child(button(p, "browser-profile-rename", t!("browser_profile_rename"), Variant::Ghost, None, true).on_press(
                    move |s: &mut Host, tx: &mut Tx| s.ask_name(t!("browser_profile_rename_title"), &rename.name, NameFor::RenameBrowserProfile(rename.id.clone()), tx),
                ))
                .child(button(p, "browser-profile-delete", t!("browser_profile_delete"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
                    s.asking = Some(Ask::Yes {
                        title: t!("browser_profile_delete_title").into(),
                        words: t!("browser_profile_delete_words", name = delete.name),
                        yes: t!("browser_profile_delete"),
                        then: YesFor::DeleteBrowserProfile(delete.id.clone()),
                    });
                })),
        );
    }
    controls.push(mounted(p, select));
    let hint = Some(t!("browser_profile_hint").to_owned());
    Some(crate::settings::item(p, "browser-profile", None, t!("browser_profile_label"), hint, controls))
}

impl Host {
    pub(crate) fn load_browser_profiles(&self) {
        let api = self.api.clone();
        self.spawn(async move { api.browser_profiles().await.ok().map(|list| crate::Incoming::Panel(Loaded::BrowserProfiles(list, None))) });
    }

    /// The list read again; a profile just made is the one the page picks.
    pub(crate) fn browser_profiles_loaded(&mut self, list: Vec<BrowserProfile>, made: Option<String>) {
        let f = &mut self.bot_panel;
        if made.is_some() {
            f.browser_profile = made;
        }
        // A profile deleted meanwhile is no longer the bot's: the server moved it back to the shared one.
        if f.browser_profile.as_deref().is_some_and(|p| p != OWN_BROWSER_PROFILE && !list.iter().any(|x| x.id == p)) {
            f.browser_profile = None;
        }
        f.browser_profiles = Some(list);
    }

    pub(crate) fn new_browser_profile(&self, name: String) {
        let api = self.api.clone();
        self.act(async move {
            let made = api.add_browser_profile(&name).await?;
            Ok(Loaded::BrowserProfiles(api.browser_profiles().await?, Some(made.id)))
        });
    }

    pub(crate) fn rename_browser_profile(&self, id: String, name: String) {
        let api = self.api.clone();
        self.act(async move {
            api.rename_browser_profile(&id, &name).await?;
            Ok(Loaded::BrowserProfiles(api.browser_profiles().await?, None))
        });
    }

    pub(crate) fn delete_browser_profile(&self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_browser_profile(&id).await?;
            Ok(Loaded::BrowserProfiles(api.browser_profiles().await?, None))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_profiles_come_between_the_fixed_choices_and_are_told_apart() {
        let list = [
            BrowserProfile { id: "a".into(), name: "Client".into() },
            BrowserProfile { id: "b".into(), name: "Client".into() },
        ];
        let names: Vec<String> = choices(&list).into_iter().map(|(_, n)| n).collect();
        assert_eq!(names.len(), 5);
        assert_eq!(&names[2..4], ["Client", "Client (2)"]);
    }
}
