//! Voice notes a person sent with a message, given as sound to a model that hears: how something was said, which a
//! transcript leaves out. The words, where the person chose a model to write them down, go with the message as before.

use std::path::{Path, PathBuf};

/// The largest note given as sound; a larger one stays a file, and its words.
pub const MAX_BYTES: u64 = 10_000_000;

/// At most this many go with one turn, the first ones sent.
const MAX_NOTES: usize = 4;

/// Whether a file is a voice note: how a chat app names one (`voice-<id>.<ext>`), or the app does.
pub fn is_voice_note(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("voice-") else { return false };
    rest.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext, "ogg" | "oga" | "opus" | "m4a" | "mp3" | "wav" | "webm"))
}

/// The voice notes among the files a turn's text lists. Other sound (a song, a recording to work on) stays a file.
pub fn in_text(text: &str, workdir: &Path) -> Vec<PathBuf> {
    crate::pictures::listed(text, workdir)
        .into_iter()
        .map(|(path, _)| path)
        .filter(|path| path.file_name().is_some_and(|n| is_voice_note(&n.to_string_lossy())))
        .take(MAX_NOTES)
        .collect()
}

/// Whether the note is small enough to give and its first bytes are sound, for a model that is given the path.
pub fn givable(path: &Path) -> bool {
    kind(path).is_some()
}

fn kind(path: &Path) -> Option<&'static str> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size == 0 || size > MAX_BYTES {
        return None;
    }
    let mut head = Vec::with_capacity(16);
    file.take(16).read_to_end(&mut head).ok()?;
    kind_of(&head)
}

/// The note's bytes and the kind they are, when it can be given. The kind is read from the bytes, not taken from what
/// came with the file: a chat app may name none, and a provider refuses the whole message over a kind that is no sound.
pub fn read(path: &Path) -> Option<(Vec<u8>, &'static str)> {
    let kind = kind(path)?;
    Some((std::fs::read(path).ok()?, kind))
}

fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [b'O', b'g', b'g', b'S', ..] => Some("audio/ogg"),
        // AAC as it is streamed starts like an MP3 frame, with the two bits that name the layer unset.
        [0xFF, second, ..] if second & 0xF6 == 0xF0 => Some("audio/aac"),
        [b'I', b'D', b'3', ..] | [0xFF, 0xE0..=0xFF, ..] => Some("audio/mpeg"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("audio/mp4"),
        [0x1A, 0x45, 0xDF, 0xA3, ..] => Some("audio/webm"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Some("audio/wav"),
        _ => None,
    }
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
        assert_eq!(in_text(text, Path::new("/w")), [PathBuf::from("/w/attachments/p/1/voice-7.ogg")]);
        assert!(in_text("- voice-7.ogg (audio/ogg, 1 bytes)", Path::new("/w")).is_empty(), "words are no list");
    }

    #[test]
    fn a_note_that_holds_no_sound_stays_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("voice-1.ogg");
        std::fs::write(&path, b"OggS\0\x02").unwrap();
        assert_eq!(read(&path), Some((b"OggS\0\x02".to_vec(), "audio/ogg")));
        std::fs::write(&path, b"<html>").unwrap();
        assert!(read(&path).is_none());
        std::fs::write(&path, b"").unwrap();
        assert!(!givable(&path));
    }

    #[test]
    fn a_notes_kind_is_read_from_its_bytes() {
        assert_eq!(kind_of(b"\0\0\0\x20ftypM4A "), Some("audio/mp4"));
        assert_eq!(kind_of(&[0xFF, 0xF1, 0x50]), Some("audio/aac"));
        assert_eq!(kind_of(&[0xFF, 0xFB, 0x90]), Some("audio/mpeg"));
        assert_eq!(kind_of(b"RIFF\x10\0\0\0WAVEfmt "), Some("audio/wav"));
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
