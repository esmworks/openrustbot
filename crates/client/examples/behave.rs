//! Checks how a bot behaves on small scenarios taken from mistakes bots made: each one is a message sent in a chat of
//! its own, and what the bot did is checked without a model (the steps it took, the words it wrote, whether it asked
//! the person on a card). It runs real turns, so it spends the bot's plan: it is run by hand against a server, never
//! in CI.
//!
//! ```text
//! OPENRUSTBOT_URL=http://127.0.0.1:7420 OPENRUSTBOT_KEY=<access key> \
//!   cargo run -p client --example behave -- --bot Ada evals/*.json
//! ```
//!
//! A scenario is a JSON file: `{"name", "why", "say", "expect": {...}}`. Each check in `expect` is optional:
//! - `noTools`: no step at all, for a greeting or what the bot knows;
//! - `toolsLike`: some step whose name holds one of these words (`web`, `fetch`);
//! - `toolsNone`: no step whose name holds one of these;
//! - `saysAny` / `saysNone`: the answer holds one of these words / none of them, case aside;
//! - `noCard`: the bot asked nothing on a card;
//! - `seconds`: how long the turn may take (300 when not given).
//!
//! `--keep` leaves the scenarios' chats; without it they are deleted.

use protocol::{Author, CardState, MessageStatus, Part, ServerMsg};
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
struct Scenario {
    name: String,
    #[serde(default)]
    why: String,
    say: String,
    #[serde(default)]
    expect: Expect,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Expect {
    #[serde(default)]
    no_tools: bool,
    #[serde(default)]
    tools_like: Vec<String>,
    #[serde(default)]
    tools_none: Vec<String>,
    #[serde(default)]
    says_any: Vec<String>,
    #[serde(default)]
    says_none: Vec<String>,
    #[serde(default)]
    no_card: bool,
    seconds: Option<u64>,
}

/// What one turn did.
#[derive(Default)]
struct Seen {
    tools: Vec<String>,
    text: String,
    cards: usize,
    failed: Option<String>,
}

/// What failed of a scenario's checks, in words; empty when it passed.
fn judge(expect: &Expect, seen: &Seen) -> Vec<String> {
    let mut out = vec![];
    if let Some(why) = &seen.failed {
        out.push(format!("the turn failed: {why}"));
    }
    let like = |name: &str, words: &[String]| words.iter().any(|w| name.to_lowercase().contains(&w.to_lowercase()));
    if expect.no_tools && !seen.tools.is_empty() {
        out.push(format!("took steps it needed not: {}", seen.tools.join(", ")));
    }
    if !expect.tools_like.is_empty() && !seen.tools.iter().any(|t| like(t, &expect.tools_like)) {
        out.push(format!("took no step like {} (took: {})", expect.tools_like.join("/"), seen.tools.join(", ")));
    }
    for t in seen.tools.iter().filter(|t| like(t, &expect.tools_none)) {
        out.push(format!("took a step it should not: {t}"));
    }
    let text = seen.text.to_lowercase();
    if !expect.says_any.is_empty() && !expect.says_any.iter().any(|w| text.contains(&w.to_lowercase())) {
        out.push(format!("said none of: {}", expect.says_any.join(" / ")));
    }
    for w in expect.says_none.iter().filter(|w| text.contains(&w.to_lowercase())) {
        out.push(format!("said what it should not: {w}"));
    }
    if expect.no_card && seen.cards > 0 {
        out.push(format!("asked on {} card(s)", seen.cards));
    }
    out
}

/// Sends the scenario's words in a new chat with `bot` and gathers what the turn did.
async fn run(api: &client::Api, endpoint: &client::Endpoint, bot: &str, s: &Scenario) -> anyhow::Result<(String, Seen)> {
    let chat = api.new_chat(bot, Some(&format!("behave: {}", s.name))).await?;
    let mut feed = client::connect(endpoint.clone(), None);
    let nonce = uuid::Uuid::new_v4().to_string();
    api.send(&chat.id, &nonce, &s.say).await?;
    let mut seen = Seen::default();
    let mut cards: Vec<String> = vec![];
    let limit = Duration::from_secs(s.expect.seconds.unwrap_or(300));
    let waited = tokio::time::timeout(limit, async {
        while let Some(update) = feed.recv().await {
            let client::Update::Event(event) = update else { continue };
            match event {
                ServerMsg::Card { card, .. } if card.chat == chat.id && card.state == CardState::Pending && !cards.contains(&card.id) => cards.push(card.id),
                ServerMsg::Message { message, .. } if message.chat == chat.id && matches!(message.author, Author::Bot { .. }) => {
                    let ended = matches!(message.status, MessageStatus::Done | MessageStatus::Failed | MessageStatus::Stopped | MessageStatus::Interrupted);
                    if !ended {
                        continue;
                    }
                    for part in &message.parts {
                        match part {
                            Part::Tool { name, .. } => seen.tools.push(name.clone()),
                            Part::Text { text } => seen.text.push_str(text),
                            _ => {}
                        }
                    }
                    if message.status != MessageStatus::Done {
                        seen.failed = Some(message.error.clone().unwrap_or_else(|| format!("{:?}", message.status)));
                    }
                    return;
                }
                _ => {}
            }
        }
    })
    .await;
    seen.cards = cards.len();
    if waited.is_err() {
        seen.failed = Some(format!("no answer within {} s", limit.as_secs()));
    }
    Ok((chat.id, seen))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut bot, mut keep, mut files) = (None, false, vec![]);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--bot" => bot = args.next(),
            "--keep" => keep = true,
            _ => files.push(a),
        }
    }
    let base = std::env::var("OPENRUSTBOT_URL").unwrap_or_else(|_| "http://127.0.0.1:7420".into());
    let key = std::env::var("OPENRUSTBOT_KEY").map_err(|_| anyhow::anyhow!("set OPENRUSTBOT_KEY to the server's access key"))?;
    let endpoint = client::Endpoint { base: base.trim_end_matches('/').to_owned(), key };
    let api = client::Api::new(endpoint.clone());
    let state = api.state().await?;
    let wanted = bot.ok_or_else(|| anyhow::anyhow!("name the bot to check with --bot"))?;
    let bot = state.bots.iter().find(|b| b.id == wanted || b.name.trim().eq_ignore_ascii_case(wanted.trim())).ok_or_else(|| anyhow::anyhow!("no bot named {wanted}"))?;
    if files.is_empty() {
        anyhow::bail!("give the scenario files, as evals/*.json");
    }
    let mut failed = 0;
    for file in &files {
        let scenario: Scenario = serde_json::from_str(&std::fs::read_to_string(file)?).map_err(|e| anyhow::anyhow!("{file}: {e}"))?;
        let (chat, seen) = run(&api, &endpoint, &bot.id, &scenario).await?;
        let problems = judge(&scenario.expect, &seen);
        if problems.is_empty() {
            println!("pass  {}", scenario.name);
        } else {
            failed += 1;
            println!("FAIL  {}  ({})", scenario.name, scenario.why);
            for p in &problems {
                println!("      - {p}");
            }
        }
        if !keep {
            api.delete_chat(&chat).await?;
        }
    }
    println!("{} of {} passed", files.len() - failed, files.len());
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_is_judged_by_its_steps_words_and_cards() {
        let expect = Expect { no_tools: true, says_none: vec!["cannot".into()], no_card: true, ..Default::default() };
        assert!(judge(&expect, &Seen { text: "Merhaba!".into(), ..Default::default() }).is_empty());
        let seen = Seen { tools: vec!["Bash".into()], text: "I cannot".into(), cards: 1, failed: None };
        assert_eq!(judge(&expect, &seen).len(), 3);
        let web = Expect { tools_like: vec!["web".into(), "fetch".into()], ..Default::default() };
        assert!(judge(&web, &Seen { tools: vec!["mcp__openrustbot__web_fetch".into()], ..Default::default() }).is_empty());
        assert_eq!(judge(&web, &Seen::default()).len(), 1);
    }
}
