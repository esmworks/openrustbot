//! Voice notes a person sent with a message, given as sound to a model that hears: how something was said, which a
//! transcript leaves out. The words, where the person chose a model to write them down, go with the message as before.

use std::path::{Path, PathBuf};

/// The largest note given as sound; a larger one stays a file, and its words.
pub const MAX_BYTES: u64 = 10_000_000;

/// At most this many go with one turn, the first ones sent.
const MAX_NOTES: usize = 4;

/// A voice note to give the model: where it is and its kind as the message says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub path: PathBuf,
    pub mime: String,
}

/// Whether a file is a voice note: how a chat app names one (`voice-<id>.<ext>`), or the app does.
pub fn is_voice_note(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("voice-") else { return false };
    rest.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext, "ogg" | "oga" | "opus" | "m4a" | "mp3" | "wav" | "webm"))
}

/// The voice notes among the files a turn's text lists. Other sound (a song, a recording to work on) stays a file.
pub fn in_text(text: &str, workdir: &Path) -> Vec<Note> {
    crate::pictures::listed(text, workdir)
        .into_iter()
        .filter(|(path, _)| path.file_name().is_some_and(|n| is_voice_note(&n.to_string_lossy())))
        .take(MAX_NOTES)
        .map(|(path, mime)| Note { path, mime: mime.to_owned() })
        .collect()
}

/// Whether the note is small enough to give and its first bytes are sound, for a model that is given the path.
pub fn givable(path: &Path) -> bool {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else { return false };
    if file.metadata().map_or(true, |m| m.len() == 0 || m.len() > MAX_BYTES) {
        return false;
    }
    let mut head = Vec::with_capacity(16);
    file.take(16).read_to_end(&mut head).is_ok() && is_sound(&head)
}

/// The note's bytes, when it can be given.
pub fn read(note: &Note) -> Option<Vec<u8>> {
    givable(&note.path).then(|| std::fs::read(&note.path).ok()).flatten()
}

fn is_sound(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        [b'O', b'g', b'g', b'S', ..]
            | [b'I', b'D', b'3', ..]
            | [0xFF, 0xE0..=0xFF, ..]
            | [_, _, _, _, b'f', b't', b'y', b'p', ..]
            | [0x1A, 0x45, 0xDF, 0xA3, ..]
            | [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_voice_notes_among_the_files_are_given_as_sound() {
        let text = "Files sent with this message, in your working folder:\n\
                    - attachments/p/1/voice-7.ogg (audio/ogg, 120 bytes)\n\
                    - attachments/p/2/song.mp3 (audio/mpeg, 9 bytes)\n\
                    - attachments/p/3/voice-8.png (image/png, 9 bytes)";
        assert_eq!(in_text(text, Path::new("/w")), [Note { path: "/w/attachments/p/1/voice-7.ogg".into(), mime: "audio/ogg".into() }]);
        assert!(in_text("- voice-7.ogg (audio/ogg, 1 bytes)", Path::new("/w")).is_empty(), "words are no list");
    }

    #[test]
    fn a_note_that_holds_no_sound_stays_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("voice-1.ogg");
        std::fs::write(&path, b"OggS\0\x02").unwrap();
        let note = Note { path: path.clone(), mime: "audio/ogg".into() };
        assert_eq!(read(&note).as_deref(), Some(&b"OggS\0\x02"[..]));
        std::fs::write(&path, b"<html>").unwrap();
        assert!(read(&note).is_none());
        std::fs::write(&path, b"").unwrap();
        assert!(!givable(&path));
    }

    #[test]
    fn voice_notes_are_told_by_the_name_a_chat_app_gives_them() {
        for yes in ["voice-1.ogg", "voice-20260101-101010.m4a", "Voice-7.OGA", "voice-x.opus", "voice-x.mp3", "voice-x.wav", "voice-x.webm"] {
            assert!(is_voice_note(yes), "{yes}");
        }
        for no in ["voice.ogg", "voice-1.png", "my-voice-1.ogg", "voice-1", "audio-1.mp3", "voice-1.ogg.exe", ""] {
            assert!(!is_voice_note(no), "{no}");
        }
    }
}
