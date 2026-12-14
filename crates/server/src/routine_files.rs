//! A file check over many files: a pattern in the bot's folder, how many must match, and how recently they changed.
//! A report that lands as `rapor-2026-12-14.pdf` has no name known ahead; a batch is ready when enough of it is there.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// How deep and how wide the folder is looked through, so a large folder cannot hold a run up.
const DEPTH_MAX: usize = 8;
const ENTRIES_MAX: usize = 20_000;
/// The most files a check may ask for.
pub const MIN_MAX: u32 = 1000;

/// Whether the path is a pattern rather than one file's name.
pub fn is_pattern(path: &str) -> bool {
    path.contains(['*', '?'])
}

/// Whether `rel` (names joined by `/`) matches the pattern, without regard to case: `*` is any part of a name, `?`
/// one letter of it, `**/` no folder or any number of them, and `**` at the end everything below.
pub fn matches(pattern: &str, rel: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let r: Vec<char> = rel.to_lowercase().chars().collect();
    glob(&p, &r)
}

fn glob(p: &[char], r: &[char]) -> bool {
    match p.split_first() {
        None => r.is_empty(),
        Some(('*', rest)) if rest.first() == Some(&'*') => {
            let rest = rest.get(1..).unwrap_or_default();
            match rest.split_first() {
                // `**/`: no folder, or past any number of them.
                Some(('/', after)) => glob(after, r) || r.iter().enumerate().any(|(i, c)| *c == '/' && glob(after, r.get(i + 1..).unwrap_or_default())),
                // `**` with more after it in the same name reads as `*`; at the end, anything.
                _ => (0..=r.len()).any(|i| glob(rest, r.get(i..).unwrap_or_default())),
            }
        }
        Some(('*', rest)) => {
            let name_end = r.iter().position(|c| *c == '/').unwrap_or(r.len());
            (0..=name_end).any(|i| glob(rest, r.get(i..).unwrap_or_default()))
        }
        Some(('?', rest)) => r.first().is_some_and(|c| *c != '/') && glob(rest, r.get(1..).unwrap_or_default()),
        Some((c, rest)) => r.first() == Some(c) && glob(rest, r.get(1..).unwrap_or_default()),
    }
}

/// How many files under `root` match, changed after `after` when given; it stops once it has `enough`. Links are not
/// followed, so nothing outside the folder is looked at.
pub fn count(root: &Path, pattern: &str, after: Option<SystemTime>, enough: usize) -> usize {
    let mut found = 0;
    let mut seen = 0;
    let mut todo = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            seen += 1;
            if found >= enough || seen > ENTRIES_MAX {
                return found;
            }
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if depth < DEPTH_MAX {
                    todo.push((e.path(), depth + 1));
                }
                continue;
            }
            let Ok(rel) = e.path().strip_prefix(root).map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")) else {
                continue;
            };
            if !kind.is_file() || !matches(pattern, &rel) {
                continue;
            }
            if after.is_some_and(|after| e.metadata().and_then(|m| m.modified()).map_or(true, |m| m < after)) {
                continue;
            }
            found += 1;
        }
    }
    found
}

/// Why a time does not go by the files that match: none when at least `min` of them are there, changed within `hours`
/// when given.
pub fn holds_back(root: &Path, pattern: &str, min: u32, hours: Option<u32>) -> Option<String> {
    let after = hours.map(|h| SystemTime::now() - Duration::from_secs(u64::from(h) * 3600));
    let found = count(root, pattern, after, min as usize);
    (found < min as usize).then(|| {
        let when = hours.map(|h| format!(" changed in the last {h} hours")).unwrap_or_default();
        format!("{found} of the {min} files matching {pattern}{when} checked first are there.")
    })
}

/// A file check that reads more than one file's name: a pattern, a count above one or an age.
pub fn is_many(c: &protocol::RoutineCheck) -> bool {
    is_pattern(&c.path) || c.min.is_some_and(|m| m > 1) || c.hours.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_matches_names_in_a_folder_and_below_without_regard_to_case() {
        assert!(matches("raporlar/*.pdf", "Raporlar/Ekim.PDF"));
        assert!(!matches("raporlar/*.pdf", "raporlar/eski/ekim.pdf"), "a star stays in its folder");
        assert!(matches("raporlar/**/*.pdf", "raporlar/ekim.pdf"));
        assert!(matches("raporlar/**/*.pdf", "raporlar/2026/12/ekim.pdf"));
        assert!(matches("gelen/**", "gelen/a/b.txt"));
        assert!(matches("fatura-??.csv", "fatura-12.csv"));
        assert!(!matches("fatura-??.csv", "fatura-123.csv"));
        assert!(!matches("*.csv", "a.csv.bak"));
    }

    #[test]
    fn enough_files_and_recent_ones_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("in/eski")).unwrap();
        for name in ["in/a.csv", "in/b.csv", "in/not.txt", "in/eski/c.csv"] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        assert_eq!(count(dir.path(), "in/*.csv", None, 10), 2);
        assert_eq!(count(dir.path(), "in/**/*.csv", None, 10), 3);
        assert_eq!(count(dir.path(), "in/**/*.csv", None, 2), 2, "it stops at enough");
        assert!(holds_back(dir.path(), "in/*.csv", 2, Some(1)).is_none());
        let why = holds_back(dir.path(), "in/*.csv", 3, None).unwrap();
        assert!(why.starts_with("2 of the 3"), "{why}");
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(count(dir.path(), "in/*.csv", Some(later), 10), 0, "none changed after a time to come");
    }
}
