//! A bot's page laid out as a person reads it: who the bot is at the top, then its settings in a few short groups,
//! each row opening its part on a page of its own. Every part laid out on one page made it long and hard to find a
//! way around. A new bot is still one form, since everything it needs is written before it exists.

use super::{face_card, filled, input, labelled, note, page, parts, place, round, section_title};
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
    Webhooks,
    Github,
    Delegation,
    Sharing,
    Vault,
    Fallbacks,
    ServerAdmin,
    Servers,
    Advanced,
    History,
    Limits,
    Checks,
    Cases,
    SecondYes,
    Reviews,
}

impl Part {
    /// A part whose changes wait for the page's save, so its own page carries the save as well.
    fn saved_with_page(self) -> bool {
        matches!(self, Part::Look | Part::Instructions | Part::Model | Part::Voice | Part::Advanced)
    }

    /// The part's name, as its row in the groups and its page's title say it.
    fn title(self) -> &'static str {
        match self {
            Part::Look => t!("botpage_look"),
            Part::Instructions => t!("botpage_instructions"),
            Part::Model => t!("botpage_model"),
            Part::Voice => t!("bot_form_voice"),
            Part::Notes => t!("botpage_notes"),
            Part::Tables => t!("tables_title"),
            Part::FollowUps => t!("botpage_follow_ups"),
            Part::Mail => t!("bot_mail_title"),
            Part::ChatApps => t!("chatapps_title"),
            Part::Webhooks => t!("webhooks_title"),
            Part::Delegation => t!("delegation_title"),
            Part::Fallbacks => t!("fallbacks_title"),
            Part::ServerAdmin => t!("bot_admin_title"),
            Part::Servers => t!("linked_title"),
            Part::Sharing => t!("botpage_sharing"),
            Part::Vault => t!("settings_section_vault"),
            Part::Advanced => t!("botpage_advanced"),
            Part::History => t!("bot_history_title"),
            Part::Limits => t!("botpage_limits"),
            Part::Checks => t!("checks_title"),
            Part::Cases => t!("cases_title"),
            Part::Github => t!("github_title"),
            Part::SecondYes => t!("second_title"),
            Part::Reviews => t!("reviews_title"),
        }
    }

    /// What the part is for, under its page's title; a part whose cards say it themselves has none.
    fn hint(self) -> Option<&'static str> {
        match self {
            Part::Voice => Some(t!("bot_form_voice_hint")),
            Part::Tables => Some(t!("tables_hint")),
            Part::FollowUps => Some(t!("botpage_follow_ups_hint")),
            Part::Mail => Some(t!("bot_mail_hint")),
            Part::ChatApps => Some(t!("chatapps_hint")),
            Part::Webhooks => Some(t!("webhooks_hint")),
            Part::Delegation => Some(t!("delegation_hint")),
            Part::Fallbacks => Some(t!("fallbacks_hint")),
            Part::ServerAdmin => Some(t!("bot_admin_hint")),
            Part::Servers => Some(t!("linked_hint")),
            Part::Vault => Some(t!("access_hint")),
            Part::History => Some(t!("bot_history_hint")),
            Part::Limits => Some(t!("botpage_limits_hint")),
            Part::Checks => Some(t!("checks_hint")),
            Part::Cases => Some(t!("cases_hint")),
            Part::Github => Some(t!("github_hint")),
            Part::SecondYes => Some(t!("second_hint")),
            Part::Reviews => Some(t!("reviews_hint")),
            _ => None,
        }
    }
}

impl Host {
    /// A bot's page opens on its settings, not on the part it showed last, with its chat counted as seen.
    pub(crate) fn opening_bot_page(&mut self, id: &str) {
        self.mark_seen();
        self.load_vault_access(id);
        self.load_webhooks(id);
        self.load_delegation(id);
        self.load_checks(id);
        self.load_cases(id);
        self.load_run_lessons(id);
        self.load_github(id);
        self.load_fallbacks(id);
        self.load_bot_admin(id);
        self.load_history(id);
        self.read_links();
        self.bot_part = None;
    }

    /// A bot's page opened on its notes. Only the person's Memory page leads there: a bot's settings hold what the
    /// person sets, and its notes are what it wrote itself.
    pub(crate) fn open_bot_notes(&mut self, id: &str) {
        self.open_bot(id);
        self.settings.memory_page.reading = Default::default();
        self.bot_part = Some((id.to_owned(), Part::Notes));
    }

    /// A bot's page opened on the other servers it is on.
    pub(crate) fn open_bot_servers(&mut self, id: &str) {
        self.open_bot(id);
        self.bot_part = Some((id.to_owned(), Part::Servers));
    }

    /// Back from a part to where it was opened: the bot's notes from the Memory page, the rest from its settings.
    fn leave_bot_part(&mut self) {
        if self.bot_part.take().is_some_and(|(_, part)| part == Part::Notes) {
            self.open_memory_advanced();
        }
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
        let save = match part {
            Part::Limits => Some(parts::limits_save(p)),
            _ if part.saved_with_page() => save(),
            _ => None,
        };
        let header = part_header(p, heading, save);
        let mut top = col().key("part-top").w_full().gap(4.0).child(section_title(p, "part-title", part.title()));
        if let Some(hint) = part.hint() {
            top = top.child(text(hint).font(type_::LABEL).color(p.muted).wrap());
        }
        // A stage of its own, so the part opens at its top and the settings keep where they were scrolled.
        return page(s, p, header, [vec![top], body].concat()).key("bot-part-stage");
    }
    let mut sections = Vec::new();
    if !editable {
        sections.push(note(p, "note-readonly", t!("botpage_readonly")));
    }
    if creating {
        sections.extend(new_bot_form(s, p, f, mine));
    } else {
        sections.push(identity(s, p, f, mine));
        sections.extend(groups(s, p, f, mine, bot.is_some_and(|b| b.assistant)));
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
    let place = (mine && !s.is_assistant(&f.bot)).then(|| place(s, p, f));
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

fn instructions(p: &Pal, f: &BotPanel) -> El {
    labelled(p, "instructions", t!("botpage_instructions"), None).child(input(
        p,
        "bot-instructions",
        t!("botpage_instructions"),
        t!("botpage_instructions_placeholder"),
        &f.instructions,
        true,
        |s| &mut s.bot_panel.instructions,
    ))
}

fn advanced(s: &Host, p: &Pal, f: &BotPanel, b: &Bot) -> Vec<El> {
    let profile = crate::browser_profiles::bot_picker(p, f, crate::bot_form::PICK_W);
    let here = s.open == crate::servers::Open::Here;
    crate::bot_form::advanced_page(p, f, b, profile, here)
}

/// A new bot's page: everything it is made with, on one page.
fn new_bot_form(s: &Host, p: &Pal, f: &BotPanel, mine: bool) -> Vec<El> {
    let mut out = vec![face_card(p, f), name_place(s, p, f, mine), description(p, f), instructions(p, f)];
    out.push(crate::bot_form::engine_and_model(s, p, f, true));
    out.extend(crate::bot_form::effort(s, p, f));
    out.extend(crate::bot_form::voice(p, f));
    if mine {
        out.push(crate::bot_form::advanced(p, f));
    }
    out
}

/// A part's cards, under the title its page gives it, or none when the bot has no such part (any more).
fn part_body(s: &Host, p: &Pal, bot: Option<&Bot>, mine: bool, part: Part) -> Option<Vec<El>> {
    let f = &s.bot_panel;
    let one = |e: El| Some(vec![e]);
    match part {
        Part::Look => one(face_card(p, f)),
        Part::Instructions => Some(crate::instruction_suggestions::on_page(s, p, &f.bot).into_iter().chain(parts::instructions(p, f, bot, s.now_ms)).collect()),
        Part::Model => Some(parts::model(s, p, f, mine)),
        Part::Voice => parts::voice(p, f),
        Part::Notes => crate::settings::note_rows::bot_card(s, p, f)
            .map(|notes| crate::run_lessons::on_page(s, p, &f.bot).into_iter().chain([notes]).chain(crate::run_lessons::setting(s, p, &f.bot)).collect()),
        Part::Tables => f.tables.as_deref().map(|list| vec![crate::tables::section(p, f, list)]),
        Part::FollowUps => f.follow_ups.as_deref().map(|list| parts::follow_ups(p, list)),
        Part::Mail => crate::bot_mail::section(p, f).and_then(one),
        Part::ChatApps => crate::chatapps::list(p, f).and_then(one),
        Part::Sharing => (mine && !bot.is_some_and(|b| b.assistant)).then(|| parts::shares(s, p)),
        Part::Webhooks => crate::bot_webhooks::page(s, p, &f.bot),
        Part::Delegation => crate::delegation::page(s, p, &f.bot),
        Part::Checks => crate::task_checks::page(s, p, &f.bot),
        Part::Cases => crate::behaviour_cases::page(s, p, &f.bot),
        Part::Github => crate::github_repos::page(s, p, &f.bot),
        Part::Fallbacks => crate::fallbacks::page(s, p, &f.bot),
        Part::ServerAdmin => crate::bot_admin::page(s, p, &f.bot),
        Part::Servers => crate::servers::linked::page(s, p, &f.bot).filter(|_| mine),
        Part::Vault => crate::vault_access::bot_page(s, p, &f.bot),
        Part::Advanced => bot.filter(|_| mine).map(|b| advanced(s, p, f, b)),
        Part::History => crate::bot_history::page(s, p, &f.bot),
        Part::Limits => f.limits.as_ref().map(|l| parts::limits(p, f, l)),
        Part::SecondYes => crate::second_yes::section(p, f).and_then(one),
        Part::Reviews => crate::conversation_reviews::section(p, f),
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
        .child(round(p, "bot-part-back", &shell::CHEVRON_LEFT, t!("botpage_back")).on_press(|s: &mut Host| s.leave_bot_part()))
        .child(text(heading).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .children(save)
}

/// The settings in groups: how it works, what it keeps, who and where it talks, and the rules it runs under.
fn groups(s: &Host, p: &Pal, f: &BotPanel, mine: bool, assistant: bool) -> Vec<El> {
    let (vault, webhooks) = (crate::vault_access::of_bot(s, &f.bot), crate::bot_webhooks::count(s, &f.bot));
    let (delegation, fallbacks) = (crate::delegation::of_bot(s, &f.bot), crate::fallbacks::of_bot(s, &f.bot));
    let (admin, servers) = (crate::bot_admin::of_bot(s, &f.bot), crate::servers::linked::of_bot(s, &f.bot));
    let (history, checks) = (crate::bot_history::of_bot(s, &f.bot), crate::task_checks::of_bot(s, &f.bot));
    let cases = crate::behaviour_cases::of_bot(s, &f.bot);
    let github = crate::github_repos::of_bot(s, &f.bot);
    let has = |part: Part| {
        part_available(p, f, mine, part)
            && match part {
                // The assistant is the person's alone, so there is nobody to share it with.
                Part::Sharing => !assistant,
                Part::Vault => vault.is_some(),
                Part::Webhooks => webhooks.is_some(),
                Part::Delegation => delegation.is_some(),
                Part::Fallbacks => fallbacks.is_some(),
                Part::ServerAdmin => admin.is_some(),
                Part::History => history.is_some(),
                Part::Checks => checks.is_some(),
                Part::Cases => cases.is_some(),
                Part::Github => github.is_some(),
                // Every server has an assistant of its own already.
                Part::Servers => servers.is_some() && !assistant,
                _ => true,
            }
    };
    let count = |n: Option<usize>| n.map(|n| n.to_string());
    let model = format!(
        "{} · {}",
        crate::bot_form::engine_name(f.engine.as_deref()),
        filled(&f.model.text).unwrap_or_else(|| t!("botpage_engine_default").to_owned())
    );
    let work = [
        (Part::Instructions, Part::Instructions.title(), &shell::SCROLL_TEXT, crate::instruction_suggestions::of_bot(s, &f.bot)),
        (Part::Model, Part::Model.title(), &shell::CPU, Some(model)),
        (Part::Fallbacks, Part::Fallbacks.title(), &shell::HISTORY, fallbacks.clone()),
        (Part::Voice, Part::Voice.title(), &shell::VOLUME, None),
    ];
    let keeps = [
        (Part::Tables, Part::Tables.title(), &shell::LAYOUT_GRID, count(f.tables.as_ref().map(Vec::len))),
        (Part::FollowUps, Part::FollowUps.title(), &shell::CLOCK, count(f.follow_ups.as_ref().map(Vec::len))),
        (Part::Mail, Part::Mail.title(), &shell::MAIL_OPEN, None),
    ];
    let reach = [
        (Part::ChatApps, Part::ChatApps.title(), &shell::MESSAGE_SQUARE_TEXT, None),
        (Part::Delegation, Part::Delegation.title(), &shell::BOT, delegation.clone()),
        (Part::Webhooks, Part::Webhooks.title(), &shell::WEBHOOK, count(webhooks)),
        (Part::Github, Part::Github.title(), &shell::LAYOUT_GRID, github.clone()),
        (Part::Sharing, Part::Sharing.title(), &shell::USERS, None),
        (Part::Servers, Part::Servers.title(), &shell::SERVER, servers.clone()),
    ];
    let rules = [
        (Part::Vault, Part::Vault.title(), &shell::KEY_ROUND, vault.clone()),
        (Part::ServerAdmin, Part::ServerAdmin.title(), &shell::SERVER, admin.clone()),
        (Part::Advanced, Part::Advanced.title(), &shell::SLIDERS, None),
        (Part::Limits, Part::Limits.title(), &shell::CREDIT_CARD, None),
        (Part::Checks, Part::Checks.title(), &shell::CHECK, checks.clone()),
        (Part::Cases, Part::Cases.title(), &shell::EYE, cases.clone()),
        (Part::History, Part::History.title(), &shell::HISTORY, history.clone()),
        (Part::SecondYes, Part::SecondYes.title(), &shell::SHIELD_CHECK, None),
        (Part::Reviews, Part::Reviews.title(), &shell::HISTORY, None),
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
        Part::Look | Part::Instructions | Part::Model | Part::Vault | Part::Webhooks | Part::Delegation | Part::Fallbacks | Part::ServerAdmin | Part::History | Part::Checks | Part::Cases | Part::Github => true,
        Part::Voice => crate::bot_form::voice(p, f).is_some(),
        Part::Notes => f.notes.is_some(),
        Part::Tables => f.tables.is_some(),
        Part::FollowUps => f.follow_ups.is_some(),
        Part::Mail => crate::bot_mail::section(p, f).is_some(),
        Part::ChatApps => crate::chatapps::list(p, f).is_some(),
        Part::Sharing | Part::Advanced | Part::Servers => mine,
        Part::Limits => f.limits.is_some(),
        Part::SecondYes => crate::second_yes::section(p, f).is_some(),
        Part::Reviews => crate::conversation_reviews::section(p, f).is_some(),
    }
}

/// One row of a group: what the part is, what it is set to where that is short, and the way into it.
fn part_row(p: &Pal, bot: &str, part: Part, label: &str, glyph: &'static Icon, value: Option<String>) -> El {
    let bot = bot.to_owned();
    let mut controls: Vec<El> = value.map(|v| crate::settings::value(p, v)).into_iter().collect();
    controls.push(icon(&shell::CHEVRON_RIGHT, 16.0).mirror_in_rtl().color(p.muted));
    crate::settings::item(p, &format!("part-{part:?}"), Some(el().key("glyph").child(icon(glyph, 18.0).color(p.muted))), label, None, controls)
        .role("button")
        .label(label.to_owned())
        .hover(p.layer2)
        .on_press(move |s: &mut Host| {
            // What was changed on this page since it opened is a version too.
            if part == Part::History {
                s.load_history(&bot);
            }
            s.bot_part = Some((bot.clone(), part));
        })
}
