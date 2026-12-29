//! Skills written through the API land where both CLIs read them.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use sha2::Digest;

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

#[tokio::test]
async fn a_skill_is_written_for_both_clis_changed_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let (_, state) = s.http("GET", "/api/state", None, &[]).await;
    let bot = serde_json::from_str::<protocol::ServerState>(&state).unwrap().bots[0].id.clone();
    let url = format!("/api/bots/{bot}/skills/weekly-report");
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    assert_eq!((status, body.as_str()), (200, "[]"), "a new bot has no skills folder yet");

    let put = r#"{"description":"Her cuma:\n \"kısa\" rapor","body":"1. Topla\n2. Yaz\n"}"#;
    let (status, body) = s.http("PUT", &url, Some(put), &[]).await;
    assert_eq!(status, 200, "{body}");
    let written = "---\nname: \"weekly-report\"\ndescription: \"Her cuma: \\\"kısa\\\" rapor\"\n---\n\n1. Topla\n2. Yaz\n";
    for place in [".claude", ".agents"] {
        let path = data.join(format!("workspaces/{bot}/{place}/skills/weekly-report/SKILL.md"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), written);
    }
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    let list: Vec<protocol::Skill> = serde_json::from_str(&body).unwrap();
    assert_eq!(list, [protocol::Skill { name: "weekly-report".into(), description: "Her cuma: \"kısa\" rapor".into(), ..Default::default() }]);
    // One written by hand without a header is listed, and said to be unreadable.
    let loose = data.join(format!("workspaces/{bot}/.claude/skills/loose"));
    std::fs::create_dir_all(&loose).unwrap();
    std::fs::write(loose.join("SKILL.md"), "Just steps, no header").unwrap();
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    let list: Vec<protocol::Skill> = serde_json::from_str(&body).unwrap();
    assert!(list.iter().any(|k| k.name == "loose" && k.unreadable), "{list:?}");
    std::fs::remove_dir_all(&loose).unwrap();

    // A script next to it stays when the instructions change.
    std::fs::write(data.join(format!("workspaces/{bot}/.claude/skills/weekly-report/collect.sh")), "echo").unwrap();
    s.http("PUT", &url, Some(r#"{"description":"Rapor","body":"Yeni"}"#), &[]).await;
    let (_, body) = s.http("GET", &url, None, &[]).await;
    let one: protocol::SkillText = serde_json::from_str(&body).unwrap();
    assert_eq!((one.description.as_str(), one.body.as_str()), ("Rapor", "Yeni"));
    assert!(data.join(format!("workspaces/{bot}/.claude/skills/weekly-report/collect.sh")).exists());

    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/skills/Weekly%20Report"), Some(put), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("örneğin weekly-report"), "{body}");
    assert_eq!(s.http("PUT", &url, Some(r#"{"description":" ","body":"x"}"#), &[]).await.0, 400);
    assert_eq!(s.http("PUT", &url, Some(r#"{"description":"x","body":"  "}"#), &[]).await.0, 400);
    assert_eq!(s.http("GET", &format!("/api/bots/{bot}/skills/nope"), None, &[]).await.0, 404);
    // A name that walks out of the skills folder reaches nothing.
    for name in ["%2E%2E", "%2E%2E%2F%2E%2E", "..%2F.claude"] {
        assert_eq!(s.http("GET", &format!("/api/bots/{bot}/skills/{name}"), None, &[]).await.0, 404, "{name}");
        assert_eq!(s.http("DELETE", &format!("/api/bots/{bot}/skills/{name}"), None, &[]).await.0, 404, "{name}");
    }
    assert!(data.join(format!("workspaces/{bot}/.claude/skills/weekly-report/SKILL.md")).exists());

    // Someone the bot is shared with to talk sees its skills but does not change them.
    let ada = another_person(&s, &data).await;
    let share = r#"{"shares":[{"person":"p-ada","level":"talk"}]}"#;
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(share), &[]).await.0, 200);
    let as_ada = [("Authorization", ada.as_str())];
    assert_eq!(s.http("GET", &format!("/api/bots/{bot}/skills"), None, &as_ada).await.0, 200);
    assert_eq!(s.http("GET", &url, None, &as_ada).await.0, 403);
    assert_eq!(s.http("PUT", &url, Some(put), &as_ada).await.0, 403);
    assert_eq!(s.http("DELETE", &url, None, &as_ada).await.0, 403);

    assert_eq!(s.http("DELETE", &url, None, &[]).await.0, 204);
    for place in [".claude", ".agents"] {
        assert!(!data.join(format!("workspaces/{bot}/{place}/skills/weekly-report")).exists());
    }
    assert_eq!(s.http("DELETE", &url, None, &[]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn a_skill_chosen_for_new_bots_is_written_into_each_as_its_bot_has_it_now() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let (_, state) = s.http("GET", "/api/state", None, &[]).await;
    let bot = serde_json::from_str::<protocol::ServerState>(&state).unwrap().bots[0].id.clone();
    let ada = another_person(&s, &data).await;
    let url = format!("/api/bots/{bot}/skills/tone");
    let give = format!(r#"{{"bot":"{bot}"}}"#);
    let one = "/api/new-bot-skills/tone";
    let (status, body) = s.http("PUT", one, Some(&give), &[]).await;
    assert_eq!(status, 404, "the bot has no such skill: {body}");
    s.http("PUT", &url, Some(r#"{"description":"Dil","body":"Sade yaz"}"#), &[]).await;
    let (status, body) = s.http("PUT", one, Some(&give), &[]).await;
    assert_eq!(status, 204, "{body}");
    let (status, body) = s.http("PUT", one, Some(&give), &[("Authorization", &ada)]).await;
    assert!((400..500).contains(&status), "another person's bot gives none: {status} {body}");
    let (_, body) = s.http("GET", "/api/new-bot-skills", None, &[]).await;
    assert_eq!(serde_json::from_str::<Vec<protocol::NewBotSkill>>(&body).unwrap(), [protocol::NewBotSkill { name: "tone".into(), bot: bot.clone() }]);

    let new = async |auth: &[(&str, &str)]| {
        let (status, body) = s.http("POST", "/api/bots", Some(r#"{"name":"New","engine":"script"}"#), auth).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id
    };
    let written = |bot: &str| std::fs::read_to_string(data.join(format!("workspaces/{bot}/.claude/skills/tone/SKILL.md"))).ok();
    // Changed since it was chosen: the new bot gets it as it is now.
    s.http("PUT", &url, Some(r#"{"description":"Dil","body":"Kısa yaz"}"#), &[]).await;
    assert!(written(&new(&[]).await).unwrap().contains("Kısa yaz"));
    // Gone from its bot: the words it was chosen with.
    s.http("DELETE", &url, None, &[]).await;
    let second = new(&[]).await;
    assert!(written(&second).unwrap().contains("Sade yaz"));
    assert_eq!(written(&new(&[("Authorization", &ada)]).await), None, "another person's new bot gets none of them");

    let (status, _) = s.http("DELETE", one, None, &[]).await;
    assert_eq!(status, 204);
    assert_eq!(written(&new(&[]).await), None);
    assert!(written(&second).is_some(), "the bots that have it keep it");
    s.shutdown().await;
}
