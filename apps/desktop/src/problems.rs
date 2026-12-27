//! Settings › Problems: what went wrong on the server, for its owner. The server keeps a line for each kind of
//! problem; the server's own errors and crashes come first, and what mostly needs nothing done (warnings, trouble
//! inside a library, those the owner silenced) is kept apart under them. A line opens to the last one's own words,
//! which can be copied with all that is needed to report it.

use crate::Host;
use crate::panels::Loaded;
use crate::settings::{card, empty, inline_field, item};
use crate::shell;
use crate::text::t;
use client::problems::utc;
use protocol::{Problem, ProblemApp, ProblemLevel, Problems, TurnReport};
use rune::tok::type_;
use rune::{El, TextEdit, Tx, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How many of each part show before "Show all".
const FIRST: usize = 6;

/// What came from the server: the list, or a failed answer's report, which is shown before anything goes.
pub enum Came {
    List(Result<Problems, String>),
    Report(TurnReport),
}

#[derive(Default)]
pub struct Page {
    pub list: Option<Problems>,
    /// Why the list did not come: an older server has none.
    error: Option<String>,
    find: TextEdit,
    /// The line whose words show.
    pub(crate) open: Option<i64>,
    /// Whether all show, of the errors and of the rest.
    all: [bool; 2],
}

impl Page {
    /// Whether the server answered, also when it has no list to give.
    pub(crate) fn answered(&self) -> bool {
        self.list.is_some() || self.error.is_some()
    }
}

fn level(p: &Problem) -> &'static str {
    match p.level {
        ProblemLevel::Crash => t!("problems_level_crash"),
        ProblemLevel::Error => t!("problems_level_error"),
        ProblemLevel::Warning | ProblemLevel::Unknown => t!("problems_level_warning"),
    }
}

/// Whose it is, when it is not the server's own.
fn app(p: &Problem) -> Option<&'static str> {
    match p.app {
        ProblemApp::Desktop => Some(t!("problems_app_desktop")),
        ProblemApp::Phone => Some(t!("problems_app_phone")),
        ProblemApp::Server | ProblemApp::Unknown => None,
    }
}

fn minor(p: &Problem) -> bool {
    p.muted || p.outside || matches!(p.level, ProblemLevel::Warning | ProblemLevel::Unknown)
}

/// The problem as it is copied: what someone who mends it asks for first.
fn report(p: &Problem) -> String {
    format!("{:?}: {}\n{}\n{}× · {} – {} · OpenRustBot {:?} {}", p.level, p.source, p.sample, p.count, utc(p.first_at), utc(p.last_at), p.app, p.version)
}

fn found(p: &Problem, find: &str) -> bool {
    let hay = format!("{} {} {}", p.kind, p.source, p.sample).to_lowercase();
    find.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

/// Whether the search shows: in a long list, and while it has words, which filter what shows however few are left.
fn searchable(count: usize, find: &str) -> bool {
    count > FIRST || !find.is_empty()
}

fn line(s: &Host, p: &Pal, x: &Problem) -> El {
    let id = x.id;
    let open = s.settings.problems.open == Some(id);
    let mut hint: Vec<String> = app(x).into_iter().map(Into::into).collect();
    hint.extend([level(x).to_owned(), format!("{}×", x.count), crate::routine::when_words(x.last_at)]);
    if x.muted {
        hint.push(t!("problems_muted").into());
    }
    let more = button(p, &format!("problem-open-{id}"), if open { t!("problems_close") } else { t!("problems_open") }, Variant::Ghost, None, true)
        .on_press(move |s: &mut Host| s.settings.problems.open = (!open).then_some(id));
    let head = item(p, &format!("problem-{id}"), None, x.kind.clone(), Some(hint.join(" · ")), vec![more]);
    if !open {
        return head;
    }
    let (words, muted) = (report(x), x.muted);
    let sends = s.settings.problems.list.as_ref().is_some_and(|l| l.reports).then(|| {
        let words = words.clone();
        button(p, &format!("problem-send-{id}"), t!("problems_send"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.asking = Some(crate::ui::Ask::Report(TurnReport { text: words.clone(), sends: true })))
    });
    let actions = row()
        .key("actions")
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(button(p, &format!("problem-copy-{id}"), t!("problems_copy"), Variant::Neutral, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
            tx.copy(words.clone());
            s.say(t!("problems_copied"), None);
        }))
        .children(sends)
        .child(button(p, &format!("problem-done-{id}"), t!("problems_done"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
            let api = s.api.clone();
            s.act(async move { Ok(Loaded::Problems(Came::List(Ok(api.clear_problems(Some(id)).await?)))) });
        }))
        .child(button(p, &format!("problem-mute-{id}"), if muted { t!("problems_unmute") } else { t!("problems_mute") }, Variant::Ghost, None, true).on_press(move |s: &mut Host| {
            let api = s.api.clone();
            s.act(async move { Ok(Loaded::Problems(Came::List(Ok(api.mute_problem(id, !muted).await?)))) });
        }));
    let from = t!("problems_from", source = x.source, first = crate::routine::when_words(x.first_at), version = x.version);
    col()
        .key(format!("problem-whole-{id}"))
        .w_full()
        .child(head)
        .child(
            col()
                .key("words")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(12.0)
                .child(col().key("sample").w_full().px(12.0).py(10.0).radius(10.0).fill(p.layer2).child(text(x.sample.clone()).color(p.text).wrap()))
                .child(text(from).font(type_::LABEL).color(p.muted).wrap())
                .child(actions),
        )
}

fn part(s: &Host, p: &Pal, which: usize, list: &[&Problem]) -> Vec<El> {
    let all = s.settings.problems.all.get(which).copied().unwrap_or_default();
    let mut rows: Vec<El> = list.iter().take(if all { usize::MAX } else { FIRST }).map(|x| line(s, p, x)).collect();
    if !all && list.len() > FIRST {
        let more = button(p, &format!("problems-all-{which}"), &t!("problems_all", count = list.len()), Variant::Ghost, None, true).on_press(move |s: &mut Host| {
            if let Some(all) = s.settings.problems.all.get_mut(which) {
                *all = true;
            }
        });
        rows.push(row().key(format!("problems-more-{which}")).w_full().px(8.0).py(8.0).child(more));
    }
    rows
}

pub(crate) fn section(s: &Host, p: &Pal) -> Vec<El> {
    if !s.owns_server() {
        return vec![card(p, "problems", None, None, vec![empty(p, "problems-owner", t!("problems_owner_only"))])];
    }
    let f = &s.settings.problems;
    let Some(list) = &f.list else {
        let words = f.error.as_ref().map_or_else(|| t!("problems_loading").to_owned(), |why| t!("problems_failed", why = why));
        return vec![card(p, "problems", None, None, vec![empty(p, "problems-none", &words)])];
    };
    let tells = list.tells;
    let switch = shell::switch(p, "problems-tell-switch", tells).on_press(move |s: &mut Host| {
        let api = s.api.clone();
        s.act(async move { Ok(Loaded::Problems(Came::List(Ok(api.tell_problems(!tells).await?)))) });
    });
    let mut out = vec![card(p, "problems-tell", None, None, vec![item(p, "problems-tell-row", None, t!("problems_tell"), Some(t!("problems_tell_hint").into()), vec![switch])])];
    if searchable(list.problems.len(), &f.find.text) {
        out.push(row().key("problems-find").w_full().child(inline_field(p, "problems-find", t!("problems_find"), &f.find, |s| &mut s.settings.problems.find, |_| {})));
    }
    let (rest, main): (Vec<&Problem>, Vec<&Problem>) = list.problems.iter().filter(|x| found(x, &f.find.text)).partition(|x| minor(x));
    let mut rows = part(s, p, 0, &main);
    if rows.is_empty() {
        rows.push(empty(p, "problems-none", if f.find.text.trim().is_empty() { t!("problems_none") } else { t!("problems_not_found") }));
    }
    out.push(card(p, "problems-main", Some(t!("problems_main")), Some(t!("problems_main_hint").into()), rows));
    if !rest.is_empty() {
        out.push(card(p, "problems-minor", Some(t!("problems_minor")), Some(t!("problems_minor_hint").into()), part(s, p, 1, &rest)));
    }
    // Not under a search: it would also clear what the search leaves out.
    if f.find.text.trim().is_empty() && list.problems.iter().any(|x| !x.muted) {
        let clear = button(p, "problems-clear", t!("problems_clear"), Variant::Ghost, None, true).on_press(|s: &mut Host| {
            let api = s.api.clone();
            s.act(async move { Ok(Loaded::Problems(Came::List(Ok(api.clear_problems(None).await?)))) });
        });
        out.push(row().key("problems-clear-row").w_full().child(spacer()).child(clear));
    }
    out
}

impl Host {
    /// As the settings open: what was searched and opened last time is gone.
    pub(crate) fn opening_problems(&mut self) {
        self.settings.problems = Page::default();
        self.load_problems();
    }

    pub(crate) fn load_problems(&self) {
        if !self.owns_server() {
            return;
        }
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Problems(Came::List(api.problems().await.map_err(|e| format!("{e:#}"))))) });
    }

    pub(crate) fn problems_loaded(&mut self, came: Came) {
        let list = match came {
            Came::List(list) => list,
            Came::Report(report) => return self.show_report(report),
        };
        let page = &mut self.settings.problems;
        match list {
            Ok(list) => (page.list, page.error) = (Some(list), None),
            Err(why) => (page.list, page.error) = (None, Some(why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_needs_nothing_done_is_kept_apart_and_a_report_says_where_it_came_from() {
        let own = Problem { level: ProblemLevel::Error, source: "server::chats".into(), kind: "cannot open chat …".into(), sample: "cannot open chat 5: gone".into(), version: "1.2.3".into(), count: 4, ..Default::default() };
        assert!(!minor(&own) && !minor(&Problem { level: ProblemLevel::Crash, ..own.clone() }));
        assert!(minor(&Problem { muted: true, ..own.clone() }) && minor(&Problem { outside: true, ..own.clone() }) && minor(&Problem { level: ProblemLevel::Warning, ..own.clone() }));
        assert!(searchable(FIRST + 1, "") && !searchable(FIRST, "") && searchable(1, "gone"));
        assert!(found(&own, "GONE chats") && !found(&own, "gone routine"));
        let words = report(&own);
        assert!(words.contains("server::chats") && words.contains("cannot open chat 5: gone") && words.contains("OpenRustBot Server 1.2.3") && words.contains("1970-01-01"), "{words}");
    }
}
