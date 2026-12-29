//! The skills each new bot of the person's is given: chosen on the line of a skill a bot has, and taken from that bot
//! when a new one is made.

use protocol::Bot;
use rune::{El, Icon, el, icon};
use session_view::palette::Pal;

use crate::text::t;
use crate::{Host, Incoming, shell};

/// A robot with a plus.
static NEW_BOTS: Icon = Icon {
    name: "lb-skill-new-bots",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 7V3H6"/><path d="M15 21H5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h8"/><path d="M8 13v2"/><path d="M13 13v2"/><path d="M19 3v8"/><path d="M15 7h8"/><path d="M19 15v2"/></g>"#,
};

impl Host {
    pub(crate) fn read_new_bot_skills(&self) {
        let api = self.api.clone();
        // A server that does not know them has none to offer; the button is not shown then.
        self.spawn(async move { api.new_bot_skills().await.ok().map(|list| Incoming::NewBotSkills(list, None)) });
    }

    pub(crate) fn new_bot_skills_loaded(&mut self, list: Vec<protocol::NewBotSkill>, said: Option<String>) {
        self.discover.for_new = Some(list);
        if let Some(words) = said {
            self.say(words, None);
        }
    }

    pub(super) fn give_new_bots(&self, name: String, from: Option<String>) {
        let api = self.api.clone();
        self.spawn(async move {
            let done = async {
                api.give_new_bots(&name, from.as_deref()).await?;
                api.new_bot_skills().await
            };
            Some(match done.await {
                Ok(list) => {
                    let words = if from.is_some() { t!("skills_new_bots_given", name = name) } else { t!("skills_new_bots_left", name = name) };
                    Incoming::NewBotSkills(list, Some(words))
                }
                Err(e) => Incoming::Panel(crate::panels::Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }
}

/// Whether new bots are given a skill `name`, whichever bot it is from.
pub(super) fn given(s: &Host, name: &str) -> bool {
    s.discover.for_new.as_ref().is_some_and(|l| l.iter().any(|k| k.name == name))
}

/// Whether the skill `name` that new bots are given is the one of `bot`.
pub(super) fn chosen(s: &Host, bot: &Bot, name: &str) -> bool {
    let has = |id: &str| s.store.bots().iter().any(|b| b.id == id) && s.discover.own.get(id).is_none_or(|l| l.iter().any(|k| k.name == name));
    s.discover.for_new.as_ref().is_some_and(|l| is_of(l, &bot.id, name, has))
}

/// Whether the skill `name` in `list` is from `bot`, or from one that no longer `has` it: the copy kept of that one is
/// no other bot's, so any bot's line may take it back.
fn is_of(list: &[protocol::NewBotSkill], bot: &str, name: &str, has: impl Fn(&str) -> bool) -> bool {
    list.iter().any(|k| k.name == name && (k.bot == bot || !has(&k.bot)))
}

/// The skills new bots are given that are none of `listed`: the bots they came from are gone, or turned them off.
pub(super) fn left_over<'a>(s: &'a Host, listed: &[&str]) -> Vec<&'a str> {
    s.discover.for_new.iter().flatten().map(|k| k.name.as_str()).filter(|n| !listed.contains(n)).collect()
}

/// The button that gives the skill of `bot` to each new bot, or, when it is `on`, no longer does; none on a server that
/// cannot.
pub(super) fn toggle(s: &Host, p: &Pal, bot: &Bot, name: &str, on: bool) -> Option<El> {
    s.discover.for_new.as_ref()?;
    let label = if on { t!("skills_new_bots_off") } else { t!("skills_new_bots_on") };
    let (from, skill) = (bot.id.clone(), name.to_owned());
    Some(
        el().key(format!("skill-new-bots-{name}"))
            .role("button")
            .label(label)
            .help(label.to_owned())
            .w(32.0)
            .h(32.0)
            .radius(16.0)
            .center()
            .fill(if on { shell::soft(p) } else { rune::Color::TRANSPARENT })
            .hover(shell::soft(p))
            .child(icon(&NEW_BOTS, 16.0).color(if on { p.text } else { p.muted }))
            .on_press(move |s: &mut Host| s.give_new_bots(skill.clone(), (!on).then(|| from.clone()))),
    )
}

#[cfg(test)]
mod tests {
    use super::is_of;

    #[test]
    fn a_skill_for_new_bots_is_chosen_on_the_bot_it_is_from() {
        let list = [protocol::NewBotSkill { name: "report".into(), bot: "a".into() }];
        assert!(is_of(&list, "a", "report", |_| true));
        assert!(!is_of(&list, "b", "report", |_| true), "b's own of that name is another skill");
        assert!(is_of(&list, "b", "report", |id| id != "a"), "a is gone, so its copy is taken back on any bot");
        assert!(!is_of(&list, "a", "rules", |_| true));
    }
}
