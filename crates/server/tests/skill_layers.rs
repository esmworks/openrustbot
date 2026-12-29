//! Skills given to every bot at once, and what stands when a bot has one of the same name.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Skill, SkillLayer};
use serde_json::json;
use sha2::Digest;
use std::path::PathBuf;

/// The server, two bots of its owner and Ada, who only uses it, with a bot of hers.
struct Setting {
    s: Server,
    data: PathBuf,
    first: String,
    second: String,
    hers: String,
    ada: String,
    _dir: tempfile::TempDir,
}

impl Setting {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let s = Server::start(&data).await;
        let (_, state) = s.http("GET", "/api/state", None, &[]).await;
        let first = serde_json::from_str::<protocol::ServerState>(&state).unwrap().bots[0].id.clone();
        s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
        let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
        let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
            .bind(hash)
            .execute(&mut conn)
            .await
            .unwrap();
        let mut me = Self { s, data, first, second: String::new(), hers: String::new(), ada: "Bearer d-ada.ada-secret".into(), _dir: dir };
        me.second = me.new_bot(&[]).await;
        let ada = me.ada.clone();
        me.hers = me.new_bot(&[("Authorization", &ada)]).await;
        me
    }

    async fn new_bot(&self, auth: &[(&str, &str)]) -> String {
        let (status, body) = self.s.http("POST", "/api/bots", Some(r#"{"name":"New","engine":"script"}"#), auth).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id
    }

    async fn share(&self, layer: &str, name: &str, body: &str, locked: bool) {
        let put = json!({ "description": "Kural", "body": body, "locked": locked }).to_string();
        let (status, text) = self.s.http("PUT", &format!("/api/shared-skills/{layer}/{name}"), Some(&put), &[]).await;
        assert_eq!(status, 204, "{text}");
    }

    async fn unshare(&self, layer: &str, name: &str) {
        assert_eq!(self.s.http("DELETE", &format!("/api/shared-skills/{layer}/{name}"), None, &[]).await.0, 204);
    }

    async fn own(&self, bot: &str, name: &str, body: &str) -> u16 {
        let put = json!({ "description": "Kural", "body": body }).to_string();
        self.s.http("PUT", &format!("/api/bots/{bot}/skills/{name}"), Some(&put), &[]).await.0
    }

    async fn take(&self, bot: &str, name: &str) -> u16 {
        self.s.http("DELETE", &format!("/api/bots/{bot}/skills/{name}"), None, &[]).await.0
    }

    fn file(&self, bot: &str, name: &str) -> PathBuf {
        self.data.join(format!("workspaces/{bot}/.claude/skills/{name}/SKILL.md"))
    }

    /// The skill's instructions as the agent finds them, which are the same in both places.
    fn reads(&self, bot: &str, name: &str) -> Option<String> {
        let claude = std::fs::read_to_string(self.file(bot, name)).ok();
        let agents = std::fs::read_to_string(self.data.join(format!("workspaces/{bot}/.agents/skills/{name}/SKILL.md"))).ok();
        assert_eq!(claude, agents, "both places hold the same");
        claude.map(|t| server::skills::parse(&t).unwrap().2)
    }

    async fn listed(&self, bot: &str, name: &str) -> Option<Skill> {
        let (status, body) = self.s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<Vec<Skill>>(&body).unwrap().into_iter().find(|k| k.name == name)
    }
}

#[tokio::test]
async fn the_bots_own_comes_before_the_persons_and_that_before_the_servers() {
    let t = Setting::new().await;
    assert_eq!(t.listed(&t.first, "tone").await, None, "nothing is shared until somebody shares it");
    t.own(&t.first, "tone", "Botun").await;
    t.share("server", "tone", "Sunucunun", false).await;
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Botun"));
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("Sunucunun"), "a bot there already is given it at once");
    assert_eq!(t.reads(&t.hers, "tone").as_deref(), Some("Sunucunun"), "and so is another person's");
    assert_eq!(t.reads(&t.new_bot(&[]).await, "tone").as_deref(), Some("Sunucunun"));

    t.share("person", "tone", "Kişinin", false).await;
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("Kişinin"));
    assert_eq!(t.reads(&t.hers, "tone").as_deref(), Some("Sunucunun"), "a person's reach their own bots only");
    let own = t.listed(&t.first, "tone").await.unwrap();
    assert_eq!((own.layer, own.overrides), (None, Some(SkillLayer::Person)));
    let given = t.listed(&t.second, "tone").await.unwrap();
    assert_eq!((given.layer, given.overrides, given.locked), (Some(SkillLayer::Person), None, false));

    // The bot's own gone, the shared one takes its place; that one gone too, the next.
    assert_eq!(t.take(&t.first, "tone").await, 204);
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Kişinin"));
    t.unshare("person", "tone").await;
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Sunucunun"));
    t.unshare("server", "tone").await;
    assert_eq!(t.reads(&t.first, "tone"), None);
    assert!(!t.file(&t.first, "tone").parent().unwrap().exists(), "nor is an empty folder left");
    t.s.shutdown().await;
}

#[tokio::test]
async fn the_folder_is_brought_in_line_before_an_agent_starts() {
    let t = Setting::new().await;
    t.share("server", "tone", "Sunucunun", true).await;
    std::fs::remove_dir_all(t.file(&t.first, "tone").parent().unwrap()).unwrap();
    let chat = t.s.chat().await;
    let mut feed = t.s.connect(None).await;
    t.s.send(&chat, "n1", "merhaba").await;
    feed.until_bot_message().await;
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Sunucunun"));
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_locked_skill_stands_and_the_bots_own_comes_back_after_it() {
    let t = Setting::new().await;
    t.own(&t.first, "tone", "Botun").await;
    t.share("person", "tone", "Kişinin", true).await;
    t.share("server", "tone", "Sunucunun", true).await;
    for bot in [&t.first, &t.second] {
        assert_eq!(t.reads(bot, "tone").as_deref(), Some("Sunucunun"), "the server's lock stands over the person's");
        assert!(t.listed(bot, "tone").await.unwrap().locked);
        assert_eq!(t.own(bot, "tone", "Başka").await, 409);
        assert_eq!(t.take(bot, "tone").await, 409);
    }
    // A bot writes in its own folder as it likes; before it next works the locked one is back.
    std::fs::write(t.file(&t.first, "tone"), "---\nname: tone\n---\nBozuk").unwrap();
    std::fs::remove_dir_all(t.file(&t.second, "tone").parent().unwrap()).unwrap();
    for bot in [&t.first, &t.second] {
        assert!(server::skill_layers::settle(&t.s.app, bot).await.unwrap());
        assert_eq!(t.reads(bot, "tone").as_deref(), Some("Sunucunun"));
        assert!(!server::skill_layers::settle(&t.s.app, bot).await.unwrap(), "a second time changes nothing");
    }
    t.unshare("server", "tone").await;
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Kişinin"));
    // Only the lock is lifted; the words stay as they were.
    let (status, text) = t.s.http("PUT", "/api/shared-skills/person/tone", Some(r#"{"locked":false}"#), &[]).await;
    assert_eq!(status, 204, "{text}");
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Botun"), "what the bot had is as it was");
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("Kişinin"));
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_shared_skill_is_turned_off_for_one_bot_and_an_edit_by_hand_is_kept() {
    let t = Setting::new().await;
    t.share("person", "tone", "Bir", false).await;
    assert_eq!(t.take(&t.first, "tone").await, 204);
    assert_eq!(t.reads(&t.first, "tone"), None);
    t.share("person", "tone", "İki", false).await;
    assert_eq!(t.reads(&t.first, "tone"), None, "it stays off as the words change");
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("İki"));
    let off = t.listed(&t.first, "tone").await.unwrap();
    assert!(off.off && off.layer == Some(SkillLayer::Person), "{off:?}");
    let on = format!("/api/bots/{}/skills/tone/on", t.first);
    assert_eq!(t.s.http("POST", &on, None, &[]).await.0, 204);
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("İki"));
    assert_eq!(t.s.http("POST", &on, None, &[]).await.0, 404, "it is on already");

    // Changed in the bot's folder it is the bot's own from then on.
    let by_hand = "---\nname: tone\ndescription: Elle\n---\nElle yazıldı\n";
    for place in [".claude", ".agents"] {
        std::fs::write(t.data.join(format!("workspaces/{}/{place}/skills/tone/SKILL.md", t.second)), by_hand).unwrap();
    }
    t.share("person", "tone", "Üç", false).await;
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("Elle yazıldı"));
    t.unshare("person", "tone").await;
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("Elle yazıldı"));
    assert_eq!(t.reads(&t.first, "tone"), None);
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_skill_shared_from_a_bot_follows_the_shared_words_and_stays_with_that_bot() {
    let t = Setting::new().await;
    t.own(&t.first, "tone", "Botun").await;
    let from = json!({ "bot": t.first }).to_string();
    assert_eq!(t.s.http("PUT", "/api/shared-skills/person/tone", Some(&from), &[]).await.0, 204);
    assert_eq!(t.reads(&t.second, "tone").as_deref(), Some("Botun"));
    assert_eq!(t.listed(&t.first, "tone").await.unwrap().layer, Some(SkillLayer::Person));
    t.share("person", "tone", "Yeni", false).await;
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Yeni"));
    t.unshare("person", "tone").await;
    assert_eq!(t.reads(&t.first, "tone").as_deref(), Some("Yeni"), "the bot it came from had it before the others");
    assert_eq!(t.listed(&t.first, "tone").await.unwrap().layer, None);
    assert_eq!(t.reads(&t.second, "tone"), None);
    t.s.shutdown().await;
}

#[tokio::test]
async fn only_the_servers_managers_change_its_skills_and_each_change_is_recorded() {
    let t = Setting::new().await;
    let as_ada = [("Authorization", t.ada.as_str())];
    let put = r#"{"description":"Kural","body":"Metin"}"#;
    assert_eq!(t.s.http("PUT", "/api/shared-skills/server/tone", Some(put), &as_ada).await.0, 403);
    assert_eq!(t.s.http("DELETE", "/api/shared-skills/server/tone", None, &as_ada).await.0, 403);
    assert_eq!(t.s.http("PUT", "/api/shared-skills/person/hers", Some(put), &as_ada).await.0, 204, "her own bots' are hers");
    assert_eq!(t.reads(&t.hers, "hers").as_deref(), Some("Metin"));
    assert_eq!(t.reads(&t.first, "hers"), None);
    // The same rules as for a bot's own skill.
    for bad in [r#"{"description":" ","body":"x"}"#, r#"{"description":"x","body":" "}"#] {
        assert_eq!(t.s.http("PUT", "/api/shared-skills/server/tone", Some(bad), &[]).await.0, 400);
    }
    let key = json!({ "description": "Kural", "body": format!("Şunu kullan: sk-{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4") }).to_string();
    assert_eq!(t.s.http("PUT", "/api/shared-skills/server/tone", Some(&key), &[]).await.0, 400, "a key would go to every bot");
    assert_eq!(t.s.http("PUT", "/api/shared-skills/server/Bad%20Name", Some(put), &[]).await.0, 400);
    assert_eq!(t.s.http("PUT", "/api/shared-skills/server/tone", Some(r#"{"locked":true}"#), &[]).await.0, 404, "there is none to lock");

    t.share("server", "tone", "Bir", false).await;
    t.share("server", "tone", "Bir", true).await;
    t.unshare("server", "tone").await;
    let (status, body) = t.s.http("GET", "/api/access-log", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let changes: protocol::AccessChanges = serde_json::from_str(&body).unwrap();
    let seen: Vec<(&str, Option<&str>, Vec<&str>)> =
        changes.changes.iter().filter(|c| c.action.starts_with("skill.")).map(|c| (c.action.as_str(), c.name.as_deref(), c.fields.iter().map(String::as_str).collect())).collect();
    assert_eq!(seen, [("skill.unshared", Some("tone"), vec![]), ("skill.changed", Some("tone"), vec!["locked"]), ("skill.shared", Some("tone"), vec!["description", "body"])]);
    assert!(!body.contains("Metin") && !body.contains("Bir"), "no words of the skills");
    t.s.shutdown().await;
}
