//! What the person's bots learned, on Settings › Memory: the skills they propose, which wait on the person, how much
//! each bot keeps, and what happened lately to its notes and skills (by the person, a bot, a review of a chat, the
//! weekly tidy-up or a skill given to every bot), each to take back while nothing changed it since.

use crate::panels::Loaded;
use crate::settings::{empty, note_rows};
use crate::text::{plural, t};
use crate::{Host, shell};
use protocol::{Learned, NoteChange, SkillChange};
use rune::{El, Tx};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The changes shown until more are asked for, and at most; the rest are older.
const FIRST: usize = 6;
const SHOWN: usize = 60;

pub(crate) fn load(s: &Host) {
    let api = s.api.clone();
    s.job(async move { Ok(Loaded::Learned(read(&api).await?)) });
    s.load_suggestions();
}

/// A server from before skills had a history tells only what happened to the notes.
async fn read(api: &client::Api) -> anyhow::Result<Learned> {
    match api.learned().await {
        Ok(learned) => Ok(learned),
        Err(_) => Ok(Learned { note_changes: api.note_history().await?.changes, ..Default::default() }),
    }
}

/// One change, whichever kind of thing it was made to.
enum Change<'a> {
    Note(&'a NoteChange),
    Skill(&'a SkillChange),
}

impl Change<'_> {
    fn at(&self) -> i64 {
        match self {
            Self::Note(c) => c.at,
            Self::Skill(c) => c.at,
        }
    }
}

/// The latest changes of both kinds, newest first.
fn changes(learned: &Learned) -> Vec<Change<'_>> {
    let mut all: Vec<Change<'_>> = learned.note_changes.iter().map(Change::Note).chain(learned.skill_changes.iter().map(Change::Skill)).collect();
    all.sort_by_key(|c| std::cmp::Reverse(c.at()));
    all.truncate(SHOWN);
    all
}

fn bot_name(s: &Host, bot: Option<&str>) -> Option<String> {
    bot.and_then(|b| s.store.bots().iter().find(|x| x.id == b)).map(|b| b.name.clone())
}

/// A note's change as its line reads: its words, then what was done, to which bot's notes, by whom and when.
fn note_line(s: &Host, c: &NoteChange) -> (String, String) {
    let what = match c.action.as_str() {
        "write" => t!("note_history_wrote"),
        "update" => t!("note_history_changed"),
        _ => t!("note_history_forgot"),
    };
    let who = match c.by.as_str() {
        "person" => t!("note_history_by_you").to_owned(),
        "review" => t!("note_history_by_review").to_owned(),
        "tidy" => t!("note_history_by_tidy").to_owned(),
        _ => t!("note_history_by_bot").to_owned(),
    };
    let words = match c.action.as_str() {
        "forget" => c.before.clone(),
        "update" => Some(format!("{} → {}", c.before.as_deref().unwrap_or_default(), c.after.as_deref().unwrap_or_default())),
        _ => c.after.clone(),
    }
    .unwrap_or_default();
    (words, hint(what, bot_name(s, c.bot.as_deref()), who, shell::day_label(c.at, s.now_ms)))
}

fn hint(what: &str, bot: Option<String>, who: String, when: String) -> String {
    [Some(what.to_owned()), bot, Some(who), Some(when)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// A skill's change: its name first, and what it said before and says after once the line is opened.
fn skill_line(c: &SkillChange, bot: Option<String>, when: &str) -> (String, String) {
    let (what, words) = match (&c.before, &c.after) {
        (None, after) => (t!("learned_skill_added"), after.clone().unwrap_or_default()),
        (Some(before), None) => (t!("learned_skill_gone"), before.clone()),
        (Some(before), Some(after)) => (t!("learned_skill_changed"), format!("{}\n{before}\n\n{}\n{after}", t!("learned_before"), t!("learned_after"))),
    };
    let who = match (c.by.as_str(), &c.who) {
        ("person", Some(who)) => who.clone(),
        ("person", None) => t!("note_history_by_you").to_owned(),
        ("shared", _) => t!("learned_by_shared").to_owned(),
        ("outside", _) => t!("learned_by_outside").to_owned(),
        _ => t!("note_history_by_bot").to_owned(),
    };
    (format!("{}\n\n{words}", c.name), hint(what, bot, who, when.to_owned()))
}

/// The skills the bots propose, whole and with their answers: they wait on the person, so they are never folded away.
pub(crate) fn proposals(s: &Host, p: &Pal) -> Option<El> {
    if s.suggestions.is_empty() {
        return None;
    }
    let rows = s
        .suggestions
        .iter()
        .map(|found| rune::col().key(format!("learned-proposal-{}", found.id)).w_full().px(12.0).py(12.0).child(crate::skills::suggestion(s, p, found, bot_name(s, Some(&found.bot)))))
        .collect();
    Some(crate::settings::card(p, "learned-proposals", Some(t!("learned_proposals")), Some(t!("learned_proposals_hint").into()), rows))
}

/// How much a bot keeps, under its name; none from a server that does not say.
pub(crate) fn counts(s: &Host, bot: &str) -> Option<String> {
    let found = s.settings.memory_page.learned.as_ref()?.bots.iter().find(|b| b.bot == bot)?;
    Some(format!("{} · {}", plural!("learned_notes", found.notes), plural!("learned_skills", found.skills)))
}

pub(crate) fn card(s: &Host, p: &Pal) -> Option<El> {
    let page = &s.settings.memory_page;
    let all = changes(page.learned.as_ref()?);
    let count = all.len();
    let mut rows: Vec<El> = all
        .iter()
        .take(if page.history_all { count } else { FIRST })
        .map(|c| {
            let (id, restorable, (words, hint)) = match c {
                Change::Note(c) => (&c.id, c.restorable, note_line(s, c)),
                Change::Skill(c) => (&c.id, c.restorable, skill_line(c, bot_name(s, Some(&c.bot)), &shell::day_label(c.at, s.now_ms))),
            };
            let skill = if let Change::Skill(c) = c { Some((c.bot.clone(), c.name.clone())) } else { None };
            let change = id.clone();
            let controls = if restorable {
                vec![button(p, &format!("note-undo-{id}"), t!("note_history_undo"), Variant::Neutral, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.take_back_learned(skill.clone(), change.clone());
                    tx.instant();
                })]
            } else {
                vec![]
            };
            let key = format!("note-change-{id}");
            let opened = page.reading.opened.as_deref() == Some(key.as_str());
            // Closed, a skill's line is its name: the start of its text says the same on each of its changes.
            let words = match c {
                Change::Skill(c) if !opened => c.name.clone(),
                _ => words,
            };
            note_rows::opening(p, &key, &words, hint, None, opened, controls)
        })
        .collect();
    if rows.is_empty() {
        rows.push(empty(p, "note-history-none", t!("note_history_none")));
    }
    if count > FIRST {
        let words = if page.history_all { t!("settings_notes_fewer").to_owned() } else { t!("learned_all_changes", count = count) };
        rows.push(note_rows::more(p, "note-history-more", words, |s| s.settings.memory_page.history_all = !s.settings.memory_page.history_all));
    }
    Some(crate::settings::card(p, "note-history", Some(t!("note_history_title")), Some(t!("note_history_hint").into()), rows))
}

impl Host {
    /// Takes back a change to a note, or to a skill of the bot named.
    fn take_back_learned(&self, skill: Option<(String, String)>, change: String) {
        let api = self.api.clone();
        self.job(async move {
            match skill {
                Some((bot, name)) => api.restore_skill_change(&bot, &name, &change).await?,
                None => api.restore_note_change(&change).await?,
            }
            Ok(Loaded::Learned(read(&api).await?))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_of_notes_and_skills_are_one_list_the_newest_first() {
        let note = |at| NoteChange { id: format!("n{at}"), at, ..Default::default() };
        let skill = |at| SkillChange { id: format!("s{at}"), at, ..Default::default() };
        let learned = Learned { note_changes: vec![note(9), note(3)], skill_changes: vec![skill(5)], ..Default::default() };
        assert_eq!(changes(&learned).iter().map(Change::at).collect::<Vec<_>>(), [9, 5, 3]);
    }

    #[test]
    fn a_skill_line_starts_with_its_name_and_says_who_changed_it() {
        crate::text::for_tests();
        let c = SkillChange { name: "rapor".into(), before: Some("Bir".into()), after: Some("İki".into()), by: "person".into(), who: Some("Ada".into()), ..Default::default() };
        let (words, hint) = skill_line(&c, Some("Muhasebe".into()), "bugün");
        assert!(words.starts_with("rapor\n") && words.contains("Bir") && words.contains("İki"), "{words}");
        assert_eq!(hint, "Beceri değişti · Muhasebe · Ada · bugün");
    }
}
