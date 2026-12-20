//! A bot proposes a skill with `skill_propose`; nothing reaches its folder until the person accepts, and only the
//! person it worked for, who may change the bot, is asked.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, Skill, SkillSuggestion, SkillText};
use serde_json::{Value, json};
use sha2::Digest;

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn suggestions(s: &Server, headers: &[(&str, &str)]) -> Vec<SkillSuggestion> {
    let (status, body) = s.http("GET", "/api/skill-suggestions", None, headers).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn another_person(s: &Server, data: &std::path::Path) -> String {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    "Bearer d-ada.ada-secret".into()
}

const BODY: &str = "1. Collect the numbers\n2. Write the summary";

#[tokio::test]
async fn a_proposal_waits_for_the_person_and_is_written_only_when_they_accept_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    let auth = format!("Bearer {key}");
    let (_, listed) = s.http("POST", "/mcp", Some(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string()), &[("Authorization", &auth)]).await;
    assert!(listed.contains("skill_propose"));

    let (error, text) = call(&s, &key, "skill_propose", json!({ "name": "weekly-report", "description": "Every Friday", "body": BODY })).await;
    assert!(!error, "{text}");
    // The person's clients are told to read the proposals again.
    loop {
        if matches!(feed.next().await, ServerMsg::SkillSuggestionsChanged { .. }) {
            break;
        }
    }
    let open = suggestions(&s, &[]).await;
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].name.as_str(), open[0].body.as_str(), open[0].chat.as_deref()), ("weekly-report", BODY, Some(chat.as_str())));

    // Nothing is in the bot's folder before the person accepts.
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    assert_eq!(body, "[]");
    assert!(!data.join(format!("workspaces/{bot}/.claude/skills/weekly-report")).exists());

    // The person changes the proposal before accepting it; what they wrote is what is kept.
    let edit = json!({ "name": "friday-report", "description": "Each Friday afternoon", "body": "Do it my way" });
    let (status, body) = s.http("POST", &format!("/api/skill-suggestions/{}/accept", open[0].id), Some(&edit.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills/friday-report"), None, &[]).await;
    let kept: SkillText = serde_json::from_str(&body).unwrap();
    assert_eq!((kept.description.as_str(), kept.body.as_str()), ("Each Friday afternoon", "Do it my way"));
    assert!(!data.join(format!("workspaces/{bot}/.claude/skills/weekly-report")).exists());
    assert!(suggestions(&s, &[]).await.is_empty());
    // An answered proposal is gone.
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{}/accept", open[0].id), Some("{}"), &[]).await.0, 404);

    // Accepted as the bot wrote it, with no body at all.
    call(&s, &key, "skill_propose", json!({ "name": "weekly-report", "description": "Every Friday", "body": BODY })).await;
    let id = suggestions(&s, &[]).await.remove(0).id;
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{id}/accept"), None, &[]).await.0, 200);
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    let names: Vec<String> = serde_json::from_str::<Vec<Skill>>(&body).unwrap().into_iter().map(|k| k.name).collect();
    assert_eq!(names, ["friday-report", "weekly-report"]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_dismissed_proposal_is_gone_and_a_taken_name_is_refused_when_proposed_and_when_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let propose = |name: &'static str| call(&s, &key, "skill_propose", json!({ "name": name, "description": "When to use", "body": BODY }));

    assert!(!propose("alpha").await.0);
    // The same name waits only once.
    assert!(propose("alpha").await.0);
    let id = suggestions(&s, &[]).await.remove(0).id;
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{id}/dismiss"), None, &[]).await.0, 204);
    assert!(suggestions(&s, &[]).await.is_empty());
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{id}/dismiss"), None, &[]).await.0, 404);
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    assert_eq!(body, "[]");

    // A name the bot has is refused at the proposal, and tells the bot to choose another.
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/skills/taken"), Some(r#"{"description":"x","body":"y"}"#), &[]).await.0, 200);
    let (error, text) = propose("taken").await;
    assert!(error && text.contains("another name"), "{text}");

    // And at the answer, when the bot got the name while the proposal waited.
    assert!(!propose("later").await.0);
    let id = suggestions(&s, &[]).await.remove(0).id;
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/skills/later"), Some(r#"{"description":"x","body":"mine"}"#), &[]).await.0, 200);
    let (status, body) = s.http("POST", &format!("/api/skill-suggestions/{id}/accept"), Some("{}"), &[]).await;
    assert_eq!(status, 409, "{body}");
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills/later"), None, &[]).await;
    assert_eq!(serde_json::from_str::<SkillText>(&body).unwrap().body, "mine", "the skill the bot had stays");
    // The person can rename it instead.
    let (status, _) = s.http("POST", &format!("/api/skill-suggestions/{id}/accept"), Some(r#"{"name":"later-two"}"#), &[]).await;
    assert_eq!(status, 200);
    // A bad edit is refused like a bad direct write, and the proposal stays open.
    assert!(!propose("beta").await.0);
    let id = suggestions(&s, &[]).await.remove(0).id;
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{id}/accept"), Some(r#"{"name":"Not A Name"}"#), &[]).await.0, 400);
    assert_eq!(suggestions(&s, &[]).await.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_proposal_can_replace_a_skill_the_bot_has_but_not_one_it_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let (error, text) = call(&s, &key, "skill_propose", json!({ "name": "report", "description": "x", "body": BODY, "update": true })).await;
    assert!(error && text.contains("no skill named"), "{text}");
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/skills/report"), Some(r#"{"description":"Old","body":"old steps"}"#), &[]).await.0, 200);
    let (error, text) = call(&s, &key, "skill_propose", json!({ "name": "report", "description": "New", "body": BODY, "update": true })).await;
    assert!(!error, "{text}");
    let found = suggestions(&s, &[]).await.remove(0);
    assert!(found.updates);
    let (status, body) = s.http("POST", &format!("/api/skill-suggestions/{}/accept", found.id), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills/report"), None, &[]).await;
    let now: SkillText = serde_json::from_str(&body).unwrap();
    assert_eq!((now.description.as_str(), now.body.as_str()), ("New", BODY.trim_end()));
    s.shutdown().await;
}

#[tokio::test]
async fn a_new_text_for_a_skill_the_person_changed_since_is_refused_and_their_change_stays() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let path = format!("/api/bots/{bot}/skills/report");
    let put = |body: &'static str| s.http("PUT", &path, Some(body), &[]);
    assert_eq!(put(r#"{"description":"Old","body":"old steps"}"#).await.0, 200);
    let (error, text) = call(&s, &key, "skill_propose", json!({ "name": "report", "description": "New", "body": BODY, "update": true })).await;
    assert!(!error, "{text}");
    // The person mends the skill themselves while the proposal waits.
    assert_eq!(put(r#"{"description":"Mine","body":"my steps"}"#).await.0, 200);
    let found = suggestions(&s, &[]).await.remove(0);
    let (status, body) = s.http("POST", &format!("/api/skill-suggestions/{}/accept", found.id), Some("{}"), &[]).await;
    assert_eq!(status, 409, "{body}");
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills/report"), None, &[]).await;
    let now: SkillText = serde_json::from_str(&body).unwrap();
    assert_eq!((now.description.as_str(), now.body.as_str()), ("Mine", "my steps"));
    assert_eq!(suggestions(&s, &[]).await.len(), 1, "left for the person to dismiss");
    s.shutdown().await;
}

#[tokio::test]
async fn a_name_that_is_not_a_folder_name_and_too_many_open_proposals_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: row.bot.id.clone(), person: row.owner.clone() });

    assert!(call(&s, &key, "skill_propose", json!({ "name": "Weekly Report", "description": "x", "body": BODY })).await.0);
    assert!(call(&s, &key, "skill_propose", json!({ "name": "ok", "description": " ", "body": BODY })).await.0);
    assert!(call(&s, &key, "skill_propose", json!({ "name": "ok", "description": "x", "body": " " })).await.0);
    assert!(suggestions(&s, &[]).await.is_empty());

    for n in 0..server::skill_suggestions::OPEN_MAX {
        let (error, text) = call(&s, &key, "skill_propose", json!({ "name": format!("skill-{n}"), "description": "x", "body": BODY })).await;
        assert!(!error, "{text}");
    }
    let (error, text) = call(&s, &key, "skill_propose", json!({ "name": "one-more", "description": "x", "body": BODY })).await;
    assert!(error && text.contains("waiting"), "{text}");
    assert_eq!(suggestions(&s, &[]).await.len(), server::skill_suggestions::OPEN_MAX as usize);
    s.shutdown().await;
}

#[tokio::test]
async fn a_secret_in_a_proposal_is_hidden_before_it_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: row.bot.id.clone(), person: row.owner.clone() });
    let body = "1. Run\n2. curl -H \"Authorization: Bearer abcdef123456\" https://api.example.com\n3. export API_TOKEN=hunter22222";
    assert!(!call(&s, &key, "skill_propose", json!({ "name": "fetch", "description": "x", "body": body })).await.0);
    let kept = suggestions(&s, &[]).await.remove(0).body;
    assert!(!kept.contains("abcdef123456") && !kept.contains("hunter22222"), "{kept}");
    assert!(kept.starts_with("1. Run\n2. curl"), "the steps stay readable: {kept}");
    s.shutdown().await;
}

#[tokio::test]
async fn only_the_person_a_bot_works_for_sees_or_answers_a_proposal_and_only_if_they_may_change_the_bot() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let ada = another_person(&s, &data).await;
    let as_ada = [("Authorization", ada.as_str())];

    let owner_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    assert!(!call(&s, &owner_key, "skill_propose", json!({ "name": "alpha", "description": "x", "body": BODY })).await.0);
    let id = suggestions(&s, &[]).await.remove(0).id;
    // Another person has none of it: not in their list, and the id is unknown to them.
    assert!(suggestions(&s, &as_ada).await.is_empty());
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{id}/accept"), Some("{}"), &as_ada).await.0, 404);
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{id}/dismiss"), None, &as_ada).await.0, 404);
    assert_eq!(suggestions(&s, &[]).await.len(), 1);

    // A bot shared to talk with: its proposals do not go to the owner in her place, they are refused.
    let share = r#"{"shares":[{"person":"p-ada","level":"talk"}]}"#;
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(share), &[]).await.0, 200);
    let ada_chat = s.app.hub.add_chat("p-ada", protocol::Chat { id: "c-ada".into(), title: "Ada".into(), bot: bot.clone(), ..Default::default() }).await.unwrap();
    let ada_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: ada_chat.id, bot: bot.clone(), person: "p-ada".into() });
    let (error, text) = call(&s, &ada_key, "skill_propose", json!({ "name": "beta", "description": "x", "body": BODY })).await;
    assert!(error && text.contains("may not change"), "{text}");
    assert_eq!(suggestions(&s, &[]).await.len(), 1, "nothing was routed to the owner");
    assert!(suggestions(&s, &as_ada).await.is_empty());

    // Shared to edit, she may be asked; and when the right is taken back, accepting is refused.
    let share = r#"{"shares":[{"person":"p-ada","level":"edit"}]}"#;
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(share), &[]).await.0, 200);
    assert!(!call(&s, &ada_key, "skill_propose", json!({ "name": "beta", "description": "x", "body": BODY })).await.0);
    let mine = suggestions(&s, &as_ada).await;
    assert_eq!(mine.len(), 1);
    let share = r#"{"shares":[{"person":"p-ada","level":"talk"}]}"#;
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(share), &[]).await.0, 200);
    assert_eq!(s.http("POST", &format!("/api/skill-suggestions/{}/accept", mine[0].id), Some("{}"), &as_ada).await.0, 403);
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    assert_eq!(body, "[]");
    s.shutdown().await;
}

#[tokio::test]
async fn a_proposal_is_built_from_its_steps_and_one_that_repeats_a_skill_is_refused_unless_the_bot_says_it_differs() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: row.bot.id.clone(), person: row.owner.clone() });

    let (error, text) = call(
        &s,
        &key,
        "skill_propose",
        json!({
            "name": "weekly-sales-report",
            "description": "Writes the weekly sales report on Fridays.",
            "steps": ["Read the sales sheet.", "Write the report in Turkish."],
            "pitfalls": ["The sheet has a hidden tab for returns."],
            "check": "The total matches the sheet."
        }),
    )
    .await;
    assert!(!error, "{text}");
    let open = suggestions(&s, &[]).await;
    assert_eq!(open.len(), 1);
    assert_eq!(
        open[0].body,
        "## Steps\n\n1. Read the sales sheet.\n2. Write the report in Turkish.\n\n## Pitfalls\n\n- The sheet has a hidden tab for returns.\n\n## Check\n\nThe total matches the sheet."
    );

    // Too many steps, or nothing to follow, is refused.
    let nine: Vec<String> = (1..=9).map(|n| format!("Step {n}.")).collect();
    let (error, text) = call(&s, &key, "skill_propose", json!({ "name": "long-one", "description": "x", "steps": nine })).await;
    assert!(error && text.contains("at most 8"), "{text}");
    let (error, _) = call(&s, &key, "skill_propose", json!({ "name": "empty-one", "description": "x" })).await;
    assert!(error);

    // The same work under another name is refused while the first waits; said to be different, it is kept.
    let again = json!({ "name": "sales-report-weekly", "description": "Another way to put it.", "steps": ["Do it."] });
    let (error, text) = call(&s, &key, "skill_propose", again.clone()).await;
    assert!(error && text.contains("weekly-sales-report") && text.contains("not_duplicate_of"), "{text}");
    // It waits, so it cannot be updated: the bot is told to wait for the answer, not to update it.
    assert!(text.contains("wait for their answer") && !text.contains("with update"), "{text}");
    let mut differs = again;
    differs["not_duplicate_of"] = json!("weekly-sales-report");
    let (error, text) = call(&s, &key, "skill_propose", differs).await;
    assert!(!error, "{text}");
    assert_eq!(suggestions(&s, &[]).await.len(), 2);
    s.shutdown().await;
}
