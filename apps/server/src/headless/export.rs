//! The files a bot made in a chat, written into a folder of the script's: those it sent there, and those in the chat's
//! own folder. Names come from the bot, so none leaves the folder, hides itself in it or takes another file's place.

use super::Server;
use anyhow::{Context, bail};
use protocol::{LibraryItem, LibraryKind};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Copies attempted under other numbers before a name is given up.
const COPIES: usize = 1000;

/// Writes the files `bot` made in `chat` since `since` (Unix milliseconds) into `out`, and says where each went.
pub(super) async fn files(server: &mut Server, bot: &str, chat: &str, since: i64, out: &Path) -> anyhow::Result<Vec<String>> {
    let library = server.patiently(async |api| api.library(bot).await).await?;
    let mut written = vec![];
    for item in library.items.iter().filter(|i| i.chat.as_deref() == Some(chat) && i.at >= since) {
        let Some((names, folder)) = place(item, chat) else { continue };
        let Some(id) = item.file.as_ref().map(|f| f.id.as_str()) else { continue };
        let bytes = server.patiently(async |api| if folder { api.library_file(bot, id).await } else { api.download(id).await }).await?;
        written.push(write(out, &names, &bytes)?.display().to_string());
    }
    Ok(written)
}

/// The folders and the name an entry is written under, and whether it is in the bot's folder; none for what is no file
/// of the bot's.
fn place(item: &LibraryItem, chat: &str) -> Option<(Vec<String>, bool)> {
    match item.kind {
        LibraryKind::File if item.by_bot => Some((vec![name(&item.name)], false)),
        LibraryKind::Folder => {
            let path = &item.file.as_ref()?.id;
            let within = path.strip_prefix("threads/").and_then(|p| p.strip_prefix(chat)).and_then(|p| p.strip_prefix('/')).unwrap_or(path);
            Some((within.split('/').map(name).collect(), true))
        }
        _ => None,
    }
}

/// One part of a path as any system takes it: no way up or out, no hidden file, no name Windows keeps for a device.
fn name(given: &str) -> String {
    let plain: String = given.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let plain = plain.trim().trim_end_matches(['.', ' ']);
    let stem = plain.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    match plain.strip_prefix('.') {
        Some(rest) => format!("_{rest}"),
        None if plain.is_empty() || device => format!("_{plain}"),
        None => plain.to_owned(),
    }
}

/// Writes `bytes` under `out`; a file that is there already stays, and the new one takes a number unless it is the same.
fn write(out: &Path, names: &[String], bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let (last, folders) = names.split_last().context("a file with no name")?;
    let mut dir = out.to_path_buf();
    for folder in folders {
        dir.push(folder);
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e).with_context(|| format!("cannot make {}", dir.display())),
            _ => {}
        }
        // A link there could lead anywhere.
        if !std::fs::symlink_metadata(&dir)?.is_dir() {
            bail!("{} is not a folder", dir.display());
        }
    }
    let (stem, ext) = match last.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (last.as_str(), String::new()),
    };
    for n in 1..=COPIES {
        let path = dir.join(if n == 1 { last.clone() } else { format!("{stem} ({n}){ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes).with_context(|| format!("cannot write {}", path.display()))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::fs::symlink_metadata(&path)?.is_file() && std::fs::read(&path).is_ok_and(|have| have == bytes) {
                    return Ok(path);
                }
            }
            Err(e) => return Err(e).with_context(|| format!("cannot write {}", path.display())),
        }
    }
    bail!("{} holds too many files called {last}", dir.display())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_s_name_for_a_file_never_leads_out_of_the_folder_or_hides_in_it() {
        for (given, kept) in [
            ("report.pdf", "report.pdf"),
            ("..", "_"),
            ("", "_"),
            (".bashrc", "_bashrc"),
            ("a/b\\c:d", "a_b_c_d"),
            ("nul.txt", "_nul.txt"),
            ("Özet .", "Özet"),
        ] {
            let name = name(given);
            assert!(name == kept || given == ".." && !name.contains(".."), "{given:?} became {name:?}");
        }
    }

    #[test]
    fn a_file_that_is_there_keeps_its_place_and_the_same_one_is_not_written_twice() {
        let dir = tempfile::tempdir().unwrap();
        let at = |s: &str| vec!["out".to_owned(), s.to_owned()];
        let first = write(dir.path(), &at("a.txt"), b"1").unwrap();
        assert_eq!(write(dir.path(), &at("a.txt"), b"1").unwrap(), first);
        let second = write(dir.path(), &at("a.txt"), b"2").unwrap();
        assert_eq!(second, dir.path().join("out").join("a (2).txt"));
        assert_eq!(std::fs::read(first).unwrap(), b"1");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_folder_is_not_followed_out_of_it() {
        let (dir, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("out")).unwrap();
        assert!(write(dir.path(), &["out".to_owned(), "a.txt".to_owned()], b"1").is_err());
        std::os::unix::fs::symlink(elsewhere.path().join("b.txt"), dir.path().join("b.txt")).unwrap();
        assert_eq!(write(dir.path(), &["b.txt".to_owned()], b"1").unwrap(), dir.path().join("b (2).txt"));
        assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }
}
