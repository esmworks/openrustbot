//! What the agent's commands can run here. An agent that guesses writes a script for a program the server lacks and
//! loses steps finding out; so it is told which of the programs it reaches for most are on this computer, as they
//! are found on its PATH when the server starts, not as the image was meant to be built.
//!
//! Only in the server's image is it told what is missing too. There the PATH is the image's own, and what is not on it
//! is not there. On a person's computer the server may see less of the PATH than a shell does: an app opened from the
//! Finder is not given the folders a shell's profile adds, Homebrew's among them.

use std::ffi::OsStr;
use std::sync::OnceLock;

/// The programs looked for, in the order told: interpreters a bot writes scripts for, then the tools it calls.
const PROGRAMS: &[&str] = &["python3", "node", "npm", "pdftotext", "pdftoppm", "soffice", "git", "rg", "curl", "jq", "unzip"];

/// Set by docker/Dockerfile, and by nothing else: the server runs in its image.
const IN_IMAGE: &str = "OPENRUSTBOT_IN_IMAGE";

/// Whether `program` is a file in one of the PATH's folders.
pub(crate) fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| is_in(&paths, program, std::env::consts::EXE_SUFFIX))
}

/// Whether one of the folders in `paths` holds `program`, by its name or with the ending programs have on this system
/// (`.exe` on Windows, none elsewhere).
fn is_in(paths: &OsStr, program: &str, ending: &str) -> bool {
    let with_ending = format!("{program}{ending}");
    std::env::split_paths(paths).any(|d| d.join(program).is_file() || d.join(&with_ending).is_file())
}

/// The note on the programs found, for the agent's instructions; looked for once. None when none is found.
pub fn note() -> Option<String> {
    static NOTE: OnceLock<Option<String>> = OnceLock::new();
    NOTE.get_or_init(|| {
        let found: Vec<&str> = PROGRAMS.iter().copied().filter(|p| on_path(p)).collect();
        note_for(&found, std::env::var_os(IN_IMAGE).is_some())
    })
    .clone()
}

fn note_for(found: &[&str], in_image: bool) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    let mut text = format!("Programs your commands can run on this computer: {}.", found.join(", "));
    let missing: Vec<&str> = PROGRAMS.iter().copied().filter(|p| !found.contains(p)).collect();
    if in_image && !missing.is_empty() {
        text += &format!(" Not here: {}; do not write a script that needs one of these.", missing.join(", "));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_the_image_the_note_names_what_is_found_and_what_is_not() {
        let note = note_for(&["python3", "git"], true).unwrap();
        assert!(note.starts_with("Programs your commands can run on this computer: python3, git."), "{note}");
        assert!(note.contains("Not here: node, npm,"), "{note}");
        assert!(!note_for(PROGRAMS, true).unwrap().contains("Not here"));
        assert_eq!(note_for(&[], true), None);
    }

    #[test]
    fn elsewhere_the_note_names_only_what_is_found() {
        assert_eq!(note_for(&["python3", "git"], false).unwrap(), "Programs your commands can run on this computer: python3, git.");
        assert_eq!(note_for(&[], false), None);
    }

    #[test]
    fn the_image_says_it_is_the_image() {
        let dockerfile = include_str!("../../../docker/Dockerfile");
        assert!(dockerfile.contains(&format!("{IN_IMAGE}=true")), "docker/Dockerfile no longer sets {IN_IMAGE}");
    }

    #[test]
    fn a_program_is_found_only_on_the_path() {
        assert!(on_path("sh"));
        assert!(!on_path("no-such-program-here"));
    }

    #[test]
    fn a_program_is_found_with_the_ending_its_system_gives_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("node.exe"), "").unwrap();
        let paths = std::env::join_paths([dir.path()]).unwrap();
        assert!(is_in(&paths, "node", ".exe"));
        assert!(!is_in(&paths, "node", ""));
        assert!(!is_in(&paths, "git", ".exe"));
    }
}
