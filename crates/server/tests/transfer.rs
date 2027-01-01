//! Import of another bot app's export. The exports here are made up by the tests, in the shape the format has.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use i18n::Locale;
use protocol::{FallbackTarget, LeafbotImportState, Schedule, TransferPreview};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const KEY_A: &str = "0b9f8a52-6d0e-4b7e-9a51-1f6f0c1d2e3f";

fn manifest() -> Value {
    json!({
        "format": "openbot-instance-transfer",
        "version": 1,
        "source": { "appVersion": "1.0.0", "exportedAt": "2026-12-01T10:00:00.000Z" },
        "agents": [
            {
                "key": KEY_A, "name": "Yazar", "title": "Editör", "description": "Haftalık yazıları hazırlar.",
                "avatarSeed": "x", "avatarHue": null, "avatarColor": "#e91e7a", "avatar": format!("agents/{KEY_A}/avatar.png"),
                "provider": "claude", "model": "claude-opus-5-6", "reasoningEffort": "high", "notifications": true,
                "skills": [format!("agents/{KEY_A}/skills/rapor")], "files": format!("agents/{KEY_A}/workspace"),
                "history": format!("agents/{KEY_A}/history/index.json"),
                "preferences": {
                    "access": "workspace", "autoApprove": false, "apiKeyNames": ["GITHUB_TOKEN"],
                    "backupModels": { "automatic": false, "order": [
                        { "provider": "codex", "model": "gpt-5.5" }, { "provider": "openrouter", "model": "moonshotai/kimi-k2" }, { "provider": "hermes", "model": "h" }
                    ] }
                },
                "routines": [
                    { "key": "r1", "name": "Sabah", "instruction": "Özet çıkar.", "active": true, "timezone": "Europe/Istanbul",
                      "schedule": { "kind": "weekly", "weekday": 1, "time": "09:00" }, "missedPolicy": "run-once", "limitPolicy": "skip",
                      "endsAt": "2030-01-31T22:30:00.000Z" },
                    { "key": "r2", "name": "Sık", "instruction": "Bak.", "active": true, "timezone": "Mars/Base",
                      "schedule": { "kind": "interval", "amount": 3, "unit": "minutes", "anchorAt": "2026-01-01T00:00:00Z" }, "checkScript": "check.sh" }
                ],
                "memories": [
                    { "text": "Kısa cümle sever.", "inclusion": "essential" },
                    { "text": "Arşiv Drive'da.", "agentInclusion": "searchable" }
                ],
                "archivedMemories": ["eski"]
            },
            {
                "key": "agent-2", "name": "Yerel", "title": "", "description": "Notları toplar.", "avatarSeed": "y", "avatarHue": 20, "avatar": null,
                "provider": "opencode", "model": "evim/qwen", "reasoningEffort": "ultra", "notifications": true,
                "skills": ["agents/agent-2/../../../kaçak"], "files": null, "routines": [], "memories": []
            },
            { "key": "../x", "name": "Kaçak" }
        ],
        "settings": {
            "mcpServers": [
                { "id": "", "name": "Dosyalar", "transport": "stdio", "enabled": true, "command": "npx", "args": [], "env": [], "envPassthrough": [], "workingDirectory": "", "url": "", "headers": [] },
                { "id": "", "name": "Depo", "transport": "http", "enabled": true, "command": "", "args": [], "env": [], "envPassthrough": [], "workingDirectory": "", "url": "https://tools.example.com", "headers": [] }
            ],
            "customProviders": [{ "id": "evim", "name": "Evim", "baseUrl": "http://10.0.0.2/v1", "models": [], "needsApiKey": false }],
            "customAgents": [], "routineFlows": [],
            "sidebarSections": [{ "name": "İş", "agentKeys": [KEY_A] }]
        },
        "shared": "shared",
        "signedIn": ["claude"],
        "channels": [{ "key": "c1" }]
    })
}

/// The export's files besides the manifest.
fn files() -> Vec<(String, Vec<u8>)> {
    let a = |rest: &str| format!("agents/{KEY_A}/{rest}");
    vec![
        (a("avatar.png"), b"png".to_vec()),
        (a("workspace/AGENTS.md"), "Kısa yaz.\n".into()),
        (a("workspace/CLAUDE.md"), "@AGENTS.md\n".into()),
        (a("workspace/taslak/yazi.md"), "Işık".into()),
        (a("workspace/.claude/settings.json"), "{}".into()),
        (a("workspace/../../../../kacak.txt"), "x".into()),
        (a("skills/rapor/SKILL.md"), "---\nname: rapor\ndescription: >\n  Haftalık\n  raporu yazar\n---\n\n# Adımlar\nscripts/topla.py çalıştır\n".into()),
        (a("skills/rapor/scripts/topla.py"), "print(1)".into()),
        (a("history/index.json"), r#"{"threads":[{},{}],"files":[]}"#.into()),
        ("shared/ortak.txt".into(), "ortak".into()),
    ]
}

fn archive(dir: &Path, name: &str, manifest: &Value, files: Vec<(String, Vec<u8>)>) -> PathBuf {
    use std::io::Write;
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let plain = zip::write::SimpleFileOptions::default();
    let parts = [("openbot-transfer.json".to_owned(), serde_json::to_vec(manifest).unwrap())].into_iter().chain(files);
    for (name, bytes) in parts {
        let mode = if name.ends_with(".py") { 0o755 } else { 0o644 };
        zip.start_file(name, plain.unix_permissions(mode)).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.add_symlink("shared/link", "/etc/hosts", plain).unwrap();
    zip.finish().unwrap();
    path
}

async fn count(s: &Server, table: &str) -> i64 {
    sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}")).fetch_one(&s.app.hub.read).await.unwrap()
}

async fn bot_named(s: &Server, name: &str) -> protocol::Bot {
    let id: String = sqlx::query_scalar("SELECT id FROM bots WHERE name = ?").bind(name).fetch_one(&s.app.hub.read).await.unwrap();
    s.app.hub.bot(&id).await.unwrap().unwrap().1
}

#[tokio::test]
async fn a_bot_comes_over_with_what_it_knows_and_within_the_limits_it_had() {
    let dir = tempfile::tempdir().unwrap();
    let file = archive(dir.path(), "a.zip", &manifest(), files());
    let data = dir.path().join("data");
    let s = Server::start(&data).await;

    let report = server::transfer::import(&s.app, &file, true).await.unwrap();
    let c = &report.counts;
    assert_eq!((c.bots, c.notes, c.skills, c.routines, c.connections, c.files), (2, 2, 1, 2, 0, 2), "{:?}", report.lines(Locale::En));
    assert!(!report.lines(Locale::En).iter().any(|l| l.contains("only if you choose so")), "the files it copied are not said to be left");

    let bot = bot_named(&s, "Yazar").await;
    assert_eq!(bot.instructions.as_deref(), Some("Kısa yaz."));
    assert_eq!(bot.description.as_deref(), Some("Editör — Haftalık yazıları hazırlar."));
    assert_eq!((bot.engine.as_deref(), bot.model.as_deref(), bot.effort.as_deref()), (Some("claude"), Some("claude-opus-5-6"), Some("high")));
    assert_eq!((bot.folder_only, bot.approval.as_deref(), bot.color.as_deref()), (true, Some("ask"), Some("#e91e7a")));
    let group: String = sqlx::query_scalar("SELECT name FROM groups WHERE id = ?").bind(bot.group.as_deref().unwrap()).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(group, "İş");
    let (_, body) = s.http("GET", &format!("/api/bots/{}/fallbacks", bot.id), None, &[]).await;
    let kept: protocol::Fallbacks = serde_json::from_str(&body).unwrap();
    let target = |engine: &str, model: &str| FallbackTarget { engine: engine.into(), model: Some(model.into()), account: None };
    assert_eq!(kept.targets, [target("codex", "gpt-5.5"), target("codezal", "openrouter/moonshotai/kimi-k2")]);

    let notes: Vec<(String, bool, String)> = sqlx::query_as("SELECT text, essential, origin FROM notes WHERE bot = ? ORDER BY essential DESC").bind(&bot.id).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(notes, [("Kısa cümle sever.".into(), true, "person".into()), ("Arşiv Drive'da.".into(), false, "bot".into())]);

    let own = data.join("workspaces").join(&bot.id);
    for place in [".claude", ".agents"] {
        let skill = own.join(place).join("skills/rapor");
        let text = std::fs::read_to_string(skill.join("SKILL.md")).unwrap();
        assert!(text.contains("description: \"Haftalık raporu yazar\""), "{text}");
        let script = skill.join("scripts/topla.py");
        assert_eq!(std::fs::read_to_string(&script).unwrap(), "print(1)");
        #[cfg(unix)]
        assert_ne!(std::os::unix::fs::PermissionsExt::mode(&script.metadata().unwrap().permissions()) & 0o100, 0, "a script still runs");
    }
    assert_eq!(std::fs::read_to_string(own.join("taslak/yazi.md")).unwrap(), "Işık");
    assert!(!own.join("AGENTS.md").exists() && !own.join("CLAUDE.md").exists(), "its instructions are not given twice");
    assert!(!own.join(".claude/settings.json").exists(), "a settings file that could run commands stays behind");
    assert_eq!(std::fs::read_to_string(data.join("shared").join(&s.app.owner.id).join("ortak.txt")).unwrap(), "ortak");
    s.shutdown().await;
}

#[tokio::test]
async fn routines_come_in_off_and_say_what_they_lost() {
    let dir = tempfile::tempdir().unwrap();
    let file = archive(dir.path(), "a.zip", &manifest(), files());
    let s = Server::start(&dir.path().join("data")).await;
    let report = server::transfer::import(&s.app, &file, false).await.unwrap();

    let rows: Vec<(String, bool, String, String, String)> = sqlx::query_as("SELECT name, enabled, schedule, timezone, settings FROM routines ORDER BY name").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(rows.iter().all(|r| !r.1), "{rows:?}");
    let schedule = |at: usize| serde_json::from_str::<Schedule>(&rows[at].2).unwrap();
    assert_eq!((rows[0].0.as_str(), schedule(0)), ("Sabah", Schedule::Weekly { days: vec![1], time: "09:00".into() }));
    let settings: protocol::RoutineSettings = serde_json::from_str(&rows[0].4).unwrap();
    // Half past ten in the evening in UTC is the next day in Istanbul.
    assert_eq!((settings.missed, settings.skip_at_limit, settings.ends_on.as_deref()), (protocol::Missed::Run, true, Some("2030-02-01")));
    assert_eq!((rows[1].0.as_str(), rows[1].3.as_str(), schedule(1)), ("Sık", "UTC", Schedule::Unknown));
    let lines = report.lines(Locale::En);
    assert!(lines.contains(&"Routine “Sık” comes without: its schedule, its time zone, its check before running.".to_owned()), "{lines:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_second_import_adds_nothing_and_keeps_what_the_person_changed() {
    let dir = tempfile::tempdir().unwrap();
    let file = archive(dir.path(), "a.zip", &manifest(), files());
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    server::transfer::import(&s.app, &file, true).await.unwrap();
    let bot = bot_named(&s, "Yazar").await;
    let change = protocol::UpdateBot { instructions: Some("Uzun yaz.".into()), approval: Some("full".into()), ..Default::default() };
    s.app.hub.update_bot(&bot.id, &change).await.unwrap();
    let draft = data.join("workspaces").join(&bot.id).join("taslak/yazi.md");
    std::fs::write(&draft, "değişti").unwrap();
    let tables = ["bots", "groups", "notes", "routines", "chats", "connections"];
    let mut before = vec![];
    for t in tables {
        before.push(count(&s, t).await);
    }

    let report = server::transfer::import(&s.app, &file, true).await.unwrap();
    assert_eq!(report.counts, Default::default(), "{:?}", report.lines(Locale::En));
    assert!(report.lines(Locale::En).iter().any(|l| l.starts_with("2 bots were here already")));
    for (t, was) in tables.iter().zip(before) {
        assert_eq!(count(&s, t).await, was, "{t}");
    }
    let bot = bot_named(&s, "Yazar").await;
    assert_eq!((bot.instructions.as_deref(), bot.approval), (Some("Uzun yaz."), None));
    assert_eq!(std::fs::read_to_string(draft).unwrap(), "değişti");
    s.shutdown().await;
}

#[tokio::test]
async fn what_cannot_come_over_is_told_by_name_or_count() {
    let dir = tempfile::tempdir().unwrap();
    let file = archive(dir.path(), "a.zip", &manifest(), files());
    let lines = server::transfer::preview(&file, "p").unwrap().report.lines(Locale::En);
    for wanted in [
        "This file holds 2 bots, 2 notes, 1 skills, 2 routines and 0 connections. Routines come in off.",
        "Bots: Yazar, Yerel",
        "Their folders hold 2 files (1 KB), which come over only if you choose so.",
        "1 bots in the file could not be read and stay behind.",
        "Bot “Yazar” comes without: 1 of its backup models.",
        "Bot “Yerel” comes without: the AI it ran on (opencode evim/qwen); here it runs on Claude until you choose another, its instructions (the file was made without the bots' files), the skill kaçak.",
        "Not brought over: conversations with the bots (2).",
        "Not brought over: group channels (1).",
        "Not brought over: tool servers that ran as a program on that computer (1).",
    ] {
        assert!(lines.iter().any(|l| l == wanted), "{wanted}\nis not in {lines:#?}");
    }
    assert!(lines.iter().any(|l| l.starts_with("Connection “Depo” (tools.example.com) needs")), "{lines:#?}");
}

#[tokio::test]
async fn the_folder_an_export_was_unpacked_into_reads_as_the_export_does() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("export");
    let zipped = archive(dir.path(), "a.zip", &manifest(), files());
    for (name, bytes) in files().into_iter().filter(|(n, _)| !n.contains("..")) {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::write(root.join("openbot-transfer.json"), manifest().to_string()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc", root.join("shared/etc")).unwrap();
    let read = |p: &Path| server::transfer::preview(p, "p").unwrap().report.lines(Locale::En);
    assert_eq!(read(&root), read(&zipped));
}

#[tokio::test]
async fn a_file_that_is_no_export_or_a_newer_one_is_refused_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(&dir.path().join("data")).await;
    let bots = count(&s, "bots").await;
    let mut newer = manifest();
    newer["version"] = json!(2);
    let mut other = manifest();
    other["format"] = json!("something-else");
    let plain = dir.path().join("plain.zip");
    std::fs::write(&plain, "not an archive").unwrap();
    let newer = archive(dir.path(), "newer.zip", &newer, vec![]);
    for (file, is_newer) in [(newer, true), (archive(dir.path(), "other.zip", &other, vec![]), false), (plain, false)] {
        let e = server::transfer::import(&s.app, &file, true).await.err().unwrap();
        assert_eq!((e.is::<server::transfer::NewerTransfer>(), e.is::<server::transfer::NotATransfer>()), (is_newer, !is_newer), "{e:#}");
    }
    assert_eq!(count(&s, "bots").await, bots);
    s.shutdown().await;
}

async fn call(s: &Server, method: reqwest::Method, path: &str, body: impl Into<reqwest::Body>) -> (u16, String) {
    let res = reqwest::Client::new()
        .request(method, format!("http://{}{path}", s.addr))
        .bearer_auth(KEY)
        .header("Accept-Language", "tr")
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.text().await.unwrap())
}

#[tokio::test]
async fn an_app_sees_what_a_file_would_bring_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::read(archive(dir.path(), "a.zip", &manifest(), files())).unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let uploads = || std::fs::read_dir(&data).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("upload")).count();
    let bots = count(&s, "bots").await;

    let (status, body) = call(&s, reqwest::Method::PUT, "/api/import/transfer/file", "not an archive").await;
    assert_eq!((status, uploads()), (400, 0), "{body}");

    let (status, body) = call(&s, reqwest::Method::PUT, "/api/import/transfer/file", file).await;
    assert_eq!(status, 200, "{body}");
    let preview: TransferPreview = serde_json::from_str(&body).unwrap();
    assert_eq!((preview.files, preview.lines[1].as_str()), (2, "Botlar: Yazar, Yerel"));
    assert_eq!((count(&s, "bots").await, uploads()), (bots, 1), "a preview writes nothing");

    let start = json!({ "upload": preview.upload, "files": false }).to_string();
    assert_eq!(call(&s, reqwest::Method::POST, "/api/import/transfer", start.clone()).await.0, 202);
    let shown = loop {
        let (_, body) = call(&s, reqwest::Method::GET, "/api/import/transfer", "").await;
        let shown: protocol::LeafbotImport = serde_json::from_str(&body).unwrap();
        if shown.state != LeafbotImportState::Running {
            break shown;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!((shown.state, shown.error), (LeafbotImportState::Done, None));
    assert!(shown.lines[0].starts_with("2 bot, 2 not, 1 beceri, 2 rutin"), "{:?}", shown.lines);
    assert_eq!((count(&s, "bots").await, uploads()), (bots + 2, 0));
    let bot = bot_named(&s, "Yazar").await;
    assert!(!data.join("workspaces").join(&bot.id).join("taslak").exists(), "the folders come only when asked for");
    let (_, other) = call(&s, reqwest::Method::GET, "/api/import/leafbot", "").await;
    assert!(other.contains("idle"), "the other importer's card does not show this one's report: {other}");
    assert_eq!(call(&s, reqwest::Method::POST, "/api/import/transfer", start).await.0, 404, "a file is imported once");
    s.shutdown().await;
}

#[tokio::test]
async fn a_connection_with_its_whole_address_is_made_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut given = manifest();
    let server = |name: &str, url: &str, headers: Value| json!({ "name": name, "transport": "http", "enabled": true, "url": url, "headers": headers });
    given["settings"]["mcpServers"] = json!([
        server("Araç", "http://127.0.0.1:9/mcp", json!([])),
        server("Anahtarlı", "http://127.0.0.1:9/key", json!([{ "key": "Authorization", "value": "" }])),
    ]);
    let file = archive(dir.path(), "a.zip", &given, files());
    let s = Server::start(&dir.path().join("data")).await;
    let first = server::transfer::import(&s.app, &file, false).await.unwrap();
    let names: Vec<(String, String)> = sqlx::query_as("SELECT name, url FROM connections").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(names, [("Araç".to_owned(), "http://127.0.0.1:9/mcp".to_owned())], "{:?}", first.lines(Locale::En));
    assert_eq!(first.counts.connections, 1);
    assert!(first.lines(Locale::En).iter().any(|l| l.starts_with("Connection “Anahtarlı” (127.0.0.1) needs")));
    let second = server::transfer::import(&s.app, &file, false).await.unwrap();
    assert_eq!((second.counts.connections, count(&s, "connections").await), (0, 1));
    s.shutdown().await;
}
