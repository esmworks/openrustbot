//! What the tools need to know of a chat's running turn: whether a person's message started it, the routine run it
//! is, how many steps of bots writing to bots led to it and what it may still send them, and whose words are among
//! those that started it (a published page's, or a script's with an ask key). The runner records it as a turn starts
//! (`runner`); the tools and cards read it here.

use crate::App;
use crate::runner::{Budget, Refused, Runners};

/// What a turn hands on to every turn it leads to: a bot it writes to, a thread it opens, and their answers back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks {
    /// Words sent with an ask key are among those that started it, or a turn they started led to it (`asked_words`).
    pub asked: bool,
    /// A turn in a shared chat (`hub::together`) led to it: those the chat is shared with may have asked for it, and
    /// read what comes of it.
    pub shared: bool,
}

/// The marks of what the turn in `chat` leads to.
pub(crate) async fn passed_on(app: &App, chat: &str) -> Marks {
    Marks { asked: app.runners.asked(chat), shared: others_read(app, chat).await }
}

/// Whether others than the person may have asked for what the turn in `chat` does, and read what comes of it: in a
/// shared chat, and in work that began in one, whose answer goes back there. A thread's chat and a task's are known by
/// where they came from, so that work woken in them later is held the same.
pub(crate) async fn others_read(app: &App, chat: &str) -> bool {
    if app.runners.marks(chat).shared || app.hub.read_together(chat).await {
        return true;
    }
    let from: Result<Vec<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT thread_of FROM chats WHERE id = ?1 AND thread_of IS NOT NULL UNION SELECT asked_from FROM tasks WHERE chat = ?1 AND asked_from IS NOT NULL")
            .bind(chat)
            .fetch_all(&app.hub.read)
            .await;
    match from {
        Ok(from) => {
            for c in &from {
                if app.hub.read_together(c).await {
                    return true;
                }
            }
            false
        }
        // Not known, so held as if they did.
        Err(e) => {
            tracing::warn!(chat, "cannot read where a chat's work came from: {e:#}");
            true
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TurnInfo {
    pub(crate) depth: u32,
    /// A person's message started it, so a person reads the chat now (not another bot or a routine).
    pub(crate) person: bool,
    /// Messages to other bots sent from this turn.
    pub(crate) sent: u32,
    pub(crate) budget: Budget,
    /// The routine run it is, if one.
    pub(crate) run: Option<String>,
    /// A published page's words are among those that started it (`this_mac`).
    pub(crate) page: bool,
    /// The chats its answer is owed to, nearest first (`bot_answers`).
    pub(crate) owed: Vec<String>,
    /// It gave work to another bot whose answer comes back later.
    pub(crate) passed_work: bool,
    pub(crate) marks: Marks,
    /// It goes on with a turn that was cut off or ran out of steps: the same work, not a new message of the person's.
    pub(crate) continues: bool,
}

impl TurnInfo {
    /// See [`Runners::card_answerable`].
    pub(crate) fn card_answerable(&self) -> bool {
        self.person || self.depth > 0
    }

    pub(crate) fn new(depth: u32, budget: Option<Budget>) -> Self {
        let budget = budget.unwrap_or_else(|| std::sync::Arc::new(crate::tools::SENDS_IN_ALL.into()));
        TurnInfo { depth, person: true, sent: 0, budget, run: None, page: false, owed: vec![], passed_work: false, marks: Marks::default(), continues: false }
    }

    /// A turn the agent started on its own; no person asked it. `marks` are those of the turn it goes on from.
    pub(crate) fn unasked(marks: Marks) -> Self {
        TurnInfo { person: false, marks, ..TurnInfo::new(0, None) }
    }
}

impl Runners {
    /// Whether any chat's turn is running now.
    pub fn any_running(&self) -> bool {
        !self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty()
    }

    /// Records the chat's turn as running, and keeps it as the chat's last: what runs in the chat after it until the
    /// next turn keeps its marks and writes to bots under its depth and budget.
    pub(crate) fn begin(&self, chat: &str, info: TurnInfo) {
        self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned(), info.clone());
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned(), info);
    }

    /// Gives the chat's last turn the marks it had, for a turn a restart cut that goes on.
    pub(crate) fn mark_last(&self, chat: &str, marks: Marks) {
        let mut last = self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        last.entry(chat.to_owned()).or_insert_with(|| TurnInfo::unasked(marks)).marks = marks;
    }

    /// Whether words sent with an ask key started the chat's running turn or led to it, or, with no turn running, its
    /// last one: work that turn set going may still call a tool after it ended (`asked_words`).
    pub(crate) fn asked(&self, chat: &str) -> bool {
        self.marks(chat).asked
    }

    /// The marks of the chat's running turn or, with none running, of its last one.
    pub(crate) fn marks(&self, chat: &str) -> Marks {
        let running = self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).map(|t| t.marks);
        running.unwrap_or_else(|| self.last_marks(chat))
    }

    /// The marks of the chat's last turn, for a continue or an answer the agent begins on its own after it.
    pub(crate) fn last_marks(&self, chat: &str) -> Marks {
        self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).map(|t| t.marks).unwrap_or_default()
    }

    /// The words about to be handed to `chat` without their messages include some sent with an ask key: the turn that
    /// takes them is marked so.
    pub(crate) fn hold_asked(&self, chat: &str) {
        self.asked_held.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned());
    }

    /// Whether the chat's running turn is a routine's run.
    pub(crate) fn routine_turn(&self, chat: &str) -> bool {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.run.is_some())
    }

    /// Whether a person's message started the chat's running turn.
    pub fn started_by_person(&self, chat: &str) -> bool {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.person)
    }

    /// Whether the person's work started the chat's running turn or, with none running, its last one.
    pub(crate) fn last_by_person(&self, chat: &str) -> bool {
        self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.person)
    }

    /// Whether a new message of the person's started the chat's running turn: a person's, and not one going on with the
    /// turn before it, which is still that turn's work.
    pub fn new_work_by_person(&self, chat: &str) -> bool {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.person && !t.continues)
    }

    /// Stops the chat's running turn if it is the routine run `run`'s, and not a person's or another run's.
    pub async fn stop_run(&self, chat: &str, run: &str) {
        let its = self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.run.as_deref() == Some(run));
        if its {
            self.stop(chat).await;
        }
    }

    /// Whether a person's message started the chat's running turn, so a person is there to answer a card.
    pub fn asked_by_person(&self, chat: &str) -> bool {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_none_or(|t| t.person)
    }

    /// Whether a published page's words are among those that started the chat's running turn.
    pub fn woken_by_page(&self, chat: &str) -> bool {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.page)
    }

    /// Whether a card in the chat's running turn can be answered: a person's message started it, or another bot did,
    /// in work that a person's message began. The card waits in the chat, among those waiting for the person, as a
    /// bot asked to change a bot or itself needs their yes as much as one they wrote to. A routine's or a task's turn
    /// has no one to wait for.
    pub fn card_answerable(&self, chat: &str) -> bool {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_none_or(TurnInfo::card_answerable)
    }

    /// How many steps of bots writing to bots led to the chat's running turn, or with none running to its last one:
    /// work that turn left running writes to bots from as deep as the turn was.
    pub fn depth(&self, chat: &str) -> u32 {
        let running = self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).map(|t| t.depth);
        running.unwrap_or_else(|| self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).map_or(0, |t| t.depth))
    }

    /// Counts a message to another bot sent from the chat's running turn, against the turn's `max` and what is
    /// left for everything that follows from the person's message. Gives that budget, for the turn it starts.
    pub fn count_sent(&self, chat: &str, max: u32) -> Result<Budget, Refused> {
        use std::sync::atomic::Ordering;
        let mut turns = self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Work a turn left running may still send after the turn ended: it sends under that turn's depth, budget and
        // ask-key mark, kept as the chat's last turn, and no turn is taken to be running for it.
        let mut last = self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let info = match turns.get_mut(chat) {
            Some(info) => info,
            None => last.entry(chat.to_owned()).or_insert_with(|| TurnInfo::unasked(Marks::default())),
        };
        if info.sent >= max {
            return Err(Refused::Turn);
        }
        info.budget.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1)).map_err(|_| Refused::Total)?;
        info.sent += 1;
        Ok(info.budget.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_a_turn_left_running_writes_to_bots_under_that_turns_depth_and_budget() {
        let runners = Runners::new(std::sync::Weak::new());
        let budget: Budget = std::sync::Arc::new(1.into());
        runners.begin("a", TurnInfo { marks: Marks { asked: true, shared: true }, ..TurnInfo::new(4, Some(budget)) });
        // The turn ends, as the runner ends it.
        runners.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove("a");
        assert_eq!(runners.depth("a"), 4);
        assert!(runners.last_marks("a").shared && runners.marks("a").shared && runners.asked("a"));
        runners.count_sent("a", 10).expect("one send is left");
        assert_eq!(runners.count_sent("a", 10).unwrap_err(), Refused::Total, "the turn's budget, not a new one");
        assert!(!runners.any_running() && !runners.started_by_person("a"), "no turn is made up for it");
        // A chat no turn ran in yet starts from nothing.
        assert_eq!(runners.depth("b"), 0);
        runners.count_sent("b", 10).expect("a full budget");
        assert!(!runners.any_running());
    }

    #[test]
    fn a_turn_going_on_with_the_one_before_is_not_new_work() {
        let runners = Runners::new(std::sync::Weak::new());
        runners.begin("a", TurnInfo { continues: true, ..TurnInfo::new(0, None) });
        assert!(runners.started_by_person("a") && !runners.new_work_by_person("a"));
        runners.begin("a", TurnInfo::new(0, None));
        assert!(runners.new_work_by_person("a"));
        runners.mark_last("b", Marks { asked: true, shared: false });
        assert_eq!(runners.last_marks("b"), Marks { asked: true, shared: false });
    }
}
