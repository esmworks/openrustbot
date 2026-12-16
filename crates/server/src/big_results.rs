//! A connection's tool answer too long to put in the bot's context whole. A remote MCP server may answer with
//! megabytes (a whole table, a long log, every mail of a search); the agent CLI then fills its context with it, or
//! cuts it without saying so, and the turn goes on without knowing what it missed. Past [`LIMIT`] the text is written
//! whole to a file in the folder where the chat's files are handed to the agent (`mcp-results/`), and the answer
//! carries its start and the file's path, so the bot reads the rest in parts with its own file tools. Pictures and
//! other parts that are not text stay in the answer as they are.

use crate::App;
use crate::mcp::Caller;
use serde_json::{Value, json};
use std::path::PathBuf;

/// The longest text, in bytes, an answer keeps in itself.
pub const LIMIT: usize = 50 * 1024;
/// What of a long answer stays in it, in bytes.
pub const SHOWN: usize = 4 * 1024;
const FOLDER: &str = "mcp-results";
/// Files kept in the folder; the oldest go first.
const KEPT: usize = 50;

/// `result` as the agent gets it: as it came, or with its text in a file when it is longer than [`LIMIT`].
pub async fn spill(app: &App, caller: &Caller, slug: &str, tool: &str, result: Value) -> Value {
    // Cleaned first, so the file a long answer is kept in holds nothing the person cannot see either.
    let result = crate::mcp::without_unseen(result);
    let Some(text) = long_text(&result) else { return result };
    match write(app, caller, slug, tool, &text).await {
        Ok(path) => replaced(result, &text, &path),
        Err(e) => {
            // Without the file the answer goes as it came, which is what the agent got before.
            tracing::warn!(chat = caller.chat, slug, tool, "cannot keep a long tool answer in a file: {e:#}");
            result
        }
    }
}

/// The text of `result`'s text parts, joined, when it is longer than [`LIMIT`].
fn long_text(result: &Value) -> Option<String> {
    let parts = result.get("content")?.as_array()?;
    let text: Vec<&str> = parts.iter().filter(|p| p.get("type").and_then(Value::as_str) == Some("text")).filter_map(|p| p.get("text")?.as_str()).collect();
    let len: usize = text.iter().map(|t| t.len()).sum();
    (len > LIMIT).then(|| text.join("\n"))
}

async fn write(app: &App, caller: &Caller, slug: &str, tool: &str, text: &str) -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    let (home, working) = crate::project_dir::attachments_home(&app.config.data_dir, &chat);
    let dir = home.join(FOLDER);
    tokio::fs::create_dir_all(&dir).await?;
    let rel = PathBuf::from(FOLDER).join(format!("{}-{}-{}-{}.txt", plain(slug), plain(tool), crate::now_ms(), crate::new_id()));
    tokio::fs::write(home.join(&rel), text).await?;
    prune(&dir).await;
    // Said as the files handed to the agent are (`files::hand_to_agent`): from its working folder when it works there,
    // which holds wherever that folder is for the agent, as on a computer of its own.
    Ok(if working { rel } else { home.join(rel) })
}

/// A name's letters, digits, dashes and underscores, so a server's tool name cannot lead out of the folder.
fn plain(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(60).collect();
    if kept.is_empty() { "tool".into() } else { kept }
}

/// Removes the oldest files past [`KEPT`], so a bot that reads large answers all day does not fill the disk.
async fn prune(dir: &std::path::Path) {
    let Ok(mut read) = tokio::fs::read_dir(dir).await else { return };
    let mut files = vec![];
    while let Ok(Some(entry)) = read.next_entry().await {
        if let Ok(meta) = entry.metadata().await
            && meta.is_file()
        {
            files.push((meta.modified().ok(), entry.path()));
        }
    }
    if files.len() <= KEPT {
        return;
    }
    files.sort();
    for (_, path) in files.iter().take(files.len() - KEPT) {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// `result` with its text parts replaced by the start of `text` and where the whole is; its other parts kept.
fn replaced(mut result: Value, text: &str, path: &std::path::Path) -> Value {
    let start: String = text.char_indices().take_while(|(i, c)| i + c.len_utf8() <= SHOWN).map(|(_, c)| c).collect();
    let note = format!(
        "{start}\n\n[The answer is {} KB, too long to give here whole: this is its start. All of it is in the file {}. Read it in parts with your file tools (search it, or read a range of lines), not whole.]",
        text.len().div_ceil(1024),
        path.display()
    );
    let mut parts: Vec<Value> = result.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
    parts.retain(|p| p.get("type").and_then(Value::as_str) != Some("text"));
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
        let out = replaced(result, &text, std::path::Path::new("/bots/b/mcp-results/x.txt"));
        let parts = out["content"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        let said = parts[0]["text"].as_str().unwrap();
        assert!(said.starts_with("ğğ") && said.contains("/bots/b/mcp-results/x.txt") && said.contains("100 KB"), "{said}");
        assert!(said.len() < SHOWN + 400);
        assert_eq!(parts[1]["type"], "image");
        assert!(out.get("structuredContent").is_none());
    }

    #[test]
    fn a_tool_name_cannot_lead_out_of_the_folder() {
        assert_eq!(plain("../../etc/passwd"), "etcpasswd");
        assert_eq!(plain("..."), "tool");
        assert_eq!(plain("search_rows"), "search_rows");
    }
}
