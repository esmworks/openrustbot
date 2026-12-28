//! `pdf_read` on PDFs made here: a page with text comes as words, a page that is only a picture (a scan) comes as a
//! picture too, and a long PDF must be read a few pages at a time. It needs poppler; without it the tool is not
//! offered, which is checked instead.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use std::io::Write as _;

enum Page {
    Text(&'static str),
    /// A grey page with a dark block on it, and no text.
    Picture,
}

/// A PDF of `pages`, written out with its cross-reference table.
fn pdf(pages: &[Page]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = vec![];
    let n = pages.len();
    // 1: catalog, 2: pages, 3: font, then for each page its page object and its content (and its picture).
    let mut kids = vec![];
    let mut bodies: Vec<(usize, Vec<u8>)> = vec![];
    let mut next = 4;
    for page in pages {
        let page_id = next;
        let content_id = next + 1;
        next += 2;
        kids.push(format!("{page_id} 0 R"));
        match page {
            Page::Text(t) => {
                let stream = format!("BT /F1 18 Tf 72 720 Td ({t}) Tj ET");
                bodies.push((page_id, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>").into_bytes()));
                bodies.push((content_id, format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()).into_bytes()));
            }
            Page::Picture => {
                let image_id = next;
                next += 1;
                let (w, h) = (120usize, 60usize);
                let mut raw = vec![200u8; w * h];
                for y in 15..45 {
                    for x in 20..100 {
                        raw[y * w + x] = 30;
                    }
                }
                let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                enc.write_all(&raw).unwrap();
                let packed = enc.finish().unwrap();
                let stream = "q 468 0 0 234 72 400 cm /Im1 Do Q";
                bodies.push((page_id, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im1 {image_id} 0 R >> >> /Contents {content_id} 0 R >>").into_bytes()));
                bodies.push((content_id, format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()).into_bytes()));
                let mut image = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", packed.len()).into_bytes();
                image.extend_from_slice(&packed);
                image.extend_from_slice(b"\nendstream");
                bodies.push((image_id, image));
            }
        }
    }
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    bodies.sort_by_key(|(id, _)| *id);
    objects.extend(bodies.into_iter().map(|(_, b)| b));
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

fn poppler() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("pdftoppm").is_file()))
}

async fn rpc(s: &Server, key: &str, body: Value) -> Value {
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn a_scanned_page_comes_as_a_picture_and_a_long_pdf_is_read_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let listed = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).await;
    let offered = listed["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "pdf_read");
    assert_eq!(offered, poppler(), "offered exactly where poppler is");
    if !poppler() {
        eprintln!("poppler is not installed here; pdf_read itself is not tried");
        return;
    }
    let folder = dir.path().join("workspaces").join(&row.bot.id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("scan.pdf"), pdf(&[Page::Text("Invoice number 4711 for the Istanbul office, due on the first of next month"), Page::Picture])).unwrap();
    let call = |args: Value| rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "pdf_read", "arguments": args } }));

    let r = call(json!({ "path": "scan.pdf" })).await;
    assert_ne!(r["result"]["isError"], true, "{r}");
    let content = r["result"]["content"].as_array().unwrap();
    let text = content[0]["text"].as_str().unwrap();
    assert!(text.contains("2 pages") && text.contains("Invoice number 4711") && text.contains("(no text on this page)"), "{text}");
    assert!(text.contains("This page also follows as a picture"), "{text}");
    assert_eq!(content.len(), 2, "only the page without text is drawn: {text}");
    assert_eq!(content[1]["mimeType"], "image/jpeg");
    use base64::Engine;
    let jpeg = base64::engine::general_purpose::STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
    assert!(jpeg.starts_with(&[0xff, 0xd8, 0xff]) && jpeg.len() > 1000);

    // Every page as a picture, or none.
    assert_eq!(call(json!({ "path": "scan.pdf", "pictures": "all" })).await["result"]["content"].as_array().unwrap().len(), 3);
    assert_eq!(call(json!({ "path": "scan.pdf", "pictures": "none", "pages": "2" })).await["result"]["content"].as_array().unwrap().len(), 1);

    // A long PDF is read a few pages at a time.
    let long: Vec<Page> = (0..12).map(|_| Page::Text("Some words on this page")).collect();
    std::fs::write(folder.join("long.pdf"), pdf(&long)).unwrap();
    let r = call(json!({ "path": "long.pdf" })).await;
    assert_eq!(r["result"]["isError"], true);
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("12 pages"), "{r}");
    let r = call(json!({ "path": "long.pdf", "pages": "11-20" })).await;
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("pages 11-12 follow") && !text.contains("not read yet"), "{text}");

    // Not a PDF, or outside the bot's folders.
    std::fs::write(folder.join("fake.pdf"), b"hello").unwrap();
    assert_eq!(call(json!({ "path": "fake.pdf" })).await["result"]["isError"], true);
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), pdf(&[Page::Text("x")])).unwrap();
    let r = call(json!({ "path": outside.path() })).await;
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("outside your folders"), "{r}");

    // A page that is gone is told of, and the others are still read.
    let sound = pdf(&[Page::Text("Some words on the first page"), Page::Text("Some words on the second page"), Page::Text("Some words on the third page")]);
    // Pages are the objects 4, 6 and 8, each followed by its words; what stands for one keeps its length, so the places
    // in the file stay as they are.
    let without = |object: &str, instead: &str| {
        let find = |from: usize, what: &str| from + sound[from..].windows(what.len()).position(|w| w == what.as_bytes()).unwrap();
        let start = find(0, &format!("\n{object} 0 obj\n")) + object.len() + 8;
        let end = find(start, "\nendobj");
        let mut bytes = sound.clone();
        bytes[start..end].fill(b' ');
        bytes[start..start + instead.len()].copy_from_slice(instead.as_bytes());
        bytes
    };
    std::fs::write(folder.join("sound.pdf"), &sound).unwrap();
    std::fs::write(folder.join("gone.pdf"), without("6", "null")).unwrap();
    let read = async |name: &str| {
        let r = call(json!({ "path": name })).await;
        assert_ne!(r["result"]["isError"], true, "{r}");
        r["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    };
    assert!(!read("sound.pdf").await.contains("damaged"));
    let text = read("gone.pdf").await;
    assert!(text.contains("This PDF is damaged") && text.contains("numbers too low"), "{text}");
    assert!(text.contains("--- Page 2 ---\nSome words on the third page") && text.contains("could not be drawn"), "{text}");
}
