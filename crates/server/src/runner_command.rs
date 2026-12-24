//! What a chat's runner is asked to do, one after another: words to answer, work to start, and the person's stops.

use crate::hub::ChatRow;
use crate::runner::FromBot;

#[derive(Debug)]
pub enum Command {
    /// A person's message, already saved.
    Message(String),
    /// A person's message, already saved as `message`: until a turn takes it, deleting it takes it back. With
    /// `steer`, it may go into the person's running turn; a script that waits for the turn answering it is not
    /// steered, since no turn would start after it.
    Said { text: String, message: String, steer: bool },
    /// Takes the saved message back from the queue, if no turn took it yet; `done` learns whether it did.
    Unqueue { message: String, done: tokio::sync::oneshot::Sender<bool> },
    /// The person wants the saved message read now: the running turn stops and the next one answers it, unless the bot
    /// has read it already.
    SendNow(String),
    /// Another bot's message, already saved; `prompt` is what the agent reads.
    FromBot { prompt: String, from: Box<FromBot> },
    /// A run of a routine, its prompt already saved; the run learns how the turn ended.
    Routine { prompt: String, run: String },
    /// Work on a task, its prompt already saved; the task learns how the turn ended.
    Task { prompt: String, task: String },
    /// A bot's own follow-up came due: the bot is woken in the chat it set it in. Nobody is waiting on the turn, so
    /// it may not ask the person anything, and nobody learns how it ended.
    /// Work that comes back to the bot (a follow-up, a task's or a thread's report); `asked` when words sent with an
    /// ask key started it (`asked_words`).
    Wake { prompt: String, asked: bool },
    /// A [`Command::Wake`] the person's own act started just now (a button, a connection they made): their plan's last
    /// share is kept for them, so `plan_gate` does not hold it.
    Pressed { prompt: String, asked: bool },
    /// The minutes of a meeting are written; the meeting learns how the turn ended.
    Meeting { prompt: String, meeting: String },
    /// A trial of a routine (a rehearsal or advice), in the routine's trial chat.
    Trial { prompt: String, trial: String },
    /// A thread's task, its text already saved in the thread's chat; the thread learns how the turn ended.
    Thread { prompt: String, thread: String, asked: bool },
    /// The person's emoji on a bot's message, told to the bot (`reactions`); an answer of only the quiet word goes.
    Reaction { prompt: String },
    /// A person's message in a group chat, already saved: the bots it names answer it (see `group_chats`).
    GroupSaid(Box<protocol::ChatMessage>),
    Stop,
    /// Ends work the agent left running in the background, by its id; a turn running goes on.
    StopBackground(String),
    Continue,
    /// A person's turn that ran out of steps goes on (`out_of_steps`): before anything queued after it, so a message
    /// written meanwhile does not take its place.
    GoOn,
    /// The bot changed (instructions, model): the agent is started again with them once no turn runs.
    Reload(Box<ChatRow>),
    /// Too many agents sit open without a turn: this chat's closes, unless a turn runs; the next message starts it again.
    Release,
    Close,
}
