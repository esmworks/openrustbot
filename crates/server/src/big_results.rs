//! A connection's tool answer too long to put in the bot's context whole. A remote MCP server may answer with
//! megabytes (a whole table, a long log, every mail of a search); the agent CLI then fills its context with it, or
//! cuts it without saying so, and the turn goes on without knowing what it missed. Past [`LIMIT`] the text is written
//! whole to a file in the folder where the chat's files are handed to the agent (`mcp-results/<person>/`), and the
//! answer carries its start and the file's path, so the bot reads the rest in parts with its own file tools. The text
//! of resources the answer holds, and structured content the text does not already carry, are measured and moved with
//! it; pictures and other parts that are not text stay in the answer as they are. What a connection answered is its
//! person's: each person's answers are kept apart, left out of the library and of what a rewind takes back, removed
//! with the connection, and kept a week at most.

use crate::App;
use crate::mcp::Caller;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The longest text, in bytes, an answer keeps in itself.
pub const LIMIT: usize = 50 * 1024;
/// What of a long answer stays in it, in bytes.
pub const SHOWN: usize = 4 * 1024;
/// The folder in a bot's folder, also left out by `turn_files` and `library::folder`.
pub const FOLDER: &str = "mcp-results";
/// Files kept in a person's folder; the oldest go first.
const KEPT: usize = 50;
/// How long a file is kept.
const KEEP: std::time::Duration = std::time::Duration::from_secs(7 * 86_400);

/// `result` as the agent gets it: as it came, or with its text in a file when it is longer than [`LIMIT`].
pub async fn spill(app: &App, caller: &Caller, slug: &str, tool: &str, result: Value) -> Value {
    // Cleaned first, so the file a long answer is kept in holds nothing the person cannot see either.
    let result = crate::mcp::without_unseen(result);
    let Some(text) = long_text(&result) else { return result };
    match write(app, caller, slug, tool, &text).await {
        Ok(place) => replaced(result, &text, &place),
        Err(e) => {
            // Without the file the answer goes as it came, which is what the agent got before.
            tracing::warn!(chat = caller.chat, slug, tool, "cannot keep a long tool answer in a file: {e:#}");
            result
        }
    }
}

/// The text a content part carries that goes to the file: a text part's, or an embedded resource's with its address.
fn part_text(part: &Value) -> Option<String> {
    match part.get("type").and_then(Value::as_str)? {
        "text" => part.get("text")?.as_str().map(str::to_owned),
        "resource" => {
            let text = part.pointer("/resource/text")?.as_str()?;
            Some(match part.pointer("/resource/uri").and_then(Value::as_str) {
                Some(uri) => format!("[{uri}]\n{text}"),
                None => text.to_owned(),
            })
        }
        _ => None,
    }
}

/// What of `result` goes to the file, joined, when it is longer than [`LIMIT`]: its text parts, the text of the
/// resources it holds, and its structured content when that is longer than the text. A server that gives both often
/// gives the same data twice, the text for clients without structured content, so it is counted once.
fn long_text(result: &Value) -> Option<String> {
    let parts = result.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut texts: Vec<String> = parts.iter().filter_map(part_text).collect();
    let text_len: usize = texts.iter().map(String::len).sum();
    let structured = result.get("structuredContent").map(|s| serde_json::to_string_pretty(s).unwrap_or_default()).filter(|s| s.len() > text_len);
    let len = text_len + structured.as_ref().map_or(0, String::len);
    if len <= LIMIT {
        return None;
    }
    texts.extend(structured);
    Some(texts.join("\n"))
}

async fn write(app: &App, caller: &Caller, slug: &str, tool: &str, text: &str) -> anyhow::Result<String> {
    use anyhow::Context;
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    let (home, working) = crate::project_dir::attachments_home(&app.config.data_dir, &chat);
    // A bot's folder may be shared by everyone who uses the bot, and a connection is its person's: each person's
    // answers go in a folder of their own, as the files they send do (`files::copy_for_agent`).
    let rel_dir = PathBuf::from(FOLDER).join(plain(&caller.person));
    let dir = home.join(&rel_dir);
    tokio::fs::create_dir_all(&dir).await?;
    let name = format!("{}.{}.{}.{}.txt", plain(slug), plain(tool), crate::now_ms(), crate::new_id());
    let rel = rel_dir.join(&name);
    tokio::fs::write(home.join(&rel), text).await?;
    prune(&dir, &name).await;
    remove_loose(&home.join(FOLDER)).await;
    // Said from the working folder when the agent works there, as the files handed to it are (`files::hand_to_agent`),
    // and by the full path too: a command may run in another folder, and behind the walls a search from the root does
    // not come through the data folder, which cannot be listed.
    let full = std::path::absolute(home.join(&rel))?;
    Ok(if working { format!("{} in your working folder, by its full path {}", rel.display(), full.display()) } else { full.display().to_string() })
}

/// A name's letters, digits, dashes and underscores, so a server's tool name cannot lead out of the folder. A dot is
/// never kept, so it parts the pieces of a file's name without doubt.
fn plain(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(60).collect();
    if kept.is_empty() { "tool".into() } else { kept }
}

/// Removes the files older than [`KEEP`], then the oldest past [`KEPT`], so a bot that reads large answers all day
/// does not fill the disk; never `written`, the file just written, which the answer points to.
async fn prune(dir: &Path, written: &str) {
    let Ok(mut read) = tokio::fs::read_dir(dir).await else { return };
    let mut files = vec![];
    while let Ok(Some(entry)) = read.next_entry().await {
        if entry.file_name() == written {
            continue;
        }
        if let Ok(meta) = entry.metadata().await
            && meta.is_file()
        {
            let modified = meta.modified().ok();
            if modified.and_then(|m| m.elapsed().ok()).is_some_and(|age| age > KEEP) {
                let _ = tokio::fs::remove_file(entry.path()).await;
            } else {
                files.push((modified, entry.path()));
            }
        }
    }
    // The file just written is one of those kept.
    let too_many = (files.len() + 1).saturating_sub(KEPT);
    files.sort();
    for (_, path) in files.iter().take(too_many) {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// Removes the files written straight into the folder, before each person's answers had a folder of their own.
async fn remove_loose(dir: &Path) {
    let Ok(mut read) = tokio::fs::read_dir(dir).await else { return };
    while let Ok(Some(entry)) = read.next_entry().await {
        if entry.file_type().await.is_ok_and(|t| t.is_file()) {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

/// Removes what connection `slug` of `person` answered, from every bot's and group chat's folder: the connection is
/// gone.
pub async fn forget(app: &App, person: &str, slug: &str) {
    for folders in ["workspaces", "group-workspaces"] {
        let Ok(mut read) = tokio::fs::read_dir(app.config.data_dir.join(folders)).await else { continue };
        while let Ok(Some(folder)) = read.next_entry().await {
            forget_in(&folder.path(), person, slug).await;
        }
    }
}

/// Removes what connection `slug` of `person` answered in the group chat, to which it is no longer open.
pub(crate) async fn forget_in_group(app: &App, chat: &str, person: &str, slug: &str) {
    forget_in(&crate::project_dir::group_dir(&app.config.data_dir, chat), person, slug).await;
}

async fn forget_in(folder: &Path, person: &str, slug: &str) {
    let prefix = format!("{}.", plain(slug));
    let Ok(mut read) = tokio::fs::read_dir(folder.join(FOLDER).join(plain(person))).await else { return };
    while let Ok(Some(entry)) = read.next_entry().await {
        if entry.file_name().to_str().is_some_and(|n| n.starts_with(&prefix)) {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

/// `result` with its text parts replaced by the start of `text` and `place`, where the whole is; its other parts kept.
fn replaced(mut result: Value, text: &str, place: &str) -> Value {
    let start: String = text.char_indices().take_while(|(i, c)| i + c.len_utf8() <= SHOWN).map(|(_, c)| c).collect();
    let note = format!(
        "{start}\n\n[The answer is {} KB, too long to give here whole: this is its start. All of it is in the file {place}. Read it in parts with your file tools (search it, or read a range of lines), not whole.]",
        text.len().div_ceil(1024)
    );
    let mut parts: Vec<Value> = result.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
    parts.retain(|p| part_text(p).is_none());
    parts.insert(0, json!({ "type": "text", "text": note }));
    if let Some(obj) = result.as_object_mut() {
        obj.insert("content".into(), Value::Array(parts));
        // The same data again, as JSON, would bring back what the file holds.
        obj.remove("structuredContent");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_answer_is_left_as_it_is() {
        let short = json!({ "content": [{ "type": "text", "text": "a".repeat(LIMIT) }] });
        assert!(long_text(&short).is_none());
        let long = json!({ "content": [{ "type": "text", "text": "a".repeat(LIMIT) }, { "type": "text", "text": "b" }] });
        assert_eq!(long_text(&long).map(|t| t.len()), Some(LIMIT + 2));
    }

    #[test]
    fn a_long_answer_keeps_its_start_its_pictures_and_where_the_rest_is() {
        let text = "ğ".repeat(LIMIT);
        let result = json!({
            "content": [{ "type": "text", "text": text }, { "type": "image", "data": "AAAA", "mimeType": "image/png" }],
            "structuredContent": { "rows": [1, 2, 3] },
        });
        let out = replaced(result, &text, "/bots/b/mcp-results/x.txt");
        let parts = out["content"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        let said = parts[0]["text"].as_str().unwrap();
        assert!(said.starts_with("ğğ") && said.contains("/bots/b/mcp-results/x.txt") && said.contains("100 KB"), "{said}");
        assert!(said.len() < SHOWN + 400);
        assert_eq!(parts[1]["type"], "image");
        assert!(out.get("structuredContent").is_none());
    }

    #[test]
    fn resources_and_structured_content_count_and_go_to_the_file() {
        let resource = json!({ "content": [
            { "type": "text", "text": "a log:" },
            { "type": "resource", "resource": { "uri": "file:///log", "text": "l".repeat(LIMIT) } },
        ] });
        let text = long_text(&resource).unwrap();
        assert!(text.starts_with("a log:\n[file:///log]\nlll"), "{text:.40}");
        let out = replaced(resource, &text, "x.txt");
        assert_eq!(out["content"].as_array().unwrap().len(), 1, "the resource's text went to the file");

        let rows: Vec<u32> = (0..20_000).collect();
        let structured = json!({ "content": [{ "type": "text", "text": "20000 rows" }], "structuredContent": { "rows": rows } });
        let text = long_text(&structured).unwrap();
        assert!(text.starts_with("20000 rows\n{"), "the rows are in the file");
        // The same data as text and as structure is counted once.
        let twice = json!({ "content": [{ "type": "text", "text": "x".repeat(LIMIT / 2 + 100) }], "structuredContent": { "x": "x".repeat(LIMIT / 2) } });
        assert!(long_text(&twice).is_none());
    }

    #[tokio::test]
    async fn pruning_drops_old_and_extra_files_but_never_the_one_just_written() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..KEPT + 3 {
            std::fs::write(dir.path().join(format!("s.t.{i:03}.x.txt")), "a").unwrap();
        }
        let old = dir.path().join("s.t.old.x.txt");
        std::fs::write(&old, "a").unwrap();
        let week_ago = std::time::SystemTime::now() - KEEP - std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(week_ago).unwrap();
        prune(dir.path(), "s.t.000.x.txt").await;
        assert!(!old.exists(), "older than a week");
        assert!(dir.path().join("s.t.000.x.txt").exists(), "the file just written stays");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), KEPT);
    }

    #[test]
    fn a_tool_name_cannot_lead_out_of_the_folder() {
        assert_eq!(plain("../../etc/passwd"), "etcpasswd");
        assert_eq!(plain("..."), "tool");
        assert_eq!(plain("search_rows"), "search_rows");
    }
}
