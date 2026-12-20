//! `files_search`: finding a file among those the person and the bot have shared, by its name or by words inside it.
//! It looks through what the bot's library shows the person (files sent in their chats with the bot, the bot's pages,
//! the files of its folder they may see), reading the text of plain-text files and PDFs as it goes; nothing is
//! indexed ahead. A file found in a chat is put in the bot's folder, so the path given is one the bot can open.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::Context;
use protocol::{FileInfo, LibraryItem, LibraryKind};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const NAME: &str = "files_search";

/// The most files whose contents are read in one search: the newest.
const READ_MOST: usize = 100;
/// A file larger than this is found by its name only.
const READ_BYTES: u64 = 20 << 20;
/// The pages of a PDF searched.
const PDF_PAGES: u32 = 30;
/// How long one search may spend reading contents.
const BUDGET: Duration = Duration::from_secs(45);
const MAX_RESULTS: usize = 20;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Find a file the person and you have shared: those sent in your chats with them (by either of \
                      you), your pages, and the files of your folder. Searches the names, and the words inside text \
                      files and PDFs. Gives each match with a short excerpt and a path you can open (for a PDF, with \
                      pdf_read if you have it). Use it when the person mentions a file or document from before.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Words to find; a file matches when it has all of them, in its name or inside it." }
            },
            "required": ["query"]
        }),
    }
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let query = args.get("query").and_then(Value::as_str).map(str::trim).filter(|q| !q.is_empty()).context("query is needed")?;
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    let library = crate::library::read(app, &caller.person, &caller.bot).await?;
    let bot_dir = crate::project_dir::bot_dir(&app.config.data_dir, &caller.bot);
    let started = Instant::now();
    let mut read = 0;
    let mut unread = 0;
    let mut found = vec![];
    for item in &library.items {
        if found.len() >= MAX_RESULTS {
            break;
        }
        let name = fold(&item.name);
        if words.iter().all(|w| name.contains(w.as_str())) {
            found.push((item, None));
            continue;
        }
        let Some(file) = &item.file else { continue };
        if !searchable(&file.mime, &file.name) || file.size > READ_BYTES {
            continue;
        }
        if read >= READ_MOST || started.elapsed() > BUDGET {
            unread += 1;
            continue;
        }
        read += 1;
        let Some(text) = text_of(app, &bot_dir, item, file).await else { continue };
        if let Some(excerpt) = excerpt(&text, &words) {
            found.push((item, Some(excerpt)));
        }
    }
    if found.is_empty() {
        let mut out = format!("No file matches \"{query}\" among the {} you share with the person.", library.items.len());
        if unread > 0 {
            out.push_str(&format!(" {unread} older files were not read inside; search for words of their names."));
        }
        return Ok(out);
    }
    let mut out = format!("{} matching \"{query}\", newest first:", found.len());
    for (item, excerpt) in found {
        let when = jiff::Timestamp::from_millisecond(item.at).map(|t| t.strftime("%Y-%m-%d").to_string()).unwrap_or_default();
        let by = if item.by_bot { "by you" } else { "by the person" };
        out.push_str(&format!("\n\n- {} ({when}, {by})", item.name));
        match item.kind {
            LibraryKind::Page => out.push_str(&format!("\n  page: {}", item.link.as_deref().unwrap_or_default())),
            _ => match readable_path(app, &caller.person, &bot_dir, item).await {
                Some(p) => out.push_str(&format!("\n  path: {}", p.display())),
                None => out.push_str("\n  (the file is no longer kept)"),
            },
        }
        if let Some(e) = excerpt {
            out.push_str(&format!("\n  \"…{e}…\""));
        }
    }
    if unread > 0 {
        out.push_str(&format!("\n\n{unread} older files were not read inside."));
    }
    Ok(out)
}

/// Lower case, with Turkish dotted and dotless i read as one, so "İstanbul" and "istanbul" match.
fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').map(|c| if c == 'ı' { 'i' } else { c }).collect()
}

/// Whether the file's words can be read here.
fn searchable(mime: &str, name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    mime.starts_with("text/")
        || matches!(mime, "application/json" | "application/xml" | "application/pdf")
        || matches!(ext.as_str(), "md" | "txt" | "csv" | "tsv" | "json" | "xml" | "html" | "htm" | "log" | "yaml" | "yml" | "pdf")
}

/// The words of the item's file: a file sent in a chat from the server's own store, a folder file only when it is
/// really where the library listed it.
async fn text_of(app: &App, bot_dir: &Path, item: &LibraryItem, file: &FileInfo) -> Option<String> {
    let pdf = is_pdf(&file.mime, &file.name);
    if item.chat.is_some() {
        // Found in a message of the person's own chat, which may be another member's file in a group chat.
        let (_, path) = crate::files::get_sent(app, &file.id).await.ok().flatten()?;
        return if pdf { crate::pdf_read::text_of(&path, PDF_PAGES).await } else { plain(&tokio::fs::read(&path).await.ok()?) };
    }
    let bytes = folder_bytes(bot_dir, &file.id).await?;
    if !pdf {
        return plain(&bytes);
    }
    // The PDF reader takes a path: the bytes read are handed to it from the server's own folder, where nothing the
    // agent does can change them, and an upload's name, which a start clears if a stop leaves it.
    let temp = app.config.data_dir.join("files").join(format!("{}{}", crate::files::UPLOAD_PREFIX, crate::new_id()));
    tokio::fs::create_dir_all(temp.parent()?).await.ok()?;
    tokio::fs::write(&temp, &bytes).await.ok()?;
    let text = crate::pdf_read::text_of(&temp, PDF_PAGES).await;
    let _ = tokio::fs::remove_file(&temp).await;
    text
}

fn is_pdf(mime: &str, name: &str) -> bool {
    mime == "application/pdf" || Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

fn plain(bytes: &[u8]) -> Option<String> {
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// A path the bot's agent can open: a folder file where it is, a chat file copied into the bot's folder as files sent
/// with a message are.
async fn readable_path(app: &App, person: &str, bot_dir: &Path, item: &LibraryItem) -> Option<PathBuf> {
    let file = item.file.as_ref()?;
    if item.chat.is_none() {
        let (bot_dir, id) = (bot_dir.to_owned(), file.id.clone());
        return tokio::task::spawn_blocking(move || in_folder(&bot_dir, &id)).await.ok()?;
    }
    let (info, path) = crate::files::get_sent(app, &file.id).await.ok().flatten()?;
    let rel = crate::files::copy_for_agent(bot_dir, person, &[(info, path)]).await.ok()?.pop()?;
    Some(bot_dir.join(rel))
}

/// Where the folder file `id` really is, when that is where the library listed it: with no link on the way. The
/// listing leaves links out, but the agent may put one in since, and the server reads as itself, past the agent's
/// walls: a link could lead out of the folder, or to someone else's part of it.
fn in_folder(bot_dir: &Path, id: &str) -> Option<PathBuf> {
    let real = bot_dir.join(id).canonicalize().ok()?;
    (real == bot_dir.canonicalize().ok()?.join(id)).then_some(real)
}

/// The bytes of the folder file `id`, at most [`READ_BYTES`], read only from where the library listed it.
async fn folder_bytes(bot_dir: &Path, id: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let (bot_dir, id) = (bot_dir.to_owned(), id.to_owned());
    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(in_folder(&bot_dir, &id)?).ok()?;
        // Looked at again once it is open: a link put in before the open and taken away after the first look leaves
        // another file open than the one that is there now.
        let (opened, there) = (file.metadata().ok()?, std::fs::metadata(in_folder(&bot_dir, &id)?).ok()?);
        if !opened.is_file() || !same_file(&opened, &there) {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(READ_BYTES).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    })
    .await
    .ok()?
}

#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

#[cfg(not(unix))]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// About 160 characters around the first of `words` in `text`, when it has every one of them.
fn excerpt(text: &str, words: &[String]) -> Option<String> {
    let folded: Vec<char> = fold(text).chars().collect();
    let hay: String = folded.iter().collect();
    if !words.iter().all(|w| hay.contains(w.as_str())) {
        return None;
    }
    let first = words.first()?;
    let at = hay.find(first.as_str())?;
    let at = hay.get(..at)?.chars().count();
    let start = at.saturating_sub(70);
    let end = (at + first.chars().count() + 90).min(folded.len());
    // Folding keeps one character for each of the original's nearly always, and then the excerpt is cut from the
    // original as written; otherwise it is shown folded.
    let original: Vec<char> = text.chars().collect();
    let from = if original.len() == folded.len() { &original } else { &folded };
    let piece: String = from.get(start..end)?.iter().collect();
    Some(piece.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_letters_match_whichever_case_they_are_written_in() {
        assert_eq!(fold("İSTANBUL Iğdır"), "istanbul iğdir");
        assert!(excerpt("Fatura: İstanbul şubesi, Ekim", &[fold("istanbul"), fold("ekim")]).is_some());
        assert!(excerpt("Fatura: Ankara", &[fold("istanbul")]).is_none());
    }

    #[test]
    fn the_excerpt_is_around_the_word_in_one_line() {
        let text = format!("{}needle\nin the\thay{}", "a ".repeat(100), " b".repeat(100));
        let e = excerpt(&text, &["needle".into()]).unwrap();
        assert!(e.contains("needle in the hay") && e.chars().count() < 170, "{e}");
        assert!(excerpt("Fatura İstanbul", &[fold("istanbul")]).unwrap().contains("İstanbul"), "shown as written");
    }

    #[tokio::test]
    async fn a_folder_file_is_read_only_where_it_was_listed() {
        let dir = tempfile::tempdir().unwrap();
        let bot = dir.path().join("bot");
        std::fs::create_dir_all(bot.join("threads/c1")).unwrap();
        std::fs::write(bot.join("threads/c1/notes.txt"), b"notes").unwrap();
        std::fs::write(dir.path().join("secret.txt"), b"secret").unwrap();
        assert_eq!(folder_bytes(&bot, "threads/c1/notes.txt").await.as_deref(), Some(&b"notes"[..]));
        #[cfg(unix)]
        {
            std::fs::remove_file(bot.join("threads/c1/notes.txt")).unwrap();
            std::os::unix::fs::symlink(dir.path().join("secret.txt"), bot.join("threads/c1/notes.txt")).unwrap();
            assert_eq!(folder_bytes(&bot, "threads/c1/notes.txt").await, None, "a link put in since is not read through");
            std::fs::remove_file(bot.join("threads/c1/notes.txt")).unwrap();
            std::fs::create_dir_all(dir.path().join("elsewhere")).unwrap();
            std::fs::write(dir.path().join("elsewhere/notes.txt"), b"elsewhere").unwrap();
            std::fs::remove_dir(bot.join("threads/c1")).unwrap();
            std::os::unix::fs::symlink(dir.path().join("elsewhere"), bot.join("threads/c1")).unwrap();
            assert_eq!(folder_bytes(&bot, "threads/c1/notes.txt").await, None, "nor a folder made a link");
            assert_eq!(in_folder(&bot, "threads/c1/notes.txt"), None);
        }
    }

    #[test]
    fn only_text_and_pdfs_are_read_inside() {
        assert!(searchable("application/pdf", "a.pdf"));
        assert!(searchable("application/octet-stream", "notes.md"));
        assert!(!searchable("image/png", "scan.png"));
    }
}
