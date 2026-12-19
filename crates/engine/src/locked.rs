//! Folders the person keeps as they are: what tells whether a step names one.

use std::path::Path;

/// Whether `text` (a command, a tool call) names `dir`, by its full path or by its place in `workdir`.
pub fn named_in(workdir: &Path, dir: &Path, text: &str) -> bool {
    let full = dir.display().to_string();
    if !full.is_empty() && text.contains(full.trim_end_matches('/')) {
        return true;
    }
    let Ok(rel) = dir.strip_prefix(workdir) else { return false };
    let rel = rel.display().to_string();
    if rel.is_empty() {
        return true;
    }
    // As a word of its own: `docs` in `cat docs/a` or `"docs"`, not in `mydocs`.
    text.match_indices(rel.as_str()).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + rel.len()..].chars().next();
        let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')));
        let before_ok = edge(before) || text[..at].ends_with("./");
        before_ok && (edge(after) || after == Some('/'))
    })
}

/// Whether a change to `files` (relative to `cwd` when not absolute), with write access asked for under `root`,
/// reaches one of the `locked` folders. `..` and links are resolved, so `src/../docs/a.md` is the file in `docs`; a
/// root is refused both inside a kept folder and around one, as a write under it reaches the folder too.
pub fn file_change_reaches(cwd: &Path, locked: &[std::path::PathBuf], files: &[String], root: Option<&str>) -> bool {
    use crate::agents::inside;
    files.iter().any(|f| locked.iter().any(|d| inside(cwd, d, f)))
        || root.is_some_and(|r| locked.iter().any(|d| inside(cwd, d, r) || inside(cwd, &cwd.join(r), &d.display().to_string())))
}

/// The rules that keep Claude's file tools and shell redirections out of `dirs`.
pub fn claude_rules(dirs: &[std::path::PathBuf]) -> Vec<String> {
    dirs.iter().map(|d| format!("Edit(/{}/**)", d.display().to_string().trim_end_matches('/'))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_named_by_its_path_or_its_place_in_the_working_folder() {
        let (work, dir) = (Path::new("/w"), Path::new("/w/docs"));
        assert!(named_in(work, dir, "rm -rf /w/docs/a"));
        assert!(named_in(work, dir, "echo x > docs/a.md"));
        assert!(named_in(work, dir, "mv a ./docs"));
        assert!(!named_in(work, dir, "echo x > mydocs/a.md"));
        assert!(!named_in(work, dir, "cat docs2/a"));
        assert!(!named_in(Path::new("/elsewhere"), dir, "rm docs/a"));
        assert_eq!(claude_rules(&[dir.to_path_buf()]), vec!["Edit(//w/docs/**)"]);
    }
}
