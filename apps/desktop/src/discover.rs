//! Keşfet: what is set up once and looked after now and then, all of it giving bots more to work with. It opens
//! beside the list like the other pages of the bottom bar, so the chats stay in reach; tabs in its bar pick one of
//! its three parts: the services to connect (`discover_apps`), the ready-made bots (`discover_bots`) and the skills
//! (`discover_skills`).

use std::collections::HashMap;

use protocol::{Catalog, Skill};
use rune::{El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};
use rune::tok::type_;
use session_view::palette::Pal;

use crate::panels::{self, Loaded};
use crate::text::t;
use crate::{Host, shell, ui};
use unicode_normalization::UnicodeNormalization;
use rune_kit::SegmentedControl;

const PAGE_W: f32 = 1120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Part {
    #[default]
    Connections,
    Bots,
    Skills,
}

impl Part {
    const ALL: [Part; 3] = [Part::Connections, Part::Bots, Part::Skills];

    fn name(self) -> &'static str {
        match self {
            Part::Connections => t!("discover_part_connections"),
            Part::Bots => t!("discover_part_bots"),
            Part::Skills => t!("discover_part_skills"),
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Part::Connections => &shell::PLUG,
            Part::Bots => &shell::BOT,
            Part::Skills => &shell::SPARKLES,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Part::Connections => "connections",
            Part::Bots => "bots",
            Part::Skills => "skills",
        }
    }
}

#[derive(Default)]
pub struct Discover {
    pub part: Part,
    /// The catalog as last read; it does not change while the server runs.
    pub catalog: Option<Catalog>,
    /// What is being added now: a starter's id, a skill's name, or a service's id.
    pub busy: Option<String>,
    /// The names of the skills each of the person's bots has, by bot, as last read; a skill a bot has is not given
    /// again, which would write over its own copy.
    pub have: HashMap<String, Vec<String>>,
    /// The skills themselves, by bot, as last read.
    pub own: HashMap<String, Vec<Skill>>,
    pub apps: crate::discover_apps::Apps,
    pub bots: crate::discover_bots::Bots,
    pub teams: crate::discover_teams::Teams,
    pub skills: crate::discover_skills::Skills,
    /// The skills the person's new bots are given; none until read, and from a server without them.
    pub for_new: Option<Vec<protocol::NewBotSkill>>,
    /// The skills every bot is given.
    pub shared: crate::skills::shared::Shared,
    /// The box of one bot's skills.
    pub list: crate::skills::list::SkillList,
}

impl Host {
    pub(crate) fn ask_catalog(&self) {
        if self.discover.catalog.is_some() {
            return;
        }
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Catalog(api.catalog().await?)) });
    }

    /// Opens Keşfet on one of its parts, reading what that part shows.
    pub(crate) fn open_discover(&mut self, part: Part) {
        self.discover.part = part;
        self.said = None;
        self.ask_catalog();
        // Every part names services: the list of them comes with the connections.
        self.load_connections();
        if part == Part::Bots {
            self.ask_teams();
        }
        if part == Part::Skills {
            self.read_own_skills();
        }
        self.rebuild();
    }

    /// Reads the skills of each of the person's own bots, for the skills part.
    pub(crate) fn read_own_skills(&self) {
        for bot in own_bots(self) {
            self.load_skills(bot.id.clone());
        }
    }

    pub(crate) fn discover_failed(&mut self, why: String) {
        self.discover.busy = None;
        self.say(why, None);
    }
}

/// The person's bots that they own and have not archived: the ones a skill or a connection can be given to.
pub(crate) fn own_bots(s: &Host) -> Vec<&protocol::Bot> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    s.store.bots().iter().filter(|b| b.archived != Some(true) && b.owner.as_deref() == me).collect()
}

/// Lowercase, without accents and with Turkish's dotted and dotless i as one, for matching typed words against names:
/// "gunay" finds "Günay" and "isi" finds "Işı". Only the marks of European scripts go; a vowel sign of another
/// script is part of its word.
pub(crate) fn fold(s: &str) -> String {
    // `İ` is folded before lowering, which would turn it into an `i` with a combining dot.
    s.replace(['İ', 'I'], "i").nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase().replace('ı', "i")
}

/// Whether every word of `find` is in one of `hay`.
pub(crate) fn found(find: &str, hay: &[&str]) -> bool {
    let all = fold(&hay.join(" "));
    fold(find).split_whitespace().all(|w| all.contains(w))
}

/// A page's heading: its title and words under it, and what sits at its end (a count, a button).
pub(crate) fn heading(p: &Pal, title: &str, sub: &str, end: Vec<El>) -> El {
    row()
        .key("discover-heading")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .key("discover-heading-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title.to_owned()).font(TextStyle::new(24.0, 600.0)).color(p.text))
                .child(text(sub.to_owned()).color(p.muted).wrap()),
        )
        .children(end)
}

/// A search box across the page.
pub(crate) fn search(p: &Pal, key: &str, value: &TextEdit, placeholder: &str, get: fn(&mut Host) -> &mut TextEdit) -> El {
    row()
        .key(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .h(44.0)
        .px(16.0)
        .gap(10.0)
        .radius(22.0)
        .center_y()
        .fill(p.layer1)
        .border(1.0, p.border_muted)
        .child(icon(&shell::SEARCH, 16.0).color(p.muted))
        .child(
            text_input(value, type_::BODY)
                .key(format!("{key}-input"))
                .label(placeholder.to_owned())
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(p.text)
                .placeholder(placeholder, p.faint)
                .on_edit(get),
        )
}

/// A section of a page: its title, a count beside it when given, and what is under it.
pub(crate) fn section(p: &Pal, key: &str, title: &str, count: Option<usize>, body: El) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .gap(12.0)
        .child(
            row()
                .key("section-title")
                .gap(8.0)
                .center_y()
                .child(text(title.to_owned()).font(TextStyle::new(15.0, 600.0)).color(p.text))
                .children(count.map(|n| text(n.to_string()).color(p.muted))),
        )
        .child(body)
}

/// Cells laid out in rows of `columns`, each the same width; the last row is filled out with empty room.
pub(crate) fn grid(key: &str, columns: usize, gap: f32, cells: Vec<El>) -> El {
    let mut out = col().key(key.to_owned()).w_full().gap(gap);
    let mut cells = cells.into_iter().peekable();
    let mut n = 0;
    while cells.peek().is_some() {
        let mut line = row().key(format!("{key}-row-{n}")).w_full().gap(gap);
        for i in 0..columns {
            let cell = cells.next().unwrap_or_else(|| el().key(format!("{key}-pad-{i}")));
            line = line.child(el().key(format!("{key}-cell-{n}-{i}")).w(0.0).grow(1.0).min_w(0.0).child(cell));
        }
        out = out.child(line);
        n += 1;
    }
    out
}

/// A row that goes back to where the page came from.
pub(crate) fn back(p: &Pal, key: &str, words: &str, then: impl Fn(&mut Host) + 'static) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(words.to_owned())
        .h(32.0)
        .pl(4.0)
        .pr(10.0)
        .gap(4.0)
        .radius(8.0)
        .center_y()
        .hover(p.layer2)
        .child(icon(&shell::CHEVRON_LEFT, 16.0).mirror_in_rtl().color(p.muted))
        .child(text(words.to_owned()).font(type_::LABEL).color(p.muted))
        .on_press(then)
}

/// A bot made from a starter, as far as drawing its face needs: its id gives the colour when it has none.
pub(crate) fn face_of(id: &str, avatar: Option<&str>, color: Option<&str>) -> protocol::Bot {
    protocol::Bot { id: id.to_owned(), avatar: avatar.map(str::to_owned), color: color.map(str::to_owned), ..Default::default() }
}

/// The tabs that pick a part, for the page's bar.
fn tabs(s: &Host, p: &Pal) -> El {
    let names: Vec<&str> = Part::ALL.iter().map(|part| part.name()).collect();
    let icons: Vec<Option<&'static Icon>> = Part::ALL.iter().map(|part| Some(part.icon())).collect();
    let on = Part::ALL.iter().position(|&part| part == s.discover.part);
    SegmentedControl::new(&names, on)
        .label(t!("discover_title"))
        .icons(&icons)
        .as_tabs()
        .fit()
        .on_pick(|s: &mut Host, i, _: &mut Tx| s.open_discover(Part::ALL.get(i).copied().unwrap_or_default()))
        .build(&ui::tabs_kit(p))
}

/// Keşfet beside the list: the bottom bar's page bar with the tabs at its end, and under it the part picked.
pub fn view(s: &Host, p: &Pal, header: El) -> El {
    let mut body = col().key(format!("discover-page-{}", s.discover.part.key())).w_full().max_w(PAGE_W).px(32.0).pt(24.0).pb(48.0).gap(28.0);
    if let Some(said) = &s.said {
        body = body.child(crate::botpage::note(p, "said", said));
    }
    let parts = match s.discover.part {
        Part::Connections => crate::discover_apps::view(s, p),
        Part::Bots => crate::discover_bots::view(s, p),
        Part::Skills => crate::discover_skills::view(s, p),
    };
    col()
        .key("discover-stage")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(p.bg_base)
        .child(header.child(tabs(s, p)))
        .child(
            col()
                .key(format!("discover-scroll-{}{}", s.discover.part.key(), crate::discover_teams::place(s)))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().key("discover-center").w_full().items_center().child(body.children(parts))),
        )
}

/// Words that fill a part until what it shows is read.
pub(crate) fn reading(p: &Pal) -> El {
    panels::faint(p, t!("discover_reading"))
}

/// For a headless check: `connections`, `bots` or `skills` opens that part; after it `:service:<id>`, `:add:<id>`, `:custom`,
/// `:manage:<connection id>`, `:bot:<id>`, `:team:<id>`, `:team-new`, `:skill:<name>` or `:skill-new` opens that page of it.
pub(crate) fn open_for_snapshot(s: &mut Host, what: &str) {
    let mut words = what.splitn(3, ':');
    let part = match words.next() {
        Some("bots") => Part::Bots,
        Some("skills") => Part::Skills,
        _ => Part::Connections,
    };
    s.discover.part = part;
    s.open_tool(crate::today::Tool::Discover);
    match (words.next(), words.next()) {
        (Some("service"), Some(id)) => s.open_service(id),
        (Some("add"), Some(id)) => s.open_add_account(id),
        (Some("custom"), _) => s.open_custom(),
        (Some("manage"), Some(id)) => s.discover.apps.view = crate::discover_apps::View::Manage(id.to_owned()),
        (Some("bot"), Some(id)) => s.discover.bots.open = Some(id.to_owned()),
        (Some("team"), Some(id)) => s.open_team(id),
        (Some("team-new"), _) => s.new_team(),
        (Some("skill"), Some(name)) => s.open_skill(name),
        (Some("skill-new"), _) => s.write_skill(),
        _ => {}
    }
}
