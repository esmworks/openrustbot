//! Import from a Leaf Bot backup. No real backup is opened here: the test writes one in Leaf Bot's format (as its
//! `services/backup.ts` writes it), with text sealed at rest the way its `db/sealed.ts` seals it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use base64::Engine;
use common::*;
use protocol::{MessageStatus, Part, ServerMsg};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;

const PASSWORD: &str = "eski bot yedeğim 2026";
const VAULT: [u8; 32] = [7u8; 32];
const OWNER: &str = "u-owner";
const MEMBER: &str = "u-member";

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Text sealed at rest: `yb1:iv:tag:data`, AES-256-GCM with HKDF-SHA256(vault key, no salt, "leafbot content at rest").
fn sealed(text: &str) -> String {
    let mut key = [0u8; 32];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(&[]), &VAULT).expand(b"leafbot content at rest", &mut key).unwrap();
    let iv = [3u8; 12];
    let out = aes_gcm::Aes256Gcm::new(&key.into()).encrypt(&iv.into(), text.as_bytes()).unwrap();
    let (data, tag) = out.split_at(out.len() - 16);
    format!("yb1:{}:{}:{}", b64(&iv), b64(tag), b64(data))
}

fn record(out: &mut Vec<u8>, header: Value, body: &[u8]) {
    let h = serde_json::to_vec(&header).unwrap();
    out.extend_from_slice(&(h.len() as u32).to_be_bytes());
    out.extend_from_slice(&h);
    out.extend_from_slice(body);
}

fn tables() -> Vec<(&'static str, Value)> {
    let t = |at: &str| format!("2026-11-0{at}T10:00:00.000Z");
    vec![
        ("users", json!([
            { "id": OWNER, "username": "erhan", "displayName": "Erhan", "role": "owner", "createdAt": t("1"),
              "profile": { "addressAs": "Erhan Bey", "occupation": "mühendis", "focus": "work", "helpWith": ["code"], "aboutMe": "Sabah 8'de başlarım.", "onboarded": true },
              "avatar": "data:image/png;base64,iVBORw0KGgo=" },
            { "id": MEMBER, "username": "ada", "displayName": "Ada", "role": "member", "createdAt": t("1") }
        ])),
        ("groups", json!([
            { "id": "g-own", "name": "İş", "position": 2, "ownerUserId": OWNER, "kind": "secret" },
            { "id": "g-team", "name": "Ekip", "position": 0, "ownerUserId": null, "kind": "open" },
            { "id": "g-other", "name": "Ada'nın", "position": 1, "ownerUserId": MEMBER, "kind": "secret" }
        ])),
        ("bots", json!([
            { "id": "b-claude", "name": "Yazar", "instructions": "Kısa yaz.", "engine": "claude", "model": "haiku",
              "groupId": "g-own", "avatar": "object:circle", "color": "#e91e7a", "description": "Yazı işleri",
              "ownerUserId": OWNER, "archivedAt": null, "createdAt": t("1") },
            { "id": "b-pi", "name": "Hesap", "instructions": "", "engine": "pi", "model": "", "groupId": "g-team",
              "avatar": "🧮", "color": "blue", "description": "  ", "ownerUserId": OWNER, "archivedAt": t("5"), "createdAt": t("2") },
            { "id": "b-ada", "name": "Ada'nın botu", "engine": "claude", "groupId": "g-other", "ownerUserId": MEMBER, "createdAt": t("2") }
        ])),
        ("threads", json!([
            { "id": "t-main", "botId": "b-claude", "title": sealed("Plan ışığı"), "kind": "user", "userId": OWNER, "createdAt": t("3") },
            { "id": "t-room", "botId": "b-pi", "title": "", "kind": "room", "userId": OWNER, "createdAt": t("3") },
            { "id": "t-routine", "botId": "b-claude", "title": "Sabah", "kind": "routine", "userId": null, "createdAt": t("3") },
            { "id": "t-ada", "botId": "b-ada", "title": "Ada", "kind": "user", "userId": MEMBER, "createdAt": t("3") },
            { "id": "t-ada-yazar", "botId": "b-claude", "title": "Ada ve Yazar", "kind": "user", "userId": MEMBER, "createdAt": t("3") }
        ])),
        ("messages", json!([
            { "id": "m1", "threadId": "t-main", "role": "user", "author": "user", "userId": OWNER, "text": sealed("Merhaba İzmir"), "clientId": "c1", "createdAt": "2026-11-04T10:00:00.000Z" },
            { "id": "m2", "threadId": "t-main", "role": "assistant", "author": "bot:b-claude", "text": "Selam!", "createdAt": "2026-11-04T10:00:05.500Z" },
            { "id": "m3", "threadId": "t-main", "role": "marker", "author": "system", "text": "compacted", "createdAt": "2026-11-04T10:01:00.000Z" },
            { "id": "m4", "threadId": "t-main", "role": "error", "author": "bot:b-claude", "text": "Model overloaded", "createdAt": "2026-11-04T10:02:00.000Z" },
            { "id": "m5", "threadId": "t-room", "role": "assistant", "author": "bot:b-ada", "text": "Odadan selam", "createdAt": "2026-11-04T10:03:00.000Z" },
            { "id": "m6", "threadId": "t-routine", "role": "assistant", "author": "bot:b-claude", "text": "Rapor", "createdAt": "2026-11-04T10:04:00.000Z" },
            { "id": "m7", "threadId": "t-ada", "role": "user", "author": "user", "userId": MEMBER, "text": "Ada'nın sırrı", "createdAt": "2026-11-04T10:05:00.000Z" }
        ])),
        ("memories", json!([
            { "id": "n-bot", "scope": "bot", "botId": "b-claude", "content": sealed("Erhan kısa cevap sever"), "pinned": true, "unverified": false, "source": "user", "createdAt": t("4"), "updatedAt": t("5") },
            { "id": "n-me", "scope": "user", "userId": OWNER, "content": "Doğum günü 3 Mart", "pinned": false, "unverified": false, "source": "bot", "createdAt": t("4") },
            { "id": "n-old", "scope": "user", "userId": null, "content": "Kahveyi sade içer", "pinned": false, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-common", "scope": "common", "content": "Şirketin adı Örnek", "pinned": false, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-site", "scope": "bot", "botId": "b-claude", "site": "example.com", "content": "Giriş sağ üstte", "pinned": false, "unverified": false, "source": "bot", "createdAt": t("4") },
            { "id": "n-p1", "scope": "user", "userId": OWNER, "content": "a".repeat(1500), "pinned": true, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-p2", "scope": "user", "userId": OWNER, "content": "b".repeat(1500), "pinned": true, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-p3", "scope": "user", "userId": OWNER, "content": "c".repeat(1500), "pinned": true, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-room", "scope": "room", "place": "room:x", "content": "Odada", "pinned": false, "unverified": false, "source": "bot", "createdAt": t("4") },
            { "id": "n-unverified", "scope": "bot", "botId": "b-claude", "content": "Sayfa öyle dedi", "pinned": false, "unverified": true, "source": "bot", "createdAt": t("4") },
            { "id": "n-expired", "scope": "user", "userId": OWNER, "content": "Bu hafta izinli", "validUntil": "2020-01-01T00:00:00.000Z", "pinned": false, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-long", "scope": "user", "userId": OWNER, "content": "d".repeat(2001), "pinned": false, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-ada", "scope": "user", "userId": MEMBER, "content": "Ada'nın notu", "pinned": false, "unverified": false, "source": "user", "createdAt": t("4") },
            { "id": "n-ada-bot", "scope": "bot", "botId": "b-ada", "content": "Ada'nın botunun notu", "pinned": false, "unverified": false, "source": "user", "createdAt": t("4") }
        ])),
        ("skills", json!([
            { "id": "s-team", "name": "Haftalık Rapor yaz!", "description": "Her cuma\nrapor: \"kısa\"", "body": "1. Topla\n2. Yaz\n", "scope": "team", "userId": null, "builtIn": null },
            { "id": "s-built", "name": "server-setup", "description": "Ships with Leaf Bot", "body": "x", "scope": "team", "userId": null, "builtIn": "server-setup" },
            { "id": "s-ada", "name": "Ada'nın yolu", "description": "Onun", "body": "y", "scope": "personal", "userId": MEMBER, "builtIn": null },
            { "id": "s-unused", "name": "Kullanılmayan", "description": "Hiçbir botta", "body": "z", "scope": "team", "userId": null, "builtIn": null }
        ])),
        ("bot_skills", json!([
            { "botId": "b-claude", "skillId": "s-team" },
            { "botId": "b-claude", "skillId": "s-built" },
            { "botId": "b-claude", "skillId": "s-ada" },
            { "botId": "b-ada", "skillId": "s-team" }
        ])),
        ("routines", json!([
            { "id": "r-daily", "botId": "b-claude", "name": "Sabah özeti", "prompt": "{{konu}} için özet", "inputs": { "konu": "İzmir" },
              "schedule": { "type": "daily", "time": "09:00" }, "timezone": "Europe/Istanbul", "enabled": true, "steps": [],
              "createdByUserId": OWNER, "reportOnly": false, "model": "", "slackReaction": "", "lastRunAt": t("6"), "createdAt": t("2") },
            { "id": "r-fortnight", "botId": "b-claude", "name": "İki haftada bir", "prompt": "Faturalara bak", "inputs": {},
              "schedule": { "type": "weekly", "days": [5], "time": "10:00", "weeks": 6, "anchor": "2026-11-06" }, "timezone": "Mars/Olympus",
              "enabled": true, "steps": [{ "kind": "notify" }], "createdByUserId": null, "reportOnly": true, "model": "", "createdAt": t("2") },
            { "id": "r-flow", "botId": "b-claude", "name": "Fiyat takibi", "prompt": "{{urun}} fiyatına bak", "inputs": { "urun": "kahve" },
              "schedule": { "type": "daily", "time": "07:00" }, "timezone": "Europe/Istanbul", "createdByUserId": OWNER, "createdAt": t("2"),
              "steps": [
                { "id": "s1", "kind": "agent", "prompt": "Özetle", "model": "", "next": "" },
                { "id": "s2", "kind": "approval", "question": "Göndereyim mi?", "timeoutDays": 2,
                  "when": { "contains": "değişti", "filter": "", "absent": false, "otherwise": "end" } },
                { "id": "s3", "kind": "notify", "text": "Fiyat: {{urun}}", "withBefore": true }
              ],
              "endsOn": "2027-06-30", "missed": "skip", "carryReport": true, "onStartup": true, "model": "claude-sonnet-4-5",
              "watchUrl": "https://example.com/fiyat", "inMain": false, "reportOnly": true, "condition": null,
              "flowLayout": { "s1": { "x": 10, "y": 20 } },
              "flowNotes": [{ "id": "n1", "x": 0, "y": 0, "w": 200, "h": 120, "text": "Sabah bakılır", "color": "blue" }] },
            { "id": "r-new", "botId": "b-claude", "name": "Yeni adımlar", "prompt": "Başla", "schedule": { "type": "daily", "time": "07:30" },
              "timezone": "UTC", "createdByUserId": OWNER, "createdAt": t("2"),
              "steps": [
                { "id": "a", "kind": "agent", "prompt": "Yaz", "model": "claude-opus-4-1" },
                { "id": "b", "kind": "agent", "prompt": "Özetle", "model": "two words" },
                { "id": "c", "kind": "command", "command": "wc -c", "timeoutSeconds": 30 }
              ],
              "tableTrigger": "tb-pay", "tableFilter": "Durum=todo", "slackTrigger": "C0123456789", "slackFilter": "text~=down",
              "calendarTrigger": { "when": "before", "minutes": 10, "filter": "title~=müşteri" },
              "emailTrigger": "bot@example.com", "webhookToken": "abc", "condition": { "checks": [{ "ask": "Is it?" }] } },
            { "id": "r-ada", "botId": "b-claude", "name": "Ada'nın rutini", "prompt": "x", "schedule": { "type": "daily", "time": "08:00" },
              "timezone": "UTC", "createdByUserId": MEMBER, "createdAt": t("2") },
            { "id": "r-ada-bot", "botId": "b-ada", "name": "Ada'nın botunda", "prompt": "x", "schedule": { "type": "daily", "time": "08:00" },
              "timezone": "UTC", "createdByUserId": MEMBER, "createdAt": t("2") }
        ])),
        ("tickets", json!([
            { "id": "k-1", "number": 1, "createdByUserId": OWNER, "title": sealed("Faturaları kes"), "description": sealed("Kasım ayı"),
              "status": "in_progress", "priority": "high", "assigneeBotId": "b-claude", "createdBy": "user", "threadId": "t-main",
              "position": 1.5, "labels": ["muhasebe"], "createdAt": t("3"), "updatedAt": t("4") },
            { "id": "k-2", "number": 2, "createdByUserId": null, "title": "Stok say", "description": "", "status": "weird",
              "priority": "normal", "assigneeBotId": "b-ada", "createdBy": "bot:b-claude", "threadId": null, "position": 0,
              "labels": [], "createdAt": t("3"), "updatedAt": t("3") },
            { "id": "k-ada", "number": 3, "createdByUserId": MEMBER, "title": "Ada'nın işi", "description": "", "status": "todo",
              "priority": "low", "assigneeBotId": "b-ada", "createdBy": "user", "threadId": null, "position": 0, "labels": [],
              "createdAt": t("3"), "updatedAt": t("3") }
        ])),
        ("ticket_comments", json!([
            { "id": "kc-1", "ticketId": "k-1", "author": "bot:b-claude", "text": sealed("Yarısı bitti"), "createdAt": t("5") },
            { "id": "kc-2", "ticketId": "k-1", "author": "user", "text": "Teşekkürler", "createdAt": t("6") }
        ])),
        ("ticket_files", json!([
            { "id": "kf-1", "ticketId": "k-1", "name": "fatura.pdf", "size": 10, "botId": null, "path": "tickets/k-1/fatura.pdf", "addedBy": "user", "createdAt": t("5") }
        ])),
        ("page_apps", json!([
            { "id": "a-html", "userId": OWNER, "botId": "b-claude", "path": "oyun/index.html", "name": "Kutup Filosu", "icon": null,
              "threadId": "t-main", "file": "apps/u-owner/a-html/index.html", "copySha": "x", "archivedAt": null, "createdAt": t("4") },
            { "id": "a-jsx", "userId": OWNER, "botId": "b-claude", "path": "hesap/index.jsx", "name": "Hesap makinesi", "icon": null,
              "threadId": null, "file": "apps/u-owner/a-jsx/index.jsx", "copySha": "y", "archivedAt": null, "createdAt": t("4") },
            { "id": "a-old", "userId": OWNER, "botId": "b-claude", "path": "eski.html", "name": "Eski", "icon": null,
              "threadId": null, "file": null, "copySha": null, "archivedAt": t("5"), "createdAt": t("4") }
        ])),
        ("bot_tables", json!([
            { "id": "tb-pay", "botId": "b-claude", "name": "Tahsilatlar", "view": { "kind": "grid", "group": null }, "createdAt": t("2"), "updatedAt": t("5"),
              "columns": [{ "name": "Tarih", "type": "date" }, { "name": "Müşteri", "type": "text" }, { "name": "Tutar", "type": "number" },
                          { "name": "Durum", "type": "text" }, { "name": "Onay", "type": "bool" }] },
            { "id": "tb-sales", "botId": "b-pi", "name": "Ciro", "view": null, "createdAt": t("2"), "updatedAt": t("5"),
              "columns": [{ "name": "Tarih", "type": "date" }, { "name": "Ciro", "type": "number" }] }
        ])),
        ("bot_table_rows", json!([
            { "id": "row-1", "tableId": "tb-pay", "values": { "Tarih": "2026-11-02", "Müşteri": "Ada", "Tutar": 100, "Durum": "Bekliyor", "Onay": true },
              "writtenBy": null, "createdAt": t("2"), "updatedAt": t("2") },
            { "id": "row-2", "tableId": "tb-pay", "values": sealed(r#"{"Tarih":"2026-11-03T08:00:00.000Z","Müşteri":"Can","Tutar":"250","Durum":"Düşmedi"}"#),
              "writtenBy": null, "createdAt": t("3"), "updatedAt": t("3") },
            { "id": "row-3", "tableId": "tb-pay", "values": { "Tarih": "dün", "Müşteri": "Ada", "Tutar": 50, "Durum": "Düşmedi" },
              "writtenBy": null, "createdAt": t("4"), "updatedAt": t("4") },
            { "id": "row-4", "tableId": "tb-sales", "values": { "Tarih": "2026-11-04", "Ciro": 1000 }, "writtenBy": null, "createdAt": t("4"), "updatedAt": t("4") }
        ])),
        ("dashboards", json!([
            { "id": "d-main", "name": "3E Soğutma", "nameKey": "3e soğutma", "createdByBotId": "b-claude", "createdAt": t("3"), "updatedAt": t("5") }
        ])),
        ("dashboard_tiles", json!([
            { "id": "dt-1", "dashboardId": "d-main", "botId": "b-claude", "title": "Toplam", "titleKey": "toplam", "position": 0, "card": null,
              "spec": { "title": "Toplam", "show": "number", "table": "Tahsilatlar", "measure": "sum", "column": "Tutar", "period": "all" } },
            { "id": "dt-2", "dashboardId": "d-main", "botId": "b-claude", "title": "Düşmeyen", "titleKey": "düşmeyen", "position": 1, "card": null,
              "spec": { "title": "Düşmeyen", "show": "number", "table": "Tahsilatlar", "filter": "Durum=Düşmedi", "period": "all" } },
            { "id": "dt-3", "dashboardId": "d-main", "botId": "b-claude", "title": "Müşteriye göre", "titleKey": "x3", "position": 2, "card": null,
              "spec": { "title": "Müşteriye göre", "show": "bar", "wide": true, "table": "Tahsilatlar", "groupBy": "Müşteri", "measure": "sum",
                        "column": "Tutar", "period": "30d", "dateColumn": "Tarih" } },
            { "id": "dt-4", "dashboardId": "d-main", "botId": "b-claude", "title": "Günlük", "titleKey": "x4", "position": 3, "card": null,
              "spec": { "title": "Günlük", "show": "bar", "table": "Tahsilatlar", "bucket": "day", "groupBy": "Durum", "dateColumn": "Tarih", "period": "all" } },
            { "id": "dt-5", "dashboardId": "d-main", "botId": "b-claude", "title": "Hedef", "titleKey": "x5", "position": 4, "card": null,
              "spec": { "title": "Hedef", "show": "progress", "ring": true, "goal": 15, "table": "Tahsilatlar", "period": "7d", "dateColumn": "Tarih" } },
            { "id": "dt-6", "dashboardId": "d-main", "botId": "b-claude", "title": "Kasa", "titleKey": "x6", "position": 5, "card": sealed(r#"{"v":1}"#),
              "spec": { "title": "Kasa", "show": "card" } },
            { "id": "dt-7", "dashboardId": "d-main", "botId": "b-claude", "title": "En büyük", "titleKey": "x7", "position": 6, "card": null,
              "spec": { "title": "En büyük", "show": "number", "table": "Tahsilatlar", "measure": "max", "column": "Tutar" } },
            { "id": "dt-8", "dashboardId": "d-main", "botId": "b-pi", "title": "Ciro", "titleKey": "ciro", "position": 7, "card": null,
              "spec": { "title": "Ciro", "show": "number", "table": "Ciro", "measure": "sum", "column": "Ciro" } },
            { "id": "dt-9", "dashboardId": "d-main", "botId": "b-claude", "title": "Son ödemeler", "titleKey": "x9", "position": 8, "card": null,
              "spec": { "title": "Son ödemeler", "show": "rows", "table": "Tahsilatlar", "columns": ["Tarih", "Müşteri", "Tutar"], "limit": 2 } }
        ])),
        ("page_app_state", json!([
            { "appId": "a-html", "key": "skor", "value": 42, "size": 2, "updatedAt": t("5") },
            { "appId": "a-html", "key": "ad", "value": "Erhan", "size": 7, "updatedAt": t("5") }
        ])),
    ]
}

/// A `LEAFBK2` file as Leaf Bot writes it (with a low scrypt cost, so the test is quick).
fn write_backup(path: &Path, schema: u64, password: &str) {
    write_backup_with(path, schema, password, vec![]);
}

/// The same backup with `extra` tables, each taking the place of the one of its name.
fn write_backup_with(path: &Path, schema: u64, password: &str, extra: Vec<(&'static str, Value)>) {
    let mut all = tables();
    all.retain(|(name, _)| !extra.iter().any(|(e, _)| e == name));
    all.extend(extra);
    let mut plain = vec![];
    record(&mut plain, json!({ "type": "manifest", "format": "leafbot-backup", "version": 1, "schema": schema, "createdAt": "2026-12-01T00:00:00.000Z", "size": 0 }), &[]);
    for (name, rows) in all {
        let data = serde_json::to_vec(&rows).unwrap();
        record(&mut plain, json!({ "type": "table", "name": name, "size": data.len() }), &data);
    }
    let vault = b64(&VAULT);
    for (file, body) in [
        ("vault.key", vault.as_bytes()),
        // Leaf Bot's own layout, and the older one with the folder straight under `workspaces/`.
        ("workspaces/bots/b-claude/notes/plan.md", b"# Plan\n".as_slice()),
        ("workspaces/b-ada/secret.txt", b"not mine".as_slice()),
        ("workspaces/apps/u-owner/a-html/index.html", b"<html><body>Kutup</body></html>".as_slice()),
        ("workspaces/apps/u-owner/a-jsx/index.jsx", b"export default () => null".as_slice()),
        ("workspaces/bots/b-claude/eski.html", b"<p>eski</p>".as_slice()),
        // Installed packages and caches are rebuilt on use, so they are left behind; a file only named like one comes.
        ("workspaces/bots/b-claude/threads/t1/app/node_modules/left/index.js", b"x".as_slice()),
        ("workspaces/bots/b-claude/threads/t1/.cache/pnpm/store.bin", b"x".as_slice()),
        ("workspaces/bots/b-claude/threads/t1/app/.next/build.js", b"x".as_slice()),
        ("workspaces/bots/b-claude/threads/t1/app/node_modules.md", b"kept".as_slice()),
        ("workspaces/bots/b-claude/threads/t1/.pstore/v11/files/00/abc", b"x".as_slice()),
        ("workspaces/bots/b-claude/home/.npm/_cacache/index", b"x".as_slice()),
        ("workspaces/bots/b-claude/home/.local/share/pnpm/store/v10/files/00/abc", b"x".as_slice()),
        ("workspaces/bots/b-claude/home/.gitconfig", b"kept".as_slice()),
        ("workspaces/bots/b-claude/threads/t1/rapor/v2/files/teklif.pdf", b"kept".as_slice()),
    ] {
        record(&mut plain, json!({ "type": "file", "path": file, "size": body.len(), "mode": 0o600 }), body);
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&plain).unwrap();
    let packed = gz.finish().unwrap();

    let (log_n, r, p) = (10u8, 8u8, 1u8);
    let salt = [5u8; 16];
    let iv = [9u8; 12];
    let mut head = b"LEAFBK2".to_vec();
    head.extend_from_slice(&[log_n, r, p]);
    head.extend_from_slice(&salt);
    head.extend_from_slice(&iv);
    let params = scrypt::Params::new(log_n, r.into(), p.into(), 32).unwrap();
    let mut key = [0u8; 32];
    scrypt::scrypt(password.as_bytes(), &salt, &params, &mut key).unwrap();
    let sealed = aes_gcm::Aes256Gcm::new(&key.into()).encrypt(&iv.into(), Payload { msg: &packed, aad: &head }).unwrap();
    let mut out = head;
    out.extend_from_slice(&sealed);
    std::fs::write(path, out).unwrap();
}

fn text(parts: &[Part]) -> String {
    parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect()
}

#[tokio::test]
async fn each_persons_bots_groups_chats_and_messages_come_over_once() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let mut feed = s.connect(None).await;
    // A name given before the import leaves the profile empty, so the import still fills it.
    let named = serde_json::json!({ "name": "Erhan", "profile": {} }).to_string();
    assert_eq!(s.http("PUT", "/api/profile", Some(&named), &[]).await.0, 200);

    let report = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((report.groups, report.bots, report.chats, report.messages, report.files), (3, 3, 3, 5, 6), "{report:?}");
    let skipped: Vec<(&str, usize)> = report.skipped_chats.iter().map(|(k, n)| (k.as_str(), *n)).collect();
    assert_eq!(skipped, [("routine", 1), ("with another person's bot", 1)], "she could not use the owner's bot here");
    assert_eq!((report.people, report.ids.clone()), (1, vec![("Ada".to_string(), MEMBER.to_string(), false)]));

    let (status, body) = s.http("GET", "/api/state", None, &[]).await;
    assert_eq!(status, 200);
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.me.name, "Erhan");
    let groups = state.groups;
    assert_eq!(groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Ekip", "İş"]);
    let writer = state.bots.iter().find(|b| b.id == "b-claude").unwrap();
    assert_eq!(writer.group.as_deref(), Some("g-own"));
    assert_eq!(writer.instructions.as_deref(), Some("Kısa yaz."));
    assert_eq!(writer.model.as_deref(), Some("haiku"));
    assert_eq!(writer.avatar.as_deref(), Some("object:circle"));
    assert_eq!((writer.color.as_deref(), writer.description.as_deref()), (Some("#e91e7a"), Some("Yazı işleri")));
    let counter = state.bots.iter().find(|b| b.id == "b-pi").unwrap();
    assert_eq!(counter.engine.as_deref(), Some("codezal"), "a pi bot comes in on codezal");
    assert_eq!(counter.archived, Some(true));
    assert_eq!(counter.avatar.as_deref(), Some("🧮"));
    // A colour Leaf Bot would not have kept, and a blank description, come in as none.
    assert_eq!((counter.color.as_deref(), counter.description.as_deref()), (None, None));
    assert!(!state.bots.iter().any(|b| b.id == "b-ada"), "another person's bot is theirs");
    assert!(!state.chats.iter().any(|c| c.id == "t-ada"));
    let main = state.chats.iter().find(|c| c.id == "t-main").unwrap();
    assert_eq!(main.title, "Plan ışığı", "the sealed title was opened");
    assert_eq!(state.chats.iter().find(|c| c.id == "t-room").unwrap().title, "Hesap");

    let rows: Vec<(String, String, String, Option<String>)> =
        sqlx::query_as("SELECT id, text, status, error FROM messages WHERE chat IN ('t-main', 't-room') ORDER BY created_at")
            .fetch_all(&s.app.hub.read)
            .await
            .unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(ids, ["m1", "m2", "m4", "m5"]);
    assert_eq!(rows[0].1, "Merhaba İzmir");
    assert_eq!(rows[2].2, "failed");
    assert_eq!(rows[2].3.as_deref(), Some("Model overloaded"));
    let found = server::search::messages(&s.app.hub.read, "izmir", 5).await.unwrap();
    assert_eq!(found, ["m1"], "imported text is searchable");
    assert_eq!(std::fs::read_to_string(data.join("workspaces/b-claude/notes/plan.md")).unwrap(), "# Plan\n");
    assert_eq!(std::fs::read_to_string(data.join("workspaces/b-ada/secret.txt")).unwrap(), "not mine");
    let home = data.join("workspaces/b-claude/home");
    assert_eq!(std::fs::read_to_string(home.join(".gitconfig")).unwrap(), "kept");
    assert!(!home.join(".npm").exists() && !home.join(".local").exists(), "the home's caches stay behind");
    let thread = data.join("workspaces/b-claude/threads/t1");
    assert_eq!(std::fs::read_to_string(thread.join("app/node_modules.md")).unwrap(), "kept");
    assert_eq!(std::fs::read_to_string(thread.join("rapor/v2/files/teklif.pdf")).unwrap(), "kept");
    for gone in ["app/node_modules", ".cache", "app/.next", ".pstore"] {
        assert!(!thread.join(gone).exists(), "{gone} is left behind");
    }

    // Connected clients see the import as events.
    let mut saw_message = false;
    for _ in 0..40 {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && message.id == "m2"
        {
            assert_eq!(text(&message.parts), "Selam!");
            assert!(matches!(&message.author, protocol::Author::Bot { name, .. } if name == "Yazar"));
            saw_message = true;
            break;
        }
    }
    assert!(saw_message);

    // Someone brought from the backup has no account until they accept an invite made for them.
    let (_, body) = s.http("GET", "/api/people", None, &[]).await;
    let people: Vec<protocol::PersonInfo> = serde_json::from_str(&body).unwrap();
    assert_eq!(people.iter().find(|x| x.name == "Ada").map(|x| x.linked), Some(Some(false)), "{body}");

    // What the owner told the earlier app about themselves, and their picture.
    let (status, body) = s.http("GET", "/api/profile", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let mine: protocol::MyProfile = serde_json::from_str(&body).unwrap();
    assert_eq!((mine.profile.address_as.as_str(), mine.profile.occupation.as_str()), ("Erhan Bey", "mühendis"));
    assert_eq!((mine.profile.focus, mine.profile.help_with.clone(), mine.has_photo), (Some(protocol::ProfileFocus::Work), vec!["code".to_owned()], true));
    // An edit made here stays through a second import.
    let edit = serde_json::json!({ "name": "Erhan E", "profile": { "addressAs": "Erhan" } }).to_string();
    let (status, body) = s.http("PUT", "/api/profile", Some(&edit), &[]).await;
    assert_eq!(status, 200, "{body}");

    let again = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((again.groups, again.bots, again.chats, again.messages), (0, 0, 0, 0), "a second import adds nothing");
    let (_, body) = s.http("GET", "/api/profile", None, &[]).await;
    let mine: protocol::MyProfile = serde_json::from_str(&body).unwrap();
    assert_eq!((mine.name.as_str(), mine.profile.address_as.as_str(), mine.profile.occupation.as_str()), ("Erhan E", "Erhan", ""));

    // A chat goes on with a new session; a bot on an engine this server does not run says so.
    // Imported messages carry no turn; the answers below do.
    async fn next_answer(feed: &mut Feed) -> protocol::ChatMessage {
        loop {
            let (_, m) = feed.until_bot_message().await;
            if m.turn.is_some() {
                return m;
            }
        }
    }
    s.send("t-main", "n-after", "devam").await;
    let answer = next_answer(&mut feed).await;
    assert_eq!(answer.chat, "t-main");
    s.app.hub.update_bot("b-pi", &protocol::UpdateBot { archived: Some(false), ..Default::default() }).await.unwrap();
    s.send("t-room", "n-pi", "hesapla").await;
    let answer = next_answer(&mut feed).await;
    assert_eq!(answer.status, MessageStatus::Failed);
    // An imported Pi bot with no model says what it needs instead of failing obscurely.
    let why = answer.error.unwrap();
    assert!(why.contains("provider/model"), "{why}");

    // Someone with no account is only on this server: taking them off needs no account to be linked.
    let ada = people.iter().find(|x| x.name == "Ada").map(|x| x.id.clone()).unwrap();
    let (status, body) = s.http("DELETE", &format!("/api/account/members/{ada}"), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    let (_, body) = s.http("GET", "/api/people", None, &[]).await;
    assert!(!body.contains("\"Ada\""), "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_owners_notes_skills_and_routines_come_over_and_routines_wait() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let owner = s.app.owner.id.clone();

    let report = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((report.notes, report.notes_unpinned, report.skills, report.routines), (10, 1, 2, 5), "{report:?}");
    let skipped: Vec<(&str, usize)> = report.skipped_notes.iter().map(|(w, n)| (w.as_str(), *n)).collect();
    assert_eq!(skipped, [("expired", 1), ("room", 1), ("too long", 1), ("unverified", 1)]);

    let notes: Vec<(String, String, Option<String>, String, bool, String)> =
        sqlx::query_as("SELECT id, owner, bot, text, essential, origin FROM notes WHERE owner = ? ORDER BY id").bind(&owner).fetch_all(&s.app.hub.read).await.unwrap();
    let ids: Vec<&str> = notes.iter().map(|n| n.0.as_str()).collect();
    assert_eq!(ids, ["n-bot", "n-common", "n-me", "n-old", "n-p1", "n-p2", "n-p3", "n-site"], "another person's notes are theirs");
    let note = |id: &str| notes.iter().find(|n| n.0 == id).unwrap();
    assert_eq!((note("n-bot").2.as_deref(), note("n-bot").3.as_str(), note("n-bot").4), (Some("b-claude"), "Erhan kısa cevap sever", true));
    assert_eq!((note("n-me").2.as_deref(), note("n-me").5.as_str()), (None, "bot"));
    assert_eq!(note("n-site").3, "example.com: Giriş sağ üstte");
    let pinned: Vec<bool> = ["n-p1", "n-p2", "n-p3"].iter().map(|id| note(id).4).collect();
    assert_eq!(pinned, [true, true, false], "always-given notes keep within the person's budget");
    let found: Vec<String> = sqlx::query_scalar("SELECT note FROM notes_fts WHERE notes_fts MATCH 'kahveyi'").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(found, ["n-old"], "imported notes are searchable");

    for place in [".claude", ".agents"] {
        let skill = std::fs::read_to_string(data.join(format!("workspaces/b-claude/{place}/skills/haftalik-rapor-yaz/SKILL.md"))).unwrap();
        assert_eq!(skill, "---\nname: \"haftalik-rapor-yaz\"\ndescription: \"Her cuma rapor: \\\"kısa\\\"\"\n---\n\n1. Topla\n2. Yaz\n");
    }
    let skills = std::fs::read_dir(data.join("workspaces/b-claude/.claude/skills")).unwrap().count();
    assert_eq!(skills, 1, "skills Leaf Bot shipped and another person's own stay out");
    assert!(data.join("workspaces/b-ada/.claude/skills/haftalik-rapor-yaz/SKILL.md").exists(), "a shared skill comes with each bot that had it");

    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    let routines = state.routines;
    let mut names: Vec<&str> = routines.iter().map(|r| r.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Fiyat takibi", "Sabah özeti", "Yeni adımlar", "İki haftada bir"]);
    let daily = routines.iter().find(|r| r.id == "r-daily").unwrap();
    // Its inputs come with it, so a run started by hand may give another value.
    assert_eq!(daily.prompt, "{{konu}} için özet");
    assert_eq!(daily.settings.inputs, [protocol::RoutineInput { name: "konu".into(), value: "İzmir".into() }]);
    assert_eq!((daily.settings.missed, daily.settings.run_in), (protocol::Missed::Run, protocol::RunPlace::Chat), "as Leaf Bot ran it by default");
    assert_eq!(daily.schedule, protocol::Schedule::Daily { time: "09:00".into() });
    assert_eq!((daily.enabled, daily.next_run_at, daily.timezone.as_str()), (false, None, "Europe/Istanbul"));
    assert!(daily.last_run_at.is_some());
    let chat = state.chats.iter().find(|c| c.id == daily.chat).unwrap();
    assert_eq!(chat.routine.as_deref(), Some("r-daily"));
    let fortnight = routines.iter().find(|r| r.id == "r-fortnight").unwrap();
    // Every six weeks is further apart than a schedule here runs.
    assert_eq!((&fortnight.schedule, fortnight.timezone.as_str()), (&protocol::Schedule::Unknown, "UTC"));
    let lost = &report.routines_changed.iter().find(|(n, _)| n == "İki haftada bir").unwrap().1;
    assert_eq!(lost, &[i18n::Key::ImportLostSchedule, i18n::Key::ImportLostTimeZone, i18n::Key::ImportLostStepsOther]);
    assert!(fortnight.steps.is_empty());

    // A command step, a step's model, and the table, Slack and calendar starts come over; mail, and a check before running that cannot be made here, do not.
    let new = routines.iter().find(|r| r.id == "r-new").unwrap();
    assert_eq!(new.steps.iter().map(|s| (s.kind, s.model.as_deref())).collect::<Vec<_>>(), [
        (protocol::StepKind::Agent, Some("claude-opus-4-1")),
        (protocol::StepKind::Agent, None),
        (protocol::StepKind::Command, None)
    ]);
    assert_eq!((new.steps[2].command.as_str(), new.steps[2].timeout_seconds), ("wc -c", Some(30)));
    assert_eq!(new.settings.table, Some(protocol::TableTrigger { table: "tb-pay".into(), filter: "Durum=todo".into() }));
    assert_eq!(new.settings.slack, Some(protocol::SlackTrigger { channel: "C0123456789".into(), filter: "text~=down".into(), reactions: false }));
    assert_eq!(new.settings.calendar, Some(protocol::CalendarTrigger { when: protocol::CalendarWhen::Before, minutes: 10, filter: "title~=müşteri".into() }));
    assert_eq!(new.settings.email, None);
    let lost = &report.routines_changed.iter().find(|(n, _)| n == "Yeni adımlar").unwrap().1;
    assert_eq!(lost, &[i18n::Key::ImportLostStepModel, i18n::Key::ImportLostCheck, i18n::Key::ImportLostEmailTrigger, i18n::Key::ImportLostTriggers]);

    // Steps, how it ran and its flow view come over as they were.
    let flow = routines.iter().find(|r| r.id == "r-flow").unwrap();
    assert!(!report.routines_changed.iter().any(|(n, _)| n == "Fiyat takibi"), "{:?}", report.routines_changed);
    assert_eq!(flow.steps.iter().map(|s| (s.id.as_str(), s.kind)).collect::<Vec<_>>(), [
        ("s1", protocol::StepKind::Agent),
        ("s2", protocol::StepKind::Approval),
        ("s3", protocol::StepKind::Notify)
    ]);
    assert_eq!(flow.steps[1].days, Some(2));
    assert_eq!(flow.steps[1].when.as_ref().map(|w| (w.contains.as_str(), w.otherwise)), Some(("değişti", protocol::Otherwise::End)));
    assert_eq!(flow.settings, protocol::RoutineSettings {
        ends_on: Some("2027-06-30".into()),
        inputs: vec![protocol::RoutineInput { name: "urun".into(), value: "kahve".into() }],
        missed: protocol::Missed::Skip,
        carry_report: true,
        on_startup: true,
        model: Some("claude-sonnet-4-5".into()),
        watch_url: Some("https://example.com/fiyat".into()),
        report_only: true,
        ..Default::default()
    });
    assert_eq!(flow.layout.get("s1").map(|p| (p.x, p.y)), Some((10, 20)));
    assert_eq!(flow.notes.iter().map(|n| (n.text.as_str(), n.color)).collect::<Vec<_>>(), [("Sabah bakılır", protocol::NoteColor::Blue)]);
    let versions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_versions WHERE routine = 'r-flow'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(versions, 1, "what it does on arrival is kept as its first version");

    // A routine runs only once the person turns it on, and one with a schedule this server cannot run stays off.
    let (status, body) = s.http("PATCH", "/api/routines/r-fortnight", Some(r#"{"enabled":true}"#), &[]).await;
    assert!((400..500).contains(&status), "{status} {body}");
    let (status, body) = s.http("PATCH", "/api/routines/r-daily", Some(r#"{"enabled":true}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let on: protocol::Routine = serde_json::from_str(&body).unwrap();
    assert!(on.enabled && on.next_run_at.is_some());

    let again = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((again.notes, again.skills, again.routines, again.routines_filled, again.routines_kept), (0, 0, 0, 0, 5), "a second import adds nothing");

    // A routine an import before steps came over brought bare gets them, unless the person changed it since.
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", data.join("openrustbot.sqlite").display())).await.unwrap();
        let bare = r#"UPDATE routines SET prompt = ?, steps = '[]', settings = '{"missed":"skip"}', layout = '{}', notes = '[]' WHERE id = ?"#;
        sqlx::query(bare).bind("kahve fiyatına bak").bind("r-flow").execute(&mut conn).await.unwrap();
        sqlx::query(bare).bind("Kendi talimatım").bind("r-daily").execute(&mut conn).await.unwrap();
    }
    let filled = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((filled.routines, filled.routines_filled, filled.routines_kept), (0, 1, 4), "the daily one was turned on, so it is the person's now");
    let (_, flow) = server::routines::get(&s.app, "r-flow").await.unwrap().unwrap();
    assert_eq!((flow.prompt.as_str(), flow.steps.len(), flow.settings.inputs.len(), flow.notes.len()), ("{{urun}} fiyatına bak", 3, 1, 1));
    assert!(!flow.enabled);
    let (_, daily) = server::routines::get(&s.app, "r-daily").await.unwrap().unwrap();
    assert_eq!(daily.prompt, "Kendi talimatım");
    s.shutdown().await;
}

#[tokio::test]
async fn the_task_board_and_html_apps_come_over_and_react_apps_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let owner = s.app.owner.id.clone();

    let report = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((report.tasks, report.task_comments, report.task_files, report.apps), (3, 2, 1, 2), "{report:?}");
    assert_eq!(report.apps_to_remake, ["Hesap makinesi"]);

    type TaskRow = (String, String, i64, String, String, String, Option<String>, String, Option<String>);
    let tasks: Vec<TaskRow> = sqlx::query_as(
        "SELECT id, owner, number, title, description, status, bot, labels, created_by_bot FROM tasks ORDER BY number",
    )
    .fetch_all(&s.app.hub.read)
    .await
    .unwrap();
    let task = |id: &str| tasks.iter().find(|t| t.0 == id).unwrap();
    let first = task("k-1");
    assert_eq!((first.1.as_str(), first.2, first.3.as_str(), first.4.as_str()), (owner.as_str(), 1, "Faturaları kes", "Kasım ayı"), "sealed text opened");
    assert_eq!((first.5.as_str(), first.6.as_deref(), first.7.as_str()), ("in_progress", Some("b-claude"), r#"["muhasebe"]"#));
    let by_bot = task("k-2");
    assert_eq!(by_bot.1, owner, "a task a bot opened goes to the bot's person");
    assert_eq!((by_bot.5.as_str(), by_bot.6.as_deref(), by_bot.8.as_deref()), ("todo", None, Some("b-claude")), "another person's bot is not given it");
    assert_eq!(task("k-ada").1, MEMBER, "a task is its own person's");
    let comments: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, bot, text FROM task_comments WHERE task = 'k-1' ORDER BY created_at").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(comments, [("kc-1".into(), Some("b-claude".into()), "Yarısı bitti".into()), ("kc-2".into(), None, "Teşekkürler".into())]);

    let apps: Vec<(String, String, String, Option<i64>)> =
        sqlx::query_as("SELECT id, name, page, saved_at FROM apps WHERE owner = ? AND path NOT LIKE '.dashboards/%' ORDER BY id").bind(&owner).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(apps.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["a-html", "a-old"]);
    assert_eq!((apps[0].1.as_str(), apps[0].2.as_str(), apps[0].3.is_some()), ("Kutup Filosu", "<html><body>Kutup</body></html>", true));
    assert_eq!((apps[1].2.as_str(), apps[1].3), ("<p>eski</p>", None), "one without its own copy takes the bot's page; an archived one is not among the apps");
    let kept: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM app_state WHERE app = 'a-html' ORDER BY key").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, [("ad".into(), "Erhan".into()), ("skor".into(), "42".into())]);

    let (status, body) = s.http("GET", "/api/tasks", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("Faturaları kes"), "{body}");

    let again = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((again.tasks, again.task_comments, again.apps), (0, 0, 0), "a second import adds nothing");
    s.shutdown().await;
}

#[tokio::test]
async fn tables_and_dashboards_come_over_as_apps_split_by_bot_with_what_cannot_be_drawn_named() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let owner = s.app.owner.id.clone();

    let report = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((report.tables, report.table_rows, report.table_cells_left_out, report.table_rows_left_out), (2, 4, 1, 0), "{report:?}");
    assert_eq!((report.dashboards, report.tiles), (2, 7), "{report:?}");
    let titles = |notes: &[server::leafbot::panels::TileNote]| notes.iter().map(|n| n.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&report.tiles_left_out), ["Kasa", "En büyük"], "a card and a largest value have nothing to stand for them");
    assert_eq!(titles(&report.tiles_changed), ["Günlük"], "a chart over time loses its split");

    let row: String = sqlx::query_scalar("SELECT data FROM bot_table_rows WHERE id = 'row-2'").fetch_one(&s.app.hub.read).await.unwrap();
    let row: Value = serde_json::from_str(&row).unwrap();
    assert_eq!((row["Tarih"].as_str(), row["Tutar"].as_f64()), (Some("2026-11-03"), Some(250.0)), "sealed values opened and checked: {row}");

    // Each bot's part of the dashboard is an app of that bot's, among the person's apps, with its tiles in the page.
    let apps: Vec<(String, String, String, Option<i64>)> = sqlx::query_as("SELECT bot, name, page, saved_at FROM apps WHERE owner = ? AND path LIKE '.dashboards/%' ORDER BY bot")
        .bind(&owner)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap();
    let tiles_of = |page: &str| -> Vec<Value> {
        let from = page.find(r#"id="tiles">"#).unwrap() + r#"id="tiles">"#.len();
        let to = from + page[from..].find("</script>").unwrap();
        let data: Value = serde_json::from_str(&page[from..to]).unwrap();
        data["tiles"].as_array().unwrap().clone()
    };
    assert_eq!(
        apps.iter().map(|(bot, name, page, saved)| (bot.as_str(), name.as_str(), tiles_of(page).len(), saved.is_some())).collect::<Vec<_>>(),
        [("b-claude", "3E Soğutma", 6, true), ("b-pi", "3E Soğutma", 1, true)]
    );
    let tiles = tiles_of(&apps[0].2);
    let tile = |title: &str| tiles.iter().find(|t| t["title"] == title).unwrap().clone();
    assert_eq!((tile("Toplam")["aggregate"].as_str(), tile("Toplam")["column"].as_str()), (Some("sum"), Some("Tutar")));
    assert_eq!(tile("Düşmeyen")["filter"], json!([{ "column": "Durum", "op": "eq", "value": "Düşmedi" }]), "the filter came over");
    assert_eq!((tile("Hedef")["goal"].as_f64(), tile("Hedef")["period"]["span"].as_str()), (Some(15.0), Some("last7_days")));
    assert_eq!((tile("Günlük")["group_by"].as_str(), tile("Günlük")["bucket"].as_str()), (Some("Tarih"), Some("day")), "a chart over time groups by its day");
    assert_eq!((tile("Son ödemeler")["show"].as_str(), tile("Son ödemeler")["limit"].as_u64()), (Some("rows"), Some(2)));

    let again = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((again.tables, again.table_rows, again.dashboards), (0, 0, 0), "a second import adds nothing");
    s.shutdown().await;
}

#[tokio::test]
async fn what_the_backup_holds_and_the_import_does_not_bring_is_counted_in_the_report() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("leaf.ybk");
    let mut bots = tables().into_iter().find(|(n, _)| *n == "bots").unwrap().1;
    bots.as_array_mut().unwrap()[0]["avatar"] = json!("data:image/png;base64,iVBORw0KGgo=");
    write_backup_with(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD, vec![
        ("bots", bots),
        ("meetings", json!([{ "id": "m1" }, { "id": "m2" }])),
        ("channels", json!([{ "id": "c1", "kind": "telegram" }])),
        ("vault_logins", json!([{ "id": "v1" }])),
        ("payment_cards", json!([{ "id": "p1" }])),
        ("connections", json!([])),
    ]);
    let s = Server::start(&dir.path().join("data")).await;

    let report = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    use i18n::Key;
    assert_eq!(
        report.left_behind,
        [(Key::ImportBehindChannels, 1), (Key::ImportBehindVault, 2), (Key::ImportBehindMeetings, 2), (Key::ImportBehindBotPictures, 1)],
        "an empty table and one the backup lacks are not mentioned"
    );
    let lines = report.lines(i18n::Locale::En);
    assert!(lines.iter().any(|l| l.starts_with("Not brought over: meeting minutes (2)")), "{lines:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_wrong_password_a_changed_byte_or_an_older_leafbot_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);

    let err = server::leafbot::import(&s.app, &backup, "başka bir uzun parola").await.unwrap_err();
    assert!(format!("{err:#}").contains("wrong password"), "{err:#}");
    let mut bytes = std::fs::read(&backup).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 0x40;
    std::fs::write(&backup, &bytes).unwrap();
    assert!(server::leafbot::import(&s.app, &backup, PASSWORD).await.is_err());

    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA - 1, PASSWORD);
    let err = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap_err();
    assert!(format!("{err:#}").contains("Update that app"), "{err:#}");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bots").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(count, 1, "a refused import writes nothing");
    assert_eq!(std::fs::read_dir(&data).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(".leafbot")).count(), 0);

    // A backup from a Leaf Bot built after this importer is read, and the report says what it may have missed.
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA + 1, PASSWORD);
    let report = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((report.newer_schema, report.bots > 0), (Some(server::leafbot::LEAFBOT_SCHEMA + 1), true));
    assert!(report.lines(server::Locale::Tr)[0].contains("daha yeni"), "{:?}", report.lines(server::Locale::Tr));
    s.shutdown().await;
}

/// Signs Ada in with a device session of her own, as an invite naming her id would.
async fn sign_in(data: &Path, person: &str) -> String {
    use sha2::Digest;
    let secret = "ada-secret";
    let hash: String = sha2::Sha256::digest(secret.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', ?, ?, 'Mac', 0, 0)")
        .bind(person)
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    format!("d-ada.{secret}")
}

/// Reads a feed up to the event `last` picks out; returns everything read, as the client got it, and the bots it was
/// told about.
async fn read_until(feed: &mut Feed, last: impl Fn(&ServerMsg) -> bool) -> (String, Vec<String>) {
    let (mut seen, mut bots) = (String::new(), vec![]);
    loop {
        let msg = feed.next().await;
        seen.push_str(&serde_json::to_string(&msg).unwrap());
        if let ServerMsg::Bot { bot, .. } = &msg {
            bots.push(bot.id.clone());
        }
        if last(&msg) {
            return (seen, bots);
        }
    }
}

#[tokio::test]
async fn another_persons_records_become_theirs_and_only_theirs() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();

    let people: Vec<(String, String, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, role, account FROM people WHERE id = ?").bind(MEMBER).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(people, [(MEMBER.to_string(), "Ada".to_string(), "member".to_string(), None)], "no way in until an invite binds her");

    let ada = format!("Bearer {}", sign_in(&data, MEMBER).await);
    let as_ada = [("Authorization", ada.as_str())];
    let (status, body) = s.http("GET", "/api/state", None, &as_ada).await;
    assert_eq!(status, 200, "{body}");
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.me.name, "Ada");
    assert_eq!(state.bots.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["b-ada"]);
    assert_eq!(state.bots[0].group.as_deref(), Some("g-other"));
    assert_eq!(state.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["g-other"]);
    let mut chats: Vec<&str> = state.chats.iter().map(|c| c.id.as_str()).collect();
    chats.sort();
    assert_eq!(chats, ["routine-r-ada-bot", "t-ada"]);
    assert_eq!(state.routines.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["r-ada-bot"], "a routine she set on the owner's bot stays behind");

    let author: String = sqlx::query_scalar("SELECT author_id FROM messages WHERE id = 'm7'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(author, MEMBER);
    let (_, body) = s.http("GET", "/api/notes", None, &as_ada).await;
    assert!(body.contains("Ada'nın notu") && !body.contains("Kahveyi"), "{body}");
    let (_, body) = s.http("GET", "/api/bots/b-ada/notes", None, &as_ada).await;
    assert!(body.contains("Ada'nın botunun notu"), "{body}");

    // The owner sees none of it.
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    assert!(!body.contains("b-ada") && !body.contains("t-ada") && !body.contains("g-other"), "{body}");
    let (_, body) = s.http("GET", "/api/notes", None, &[]).await;
    assert!(!body.contains("Ada'nın"), "{body}");
    assert_eq!(s.http("GET", "/api/bots/b-ada/notes", None, &[]).await.0, 404);

    // Search finds each person's own text only.
    let owner = s.app.owner.id.clone();
    let find = |bot, person| server::search::Find { bot: Some(bot), person, since: 0, limit: 5, chat: None };
    assert!(server::search::in_bot_chats(&s.app.hub.read, "sırrı", &find("b-ada", &owner), false).await.unwrap().is_empty());
    assert_eq!(server::search::in_bot_chats(&s.app.hub.read, "sırrı", &find("b-ada", MEMBER), false).await.unwrap().len(), 1);
    assert!(server::search::in_bot_chats(&s.app.hub.read, "izmir", &find("b-claude", MEMBER), false).await.unwrap().is_empty());
    assert!(server::notes::search(&s.app.hub.read, &owner, "b-claude", "notu", 5).await.unwrap().is_empty());
    assert!(server::notes::search(&s.app.hub.read, MEMBER, "b-ada", "kahveyi", 5).await.unwrap().is_empty());
    assert_eq!(server::notes::search(&s.app.hub.read, MEMBER, "b-ada", "notu", 5).await.unwrap().len(), 2);

    // A feed replayed from the start holds each person's own events only.
    let mut owners = s.connect(Some(0)).await;
    let mut adas = s.connect_as(&ada["Bearer ".len()..], Some(0)).await;
    let chat = s.chat().await;
    let (seen, bots) = read_until(&mut owners, |m| matches!(m, ServerMsg::Chat { chat: c, .. } if c.id == chat)).await;
    assert!(seen.contains("t-main"), "{seen}");
    // Her bot's words in the owner's room are the owner's history; her bot itself is not.
    assert!(!bots.iter().any(|b| b == "b-ada"), "{bots:?}");
    for hers in ["\"t-ada\"", "g-other", "r-ada-bot", "Ada'nın notu", "Ada'nın sırrı", "\"m7\""] {
        assert!(!seen.contains(hers), "the owner's feed shows {hers}: {seen}");
    }
    let (status, body) = s.http("PATCH", "/api/routines/r-ada-bot", Some(r#"{"enabled":true}"#), &as_ada).await;
    assert_eq!(status, 200, "{body}");
    let (seen, bots) = read_until(&mut adas, |m| matches!(m, ServerMsg::Routine { routine, .. } if routine.enabled)).await;
    assert_eq!(bots, ["b-ada"]);
    assert!(seen.contains("\"m7\""), "{seen}");
    for owners in ["b-claude", "t-main", "t-room", "g-own", "r-daily", "Merhaba", "Odadan"] {
        assert!(!seen.contains(owners), "Ada's feed shows {owners}");
    }

    let again = server::leafbot::import(&s.app, &backup, PASSWORD).await.unwrap();
    assert_eq!((again.people, again.bots, again.chats, again.messages, again.notes), (0, 0, 0, 0, 0), "a second import adds nothing");

    // The import runs with the server stopped; on the next start the access key is still the owner's, though the
    // people brought over are older.
    s.shutdown().await;
    let s = Server::start(&data).await;
    assert_eq!(s.app.owner.id, owner);
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.me.name, "Erhan");
    s.shutdown().await;
}

/// Rooms with their bots and people, and a team space with its people, which the backup above leaves out.
fn rooms_and_spaces() -> Vec<(&'static str, Value)> {
    vec![
        ("groups", json!([
            { "id": "g-own", "name": "İş", "position": 2, "ownerUserId": OWNER, "kind": "secret" },
            { "id": "g-team", "name": "Ekip", "position": 0, "ownerUserId": null, "kind": "open", "membersEdit": true },
            { "id": "g-other", "name": "Ada'nın", "position": 1, "ownerUserId": MEMBER, "kind": "secret" }
        ])),
        ("group_members", json!([
            { "groupId": "g-team", "userId": OWNER },
            { "groupId": "g-team", "userId": MEMBER }
        ])),
        ("room_members", json!([
            { "roomId": "t-room", "botId": "b-claude", "position": 2 },
            { "roomId": "t-room", "botId": "b-pi", "position": 0 },
            { "roomId": "t-room", "botId": "b-ada", "position": 1 }
        ])),
        ("room_people", json!([{ "roomId": "t-room", "userId": MEMBER }]))
    ]
}

#[tokio::test]
async fn rooms_become_group_chats_and_a_team_spaces_people_get_its_bots_also_after_an_earlier_import() {
    let dir = tempfile::tempdir().unwrap();
    let (plain, full) = (dir.path().join("plain.ybk"), dir.path().join("full.ybk"));
    write_backup(&plain, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    write_backup_with(&full, server::leafbot::LEAFBOT_SCHEMA, PASSWORD, rooms_and_spaces());
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let seats = async |chat: &str| -> (Vec<String>, Vec<String>) {
        let bots = sqlx::query_scalar("SELECT bot FROM group_chat_bots WHERE chat = ? ORDER BY rowid").bind(chat).fetch_all(&s.app.hub.read).await.unwrap();
        let people = sqlx::query_scalar("SELECT person FROM group_chat_members WHERE chat = ?").bind(chat).fetch_all(&s.app.hub.read).await.unwrap();
        (bots, people)
    };

    // A backup read before rooms came over left the room a plain chat.
    server::leafbot::import(&s.app, &plain, PASSWORD).await.unwrap();
    assert!(!s.app.hub.is_group_chat("t-room"));

    let report = server::leafbot::import(&s.app, &full, PASSWORD).await.unwrap();
    assert_eq!((report.group_chats, report.shares, report.chats, report.messages), (1, 1, 0, 0), "{report:?}");
    assert!(report.lines(i18n::Locale::En).iter().any(|l| l.contains("1 rooms came in as group chats")));
    assert!(s.app.hub.is_group_chat("t-room"));
    // In its order, without the bot of someone else; Ada stays out, as she may not use the owner's writer.
    assert_eq!(seats("t-room").await, (vec!["b-pi".to_owned(), "b-claude".to_owned()], vec![]));
    let shares: Vec<(String, String, String)> = sqlx::query_as("SELECT bot, person, level FROM bot_shares").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(shares, [("b-pi".to_owned(), MEMBER.to_owned(), "edit".to_owned())], "the space let its people edit");
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    let room = state.chats.iter().find(|c| c.id == "t-room").unwrap();
    assert_eq!(room.group.as_ref().map(|g| g.bots.len()), Some(2));
    let ada = format!("Bearer {}", sign_in(&data, MEMBER).await);
    let (_, body) = s.http("GET", "/api/state", None, &[("Authorization", ada.as_str())]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert!(state.bots.iter().any(|b| b.id == "b-pi"), "the space's bot is shared with her");

    let again = server::leafbot::import(&s.app, &full, PASSWORD).await.unwrap();
    assert_eq!((again.group_chats, again.shares), (0, 0), "a second import adds nothing");
    s.shutdown().await;

    // Read at once, the room comes in as a group chat.
    let fresh = dir.path().join("fresh");
    let s = Server::start(&fresh).await;
    let report = server::leafbot::import(&s.app, &full, PASSWORD).await.unwrap();
    assert_eq!((report.group_chats, report.shares), (1, 1));
    assert!(s.app.hub.is_group_chat("t-room"));
    s.shutdown().await;
}

/// Asks the import routes as the owner (or as `key`), with the language `lang` asked for.
async fn import_route(s: &Server, method: reqwest::Method, path: &str, key: &str, body: reqwest::Body) -> (u16, String) {
    let res = reqwest::Client::new()
        .request(method, format!("http://{}{path}", s.addr))
        .bearer_auth(key)
        .header("Accept-Language", "tr")
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.text().await.unwrap())
}

/// Waits until the import is no longer running.
async fn import_ended(s: &Server) -> protocol::LeafbotImport {
    for _ in 0..200 {
        let (status, body) = import_route(s, reqwest::Method::GET, "/api/import/leafbot", KEY, reqwest::Body::from("")).await;
        assert_eq!(status, 200, "{body}");
        let shown: protocol::LeafbotImport = serde_json::from_str(&body).unwrap();
        if shown.state != protocol::LeafbotImportState::Running {
            return shown;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the import did not end");
}

#[tokio::test]
async fn the_owner_imports_a_backup_from_an_app_and_reads_the_report_in_their_language() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let backup = dir.path().join("leaf.ybk");
    write_backup(&backup, server::leafbot::LEAFBOT_SCHEMA, PASSWORD);
    let bytes = std::fs::read(&backup).unwrap();
    let upload = |bytes: Vec<u8>| async {
        let (status, body) = import_route(&s, reqwest::Method::PUT, "/api/import/leafbot/file", KEY, reqwest::Body::from(bytes)).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<protocol::LeafbotUpload>(&body).unwrap().upload
    };
    let start = |upload: String, password: &str| {
        let body = serde_json::to_string(&protocol::StartLeafbotImport { upload, password: password.into() }).unwrap();
        async { import_route(&s, reqwest::Method::POST, "/api/import/leafbot", KEY, reqwest::Body::from(body)).await }
    };
    let uploads_left = || std::fs::read_dir(&data).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(".leafbot")).count();

    for (method, path) in [(reqwest::Method::PUT, "/api/import/leafbot/file"), (reqwest::Method::POST, "/api/import/leafbot"), (reqwest::Method::GET, "/api/import/leafbot")] {
        let (status, _) = import_route(&s, method, path, "wrong", reqwest::Body::from("{}")).await;
        assert_eq!(status, 401, "{path}");
    }
    assert_eq!(import_ended(&s).await.state, protocol::LeafbotImportState::Idle);

    // Another file, or a wrong password, writes nothing and says why in the person's language; the file is gone with it.
    let id = upload(b"not a backup at all".to_vec()).await;
    assert_eq!(start(id, PASSWORD).await.0, 202);
    assert_eq!(import_ended(&s).await.error.as_deref(), Some("Bu dosya eski Leaf Bot uygulamasının bir yedeği değil."));
    let id = upload(bytes.clone()).await;
    assert_eq!(start(id.clone(), "başka bir uzun parola").await.0, 202);
    let failed = import_ended(&s).await;
    assert_eq!((failed.state, failed.error.as_deref()), (protocol::LeafbotImportState::Failed, Some("Parola bu yedeği açmıyor ya da dosya bozuk.")));
    assert_eq!(start(id, PASSWORD).await.0, 404, "a backup is read once");
    assert_eq!(uploads_left(), 0);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bots").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(count, 1);

    // A second backup sent takes the first one's place.
    let first = upload(bytes.clone()).await;
    let id = upload(bytes).await;
    assert_eq!(uploads_left(), 1);
    assert_eq!(start(first, PASSWORD).await.0, 404);
    assert_eq!(start(id, PASSWORD).await.0, 202);
    let done = import_ended(&s).await;
    assert_eq!(done.state, protocol::LeafbotImportState::Done, "{done:?}");
    assert!(done.lines.iter().any(|l| l.contains("rutin aktarıldı")), "{:?}", done.lines);
    assert_eq!(uploads_left(), 0, "the backup and the work folder are gone");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bots").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(count > 1);

    // Only the owner imports, or reads what an import did.
    let ada = sign_in(&data, MEMBER).await;
    let (status, _) = import_route(&s, reqwest::Method::GET, "/api/import/leafbot", &ada, reqwest::Body::from("")).await;
    assert_eq!(status, 403);
    let (status, _) = import_route(&s, reqwest::Method::PUT, "/api/import/leafbot/file", &ada, reqwest::Body::from("x")).await;
    assert_eq!(status, 403);
    assert_eq!(uploads_left(), 0);
    s.shutdown().await;
}
