//! The person's voice in the composer: dictation (a recording turned into words by the server, written into the
//! draft) and voice notes (the recording itself, attached to the message, which the server also reads as words when
//! the person chose a speech-to-text model). Recording is Rune's `Recorder`, which only a Mac window has a microphone
//! for; elsewhere the buttons are not drawn.
//!
//! The recording goes to a file under the computer's temp folder and is removed as soon as it is read, so nothing of
//! the person's voice stays on the disk.

use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, Incoming};
use opencode_kit::model::Attachment;
use rune::{El, MicPermission, Recorder, RecorderState, TextEdit, Tx, icon, row, text};
use rune_theme_opencode::icons as ic;
use session_view::focus::FocusExt;
use session_view::palette::Pal;
use std::path::PathBuf;

/// A recording shorter than this is an accidental press, and is dropped.
const SHORTEST: f64 = 0.6;
/// The loudest a dictation may stay, in dBFS, and still be silence: a quiet room peaks well under it, speech well
/// over. Silence sent to a speech model comes back as words it made up, so it is not sent.
const SILENCE_DB: f32 = -50.0;
/// No signal at all: a muted microphone, or an input nothing is plugged into. The quietest room is well over it, while
/// a recorder given nothing reads -120 or -160.
const NO_SIGNAL_DB: f32 = -110.0;
/// How long a recording may give no signal before it is taken for a muted microphone, in seconds. The recorder reads
/// the same until its first measurement, and a wireless microphone may take a moment to start.
const MUTED_AFTER: f64 = 1.5;
/// When the person is told while they still speak: later, as a microphone that starts slowly is no fault.
const TELL_MUTED_AFTER: f64 = 4.0;

/// A Lucide icon, drawn with Lucide's stroke like the ones in `shell`.
macro_rules! lucide_icon {
    ($name:ident, $id:literal, $body:literal) => {
        pub(crate) static $name: rune::Icon = rune::Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

lucide_icon!(MIC, "lb-mic", r#"<path d="M12 19v3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><rect x="9" y="2" width="6" height="13" rx="3"/>"#);
lucide_icon!(
    AUDIO_LINES,
    "lb-audio-lines",
    r#"<path d="M2 10v3"/><path d="M6 6v11"/><path d="M10 3v18"/><path d="M14 8v7"/><path d="M18 5v13"/><path d="M22 10v3"/>"#
);

pub(crate) mod call;

/// What a recording is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Purpose {
    /// Words for the draft.
    Dictation,
    /// The sound itself, attached to the message.
    Note,
}

#[derive(Default)]
pub(crate) struct Voice {
    /// The recording in progress and what it is for.
    on: Option<(Recorder, Purpose, PathBuf)>,
    /// The loudest peak heard in the recording so far, in dBFS.
    loudest: f32,
    /// For how long of the recording the level was read, in seconds, and when last, on the window's clock.
    measured: f64,
    read_at: Option<f64>,
    /// The person was told that nothing comes from the microphone during this recording.
    told_muted: bool,
    /// A recording is being turned into words.
    transcribing: bool,
    /// The person's settings, once loaded; dictation needs a chosen model, a call a live voice.
    pub(crate) settings: Option<protocol::VoiceSettings>,
    /// A live voice call with a bot.
    call: Option<call::Call>,
    /// The chat a call waits to start in, while macOS asks the person for the microphone, and whether it was started
    /// from the strip.
    call_asked: Option<(String, bool)>,
}

/// Whether this computer can record: Rune has a microphone backend for a Mac window only.
pub(crate) fn supported() -> bool {
    cfg!(target_os = "macos") && !rune::is_headless()
}

impl Voice {
    pub(crate) fn dictating(&self) -> bool {
        self.on.as_ref().is_some_and(|(_, p, _)| *p == Purpose::Dictation)
    }

    fn can_dictate(&self) -> bool {
        self.settings.as_ref().is_some_and(|s| !s.transcription.is_empty())
    }
}

/// `m:ss`, how a recording's length is shown.
pub(crate) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// `YYYYMMDD-HHMMSS` of a time in Unix seconds, in UTC (no time zone database is linked here).
pub(crate) fn stamp(unix: i64) -> String {
    let (days, secs) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    // Civil date from days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}-{:02}{:02}{:02}", secs / 3600, secs % 3600 / 60, secs % 60)
}

/// The buttons after the attach button: dictation and voice notes where this computer can record, and a call when the
/// person chose a live voice. While a call is on in this chat, its bar alone: the microphone is the call's.
pub(crate) fn buttons(s: &Host, p: &Pal) -> Vec<El> {
    let calling = call::button(s, p);
    if s.voice.call.as_ref().is_some_and(|c| c.in_chat(s.chat.as_deref())) {
        return calling.into_iter().collect();
    }
    let mut out = vec![];
    if supported() {
        if s.voice.can_dictate() {
            out.push(button_for(s, p, Purpose::Dictation));
        }
        out.push(button_for(s, p, Purpose::Note));
    }
    out.extend(calling);
    out
}

fn button_for(s: &Host, p: &Pal, purpose: Purpose) -> El {
    let (key, label, glyph) = match purpose {
        Purpose::Dictation => ("dictate", t!("voice_dictate"), &MIC),
        Purpose::Note => ("voice-note", t!("voice_note"), &AUDIO_LINES),
    };
    let live = s.voice.on.as_ref().filter(|(_, on, _)| *on == purpose).map(|(r, _, _)| r.elapsed());
    let waiting = s.voice.transcribing && purpose == Purpose::Dictation;
    let base = row().key(key).role("button").label(label.to_owned()).help(label.to_owned()).h(32.0).mr(2.0).radius(16.0).center_y().focus_inset(p);
    match live {
        Some(seconds) => base
            .px(10.0)
            .gap(6.0)
            .fill(p.layer3)
            .child(icon(&ic::STOP, 16.0).color(p.icon))
            .child(text(clock(seconds)).color(p.icon))
            .on_press(move |s: &mut Host, tx: &mut Tx| s.voice_press(purpose, tx)),
        None => base
            .w(32.0)
            .center()
            .hover(p.hover)
            .press(p.pressed)
            .child(icon(glyph, 16.0).color(if waiting { p.icon_faint } else { p.icon_muted }))
            .on_press(move |s: &mut Host, tx: &mut Tx| s.voice_press(purpose, tx)),
    }
}

/// Whether a recording whose loudest peak was `loudest` dBFS held no sound worth writing out, though the microphone
/// gave some: one with no signal at all is [`muted`], or too short to tell.
fn silent(loudest: f32) -> bool {
    loudest > NO_SIGNAL_DB && loudest < SILENCE_DB
}

/// How much of the time since the level was last read (`before`) a reading `now` speaks for. A covered window is not
/// polled, and what was said meanwhile was heard by nobody here: a long gap counts as the end of it.
fn covered(before: Option<f64>, now: f64) -> f64 {
    before.map_or(0.0, |before| (now - before).clamp(0.0, 0.5))
}

/// Whether nothing came from the microphone in the `seconds` its level was read for. A level never read (`f32::MIN`)
/// says nothing of it.
fn muted(loudest: f32, seconds: f64) -> bool {
    loudest > f32::MIN && loudest <= NO_SIGNAL_DB && seconds >= MUTED_AFTER
}

impl Host {
    /// A press on a record button: starts a recording, or ends the one it started.
    pub(crate) fn voice_press(&mut self, purpose: Purpose, tx: &mut Tx) {
        match &self.voice.on {
            Some((_, on, _)) if *on == purpose => self.voice_finish(),
            // The other kind is recording, or the words of the last one are not back yet.
            Some(_) => {}
            None if self.voice.transcribing && purpose == Purpose::Dictation => {}
            None => self.voice_start(purpose),
        }
        tx.instant();
    }

    fn voice_start(&mut self, purpose: Purpose) {
        // The microphone is the call's while one is on.
        if self.voice.call.is_some() {
            return;
        }
        if matches!(Recorder::permission(), MicPermission::Denied | MicPermission::Restricted) {
            return self.voice_say(t!("voice_mic_denied").into());
        }
        let dir = std::env::temp_dir().join(format!("openrustbot-voice-{}", std::process::id()));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.voice_say(t!("voice_failed", why = e));
        }
        let path = dir.join(format!("recording-{}.m4a", crate::now_ms()));
        let recorder = Recorder::to_file(path.clone());
        if let Some(waker) = self.waker.clone() {
            // A permission answer or an unplugged microphone is heard by `poll`.
            recorder.set_waker(waker);
        }
        recorder.start();
        self.voice.on = Some((recorder, purpose, path));
        self.voice.loudest = f32::MIN;
        self.voice.measured = 0.0;
        self.voice.read_at = None;
        self.voice.told_muted = false;
    }

    /// Ends the recording and uses what it caught.
    pub(crate) fn voice_finish(&mut self) {
        let Some((recorder, purpose, path)) = self.voice.on.take() else { return };
        let recording = recorder.stop();
        // The file the recorder wrote, which is the one to remove whatever happens next.
        let file = recording.as_ref().map(|r| r.path.clone()).unwrap_or(path);
        let long_enough = recording.as_ref().is_ok_and(|r| r.duration >= SHORTEST);
        if !long_enough {
            let _ = std::fs::remove_file(&file);
            if let Err(why) = recording {
                self.voice_say(t!("voice_failed", why = why));
            }
            return;
        }
        // Sent, a model would make up words for it, and as a note it holds nothing to hear.
        // One not listened to for a good part is let through: something may have been said then.
        let unread = recording.as_ref().map_or(0.0, |r| r.duration - self.voice.measured);
        if unread < MUTED_AFTER && muted(self.voice.loudest, self.voice.measured) {
            let _ = std::fs::remove_file(&file);
            if !self.voice.told_muted {
                self.voice_say(t!("voice_no_sound").into());
            }
            self.rebuild();
            return;
        }
        if purpose == Purpose::Dictation && silent(self.voice.loudest) {
            let _ = std::fs::remove_file(&file);
            self.voice_say(t!("voice_nothing_heard").into());
            return;
        }
        match purpose {
            Purpose::Note => self.voice_note(&file),
            Purpose::Dictation => self.voice_dictate(file),
        }
        self.rebuild();
    }

    /// Attaches the recording as a file that goes with the message, as one picked from the disk does.
    fn voice_note(&mut self, file: &std::path::Path) {
        let bytes = std::fs::read(file);
        let _ = std::fs::remove_file(file);
        match bytes {
            Ok(bytes) if bytes.len() as u64 <= crate::MAX_FILE => {
                let name = format!("voice-{}.m4a", stamp(self.now_ms / 1000));
                session_view::composer::attachments::push_unique(&mut self.files, Attachment { mime: "audio/mp4".into(), name, bytes: bytes.into(), media: None });
            }
            Ok(_) => self.voice_say(t!("voice_too_big", mb = crate::MAX_FILE >> 20)),
            Err(e) => self.voice_say(t!("voice_failed", why = e)),
        }
    }

    /// Sends the recording to the server for its words, which are added to the draft when they arrive.
    fn voice_dictate(&mut self, file: PathBuf) {
        let api = self.api.clone();
        self.voice.transcribing = true;
        let lang = crate::text::current().id().split(['-', '_']).next().map(str::to_owned);
        let chat = self.chat.clone();
        self.spawn(async move {
            let heard = async {
                let bytes = tokio::fs::read(&file).await?;
                api.transcribe(bytes, "audio/mp4", lang.as_deref()).await
            }
            .await;
            let _ = tokio::fs::remove_file(&file).await;
            Some(Incoming::Panel(match heard {
                Ok(words) => Loaded::Dictated(chat, Ok(words)),
                Err(e) => Loaded::Dictated(chat, Err(format!("{e:#}"))),
            }))
        });
    }

    /// The words of a dictation, after what is already in the draft of the chat it was started in: that chat's
    /// kept draft when the person has moved to another meanwhile.
    pub(crate) fn voice_heard(&mut self, chat: Option<String>, heard: Result<String, String>) {
        self.voice.transcribing = false;
        match heard {
            Ok(words) if words.is_empty() => self.voice_say(t!("voice_nothing_heard").into()),
            Ok(words) if chat.is_some() && chat != self.chat => {
                if let Some(chat) = chat {
                    crate::drafts::add_to_draft(&mut self.drafts, &chat, &words, " ");
                }
                self.rebuild();
            }
            Ok(words) => {
                let draft = self.edit.text.trim_end().to_owned();
                let joined = if draft.is_empty() { words } else { format!("{draft} {words}") };
                self.edit = TextEdit::new(joined);
                self.edit.focused = true;
                self.rebuild();
            }
            Err(why) => self.voice_say(t!("voice_failed", why = why)),
        }
    }

    fn voice_say(&mut self, note: String) {
        self.note_here(note);
        self.rebuild();
    }

    /// Keeps the recording's clock moving and notices a recording that could not start or was cut off. True when
    /// the view should be drawn again.
    pub(crate) fn voice_poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let calling = self.call_poll(now, tx);
        let Some((recorder, _, _)) = &self.voice.on else { return calling };
        self.voice.loudest = self.voice.loudest.max(recorder.level().peak_db());
        // Nothing is recorded while macOS asks for the microphone or it is still opening, so that time says nothing.
        let more = covered(self.voice.read_at.replace(now), now);
        self.voice.measured = (self.voice.measured + more).min(recorder.elapsed());
        // A page over the chat ends the recording: words caught on, unseen, would surprise the person later.
        if self.screen != crate::panels::Screen::Chat {
            self.voice_finish();
            return true;
        }
        match recorder.state() {
            RecorderState::Failed(why) => {
                let denied = matches!(Recorder::permission(), MicPermission::Denied | MicPermission::Restricted);
                if let Some((_, _, path)) = self.voice.on.take() {
                    let _ = std::fs::remove_file(path);
                }
                self.voice_say(if denied { t!("voice_mic_denied").into() } else { t!("voice_failed", why = why) });
                true
            }
            // The input went away: what was caught is kept and used as if the person had stopped.
            RecorderState::Interrupted(_) => {
                self.voice_finish();
                self.voice_say(t!("voice_interrupted").into());
                true
            }
            _ => {
                // Told once, while there is still time to unmute it and say it again.
                let seconds = self.voice.measured;
                if !self.voice.told_muted && seconds >= TELL_MUTED_AFTER && muted(self.voice.loudest, seconds) {
                    self.voice.told_muted = true;
                    self.voice_say(t!("voice_no_sound").into());
                }
                tx.wake_at(now + 0.25);
                true
            }
        }
    }

    pub(crate) fn load_voice_settings(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Voice(api.voice_settings().await?)) });
    }

    pub(crate) fn voice_loaded(&mut self, settings: protocol::VoiceSettings) {
        self.voice.settings = Some(settings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dictation_that_stayed_quiet_is_silence_and_one_never_measured_is_not() {
        assert!(silent(-70.0));
        assert!(!silent(-20.0));
        assert!(!silent(f32::MIN));
    }

    #[test]
    fn a_microphone_that_gives_nothing_for_a_while_is_muted() {
        assert!(muted(-160.0, 2.0));
        // Before the recorder's first measurement it reads the same, so a short recording is not judged by it.
        assert!(!muted(-160.0, 0.8));
        assert!(!muted(f32::MIN, 20.0), "never read");
        assert!(!muted(-70.0, 20.0), "a quiet room is not a muted microphone");
        assert!(!muted(-20.0, 20.0));
    }

    #[test]
    fn time_the_level_was_not_read_for_does_not_make_a_microphone_muted() {
        // Read once at the start, then the window was covered while the person spoke for twenty seconds.
        let measured = covered(None, 100.0) + covered(Some(100.0), 120.0);
        assert!(!muted(-160.0, measured));
        let read: f64 = (0..10).map(|n| covered(Some(100.0 + f64::from(n) * 0.25), 100.25 + f64::from(n) * 0.25)).sum();
        assert!(muted(-160.0, read));
    }

    #[test]
    fn a_recording_is_named_by_the_time_it_was_made() {
        assert_eq!(stamp(0), "19700101-000000");
        // 2026-12-08 13:45:09 UTC.
        assert_eq!(stamp(1_796_737_509), "20261208-134509");
        // A leap day.
        assert_eq!(stamp(1_709_164_800), "20240229-000000");
    }

    #[test]
    fn the_clock_shows_minutes_and_seconds() {
        assert_eq!((clock(0.4).as_str(), clock(7.9).as_str(), clock(75.0).as_str()), ("0:00", "0:07", "1:15"));
    }
}
