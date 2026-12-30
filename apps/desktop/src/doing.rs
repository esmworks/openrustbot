//! What a bot is doing while its turn runs, and its being glad for a moment once the turn has ended with an answer.
//!
//! The chat shows only a bot's answer, so the line under a running turn says what it is at: the step it runs now
//! ("Komut çalıştırıyor") and, once that step has gone on for a while, for how long, so a long command reads as work
//! rather than a hang. The bot's face leads the line and works with it. When the turn ends with an answer, the bot's
//! faces are glad for a few seconds.

use crate::Host;
use crate::shell::Doing;
use crate::text::t;
use client::store::LiveTurn;
use protocol::{ChatMessage, MessageStatus, Part, ToolStatus};
use rune::Tx;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// How long a bot is glad once it has answered, in seconds.
const GLAD: f64 = 4.0;

/// How long a step goes on before the line says for how long, in seconds: a quick step would only flash a count.
const QUIET: f64 = 5.0;

/// The step a turn is at while the bot sums the conversation up, which is no tool call.
const SUMS_UP: &str = "sums-up";

/// How long a step is kept once its turn is out of sight, in seconds: a reconnect brings the turn back at the same
/// step, which goes on counting from when it began.
const KEEP: f64 = 10.0;

#[derive(Default)]
pub struct Doings {
    /// The chats whose turn runs, with the turn, as last seen.
    running: HashMap<String, Running>,
    /// The bots that have just answered, until when they are glad (on the app clock).
    glad: HashMap<String, f64>,
    /// The step each chat's running turn is at.
    steps: HashMap<String, Step>,
}

struct Running {
    bot: String,
    turn: String,
}

struct Step {
    /// The tool call the step is: the next call is a new step, even when it reads the same.
    tool: String,
    /// The bot's own words for it as they came, which can come after the call has started.
    title: Option<String>,
    words: &'static str,
    since: f64,
    /// The whole seconds the line shows, 0 while it shows none.
    shown: u64,
    /// Whether the turn was at this step when last seen, and when that was.
    current: bool,
    seen: f64,
}

impl Doings {
    /// Whether the bot has just answered.
    pub fn glad(&self, bot: &str) -> bool {
        self.glad.contains_key(bot)
    }

    fn step(&self, chat: &str) -> Option<&Step> {
        self.steps.get(chat).filter(|s| s.current)
    }

    /// What the running turn in `chat` does now, in words, if more can be said than that it works.
    pub fn words(&self, chat: &str) -> Option<&'static str> {
        self.step(chat).map(|s| s.words)
    }

    /// For how long the step in `chat` has gone on, once that is worth saying.
    pub fn elapsed(&self, chat: &str) -> Option<String> {
        self.step(chat).filter(|s| s.shown > 0).map(|s| elapsed(s.shown))
    }

    /// Notes that the turn running in `chat` is at the open tool call `at` (its id, title and name), or at none.
    fn step_at(&mut self, chat: &str, at: Option<(&str, Option<&str>, &str)>, now: f64) {
        let Some((tool, title, name)) = at else {
            self.steps.remove(chat);
            return;
        };
        match self.steps.get_mut(chat) {
            Some(step) if step.tool == tool => {
                step.current = true;
                step.seen = now;
                // The bot's words for a call it has started read in place of the tool's, and it goes on counting.
                if step.title.as_deref() != title {
                    step.title = title.map(str::to_owned);
                    step.words = words_for(title, name).unwrap_or(step.words);
                }
            }
            _ => match words_for(title, name) {
                Some(words) => {
                    let title = title.map(str::to_owned);
                    let step = Step { tool: tool.to_owned(), title, words, since: now, shown: 0, current: true, seen: now };
                    self.steps.insert(chat.to_owned(), step);
                }
                None => {
                    self.steps.remove(chat);
                }
            },
        }
    }

    /// Brings the count of the open chat's step up to `now`; when the line next shows another count.
    fn tick(&mut self, chat: Option<&str>, now: f64) -> Option<f64> {
        let step = self.steps.get_mut(chat?).filter(|s| s.current)?;
        let secs = (now - step.since).max(0.0);
        step.shown = if secs >= QUIET { secs as u64 } else { 0 };
        Some(if secs < QUIET { step.since + QUIET } else { step.since + secs.floor() + 1.0 })
    }

    /// What the line under `chat`'s turn shows of its step.
    fn seen(&self, chat: Option<&str>) -> Option<(&'static str, u64)> {
        self.step(chat?).map(|s| (s.words, s.shown))
    }
}

/// How the bot's face moves wherever it stands for the bot (a list, its page): waiting on the person while a card it
/// put to them waits for an answer in any chat, which wins over the rest as the person is the one to act; else, while
/// a turn of it runs (`working`), writing while an answer of it comes in and working (thinking, running its tools)
/// while none does; else glad for a moment once it has answered, or at rest.
pub fn face(s: &Host, bot: &str, working: bool) -> Doing {
    let asking = s.store.waiting_cards().any(|c| c.bot == bot);
    let writing = working && s.chats_of(bot).iter().filter_map(|c| s.store.live(&c.id)).any(|l| l.bot == bot && writes(l));
    pick(asking, working, writing, s.doings.glad(bot))
}

/// How the bot's face moves on the line under its turn in `chat`: as [`face`], from that chat alone, so a card or an
/// answer in another of its chats does not show there.
pub fn face_in(s: &Host, bot: &str, chat: &str) -> Doing {
    let asking = s.store.waiting_cards().any(|c| c.bot == bot && c.place() == chat);
    let live = s.store.live(chat).filter(|l| l.bot == bot);
    pick(asking, live.is_some(), live.is_some_and(writes), s.doings.glad(bot))
}

fn pick(asking: bool, working: bool, writing: bool, glad: bool) -> Doing {
    match (asking, working, writing, glad) {
        (true, ..) => Doing::Asking,
        (_, true, true, _) => Doing::Writing,
        (_, true, false, _) => Doing::Working,
        (.., true) => Doing::Done,
        _ => Doing::Idle,
    }
}

/// Whether a running turn is writing its answer now: its last part is words, not a call or a thought, and it does not
/// sum the conversation up after them.
fn writes(live: &LiveTurn) -> bool {
    !live.summing_up && matches!(live.parts.iter().rev().find(|p| !matches!(p, Part::Message { .. })), Some(Part::Text { text }) if !text.trim().is_empty())
}

/// "12 sn", "1 dk 5 sn".
fn elapsed(secs: u64) -> String {
    if secs < 60 { t!("doing_elapsed_secs", secs = secs) } else { t!("doing_elapsed_mins", mins = secs / 60, secs = secs % 60) }
}

/// What a running turn is at: the conversation summed up, which nothing else goes on beside, or its open tool call.
fn at_now(live: &LiveTurn) -> Option<(&str, Option<&str>, &str)> {
    if live.summing_up { Some((SUMS_UP, None, SUMS_UP)) } else { open_tool(&live.parts) }
}

/// The tool call a running turn is at (its id, title and name): the one it started last, while it runs and until the
/// bot writes its answer or puts a card to the person after it. Once the call has ended the bot thinks over what it
/// gave, which says no more than that it works.
fn open_tool(parts: &[Part]) -> Option<(&str, Option<&str>, &str)> {
    let i = parts.iter().rposition(|p| matches!(p, Part::Tool { .. }))?;
    let Part::Tool { id, name, status, title, .. } = parts.get(i)? else { return None };
    if matches!(status, ToolStatus::Completed | ToolStatus::Failed) {
        return None;
    }
    let answered = parts.get(i + 1..)?.iter().any(|p| match p {
        Part::Text { text } => !text.trim().is_empty(),
        Part::Card { .. } | Part::File { .. } => true,
        _ => false,
    });
    (!answered).then_some((id.as_str(), title.as_deref(), name.as_str()))
}

/// The words for a step: the bot's own when it gave some, else what running that tool is.
fn words_for(title: Option<&str>, name: &str) -> Option<&'static str> {
    title.map(str::trim).filter(|t| !t.is_empty()).and_then(|t| kept(short(t))).or_else(|| tool_words(name))
}

/// The most of a bot's words for a step the line shows, so a long one stays on it.
const LONGEST: usize = 60;

fn short(words: &str) -> String {
    if words.chars().count() <= LONGEST {
        return words.to_owned();
    }
    let cut: String = words.chars().take(LONGEST - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What running the tool `name` is, in words, for the tools each engine names.
fn tool_words(name: &str) -> Option<&'static str> {
    if let Some((server, _)) = name.strip_prefix("mcp__").and_then(|r| r.split_once("__")) {
        // The app's own tools are how a bot asks and shows things to the person: what they do shows on its own.
        if server == "openrustbot" {
            return None;
        }
        return kept(t!("doing_uses_server", server = server));
    }
    Some(match name {
        "Bash" | "bash" => t!("doing_bash"),
        "Read" | "Grep" | "Glob" | "LS" | "NotebookRead" | "read" | "grep" | "glob" | "list" => t!("doing_read"),
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "edit" => t!("doing_write"),
        "WebFetch" | "WebSearch" | "webfetch" | "websearch" => t!("doing_web"),
        "Task" | "Agent" => t!("doing_agent"),
        SUMS_UP => t!("doing_sums_up"),
        _ => return None,
    })
}

/// The most different words [`kept`] holds.
const KEPT_MOST: usize = 512;

/// Words made once and kept for the run of the app, as the line under a turn takes words that last. Bots name each
/// step anew, so only the first [`KEPT_MOST`] different ones are kept, which holds what they take to well under a
/// megabyte however long the app runs; past those, a step reads as its tool.
fn kept(words: String) -> Option<&'static str> {
    static KEPT: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut kept = KEPT.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&words) = kept.get(&words) {
        return Some(words);
    }
    if kept.len() >= KEPT_MOST {
        return None;
    }
    let leaked: &'static str = Box::leak(words.clone().into_boxed_str());
    kept.insert(words, leaked);
    Some(leaked)
}

/// Whether `turn` ended with an answer: its message is saved as done. Any earlier turn's answer says nothing of it,
/// as when a reconnect takes the running turn out of sight for a moment.
fn answered(messages: &[ChatMessage], turn: &str) -> bool {
    messages.iter().rev().find(|m| m.turn.as_deref() == Some(turn)).is_some_and(|m| m.status == MessageStatus::Done)
}

/// Brings what bots are doing up to date; true when the view shows something else for it.
pub fn poll(s: &mut Host, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let running: HashMap<String, Running> = s
        .store
        .chats()
        .iter()
        .filter_map(|c| s.store.live(&c.id).map(|l| (c.id.clone(), Running { bot: l.bot.clone(), turn: l.turn.clone() })))
        .collect();
    // A turn that ended with an answer and no card waiting on the person.
    let answered: Vec<String> = s
        .doings
        .running
        .iter()
        .filter(|(chat, r)| {
            !running.contains_key(*chat) && answered(s.store.messages(chat), &r.turn) && s.store.waiting_card(chat).is_none()
        })
        .map(|(_, r)| r.bot.clone())
        .collect();
    for bot in answered {
        s.doings.glad.insert(bot, now + GLAD);
        changed = true;
    }
    // A bot that is at work again is no longer glad about the last turn.
    for r in running.values() {
        changed |= s.doings.glad.remove(&r.bot).is_some();
    }
    s.doings.running = running;
    let before = s.doings.glad.len();
    s.doings.glad.retain(|_, until| *until > now);
    changed |= s.doings.glad.len() != before;
    if let Some(next) = s.doings.glad.values().copied().reduce(f64::min) {
        tx.wake_at(next);
    }

    let open = s.chat.clone();
    let was = s.doings.seen(open.as_deref());
    let (store, doings) = (&s.store, &mut s.doings);
    for step in doings.steps.values_mut() {
        step.current = false;
    }
    for chat in store.chats() {
        let Some(live) = store.live(&chat.id) else { continue };
        // A card waiting on the person says so on the line itself.
        let at = if store.waiting_card(&chat.id).is_some() { None } else { at_now(live) };
        doings.step_at(&chat.id, at, now);
    }
    // A step whose turn is out of sight waits a moment for it to come back.
    doings.steps.retain(|_, step| step.current || now - step.seen < KEEP);
    if let Some(next) = doings.tick(open.as_deref(), now) {
        tx.wake_at(next);
    }
    changed || doings.seen(open.as_deref()) != was
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str, name: &str, status: ToolStatus) -> Part {
        Part::Tool { id: id.into(), name: name.into(), status, title: None, error: None }
    }

    fn live(parts: Vec<Part>) -> LiveTurn {
        LiveTurn { turn: "t".into(), bot: "b".into(), parts, writing: None, summing_up: false }
    }

    fn step_words(parts: &[Part]) -> Option<&'static str> {
        let (_, title, name) = open_tool(parts)?;
        words_for(title, name)
    }

    #[test]
    fn waiting_on_the_person_wins_then_writing_then_working_then_glad() {
        assert_eq!(pick(true, true, true, false), Doing::Asking);
        assert_eq!(pick(true, false, false, true), Doing::Asking);
        assert_eq!(pick(false, true, true, false), Doing::Writing);
        assert_eq!(pick(false, true, false, true), Doing::Working);
        assert_eq!(pick(false, false, false, true), Doing::Done);
        assert_eq!(pick(false, false, false, false), Doing::Idle);
    }

    #[test]
    fn a_turn_writes_only_while_its_last_part_is_words() {
        let words = |t: &str| Part::Text { text: t.into() };
        assert!(writes(&live(vec![tool("1", "Bash", ToolStatus::Completed), words("Tamam")])));
        assert!(!writes(&live(vec![words("Bakıyorum"), tool("1", "Bash", ToolStatus::Running)])), "a call after its words is work");
        assert!(!writes(&live(vec![words("  ")])));
        assert!(!writes(&live(vec![])));
    }

    #[test]
    fn a_turn_that_sums_the_conversation_up_says_so_and_for_how_long() {
        crate::text::for_tests();
        let mut turn = live(vec![Part::Text { text: "Bakıyorum".into() }]);
        turn.summing_up = true;
        assert!(!writes(&turn));
        let mut d = Doings::default();
        d.step_at("c", at_now(&turn), 0.0);
        d.step_at("c", at_now(&turn), 70.0);
        d.tick(Some("c"), 70.0);
        assert_eq!((d.words("c"), d.elapsed("c").as_deref()), (Some("Konuşmayı özetliyor, bir iki dakika sürebilir"), Some("1 dk 10 sn")));
        turn.summing_up = false;
        d.step_at("c", at_now(&turn), 71.0);
        assert_eq!(d.words("c"), None);
    }

    #[test]
    fn the_line_says_the_step_the_bot_is_at_until_it_answers() {
        crate::text::for_tests();
        let running = |name| tool("t", name, ToolStatus::Running);
        assert_eq!(step_words(&[running("Bash")]), Some("Komut çalıştırıyor"));
        assert_eq!(step_words(&[running("read")]), Some("Dosyalara bakıyor"));
        // A thought after the step keeps it, so the line does not flap between them.
        let thought = Part::Thought { text: String::new(), started_at: 1, ended_at: None };
        assert_eq!(step_words(&[running("WebSearch"), thought]), Some("Web'de arıyor"));
        // Once it writes its answer, the line no longer names a step.
        assert_eq!(step_words(&[running("Bash"), Part::Text { text: "Disk".into() }]), None);
        assert_eq!(step_words(&[Part::Text { text: "Bakıyorum".into() }]), None);
    }

    #[test]
    fn a_step_that_has_ended_leaves_the_line_to_say_the_bot_works() {
        assert_eq!(step_words(&[tool("t", "Bash", ToolStatus::Completed)]), None);
        assert_eq!(step_words(&[tool("t", "Bash", ToolStatus::Failed)]), None);
    }

    #[test]
    fn the_bots_own_words_for_a_step_come_first_and_stay_short() {
        crate::text::for_tests();
        let titled = |title: &str| Part::Tool {
            id: "t".into(),
            name: "Bash".into(),
            status: ToolStatus::Running,
            title: Some(title.into()),
            error: None,
        };
        assert_eq!(step_words(&[titled("Checking the disk space")]), Some("Checking the disk space"));
        assert_eq!(step_words(&[titled("  ")]), Some("Komut çalıştırıyor"));
        let long = step_words(&[titled(&"a".repeat(80))]).unwrap();
        assert_eq!(long.chars().count(), LONGEST);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn a_connected_app_is_named_and_the_apps_own_tools_say_nothing_more() {
        crate::text::for_tests();
        let running = |name| tool("t", name, ToolStatus::Running);
        assert_eq!(step_words(&[running("mcp__notion__search")]), Some("notion kullanıyor"));
        assert_eq!(step_words(&[running("mcp__openrustbot__ask_user")]), None);
        assert_eq!(step_words(&[running("TodoWrite")]), None);
    }

    #[test]
    fn how_long_reads_in_seconds_then_minutes() {
        crate::text::for_tests();
        assert_eq!(elapsed(12), "12 sn");
        assert_eq!(elapsed(65), "1 dk 5 sn");
    }

    #[test]
    fn a_step_counts_from_its_own_call_wherever_the_person_looks() {
        crate::text::for_tests();
        let mut d = Doings::default();
        d.step_at("c", Some(("t1", None, "Bash")), 0.0);
        // Looking at another chat for a while leaves the count running.
        assert_eq!(d.tick(Some("other"), 7.0), None);
        d.step_at("c", Some(("t1", None, "Bash")), 7.0);
        d.tick(Some("c"), 7.0);
        assert_eq!(d.elapsed("c").as_deref(), Some("7 sn"));
        // The bot's own words for the call, coming after it started, take the line and the count goes on.
        d.step_at("c", Some(("t1", Some("Checking the disk"), "Bash")), 8.0);
        d.tick(Some("c"), 8.0);
        assert_eq!((d.words("c"), d.elapsed("c").as_deref()), (Some("Checking the disk"), Some("8 sn")));
        // The next call starts its own count, though it reads the same.
        d.step_at("c", Some(("t2", Some("Checking the disk"), "Bash")), 9.0);
        d.tick(Some("c"), 9.0);
        assert_eq!((d.words("c"), d.elapsed("c")), (Some("Checking the disk"), None));
    }

    #[test]
    fn only_the_turns_own_answer_makes_the_bot_glad() {
        let reply = |turn: &str, status| ChatMessage {
            id: format!("m-{turn}"),
            chat: "c".into(),
            author: protocol::Author::Bot { id: "b".into(), name: "B".into() },
            parts: vec![Part::Text { text: "Tamam".into() }],
            created_at: 1,
            turn: Some(turn.into()),
            client_nonce: None,
            status,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        };
        let earlier = [reply("t1", MessageStatus::Done)];
        // The turn running now has not answered, whatever the one before it did.
        assert!(!answered(&earlier, "t2"));
        assert!(answered(&[reply("t1", MessageStatus::Done), reply("t2", MessageStatus::Done)], "t2"));
        assert!(!answered(&[reply("t2", MessageStatus::Failed)], "t2"));
    }
}
