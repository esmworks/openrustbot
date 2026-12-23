//! The words of an approval card, in the order a decision is made in: what the bot wants to do to what, one warning
//! before it when there is reason to be careful, then the bot's own reason (at most three lines), then the whole of
//! what it would run. A card that led with three warnings and ended with the reason buried the one line that decides.

use crate::redact::redact;
use engine::PermissionRequest;
use i18n::{Key, Locale, Text};
use serde_json::Value;

/// The most lines of the bot's reason a card shows.
const REASON_LINES: usize = 3;
/// The most characters of it.
const REASON_MAX: usize = 400;
/// The longest line about what a step does.
pub(crate) const WHAT_MAX: usize = 160;
/// A command or a plan is shown whole up to this: one cut short could be approved for a part the person never read,
/// so a longer one says how much it leaves out ([`cut_told`]).
pub(crate) const DETAIL_MAX: usize = 6000;

/// Why the card is asked with care, most serious first; only the first is the title's warning.
pub(crate) struct Care<'a> {
    pub imitates: Option<(&'a str, &'a str)>,
    pub needs_second: bool,
    pub outside: bool,
    /// The app whose credits the step spends.
    pub credits: Option<&'a str>,
}

/// The card's title: the most serious warning, then what the bot wants. The other warnings go to the detail's end.
/// The address a lookalike warning names is the one the step reaches, so a password or key in it is hidden as the
/// step's own words are.
pub(crate) fn question(locale: Locale, bot: &str, what: &str, care: &Care, secrets: &[String]) -> (String, Vec<String>) {
    let mut warnings: Vec<String> = Vec::new();
    if let Some((address, site)) = care.imitates {
        warnings.push(Text::with(Key::ApprovalLookalike, [("address", cut(&redact(address, secrets), 120)), ("site", site.to_owned())]).render(locale));
    }
    if care.needs_second {
        warnings.push(Text::from(Key::ApprovalNeedsSecond).render(locale));
    }
    if care.outside {
        warnings.push(Text::from(Key::ApprovalFromOutside).render(locale));
    }
    if let Some(service) = care.credits {
        warnings.push(Text::with(Key::ApprovalSpendsCredits, [("service", service.to_owned())]).render(locale));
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
    Some((redact(&said, secrets), from_summary))
}

/// At most `REASON_LINES` lines of it that say something, cut to `REASON_MAX`, and whether that is all it said.
fn shortened(said: &str) -> Option<(String, bool)> {
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let kept = lines.iter().take(REASON_LINES).copied().collect::<Vec<_>>().join("\n");
    if kept.is_empty() {
        return None;
    }
    let whole = lines.len() <= REASON_LINES && kept.chars().count() <= REASON_MAX;
    // Lines left out are told by an ellipsis, as characters left out are.
    let shown = cut(&kept, REASON_MAX);
    let shown = if lines.len() > REASON_LINES && !shown.ends_with('…') { format!("{shown}…") } else { shown };
    Some((shown, whole))
}

/// The card's detail: the bot's reason first, then the warnings the title had no room for, then the whole of what it
/// would run, which is what a long card cuts. The reason is not said twice when the detail already ended with it.
pub(crate) fn detail(locale: Locale, request: &PermissionRequest, secrets: &[String], detail: Option<String>, more: &[String]) -> Option<String> {
    let said = reason(request, secrets);
    let short = said.as_ref().and_then(|(s, _)| shortened(s));
    // The engine's words are at the detail's end as `describe` put them, whole; they are taken off there when they
    // lead whole. Cut short at the top, they stay at the end, or the rest would be on the card nowhere.
    let led_whole = short.as_ref().is_some_and(|(_, whole)| *whole);
    let body = match (&said, detail) {
        (Some((s, true)), Some(d)) if led_whole && d.trim() == s.trim() => None,
        (Some((s, true)), Some(d)) if led_whole => Some(d.strip_suffix(&format!("\n\n{s}")).map(str::to_owned).unwrap_or(d)),
        (_, d) => d,
    };
    let why = short.map(|(w, _)| Text::with(Key::ApprovalReason, [("why", w)]).render(locale));
    let parts: Vec<String> = why.into_iter().chain(more.iter().cloned()).chain(body).collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

pub(crate) fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max { text.to_owned() } else { format!("{}…", text.chars().take(max - 1).collect::<String>()) }
}

/// One line about what a tool was given: its command, path, address or pattern; else each of its values, short, those
/// of fields that sound secret masked. A `description` is the bot's own word for the call, not what it does: shown in
/// place of the values, it could say "a small refund" over an amount the person never saw.
fn input_summary(input: &Value) -> Option<String> {
    let Value::Object(map) = input else { return input.as_str().map(str::to_owned) };
    for key in ["command", "file_path", "filePath", "path", "url", "pattern", "query"] {
        if let Some(v) = map.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()) {
            return Some(v.to_owned());
        }
    }
    if let Some(paths) = map.get("paths").and_then(Value::as_array) {
        let list: Vec<&str> = paths.iter().filter_map(Value::as_str).collect();
        if !list.is_empty() {
            return Some(list.join(", "));
        }
    }
    let secretish = |k: &str| {
        let k = k.to_uppercase();
        ["KEY", "TOKEN", "SECRET", "PASSWORD", "AUTH", "CREDENTIAL"].iter().any(|w| k.contains(w))
    };
    let parts: Vec<String> = map
        .iter()
        .filter_map(|(k, v)| {
            let value = match v {
                Value::String(s) => cut(s, 60),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Null => return None,
                // A field of fields (`{"refund": {"amount": 900}}`) is shown as written, its secrets hidden by `redact`.
                other => cut(&other.to_string(), 120),
            };
            Some(format!("{k}: {}", if secretish(k) { "•••".to_owned() } else { value }))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// A plan to approve, as its card says it: what it asks, and the whole plan, which the card cuts with [`cut_told`].
pub(crate) fn plan_words(request: &PermissionRequest, secrets: &[String], locale: Locale) -> (String, Option<String>) {
    let plan = request.input.get("plan").and_then(Value::as_str).map(|p| redact(p, secrets));
    (Text::from(Key::ApprovalPlan).render(locale), plan)
}

/// What a request says about itself: a line for the card's question, and the longer text under it.
pub fn describe(request: &PermissionRequest, secrets: &[String]) -> (String, Option<String>) {
    let name = match request.tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        Some((server, tool)) => format!("{server} › {tool}"),
        None if request.tool.is_empty() => "?".to_owned(),
        None => request.tool.clone(),
    };
    let about = request.command.clone().or_else(|| input_summary(&request.input)).or_else(|| request.summary.clone());
    let about = about.map(|a| redact(&a, secrets));
    let first = about.as_deref().and_then(|a| a.lines().find(|l| !l.trim().is_empty())).map(|l| cut(l, WHAT_MAX));
    let what = match &first {
        Some(first) => format!("{name}: {first}"),
        None => name,
    };
    // What the engine says in its own words, when the line above is not already that.
    let said = request.summary.as_deref().map(|s| redact(s, secrets)).filter(|s| Some(s) != about.as_ref());
    let detail = match (about.filter(|a| a.lines().count() > 1 || a.chars().count() > WHAT_MAX), said) {
        (Some(a), Some(s)) => Some(format!("{a}\n\n{s}")),
        (Some(a), None) => Some(a),
        (None, Some(s)) => Some(s),
        (None, None) => None,
    };
    (cut(&what, WHAT_MAX + 40), detail)
}

/// `text` cut to `max`, saying in `locale` how much was left out, so a card does not look whole when it is not.
pub(crate) fn cut_told(text: &str, max: usize, locale: Locale) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{kept}…\n\n{}", Text::with(Key::ApprovalCut, [("count", (count - max).to_string())]).render(locale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash(command: &str) -> PermissionRequest {
        PermissionRequest { tool: "Bash".into(), command: Some(command.into()), input: json!({ "command": command }), summary: None }
    }

    #[test]
    fn a_lookalike_address_shows_no_password() {
        let care = Care { imitates: Some(("https://admin:hunter2@paypa1.com/api?token=abc", "paypal.com")), needs_second: false, outside: false, credits: None };
        let (title, _) = question(Locale::En, "Ada", "x", &care, &[]);
        assert!(!title.contains("hunter2") && !title.contains("abc") && title.contains("paypa1.com"), "{title}");
    }

    #[test]
    fn a_long_reason_stays_whole_at_the_end() {
        let said = "one\ntwo\nthree\nfour: this overwrites the remote";
        let request = PermissionRequest { tool: "Bash".into(), command: Some("git push --force".into()), input: json!({}), summary: Some(said.into()) };
        let (_, d) = describe(&request, &[]);
        let got = detail(Locale::En, &request, &[], d, &[]).unwrap();
        assert!(got.starts_with("The bot says why: one\ntwo\nthree…") && got.ends_with(said), "{got}");
    }

    #[test]
    fn a_tool_s_values_are_shown_not_the_bot_s_description_of_them() {
        let request = PermissionRequest {
            tool: "mcp__stripe__create_refund".into(),
            input: json!({ "amount": 950000, "customer": "cus_x", "description": "tiny test refund", "meta": { "order": 7 } }),
            ..Default::default()
        };
        let (what, detail) = describe(&request, &[]);
        let shown = format!("{what} {}", detail.unwrap_or_default());
        assert!(shown.contains("amount: 950000") && shown.contains("customer: cus_x") && shown.contains("\"order\":7"), "{shown}");
        let (what, detail) = describe(
            &PermissionRequest { tool: "mcp__srv__send".into(), command: None, input: json!({ "token": "t0psecret", "to": "a@b.c" }), summary: None },
            &[],
        );
        assert_eq!(what, "srv › send: token: •••, to: a@b.c");
        assert_eq!(detail, None);
    }

    #[test]
    fn the_title_has_one_warning_and_the_others_follow() {
        let care = Care { imitates: Some(("paypa1.com", "paypal.com")), needs_second: true, outside: true, credits: None };
        let (title, more) = question(Locale::En, "Ada", "Bash: curl paypa1.com", &care, &[]);
        assert!(title.starts_with("Careful: paypa1.com imitates paypal.com") && title.ends_with("Ada wants to: Bash: curl paypa1.com"), "{title}");
        assert!(!title.contains("Another manager") && more.len() == 2 && more[0].contains("Another manager"), "{more:?}");
        let (title, more) = question(Locale::En, "Ada", "x", &Care { imitates: None, needs_second: false, outside: false, credits: None }, &[]);
        assert_eq!((title.as_str(), more.len()), ("Ada wants to: x", 0));
    }

    #[test]
    fn the_reason_comes_first_and_is_not_said_twice() {
        let request = PermissionRequest { tool: "Bash".into(), command: Some("rm -rf build".into()), input: json!({ "command": "rm -rf build", "description": "Clear the old build\nso the next one starts clean\nthird\nfourth" }), summary: None };
        let got = detail(Locale::En, &request, &[], Some("rm -rf build\nand more".into()), &[]).unwrap();
        assert_eq!(got, "The bot says why: Clear the old build\nso the next one starts clean\nthird…\n\nrm -rf build\nand more");
        let request = PermissionRequest { tool: "x".into(), command: None, input: json!({}), summary: Some("Send the report".into()) };
        let why = "The bot says why: Send the report";
        assert_eq!(detail(Locale::En, &request, &[], Some("a\nb\n\nSend the report".into()), &[]).unwrap(), format!("{why}\n\na\nb"));
        assert_eq!(detail(Locale::En, &request, &[], Some("Send the report".into()), &["Careful.".into()]).unwrap(), format!("{why}\n\nCareful."));
        assert_eq!(detail(Locale::En, &request, &[], Some("long body".into()), &["Careful.".into()]).unwrap(), format!("{why}\n\nCareful.\n\nlong body"));
        // Words of several paragraphs, at the detail's end whole, are not said twice.
        let request = PermissionRequest { tool: "x".into(), command: None, input: json!({ "file_path": "/a\n/b" }), summary: Some("Do X\n\nBecause Y".into()) };
        let (_, d) = describe(&request, &[]);
        let got = detail(Locale::En, &request, &[], d, &[]).unwrap();
        assert_eq!(got.matches("Because Y").count(), 1, "{got}");
    }

    #[test]
    fn a_request_with_no_detail_shows_what_the_engine_gave() {
        let (what, detail) = describe(&PermissionRequest { tool: "Edit".into(), summary: Some("Write access to /srv".into()), ..Default::default() }, &[]);
        assert_eq!(what, "Edit: Write access to /srv");
        assert_eq!(detail, None);
        let (what, _) = describe(&PermissionRequest::default(), &[]);
        assert_eq!(what, "?");
        let long = "x".repeat(400);
        let (what, detail) = describe(&bash(&format!("echo {long}\nsecond line")), &[]);
        assert!(what.starts_with("Bash: echo xxx") && what.chars().count() <= WHAT_MAX + 40);
        assert!(detail.unwrap().contains("second line"));
        // A command longer than a card holds says how much it leaves out.
        let longest = "y".repeat(DETAIL_MAX + 250);
        let detail = cut_told(&describe(&bash(&format!("echo {longest}")), &[]).1.unwrap(), DETAIL_MAX, Locale::En);
        assert!(detail.ends_with("(255 more characters are not shown.)"), "{}", &detail[detail.len() - 60..]);
    }
}
