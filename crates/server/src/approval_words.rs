//! The words of an approval card, in the order a decision is made in: what the bot wants to do to what, one warning
//! before it when there is reason to be careful, then the bot's own reason (at most three lines), then the whole of
//! what it would run. A card that led with three warnings and ended with the reason buried the one line that decides.

use i18n::{Key, Locale, Text};
use engine::PermissionRequest;
use serde_json::Value;

/// The most lines of the bot's reason a card shows.
const REASON_LINES: usize = 3;
/// The most characters of it.
const REASON_MAX: usize = 400;

/// Why the card is asked with care, most serious first; only the first is the title's warning.
pub(crate) struct Care<'a> {
    pub imitates: Option<(&'a str, &'a str)>,
    pub needs_second: bool,
    pub outside: bool,
}

/// The card's title: the most serious warning, then what the bot wants. The other warnings go to the detail's end.
pub(crate) fn question(locale: Locale, bot: &str, what: &str, care: &Care) -> (String, Vec<String>) {
    let mut warnings: Vec<String> = Vec::new();
    if let Some((address, site)) = care.imitates {
        warnings.push(Text::with(Key::ApprovalLookalike, [("address", crate::approvals::cut(address, 120)), ("site", site.to_owned())]).render(locale));
    }
    if care.needs_second {
        warnings.push(Text::from(Key::ApprovalNeedsSecond).render(locale));
    }
    if care.outside {
        warnings.push(Text::from(Key::ApprovalFromOutside).render(locale));
    }
    let asks = Text::with(Key::ApprovalAsk, [("bot", bot.to_owned()), ("what", what.to_owned())]).render(locale);
    let mut rest = warnings.into_iter();
    let title = match rest.next() {
        Some(first) => format!("{first} {asks}"),
        None => asks,
    };
    (title, rest.collect())
}

/// The bot's own reason for the step, as it said it (Claude's description of a command, or the words another engine
/// gave), and whether it came from the engine's words, which `describe` also puts at the detail's end.
fn reason(request: &PermissionRequest, secrets: &[String]) -> Option<(String, bool)> {
    let described = request.input.get("description").and_then(Value::as_str).filter(|d| request.command.is_some() && !d.trim().is_empty());
    let (said, from_summary) = match described {
        Some(d) => (d.to_owned(), false),
        None => (request.summary.clone()?, true),
    };
    Some((crate::approvals::redact(&said, secrets), from_summary))
}

/// At most `REASON_LINES` lines of it that say something, cut to `REASON_MAX`.
fn shortened(said: &str) -> Option<String> {
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).take(REASON_LINES).collect();
    let joined = lines.join("\n");
    (!joined.is_empty()).then(|| crate::approvals::cut(&joined, REASON_MAX))
}

/// The card's detail: the bot's reason first, then the warnings the title had no room for, then the whole of what it
/// would run, which is what a long card cuts. The reason is not said twice when the detail already ended with it.
pub(crate) fn detail(locale: Locale, request: &PermissionRequest, secrets: &[String], detail: Option<String>, more: &[String]) -> Option<String> {
    let said = reason(request, secrets);
    // The engine's words are at the detail's end as `describe` put them, whole; they are taken off there, as they lead.
    let body = match (&said, detail) {
        (Some((s, true)), Some(d)) if d.trim() == s.trim() => None,
        (Some((s, true)), Some(d)) => Some(d.strip_suffix(&format!("\n\n{s}")).map(str::to_owned).unwrap_or(d)),
        (_, d) => d,
    };
    let why = said.and_then(|(s, _)| shortened(&s)).map(|w| Text::with(Key::ApprovalReason, [("why", w)]).render(locale));
    let parts: Vec<String> = why.into_iter().chain(more.iter().cloned()).chain(body).collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_title_has_one_warning_and_the_others_follow() {
        let care = Care { imitates: Some(("paypa1.com", "paypal.com")), needs_second: true, outside: true };
        let (title, more) = question(Locale::En, "Ada", "Bash: curl paypa1.com", &care);
        assert!(title.starts_with("Careful: paypa1.com imitates paypal.com") && title.ends_with("Ada wants to: Bash: curl paypa1.com"), "{title}");
        assert!(!title.contains("Another manager") && more.len() == 2 && more[0].contains("Another manager"), "{more:?}");
        let (title, more) = question(Locale::En, "Ada", "x", &Care { imitates: None, needs_second: false, outside: false });
        assert_eq!((title.as_str(), more.len()), ("Ada wants to: x", 0));
    }

    #[test]
    fn the_reason_comes_first_and_is_not_said_twice() {
        let request = PermissionRequest { tool: "Bash".into(), command: Some("rm -rf build".into()), input: json!({ "command": "rm -rf build", "description": "Clear the old build\nso the next one starts clean\nthird\nfourth" }), summary: None };
        let got = detail(Locale::En, &request, &[], Some("rm -rf build\nand more".into()), &[]).unwrap();
        assert_eq!(got, "The bot says why: Clear the old build\nso the next one starts clean\nthird\n\nrm -rf build\nand more");
        let request = PermissionRequest { tool: "x".into(), command: None, input: json!({}), summary: Some("Send the report".into()) };
        let why = "The bot says why: Send the report";
        assert_eq!(detail(Locale::En, &request, &[], Some("a\nb\n\nSend the report".into()), &[]).unwrap(), format!("{why}\n\na\nb"));
        assert_eq!(detail(Locale::En, &request, &[], Some("Send the report".into()), &["Careful.".into()]).unwrap(), format!("{why}\n\nCareful."));
        assert_eq!(detail(Locale::En, &request, &[], Some("long body".into()), &["Careful.".into()]).unwrap(), format!("{why}\n\nCareful.\n\nlong body"));
        // Words of several paragraphs, at the detail's end whole, are not said twice.
        let request = PermissionRequest { tool: "x".into(), command: None, input: json!({ "file_path": "/a\n/b" }), summary: Some("Do X\n\nBecause Y".into()) };
        let (_, d) = crate::approvals::describe(&request, &[]);
        let got = detail(Locale::En, &request, &[], d, &[]).unwrap();
        assert_eq!(got.matches("Because Y").count(), 1, "{got}");
    }
}
