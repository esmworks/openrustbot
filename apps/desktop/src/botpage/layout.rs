//! A bot's page laid out as a person reads it: who the bot is at the top, then its settings in a few short groups,
//! each row opening its part on a page of its own. Every part laid out on one page made it long and hard to find a
//! way around. A new bot is still one form, since everything it needs is written before it exists.

use super::{face_card, filled, follow_ups, input, labelled, limits, note, page, place, round, section_title, shares};
use crate::panels::BotPanel;
use crate::text::t;
use crate::{Host, shell};
use protocol::Bot;
use rune::tok::type_;
use rune::{El, Icon, TextStyle, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// A part of a bot's settings with a page of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Look,
    Instructions,
    Model,
    Voice,
    Notes,
    Tables,
    FollowUps,
    Mail,
    ChatApps,
    Sharing,
    Advanced,
    Limits,
    SecondYes,
    Reviews,
}

impl Part {
    /// A part whose changes wait for the page's save, so its own page carries the save as well.
    fn saved_with_page(self) -> bool {
        matches!(self, Part::Look | Part::Instructions | Part::Model | Part::Voice | Part::Advanced)
    }
}

impl Host {
    /// A bot's page opens on its settings, not on the part it showed last, with its chat counted as seen.
    pub(crate) fn opening_bot_page(&mut self) {
        self.mark_seen();
        self.bot_part = None;
    }

    /// A bot's page opened on its notes, as the person's Memory page lists each bot's.
    pub(crate) fn open_bot_notes(&mut self, id: &str) {
        self.open_bot(id);
        self.bot_part = Some((id.to_owned(), Part::Notes));
    }
}

/// The page under its header: the open part, the groups of rows, or for a new bot the whole form.
#[allow(clippy::too_many_arguments)]
pub(super) fn view(
    s: &Host,
    p: &Pal,
    bot: Option<&Bot>,
    creating: bool,
    mine: bool,
    editable: bool,
    heading: String,
    archive: Option<El>,
) -> El {
    let f = &s.bot_panel;
    let save = || {
        editable.then(|| {
            button(p, "bot-save", if creating { t!("botpage_create") } else { t!("botpage_save") }, Variant::Submit, None, !f.busy)
                .on_press(|s: &mut Host| s.save_page())
        })
    };
    let open = s.bot_part.as_ref().filter(|(id, _)| !creating && *id == f.bot).map(|(_, part)| *part);
    if let Some(part) = open
        && let Some(body) = part_body(s, p, bot, mine, part)
    {
        let header = part_header(p, heading, if part.saved_with_page() { save() } else { None });
        // A stage of its own, so the part opens at its top and the settings keep where they were scrolled.
        return page(s, p, header, body).key("bot-part-stage");
    }
    let mut sections = Vec::new();
    if !editable {
        sections.push(note(p, "note-readonly", t!("botpage_readonly")));
    }
    if creating {
        sections.extend(new_bot_form(s, p, f, bot, mine));
    } else {
        sections.push(identity(s, p, f, mine));
        sections.extend(groups(p, f, mine));
    }
    page(s, p, super::header(p, heading, archive, save()), sections)
}

/// The face, which opens its picker, then the name, place and description, which are read most.
fn identity(s: &Host, p: &Pal, f: &BotPanel, mine: bool) -> El {
    let preview = Bot { id: f.bot.clone(), avatar: filled(&super::avatar_value(f)), color: f.color.clone(), ..Default::default() };
    let face = super::picture::preview(f, 80.0).unwrap_or_else(|| shell::lively(&preview, 80.0, Some(shell::Doing::Idle), "face-preview"));
    let bot = f.bot.clone();
    let look = col()
        .key("identity-face")
        .role("button")
        .label(t!("botpage_face_change"))
        .items_center()
        .gap(8.0)
        .padding(8.0)
        .radius(16.0)
        .hover(shell::soft(p))
        .child(face)
        .child(text(t!("botpage_face_change")).font(type_::LABEL).color(p.muted))
        .on_press(move |s: &mut Host| s.bot_part = Some((bot.clone(), Part::Look)));
    col().key("identity").w_full().gap(16.0).items_center().child(look).child(name_place(s, p, f, mine)).child(description(p, f))
}

fn name_place(s: &Host, p: &Pal, f: &BotPanel, mine: bool) -> El {
    let place = mine.then(|| place(s, p, f));
    row()
        .key("name-place")
        .w_full()
        .gap(16.0)
        .items_start()
        .child(labelled(p, "name", t!("botpage_name"), None).w(0.0).grow(1.0).min_w(0.0).child(input(
            p,
            "bot-name",
            t!("botpage_name"),
            t!("botpage_name_placeholder"),
            &f.name,
            false,
            |s| &mut s.bot_panel.name,
        )))
        .children(place)
}

// A description runs to a few sentences: it wraps, where one line would run out of its box.
fn description(p: &Pal, f: &BotPanel) -> El {
    labelled(p, "description", t!("botpage_description"), None).child(
        input(p, "bot-description", t!("botpage_description"), t!("botpage_description_placeholder"), &f.description, true, |s| {
            &mut s.bot_panel.description
        })
        .min_h(0.0),
    )
}

fn instructions(p: &Pal, f: &BotPanel, bot: Option<&Bot>) -> El {
    match bot.filter(|b| b.instructions_doc.is_some()) {
        Some(b) => crate::instructions_doc::from_doc(p, b.instructions.as_deref().unwrap_or("")),
        None => labelled(p, "instructions", t!("botpage_instructions"), None).child(input(
            p,
            "bot-instructions",
            t!("botpage_instructions"),
            t!("botpage_instructions_placeholder"),
            &f.instructions,
            true,
            |s| &mut s.bot_panel.instructions,
        )),
    }
}

/// Which engine and model it runs on, how hard it thinks, and the accounts it uses.
fn model(s: &Host, p: &Pal, f: &BotPanel, mine: bool, creating: bool) -> Vec<El> {
    let mut out = vec![crate::bot_form::engine_and_model(s, p, f, creating)];
    out.extend(crate::bot_form::effort(s, p, f));
    if mine && !creating {
        out.extend(crate::accounts::bot_picker(s, p, f));
    }
    out
}

fn advanced(s: &Host, p: &Pal, f: &BotPanel, bot: Option<&Bot>, creating: bool) -> El {
    let profile = crate::browser_profiles::bot_picker(p, f).filter(|_| !creating);
    let here = s.open == crate::servers::Open::Here;
    if creating {
        return crate::bot_form::advanced(p, f, bot, s.now_ms, profile, here);
    }
    col()
        .key("advanced-part")
        .w_full()
        .gap(12.0)
        .child(section_title(p, "t-advanced", t!("botpage_advanced")))
        .child(text(t!("bot_form_advanced_hint")).font(type_::LABEL).color(p.muted).wrap())
        .child(crate::bot_form::advanced_body(p, f, bot, s.now_ms, profile, here))
}

/// A new bot's page: everything it is made with, on one page.
fn new_bot_form(s: &Host, p: &Pal, f: &BotPanel, bot: Option<&Bot>, mine: bool) -> Vec<El> {
    let mut out = vec![face_card(p, f), name_place(s, p, f, mine), description(p, f), instructions(p, f, None)];
    out.extend(model(s, p, f, mine, true));
    out.extend(crate::bot_form::voice(p, f));
    if mine {
        out.push(advanced(s, p, f, bot, true));
    }
    out
}

/// A part's page, or none when the bot has no such part (any more).
fn part_body(s: &Host, p: &Pal, bot: Option<&Bot>, mine: bool, part: Part) -> Option<Vec<El>> {
    let f = &s.bot_panel;
    let one = |e: El| Some(vec![e]);
    match part {
        Part::Look => Some(vec![section_title(p, "t-look", t!("botpage_look")), face_card(p, f)]),
        Part::Instructions => one(instructions(p, f, bot)),
        Part::Model => Some([vec![section_title(p, "t-model", t!("botpage_model"))], model(s, p, f, mine, false)].concat()),
        Part::Voice => crate::bot_form::voice(p, f).and_then(one),
        Part::Notes => crate::settings::note_rows::bot_card(p, f).map(|c| vec![section_title(p, "t-notes", t!("botpage_notes")), c]),
        Part::Tables => f.tables.as_deref().map(|list| vec![crate::tables::section(p, f, list)]),
        Part::FollowUps => f.follow_ups.as_deref().map(|list| vec![follow_ups(p, list)]),
        Part::Mail => crate::bot_mail::section(p, f).and_then(one),
        Part::ChatApps => crate::chatapps::list(p, f).and_then(one),
        Part::Sharing => mine.then(|| vec![shares(s, p)]),
        Part::Advanced => mine.then(|| vec![advanced(s, p, f, bot, false)]),
        Part::Limits => f.limits.as_ref().map(|l| vec![limits(p, f, l)]),
        Part::SecondYes => crate::second_yes::section(p, f).and_then(one),
        Part::Reviews => crate::conversation_reviews::section(p, f).and_then(one),
    }
}

/// A part's header: the way back to the bot's settings, whose name it keeps, and the save for a part that waits for it.
fn part_header(p: &Pal, heading: String, save: Option<El>) -> El {
    row()
        .key("bot-page-header")
        .w_full()
        .h(shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .child(round(p, "bot-part-back", &shell::CHEVRON_LEFT, t!("botpage_back")).on_press(|s: &mut Host| s.bot_part = None))
        .child(text(heading).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .children(save)
}

/// The settings in groups: how it works, what it keeps, who and where it talks, and the rules it runs under.
fn groups(p: &Pal, f: &BotPanel, mine: bool) -> Vec<El> {
    let has = |part: Part| part_available(p, f, mine, part);
    let count = |n: Option<usize>| n.map(|n| n.to_string());
    let model = format!(
        "{} · {}",
        crate::bot_form::engine_name(f.engine.as_deref()),
        filled(&f.model.text).unwrap_or_else(|| t!("botpage_engine_default").to_owned())
    );
    let work = [
        (Part::Instructions, t!("botpage_instructions"), &shell::SCROLL_TEXT, None),
        (Part::Model, t!("botpage_model"), &shell::CPU, Some(model)),
        (Part::Voice, t!("bot_form_voice"), &shell::VOLUME, None),
    ];
    let keeps = [
        (Part::Notes, t!("botpage_notes"), &shell::STICKY_NOTE, count(f.notes.as_ref().map(|n| n.notes.len()))),
        (Part::Tables, t!("tables_title"), &shell::LAYOUT_GRID, count(f.tables.as_ref().map(Vec::len))),
        (Part::FollowUps, t!("botpage_follow_ups"), &shell::CLOCK, count(f.follow_ups.as_ref().map(Vec::len))),
        (Part::Mail, t!("bot_mail_title"), &shell::MAIL_OPEN, None),
    ];
    let reach = [
        (Part::ChatApps, t!("chatapps_title"), &shell::MESSAGE_SQUARE_TEXT, None),
        (Part::Sharing, t!("botpage_sharing"), &shell::USERS, None),
    ];
    let rules = [
        (Part::Advanced, t!("botpage_advanced"), &shell::SLIDERS, None),
        (Part::Limits, t!("botpage_limits"), &shell::CREDIT_CARD, None),
        (Part::SecondYes, t!("second_title"), &shell::SHIELD_CHECK, None),
        (Part::Reviews, t!("reviews_title"), &shell::HISTORY, None),
    ];
    let mut out = Vec::new();
    for (key, title, list) in [
        ("group-work", t!("botpage_group_work"), &work[..]),
        ("group-keeps", t!("botpage_group_keeps"), &keeps[..]),
        ("group-reach", t!("botpage_group_reach"), &reach[..]),
        ("group-rules", t!("botpage_group_rules"), &rules[..]),
    ] {
        let rows: Vec<El> =
            list.iter().filter(|(part, ..)| has(*part)).map(|(part, label, glyph, value)| part_row(p, &f.bot, *part, label, glyph, value.clone())).collect();
        if !rows.is_empty() {
            out.push(crate::settings::card(p, key, Some(title), None, rows));
        }
    }
    out
}

/// Whether the bot has this part to open: some are only its owner's, some only on a server that has them.
fn part_available(p: &Pal, f: &BotPanel, mine: bool, part: Part) -> bool {
    match part {
        Part::Look | Part::Instructions | Part::Model => true,
        Part::Voice => crate::bot_form::voice(p, f).is_some(),
        Part::Notes => f.notes.is_some(),
        Part::Tables => f.tables.is_some(),
        Part::FollowUps => f.follow_ups.is_some(),
        Part::Mail => crate::bot_mail::section(p, f).is_some(),
        Part::ChatApps => crate::chatapps::list(p, f).is_some(),
        Part::Sharing | Part::Advanced => mine,
        Part::Limits => f.limits.is_some(),
        Part::SecondYes => crate::second_yes::section(p, f).is_some(),
        Part::Reviews => crate::conversation_reviews::section(p, f).is_some(),
    }
}

/// One row of a group: what the part is, what it is set to where that is short, and the way into it.
fn part_row(p: &Pal, bot: &str, part: Part, label: &str, glyph: &'static Icon, value: Option<String>) -> El {
    let bot = bot.to_owned();
    let mut controls: Vec<El> = value.map(|v| crate::settings::value(p, v)).into_iter().collect();
    controls.push(icon(&shell::CHEVRON_RIGHT, 16.0).color(p.muted));
    crate::settings::item(p, &format!("part-{part:?}"), Some(el().key("glyph").child(icon(glyph, 18.0).color(p.muted))), label, None, controls)
        .role("button")
        .label(label.to_owned())
        .hover(p.layer2)
        .on_press(move |s: &mut Host| s.bot_part = Some((bot.clone(), part)))
}
