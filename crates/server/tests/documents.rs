//! Documents and spreadsheets a bot makes on the server: written as blocks or rows, given to the person in the chat as
//! the bot's file in the format asked for, a copy kept in the person's part of the bot's folder. A PDF is printed by
//! the server's browser, which reaches nothing for the page.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

/// A one-pixel PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4,
    0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44,
    0xae, 0x42, 0x60, 0x82,
];

async fn call(s: &Server, key: &str, name: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

/// A process key for the owner's first chat, and the chat and its bot.
async fn caller(s: &Server) -> (String, String, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (key, row.id, row.bot.id)
}

/// The files the bot showed in the chat, as their parts.
async fn bot_files(s: &Server, chat: &str, bot: &str) -> Vec<Value> {
    let parts: Vec<String> = sqlx::query_scalar("SELECT parts FROM messages WHERE chat = ? AND author_id = ?").bind(chat).bind(bot).fetch_all(&s.app.hub.read).await.unwrap();
    parts.iter().filter_map(|p| serde_json::from_str::<Vec<Value>>(p).ok()).flatten().filter(|p| p["kind"] == "file").collect()
}

/// Set to a folder to keep the files made, for a look in the programs that open them.
fn keep(name: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("ORB_KEEP_DOCUMENTS") {
        std::fs::write(std::path::Path::new(&dir).join(name), bytes).unwrap();
    }
}

fn blocks() -> Value {
    json!([
        { "type": "heading", "text": "Aralık Raporu" },
        { "type": "paragraph", "text": "Bu ay **satışlar** arttı; ayrıntı *aşağıda*.\nİkinci satır & <işaret>." },
        { "type": "bullets", "items": ["Yeni müşteri: 4", "Teklif: 12"] },
        { "type": "numbered", "items": ["Bir", "İki"] },
        { "type": "table", "rows": [["Ay", "Tutar"], ["Kasım", 1200], ["Aralık", "1.450,50 ₺"]] },
        { "type": "image", "path": "leaf.png", "caption": "Yaprak", "width": 0.3 },
        { "type": "quote", "text": "Kaynak: [site](https://example.com)" },
        { "type": "page_break" },
        { "type": "heading", "level": 2, "text": "Ek" },
        { "type": "paragraph", "text": "Son." }
    ])
}

#[tokio::test]
async fn a_document_is_made_as_word_and_html_from_blocks_and_shown_in_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let folder = dir.path().join("workspaces").join(&bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("leaf.png"), PNG).unwrap();
    let made = folder.join("attachments").join(&s.app.owner.id).join("made");

    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "Aralık / Rapor", "format": "docx", "blocks": blocks() })).await;
    assert!(!failed && said.contains("Aralık Rapor.docx"), "{said}");
    let docx = std::fs::read(made.join("Aralık Rapor.docx")).unwrap();
    assert!(docx.starts_with(b"PK\x03\x04"));
    keep("Aralık Rapor.docx", &docx);

    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "Aralık / Rapor", "format": "html", "blocks": blocks(), "accent": "#1565c0" })).await;
    assert!(!failed && said.contains("Aralık Rapor.html"), "{said}");
    let html = std::fs::read_to_string(made.join("Aralık Rapor.html")).unwrap();
    assert!(html.contains("<strong>satışlar</strong>") && html.contains("&amp; &lt;işaret&gt;") && html.contains("data:image/png;base64,"));
    assert!(html.contains("color:#1565C0"));

    let mimes: Vec<Value> = bot_files(&s, &chat, &bot).await.iter().map(|f| f["mime"].clone()).collect();
    assert_eq!(mimes, [json!("application/vnd.openxmlformats-officedocument.wordprocessingml.document"), json!("text/html")]);

    // A Word file is made from blocks only, a document from one source, and a picture only from the bot's folders.
    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "x", "format": "docx", "html": "<p>x</p>" })).await;
    assert!(failed && said.contains("made from blocks"), "{said}");
    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "x", "html": "<p>x</p>", "blocks": blocks() })).await;
    assert!(failed && said.contains("one of blocks, html or path"), "{said}");
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), PNG).unwrap();
    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "x", "format": "docx", "blocks": [{ "type": "image", "path": outside.path() }] })).await;
    assert!(failed && said.contains("outside your folders"), "{said}");
    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "x", "blocks": [{ "type": "chart" }] })).await;
    assert!(failed && said.contains("not \"chart\""), "{said}");
}

#[tokio::test]
async fn a_spreadsheet_is_made_as_excel_or_csv() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let sheets = json!([
        { "name": "Satışlar", "rows": [["Tarih", "Müşteri", "Tutar"], ["2026-12-01", "Yıldız Soğutma", 1200.5], ["2026-12-15", "Kuzey Gıda", 830], [null, "Toplam", "=SUM(C2:C3)"]], "columns": [{ "format": "date" }, {}, { "format": "money" }] },
        { "name": "Notlar", "header": false, "rows": [["Ay sonu kapanışı yapıldı."]] }
    ]);
    let (failed, said) = call(&s, &key, "spreadsheet_create", json!({ "title": "Aralık Satış", "sheets": sheets })).await;
    assert!(!failed && said.contains("Aralık Satış.xlsx") && said.contains("2 sheets and 5 rows"), "{said}");
    let made = dir.path().join("workspaces").join(&bot).join("attachments").join(&s.app.owner.id).join("made");
    let xlsx = std::fs::read(made.join("Aralık Satış.xlsx")).unwrap();
    assert!(xlsx.starts_with(b"PK\x03\x04"));
    keep("Aralık Satış.xlsx", &xlsx);

    let (failed, said) = call(&s, &key, "spreadsheet_create", json!({ "title": "Aralık Satış", "format": "csv", "sheets": [sheets[0].clone()] })).await;
    assert!(!failed && said.contains("Aralık Satış.csv"), "{said}");
    let csv = std::fs::read_to_string(made.join("Aralık Satış.csv")).unwrap();
    assert!(csv.starts_with("\u{feff}Tarih,Müşteri,Tutar\r\n2026-12-01,Yıldız Soğutma,1200.5\r\n"), "{csv}");
    let mimes: Vec<Value> = bot_files(&s, &chat, &bot).await.iter().map(|f| f["mime"].clone()).collect();
    assert_eq!(mimes, [json!("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"), json!("text/csv")]);

    let (failed, said) = call(&s, &key, "spreadsheet_create", json!({ "title": "x", "format": "csv", "sheets": sheets })).await;
    assert!(failed && said.contains("one sheet"), "{said}");
    let (failed, said) = call(&s, &key, "spreadsheet_create", json!({ "title": "x", "sheets": [{ "rows": [[{ "a": 1 }]] }] })).await;
    assert!(failed && said.contains("Cell A1"), "{said}");
}

#[tokio::test]
async fn a_pdf_is_printed_from_blocks_or_the_bots_page_and_reaches_nothing_else() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to print with here ({why:?})");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, _chat, bot) = caller(&s).await;
    let folder = dir.path().join("workspaces").join(&bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("leaf.png"), PNG).unwrap();
    let made = folder.join("attachments").join(&s.app.owner.id).join("made");

    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "Aralık Raporu", "blocks": blocks() })).await;
    assert!(!failed && said.contains("Aralık Raporu.pdf"), "{said}");
    let pdf = std::fs::read(made.join("Aralık Raporu.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    keep("Aralık Raporu.pdf", &pdf);

    // A page of the bot's own, from its folder, that tries to show the server's files and to reach the server and
    // the computer it runs on: it is printed, and what it tried shows nowhere.
    let page = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>@page {{ size: A5 landscape; margin: 1cm }}</style></head>
<body><h1>Fatura 2026-001</h1><p id="out">Tutar: 1.200 ₺</p>
<iframe src="file:///etc/hosts"></iframe><img src="http://127.0.0.1:{port}/api/me">
<script>fetch('http://127.0.0.1:{port}/api/me').then((r) => r.text()).then((t) => {{ document.getElementById('out').textContent += ' LEAK ' + t; }}).catch(() => {{}});</script>
</body></html>"#,
        port = s.addr.port()
    );
    std::fs::write(folder.join("fatura.html"), &page).unwrap();
    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "Fatura 2026-001", "path": "fatura.html" })).await;
    assert!(!failed && said.contains("Fatura 2026-001.pdf"), "{said}");
    let pdf = made.join("Fatura 2026-001.pdf");
    keep("Fatura 2026-001.pdf", &std::fs::read(&pdf).unwrap());
    if let Ok(out) = std::process::Command::new("pdftotext").arg(&pdf).arg("-").output() {
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("Fatura 2026-001") && text.contains("1.200"), "{text}");
        assert!(!text.contains("LEAK") && !text.contains("localhost"), "{text}");
    }
}

#[tokio::test]
async fn a_word_file_is_converted_to_a_pdf_by_libreoffice_where_it_is_installed() {
    // Not in /tmp: LibreOffice makes its pipe there, and Landlock keeps the folders above the hidden data closed to it.
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let s = Server::start(dir.path()).await;
    let (key, _chat, bot) = caller(&s).await;
    let folder = dir.path().join("workspaces").join(&bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("leaf.png"), PNG).unwrap();
    let (failed, said) = call(&s, &key, "document_create", json!({ "title": "Teklif", "format": "docx", "blocks": blocks() })).await;
    assert!(!failed, "{said}");
    let made = folder.join("attachments").join(&s.app.owner.id).join("made");
    let docx = made.join("Teklif.docx");
    let (failed, said) = call(&s, &key, "file_convert", json!({ "path": docx, "to": "pdf" })).await;
    if said.contains("unknown tool") || said.contains("not installed") {
        println!("skipped: no LibreOffice here ({said})");
        return;
    }
    assert!(!failed && said.contains("Teklif.pdf"), "{said}");
    let pdf = std::fs::read(made.join("Teklif.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    keep("Teklif.pdf", &pdf);
    let (failed, said) = call(&s, &key, "file_convert", json!({ "path": docx, "to": "docx" })).await;
    assert!(failed && said.contains("already"), "{said}");
    assert!(std::fs::read_dir(dir.path().join("tmp")).unwrap().next().is_none(), "the conversion's folder is gone");
}

#[tokio::test]
async fn a_file_the_person_has_is_changed_into_a_new_one_and_stays_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let sheets = json!([{ "name": "Ocak", "rows": [["Kalem", "Tutar"], ["Vida", 2], ["Toplam", "=SUM(B2:B2)"]] }]);
    call(&s, &key, "spreadsheet_create", json!({ "title": "Liste", "sheets": sheets })).await;
    let made = bot_files(&s, &chat, &bot).await[0]["name"].as_str().unwrap().to_owned();
    let folder = dir.path().join("workspaces").join(&bot).join("attachments").join(&s.app.owner.id).join("made");
    let path = folder.join(&made);
    let before = std::fs::read(&path).unwrap();

    let (failed, said) = call(&s, &key, "office_read", json!({ "path": path })).await;
    assert!(!failed && said.contains("A2=Vida | B2=2"), "{said}");
    let (failed, said) = call(&s, &key, "office_edit", json!({ "path": path, "edits": [{ "op": "set_cells", "cells": { "B2": 7 } }] })).await;
    assert!(!failed && said.contains("1 cells written on Ocak"), "{said}");
    let files = bot_files(&s, &chat, &bot).await;
    assert_eq!(files.len(), 2);
    let new = folder.join(files[1]["name"].as_str().unwrap());
    assert!(new != path && std::fs::read(&path).unwrap() == before, "the file it was given is not written over");
    let (_, said) = call(&s, &key, "office_read", json!({ "path": new, "range": "B1:B3" })).await;
    assert!(said.contains("B2=7") && !said.contains("Vida"), "{said}");

    // A file outside the bot's folders is not read, and a wrong edit makes no file.
    std::fs::write(dir.path().join("gizli.xlsx"), &before).unwrap();
    assert!(call(&s, &key, "office_read", json!({ "path": dir.path().join("gizli.xlsx") })).await.0);
    let (failed, said) = call(&s, &key, "office_edit", json!({ "path": path, "edits": [{ "op": "set_cells", "cells": { "??": 7 } }] })).await;
    assert!(failed && said.contains("Nothing was changed"), "{said}");
    assert_eq!(bot_files(&s, &chat, &bot).await.len(), 2);
}
