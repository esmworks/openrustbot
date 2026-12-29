//! Who else gets a skill: the person's new bots, all of their bots, or every bot on the server. Chosen from one menu on
//! the skill's line, as each wider choice takes in the narrower ones, with a lock that keeps single bots from changing it.

use std::collections::HashMap;

use protocol::{Bot, PutSharedSkill, SharedSkill, Skill, SkillLayer};
use rune::{El, Tx, icon};
use session_view::palette::Pal;

use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, Incoming, shell};

#[derive(Default)]
pub struct Shared {
    /// What every bot is given; none until read, and from a server that cannot.
    pub list: Option<Vec<SharedSkill>>,
    /// The shared skills turned off, by bot.
    pub off: HashMap<String, Vec<Skill>>,
}

/// What is done to a shared skill.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Given to every bot, as this one has it.
    Give(String),
    Lock(bool),
    Stop,
}

impl Host {
    pub(crate) fn read_shared_skills(&self) {
        let api = self.api.clone();
        self.spawn(async move { api.shared_skills().await.ok().map(|list| Incoming::SharedSkills(list, None)) });
    }

    pub(crate) fn shared_skills_loaded(&mut self, list: Vec<SharedSkill>, said: Option<String>) {
        self.discover.shared.list = Some(list);
        if let Some(words) = said {
            self.say(words, None);
            // Any bot of the person's may have another skill now.
            self.read_own_skills();
        }
    }

    pub(crate) fn change_shared_skill(&self, layer: SkillLayer, name: String, change: Change) {
        let api = self.api.clone();
        self.spawn(async move {
            let done = async {
                let put = match &change {
                    Change::Give(bot) => Some(PutSharedSkill { bot: Some(bot.clone()), ..Default::default() }),
                    Change::Lock(on) => Some(PutSharedSkill { locked: Some(*on), ..Default::default() }),
                    Change::Stop => None,
                };
                api.share_skill(layer, &name, put.as_ref()).await?;
                api.shared_skills().await
            };
            Some(match done.await {
                Ok(list) => {
                    let words = match (&change, layer) {
                        (Change::Give(_), SkillLayer::Person) => t!("skills_shared_mine_given", name = name),
                        (Change::Give(_), SkillLayer::Server) => t!("skills_shared_server_given", name = name),
                        (Change::Lock(true), _) => t!("skills_shared_locked_now", name = name),
                        (Change::Lock(false), _) => t!("skills_shared_unlocked", name = name),
                        (Change::Stop, _) => t!("skills_shared_stopped", name = name),
                    };
                    Incoming::SharedSkills(list, Some(words))
                }
                Err(e) => Incoming::Panel(crate::panels::Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }

    /// Turns a shared skill on again for one bot.
    pub(super) fn skill_on_again(&self, bot: &str, name: &str) {
        let (api, bot, name) = (self.api.clone(), bot.to_owned(), name.to_owned());
        self.act(async move {
            api.skill_on(&bot, &name).await?;
            Ok(crate::panels::Loaded::Skills(bot.clone(), api.skills(&bot).await?))
        });
    }
}

/// Where the skill comes from, in words for its line.
pub(super) fn words(layer: Option<SkillLayer>, locked: bool, overrides: Option<SkillLayer>) -> Vec<String> {
    let mut out = vec![];
    match (layer, overrides) {
        (Some(SkillLayer::Person), _) => out.push(t!("skills_shared_mine").to_owned()),
        (Some(SkillLayer::Server), _) => out.push(t!("skills_shared_server").to_owned()),
        (None, Some(_)) => out.push(t!("skills_shared_overrides").to_owned()),
        (None, None) => {}
    }
    if locked {
        out.push(t!("skills_shared_locked").to_owned());
    }
    out
}

/// The button that opens the menu; none on a server that cannot give a skill to every bot.
pub(super) fn button(s: &Host, p: &Pal, bot: &Bot, name: &str, for_new: bool) -> Option<El> {
    let list = s.discover.shared.list.as_ref()?;
    let at = |layer: SkillLayer| list.iter().find(|k| k.name == name && k.layer == layer);
    let (mine, server) = (at(SkillLayer::Person).cloned(), at(SkillLayer::Server).cloned());
    let manages = s.manages();
    let any = for_new || mine.is_some() || server.is_some();
    let key = format!("skill-share-{name}");
    let (bot, name, anchor) = (bot.id.clone(), name.to_owned(), key.clone());
    let mark = icon(&shell::USERS, 16.0).color(if any { p.text } else { p.muted });
    Some(super::list::round(p, key, t!("skills_share"), mark).fill(if any { shell::soft(p) } else { rune::Color::TRANSPARENT }).on_press(move |_: &mut Host, tx: &mut Tx| {
        let item = |id: &str, words: &str, on: bool| rune::PopupItem::new(id, words).checked(on);
        let mut menu = rune::PopupMenu::new()
            .item(item("new", t!("skills_share_new"), for_new))
            .item(item("mine", t!("skills_share_mine"), mine.is_some()));
        if manages {
            menu = menu.item(item("server", t!("skills_share_server"), server.is_some()));
        }
        // The lock is of the person's own first, as that is the nearer one; the server's only for its managers.
        let held = mine.as_ref().or(server.as_ref().filter(|_| manages)).map(|k| (k.layer, k.locked));
        menu = menu.separator().item(item("lock", t!("skills_share_lock"), held.is_some_and(|h| h.1)).enabled(held.is_some()));
        let (bot, name) = (bot.clone(), name.clone());
        let (has_mine, has_server) = (mine.is_some(), server.is_some());
        tx.popup_menu(menu, anchor.clone(), move |s: &mut Host, picked, _| {
            let layer = match picked {
                Some("new") => return s.give_new_bots(name, (!for_new).then_some(bot)),
                Some("lock") => {
                    if let Some((layer, locked)) = held {
                        s.change_shared_skill(layer, name, Change::Lock(!locked));
                    }
                    return;
                }
                Some("mine") => SkillLayer::Person,
                Some("server") => SkillLayer::Server,
                _ => return,
            };
            let has = if layer == SkillLayer::Person { has_mine } else { has_server };
            if !has && layer == SkillLayer::Person {
                return s.change_shared_skill(layer, name, Change::Give(bot));
            }
            // Everyone's bots get it, or every bot it was given to loses it: asked first.
            let (title, words, yes, change) = if has {
                (t!("skills_unshare_title"), t!("skills_unshare_words", name = name), t!("skills_unshare_yes"), Change::Stop)
            } else {
                (t!("skills_share_server_title"), t!("skills_share_server_words", name = name), t!("skills_share_server_yes"), Change::Give(bot))
            };
            s.asking = Some(Ask::Yes { title: title.into(), words, yes, then: YesFor::ChangeSharedSkill(layer, name, change) });
        });
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_where_its_skill_comes_from() {
        assert!(words(None, false, None).is_empty(), "the bot's own needs no word");
        assert_eq!(words(Some(SkillLayer::Server), true, None), [t!("skills_shared_server"), t!("skills_shared_locked")]);
        assert_eq!(words(None, false, Some(SkillLayer::Person)), [t!("skills_shared_overrides")]);
    }
}
