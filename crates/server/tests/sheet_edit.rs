//! A person's own change to a workbook's cells: a new file with it, the one they looked at left as it was.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn a_persons_cell_change_makes_a_new_file_and_leaves_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let args = json!({ "title": "Liste", "sheets": [{ "name": "Ocak", "rows": [["Kalem", "Tutar"], ["Vida", 2], ["Toplam", "=SUM(B2:B2)"]] }] });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "spreadsheet_create", "arguments": args } });
    let (status, said) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{said}");
    let (id, hash): (String, String) = sqlx::query_as("SELECT id, sha256 FROM files WHERE name = 'Liste.xlsx'").fetch_one(&s.app.hub.read).await.unwrap();

    let change = async |file: &str, body: Value| s.http("POST", &format!("/api/files/{file}/cells"), Some(&body.to_string()), &[("Content-Type", "application/json")]).await;
    let (status, said) = change(&id, json!({ "sheet": "Ocak", "cells": { "B2": 7.5, "A2": "Somun" } })).await;
    assert_eq!(status, 200, "{said}");
    let new: protocol::FileInfo = serde_json::from_str(&said).unwrap();
    assert!(new.id != id && new.name == "Liste.xlsx", "{said}");
    let kept: String = sqlx::query_scalar("SELECT sha256 FROM files WHERE id = ?").bind(&id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, hash, "the file looked at is as it was");

    // The bot reads the change, with the total worked out again.
    let (_, at) = server::files::get(&s.app, &row.owner, &new.id).await.unwrap().unwrap();
    let folder = dir.path().join("workspaces").join(&row.bot.id);
    std::fs::copy(at, folder.join("yeni.xlsx")).unwrap();
    let body = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "office_read", "arguments": { "path": "yeni.xlsx" } } });
    let (_, said) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert!(said.contains("A2=Somun | B2=7.5") && said.contains("→ 7.5"), "{said}");

    assert_eq!(change(&id, json!({ "sheet": "Ocak", "cells": { "??": 1 } })).await.0, 422, "no such cell");
    assert_eq!(change(&id, json!({ "sheet": "Mart", "cells": { "A1": 1 } })).await.0, 422, "no such sheet");
    assert_eq!(change(&id, json!({ "sheet": "Ocak", "cells": {} })).await.0, 422, "nothing to change");
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let (_, at) = server::files::get(&s.app, &row.owner, &id).await.unwrap().unwrap();
    let hers = server::files::save(&s.app, "p-ada", "Liste.xlsx", None, std::fs::read(at).unwrap().into()).await;
    let Ok(hers) = hers else { panic!("the other person's file is not kept") };
    assert_eq!(change(&hers.id, json!({ "sheet": "Ocak", "cells": { "A1": 1 } })).await.0, 404, "another person's file");
    assert_eq!(change("yok", json!({ "sheet": "Ocak", "cells": { "A1": 1 } })).await.0, 404, "no such file");
}
