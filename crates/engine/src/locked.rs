//! Folders the person keeps as they are: what tells whether a step names one.

use std::path::Path;

/// Whether `text` (a command, a tool call) names `dir`, by its full path or by its place in `workdir`. The paths are
/// compared both as written and with their links followed: a kept folder is stored with them followed, and a working
/// folder may be written through one.
pub fn named_in(workdir: &Path, dir: &Path, text: &str) -> bool {
    let (rel, fulls) = names(workdir, dir);
    for full in &fulls {
        let full = full.display().to_string();
        if !full.is_empty() && text.contains(full.trim_end_matches('/')) {
            return true;
        }
    }
    let Some(rel) = rel else { return false };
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

/// Whether a shell `command` names `dir`, as [`named_in`] tells, also when it is written past quotes and backslashes
/// (`d"o"cs` is `docs`) or with a pattern the shell expands (`do*`, `./d?cs`, `*`) that could match the folder or a
/// folder around it. Only for a command: in other text (a file's content) `*` and quotes mean nothing of the kind.
pub fn command_names(workdir: &Path, dir: &Path, command: &str) -> bool {
    let plain: String = command.chars().filter(|c| !matches!(c, '"' | '\'' | '\\')).collect();
    if named_in(workdir, dir, &plain) {
        return true;
    }
    let (rel, fulls) = names(workdir, dir);
    words(&plain).any(|w| fulls.iter().any(|f| pattern_reaches(w, f)) || rel.as_deref().is_some_and(|r| pattern_reaches(w, r)))
}

/// Whether an agent's permission request names `dir`: anywhere in its tool call, and as a shell would read its
/// command ([`command_names`]).
pub fn request_names(workdir: &Path, dir: &Path, params: &serde_json::Value) -> bool {
    let text = params.get("toolCall").map(serde_json::Value::to_string).unwrap_or_default();
    named_in(workdir, dir, &text) || params.pointer("/toolCall/rawInput/command").and_then(command_text).is_some_and(|c| command_names(workdir, dir, &c))
}

/// The command a request carries as one line, whether it is given as a string or as a list of words; none for
/// another shape.
pub fn command_text(command: &serde_json::Value) -> Option<String> {
    match command {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(words) => Some(words.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

/// `dir`'s place in `workdir`, when it is inside, and the full paths it goes by: as written, with links followed, and
/// as its place in the working folder written.
fn names(workdir: &Path, dir: &Path) -> (Option<std::path::PathBuf>, Vec<std::path::PathBuf>) {
    let (real_work, real_dir) = (crate::step_paths::resolve(workdir), crate::step_paths::resolve(dir));
    let rel = dir.strip_prefix(workdir).or_else(|_| real_dir.strip_prefix(&real_work)).ok().map(Path::to_path_buf);
    let mut fulls = vec![dir.to_path_buf(), real_dir.clone()];
    fulls.extend(rel.as_ref().map(|r| workdir.join(r)));
    (rel, fulls)
}

/// The words of a command or a tool call's text, split where a shell or JSON would.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')' | '{' | '}' | ',' | ':' | '=' | '`'))
        .filter(|w| !w.is_empty())
}

/// Whether `word`, a path with a shell pattern in it, could name `path` or a folder around it: each of its parts
/// matches the part of `path` in the same place, as far as the shorter goes. A word with no pattern is left to the
/// plain comparisons.
fn pattern_reaches(word: &str, path: &Path) -> bool {
    if !word.contains(['*', '?', '[']) || word.starts_with('/') != path.has_root() {
        return false;
    }
    let parts = |s: &str| s.split('/').filter(|p| !p.is_empty() && *p != ".").map(|p| p.chars().collect::<Vec<_>>()).collect::<Vec<_>>();
    let (pattern, target) = (parts(word), parts(&path.display().to_string()));
    !pattern.is_empty() && pattern.iter().zip(&target).all(|(p, t)| glob(p, t))
}

/// Whether `s` matches the shell pattern `p`: `*`, `?` and `[...]` (with `!` or `^` to leave out, and ranges).
fn glob(p: &[char], s: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|i| s.get(i..).is_some_and(|tail| glob(rest, tail))),
        Some(('?', rest)) => s.split_first().is_some_and(|(_, tail)| glob(rest, tail)),
        Some(('[', rest)) => match (class(rest), s.split_first()) {
            (Some((matches, after)), Some((c, tail))) => matches(*c) && glob(after, tail),
            (Some(_), None) => false,
            // A `[` that opens no class stands for itself.
            (None, _) => s.split_first().is_some_and(|(c, tail)| *c == '[' && glob(rest, tail)),
        },
        Some((c, rest)) => s.split_first().is_some_and(|(d, tail)| d == c && glob(rest, tail)),
    }
}

/// The class a `[` opens, read from what follows it: whether a character is in it, and the pattern after its `]`.
fn class(p: &[char]) -> Option<(impl Fn(char) -> bool, &[char])> {
    let (negated, body) = match p.split_first() {
        Some(('!' | '^', rest)) => (true, rest),
        _ => (false, p),
    };
    // A `]` first is one of the class's characters.
    let end = body.iter().skip(1).position(|c| *c == ']')? + 1;
    let (items, after) = (body.get(..end)?.to_vec(), body.get(end + 1..)?);
    let within = move |c: char| {
        let mut i = items.iter().peekable();
        let mut found = false;
        while let Some(&a) = i.next() {
            let mut ahead = i.clone();
            if let (Some('-'), Some(&&b)) = (ahead.next(), ahead.peek()) {
                found |= (a..=b).contains(&c);
                i = ahead;
                i.next();
            } else {
                found |= a == c;
            }
        }
        found != negated
    };
    Some((within, after))
}

/// Whether a change to `files` (relative to `cwd` when not absolute), with write access asked for under `root`,
/// reaches one of the `locked` folders. `..` and links are resolved, so `src/../docs/a.md` is the file in `docs`; a
/// root is refused both inside a kept folder and around one, as a write under it reaches the folder too.
pub fn file_change_reaches(cwd: &Path, locked: &[std::path::PathBuf], files: &[String], root: Option<&str>) -> bool {
    use crate::agents::inside;
    files.iter().any(|f| locked.iter().any(|d| inside(cwd, d, f)))
        || root.is_some_and(|r| locked.iter().any(|d| inside(cwd, d, r) || inside(cwd, &cwd.join(r), &d.display().to_string())))
}

/// The rules that keep Claude's file tools and shell redirections out of `dirs`. Claude reads a rule's path as a
/// gitignore pattern, where `[2024]` is a class that never matches the folder's own name: each character a pattern
/// gives a meaning to stands as `?`, any one character, so the rule still covers the folder (and keeps out the few
/// others it might also match).
pub fn claude_rules(dirs: &[std::path::PathBuf]) -> Vec<String> {
    dirs.iter()
        .map(|d| {
            let path: String = d.display().to_string().trim_end_matches('/').chars().map(|c| if matches!(c, '*' | '?' | '[' | ']' | '\\' | '{' | '}') { '?' } else { c }).collect();
            format!("Edit(/{path}/**)")
        })
        .collect()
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
        assert_eq!(claude_rules(&["/w/Projects [2024]".into()]), vec!["Edit(//w/Projects ?2024?/**)"]);
    }

    #[test]
    fn a_folder_named_with_quotes_or_a_pattern_is_named() {
        let (work, dir) = (Path::new("/w"), Path::new("/w/docs"));
        for named in ["rm -rf ./do*", "rm -rf d\"o\"cs", "rm -rf 'd'ocs/a", "rm -rf d?cs", "rm -rf [d]ocs", "rm -rf *", "rm /w/d*/a"] {
            assert!(command_names(work, dir, named), "{named}");
        }
        for not in ["ls *.rs", "rm -rf x*", "cat [!d]ocs", "rm /v/*"] {
            assert!(!command_names(work, dir, not), "{not}");
        }
        // Around the kept folder: `s*` is `src`, which holds `src/docs`.
        assert!(command_names(work, Path::new("/w/src/docs"), "rm -rf s*"));
        let listed = command_text(&serde_json::json!(["bash", "-lc", "rm -rf do*"])).unwrap();
        assert!(command_names(work, dir, &listed), "{listed}");
        // Other text is read as written: a list's `*` in a file is no pattern.
        assert!(!named_in(work, dir, "* a point\n* another"));
    }

    #[cfg(unix)]
    #[test]
    fn a_working_folder_written_through_a_link_still_names_its_kept_folders() {
        let root = tempfile::tempdir().unwrap();
        let real = root.path().canonicalize().unwrap().join("real");
        std::fs::create_dir_all(real.join("docs")).unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        // The kept folder as the server stores it, its links followed; the working folder through the link.
        let kept = real.join("docs");
        assert!(named_in(&link, &kept, "rm -rf docs"));
        assert!(named_in(&link, &kept, &format!("rm -rf {}/docs/a", link.display())));
        assert!(!named_in(&link, &kept, "rm -rf src"));
    }
}
