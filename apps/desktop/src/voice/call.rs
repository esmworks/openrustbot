//! A live voice call with the chat's bot, from the composer: the microphone streams to the server, which talks with the
//! person's live voice, and what the voice says plays as it comes. What the person asks goes to the chat as their
//! message and the bot works on it there, so the chat shows the call's requests and answers as they happen.
//!
//! This computer cancels no echo, so while the voice speaks, and a moment after, the microphone sends silence: on
//! speakers the voice would hear itself and answer itself. Talking over the voice therefore waits for it to finish.
//! A call from the composer ends when the person leaves the chat. One started from the strip at the top of the screen
//! (`island`) belongs to no window: it goes on whatever the window shows, and closed, until the person ends it there.

use super::AUDIO_LINES;
use crate::Host;
use crate::text::t;
use client::{CallEvent, CallLine};
use protocol::{CallEnd, CallSays};
use rune::{AudioInputConfig, AudioInputStream, AudioOutput, AudioOutputSpec, El, SampleFormat, Tx, icon, row, text};
use session_view::focus::FocusExt;
use session_view::palette::Pal;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

lucide_icon!(
    PHONE,
    "lb-phone",
    r#"<path d="M13.832 16.568a1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2A18 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 6.392 6.384"/>"#
);
lucide_icon!(
    PHONE_OFF,
    "lb-phone-off",
    r#"<path d="M10.1 13.9a14 14 0 0 0 3.732 2.668 1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2 18 18 0 0 1-12.728-5.272"/><path d="M22 2 2 22"/><path d="M4.76 13.582A18 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 .244.473"/>"#
);

/// How often the microphone is read and sent.
const EVERY: Duration = Duration::from_millis(20);
/// How long after the voice stops the microphone stays silent, while the room's echo dies away.
const ECHO_TAIL: Duration = Duration::from_millis(300);

/// A call in progress.
pub(crate) struct Call {
    chat: String,
    /// It was started from the strip, which shows it and says how it ended.
    strip: bool,
    line: CallLine,
    shared: Arc<Mutex<Shared>>,
    /// When it began, in Unix milliseconds.
    began: i64,
    output: AudioOutput,
    voice: Playback,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Call {
    fn drop(&mut self) {
        self.line.hang_up();
        self.output.flush();
        // The call's own task ends once the server says the call ended; the microphone's stops now.
        if let Some(mic) = self.tasks.first() {
            mic.abort();
        }
    }
}

/// What the call's task tells the window.
#[derive(Default)]
struct Shared {
    ready: bool,
    /// Requests sent to the bot, and those it answered.
    asked: u32,
    answered: u32,
    ended: Option<Result<(CallEnd, Option<String>), String>>,
    /// What was said last, and whether the person said it.
    words: String,
    by_person: bool,
    /// The person's message the bot answered last, until they ask again.
    answer_to: Option<String>,
}

/// The most of the last words kept, in characters: more than the strip shows.
const WORDS_KEPT: usize = 600;

impl Shared {
    /// A piece of what one side says: it goes on with that side's words, or begins them once the other had spoken.
    fn say(&mut self, by_person: bool, piece: &str) {
        if self.by_person != by_person {
            self.words.clear();
            self.by_person = by_person;
        }
        self.words.push_str(piece);
        let over = self.words.chars().count().saturating_sub(WORDS_KEPT);
        if over > 0 {
            self.words = self.words.chars().skip(over).collect();
        }
    }

    fn doing(&self, speaking: bool) -> &'static str {
        if !self.ready {
            t!("call_connecting")
        } else if self.asked > self.answered {
            t!("call_working")
        } else if speaking {
            t!("call_speaking")
        } else {
            t!("call_listening")
        }
    }
}

/// A call as the strip follows it, on its own clock: the window may be closed.
#[derive(Clone)]
pub(crate) struct Live {
    pub(crate) chat: String,
    shared: Arc<Mutex<Shared>>,
    voice: Playback,
    began: i64,
}

/// What the strip shows of a call at a moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub(crate) clock: String,
    pub(crate) doing: &'static str,
    pub(crate) speaking: bool,
    pub(crate) words: String,
    pub(crate) by_person: bool,
}

impl Live {
    /// A talk in `chat` that says nothing.
    #[cfg(test)]
    pub(crate) fn silent(chat: &str) -> Self {
        Live { chat: chat.to_owned(), shared: Arc::default(), voice: Playback::new(), began: 0 }
    }

    /// The person's message the bot answered last, until they ask again.
    pub(crate) fn answer_to(&self) -> Option<String> {
        self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).answer_to.clone()
    }

    pub(crate) fn look(&self, now_ms: i64) -> Look {
        let speaking = self.voice.playing();
        let shared = self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Look {
            clock: super::clock((now_ms - self.began) as f64 / 1000.0),
            doing: shared.doing(speaking),
            speaking,
            words: shared.words.trim().to_owned(),
            by_person: shared.by_person,
        }
    }
}

impl PartialEq for Live {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").field("chat", &self.chat).finish_non_exhaustive()
    }
}

impl Call {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn in_chat(&self, chat: Option<&str>) -> bool {
        chat == Some(self.chat.as_str())
    }
}

/// Whether this computer can call: a window with a microphone and speakers.
fn supported() -> bool {
    !rune::is_headless() && cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux"))
}

/// The call button, when the person chose a live voice; while a call is on in this chat, its bar instead.
pub(crate) fn button(s: &Host, p: &Pal) -> Option<El> {
    if let Some(call) = s.voice.call.as_ref().filter(|c| c.in_chat(s.chat.as_deref())) {
        return Some(bar(s, p, call));
    }
    let live = s.voice.settings.as_ref().is_some_and(|v| !v.live.is_empty());
    if !supported() || !live || s.chat.is_none() {
        return None;
    }
    let label = t!("call_start");
    Some(
        row()
            .key("call")
            .role("button")
            .label(label.to_owned())
            .help(label.to_owned())
            .w(32.0)
            .h(32.0)
            .mr(2.0)
            .radius(16.0)
            .center()
            .focus_inset(p)
            .hover(p.hover)
            .press(p.pressed)
            .child(icon(&PHONE, 16.0).color(p.icon_muted))
            .on_press(|s: &mut Host, tx: &mut Tx| {
                s.call_start();
                tx.instant();
            }),
    )
}

/// The call's bar: how long it runs, what it does now, and the button that hangs up.
fn bar(s: &Host, p: &Pal, call: &Call) -> El {
    let shared = call.lock();
    let speaking = call.voice.playing();
    let doing = shared.doing(speaking).to_owned();
    drop(shared);
    let label = t!("call_end");
    row()
        .key("call")
        .h(32.0)
        .mr(2.0)
        .pl(10.0)
        .gap(8.0)
        .radius(16.0)
        .center_y()
        .fill(p.layer3)
        .child(icon(&AUDIO_LINES, 16.0).color(if speaking { p.accent } else { p.icon }))
        .child(text(super::clock((s.now_ms - call.began) as f64 / 1000.0)).color(p.icon))
        .child(text(doing).color(p.muted))
        .child(
            row()
                .key("call-end")
                .role("button")
                .label(label.to_owned())
                .help(label.to_owned())
                .w(32.0)
                .h(32.0)
                .radius(16.0)
                .center()
                .focus_inset(p)
                .hover(p.hover)
                .press(p.pressed)
                .child(icon(&PHONE_OFF, 16.0).color(p.icon))
                .on_press(|s: &mut Host, tx: &mut Tx| {
                    s.call_end(None);
                    tx.instant();
                }),
        )
}

/// The voice's audio on its way to the speakers. What arrives waits here until the output has room for it (the voice
/// can send faster than it speaks, and the output holds a few seconds), and it is timed as it arrives: each piece
/// plays after the one before it for as long as its samples last. The voice is speaking until its last piece with
/// sound in it has played. A live voice sends all through the call, silence while it listens, so the audio coming
/// does not say it speaks; and the output's own queue is not asked, as it can keep reporting frames once the voice
/// has finished. Either way the microphone would stay silent for the rest of the call.
#[derive(Clone)]
struct Playback(Arc<Mutex<Queued>>);

/// Below this the voice's samples are silence: speech peaks far above it.
const SOUND: u16 = 500;

struct Queued {
    /// 16-bit mono audio not yet in the output.
    waiting: std::collections::VecDeque<u8>,
    /// When all the audio that arrived has played.
    ends: Instant,
    /// When the last piece with sound in it has played.
    spoken: Instant,
}

impl Playback {
    fn new() -> Self {
        let now = Instant::now();
        Self(Arc::new(Mutex::new(Queued { waiting: Default::default(), ends: now, spoken: now })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Queued> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The voice sent `audio`.
    fn arrived(&self, output: &AudioOutput, audio: &[u8]) {
        self.heard(audio);
        self.feed(output);
    }

    /// Queues `audio` and times it.
    fn heard(&self, audio: &[u8]) {
        let sound = audio.as_chunks::<2>().0.iter().any(|s| i16::from_le_bytes(*s).unsigned_abs() > SOUND);
        let lasts = Duration::from_secs_f64(audio.len() as f64 / 2.0 / f64::from(protocol::CALL_RATE));
        {
            let mut q = self.lock();
            q.waiting.extend(audio);
            q.ends = q.ends.max(Instant::now()) + lasts;
            if sound {
                q.spoken = q.ends;
            }
        }
    }

    /// Moves what waits into the output, as much as it has room for.
    fn feed(&self, output: &AudioOutput) {
        let mut q = self.lock();
        while !q.waiting.is_empty() {
            let accepted = output.push_bytes(q.waiting.make_contiguous()).unwrap_or(0);
            if accepted == 0 {
                break;
            }
            q.waiting.drain(..accepted);
        }
    }

    /// The person spoke over the voice: what it was saying goes.
    fn stop(&self, output: &AudioOutput) {
        let mut q = self.lock();
        output.flush();
        q.waiting.clear();
        q.ends = Instant::now();
        q.spoken = q.ends;
    }

    fn playing(&self) -> bool {
        Instant::now() < self.lock().spoken
    }
}

/// The microphone's samples as the call sends them: 16-bit little-endian PCM.
fn pcm(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes()).collect()
}

/// What the person is told when a call ends, by why it ended; nothing for a hang-up of their own.
fn ended_words(ended: &Result<(CallEnd, Option<String>), String>) -> Option<String> {
    Some(match ended {
        Ok((CallEnd::HungUp, _)) => return None,
        Ok((CallEnd::TimeUp, _)) => t!("call_ended_time").into(),
        Ok((CallEnd::Quiet, _)) => t!("call_ended_quiet").into(),
        Ok((CallEnd::Failed, Some(why))) => t!("call_failed", why = why),
        Err(why) => t!("call_failed", why = why),
        Ok(_) => t!("call_ended").into(),
    })
}

impl Host {
    /// Starts a call in the chat on screen.
    fn call_start(&mut self) {
        if let Some(chat) = self.chat.clone() {
            self.call_in(chat, false);
        }
    }

    /// The call the strip shows.
    pub(crate) fn strip_live(&self) -> Option<Live> {
        let call = self.voice.call.as_ref().filter(|c| c.strip)?;
        Some(Live { chat: call.chat.clone(), shared: call.shared.clone(), voice: call.voice.clone(), began: call.began })
    }

    /// Whether the microphone is in use here, by a call or a recording.
    pub(crate) fn mic_busy(&self) -> bool {
        self.voice.call.is_some() || self.voice.on.is_some()
    }

    /// Whether a live voice is chosen; not known until the settings have come, and the server says it then.
    pub(crate) fn no_live_voice(&self) -> bool {
        self.voice.settings.as_ref().is_some_and(|v| v.live.is_empty())
    }

    /// Says why a call did not start or how it ended, where it was started.
    fn call_say(&mut self, strip: bool, words: String) {
        if strip {
            crate::island::say(words, false);
        } else {
            self.voice_say(words);
        }
    }

    /// Starts a call in `chat`, from the strip or from the chat's composer.
    pub(crate) fn call_in(&mut self, chat: String, strip: bool) {
        if self.mic_busy() {
            return;
        }
        let (Some(rt), Some(waker)) = (self.runtime.as_ref().map(|r| r.handle().clone()), self.waker.clone()) else { return };
        match rune::Recorder::permission() {
            rune::MicPermission::Denied | rune::MicPermission::Restricted => return self.call_say(strip, t!("voice_mic_denied").into()),
            // The first call asks for the microphone; `call_poll` starts it once the person answered.
            rune::MicPermission::Undetermined => {
                self.voice.call_asked = Some((chat, strip));
                rune::Recorder::request_permission(move |_| waker());
                return;
            }
            _ => {}
        }
        let output = match AudioOutput::open(AudioOutputSpec::new(SampleFormat::I16, protocol::CALL_RATE, 1).app_name("OpenRustBot").stream_name("Call")) {
            Ok(o) => o,
            Err(e) => return self.call_say(strip, t!("call_failed", why = e)),
        };
        let mic = match AudioInputStream::open(AudioInputConfig::new(protocol::CALL_RATE, 1)) {
            Ok(m) => m,
            Err(e) => return self.call_say(strip, t!("call_failed", why = e)),
        };
        output.play();
        let (line, feed) = CallLine::new();
        let shared = Arc::new(Mutex::new(Shared::default()));
        // The microphone, read every few milliseconds and sent; silence while the voice speaks, so it does not hear
        // itself.
        let voice = Playback::new();
        let (sending, voice_now, output_now) = (line.clone(), voice.clone(), output.clone());
        let pump = rt.spawn(async move {
            let mut every = tokio::time::interval(EVERY);
            let mut samples = vec![0.0f32; protocol::CALL_RATE as usize / 10];
            let mut spoke = Instant::now() - ECHO_TAIL;
            loop {
                every.tick().await;
                voice_now.feed(&output_now);
                let n = mic.try_read_samples(&mut samples);
                if n == 0 {
                    continue;
                }
                if voice_now.playing() {
                    spoke = Instant::now();
                }
                let heard = samples.get(..n).unwrap_or_default();
                sending.send_audio(if spoke.elapsed() < ECHO_TAIL { vec![0; n * 2] } else { pcm(heard) });
            }
        });
        let (api, told, played, wake, heard) = (self.api.clone(), shared.clone(), output.clone(), waker.clone(), voice.clone());
        let on_chat = chat.clone();
        let task = rt.spawn(async move {
            let tell = |change: &dyn Fn(&mut Shared)| {
                change(&mut told.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
                wake();
            };
            let done = api
                .voice_call(&on_chat, feed, |event| match event {
                    CallEvent::Audio(audio) => {
                        if audio.len() % 2 == 0 {
                            heard.arrived(&played, audio);
                        }
                    }
                    CallEvent::Said(CallSays::Ready) => tell(&|s| s.ready = true),
                    CallEvent::Said(CallSays::Interrupted) => heard.stop(&played),
                    CallEvent::Said(CallSays::Asked { .. }) => tell(&|s| {
                        s.asked += 1;
                        s.answer_to = None;
                    }),
                    CallEvent::Said(CallSays::Answered { message }) => tell(&|s| {
                        s.answered += 1;
                        s.answer_to = Some(message.clone());
                    }),
                    CallEvent::Said(CallSays::Ended { reason, detail }) => tell(&|s| s.ended = Some(Ok((reason, detail.clone())))),
                    CallEvent::Said(CallSays::Heard { text }) => tell(&|s| s.say(true, &text)),
                    CallEvent::Said(CallSays::Spoken { text }) => tell(&|s| s.say(false, &text)),
                    CallEvent::Said(_) => {}
                })
                .await;
            tell(&|s| {
                if s.ended.is_none() {
                    s.ended = Some(match &done {
                        Ok(()) => Ok((CallEnd::VoiceClosed, None)),
                        Err(e) => Err(format!("{e:#}")),
                    });
                }
            });
        });
        self.voice.call = Some(Call { chat, strip, line, shared, began: crate::now_ms(), output, voice, tasks: vec![pump, task] });
        crate::island::feed(self);
        self.rebuild();
    }

    /// Hangs up, and says why the call ended when the person did not end it.
    pub(crate) fn call_end(&mut self, ended: Option<Result<(CallEnd, Option<String>), String>>) {
        let Some(call) = self.voice.call.take() else { return };
        let strip = call.strip;
        drop(call);
        crate::island::feed(self);
        if let Some(words) = ended.as_ref().and_then(ended_words) {
            self.call_say(strip, words);
        }
        self.rebuild();
    }

    /// Ends a call that ended, or whose chat the person left; keeps its clock moving. Whether anything changed.
    pub(crate) fn call_poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        if self.voice.call_asked.is_some() && rune::Recorder::permission() != rune::MicPermission::Undetermined {
            // Started from the strip, or from the chat it was asked in, still on screen; `call_in` says a refusal.
            if let Some((chat, strip)) = self.voice.call_asked.take()
                && (strip || (Some(&chat) == self.chat.as_ref() && self.screen == crate::panels::Screen::Chat))
            {
                self.call_in(chat, strip);
            }
            return true;
        }
        let Some(call) = &self.voice.call else { return false };
        let ended = call.lock().ended.take();
        let strip = call.strip;
        // A call on the strip is seen and ended there, so it does not outlive the strip.
        let left = if call.strip { !self.prefs.island } else { self.screen != crate::panels::Screen::Chat || !call.in_chat(self.chat.as_deref()) };
        if let Some(ended) = ended {
            self.call_end(Some(ended));
            return true;
        }
        if left {
            self.call_end(Some(Ok((CallEnd::HungUp, None))));
            return true;
        }
        // The strip writes the bot's answer below the talk, and the talk is where it learns that there is one.
        if strip {
            crate::island::feed(self);
        }
        tx.wake_at(now + 0.5);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_voices_silence_leaves_the_microphone_open_and_its_words_close_it() {
        let voice = Playback::new();
        let tenth = protocol::CALL_RATE as usize / 10;
        voice.heard(&vec![0u8; tenth * 2]);
        assert!(!voice.playing());
        let words: Vec<u8> = (0..tenth).flat_map(|i| (if i % 2 == 0 { 4000i16 } else { -4000 }).to_le_bytes()).collect();
        voice.heard(&words);
        assert!(voice.playing());
    }

    #[test]
    fn the_microphone_is_sent_as_sixteen_bit_little_endian_samples() {
        assert_eq!(pcm(&[0.0, 1.0, -1.0, 2.0]), vec![0, 0, 0xff, 0x7f, 0x01, 0x80, 0xff, 0x7f]);
    }

    #[test]
    fn the_last_words_are_one_sides_and_go_on_until_the_other_speaks() {
        let mut shared = Shared::default();
        shared.say(true, "Read my ");
        shared.say(true, "mail");
        assert_eq!((shared.words.as_str(), shared.by_person), ("Read my mail", true));
        shared.say(false, "Two came");
        assert_eq!((shared.words.as_str(), shared.by_person), ("Two came", false));
        shared.say(false, &"é".repeat(WORDS_KEPT));
        assert_eq!(shared.words.chars().count(), WORDS_KEPT);
    }

    #[test]
    fn a_call_the_person_hung_up_says_nothing_more() {
        assert_eq!(ended_words(&Ok((CallEnd::HungUp, None))), None);
        assert!(ended_words(&Ok((CallEnd::TimeUp, None))).is_some());
        assert!(ended_words(&Err("no route".into())).is_some_and(|w| w.contains("no route")));
    }
}
