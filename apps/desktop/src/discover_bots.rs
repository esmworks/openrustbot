//! Keşfet › Hazır botlar: the ready-made bots, the featured first and the rest by kind of work, each made the
//! person's bot with one press. A bot's own page shows what it comes with before it is added: its skills, its
//! routines (made switched off), the apps it works best with and its instructions.

use protocol::{Catalog, Starter};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::discover::{back, face_of, found, grid, heading, reading, search, section};
use crate::panels::{self, Loaded};
use crate::text::{plural, t};
use crate::{Host, shell};

#[derive(Default)]
pub struct Bots {
    pub find: TextEdit,
    /// The ready-made bot whose page is open, by id.
    pub open: Option<String>,
}

fn face(s: &Starter, size: f32) -> El {
    shell::avatar(&face_of(&s.id, s.avatar.as_deref(), s.color.as_deref()), size)
}

/// What a ready-made bot brings, in a few words.
fn brings(s: &Starter) -> String {
    let mut parts = vec![];
    if !s.skills.is_empty() {
        parts.push(plural!("discover_brings_skills", s.skills.len()));
    }
    if !s.routines.is_empty() {
        parts.push(plural!("discover_brings_routines_off", s.routines.len()));
    }
    if s.manager {
        parts.push(t!("discover_manages").to_owned());
    }
    parts.join(" · ")
}

fn add_button(s: &Host, p: &Pal, starter: &Starter, variant: Variant) -> El {
    let busy = s.discover.busy.as_deref() == Some(starter.id.as_str());
    let id = starter.id.clone();
    button(p, &format!("add-starter-{}", starter.id), if busy { t!("discover_adding") } else { t!("discover_add") }, variant, None, s.discover.busy.is_none())
        .on_press(move |s: &mut Host| s.add_starter(&id))
}

fn open(id: &str) -> impl Fn(&mut Host) + 'static {
    let id = id.to_owned();
    move |s: &mut Host| s.discover.bots.open = Some(id.clone())
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let Some(c) = &s.discover.catalog else {
        return vec![heading(p, t!("discover_bots_title"), t!("discover_bots_sub"), vec![]), reading(p)];
    };
    if let Some(starter) = s.discover.bots.open.as_deref().and_then(|id| c.starters.iter().find(|x| x.id == id)) {
        return page(s, p, c, starter);
    }
    let mut out = vec![
        heading(p, t!("discover_bots_title"), t!("discover_bots_sub"), vec![]),
        row().key("bots-tools").w_full().child(search(p, "bots-find", &s.discover.bots.find, t!("discover_bots_search"), |s| &mut s.discover.bots.find)),
    ];
    let find = s.discover.bots.find.text.trim();
    if !find.is_empty() {
        let hits: Vec<&Starter> = c.starters.iter().filter(|x| found(find, &[&x.name, &x.description])).collect();
        if hits.is_empty() {
            out.push(panels::faint(p, t!("discover_no_match", find = find)));
        } else {
            out.push(rows(s, p, "bots-hits", &hits));
        }
        return out;
    }
    let featured: Vec<El> = c.featured.iter().filter_map(|id| c.starters.iter().find(|x| &x.id == id)).map(|x| card(s, p, x)).collect();
    if !featured.is_empty() {
        out.push(section(p, "bots-featured", t!("discover_featured"), None, grid("bots-featured-grid", 3, 16.0, featured)));
    }
    for g in &c.starter_groups {
        let list: Vec<&Starter> = g.items.iter().filter_map(|id| c.starters.iter().find(|x| &x.id == id)).collect();
        if !list.is_empty() {
            out.push(section(p, &format!("bots-group-{}", g.key), &g.name, None, rows(s, p, &format!("bots-group-{}-rows", g.key), &list)));
        }
    }
    out
}

/// A featured bot, large: its face and button, its name, what it does and what it brings.
fn card(s: &Host, p: &Pal, x: &Starter) -> El {
    col()
        .key(format!("featured-{}", x.id))
        .role("button")
        .label(x.name.clone())
        .w_full()
        .h(208.0)
        .px(20.0)
        .py(18.0)
        .gap(10.0)
        .radius(18.0)
        .border(1.0, p.border_muted)
        .hover(p.layer1)
        .child(row().key("featured-top").w_full().child(face(x, 52.0)).child(rune::spacer()).child(add_button(s, p, x, Variant::Neutral)))
        .child(text(x.name.clone()).font(TextStyle::new(17.0, 600.0)).color(p.text).truncate())
        .child(text(x.description.clone()).color(p.muted).max_lines(2).wrap())
        .child(rune::spacer())
        .child(text(brings(x)).font(type_::LABEL).color(p.faint).truncate())
        .on_press(open(&x.id))
}

/// Bots in two columns: the face, the name and one line of what it does, and the button.
fn rows(s: &Host, p: &Pal, key: &str, list: &[&Starter]) -> El {
    let cells = list
        .iter()
        .map(|x| {
            row()
                .key(format!("starter-{}", x.id))
                .role("button")
                .label(x.name.clone())
                .w_full()
                .px(8.0)
                .py(10.0)
                .gap(14.0)
                .radius(12.0)
                .center_y()
                .hover(p.layer1)
                .child(face(x, 40.0))
                .child(
                    col()
                        .key("starter-words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(x.name.clone()).font(TextStyle::new(15.0, 500.0)).color(p.text).truncate())
                        .child(text(x.description.clone()).font(type_::LABEL).color(p.muted).truncate()),
                )
                .child(add_button(s, p, x, Variant::Neutral))
                .on_press(open(&x.id))
        })
        .collect();
    grid(key, 2, 12.0, cells)
}

fn block(p: &Pal, key: &str, title: &str, hint: Option<&str>, body: Vec<El>) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .gap(10.0)
        .child(text(title.to_owned()).font(TextStyle::new(15.0, 600.0)).color(p.text))
        .children(hint.map(|h| text(h.to_owned()).font(type_::LABEL).color(p.muted).wrap()))
        .children(body)
}

fn page(s: &Host, p: &Pal, c: &Catalog, x: &Starter) -> Vec<El> {
    let mut out = vec![
        back(p, "bots-back", t!("discover_back_to_bots"), |s: &mut Host| s.discover.bots.open = None),
        row()
            .key("starter-head")
            .w_full()
            .gap(18.0)
            .center_y()
            .child(face(x, 72.0))
            .child(
                col()
                    .key("starter-head-words")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(text(x.name.clone()).font(TextStyle::new(24.0, 600.0)).color(p.text).truncate())
                    .child(text(x.description.clone()).color(p.muted).wrap()),
            )
            .child(add_button(s, p, x, Variant::Submit)),
    ];
    if x.manager {
        out.push(panels::faint(p, t!("discover_manager_note")));
    }
    if x.browser {
        out.push(panels::faint(p, t!("discover_browser_note")));
    }
    if x.skills.is_empty() && x.routines.is_empty() && x.apps.is_empty() {
        out.push(panels::faint(p, t!("discover_brings_nothing")));
    }
    if !x.skills.is_empty() {
        let body = x
            .skills
            .iter()
            .map(|name| {
                let k = c.skills.iter().find(|k| &k.name == name);
                let open = name.clone();
                row()
                    .key(format!("starter-skill-{name}"))
                    .role("button")
                    .label(k.map_or(name.as_str(), |k| k.title.as_str()).to_owned())
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(12.0)
                    .center_y()
                    .border(1.0, p.border_muted)
                    .hover(p.layer1)
                    .child(crate::discover_skills::mark(p, 32.0))
                    .child(
                        col()
                            .key("starter-skill-words")
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(k.map_or(name.clone(), |k| k.title.clone())).color(p.text).truncate())
                            .children(k.map(|k| text(k.description.clone()).font(type_::LABEL).color(p.muted).max_lines(2).wrap())),
                    )
                    .on_press(move |s: &mut Host| s.open_skill(&open))
            })
            .collect();
        out.push(block(p, "starter-skills", t!("discover_detail_skills"), None, body));
    }
    if !x.routines.is_empty() {
        let body = x
            .routines
            .iter()
            .enumerate()
            .map(|(i, r)| {
                col()
                    .key(format!("starter-routine-{i}"))
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(4.0)
                    .radius(12.0)
                    .border(1.0, p.border_muted)
                    .child(text(r.name.clone()).color(p.text).truncate())
                    .child(text(format!("{} · {}", panels::schedule_words(&r.schedule), t!("discover_routine_off"))).font(type_::LABEL).color(p.muted))
            })
            .collect();
        out.push(block(p, "starter-routines", t!("discover_detail_routines"), None, body));
    }
    if !x.apps.is_empty() {
        let catalog = s.settings.connect.list.as_ref().map(|l| l.catalog.as_slice()).unwrap_or_default();
        let connected = |id: &str| s.settings.connect.list.as_ref().is_some_and(|l| l.connections.iter().any(|c| c.catalog.as_deref() == Some(id)));
        let body = x
            .apps
            .iter()
            .map(|id| {
                let name = catalog.iter().find(|e| &e.id == id).map_or_else(|| id.clone(), |e| e.name.clone());
                let target = id.clone();
                let action = if connected(id) {
                    text(t!("discover_status_connected")).font(type_::LABEL).color(p.success)
                } else {
                    button(p, &format!("starter-app-{id}"), t!("discover_connect"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
                        s.discover.part = crate::discover::Part::Connections;
                        s.open_service(&target);
                    })
                };
                row()
                    .key(format!("starter-app-row-{id}"))
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(crate::discover_apps::logo(p, Some(id), &name, 32.0))
                    .child(text(name).color(p.text).grow(1.0).min_w(0.0).truncate())
                    .child(action)
            })
            .collect();
        out.push(block(p, "starter-apps", t!("discover_detail_apps"), Some(t!("discover_detail_apps_hint")), body));
    }
    out.push(block(
        p,
        "starter-instructions",
        t!("discover_detail_instructions"),
        None,
        vec![col().key("starter-instructions-box").w_full().px(16.0).py(14.0).radius(12.0).fill(p.layer1).child(text(x.instructions.clone()).color(p.text).selectable(true).wrap())],
    ));
    out
}

impl Host {
    pub(crate) fn add_starter(&mut self, id: &str) {
        if self.discover.busy.is_some() {
            return;
        }
        self.discover.busy = Some(id.to_owned());
        let (api, id) = (self.api.clone(), id.to_owned());
        let zone = panels::local_zone();
        self.job(async move {
            Ok(match api.add_starter(&id, None, &zone).await {
                Ok(made) => Loaded::StarterAdded(made),
                Err(e) => Loaded::DiscoverFailed(t!("discover_starter_failed", error = format!("{e:#}"))),
            })
        });
    }

    pub(crate) fn starter_added(&mut self, made: protocol::Created) {
        let starter = self.discover.busy.take();
        let (name, chat) = (made.bot.name.clone(), made.chat.id.clone());
        self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot: made.bot });
        self.store.apply(protocol::ServerMsg::Chat { rev: 0, chat: made.chat });
        if self.setup_added(starter) {
            return;
        }
        self.select(&chat);
        self.say(t!("discover_starter_added", name = name), None);
    }
}
