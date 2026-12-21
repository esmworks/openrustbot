//! The checks a routine makes with no AI before a run at its time, besides the page, table, file and arrivals its
//! settings already have: up to five more, all of which must hold, each a page that holds some words, a file in the
//! bot's folder, a mail or WhatsApp message that came, or a number read from a page against a limit or its own
//! average. A check on a connection's tool or a table is kept as it came and can be taken out. Also what the chat is
//! told when a time is held back, and whether a small model first asks if a run from outside brings anything new.

use protocol::routine_parts::{CHECKS_MAX, READINGS_MAX, READINGS_MIN};
use protocol::{CheckKind, NumberRule, RoutineCheck};
use rune::{El, TextEdit, TextStyle, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::labelled;
use crate::routine_settings::{boxed, card, card_head, small_button};
use crate::text::t;
use crate::shell;

const HOURS_MAX: u32 = 720;
/// The most files a file check may ask for, as the server takes.
const FILES_MAX: u32 = 1000;
const OTHERWISE_MAX: usize = 2000;

/// How a number check holds.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Rule {
    #[default]
    Above,
    Below,
    Away,
}

/// One check as it is being written.
#[derive(Default)]
pub struct Row {
    pub kind: CheckKind,
    pub absent: bool,
    pub url: TextEdit,
    pub contains: TextEdit,
    pub filter: TextEdit,
    pub path: TextEdit,
    /// How many files a file check's pattern must match.
    pub min: TextEdit,
    pub hours: TextEdit,
    pub ask: TextEdit,
    pub json_path: TextEdit,
    pub after: TextEdit,
    pub rule: Rule,
    pub amount: TextEdit,
    pub readings: TextEdit,
    pub command: TextEdit,
    /// The check as it came, so what this window does not write (a tool, a table) stays.
    kept: RoutineCheck,
}

/// The checks, what a held-back time says, and the gate.
#[derive(Default)]
pub struct Draft {
    pub rows: Vec<Row>,
    pub otherwise: TextEdit,
    pub gate: bool,
    spare: TextEdit,
}

fn amount_text(n: Option<f64>) -> String {
    n.map(|n| if n.fract() == 0.0 { format!("{n:.0}") } else { n.to_string() }).unwrap_or_default()
}

impl Row {
    fn of(c: &RoutineCheck) -> Row {
        let n = c.number.clone().unwrap_or_default();
        let (rule, amount) = match (n.above, n.below, n.away) {
            (_, _, Some(a)) => (Rule::Away, Some(a)),
            (None, Some(b), None) => (Rule::Below, Some(b)),
            (a, _, None) => (Rule::Above, a),
        };
        Row {
            kind: c.kind,
            absent: c.absent,
            url: TextEdit::new(&c.url),
            contains: TextEdit::new(&c.contains),
            filter: TextEdit::new(&c.filter),
            path: TextEdit::new(&c.path),
            min: TextEdit::new(&c.min.map(|m| m.to_string()).unwrap_or_default()),
            hours: TextEdit::new(&c.hours.map(|h| h.to_string()).unwrap_or_default()),
            ask: TextEdit::new(&c.ask),
            json_path: TextEdit::new(&n.path),
            after: TextEdit::new(&n.after),
            rule,
            amount: TextEdit::new(&amount_text(amount)),
            readings: TextEdit::new(&n.readings.map(|r| r.to_string()).unwrap_or_default()),
            command: TextEdit::new(&c.command),
            kept: c.clone(),
        }
    }

    fn written(&self, n: usize) -> Result<RoutineCheck, String> {
        let words = |e: &TextEdit| e.text.trim().to_owned();
        let bad = || t!("routine_checks_row_bad", n = n);
        let url = || -> Result<String, String> {
            let u = words(&self.url);
            if (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(char::is_whitespace) { Ok(u) } else { Err(bad()) }
        };
        let hours = || -> Result<Option<u32>, String> {
            let h = words(&self.hours);
            if h.is_empty() {
                return Ok(None);
            }
            h.parse::<u32>().ok().filter(|h| (1..=HOURS_MAX).contains(h)).map(Some).ok_or_else(bad)
        };
        let mut c = RoutineCheck { kind: self.kind, ask: words(&self.ask), ..Default::default() };
        c.absent = self.absent && self.kind != CheckKind::Number;
        match self.kind {
            CheckKind::Page => {
                c.url = url()?;
                c.contains = words(&self.contains);
                c.filter = words(&self.filter);
            }
            CheckKind::File => {
                c.path = words(&self.path);
                if c.path.is_empty() || c.path.starts_with('/') || c.path.split(['/', '\\']).any(|p| p == "..") {
                    return Err(bad());
                }
                let min = words(&self.min);
                c.min = if min.is_empty() { None } else { Some(min.parse::<u32>().ok().filter(|m| (1..=FILES_MAX).contains(m)).ok_or_else(bad)?) }.filter(|m| *m > 1);
                c.hours = hours()?;
            }
            CheckKind::Mail | CheckKind::Whatsapp => {
                c.filter = words(&self.filter);
                c.hours = hours()?;
            }
            CheckKind::Command => {
                c.command = words(&self.command);
                if c.command.is_empty() {
                    return Err(bad());
                }
                c.contains = words(&self.contains);
            }
            CheckKind::Number => {
                // A number read from a connection's tool keeps its tool; this window writes a page's address.
                let from_tool = self.kept.kind == CheckKind::Number && self.kept.tool.is_some() && words(&self.url).is_empty();
                if from_tool {
                    c.tool = self.kept.tool.clone();
                } else {
                    c.url = url()?;
                }
                let amount = protocol::written_number(&words(&self.amount)).ok_or_else(bad)?;
                let readings = match words(&self.readings) {
                    r if r.is_empty() => None,
                    r => Some(r.parse::<u32>().ok().filter(|r| (READINGS_MIN..=READINGS_MAX).contains(r)).ok_or_else(bad)?),
                };
                let kept = self.kept.number.clone().filter(|_| self.kept.kind == CheckKind::Number).unwrap_or_default();
                // A limit below as well as above (a band) keeps the one this window does not show.
                let band = kept.above.is_some() && kept.below.is_some();
                let mut rule = NumberRule { path: words(&self.json_path), after: words(&self.after), ..Default::default() };
                match self.rule {
                    Rule::Above => {
                        rule.above = Some(amount);
                        rule.below = kept.below.filter(|_| band);
                    }
                    Rule::Below => rule.below = Some(amount),
                    Rule::Away => {
                        rule.away = Some(amount);
                        rule.readings = readings;
                    }
                }
                c.number = Some(rule);
            }
            // What this window does not write stays as it came, with its words and question as written here.
            _ => {
                c = RoutineCheck { filter: words(&self.filter), ask: c.ask, absent: self.absent, ..self.kept.clone() };
            }
        }
        Ok(c)
    }
}

impl Draft {
    pub fn of(checks: &[RoutineCheck], otherwise: Option<&str>, gate: bool) -> Draft {
        Draft { rows: checks.iter().map(Row::of).collect(), otherwise: TextEdit::new(otherwise.unwrap_or("")), gate, spare: TextEdit::default() }
    }

    /// The checks as written, and what a held-back time says; or why they cannot be.
    pub fn written(&self) -> Result<(Vec<RoutineCheck>, Option<String>), String> {
        let checks = self.rows.iter().enumerate().map(|(i, r)| r.written(i + 1)).collect::<Result<Vec<_>, _>>()?;
        let otherwise = Some(self.otherwise.text.trim().to_owned()).filter(|o| !o.is_empty());
        if otherwise.as_ref().is_some_and(|o| o.chars().count() > OTHERWISE_MAX) {
            return Err(t!("routine_checks_otherwise_long", max = OTHERWISE_MAX));
        }
        Ok((checks, otherwise))
    }

    /// Whether any check is written, so what a held-back time says matters.
    pub fn any(&self) -> bool {
        !self.rows.is_empty()
    }
}

fn kind_label(k: CheckKind) -> &'static str {
    match k {
        CheckKind::Page => t!("routine_checks_page"),
        CheckKind::File => t!("routine_checks_file"),
        CheckKind::Mail => t!("routine_checks_mail"),
        CheckKind::Whatsapp => t!("routine_checks_whatsapp"),
        CheckKind::Number => t!("routine_checks_number"),
        CheckKind::Command => t!("routine_checks_command"),
        CheckKind::Tool => t!("routine_checks_tool"),
        CheckKind::Table => t!("routine_checks_table"),
        CheckKind::Unknown => t!("routine_checks_other"),
    }
}

/// A field of row `i`; a row that is gone writes into the spare.
fn edit(i: usize, which: fn(&mut Row) -> &mut TextEdit) -> impl for<'a> Fn(&'a mut Host) -> &'a mut TextEdit + 'static {
    move |s: &mut Host| {
        let d = &mut s.routine_page.set.checks;
        match d.rows.get_mut(i) {
            Some(r) => which(r),
            None => &mut d.spare,
        }
    }
}

fn field(p: &Pal, key: String, label: &str, placeholder: &str, value: &TextEdit, i: usize, which: fn(&mut Row) -> &mut TextEdit) -> El {
    labelled(p, &format!("{key}-field"), label, None).child(boxed(p, key, label, placeholder, value, edit(i, which)))
}

fn with_row(s: &mut Host, i: usize, change: impl FnOnce(&mut Row)) {
    if let Some(r) = s.routine_page.set.checks.rows.get_mut(i) {
        change(r);
    }
}

fn chip(p: &Pal, key: String, words: &str, on: bool) -> El {
    button(p, &key, words, if on { Variant::Neutral } else { Variant::Ghost }, None, true)
}

fn one(p: &Pal, i: usize, r: &Row) -> El {
    let k = format!("chk-{i}");
    let mut c = col().key(k.clone()).w_full().gap(10.0).px(12.0).py(10.0).radius(12.0).fill(p.layer1).border(1.0, p.border);
    let mut head = row().key("head").w_full().gap(6.0).center_y().flex_wrap();
    let editable = [CheckKind::Page, CheckKind::File, CheckKind::Mail, CheckKind::Whatsapp, CheckKind::Number, CheckKind::Command];
    if editable.contains(&r.kind) {
        for kind in editable {
            head = head.child(chip(p, format!("{k}-kind-{}", kind_label(kind)), kind_label(kind), r.kind == kind).on_press(move |s: &mut Host| with_row(s, i, |r| r.kind = kind)));
        }
    } else {
        head = head.child(text(kind_label(r.kind)).font(TextStyle::new(13.0, 500.0)).color(p.text));
    }
    head = head.child(spacer()).child(
        el().key(format!("{k}-drop"))
            .role("button")
            .label(t!("routine_checks_drop"))
            .w(28.0)
            .h(28.0)
            .radius(8.0)
            .center()
            .hover(shell::soft(p))
            .child(icon(&shell::X, 14.0).color(p.muted))
            .on_press(move |s: &mut Host| {
                let rows = &mut s.routine_page.set.checks.rows;
                if i < rows.len() {
                    rows.remove(i);
                }
            }),
    );
    c = c.child(head);
    match r.kind {
        CheckKind::Page => {
            c = c
                .child(field(p, format!("{k}-url"), t!("routine_checks_url"), "https://", &r.url, i, |r| &mut r.url))
                .child(field(p, format!("{k}-contains"), t!("routine_checks_contains"), t!("routine_checks_contains_example"), &r.contains, i, |r| &mut r.contains))
                .child(field(p, format!("{k}-filter"), t!("routine_checks_json"), "price<100", &r.filter, i, |r| &mut r.filter));
        }
        CheckKind::File => {
            c = c
                .child(field(p, format!("{k}-path"), t!("routine_checks_path"), t!("routine_checks_path_example"), &r.path, i, |r| &mut r.path))
                .child(field(p, format!("{k}-min"), t!("routine_checks_files_min"), "1", &r.min, i, |r| &mut r.min))
                .child(field(p, format!("{k}-hours"), t!("routine_checks_files_hours"), t!("routine_checks_files_hours_example"), &r.hours, i, |r| &mut r.hours));
        }
        CheckKind::Mail | CheckKind::Whatsapp => {
            let example = if r.kind == CheckKind::Mail { "subject~=fatura" } else { "text~=teklif" };
            c = c
                .child(field(p, format!("{k}-filter"), t!("routine_checks_filter"), example, &r.filter, i, |r| &mut r.filter))
                .child(field(p, format!("{k}-hours"), t!("routine_checks_hours"), t!("routine_checks_hours_example"), &r.hours, i, |r| &mut r.hours));
        }
        CheckKind::Command => {
            c = c
                .child(
                    labelled(p, &format!("{k}-command-field"), t!("routine_checks_command_field"), Some(&t!("routine_checks_command_hint", example = "{{output}}")))
                        .child(boxed(p, format!("{k}-command"), t!("routine_checks_command_field"), "test -s inbox/new.csv", &r.command, edit(i, |r| &mut r.command))),
                )
                .child(field(p, format!("{k}-contains"), t!("routine_checks_output_contains"), t!("routine_checks_contains_example"), &r.contains, i, |r| &mut r.contains));
        }
        CheckKind::Number => {
            let mut rules = row().key(format!("{k}-rules")).gap(6.0).flex_wrap();
            for (rule, words) in [(Rule::Above, t!("routine_checks_above")), (Rule::Below, t!("routine_checks_below")), (Rule::Away, t!("routine_checks_away"))] {
                rules = rules.child(chip(p, format!("{k}-rule-{words}"), words, r.rule == rule).on_press(move |s: &mut Host| with_row(s, i, |r| r.rule = rule)));
            }
            c = c
                .child(field(p, format!("{k}-url"), t!("routine_checks_url"), "https://", &r.url, i, |r| &mut r.url))
                .child(field(p, format!("{k}-json"), t!("routine_checks_number_path"), "data.price", &r.json_path, i, |r| &mut r.json_path))
                .child(field(p, format!("{k}-after"), t!("routine_checks_number_after"), t!("routine_checks_number_after_example"), &r.after, i, |r| &mut r.after))
                .child(labelled(p, &format!("{k}-rule"), t!("routine_checks_rule"), None).child(rules))
                .child(field(
                    p,
                    format!("{k}-amount"),
                    if r.rule == Rule::Away { t!("routine_checks_percent") } else { t!("routine_checks_amount") },
                    "100",
                    &r.amount,
                    i,
                    |r| &mut r.amount,
                ));
            if r.rule == Rule::Away {
                c = c.child(field(p, format!("{k}-readings"), t!("routine_checks_readings"), "10", &r.readings, i, |r| &mut r.readings));
            }
        }
        _ => c = c.child(field(p, format!("{k}-filter"), t!("routine_checks_filter"), "", &r.filter, i, |r| &mut r.filter)),
    }
    if r.kind != CheckKind::Number {
        c = c.child(
            row()
                .key(format!("{k}-absent"))
                .gap(6.0)
                .child(chip(p, format!("{k}-has"), t!("routine_checks_has"), !r.absent).on_press(move |s: &mut Host| with_row(s, i, |r| r.absent = false)))
                .child(chip(p, format!("{k}-lacks"), t!("routine_checks_lacks"), r.absent).on_press(move |s: &mut Host| with_row(s, i, |r| r.absent = true))),
        );
    }
    c.child(field(p, format!("{k}-ask"), t!("routine_checks_ask"), t!("routine_steps_ask_example"), &r.ask, i, |r| &mut r.ask))
}

/// "Daha fazla kontrol": the list, a button to add one, and what a time held back says.
pub fn section(s: &Host, p: &Pal) -> El {
    let d = &s.routine_page.set.checks;
    let mut c = card("set-checks", p).child(card_head(p, t!("routine_checks"), t!("routine_checks_hint")));
    for (i, r) in d.rows.iter().enumerate() {
        c = c.child(one(p, i, r));
    }
    let full = d.rows.len() >= CHECKS_MAX;
    c = c.child(row().key("set-checks-buttons").w_full().child(
        small_button(p, "set-checks-add", t!("routine_checks_add"), &shell::PLUS, !full).on_press(|s: &mut Host| {
            let rows = &mut s.routine_page.set.checks.rows;
            if rows.len() < CHECKS_MAX {
                rows.push(Row::default());
            }
        }),
    ));
    if d.any() {
        c = c.child(
            labelled(p, "set-otherwise", t!("routine_checks_otherwise"), Some(t!("routine_checks_otherwise_hint")))
                .child(crate::botpage::input(p, "set-otherwise", t!("routine_checks_otherwise"), t!("routine_checks_otherwise_example"), &d.otherwise, true, |s| &mut s.routine_page.set.checks.otherwise)),
        );
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_come_back_as_they_were_and_a_number_is_written_as_the_server_reads_it() {
        let kept = vec![
            RoutineCheck { kind: CheckKind::Page, url: "https://example.com".into(), contains: "stokta".into(), ..Default::default() },
            RoutineCheck { kind: CheckKind::Mail, filter: "subject~=fatura".into(), hours: Some(24), absent: true, ..Default::default() },
            RoutineCheck { kind: CheckKind::File, path: "raporlar/**/*.pdf".into(), min: Some(3), hours: Some(12), ..Default::default() },
            RoutineCheck {
                kind: CheckKind::Number,
                url: "https://example.com/api".into(),
                number: Some(NumberRule { path: "data.price".into(), away: Some(10.0), readings: Some(5), ..Default::default() }),
                ask: "Is this a real drop?".into(),
                ..Default::default()
            },
            RoutineCheck { kind: CheckKind::Tool, tool: Some(protocol::WatchedTool::default()), filter: "status=open".into(), ..Default::default() },
            RoutineCheck { kind: CheckKind::Number, tool: Some(protocol::WatchedTool::default()), number: Some(NumberRule { below: Some(5.0), ..Default::default() }), ..Default::default() },
            RoutineCheck {
                kind: CheckKind::Number,
                url: "https://example.com/t".into(),
                number: Some(NumberRule { above: Some(10.0), below: Some(30.0), ..Default::default() }),
                ..Default::default()
            },
        ];
        let d = Draft::of(&kept, Some("Bugün yok."), true);
        assert_eq!(d.written().unwrap(), (kept, Some("Bugün yok.".to_owned())));

        let mut d = Draft::default();
        d.rows.push(Row { kind: CheckKind::Number, url: TextEdit::new("https://example.com"), rule: Rule::Below, amount: TextEdit::new("42,5"), ..Default::default() });
        let (checks, _) = d.written().unwrap();
        assert_eq!(checks[0].number.as_ref().and_then(|n| n.below), Some(42.5));
        d.rows[0].amount = TextEdit::new("cheap");
        assert!(d.written().is_err());
        d.rows[0] = Row { kind: CheckKind::File, path: TextEdit::new("../out"), ..Default::default() };
        assert!(d.written().is_err());
    }
}
