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
        self.discover.for_new = Some(list.into_iter().map(|k| k.name).collect());
        if let Some(words) = said {
            self.say(words, None);
        }
    }

    fn give_new_bots(&self, name: String, from: Option<String>) {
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

/// Whether new bots are given the skill `name`.
pub(super) fn given(s: &Host, name: &str) -> bool {
    s.discover.for_new.as_ref().is_some_and(|l| l.iter().any(|n| n == name))
}

/// The button that gives the skill of `bot` to each new bot, or no longer does; none on a server that cannot.
pub(super) fn toggle(s: &Host, p: &Pal, bot: &Bot, name: &str) -> Option<El> {
    s.discover.for_new.as_ref()?;
    let on = given(s, name);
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
