//! Skills are Agent Skills folders: a `SKILL.md` with a short header, in the bot's folder under `.claude/skills/`
//! (where Claude Code reads them) and `.agents/skills/` (where codezal does). The server writes both and the CLIs do the
//! rest.

use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// Where the CLIs look, inside a bot's folder.
pub const PLACES: [&str; 2] = [".claude", ".agents"];
pub const DESCRIPTION_MAX: usize = 1024;
pub const BODY_MAX: usize = 100_000;

/// A skill's name as Agent Skills wants it, which is also its folder: lowercase letters and digits joined by
/// hyphens, at most 64.
pub fn folder_name(name: &str) -> Option<String> {
    let mut out = String::new();
    // Turkish dotless ı has no decomposition; read as i, as a person would type it.
    let name = name.replace('ı', "i");
    for c in name.nfkd().filter(|c| c.is_ascii() || c.is_alphanumeric()).flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(64).collect();
    let out = out.trim_end_matches('-').to_owned();
    (!out.is_empty()).then_some(out)
}

/// One line, at most `DESCRIPTION_MAX` characters.
pub fn clean_description(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(DESCRIPTION_MAX).collect()
}

/// Checks what a person or a bot gives for a skill: the name must already be a folder name, the description one
/// short line's worth, the body not empty. Returns the description as it is kept. The one rule for every way a skill
/// comes into a bot's folder, so a proposal cannot hold what a direct write would refuse.
pub fn check(name: &str, description: &str, body: &str) -> Result<String, i18n::Text> {
    use i18n::Key;
    match folder_name(name) {
        Some(folder) if folder == name => {}
        other => return Err(i18n::Text::with(Key::SkillName, [("example", other.unwrap_or_else(|| "weekly-report".into()))])),
    }
    let clean = clean_description(description);
    if clean.is_empty() || description.chars().count() > DESCRIPTION_MAX {
        return Err(Key::SkillDescription.into());
    }
    let body_len = body.trim().chars().count();
    if body_len == 0 || body_len > BODY_MAX {
        return Err(Key::SkillBody.into());
    }
    Ok(clean)
}

/// Whether the bot has a skill with this folder name.
pub fn exists(data_dir: &Path, bot: &str, folder: &str) -> bool {
    path(data_dir, bot, PLACES[0], folder).exists()
}

/// The `SKILL.md` text. JSON strings are YAML double-quoted strings, so nothing in a description breaks the header.
pub fn text(name: &str, description: &str, body: &str) -> String {
    format!(
        "---\nname: {}\ndescription: {}\n---\n\n{}\n",
        serde_json::Value::from(name),
        serde_json::Value::from(description),
        body.trim_end()
    )
}

/// The name, description and body of a `SKILL.md`, also one written by hand.
pub fn parse(text: &str) -> Option<(String, String, String)> {
    // An editor on Windows may start the file with a byte-order mark, which would hide the header.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n"))?;
    let end = rest.find("\n---")?;
    let (header, after) = rest.split_at(end);
    let body = after.trim_start_matches("\n---").trim_start_matches(['\r', '\n']).trim_end().to_owned();
    let field = |key: &str| {
        header.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')).map(|v| {
            let v = v.trim();
            if v.starts_with('"') {
                serde_json::from_str::<String>(v).unwrap_or_else(|_| v.trim_matches('"').to_owned())
            } else {
                v.trim_matches('\'').to_owned()
            }
        })
    };
    Some((field("name")?, field("description").unwrap_or_default(), body))
}

fn path(data_dir: &Path, bot: &str, place: &str, folder: &str) -> PathBuf {
    data_dir.join("workspaces").join(bot).join(place).join("skills").join(folder).join("SKILL.md")
}

/// The bot's skills, by name, as Claude Code finds them.
pub fn list(data_dir: &Path, bot: &str) -> anyhow::Result<Vec<protocol::Skill>> {
    let dir = data_dir.join("workspaces").join(bot).join(PLACES[0]).join("skills");
    let Ok(entries) = std::fs::read_dir(&dir) else { return Ok(vec![]) };
    let mut out = vec![];
    for e in entries.flatten() {
        let folder = e.file_name().to_string_lossy().into_owned();
        let Ok(text) = std::fs::read_to_string(e.path().join("SKILL.md")) else { continue };
        // Still listed, as the bot's tools find it by its folder; its header is what cannot be read, which is shown.
        let (description, unreadable) = match parse(&text) {
            Some((_, description, _)) => (description, false),
            None => (String::new(), true),
        };
        out.push(protocol::Skill { name: folder, description, unreadable, ..Default::default() });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn get(data_dir: &Path, bot: &str, name: &str) -> anyhow::Result<Option<protocol::SkillText>> {
    let Some(folder) = folder_name(name).filter(|f| f == name) else { return Ok(None) };
    let text = match std::fs::read_to_string(path(data_dir, bot, PLACES[0], &folder)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let (_, description, body) = parse(&text).unwrap_or_else(|| (folder.clone(), String::new(), text.clone()));
    Ok(Some(protocol::SkillText { name: folder, description, body }))
}

/// Holds every write to a skill folder in turn, so what was read before a write is still so when it lands.
fn writes() -> std::sync::MutexGuard<'static, ()> {
    static WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs `work` with no other skill write in between.
pub fn alone<T>(work: impl FnOnce() -> T) -> T {
    let _one = writes();
    work()
}

/// The skill's `SKILL.md` in each of the [`PLACES`]; asked for inside [`alone`] when a write follows.
pub fn raw(data_dir: &Path, bot: &str, name: &str) -> anyhow::Result<[Option<String>; 2]> {
    let read = |place: &str| match std::fs::read(path(data_dir, bot, place, name)) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(anyhow::Error::from(e)),
    };
    let [first, second] = PLACES;
    Ok([read(first)?, read(second)?])
}

/// Writes the skill, each file in one rename; the caller is inside [`alone`].
pub fn put_raw(data_dir: &Path, bot: &str, name: &str, text: &str) -> anyhow::Result<()> {
    for place in PLACES {
        let to = path(data_dir, bot, place, name);
        let dir = anyhow::Context::context(to.parent(), "a file has no folder")?;
        std::fs::create_dir_all(dir)?;
        let temp = dir.join(format!(".SKILL.md.{}", crate::new_id()));
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, &to)?;
    }
    Ok(())
}

/// Takes only the `SKILL.md` out, and its folder when nothing else is in it: what a bot put beside a skill it was given
/// is its own. The caller is inside [`alone`].
pub fn remove_raw(data_dir: &Path, bot: &str, name: &str) -> anyhow::Result<()> {
    for place in PLACES {
        let file = path(data_dir, bot, place, name);
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
    Ok(())
}

/// Writes the skill in both places, each in one rename, so a CLI never reads half of it. Other files in its folder
/// are kept.
pub fn put(data_dir: &Path, bot: &str, name: &str, description: &str, body: &str) -> anyhow::Result<()> {
    let _one = writes();
    write(data_dir, bot, name, description, body)
}

/// Asks `refuse` and, unless it gives a reason, writes the skill, with no other skill write in between: a check of
/// the skill as it is now cannot be undone by a write that lands while it runs. The reason given, if any.
pub fn put_unless<R>(
    data_dir: &Path,
    bot: &str,
    name: &str,
    description: &str,
    body: &str,
    refuse: impl FnOnce() -> anyhow::Result<Option<R>>,
) -> anyhow::Result<Option<R>> {
    let _one = writes();
    if let Some(reason) = refuse()? {
        return Ok(Some(reason));
    }
    write(data_dir, bot, name, description, body).map(|()| None)
}

fn write(data_dir: &Path, bot: &str, name: &str, description: &str, body: &str) -> anyhow::Result<()> {
    put_raw(data_dir, bot, name, &text(name, description, body))
}

/// Removes the skill's folder from both places; whether there was one.
pub fn remove(data_dir: &Path, bot: &str, name: &str) -> anyhow::Result<bool> {
    let Some(folder) = folder_name(name).filter(|f| f == name) else { return Ok(false) };
    let _one = writes();
    let mut found = false;
    for place in PLACES {
        let dir = data_dir.join("workspaces").join(bot).join(place).join("skills").join(&folder);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
            found = true;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_file_that_starts_with_a_byte_order_mark_is_read() {
        let text = "\u{feff}---\r\nname: rapor\r\ndescription: Haftalık rapor\r\n---\r\nAdımlar";
        assert_eq!(parse(text), Some(("rapor".into(), "Haftalık rapor".into(), "Adımlar".into())));
    }

    #[test]
    fn skill_names_become_folder_names() {
        assert_eq!(folder_name("Haftalık Rapor yaz!").as_deref(), Some("haftalik-rapor-yaz"));
        assert_eq!(folder_name("  Çiçek  Şöyle  ").as_deref(), Some("cicek-soyle"));
        assert_eq!(folder_name("İzmir").as_deref(), Some("izmir"));
        assert_eq!(folder_name("  Çözüm / İzmir  ").as_deref(), Some("cozum-izmir"));
        assert_eq!(folder_name("../../etc").as_deref(), Some("etc"));
        assert_eq!(folder_name("!!!"), None);
        assert_eq!(folder_name(&"a".repeat(80)).map(|f| f.len()), Some(64));
    }

    #[test]
    fn a_skill_reads_back_as_written_and_as_written_by_hand() {
        let t = text("rapor", "Her cuma: \"kısa\"", "1. Topla\n2. Yaz\n\n");
        assert_eq!(parse(&t), Some(("rapor".into(), "Her cuma: \"kısa\"".into(), "1. Topla\n2. Yaz".into())));
        let by_hand = "---\nname: notlar\ndescription: 'Notları düzenler'\n---\nGövde\n";
        assert_eq!(parse(by_hand), Some(("notlar".into(), "Notları düzenler".into(), "Gövde".into())));
        // Characters that mean something in plain YAML stay inside the quotes.
        let tricky = "- Use when: the user asks #1 'x' \\ [a] {b} & * ! | > @ %";
        let t = text("x", tricky, "b");
        assert!(t.contains("description: \"- Use when"), "{t}");
        assert_eq!(parse(&t).map(|p| p.1), Some(tricky.to_owned()));
        assert_eq!(parse("no header"), None);
    }

    #[test]
    fn a_write_that_lands_while_a_check_runs_waits_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_owned();
        put(&data, "bot", "rapor", "Eski", "eski").unwrap();
        std::thread::scope(|scope| {
            let refused = put_unless(&data, "bot", "rapor", "Yeni", "yeni", || {
                // Another write that starts during the check is held until this one is done.
                let late = scope.spawn(|| put(&data, "bot", "rapor", "Araya giren", "araya").unwrap());
                std::thread::sleep(std::time::Duration::from_millis(50));
                assert!(!late.is_finished());
                Ok(None::<&str>)
            })
            .unwrap();
            assert!(refused.is_none());
        });
        assert_eq!(get(&data, "bot", "rapor").unwrap().map(|s| s.description).as_deref(), Some("Araya giren"));
        let refused = put_unless(&data, "bot", "rapor", "Yok", "yok", || Ok(Some("changed"))).unwrap();
        assert_eq!(refused, Some("changed"));
        assert_eq!(get(&data, "bot", "rapor").unwrap().map(|s| s.description).as_deref(), Some("Araya giren"));
    }
}
