//! `mail_file_read` on a mail as a mail program writes it: encoded words come readable, attached files are saved whole
//! under names of the server's choosing, and a file that is no mail or lies outside the bot's folders is refused.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

const MAIL: &str = "From: =?utf-8?B?QXnFn2UgWcSxbG1heg==?= <ayse@example.com>\r\nTo: Ali <ali@example.com>\r\nCc: b@example.com\r\n\
Subject: =?utf-8?Q?Fiyat_teklifi_=E2=82=AC?=\r\nDate: Mon, 21 Dec 2026 10:00:00 +0300\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n\
S8O8w6fDvGsgYmlyIGRlxJ9pxZ9pa2xpay4=\r\n--b\r\nContent-Type: text/csv; name=\"../CLAUDE.md\"\r\nContent-Disposition: attachment; filename=\"../CLAUDE.md\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nYSxiCjEsMgo=\r\n--b\r\nContent-Type: message/rfc822\r\nContent-Disposition: attachment\r\n\r\n\
From: c@example.com\r\nSubject: Inner\r\nDate: Mon, 21 Dec 2026 09:00:00 +0300\r\n\r\nthe inner words\r\n--b--\r\n";

#[tokio::test]
async fn a_mail_file_is_read_with_the_files_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let folder = dir.path().join("workspaces").join(&row.bot.id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("teklif.eml"), MAIL).unwrap();
    std::fs::write(folder.join("notes.eml"), "just some words").unwrap();
    std::fs::write(dir.path().join("outside.eml"), MAIL).unwrap();
    let call = async |path: &str| {
        let body = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "mail_file_read", "arguments": { "path": path } } });
        let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
        assert_eq!(status, 200, "{text}");
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap().to_owned())
    };

    let (failed, said) = call("teklif.eml").await;
    assert!(!failed, "{said}");
    let mail: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(mail["from"], "Ayşe Yılmaz <ayse@example.com>");
    assert_eq!(mail["subject"], "Fiyat teklifi €");
    assert_eq!(mail["text"], "Küçük bir değişiklik.");
    assert_eq!(mail["cc"], "b@example.com");
    let files = mail["attachments"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{files:?}");
    let sheet = std::path::Path::new(files[0]["path"].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(sheet).unwrap(), "a,b\n1,2\n");
    assert_eq!(sheet.file_name().unwrap(), "1.md.txt", "never a name a coding agent takes for its instructions");
    let (failed, inner) = call(files[1]["path"].as_str().unwrap()).await;
    assert!(!failed && inner.contains("the inner words") && inner.contains("Inner"), "a mail attached to it is read the same way: {inner}");

    assert!(call("notes.eml").await.0, "words that are no mail");
    assert!(call(dir.path().join("outside.eml").to_str().unwrap()).await.0, "outside the bot's folders");
}
