//! Removing what the CLI keeps of a session once its chat is deleted. Where no walls give each chat a folder of its own
//! ([`super::home`]) the records lie in the CLI's own config folder, beside those of the person's own sessions, so they
//! are found by the session's id, which this server made up, and nothing else there is touched.

use super::ClaudeConfig;
use std::io;
use std::path::{Path, PathBuf};

/// Removes the sessions' records: what was said, the long results beside it, the copies kept of files it changed. The
/// notes on a working folder stay, as its other chats read them.
pub fn sessions(config: &ClaudeConfig, ids: &[String]) -> io::Result<()> {
    let ids: Vec<&str> = ids.iter().map(String::as_str).filter(|id| is_id(id)).collect();
    let Some(base) = super::home::base(config).filter(|_| !ids.is_empty()) else { return Ok(()) };
    let mut gone: Vec<PathBuf> = ids.iter().flat_map(|id| ["file-history", "session-env"].map(|kept| base.join(kept).join(id))).collect();
    // By the id in every folder's records rather than by the chat's folder: its bot may have worked in another before.
    match std::fs::read_dir(base.join("projects")) {
        Ok(folders) => {
            for folder in folders.flatten() {
                gone.extend(ids.iter().flat_map(|id| [folder.path().join(id), folder.path().join(format!("{id}.jsonl"))]));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    remove_all(&gone)
}

/// Removes everything kept on the working folder `workdir`, its notes too: a bot's own folder, which goes with it. To be
/// called while the folder is still there, as links in its path are followed.
pub fn folder(config: &ClaudeConfig, workdir: &Path) -> io::Result<()> {
    let Some(base) = super::home::base(config) else { return Ok(()) };
    remove_all(&[super::settings::records_of(&base, workdir)])
}

/// Whether `id` is a session's as this server makes them, so that no other text becomes part of a path.
fn is_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Removes each of `paths` that is there; one that cannot be removed does not keep the others, and is told at the end.
fn remove_all(paths: &[PathBuf]) -> io::Result<()> {
    let mut failed = None;
    for path in paths {
        let removed = match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
            Ok(_) => std::fs::remove_file(path),
            Err(e) => Err(e),
        };
        if let Err(e) = removed
            && e.kind() != io::ErrorKind::NotFound
        {
            failed = Some(e);
        }
    }
    failed.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GONE: &str = "11111111-1111-4111-8111-111111111111";
    const OTHER: &str = "22222222-2222-4222-8222-222222222222";

    fn config(dir: &Path) -> ClaudeConfig {
        ClaudeConfig { bin: "claude".into(), model: None, config_dir: Some(dir.to_path_buf()), scrub_env: false, transcript: None, sandbox: None }
    }

    fn write(path: PathBuf) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        path
    }

    #[test]
    fn a_deleted_chats_session_goes_from_every_folder_and_nothing_else_does() {
        let dir = tempfile::tempdir().unwrap();
        let config = config(dir.path());
        sessions(&config, &[GONE.into()]).unwrap();
        let at = |rel: String| write(dir.path().join(rel));
        let gone = [
            at(format!("projects/-old-project/{GONE}.jsonl")),
            at(format!("projects/-bot/{GONE}.jsonl")),
            at(format!("projects/-bot/{GONE}/tool-results/a.txt")),
            at(format!("file-history/{GONE}/a@v1")),
        ];
        let kept = [at(format!("projects/-bot/{OTHER}.jsonl")), at("projects/-bot/memory/MEMORY.md".into()), at(format!("file-history/{OTHER}/a@v1")), at("settings.json".into())];
        // No id at all, or one that would lead elsewhere, removes nothing.
        sessions(&config, &[String::new(), "..".into(), "../../settings".into()]).unwrap();
        assert!(gone.iter().chain(&kept).all(|p| p.exists()));
        sessions(&config, &[GONE.into()]).unwrap();
        assert!(gone.iter().all(|p| !p.exists()) && kept.iter().all(|p| p.exists()));
    }

    #[test]
    fn a_deleted_bots_folder_takes_its_records_and_notes_along() {
        let (dir, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let config = config(dir.path());
        let own = write(super::super::settings::records_of(dir.path(), work.path()).join("memory/MEMORY.md"));
        let other = write(dir.path().join("projects/-other/memory/MEMORY.md"));
        folder(&config, work.path()).unwrap();
        assert!(!own.exists() && other.exists());
    }
}
