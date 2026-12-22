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

/// How many words before "credits" are read for what is done with them.
const NEAR: usize = 6;
const SPENDS: &[&str] = &[
    "uses", "cost", "costs", "costing", "consume", "consumes", "consuming", "spend", "spends", "spending", "charge", "charges", "charged", "deduct", "deducts", "deducted",
    "burn", "burns", "per",
];
/// Words by which a sentence speaks of credits without spending any: it says there are none to pay, or tells how many
/// are left.
const SPARES: &[&str] = &["no", "not", "never", "without", "doesn", "don", "won", "free", "zero", "remaining", "left", "balance", "many", "refund", "refunds"];

/// Whether a tool's words say that a call of it spends credits.
fn says_so(words: &str) -> bool {
    words.split(['.', '\n', ';', '!', '?']).any(|sentence| {
        let lower = sentence.to_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        if words.iter().any(|w| SPARES.contains(w)) {
            return false;
        }
        words.iter().enumerate().any(|(i, w)| {
            // "Uses your credits", and a number of them: "1 credit", "credits per call". "Use this for a film's credits"
            // speaks of others, so a bare "use" does not count.
            let before = words.iter().take(i).rev().take(NEAR);
            let counted = i.checked_sub(1).and_then(|n| words.get(n)).is_some_and(|n| *n == "one" || n.bytes().all(|b| b.is_ascii_digit()));
            let after = words.get(i + 1).is_some_and(|n| *n == "per");
            matches!(*w, "credit" | "credits") && (after || counted || before.into_iter().any(|b| SPENDS.contains(b)))
        })
    })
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
    let Some((tool, input)) = crate::tool_catalog::seen_through(&format!("mcp__{slug}__{name}"), args) else { return Ok(()) };
    if spends(app, &caller.person, &tool).await?.is_none() {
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
        ] {
            assert!(!says_so(words), "{words}");
        }
    }
}
