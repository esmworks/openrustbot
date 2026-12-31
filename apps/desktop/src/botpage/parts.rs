//! A bot's parts on their pages, laid out the way its settings are: cards of rows, each with what it is on the left
//! and what changes it on the right. A part that holds a list keeps each entry a row, so every page reads down one
//! edge instead of across fields and boxes of every width.

use super::input;
use crate::panels::BotPanel;
use crate::settings::{card, empty, item};
use crate::text::t;
use crate::{Host, shell, ui};
use protocol::{Bot, ShareLevel};
use rune::{El, TextStyle, Tx, el, icon, text};
use rune_kit::Select;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The width of a field on the right of a row, as wide as a picker there.
const FIELD_W: f32 = crate::bot_form::PICK_W;
/// A sum of money needs less.
const MONEY_W: f32 = 140.0;

/// A setting that is on or off: the whole row flips it.
pub(crate) fn switch_row(p: &Pal, key: &str, title: &str, hint: &str, on: bool) -> El {
    item(p, key, None, title, Some(hint.to_owned()), vec![shell::switch(p, &format!("{key}-switch"), on)]).role("switch").label(title.to_owned())
}

/// A setting with more than one control, or one wider than a row has room for, as a block of a card.
pub(crate) fn block(key: &str, inner: El) -> El {
    el().key(format!("{key}-block")).w_full().px(16.0).py(14.0).child(inner)
}

/// The instructions, written on the page or given by a document, with that document's address and what it last
/// brought, for a bot that was given one.
pub(super) fn instructions(p: &Pal, f: &BotPanel, bot: Option<&Bot>, now: i64) -> Vec<El> {
    let words = match bot.filter(|b| b.instructions_doc.is_some()) {
        Some(b) => crate::instructions_doc::from_doc(p, b.instructions.as_deref().unwrap_or("")),
        // Room to read a few paragraphs while they are written.
        None => input(p, "bot-instructions", t!("botpage_instructions"), t!("botpage_instructions_placeholder"), &f.instructions, true, |s| {
            &mut s.bot_panel.instructions
        })
        .min_h(320.0),
    };
    // The field is a box of its own; a card around it would only draw a second edge.
    let mut out = vec![words];
    if bot.is_some_and(|b| b.instructions_doc.is_some()) {
        out.push(card(p, "instructions-doc-card", None, None, vec![block("doc", crate::instructions_doc::field(p, f, bot, now))]));
    }
    out
}

/// The voice its replies are read in, with the button to hear it.
pub(super) fn voice(p: &Pal, f: &BotPanel) -> Option<Vec<El>> {
    let (select, listen) = crate::bot_form::voice_controls(p, f, 300.0)?;
    // What the voice is for is said under the page's title, which leaves the row room for the voice's long names.
    let row = item(p, "voice", None, t!("bot_form_voice"), None, vec![select, listen]);
    Some(vec![card(p, "voice-card", None, None, vec![row])])
}

/// What it runs on, which model and how hard it thinks; for a Claude bot, the account it uses and those it falls
/// back to.
pub(super) fn model(s: &Host, p: &Pal, f: &BotPanel, mine: bool) -> Vec<El> {
    let mut rows = crate::bot_form::model_rows(s, p, f);
    let accounts = mine.then(|| crate::accounts::bot_rows(s, p, f)).flatten();
    let backups = accounts.map(|(account, backups)| {
        rows.push(account);
        backups
    });
    let mut out = vec![card(p, "model-card", None, None, rows)];
    out.extend(backups);
    out
}

/// The bot's daily, monthly and per-turn limits, each beside what it spent, saved from the page's header.
pub(super) fn limits(p: &Pal, f: &BotPanel, l: &protocol::Limits) -> Vec<El> {
    let today = match l.today.limit_usd {
        Some(limit) => t!("botpage_spent_today_limit", spent = crate::usage::dollars(l.today.cost_usd), limit = crate::usage::dollars(limit)),
        None => t!("botpage_spent_today", spent = crate::usage::dollars(l.today.cost_usd)),
    };
    let month = match l.month.limit_usd {
        Some(limit) => t!("botpage_spent_month_limit", spent = crate::usage::dollars(l.month.cost_usd), limit = crate::usage::dollars(limit)),
        None => t!("botpage_spent_month", spent = crate::usage::dollars(l.month.cost_usd)),
    };
    let money = |key: &str, label: &str, value: &rune::TextEdit, get: fn(&mut Host) -> &mut rune::TextEdit| {
        input(p, key, label, "$", value, false, get).w(MONEY_W)
    };
    let rows = vec![
        item(p, "limit-day", None, t!("botpage_limit_day"), Some(today), vec![money("limit-day", t!("botpage_limit_day"), &f.limit_day, |s| &mut s.bot_panel.limit_day)]),
        item(p, "limit-month", None, t!("botpage_limit_month"), Some(month), vec![money("limit-month", t!("botpage_limit_month"), &f.limit_month, |s| {
            &mut s.bot_panel.limit_month
        })]),
        item(p, "limit-turn", None, t!("botpage_limit_turn"), Some(t!("botpage_limit_turn_hint").to_owned()), vec![money(
            "limit-turn",
            t!("botpage_limit_turn"),
            &f.limit_turn,
            |s| &mut s.bot_panel.limit_turn,
        )]),
    ];
    vec![card(p, "limits", None, None, rows)]
}

/// The limits' own save: they are kept apart from the bot's other settings.
pub(super) fn limits_save(p: &Pal) -> El {
    button(p, "limit-save", t!("botpage_save"), Variant::Submit, None, true).on_press(|s: &mut Host| s.save_bot_limits())
}

/// Who else may use the bot: everyone first, then each person, who either follows everyone or has a level of
/// their own.
pub(super) fn shares(s: &Host, p: &Pal) -> Vec<El> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let owner_id = s.store.bots().iter().find(|b| b.id == s.bot_panel.bot).and_then(|b| b.owner.as_deref()).or(me);
    let owner = s
        .people
        .iter()
        .find(|x| Some(x.id.as_str()) == owner_id)
        .map(|x| x.name.clone())
        .or_else(|| s.me.as_ref().map(|m| m.name.clone()))
        .unwrap_or_default();
    let others: Vec<&protocol::PersonInfo> = s.people.iter().filter(|x| Some(x.id.as_str()) != me).collect();
    let everyone = el().key("everyone-face").w(28.0).h(28.0).center().child(icon(&shell::USERS, 16.0).color(p.muted));
    let mut rows = vec![share_row(s, p, None, t!("botpage_everyone"), None, everyone)];
    for x in &others {
        rows.push(share_row(s, p, Some(x.id.clone()), &x.name, crate::sharing::guest_words(x), person_face(p, &x.name)));
    }
    if others.is_empty() {
        rows.push(empty(p, "no-people", t!("botpage_no_people")));
    }
    rows.extend(crate::sharing::invite(s, p));
    vec![card(p, "shares", None, Some(t!("botpage_sharing_hint", owner = owner)), rows)]
}

/// One row of the share list: who, what a guest is (`guest`), and a list of what they may do. "Everyone" leaves guests
/// out, and they only talk.
fn share_row(s: &Host, p: &Pal, person: Option<String>, name: &str, guest: Option<&str>, face: El) -> El {
    let key = person.clone().unwrap_or_else(|| "all".into());
    let levels: Vec<(&str, Option<ShareLevel>)> = if guest.is_some() {
        vec![(t!("botpage_level_none"), None), (t!("botpage_level_talk"), Some(ShareLevel::Talk))]
    } else if person.is_none() {
        vec![(t!("botpage_level_none"), None), (t!("botpage_level_talk"), Some(ShareLevel::Talk)), (t!("botpage_level_edit"), Some(ShareLevel::Edit))]
    } else {
        vec![(t!("botpage_level_same"), None), (t!("botpage_level_talk"), Some(ShareLevel::Talk)), (t!("botpage_level_edit"), Some(ShareLevel::Edit))]
    };
    let level = s.share_level(person.as_deref());
    let current = levels.iter().find(|(_, l)| *l == level).or(levels.first()).map_or("", |(w, _)| *w);
    let options: Vec<String> = levels.iter().map(|(w, _)| (*w).to_owned()).collect();
    let open = s.bot_panel.share_open.as_deref() == Some(key.as_str());
    let (toggle_key, who) = (key.clone(), person.clone());
    let select = Select::new(format!("share-{key}"), &options)
        .label(t!("botpage_share_label", name = name))
        .current(Some(current))
        .width(176.0)
        .menu_width(176.0)
        .open(open)
        .on_toggle(move |s: &mut Host| {
            let now = s.bot_panel.share_open.as_deref() == Some(toggle_key.as_str());
            s.bot_panel.share_open = (!now).then(|| toggle_key.clone());
        })
        .on_close(|s: &mut Host| s.bot_panel.share_open = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_panel.share_open = None;
            let want = levels.iter().find(|(w, _)| *w == chosen).and_then(|(_, l)| *l);
            s.set_share(who.clone(), want);
        });
    let mut trigger = el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    item(p, &format!("share-row-{key}"), Some(face), name, guest.map(str::to_owned), vec![trigger])
}

/// A person's initials in a small circle.
fn person_face(p: &Pal, name: &str) -> El {
    let initials: String =
        name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
    el().key("person-face")
        .w(28.0)
        .h(28.0)
        .radius(14.0)
        .fill(p.layer3)
        .center()
        .child(text(initials).font(TextStyle::new(11.0, 600.0)).color(p.text))
}

fn follow_up_time(ms: i64) -> String {
    let t = rune::LocalTime::at(ms);
    format!("{:02}.{:02}.{} {:02}:{:02}", t.day, t.month, t.year, t.hour, t.minute)
}

/// When a follow-up comes up: its time, or for one that waits for something, what it waits for, how often it is
/// looked at and until when, with the trouble of its last look.
fn follow_up_when(f: &protocol::FollowUp) -> String {
    let Some(w) = &f.watch else { return follow_up_time(f.due_at) };
    let what = match (w.kind, &w.holds) {
        (protocol::WatchKind::File, _) => t!("botpage_watch_file", file = w.target.clone()),
        (protocol::WatchKind::Page, Some(h)) => t!("botpage_watch_page_holds", page = w.target.clone(), words = h.replace('\n', "; ")),
        (protocol::WatchKind::Page, None) => t!("botpage_watch_page", page = w.target.clone()),
        (protocol::WatchKind::Mail, _) => t!("botpage_watch_mail", who = w.target.clone()),
        // A kind a newer server knows: what it watches, without saying for what.
        (protocol::WatchKind::Unknown, _) => w.target.clone(),
    };
    let mut out = format!("{what} · {}", t!("botpage_watch_every", minutes = w.every_minutes, until = follow_up_time(f.due_at)));
    if let Some(trouble) = &w.trouble {
        out = format!("{out} · {}", t!("botpage_watch_trouble", why = trouble.clone()));
    }
    out
}

/// What the bot keeps for itself to come back to: each wakes it once, in the chat it was set in, at its time. The
/// person can drop one. They are not routines and are not among them.
pub(super) fn follow_ups(p: &Pal, list: &[protocol::FollowUp]) -> Vec<El> {
    let rows = if list.is_empty() {
        vec![empty(p, "follow-ups-none", t!("botpage_no_follow_ups"))]
    } else {
        list.iter()
            .map(|f| {
                let id = f.id.clone();
                item(p, &format!("follow-up-{}", f.id), None, f.note.clone(), Some(follow_up_when(f)), vec![
                    button(p, &format!("follow-up-drop-{}", f.id), t!("botpage_drop"), Variant::Neutral, None, true)
                        .on_press(move |s: &mut Host| s.drop_follow_up(id.clone())),
                ])
            })
            .collect()
    };
    vec![card(p, "follow-ups", None, None, rows)]
}

/// A labelled field on a row's right, as wide as a picker there.
pub(crate) fn row_field(p: &Pal, key: &str, label: &str, placeholder: &str, value: &rune::TextEdit, get: fn(&mut Host) -> &mut rune::TextEdit) -> El {
    input(p, key, label, placeholder, value, false, get).w(FIELD_W)
}

