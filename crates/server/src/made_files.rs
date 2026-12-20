//! Files a bot's tools make (a picture, a video, a deck of slides): kept in the bot's folder for it to work on, and
//! shown to the person in the chat as the bot's file. The bot's folder is shared by everyone who uses the bot, so what
//! is made for one person goes in their own part of it, beside the files they sent (`attachments/<person>/made`),
//! which no one else's library lists.

use crate::App;
use crate::mcp::Caller;
use anyhow::{Context, bail};

/// `2026-12-09-153045` (UTC): a name that sorts by when the thing was made.
pub fn stamp() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M%S").to_string()
}

/// Keeps `data` in the person's part of the bot's folder, for the bot to work on, and shows it in the chat as the
/// bot's file. The copy is written first: what was paid for is kept even when it is too large for a chat. Gives the
/// name it was shown under, if it was, and the copy's full path: a bot working in a project folder reaches its own
/// folder by that.
pub async fn hand_over(app: &App, caller: &Caller, name: &str, mime: &str, data: axum::body::Bytes) -> anyhow::Result<(Option<String>, String)> {
    // Made as real folders, and the file made new: a link the agent put on the way is not written through.
    let home = crate::project_dir::bot_dir(&app.config.data_dir, &caller.bot);
    let dir = crate::files::real_folder(&home, &["attachments", &caller.person, "made"]).await?;
    let name = &free_name(&dir, name);
    let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(name)).await?;
    tokio::io::AsyncWriteExt::write_all(&mut file, &data).await?;
    let rel = dir.join(name).display().to_string();
    let info = match crate::files::save(app, &caller.person, name, Some(mime), axum::body::Body::from(data)).await {
        Ok(i) => i,
        // Kept in the folder, though not shown in the chat.
        Err(crate::files::Refused::TooLarge | crate::files::Refused::Empty | crate::files::Refused::DayFull) => return Ok((None, rel)),
        Err(crate::files::Refused::BadName) => bail!("The file could not be named."),
        Err(crate::files::Refused::Other(e)) => return Err(e),
    };
    let (_, bot) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    app.hub.add_bot_file(&caller.chat, &bot, &info).await?;
    Ok((Some(info.name), rel))
}

/// `name`, or `name-2`, `name-3`… before its extension when the folder has one by that name: two things made in the
/// same second must not overwrite each other.
fn free_name(dir: &std::path::Path, name: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    let mut candidate = name.to_owned();
    let mut n = 2;
    while dir.join(&candidate).symlink_metadata().is_ok() {
        candidate = format!("{stem}-{n}{ext}");
        n += 1;
    }
    candidate
}

/// What the bot is told of a file it made: `what` says what and how ("the picture with openai").
pub fn handed(what: &str, shown: Option<String>, path: &str) -> String {
    match shown {
        Some(name) => format!("Made {what} and showed it in the chat as {name}; a copy is at {path} for you to work on."),
        None if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) => format!("Made {what}, but it is empty, so it was not shown; it is at {path}."),
        None => format!(
            "Made {what}, but it is larger than a chat holds ({} MB), so it was not shown; it is at {path}.",
            crate::files::MAX_BYTES >> 20
        ),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_second_file_by_the_same_name_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(super::free_name(dir.path(), "picture-1.png"), "picture-1.png");
        std::fs::write(dir.path().join("picture-1.png"), b"").unwrap();
        assert_eq!(super::free_name(dir.path(), "picture-1.png"), "picture-1-2.png");
    }
}
