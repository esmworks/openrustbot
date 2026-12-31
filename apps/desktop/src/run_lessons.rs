//! What a bot's finished tasks and routine runs taught. How often its work is gone over is set with its notes, where
//! its owner turns it on; the notes suggested from it show there and on the Memory page, each with the work and the
//! words it rests on, and are kept only when they are accepted.

use crate::botpage::{input, labelled};
use crate::panels::choice;
use crate::text::t;
use crate::{Host, Incoming};
use protocol::{AcceptNoteSuggestion, LessonsEvery, NoteSuggestion, RunLessons, WorkKind, WorkSource};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub(crate) struct Lessons {
    /// The bot whose page is open, and its setting; none for one that is not the person's, and on an older server.
    bot: String,
    setting: Option<RunLessons>,
    list: Vec<NoteSuggestion>,
    /// The one whose words the person writes over.
    edit: Option<(String, TextEdit)>,
    /// The one being accepted: a second press waits for the answer.
    busy: Option<String>,
}

pub(crate) enum Got {
    Setting(String, RunLessons),
    List(Vec<NoteSuggestion>),
    /// The bot whose note was kept.
    Accepted(String),
    Refused(String),
}

/// The piece of work a suggestion came from, in words.
pub(crate) fn from(w: &WorkSource) -> String {
    match w.kind {
        WorkKind::Run => t!("lessons_from_run", name = w.name),
        WorkKind::Task | WorkKind::Unknown => t!("lessons_from_task", name = w.name),
    }
}

/// How often the bot's work is gone over, under its notes.
pub(crate) fn setting(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    let read = s.lessons.setting.as_ref().filter(|_| s.lessons.bot == bot)?;
    let all = [(LessonsEvery::Off, t!("lessons_off")), (LessonsEvery::Daily, t!("lessons_daily")), (LessonsEvery::Weekly, t!("lessons_weekly"))];
    let chips = all.into_iter().enumerate().map(|(i, (every, words))| choice(p, &format!("lessons-{i}"), words, read.every == every).on_press(move |s: &mut Host| s.set_lessons(every)));
    let mut body = col().key("lessons").w_full().gap(8.0).child(row().key("chips").w_full().gap(8.0).flex_wrap().children(chips));
    let small = |words: String| text(words).font(type_::LABEL).color(p.muted).wrap();
    if let Some(why) = &read.why_not {
        body = body.child(small(why.clone()));
    } else if read.every != LessonsEvery::Off {
        body = body.children(read.looked_at.map(|at| small(t!("lessons_looked", when = crate::shell::day_label(at, s.now_ms)))));
        body = body.children(read.error.as_ref().map(|why| small(t!("lessons_error", why = why)).color(p.danger)));
    }
    Some(crate::settings::card(p, "lessons-card", Some(t!("lessons_title")), Some(t!("lessons_hint").into()), vec![crate::botpage::parts::block("lessons", body)]))
}

/// The notes suggested for one bot, over its notes.
pub(crate) fn on_page(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    card(s, p, s.lessons.list.iter().filter(|x| x.bot == bot).map(|x| (x, None)))
}

/// Those of every bot, with whose they are.
pub(crate) fn everywhere(s: &Host, p: &Pal) -> Option<El> {
    let name = |id: &str| s.store.bots().iter().find(|b| b.id == id).map(|b| b.name.clone());
    card(s, p, s.lessons.list.iter().map(|x| (x, name(&x.bot))))
}

fn card<'a>(s: &Host, p: &Pal, list: impl Iterator<Item = (&'a NoteSuggestion, Option<String>)>) -> Option<El> {
    let rows: Vec<El> = list.map(|(x, bot)| col().key(format!("lesson-{}", x.id)).w_full().px(16.0).py(12.0).child(one(s, p, x, bot))).collect();
    (!rows.is_empty()).then(|| crate::settings::card(p, "lessons-notes", Some(t!("lessons_notes_title")), Some(t!("lessons_notes_hint").into()), rows))
}

fn one(s: &Host, p: &Pal, x: &NoteSuggestion, bot: Option<String>) -> El {
    let key = |what: &str| format!("lesson-{what}-{}", x.id);
    let small = TextStyle::new(13.0, 400.0);
    let said = [bot, Some(from(&x.work)), Some(crate::shell::day_label(x.work.at, s.now_ms))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let mut c = col().key(key("card")).w_full().gap(8.0).child(text(said).font(type_::LABEL).color(p.muted).wrap());
    if let Some(before) = &x.before {
        c = c.child(text(format!("− {before}")).font(small).color(p.danger).wrap());
    }
    let edit = s.lessons.edit.as_ref().filter(|(id, _)| *id == x.id).map(|(_, words)| words);
    if edit.is_none() {
        let words = if x.before.is_some() { format!("+ {}", x.text) } else { x.text.clone() };
        c = c.child(text(words).font(small).color(if x.before.is_some() { p.success } else { p.text }).wrap());
    }
    if !x.reason.is_empty() {
        c = c.child(text(x.reason.clone()).font(small).color(p.muted).wrap());
    }
    c = c.child(text(format!("“{}”", x.quote)).font(small).color(p.muted).wrap());
    if x.stale {
        c = c.child(text(t!("lessons_stale")).font(small).color(p.danger).wrap());
    }
    let free = s.lessons.busy.is_none();
    let mut buttons = row().key(key("actions")).w_full().gap(8.0);
    if let Some(chat) = x.work.chat.clone() {
        buttons = buttons.child(button(p, &key("chat"), t!("suggested_open_chat"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.open_chat_link(&chat)));
    }
    buttons = buttons.child(spacer());
    let id = x.id.clone();
    if let Some(words) = edit {
        let field = input(p, "lesson-words", t!("lessons_words"), "", words, true, |s| &mut s.lessons.edit.get_or_insert_with(Default::default).1);
        c = c.child(labelled(p, "lesson-words", t!("lessons_words"), None).child(field));
        let ready = free && !words.text.trim().is_empty();
        buttons = buttons
            .child(button(p, &key("cancel"), t!("suggested_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.lessons.edit = None))
            .child(button(p, &key("save"), t!("lessons_keep"), Variant::Submit, None, ready).on_press(move |s: &mut Host| s.keep_lesson(&id)));
        return c.child(buttons);
    }
    let gone = id.clone();
    buttons = buttons.child(button(p, &key("dismiss"), t!("suggested_dismiss"), Variant::Ghost, None, free).on_press(move |s: &mut Host| s.dismiss_lesson(&gone)));
    if !x.stale {
        let (open, words) = (id.clone(), x.text.clone());
        buttons = buttons
            .child(button(p, &key("edit"), t!("suggested_edit"), Variant::Neutral, None, free).on_press(move |s: &mut Host| s.lessons.edit = Some((open.clone(), TextEdit::new(&words)))))
            .child(button(p, &key("keep"), t!("lessons_keep"), Variant::Submit, None, free).on_press(move |s: &mut Host| s.keep_lesson(&id)));
    }
    c.child(buttons)
}

impl Host {
    pub(crate) fn load_run_lessons(&mut self, bot: &str) {
        (self.lessons.bot, self.lessons.setting) = (bot.to_owned(), None);
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.run_lessons(&bot).await.ok().map(|read| Incoming::Lessons(Got::Setting(bot, read))) });
    }

    /// Read quietly: a server from before them has none.
    pub(crate) fn load_note_suggestions(&mut self) {
        let api = self.api.clone();
        self.spawn(async move { api.note_suggestions().await.ok().map(|l| Incoming::Lessons(Got::List(l))) });
    }

    fn set_lessons(&mut self, every: LessonsEvery) {
        let (api, bot) = (self.api.clone(), self.lessons.bot.clone());
        self.spawn(async move {
            Some(Incoming::Lessons(match api.set_run_lessons(&bot, every).await {
                Ok(read) => Got::Setting(bot, read),
                Err(e) => Got::Refused(format!("{e:#}")),
            }))
        });
    }

    fn keep_lesson(&mut self, id: &str) {
        let Some(x) = self.lessons.list.iter().find(|x| x.id == id).filter(|_| self.lessons.busy.is_none()) else { return };
        let (api, id, bot) = (self.api.clone(), id.to_owned(), x.bot.clone());
        let edit = AcceptNoteSuggestion { text: self.lessons.edit.as_ref().filter(|(of, _)| *of == id).map(|(_, words)| words.text.clone()) };
        self.lessons.busy = Some(id.clone());
        self.spawn(async move {
            Some(Incoming::Lessons(match api.accept_note_suggestion(&id, &edit).await {
                Ok(_) => Got::Accepted(bot),
                Err(e) => Got::Refused(format!("{e:#}")),
            }))
        });
    }

    fn dismiss_lesson(&mut self, id: &str) {
        self.lessons.list.retain(|x| x.id != id);
        let (api, id) = (self.api.clone(), id.to_owned());
        self.spawn(async move { api.dismiss_note_suggestion(&id).await.err().map(|e| Incoming::Lessons(Got::Refused(format!("{e:#}")))) });
    }

    pub(crate) fn lessons_got(&mut self, got: Got) {
        match got {
            Got::Setting(bot, read) => {
                if self.lessons.bot == bot {
                    self.lessons.setting = Some(read);
                }
            }
            Got::List(list) => {
                // Words being written over one that was answered elsewhere have nothing to go into any more.
                if self.lessons.edit.as_ref().is_some_and(|(id, _)| !list.iter().any(|x| x.id == *id)) {
                    self.lessons.edit = None;
                }
                self.lessons.list = list;
            }
            Got::Accepted(bot) => {
                (self.lessons.busy, self.lessons.edit) = (None, None);
                self.load_note_suggestions();
                self.load_notes(Some(bot));
            }
            Got::Refused(why) => {
                self.lessons.busy = None;
                self.said = Some(t!("panels_failed", error = why));
                self.load_note_suggestions();
            }
        }
    }
}
