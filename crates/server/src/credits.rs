//! Tools of the person's connected apps that spend credits the person paid for there (making a picture, looking up a
//! contact): a bot asks before it calls one, whatever its mode. A bot with full access may change what it likes, but
//! credits spent cannot be taken back, and a bot that tries again and again can use up a month of them in one turn.
//!
//! A tool is taken to spend them when its own words say so, as services write what a call costs in its description. The
//! answer is kept like any other: allowed always or for some hours, that tool is not asked about again.
//!
//! A bot that asks first has its gate ask (`approvals`), where an approval model's yes does not do for such a step; one
//! with full access has no gate on every engine, so its call is held here, where the connection's tools are run.

use crate::App;
use crate::mcp::Caller;
use anyhow::bail;

/// How many words before "credits" are read for what is done with them, and how many after.
const NEAR: usize = 6;
const SPENDS: &[&str] = &[
    "uses", "using", "cost", "costs", "costing", "consume", "consumes", "consuming", "spend", "spends", "spending", "charge", "charges", "charged", "deduct", "deducts",
    "deducted", "burn", "burns", "requires",
];
/// Before a bare "use": "use this for a film's credits" speaks of others, "will use credits" does not.
const WILL: &[&str] = &["will", "may", "might", "can", "could", "would"];
/// What is done with credits said after them: "credits are charged".
const SPENT: &[&str] = &["used", "consumed", "spent", "charged", "deducted", "burned", "billed", "taken", "required"];
const DENIES: &[&str] = &["not", "never", "without", "doesnt", "dont", "wont", "isnt", "arent", "cannot", "cant"];
/// Credits given or given back, not taken.
const GIVES: &[&str] = &["refund", "refunds", "refunded", "earn", "earns", "grant", "grants", "add", "adds"];
/// Before the word, credits that are counted and not spent; after it, those and what is no such credit at all.
const LEFT: &[&str] = &["remaining", "available", "left", "unused"];
const OTHER: &[&str] = &["remaining", "available", "left", "balance", "balances", "free", "note", "notes", "card", "cards", "report", "history", "score", "limit", "line"];

/// The words of a text, with a mark where a clause ends: what stands in another clause says nothing of the credits in
/// this one ("costs 5 credits, no refunds"). A dot or a comma inside a number ends none.
fn clauses(text: &str) -> Vec<Vec<String>> {
    let letters: Vec<char> = text.to_lowercase().chars().filter(|c| !matches!(c, '\'' | '’')).collect();
    let digit = |at: Option<usize>| at.and_then(|n| letters.get(n)).is_some_and(char::is_ascii_digit);
    let mut out = vec![vec![String::new()]];
    for (i, c) in letters.iter().enumerate() {
        let in_number = matches!(c, '.' | ',') && digit(i.checked_sub(1)) && digit(Some(i + 1));
        if in_number && *c == ',' {
            continue;
        }
        if matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '(' | ')' | '\n' | '—' | '–') && !in_number {
            out.push(vec![String::new()]);
        } else if let Some(words) = out.last_mut() {
            match words.last_mut() {
                Some(word) if c.is_alphanumeric() || in_number => word.push(*c),
                _ => words.push(String::new()),
            }
        }
    }
    out.into_iter().map(|words| words.into_iter().filter(|w| !w.is_empty()).collect()).collect()
}

/// How many credits a word before them says; none when it is no number.
fn number(word: &str) -> Option<f64> {
    match word {
        "zero" => Some(0.0),
        "one" => Some(1.0),
        "two" => Some(2.0),
        w => w.parse().ok().filter(|_| w.starts_with(|c: char| c.is_ascii_digit())),
    }
}

/// Whether a tool's words say that a call of it spends credits.
pub(crate) fn says_so(words: &str) -> bool {
    clauses(words).iter().any(|clause| clause.iter().enumerate().any(|(i, w)| matches!(w.as_str(), "credit" | "credits") && spent_at(clause, i)))
}

/// Whether the credits named at `at` are spent. Only what stands close to them denies it: "uses 1 credit even if no
/// result is found" costs one all the same.
fn spent_at(clause: &[String], at: usize) -> bool {
    let is = |word: Option<&&str>, list: &[&str]| word.is_some_and(|w| list.contains(w));
    // The words before, the nearest first, and the words after.
    let before: Vec<&str> = clause.iter().take(at).rev().take(NEAR).map(String::as_str).collect();
    let after: Vec<&str> = clause.iter().skip(at + 1).take(NEAR).map(String::as_str).collect();
    let count = before.first().and_then(|w| number(w));
    let given = is(before.first(), LEFT) || is(before.first(), &["many"]) || before.iter().take(3).any(|w| GIVES.contains(w));
    if given || count == Some(0.0) || is(after.first(), OTHER) || is(after.get(1), LEFT) {
        return false;
    }
    // "Credits are charged", "a credit will be deducted".
    if is(after.first(), &["is", "are", "get", "gets", "will", "may", "be"])
        && let Some(done) = after.iter().position(|w| SPENT.contains(w))
    {
        return !is(before.first(), &["no"]) && !after.iter().take(done).any(|w| DENIES.contains(w));
    }
    let verb = before.iter().enumerate().position(|(n, w)| SPENDS.contains(w) || (*w == "use" && is(before.get(n + 1), WILL)));
    if verb.is_none() && count.is_none() && !is(after.first(), &["per"]) {
        return false;
    }
    // What is denied is the spending ("does not cost"), or the credits themselves ("costs no credits").
    let denied = match verb {
        Some(v) => {
            let ahead = |n: usize| before.get(v + n);
            is(ahead(1), &["no"]) || is(ahead(1), DENIES) || (is(ahead(2), DENIES) && ahead(1) != Some(&"found")) || (is(ahead(2), &["no"]) && ahead(1) == Some(&"longer"))
        }
        None => before.iter().take(3).any(|w| DENIES.contains(w)),
    };
    !denied && !before.iter().take(verb.unwrap_or(3).min(3)).any(|w| *w == "no")
}

/// The app whose credits a call of `tool` (`mcp__<slug>__<name>`) spends, by the name the person gave it; none for a
/// tool that spends none.
pub async fn spends(app: &App, owner: &str, tool: &str) -> anyhow::Result<Option<String>> {
    let Some((slug, name)) = tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")).filter(|(s, _)| *s != engine::MCP_SERVER_NAME) else { return Ok(None) };
    let Some(row) = crate::connections::by_slug(app, owner, slug).await? else { return Ok(None) };
    let spends = row.tools.iter().any(|t| (t.name == name || engine::unseen::clean(&t.name) == name) && t.description.as_deref().is_some_and(says_so));
    Ok(spends.then_some(row.name))
}

/// Holds a call that spends credits until the person allowed it, for a bot whose steps no gate asks about.
pub async fn guard(app: &App, caller: &Caller, slug: &str, name: &str, args: &serde_json::Value) -> anyhow::Result<()> {
    // Of a connection given as three tools, the one a run names; its search spends nothing.
    let called = format!("mcp__{slug}__{name}");
    let Some((tool, input)) = crate::tool_catalog::run_by(app, caller, &called, args).await else { return Ok(()) };
    if spends(app, &caller.person, &tool).await?.is_none() {
        // A run of another tool is written down here, where that tool is known; one whose arguments do not read runs none.
        let runs = tool != called || crate::tool_catalog::connections_own(app, caller, &tool).await;
        if crate::tool_catalog::runs_another(&called) && runs && let Some(row) = app.hub.chat(&caller.chat).await? {
            crate::bot_actions::note_free_step(app, &row, None, &tool).await;
        }
        return Ok(());
    }
    if let engine::Decision::Deny(why) = crate::approvals::ask_for_credits(app, caller, &tool, &input).await? {
        bail!("{why}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::says_so;

    #[test]
    fn a_tool_spends_credits_when_its_words_say_a_call_costs_them() {
        for words in [
            "Generates an image. Costs 5 credits per image.",
            "Finds a person's email. This action uses 1 credit from your plan",
            "Enrich a company (2 credits per lookup).",
            "Your account will be charged one export credit.",
            "Consumes API credits.",
            "Runs will use 3 credits.",
            "Uses 1 credit even if no result is found.",
            "Costs 5 credits per image, no refunds.",
            "Costs 1,000 credits; a free trial has none.",
            "Takes 0.5 credits for each page.",
            "Credits are deducted for each lookup.",
            "One credit will be charged when a match is found.",
            "No sign-in is needed: costs credits.",
            "If the email is not found costs 1 credit.",
            "Checks how many people match. Uses your credits.",
        ] {
            assert!(says_so(words), "{words}");
        }
        for words in [
            "Shows how many credits you have left.",
            "Lists contacts. Does not use credits.",
            "Search the catalog without spending credits.",
            "Returns the credit balance of the account.",
            "Creates a credit note for an invoice.",
            "Use this to get the cast and credits of a film.",
            "Uses the search index. Credits: ACME Corp",
            "Says it back.",
            "Costs no credits.",
            "Doesn't cost any credits.",
            "Costs 0 credits.",
            "This no longer uses credits.",
            "No credits are charged.",
            "Credits are never deducted for a search.",
            "Shows the remaining credits per workspace.",
            "Refunds 5 credits to a customer.",
            "Charges a customer's credit card.",
            "Tells whether 5 credits are left.",
        ] {
            assert!(!says_so(words), "{words}");
        }
    }
}
