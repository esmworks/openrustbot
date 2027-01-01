//! What an import would do or did, as lines a person reads in their language.

use super::Plan;
use i18n::{Key, Locale, Text};

pub enum Line {
    Say(Text),
    /// A text whose `why` is a text of its own.
    Because { key: Key, values: Vec<(&'static str, String)>, why: Text },
    /// A bot or routine (`key` names which) that comes over without some of what it had.
    Without { key: Key, name: String, what: Vec<Text> },
    /// Something that stays behind, and how many.
    Left(Key, usize),
}

impl Line {
    pub fn say(key: Key, values: Vec<(&'static str, String)>) -> Line {
        Line::Say(Text::with(key, values))
    }

    fn render(&self, locale: Locale) -> String {
        match self {
            Line::Say(text) => text.render(locale),
            Line::Because { key, values, why } => {
                let values = values.iter().cloned().chain([("why", why.render(locale))]);
                Text::with(*key, values).render(locale)
            }
            Line::Without { key, name, what } => {
                let what = what.iter().map(|w| w.render(locale)).collect::<Vec<_>>().join(", ");
                Text::with(*key, [("name", name.clone()), ("what", what)]).render(locale)
            }
            Line::Left(what, count) => Text::with(Key::ImportLeftBehind, [("what", Text::from(*what).render(locale)), ("count", count.to_string())]).render(locale),
        }
    }
}

/// The files of the bots' folders, which come only when they are asked for; none when there are none.
pub(super) fn folders(plan: &Plan) -> Option<Line> {
    let bytes = plan.files.iter().map(|f| f.size).sum();
    (!plan.files.is_empty()).then(|| Line::say(Key::TransferFilesHold, vec![("count", plan.files.len().to_string()), ("size", size(bytes))]))
}

/// In the unit that reads best, the same in every language.
fn size(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= MB => format!("{} MB", b.div_ceil(MB)),
        b => format!("{} KB", b.div_ceil(1 << 10)),
    }
}

/// How many records there are of each kind.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    pub bots: usize,
    pub notes: usize,
    pub skills: usize,
    pub routines: usize,
    pub connections: usize,
    pub files: usize,
}

impl Counts {
    fn said(&self, key: Key) -> Line {
        Line::say(key, vec![
            ("bots", self.bots.to_string()),
            ("notes", self.notes.to_string()),
            ("skills", self.skills.to_string()),
            ("routines", self.routines.to_string()),
            ("connections", self.connections.to_string()),
        ])
    }
}

pub struct Report {
    pub counts: Counts,
    lines: Vec<Line>,
}

impl Report {
    pub(super) fn before(plan: Plan) -> Report {
        let counts = Counts {
            bots: plan.data.bots.len(),
            notes: plan.data.notes.len(),
            skills: plan.skills.len(),
            routines: plan.data.routines.len(),
            connections: plan.connections.len(),
            files: plan.files.len(),
        };
        let mut lines = vec![counts.said(Key::TransferHolds)];
        if !plan.data.bots.is_empty() {
            let names = plan.data.bots.iter().map(|b| b.name.clone()).collect::<Vec<_>>().join(", ");
            lines.push(Line::say(Key::TransferBots, vec![("names", names)]));
        }
        lines.extend(folders(&plan));
        lines.extend(plan.facts);
        Report { counts, lines }
    }

    /// `more` is what only the writing found out.
    pub(super) fn after(counts: Counts, more: Vec<Line>, facts: Vec<Line>) -> Report {
        let mut lines = vec![counts.said(Key::TransferDone)];
        if counts.files > 0 {
            lines.push(Line::say(Key::TransferFilesDone, vec![("count", counts.files.to_string())]));
        }
        lines.extend(more);
        lines.extend(facts);
        Report { counts, lines }
    }

    /// The report, line by line, in `locale`.
    pub fn lines(&self, locale: Locale) -> Vec<String> {
        self.lines.iter().map(|l| l.render(locale)).collect()
    }
}
