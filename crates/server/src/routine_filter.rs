//! The small filter a routine's trigger uses to pick the mails, rows, messages and events it runs for. One condition
//! a line, all of which must hold: `field=value` (the same, without regard to case), `field!=value` (is not),
//! `field~=text` (holds the text), `field` alone (is not empty), and `field>n`, `field<n`, `field>=n`, `field<=n`
//! (a number above, below, or up to it, written with `.` or `,` before its decimals). Nothing written means every
//! item passes.
//!
//! A field may hold several values (a mail's recipients, an event's guests). A condition that asks for a value
//! holds when any of them does; `!=` holds only when none of them does, so "not from this guest" excludes the event
//! if the guest is among several.

/// `text` for comparing without regard to case. Lowercasing the Turkish capital `İ` leaves a combining dot after the
/// `i`, so the dot is dropped: `İstanbul` then reads as `istanbul` does.
fn folded(text: &str) -> String {
    text.to_lowercase().replace('\u{307}', "")
}

/// Conditions in one filter, at most, and the length of the whole.
pub const LINES_MAX: usize = 10;
pub const FILTER_MAX: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Is,
    IsNot,
    Holds,
    Present,
    Above,
    Below,
    AtLeast,
    AtMost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    field: String,
    op: Op,
    value: String,
}

impl Condition {
    pub fn field(&self) -> &str {
        &self.field
    }
}

/// The conditions of a filter, or the line that is not one.
pub fn parse(filter: &str) -> Result<Vec<Condition>, String> {
    if filter.chars().count() > FILTER_MAX {
        return Err(format!("The filter is longer than {FILTER_MAX} characters."));
    }
    let mut out = Vec::new();
    // A line starting with `#` is a note to the reader, such as which app and event a ready-made filter is for.
    for line in filter.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        // The first of `=`, `<` and `>` is the condition's: a value may hold the others (`from=Ada <ada@example.com>`).
        if let Some(at) = line.find(['=', '<', '>']).filter(|&at| line[at..].starts_with(['<', '>'])) {
            let (more, rest) = (line[at..].starts_with('>'), &line[at + 1..]);
            let (op, value) = match (more, rest.strip_prefix('=')) {
                (true, Some(v)) => (Op::AtLeast, v),
                (false, Some(v)) => (Op::AtMost, v),
                (true, None) => (Op::Above, rest),
                (false, None) => (Op::Below, rest),
            };
            let (field, value) = (line[..at].trim(), value.trim());
            if field.is_empty() || protocol::written_number(value).is_none() {
                return Err(format!("\"{line}\" is not a condition; a field is compared with a number, as in price<100."));
            }
            out.push(Condition { field: field.to_lowercase(), op, value: value.to_owned() });
            continue;
        }
        let (field, op, value) = match line.find('=') {
            Some(at) => {
                let (head, op) = match line[..at].chars().last() {
                    Some('!') => (&line[..at - 1], Op::IsNot),
                    Some('~') => (&line[..at - 1], Op::Holds),
                    _ => (&line[..at], Op::Is),
                };
                (head.trim(), op, line[at + 1..].trim())
            }
            None => (line, Op::Present, ""),
        };
        if field.is_empty() {
            return Err(format!("\"{line}\" is not a condition; write field=value, field!=value, field~=text or a field alone."));
        }
        out.push(Condition { field: field.to_lowercase(), op, value: folded(value) });
    }
    if out.len() > LINES_MAX {
        return Err(format!("A filter has {LINES_MAX} conditions at most."));
    }
    Ok(out)
}

/// The filter's conditions, each naming a field `known` accepts.
pub fn check(filter: &str, known: impl Fn(&str) -> bool) -> Result<(), String> {
    for c in parse(filter)? {
        if !known(&c.field) {
            return Err(format!("\"{}\" is not a field of this trigger.", c.field));
        }
    }
    Ok(())
}

/// Fields and what they may hold for an item to pass the filter, to build an example from: a condition that says what a
/// field is not needs none. Conditions that no item meets together give an example that does not pass either.
pub fn example(filter: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for c in parse(filter).unwrap_or_default() {
        let limit = protocol::written_number(&c.value);
        let value = match c.op {
            Op::IsNot => continue,
            Op::Is | Op::Holds | Op::AtLeast | Op::AtMost => c.value,
            Op::Present => "example".to_owned(),
            Op::Above => limit.map_or(c.value, |n| (n + 1.0).to_string()),
            Op::Below => limit.map_or(c.value, |n| (n - 1.0).to_string()),
        };
        match out.iter_mut().find(|(field, _)| *field == c.field) {
            // Two texts it must hold stand one after the other.
            Some((_, had)) if c.op == Op::Holds => *had = format!("{had} {value}"),
            Some(_) => {}
            None => out.push((c.field, value)),
        }
    }
    out
}

/// Whether every condition holds, `values` giving what a field holds (nothing for a field the item lacks).
pub fn holds(conditions: &[Condition], values: impl Fn(&str) -> Vec<String>) -> bool {
    conditions.iter().all(|c| {
        let have: Vec<String> = values(&c.field).iter().map(|v| folded(v)).collect();
        match c.op {
            Op::Is => have.contains(&c.value),
            Op::IsNot => !have.contains(&c.value),
            Op::Holds => have.iter().any(|v| v.contains(&c.value)),
            Op::Present => have.iter().any(|v| !v.trim().is_empty()),
            Op::Above | Op::Below | Op::AtLeast | Op::AtMost => {
                let Some(limit) = protocol::written_number(&c.value) else { return false };
                have.iter().filter_map(|v| protocol::written_number(v)).any(|n| match c.op {
                    Op::Above => n > limit,
                    Op::Below => n < limit,
                    Op::AtLeast => n >= limit,
                    _ => n <= limit,
                })
            }
        }
    })
}

/// A filter written as text against `values`; a filter that does not parse passes nothing, so a damaged setting
/// never runs a routine for every item.
pub fn passes(filter: &str, values: impl Fn(&str) -> Vec<String>) -> bool {
    match parse(filter) {
        Ok(c) => holds(&c, values),
        Err(_) => false,
    }
}

/// Whether a page checked first lets a run go: a JSON answer against conditions on its fields (`price<100`,
/// `status=open`) when every line is one, else any page that holds the words.
pub fn page_holds(text: &str, holds: &str) -> bool {
    let conditions = holds.lines().map(str::trim).filter(|l| !l.is_empty()).all(|l| l.contains(['=', '<', '>']));
    if conditions && parse(holds).is_ok() && serde_json::from_str::<serde_json::Value>(text.trim()).is_ok() {
        return passes(holds, |field| crate::hook_signature::values(text.as_bytes(), field));
    }
    folded(text).contains(&folded(holds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_made_app_filter_parses_and_its_first_line_is_only_a_note() {
        for app in protocol::HOOK_APPS {
            for e in app.events {
                let f = protocol::hook_app_filter(app.app, e.id).unwrap();
                let conditions = parse(&f).unwrap_or_else(|why| panic!("{}/{}: {why}", app.app, e.id));
                assert_eq!(conditions.len(), e.filter.lines().count(), "{}/{}", app.app, e.id);
            }
        }
    }

    #[test]
    fn a_json_page_is_checked_by_its_fields_and_any_other_by_its_words() {
        let json = r#"{"price": 89.5, "status": "Open", "items": [{"stock": 0}, {"stock": 4}]}"#;
        assert!(page_holds(json, "price<100"));
        assert!(!page_holds(json, "price<50"));
        assert!(page_holds(json, "status=open\nitems.stock>3"));
        assert!(!page_holds(json, "status=closed"));
        assert!(page_holds(json, "89.5"), "words are looked for in a JSON page too");
        assert!(page_holds("Price: 120 TL, in stock", "IN STOCK"));
        assert!(!page_holds("price<100 is the deal", "price<50"), "a page that is not JSON is read for the words");
    }

    fn mail(field: &str) -> Vec<String> {
        match field {
            "from" => vec!["Ada <ada@example.com>".into(), "ada@example.com".into()],
            "subject" => vec!["Invoice 42".into()],
            "empty" => vec![String::new()],
            _ => vec![],
        }
    }

    #[test]
    fn nothing_written_passes_everything() {
        assert!(passes("", mail));
        assert!(passes("  \n \n", mail));
    }

    #[test]
    fn each_operator_reads_without_regard_to_case() {
        assert!(passes("from=ADA@example.com", mail));
        assert!(!passes("from=bob@example.com", mail));
        assert!(passes("from!=bob@example.com", mail));
        assert!(!passes("from!=ada@example.com", mail));
        assert!(passes("subject~=invoice", mail));
        assert!(!passes("subject~=receipt", mail));
        assert!(passes("subject", mail));
        assert!(!passes("empty", mail), "a blank value is not present");
        assert!(!passes("missing", mail), "a field the item lacks is not present");
        assert!(passes("missing!=x", mail), "and is not anything either");
    }

    #[test]
    fn a_number_is_compared_as_a_number() {
        let page = |field: &str| match field {
            "price" => vec!["89.5".into()],
            "items.stock" => vec!["0".into(), "12".into()],
            "name" => vec!["Lamp".into()],
            _ => vec![],
        };
        assert!(passes("price<100", page));
        assert!(!passes("price>100", page));
        assert!(passes("price>=89,5", page), "a comma before the decimals");
        assert!(passes("price <= 89.5", page));
        assert!(passes("items.stock>10", page), "any of several");
        assert!(!passes("name>1", page), "words are not a number");
        assert!(!passes("missing<1", page));
        assert!(parse("price<cheap").is_err());
        assert!(parse("<5").is_err());
        let mail = |field: &str| match field {
            "from" => vec!["Ada <ada@example.com>".into()],
            "text" => vec!["hi <@U123>, a > b".into()],
            _ => vec![],
        };
        assert!(passes("from=Ada <ada@example.com>", mail), "a value may hold < and >");
        assert!(passes("text~=<@U123>", mail));
        assert!(passes("text~=a > b", mail));
    }

    #[test]
    fn a_turkish_capital_i_reads_as_its_small_letter() {
        let mail = |field: &str| if field == "subject" { vec!["İstanbul toplantısı".to_owned()] } else { vec![] };
        assert!(passes("subject~=istanbul", mail));
        assert!(passes("subject~=İSTANBUL", mail));
        assert!(passes("subject=istanbul toplantısı", mail));
        assert!(page_holds("Teslimat: İzmir", "izmir"));
    }

    #[test]
    fn every_line_must_hold() {
        assert!(passes("from~=example.com\nsubject~=invoice", mail));
        assert!(!passes("from~=example.com\nsubject~=receipt", mail));
    }

    #[test]
    fn a_field_with_several_values_matches_any_but_excludes_all() {
        let guests = |f: &str| if f == "guest" { vec!["ann@x.io".to_owned(), "bob@x.io".to_owned()] } else { vec![] };
        assert!(passes("guest=bob@x.io", guests));
        assert!(!passes("guest!=bob@x.io", guests), "one guest that matches is enough to leave the event out");
        assert!(passes("guest!=eve@x.io", guests));
    }

    #[test]
    fn a_broken_filter_is_refused_and_never_passes() {
        assert!(parse("=x").is_err());
        assert!(check("two words", |f| f == "from").is_err(), "a column name may hold a space, but only one the item has");
        assert!(parse(&"a\n".repeat(LINES_MAX + 1)).is_err());
        assert!(parse(&"a".repeat(FILTER_MAX + 1)).is_err());
        assert!(!passes("=x", mail));
        assert!(check("from=a", |f| f == "from").is_ok());
        assert!(check("whom=a", |f| f == "from").is_err());
    }

    #[test]
    fn a_value_may_hold_equals_signs_and_spaces() {
        assert!(passes("subject~=Invoice 42", mail));
        let q = |f: &str| if f == "text" { vec!["a=b".to_owned()] } else { vec![] };
        assert!(passes("text=a=b", q));
    }
}
