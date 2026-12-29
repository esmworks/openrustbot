//! The box of a bot's skills: every skill it could have in one list, with a switch each. Those it has come first, then
//! those of the person's other bots, then the catalog's, so a skill written once is turned on for another bot here
//! rather than written again. Turning one on copies it into the bot's folder; turning it off deletes that copy, after
//! a question.

use std::collections::BTreeMap;

use protocol::{Bot, CatalogSkill, Skill, SkillLayer};
use rune::tok::type_;
use rune::{El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::SegmentedControl;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use super::SkillForm;
use crate::discover::{found, own_bots, search};
use crate::panels::{self, Loaded};
use crate::text::{plural, t};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};

/// From this many skills on the list has a search field.
const SEARCHED: usize = 7;
const LIST_HEIGHT: f32 = 380.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    All,
    On,
    Catalog,
}

#[derive(Default)]
pub struct SkillList {
    tab: Tab,
    find: TextEdit,
}

/// Where a skill in the list is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// The bot has it.
    Here,
    /// Every bot is given it, and it is turned off for this one.
    Off,
    /// The id of another bot it is taken from.
    Bot(String),
    Catalog,
    /// No bot has it any more; new bots are still given the copy kept of it.
    Kept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    name: String,
    title: String,
    description: String,
    unreadable: bool,
    place: Place,
    /// The person's other bots that have it, by name.
    bots: Vec<String>,
    in_catalog: bool,
    /// Which bots it is given to, when it is not this bot's own.
    layer: Option<SkillLayer>,
    locked: bool,
    overrides: Option<SkillLayer>,
}

/// Every skill the bot has or could have, each name once; `off` are the shared ones turned off for it.
fn lines(have: &[Skill], off: &[Skill], others: &[(&Bot, &[Skill])], catalog: &[CatalogSkill]) -> Vec<Line> {
    let listed = |name: &str| catalog.iter().find(|c| c.name == name);
    let with = |name: &str| -> Vec<String> {
        others.iter().filter(|(_, l)| l.iter().any(|k| k.name == name)).map(|(b, _)| b.name.clone()).collect()
    };
    let line = |k: &Skill, place: Place| Line {
        name: k.name.clone(),
        title: listed(&k.name).map_or_else(|| k.name.clone(), |c| c.title.clone()),
        description: k.description.clone(),
        unreadable: k.unreadable,
        place,
        bots: with(&k.name),
        in_catalog: listed(&k.name).is_some(),
        layer: k.layer,
        locked: k.locked,
        overrides: k.overrides,
    };
    let had = |name: &str| have.iter().chain(off).any(|k| k.name == name);
    let mut out: Vec<Line> = have.iter().map(|k| line(k, Place::Here)).chain(off.iter().map(|k| line(k, Place::Off))).collect();
    let mut theirs: BTreeMap<&str, Line> = BTreeMap::new();
    for (bot, list) in others {
        // A skill of the catalog's is taken from there. One without a header that can be read is no use to another bot.
        for k in list.iter().filter(|k| !had(&k.name) && listed(&k.name).is_none() && !k.unreadable) {
            theirs.entry(&k.name).or_insert_with(|| Line { layer: None, locked: false, overrides: None, ..line(k, Place::Bot(bot.id.clone())) });
        }
    }
    out.extend(theirs.into_values());
    out.extend(catalog.iter().filter(|c| !had(&c.name)).map(|c| Line {
        name: c.name.clone(),
        title: c.title.clone(),
        description: c.description.clone(),
        unreadable: false,
        place: Place::Catalog,
        bots: with(&c.name),
        in_catalog: true,
        layer: None,
        locked: false,
        overrides: None,
    }));
    out
}

impl Host {
    /// Opens the box, reading what the other bots have and the catalog.
    pub(crate) fn open_skills(&mut self) {
        self.skills_open = true;
        self.skill_form = None;
        self.discover.list = SkillList::default();
        self.ask_catalog();
        self.read_own_skills();
        self.read_new_bot_skills();
        self.read_shared_skills();
    }

    /// Copies a skill into the bot. A skill of that name it was given meanwhile is not written over.
    fn turn_on(&mut self, bot: &str, bot_name: &str, line: &Line) {
        if self.discover.busy.is_some() {
            return;
        }
        let from = match &line.place {
            Place::Here | Place::Kept => return,
            Place::Off => return self.skill_on_again(bot, &line.name),
            Place::Bot(id) => Ok(id.clone()),
            Place::Catalog => {
                let Some(c) = self.discover.catalog.as_ref().and_then(|c| c.skills.iter().find(|k| k.name == line.name)) else { return };
                Err((c.description.clone(), c.body.clone()))
            }
        };
        self.discover.busy = Some(line.name.clone());
        let (api, bot, bot_name, name, title) = (self.api.clone(), bot.to_owned(), bot_name.to_owned(), line.name.clone(), line.title.clone());
        self.job(async move {
            let copied = async {
                if api.skills(&bot).await?.iter().any(|k| k.name == name) {
                    return Ok(t!("skills_copy_exists", name = name, bot = bot_name));
                }
                let (description, body) = match from {
                    Ok(id) => api.skill(&id, &name).await.map(|k| (k.description, k.body))?,
                    Err(words) => words,
                };
                api.put_skill(&bot, &name, &description, &body).await?;
                anyhow::Ok(t!("discover_skill_given", title = title, bot = bot_name))
            };
            Ok(match copied.await {
                Ok(words) => Loaded::SkillGiven(words, bot.clone()),
                Err(e) => Loaded::DiscoverFailed(t!("discover_skill_failed", error = format!("{e:#}"))),
            })
        });
    }
}

/// The question before a skill is turned off; when no other copy of it is left, it asks about deleting the skill.
fn ask_off(bot: &Bot, line: &Line) -> Ask {
    let then = YesFor::DeleteSkill(bot.id.clone(), line.name.clone());
    if line.layer.is_some() {
        Ask::Yes {
            title: t!("discover_skill_take_title").into(),
            words: t!("skills_shared_off_words", bot = bot.name, skill = line.title),
            yes: t!("skills_shared_off_yes"),
            then,
        }
    } else if line.bots.is_empty() && !line.in_catalog {
        Ask::Yes { title: t!("skills_delete").into(), words: t!("skills_delete_words", name = line.name), yes: t!("skills_delete_yes"), then }
    } else {
        Ask::Yes {
            title: t!("discover_skill_take_title").into(),
            words: t!("discover_skill_take_words", bot = bot.name, skill = line.title),
            yes: t!("discover_skill_take"),
            then,
        }
    }
}

/// The tabs, the button for a new skill, and the list.
pub(super) fn view(s: &Host, p: &Pal, bot: &Bot) -> Vec<El> {
    let state = &s.discover.list;
    let tabs = [Tab::All, Tab::On, Tab::Catalog];
    let control = SegmentedControl::new(&[t!("discover_filter_all"), t!("skills_on"), t!("discover_skills_catalog")], tabs.iter().position(|x| *x == state.tab))
        .label(t!("skills_title"))
        .fit()
        .on_pick(move |s: &mut Host, i, _: &mut Tx| s.discover.list.tab = tabs.get(i).copied().unwrap_or_default())
        .build(&ui::tabs_kit(p));
    let new = button(p, "skill-new", t!("skills_new"), Variant::Submit, None, true).on_press(|s: &mut Host, tx: &mut Tx| {
        s.skill_form = Some(SkillForm::default());
        tx.focus("skill-name-input", false);
    });
    let mut out = vec![row().key("skills-tools").w_full().gap(12.0).center_y().child(control).child(spacer()).child(new)];
    let Some(have) = s.panel_skills_of(&bot.id) else {
        out.push(text(t!("skills_reading")).color(p.muted));
        return out;
    };
    let others: Vec<&Bot> = own_bots(s).into_iter().filter(|b| b.id != bot.id).collect();
    let read: Vec<(&Bot, &[Skill])> = others.iter().filter_map(|b| Some((*b, s.discover.own.get(&b.id)?.as_slice()))).collect();
    let catalog = s.discover.catalog.as_ref().map(|c| c.skills.as_slice());
    let off = s.discover.shared.off.get(&bot.id).map(Vec::as_slice).unwrap_or_default();
    let mut all = lines(have, off, &read, catalog.unwrap_or_default());
    // Known to be no bot's only once every bot's are read.
    if read.len() == others.len() {
        let left = super::for_new::left_over(s, &all.iter().map(|l| l.name.as_str()).collect::<Vec<_>>());
        all.extend(left.into_iter().map(|name| Line {
            name: name.to_owned(),
            title: name.to_owned(),
            description: String::new(),
            unreadable: false,
            place: Place::Kept,
            bots: vec![],
            in_catalog: false,
            layer: None,
            locked: false,
            overrides: None,
        }));
    }
    // Kept while it has words in it, which go on filtering.
    if all.len() >= SEARCHED || !state.find.text.is_empty() {
        out.push(row().key("skills-search").w_full().child(search(p, "skills-list-find", &state.find, t!("discover_skills_search"), |s| {
            &mut s.discover.list.find
        })));
    }
    let find = state.find.text.trim();
    let shown: Vec<&Line> = all
        .iter()
        .filter(|l| match state.tab {
            Tab::All => true,
            Tab::On => l.place == Place::Here,
            Tab::Catalog => l.in_catalog,
        })
        .filter(|l| find.is_empty() || found(find, &[&l.name, &l.title, &l.description]))
        .collect();
    let mut list = col().key("skills-list").w_full().gap(4.0);
    if shown.is_empty() {
        list = list.child(panels::faint(p, if find.is_empty() { t!("skills_none") } else { t!("discover_skills_no_match") }));
    }
    let to = s.other_bots(&bot.id);
    for l in shown {
        list = list.child(one(s, p, bot, l, &to));
    }
    if state.tab != Tab::On && (read.len() < others.len() || catalog.is_none()) {
        list = list.child(text(t!("skills_reading")).font(type_::LABEL).color(p.muted));
    }
    out.push(col().key("skills-scroll").w_full().h(LIST_HEIGHT).scroll(ScrollSpec { stick_bottom: false }).child(list));
    // A bot taught many skills it no longer needs is cleared in one step rather than one by one.
    // Those every bot is given are not this one's to delete.
    let names: Vec<String> = have.iter().filter(|k| k.layer.is_none()).map(|k| k.name.clone()).collect();
    if state.tab == Tab::On && names.len() > 1 {
        let id = bot.id.clone();
        out.push(row().key("skills-foot").w_full().child(spacer()).child(
            button(p, "skills-delete-all", t!("skills_delete_all"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
                s.asking = Some(Ask::Yes {
                    title: t!("skills_delete_all").into(),
                    words: plural!("skills_delete_all_words", names.len()),
                    yes: t!("skills_delete_yes"),
                    then: YesFor::DeleteSkills(id.clone(), names.clone()),
                });
            }),
        ));
    }
    out
}

pub(super) fn round(p: &Pal, key: String, label: &'static str, mark: El) -> El {
    el().key(key).role("button").label(label).help(label.to_owned()).w(32.0).h(32.0).radius(16.0).center().hover(shell::soft(p)).child(mark)
}

fn one(s: &Host, p: &Pal, bot: &Bot, l: &Line, to: &[(String, String)]) -> El {
    let on = l.place == Place::Here;
    // What new bots are given can be taken back on every line of it, and the bot's own given to them when it is the
    // person's: the server takes no other bot's.
    let for_new = if on { super::for_new::chosen(s, bot, &l.name) } else { super::for_new::given(s, &l.name) };
    let source = match l.place {
        Place::Here | Place::Kept => None,
        Place::Off => Some(t!("skills_shared_off").to_owned()),
        Place::Bot(_) => Some(l.bots.join(", ")),
        Place::Catalog => Some(t!("discover_skills_catalog").to_owned()),
    };
    let source: Vec<String> = super::shared::words(l.layer, l.locked, l.overrides).into_iter().chain(source).chain(for_new.then(|| t!("skills_new_bots").to_owned())).collect();
    let source = (!source.is_empty()).then(|| source.join(" · "));
    // A skill whose header cannot be read may not be found by the bot: said in its place.
    let (words, color) = if l.unreadable { (t!("skills_unreadable").to_owned(), p.danger) } else { (l.description.clone(), p.muted) };
    let mut line = row()
        .key(format!("skill-{}", l.name))
        .w_full()
        .py(6.0)
        .gap(12.0)
        .center_y()
        .child(
            el().key("skill-mark")
                .w(36.0)
                .h(36.0)
                .radius(10.0)
                .fill(shell::soft(p))
                .center()
                .child(icon(&shell::SPARKLES, 16.0).color(if on { p.text } else { p.muted })),
        )
        .child(
            col()
                .key("skill-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(l.title.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                .child(text(words).font(TextStyle::new(13.0, 400.0)).color(color).wrap().max_lines(2))
                .children(source.map(|from| text(from).font(TextStyle::new(12.0, 400.0)).color(p.faint).truncate())),
        );
    let gives = on && !l.unreadable && s.is_mine(bot);
    match super::shared::button(s, p, bot, &l.name, for_new).filter(|_| gives) {
        Some(button) => line = line.child(button),
        // A line that is not of a skill the bot has, or a server that gives skills to new bots only.
        None if for_new || gives && s.discover.shared.list.is_none() => line = line.children(super::for_new::toggle(s, p, bot, &l.name, for_new)),
        None => {}
    }
    if on && !to.is_empty() {
        let key = format!("skill-copy-{}", l.name);
        let (from, skill, to, at) = (bot.id.clone(), l.name.clone(), to.to_vec(), key.clone());
        line = line.child(round(p, key, t!("skills_copy"), icon(&shell::COPY, 16.0).color(p.muted)).on_press(move |_: &mut Host, tx: &mut Tx| {
            let mut menu = rune::PopupMenu::new();
            for (id, name) in &to {
                menu = menu.item(rune::PopupItem::new(id.clone(), name.clone()));
            }
            let (from, skill, names) = (from.clone(), skill.clone(), to.clone());
            tx.popup_menu(menu, at.clone(), move |s: &mut Host, picked, _| {
                if let Some((id, name)) = picked.and_then(|id| names.iter().find(|(b, _)| b == id)) {
                    s.copy_skill(from, skill, id.clone(), name.clone());
                }
            });
        }));
    }
    if on {
        let (id, skill) = (bot.id.clone(), l.name.clone());
        line = line.child(
            round(p, format!("skill-routine-{}", l.name), t!("skills_routine"), icon(&shell::CLOCK, 16.0).color(p.muted))
                .on_press(move |s: &mut Host| s.routine_from_skill(&id, &skill)),
        );
    }
    if l.place == Place::Kept {
        return line;
    }
    if on && l.locked {
        let mark = icon(&shell::LOCK, 16.0).color(p.muted);
        return line.child(el().key("skill-locked").label(t!("skills_shared_locked")).help(t!("skills_shared_locked_hint").to_owned()).w(32.0).h(32.0).center().child(mark));
    }
    let copying = s.discover.busy.as_deref() == Some(l.name.as_str());
    let switch = shell::switch(p, &format!("skill-switch-{}", l.name), on || copying);
    line.child(if s.discover.busy.is_some() {
        switch
    } else {
        let (bot, l) = (bot.clone(), l.clone());
        switch.on_press(move |s: &mut Host| {
            if on {
                s.asking = Some(ask_off(&bot, &l));
            } else {
                s.turn_on(&bot.id, &bot.name, &l);
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str) -> Skill {
        Skill { name: name.into(), description: format!("{name} words"), ..Default::default() }
    }

    fn bot(id: &str, name: &str) -> Bot {
        Bot { id: id.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn each_skill_is_listed_once_the_bots_own_first() {
        let (a, b) = (bot("a", "Ada"), bot("b", "Bora"));
        let of_a = [skill("rules"), skill("report"), skill("mine")];
        let of_b = [skill("rules"), Skill { unreadable: true, ..skill("broken") }];
        let catalog = [CatalogSkill { name: "report".into(), title: "Report".into(), description: String::new(), body: String::new() }];
        let all = lines(&[skill("mine")], &[Skill { off: true, layer: Some(SkillLayer::Person), ..skill("rules") }], &[(&a, &of_a), (&b, &of_b)], &catalog);
        let seen: Vec<(&str, &Place)> = all.iter().map(|l| (l.name.as_str(), &l.place)).collect();
        assert_eq!(seen, [("mine", &Place::Here), ("rules", &Place::Off), ("report", &Place::Catalog)]);
        assert_eq!(all[1].bots, ["Ada", "Bora"], "the line names every bot that has it");
        assert_eq!(all[2].title, "Report");
    }

    #[test]
    fn a_skill_with_no_other_copy_is_asked_about_as_deleted() {
        let (me, a) = (bot("m", "Me"), bot("a", "Ada"));
        let theirs = [skill("rules")];
        let all = lines(&[skill("rules"), skill("mine")], &[], &[(&a, &theirs)], &[]);
        let title = |l: &Line| match ask_off(&me, l) {
            Ask::Yes { title, .. } => title.to_string(),
            _ => String::new(),
        };
        assert_eq!(title(&all[0]), t!("discover_skill_take_title"));
        assert_eq!(title(&all[1]), t!("skills_delete"));
    }
}
