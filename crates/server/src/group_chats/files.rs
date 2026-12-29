//! Files people send in a group chat. They are copied where the session that is told of them reads: the chat's folder,
//! or, at a desk, the folder the desks share. Both belong to the chat, so its bots read one copy and it goes with the
//! chat. The copy is made as a bot is told of the file, since only then is it known where that bot works. Someone who
//! joins later opens what people sent before, as they read the messages it came with.
//!
//! Only what people sent is handed over. A file a bot sent came from its desk and may be the owner's alone.

use super::telling::{Session, told};
use super::words_of;
use crate::App;
use engine::pictures::FILES_HEADER;
use protocol::{Author, ChatMessage, FileInfo, Part};
use std::path::PathBuf;

/// The files of one message as a session reads them.
#[derive(Default)]
pub(super) struct Handed {
    /// `<path> (<type>, <size> bytes)` of each.
    there: Vec<String>,
    /// The names of those that could not be handed over.
    missing: Vec<String>,
}

impl Handed {
    /// The files as they go after the message a bot answers: under the header its pictures are read by. Not to be
    /// passed through `pictures::defused`, which turns that header aside.
    pub(super) fn listed(&self, session: Session) -> String {
        let mut out = String::new();
        if !self.there.is_empty() {
            let place = if matches!(session, Session::Seat) { ", in your working folder" } else { "" };
            out = format!("\n\n{FILES_HEADER}{place}:\n{}", self.there.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n"));
        }
        if !self.missing.is_empty() {
            out.push_str(&format!("\n\n{}", self.unread()));
        }
        out
    }

    /// The files within the words of a message told of in passing: where they are, without their pictures given again.
    fn named(&self) -> Vec<String> {
        let there = self.there.iter().map(|f| format!("[file: {f}]"));
        there.chain((!self.missing.is_empty()).then(|| self.unread())).collect()
    }

    fn unread(&self) -> String {
        format!("[sent too, but it cannot be read: {}]", self.missing.join(", "))
    }
}

/// Copies the files a person sent with `m` where `session` of the chat `room` reads them.
pub(super) async fn hand(app: &App, room: &str, m: &ChatMessage, session: Session) -> Handed {
    let mut out = Handed::default();
    let Author::Person { id: sender, .. } = &m.author else { return out };
    let data = &app.config.data_dir;
    let (home, working) = match session {
        Session::Seat => (crate::project_dir::group_dir(data, room), true),
        Session::Desk { .. } => (crate::project_dir::desks_dir(data, room), false),
    };
    for part in &m.parts {
        let Part::File { id, name, .. } = part else { continue };
        let copied = async {
            let Some(file) = crate::files::get(app, sender, id).await? else { anyhow::bail!("it is gone") };
            let paths = crate::files::copy_for_agent(&home, sender, std::slice::from_ref(&file)).await?;
            anyhow::Ok(paths.into_iter().next().map(|path| (path, file.0)))
        };
        match copied.await {
            Ok(Some((path, info))) => {
                let path = if working { path } else { home.join(path) };
                out.there.push(format!("{} ({}, {} bytes)", path.display(), info.mime, info.size));
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!(chat = room, file = id, "cannot hand a file to a group chat's bot: {e:#}");
                out.missing.push(name.clone());
            }
        }
    }
    out
}

/// A message as a session is told of it in passing: its words, and where the files sent with it are, so a bot asked
/// about them later opens them. Empty when it holds neither.
pub(super) async fn in_passing(app: &App, room: &str, m: &ChatMessage, session: Session) -> String {
    let words = told(&words_of(&m.parts));
    let files = hand(app, room, m, session).await.named();
    std::iter::once(words).filter(|w| !w.is_empty()).chain(files).collect::<Vec<_>>().join("\n")
}

/// What a line that stands for the message shows: its words, or the names of its files when it has none.
pub(super) fn shown(m: &ChatMessage) -> String {
    let words = words_of(&m.parts);
    if !words.trim().is_empty() {
        return words;
    }
    m.parts.iter().filter_map(|p| if let Part::File { name, .. } = p { Some(name.as_str()) } else { None }).collect::<Vec<_>>().join(", ")
}

/// The files as the message that carries them keeps them.
pub(super) fn infos(files: &[(FileInfo, PathBuf)]) -> Vec<FileInfo> {
    files.iter().map(|(info, _)| info.clone()).collect()
}
