//! Follow-ups that wait for something instead of a time: a page that changes or comes to hold some words, a file that
//! appears in the bot's folder (a build's output, an export), or someone's mail to the person (`awaited_mail`). The
//! server looks every so often with no AI, so the waiting costs nothing, and wakes the bot once in its chat when it
//! sees it; at the follow-up's time it gives up and wakes the bot to say so. What is looked at is read as the
//! routines' checks read it: a page through the server's fetch with its guards, a file only inside the folder the bot
//! works in, in the chat it was set in.
//!
//! What was seen is not put in the bot's words: a page is someone else's text, which may be written to steer the
//! bot, and the server reads a file as itself, not with the bot's walls. The bot is told only that it was seen, and
//! reads it with its own tools, as it would in any turn.

use crate::App;
use protocol::{FollowUpWatch, WatchKind};
use std::time::Duration;

/// The shortest and longest time between two looks, and the one when none is given.
pub const EVERY_MIN: u32 = 5;
pub const EVERY_MAX: u32 = 24 * 60;
pub const EVERY_DEFAULT: u32 = 15;
/// How long a watch waits when no end is given, and at most.
pub const WAIT_DEFAULT_MS: i64 = 7 * 86_400_000;
pub const WAIT_MAX_MS: i64 = 30 * 86_400_000;
/// Watches one person may have open, since each reads a page or a file again and again.
pub const OPEN_MAX: i64 = 20;
/// The longest a look may take.
pub const LOOK: Duration = Duration::from_secs(30);
/// Characters of the words a page must hold.
const HOLDS_MAX: usize = 500;

/// What a look found.
#[derive(Debug, PartialEq)]
pub enum Look {
    /// What the bot waited for is there: a line saying what was seen, in the server's words.
    Seen(String),
    /// Not yet. For a page watched for any change, its fingerprint to compare the next looks with.
    NotYet(Option<String>),
    /// It could not be read, and why; the next look tries again.
    Unread(String),
}

/// The watch a bot asked for, checked: the page an http(s) address, the file a path inside the bot's folder, the
/// words not too long, the pace within bounds. The reason it is refused is for the bot.
pub fn checked(kind: &str, target: &str, holds: Option<&str>, every_minutes: Option<u64>) -> Result<FollowUpWatch, String> {
    let target = target.trim();
    let kind = match kind {
        "page" => {
            if !url::Url::parse(target).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
                return Err(format!("page is an http(s) address, not {target}"));
            }
            WatchKind::Page
        }
        "file" => {
            if !matches!(crate::routine_checks::checked_file(Some(target)), Some(Some(_))) {
                return Err(format!("file is a path inside your folder, relative and without .., not {target}"));
            }
            WatchKind::File
        }
        "mail" => WatchKind::Mail,
        other => return Err(format!("a follow-up watches a page, a file or mail, not {other}")),
    };
    let who = if kind == WatchKind::Mail { crate::awaited_mail::who(target).ok_or("mail is the name or the address of who writes it")? } else { target.to_owned() };
    let holds = holds.map(str::trim).filter(|h| !h.is_empty()).map(str::to_owned);
    if holds.is_some() && kind == WatchKind::Mail {
        return Err("holds is for a page; you read the mail yourself once woken".into());
    }
    if holds.is_some() && kind == WatchKind::File {
        return Err("holds is for a page; a file is watched until it is there, and you read it yourself once woken".into());
    }
    if holds.as_ref().is_some_and(|h| h.chars().count() > HOLDS_MAX) {
        return Err(format!("holds is at most {HOLDS_MAX} characters"));
    }
    let every = every_minutes.unwrap_or(if kind == WatchKind::Mail { crate::awaited_mail::EVERY_DEFAULT } else { EVERY_DEFAULT }.into());
    if !(u64::from(EVERY_MIN)..=u64::from(EVERY_MAX)).contains(&every) {
        return Err(format!("every_minutes is from {EVERY_MIN} to {EVERY_MAX}"));
    }
    let since = (kind == WatchKind::Mail).then(crate::now_ms);
    Ok(FollowUpWatch { kind, target: who, holds, every_minutes: every as u32, checked_at: None, trouble: None, since })
}

/// Looks once at what `bot` of `owner` waits for, set in `chat`. `before` is the page's first fingerprint, for a page
/// watched for any change.
pub async fn look(app: &App, owner: &str, bot: &str, chat: &str, w: &FollowUpWatch, before: Option<String>) -> Look {
    let read = match w.kind {
        WatchKind::Page => match tokio::time::timeout(LOOK, crate::fetch::read(app, owner, &w.target)).await {
            Ok(read) => read,
            Err(_) => Err(format!("It did not answer within {} seconds.", LOOK.as_secs())),
        },
        WatchKind::File => {
            // "Your folder" is where the bot works in that chat: its project's when it has one, else its own.
            let root = match app.hub.chat(chat).await {
                Ok(Some(row)) => crate::project_dir::place(&app.config.data_dir, &row).workdir,
                _ => crate::project_dir::bot_dir(&app.config.data_dir, bot),
            };
            let path = w.target.clone();
            return match tokio::task::spawn_blocking(move || file_there(&root, &path)).await {
                Ok(Ok(true)) => Look::Seen(format!("The file {} is there.", w.target)),
                Ok(Ok(false)) => Look::NotYet(None),
                Ok(Err(why)) => Look::Unread(why),
                Err(e) => Look::Unread(format!("{e}")),
            };
        }
        WatchKind::Mail => {
            let came = crate::awaited_mail::came(app, owner, bot, chat, &w.target, w.since.unwrap_or_else(crate::now_ms));
            return match tokio::time::timeout(LOOK, came).await {
                Ok(Ok(true)) => Look::Seen(format!("A new mail from {} came.", w.target)),
                Ok(Ok(false)) => Look::NotYet(None),
                Ok(Err(why)) => Look::Unread(why),
                Err(_) => Look::Unread(format!("The mailbox did not answer within {} seconds.", LOOK.as_secs())),
            };
        }
        WatchKind::Unknown => Err("This follow-up watches something this server does not know.".into()),
    };
    match read {
        Ok(text) => judge(w, &text, before),
        Err(why) => Look::Unread(why),
    }
}

/// Whether a file is there and not empty, inside the folder; an error when it leads out of the folder. Only its
/// size is looked at, never its words.
fn file_there(root: &std::path::Path, path: &str) -> Result<bool, String> {
    match crate::routine_checks::file_holds_back(root, path) {
        Some(why) if why.contains("outside") => Err(why),
        Some(_) => Ok(false),
        None => Ok(true),
    }
}

/// Whether what was read is what the bot waits for.
fn judge(w: &FollowUpWatch, text: &str, before: Option<String>) -> Look {
    if let Some(holds) = &w.holds {
        return if crate::routine_filter::page_holds(text, holds) {
            Look::Seen("The page now holds what you waited for.".into())
        } else {
            Look::NotYet(None)
        };
    }
    let hash = crate::fetch::fingerprint(text);
    match before {
        Some(was) if was == hash => Look::NotYet(None),
        Some(was) if crate::fetch::read_alike(&was) => Look::Seen("The page changed since it was first looked at.".into()),
        // The first look, or one of a page read another way, is what later ones are compared with.
        _ => Look::NotYet(Some(hash)),
    }
}

/// What the bot is told when it is woken: what it waited for was seen, with what was read.
pub fn seen_prompt(note: &str, w: &FollowUpWatch, set_at: &str, found: &str) -> String {
    format!(
        "A follow-up you set for yourself on {set_at} has come up: what it waited for was seen.\n\n\
         Follow-up: {note}\n\
         It watched: {}\n\
         {found}\n\n\
         Read it yourself to see what it says now, then tell the person briefly what happened and what they need to \
         know or do. \
         Change or send nothing without asking the person. Nobody is waiting in this chat, so ask no questions with a \
         card; put any question in your reply.",
        describe(w),
        note = note.replace('\n', " "),
    )
}

/// What the bot is told when it gave up waiting.
pub fn gave_up_prompt(note: &str, w: &FollowUpWatch, set_at: &str) -> String {
    let trouble = w.trouble.as_deref().map(|t| format!("\nThe last look could not read it: {t}")).unwrap_or_default();
    format!(
        "A follow-up you set for yourself on {set_at} has reached its end without seeing what it waited for.\n\n\
         Follow-up: {note}\n\
         It watched: {}{trouble}\n\n\
         Look once yourself if it helps, then tell the person briefly that it did not happen yet and what they might \
         do. Change or send nothing without asking the person. Nobody is waiting in this chat, so ask no questions \
         with a card; put any question in your reply.",
        describe(w),
        note = note.replace('\n', " "),
    )
}

/// The watch in a line, for the bot.
pub fn describe(w: &FollowUpWatch) -> String {
    let what = match w.kind {
        WatchKind::Page => format!("the page {}", w.target),
        WatchKind::File => format!("the file {} in your folder", w.target),
        WatchKind::Mail => return format!("the person's mail, until {} writes", w.target),
        WatchKind::Unknown => w.target.clone(),
    };
    match (&w.holds, w.kind) {
        (Some(h), WatchKind::Page) => format!("{what}, until it holds: {}", h.replace('\n', "; ")),
        (None, WatchKind::Page) => format!("{what}, until it changes"),
        (_, _) => format!("{what}, until it is there"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(holds: Option<&str>) -> FollowUpWatch {
        checked("page", "https://example.com/order/7", holds, None).unwrap()
    }

    #[test]
    fn a_watch_is_checked_before_it_is_kept() {
        assert_eq!(page(None).every_minutes, EVERY_DEFAULT);
        assert!(checked("page", "file:///etc/passwd", None, None).is_err());
        assert!(checked("file", "../other/out.csv", None, None).is_err());
        assert!(checked("file", "/tmp/out.csv", None, None).is_err());
        assert_eq!(checked("file", "build/out.csv", Some("  "), Some(60)).unwrap().holds, None);
        assert!(checked("file", "build/out.csv", Some("DONE"), None).is_err(), "a file's words are not read");
        assert!(checked("page", "https://example.com", None, Some(1)).is_err());
        assert!(checked("command", "make", None, None).is_err());
        let mail = checked("mail", "Ada Lovelace", None, None).unwrap();
        assert_eq!((mail.every_minutes, mail.since.is_some()), (crate::awaited_mail::EVERY_DEFAULT, true), "asked often, and only for what comes from now on");
        assert!(checked("mail", "\"", None, None).is_err());
        assert!(checked("mail", "ada@x.io", Some("yes"), None).is_err(), "its words are not read here");
    }

    #[test]
    fn a_page_watched_for_change_is_seen_only_once_it_changed() {
        let w = page(None);
        let Look::NotYet(Some(first)) = judge(&w, "Order 7: packing.", None) else { panic!("the first look keeps the page") };
        assert_eq!(judge(&w, "Order 7: packing.", Some(first.clone())), Look::NotYet(None));
        let Look::Seen(found) = judge(&w, "Order 7: shipped.", Some(first)) else { panic!("a change is seen") };
        assert!(!found.contains("shipped"), "the page's words are not handed to the bot: {found}");
        // A fingerprint of the page read the way it was before is a first look again, not a change.
        let old = "0".repeat(64);
        let Look::NotYet(Some(again)) = judge(&w, "Order 7: shipped.", Some(old)) else { panic!("an old fingerprint is looked at again") };
        assert!(crate::fetch::read_alike(&again));
    }

    #[test]
    fn a_page_watched_for_words_is_seen_when_it_holds_them() {
        let w = page(Some("Shipped"));
        assert_eq!(judge(&w, "Order 7: packing.", None), Look::NotYet(None));
        assert!(matches!(judge(&w, "Order 7: shipped.", None), Look::Seen(_)));
        let json = page(Some("status=done"));
        assert!(matches!(judge(&json, r#"{"status":"done"}"#, None), Look::Seen(_)));
        assert_eq!(judge(&json, r#"{"status":"running"}"#, None), Look::NotYet(None));
    }

    #[test]
    fn a_file_is_seen_once_it_is_there_and_not_empty_and_only_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("bot");
        std::fs::create_dir(&root).unwrap();
        assert_eq!(file_there(&root, "out/report.csv"), Ok(false));
        std::fs::create_dir(root.join("out")).unwrap();
        std::fs::write(root.join("out/report.csv"), "").unwrap();
        assert_eq!(file_there(&root, "out/report.csv"), Ok(false));
        std::fs::write(root.join("out/report.csv"), "a,b\n1,2\n").unwrap();
        assert_eq!(file_there(&root, "out/report.csv"), Ok(true));
        // A link out of the folder is not looked through.
        #[cfg(unix)]
        {
            std::fs::write(dir.path().join("secret.txt"), "x").unwrap();
            std::os::unix::fs::symlink(dir.path().join("secret.txt"), root.join("link.txt")).unwrap();
            assert!(file_there(&root, "link.txt").is_err());
        }
    }
}
