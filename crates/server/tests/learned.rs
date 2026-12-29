//! What bots learned, gathered in one answer; a bot's skill changes written down and taken back; and the weekly look
//! for repeated work, which only proposes and only where it is turned on. The script engine answers a look with the
//! skill a request spells out as `find-skill: {json}`.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Learned, ServerSettings, SkillChange, SkillHistory};
use serde_json::json;
use std::path::PathBuf;

struct Setting {
    s: Server,
    data: PathBuf,
    chat: String,
    owner: String,
    bot: String,
    _dir: tempfile::TempDir,
}

impl Setting {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let s = Server::start(&data).await;
        let chat = s.chat().await;
        let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
        Self { s, data, chat, owner: row.owner, bot: row.bot.id, _dir: dir }
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> (u16, String) {
        self.s.http(method, path, body.map(|b| b.to_string()).as_deref(), &[]).await
    }

    async fn write(&self, name: &str, body: &str) {
        let (status, text) = self.call("PUT", &format!("/api/bots/{}/skills/{name}", self.bot), Some(json!({ "description": "Rapor yazılırken", "body": body }))).await;
        assert_eq!(status, 200, "{text}");
    }

    async fn history(&self) -> Vec<SkillChange> {
        let (status, text) = self.call("GET", &format!("/api/bots/{}/skill-history", self.bot), None).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str::<SkillHistory>(&text).unwrap().changes
    }

    async fn restore(&self, change: &SkillChange) -> u16 {
        self.call("POST", &format!("/api/bots/{}/skills/{}/restore", self.bot, change.name), Some(json!({ "change": change.id }))).await.0
    }

    fn file(&self, place: &str, name: &str) -> PathBuf {
        self.data.join(format!("workspaces/{}/{place}/skills/{name}/SKILL.md", self.bot))
    }

    /// The skill's instructions, the same where each agent looks.
    fn reads(&self, name: &str) -> Option<String> {
        let [claude, agents] = [".claude", ".agents"].map(|p| std::fs::read_to_string(self.file(p, name)).ok());
        assert_eq!(claude, agents, "both places hold the same");
        claude.map(|t| server::skills::parse(&t).unwrap().2)
    }

    async fn learned(&self) -> Learned {
        let (status, text) = self.call("GET", "/api/learned", None).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn turn(&self, on: bool) -> ServerSettings {
        let (status, text) = self.call("PATCH", "/api/settings", Some(json!({ "features": { "proactiveSkillProposals": on } }))).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn sql(&self, sql: &str, binds: &[&str]) {
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(self.data.join("openrustbot.sqlite"));
        let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
        let mut q = sqlx::query(sql);
        for b in binds {
            q = q.bind((*b).to_owned());
        }
        q.execute(&mut conn).await.unwrap();
    }

    /// `n` requests of the person's in their chat with the bot, one of them spelling out what the look finds.
    async fn ask(&self, n: usize, finds: &serde_json::Value) {
        // Any hour is one of theirs, so the test does not hang on the time of day.
        self.sql("UPDATE people SET remind_from = 0, remind_until = 24", &[]).await;
        let now = jiff::Timestamp::now().as_millisecond();
        for i in 0..n {
            let text = if i == 0 { format!("find-skill: {finds}") } else { format!("Haftalık satış raporunu yaz {i}") };
            self.sql(
                &format!("INSERT INTO messages (id, chat, author_kind, author_id, parts, text, status, created_at, rev) VALUES (?, ?, 'person', ?, '[]', ?, 'done', {}, 1)", now - 60_000 + i as i64),
                &[&format!("m-{now}-{i}"), &self.chat, &self.owner, &text],
            )
            .await;
        }
    }
}

/// One pass of the look; the other tests of this program run theirs one at a time with it.
async fn look(app: &server::App) -> usize {
    loop {
        if let Some(proposed) = server::skill_finder::run_due(app).await {
            return proposed;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

fn found(name: &str, seen: &[usize]) -> serde_json::Value {
    json!({ "name": name, "description": "Haftalık satış raporu istendiğinde", "steps": ["Satışları topla.", "Raporu yaz."], "seen": seen })
}

#[tokio::test]
async fn a_change_to_a_skill_is_written_down_and_taken_back() {
    let t = Setting::new().await;
    t.write("rapor", "Bir").await;
    t.write("rapor", "İki").await;
    // The same text again is no change.
    t.write("rapor", "İki").await;
    t.write("notlar", "Kalır").await;
    let all = t.history().await;
    let of = |name: &str| all.iter().filter(|c| c.name == name).cloned().collect::<Vec<_>>();
    let rapor = of("rapor");
    assert_eq!(rapor.len(), 2, "{rapor:?}");
    assert!(rapor[0].before.as_deref().unwrap().ends_with("Bir") && rapor[0].after.as_deref().unwrap().ends_with("İki"));
    assert_eq!((rapor[0].by.as_str(), rapor[0].restorable, rapor[1].restorable), ("person", true, false));

    assert_eq!(t.restore(&rapor[1]).await, 409, "changed since");
    assert_eq!(t.restore(&rapor[0]).await, 204);
    assert_eq!(t.reads("rapor").as_deref(), Some("Bir"));
    assert_eq!(t.reads("notlar").as_deref(), Some("Kalır"), "another skill is left alone");

    // Deleted, and brought back.
    assert_eq!(t.call("DELETE", &format!("/api/bots/{}/skills/rapor", t.bot), None).await.0, 204);
    let gone = t.history().await.remove(0);
    assert_eq!((gone.name.as_str(), gone.after.clone(), gone.restorable), ("rapor", None, true));
    assert_eq!(t.restore(&gone).await, 204);
    assert_eq!(t.reads("rapor").as_deref(), Some("Bir"));

    // Taking back that it was added takes it away, not what lies beside it.
    let added = of("notlar").remove(0);
    let beside = t.file(".claude", "notlar").with_file_name("tablo.csv");
    std::fs::write(&beside, "a").unwrap();
    assert_eq!(t.restore(&added).await, 204);
    assert_eq!(t.reads("notlar"), None);
    assert!(beside.exists());
}

#[tokio::test]
async fn a_skill_changed_in_its_folder_is_written_down_when_it_is_seen() {
    let t = Setting::new().await;
    t.write("rapor", "Bir").await;
    for place in [".claude", ".agents"] {
        std::fs::write(t.file(place, "rapor"), server::skills::text("rapor", "Rapor yazılırken", "Botun yazdığı")).unwrap();
    }
    let seen = t.history().await.remove(0);
    assert_eq!((seen.by.as_str(), seen.restorable), ("outside", true));
    assert_eq!(t.history().await.len(), 2, "written down once");
    assert_eq!(t.restore(&seen).await, 204);
    assert_eq!(t.reads("rapor").as_deref(), Some("Bir"));
}

#[tokio::test]
async fn a_skill_given_to_every_bot_is_written_down_and_turned_off_by_taking_it_back() {
    let t = Setting::new().await;
    let give = |locked: bool| t.call("PUT", "/api/shared-skills/server/dil", Some(json!({ "description": "Yazarken", "body": "Kısa yaz", "locked": locked })));
    assert_eq!(give(true).await.0, 204);
    let given = t.history().await.remove(0);
    assert_eq!((given.by.as_str(), given.restorable), ("shared", false), "locked");
    assert_eq!(t.restore(&given).await, 409);
    assert_eq!(give(false).await.0, 204);
    assert_eq!(t.restore(&given).await, 204);
    assert_eq!(t.reads("dil"), None);
    assert_eq!(give(false).await.0, 204);
    assert_eq!(t.reads("dil"), None, "it stays off for this bot");
}

#[tokio::test]
async fn what_the_bots_learned_is_gathered() {
    let t = Setting::new().await;
    t.write("rapor", "Bir").await;
    let bot = server::notes::Scope::Bot(&t.bot);
    server::notes::create(&t.s.app.hub, &t.owner, bot, "Raporlar cuma çıkar", false, "bot", None).await.unwrap();
    let learned = t.learned().await;
    let mine = learned.bots.iter().find(|b| b.bot == t.bot).unwrap();
    assert_eq!((mine.notes, mine.skills), (1, 1));
    assert_eq!((learned.skill_changes.len(), learned.note_changes.len()), (1, 1));
    assert!(learned.flags.is_empty() && learned.suggestions.is_empty());
}

#[tokio::test]
async fn repeated_work_is_looked_for_only_where_it_is_on_and_only_proposed() {
    let t = Setting::new().await;
    t.ask(9, &found("satis-raporu", &[2, 3, 4])).await;
    let app = &t.s.app;
    let (_, settings) = t.call("GET", "/api/settings", None).await;
    assert!(!serde_json::from_str::<ServerSettings>(&settings).unwrap().features.proactive_skill_proposals, "off until turned on");
    assert_eq!(look(app).await, 0);

    assert!(t.turn(true).await.features.proactive_skill_proposals);
    assert_eq!(look(app).await, 1);
    let proposed = t.learned().await.suggestions.remove(0);
    assert_eq!(proposed.name, "satis-raporu");
    assert_eq!(t.reads("satis-raporu"), None, "nothing is written until the person accepts");
    assert_eq!(look(app).await, 0, "a week between looks");

    // Turned down, it is not proposed again, though the work goes on.
    assert_eq!(t.call("POST", &format!("/api/skill-suggestions/{}/dismiss", proposed.id), None).await.0, 204);
    t.sql("UPDATE skill_looks SET looked_at = 1", &[]).await;
    assert_eq!(look(app).await, 0);
    assert!(t.learned().await.suggestions.is_empty());

    // Another way of working is proposed, unless it is off again.
    t.sql("DELETE FROM skill_refusals", &[]).await;
    t.sql("UPDATE skill_looks SET looked_at = 1", &[]).await;
    t.turn(false).await;
    assert_eq!(look(app).await, 0);
    t.turn(true).await;
    assert_eq!(look(app).await, 1);
}

#[tokio::test]
async fn a_look_needs_the_work_to_have_been_asked_for_often_enough() {
    let t = Setting::new().await;
    t.turn(true).await;
    // Seen twice, once by a number that is no request.
    t.ask(9, &found("satis-raporu", &[2, 3, 3, 90])).await;
    assert_eq!(look(&t.s.app).await, 0);

    let few = Setting::new().await;
    few.turn(true).await;
    few.ask(4, &found("satis-raporu", &[2, 3, 4])).await;
    assert_eq!(look(&few.s.app).await, 0);

    // A person whose bots do not go over their chats is not looked over either.
    let off = Setting::new().await;
    off.turn(true).await;
    off.ask(9, &found("satis-raporu", &[2, 3, 4])).await;
    off.sql("UPDATE people SET memory_review_every = 0", &[]).await;
    assert_eq!(look(&off.s.app).await, 0);
}

#[tokio::test]
async fn only_known_features_are_taken_and_a_change_is_written_down() {
    let t = Setting::new().await;
    assert_eq!(t.call("PATCH", "/api/settings", Some(json!({ "features": { "everything": true } }))).await.0, 400);
    t.turn(true).await;
    let (status, log) = t.call("GET", "/api/access-log", None).await;
    assert_eq!(status, 200, "{log}");
    assert!(log.contains("proactiveSkillProposals:on"), "{log}");
}
