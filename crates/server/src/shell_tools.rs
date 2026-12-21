//! What the agent's commands can run here. An agent that guesses writes a script for a program the server lacks and
//! loses steps finding out; so it is told which of the programs it reaches for most are on this computer, as they
//! are found on its PATH when the server starts, not as the image was meant to be built.

use std::sync::OnceLock;

/// The programs looked for, in the order told: interpreters a bot writes scripts for, then the tools it calls.
const PROGRAMS: &[&str] = &["python3", "node", "npm", "pdftotext", "pdftoppm", "soffice", "git", "rg", "curl", "jq", "unzip"];

/// Whether `program` is a file in one of the PATH's folders.
pub(crate) fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(program).is_file()))
}

/// The note on the programs found, for the agent's instructions; looked for once. None when none is found.
pub fn note() -> Option<String> {
    static NOTE: OnceLock<Option<String>> = OnceLock::new();
    NOTE.get_or_init(|| {
        let found: Vec<&str> = PROGRAMS.iter().copied().filter(|p| on_path(p)).collect();
        note_for(&found)
    })
    .clone()
}

fn note_for(found: &[&str]) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    let missing: Vec<&str> = PROGRAMS.iter().copied().filter(|p| !found.contains(p)).collect();
    let mut text = format!("Programs your commands can run on this computer: {}.", found.join(", "));
    if !missing.is_empty() {
        text += &format!(" Not here: {}; do not write a script that needs one of these.", missing.join(", "));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_names_what_is_found_and_what_is_not() {
        let note = note_for(&["python3", "git"]).unwrap();
        assert!(note.starts_with("Programs your commands can run on this computer: python3, git."), "{note}");
        assert!(note.contains("Not here: node, npm,"), "{note}");
        assert!(!note_for(PROGRAMS).unwrap().contains("Not here"));
        assert_eq!(note_for(&[]), None);
    }

    #[test]
    fn a_program_is_found_only_on_the_path() {
        assert!(on_path("sh"));
        assert!(!on_path("no-such-program-here"));
    }
}
