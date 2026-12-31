//! `task`: work for a bot on the person's board, and what came of it. A task's bot starts on it when it is made, unless
//! it waits for others; closing one, which lets those that wait for it begin, is always said outright.

use super::{Answer, Asking, At, LOOK_EVERY, Outcome, Server, asked_words, export, export_folder, text_or_stdin, told};
use anyhow::{Context, bail};
use protocol::{EditTask, MessageStatus, NewTask, TaskPriority, TaskStatus};
use serde::Serialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long a task that waits for nothing may stand unstarted before the wait says nobody works on it. One whose last
/// need was just met is begun within moments.
const UNSTARTED: Duration = Duration::from_secs(5);

#[derive(clap::Subcommand)]
pub(crate) enum Task {
    /// Make a task for a bot, which starts on it at once or when the tasks it waits for are done.
    Create(Create),
    /// Wait until the work on a task ends.
    Wait(Wait),
    /// Start the bot of a task that has not begun, such as one of a team file's.
    Start(One),
    /// Close a task after its review; the tasks that waited for it begin.
    Done(One),
    /// Write to a task's bot, which goes back to the work.
    Comment(Comment),
}

#[derive(clap::Args)]
pub(crate) struct Waiting {
    /// The most seconds to wait. The work goes on after that.
    #[arg(long, default_value_t = 1800, value_parser = clap::value_parser!(u64).range(1..=31_536_000))]
    timeout: u64,
    /// Write the files the bot made in the task's chat into this folder, once the wait is over.
    #[arg(long)]
    export: Option<PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct Create {
    /// The bot's id or name.
    #[arg(long)]
    bot: String,
    #[arg(long)]
    title: String,
    /// What to do; `-` reads it from standard input.
    #[arg(long)]
    description: Option<String>,
    #[arg(long, value_parser = ["low", "normal", "high", "urgent"])]
    priority: Option<String>,
    /// May be given more than once.
    #[arg(long = "label")]
    labels: Vec<String>,
    /// A task it waits for, by id or number; may be given more than once.
    #[arg(long)]
    needs: Vec<String>,
    /// Wait until the work ends.
    #[arg(long)]
    wait: bool,
    #[command(flatten)]
    waiting: Waiting,
    #[command(flatten)]
    at: At,
}

#[derive(clap::Args)]
pub(crate) struct Wait {
    /// The task's id or number.
    task: String,
    #[command(flatten)]
    waiting: Waiting,
    #[command(flatten)]
    at: At,
}

#[derive(clap::Args)]
pub(crate) struct One {
    /// The task's id or number.
    task: String,
    #[command(flatten)]
    at: At,
}

#[derive(clap::Args)]
pub(crate) struct Comment {
    /// The task's id or number.
    task: String,
    /// The words; read from standard input when left out or `-`.
    text: Option<String>,
    /// Wait until the bot is done with them.
    #[arg(long)]
    wait: bool,
    #[command(flatten)]
    waiting: Waiting,
    #[command(flatten)]
    at: At,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Worked {
    outcome: Outcome,
    task: protocol::Task,
    /// The bot's last words on it since the person's own.
    report: Option<String>,
    cards: Vec<Asking>,
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    export_error: Option<String>,
}

impl Worked {
    fn now(outcome: Outcome, task: protocol::Task) -> Worked {
        let report = task.comments.iter().rev().take_while(|c| c.bot.is_some()).map(|c| c.text.clone()).next();
        Worked { outcome, task, report, cards: vec![], files: vec![], export_error: None }
    }
}

impl Answer for Worked {
    fn outcome(&self) -> Outcome {
        self.outcome
    }

    fn words(&self) -> String {
        let task = &self.task;
        let line = format!("#{} {} ({}) {}", task.number, task.title, task.status.as_str(), task.id);
        match (self.outcome, &self.report) {
            (Outcome::Accepted, _) => line,
            (Outcome::Blocked, _) if !self.cards.is_empty() => format!("{line}\n{}", asked_words(&self.cards)),
            (Outcome::Blocked, _) if task.status == TaskStatus::Todo => format!("{line}\nNobody works on it; `task start` starts its bot."),
            (Outcome::TimedOut, _) => format!("{line}\nThe work still goes on."),
            (_, Some(report)) => format!("{line}\n\n{report}"),
            (_, None) => line,
        }
    }

    fn trouble(&self) -> Option<&str> {
        self.export_error.as_deref()
    }
}

pub(crate) async fn run(task: Task) -> i32 {
    match task {
        Task::Create(create) => told(create.at.json, created(create).await),
        Task::Wait(wait) => told(wait.at.json, waited(wait).await),
        Task::Start(one) => told(one.at.json, moved(one, TaskStatus::InProgress).await),
        Task::Done(one) => told(one.at.json, moved(one, TaskStatus::Done).await),
        Task::Comment(comment) => told(comment.at.json, commented(comment).await),
    }
}

/// The task a script names by its id, or by its number with or without `#`.
fn named<'a>(tasks: &'a [protocol::Task], name: &str) -> anyhow::Result<&'a protocol::Task> {
    let number = name.strip_prefix('#').unwrap_or(name).parse::<u32>().ok();
    tasks.iter().find(|t| t.id == name || Some(t.number) == number).with_context(|| format!("no task {name} on the board"))
}

async fn created(create: Create) -> anyhow::Result<Worked> {
    let description = match create.description {
        Some(text) => text_or_stdin(Some(text), "the description")?,
        None => String::new(),
    };
    let out = export_folder(create.waiting.export)?;
    let mut server = Server::find(&create.at).await?;
    let bot = server.bot(&create.bot).await?.id;
    let mut needs = vec![];
    if !create.needs.is_empty() {
        let tasks = server.tasks().await?;
        for need in &create.needs {
            needs.push(named(&tasks, need)?.id.clone());
        }
    }
    let priority = create.priority.as_deref().map(TaskPriority::parse);
    let new = NewTask { title: create.title, description, priority, bot: Some(bot), labels: create.labels, needs, ..Default::default() };
    // Asked once: a task whose answer was lost may be on the board, and a second one would do the work twice.
    let task = server.api.new_task(&new).await?;
    if !create.wait {
        return Ok(Worked::now(Outcome::Accepted, task));
    }
    ended(&mut server, &task.id, create.waiting.timeout, out).await
}

async fn waited(wait: Wait) -> anyhow::Result<Worked> {
    let out = export_folder(wait.waiting.export)?;
    let mut server = Server::find(&wait.at).await?;
    let id = named(&server.tasks().await?, &wait.task)?.id.clone();
    ended(&mut server, &id, wait.waiting.timeout, out).await
}

async fn moved(one: One, to: TaskStatus) -> anyhow::Result<Worked> {
    let mut server = Server::find(&one.at).await?;
    let task = named(&server.tasks().await?, &one.task)?.clone();
    if to == TaskStatus::InProgress && task.bot.is_none() {
        bail!("#{} is given to no bot", task.number);
    }
    let change = EditTask { status: Some(to), ..Default::default() };
    let task = server.patiently(async |api| api.edit_task(&task.id, &change).await).await?;
    Ok(Worked::now(if to == TaskStatus::Done { Outcome::Done } else { Outcome::Accepted }, task))
}

async fn commented(comment: Comment) -> anyhow::Result<Worked> {
    let text = text_or_stdin(comment.text, "the comment")?;
    let out = export_folder(comment.waiting.export)?;
    let mut server = Server::find(&comment.at).await?;
    let id = named(&server.tasks().await?, &comment.task)?.id.clone();
    let task = server.api.comment_task(&id, &text).await?;
    if !comment.wait {
        return Ok(Worked::now(Outcome::Accepted, task));
    }
    ended(&mut server, &id, comment.waiting.timeout, out).await
}

/// Waits until the work on `id` ends, then writes its files into `out`.
async fn ended(server: &mut Server, id: &str, seconds: u64, out: Option<PathBuf>) -> anyhow::Result<Worked> {
    let mut worked = end_of(server, id, Duration::from_secs(seconds)).await?;
    if let (Some(out), Some(bot), Some(chat)) = (out, worked.task.bot.clone(), worked.task.chat.clone()) {
        // The chat is the task's own, so all that was made there is the task's.
        match export::files(server, &bot, &chat, 0, &out).await {
            Ok(files) => worked.files = files,
            Err(e) => worked.export_error = Some(format!("the files were not all written: {e:#}")),
        }
    }
    Ok(worked)
}

async fn end_of(server: &mut Server, id: &str, within: Duration) -> anyhow::Result<Worked> {
    let over = Instant::now() + within;
    let mut cards: Vec<Asking> = vec![];
    let mut unstarted: Option<Instant> = None;
    // The status it stood still in at the look before: a comment's turn may follow the one that just ended.
    let mut still: Option<TaskStatus> = None;
    loop {
        let tasks = server.tasks().await?;
        let task = tasks.iter().find(|t| t.id == id).context("the task was deleted")?;
        let running = match &task.chat {
            Some(_) if task.status == TaskStatus::InProgress => true,
            Some(chat) => server.runs(chat).await?,
            None => false,
        };
        if running && let Some(chat) = &task.chat {
            // One seen at two looks waits for the person; the bot's reviewer may answer one within moments.
            let now = server.cards(chat).await?;
            if now.iter().any(|c| cards.contains(c)) {
                return Ok(Worked { cards: now, ..Worked::now(Outcome::Blocked, task.clone()) });
            }
            cards = now;
        }
        if task.status == TaskStatus::Todo {
            if task.bot.is_none() {
                bail!("#{} is given to no bot", task.number);
            }
            let waits = task.needs.iter().any(|n| tasks.iter().any(|t| t.id == *n && t.status != TaskStatus::Done));
            if waits {
                unstarted = None;
            } else if unstarted.get_or_insert_with(Instant::now).elapsed() >= UNSTARTED {
                return Ok(Worked::now(Outcome::Blocked, task.clone()));
            }
        }
        if !running && !task.status.open() {
            if still == Some(task.status) {
                let outcome = match task.status {
                    TaskStatus::InReview | TaskStatus::Done => Outcome::Done,
                    TaskStatus::Blocked => match &task.chat {
                        // The server blocks a task whose turn failed too.
                        Some(chat) if matches!(server.last_turn(chat).await, Some(s) if s != MessageStatus::Done) => Outcome::Failed,
                        _ => Outcome::Blocked,
                    },
                    _ => Outcome::Failed,
                };
                return Ok(Worked::now(outcome, task.clone()));
            }
            still = Some(task.status);
        } else {
            still = None;
        }
        if Instant::now() >= over {
            return Ok(Worked::now(Outcome::TimedOut, task.clone()));
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}
