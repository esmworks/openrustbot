//! `team`, `ask` and `task`: the bots' work from a script or a CI job on the server's machine, with one JSON object
//! for an answer and an exit code that tells done, blocked, failed and late apart. The commands speak to the running
//! server as its owner over the API the apps use; they start no server, answer no card, and close or start no task
//! unless told to.

pub(crate) mod ask;
mod export;
pub(crate) mod task;
pub(crate) mod team;

use anyhow::{Context, bail};
use client::{Api, Update};
use protocol::{Author, Bot, Card, CardSpec, MessageStatus, ServerMsg, Task};
use serde::Serialize;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The commands whose exit codes mean what [`Outcome`] says, a mistyped call included.
pub(crate) const COMMANDS: [&str; 3] = ["ask", "task", "team"];

/// How often a wait looks how the work stands.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long a server that stopped answering in the middle of a wait has to come back, as after an update.
const AWAY: Duration = Duration::from_secs(60);
/// How long the server has to tell its latest messages.
const TOLD_WITHIN: Duration = Duration::from_secs(15);

#[derive(clap::Args)]
pub(crate) struct At {
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// Print one JSON object instead of words.
    #[arg(long)]
    json: bool,
}

/// What came of it; each has an exit code of its own. What could not be asked at all ends with 1.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Done,
    /// It was taken, and nobody waited for its end.
    Accepted,
    /// It waits for the person: the bot said so, or asked something on a card.
    Blocked,
    /// The turn failed or was stopped, or the task was dropped.
    Failed,
    /// It still goes on: the wait ended first.
    TimedOut,
}

impl Outcome {
    fn code(self) -> i32 {
        match self {
            Outcome::Done | Outcome::Accepted => 0,
            Outcome::Blocked => 2,
            Outcome::Failed => 3,
            Outcome::TimedOut => 4,
        }
    }
}

/// What a command answers with.
trait Answer: Serialize {
    fn outcome(&self) -> Outcome;
    /// For a person who reads it in a terminal.
    fn words(&self) -> String;
    /// What went wrong beside it, after the work itself was over.
    fn trouble(&self) -> Option<&str> {
        None
    }
}

/// Prints what came of a command and gives its exit code. Errors go to the error output, so what a script reads is
/// either the whole answer or nothing.
fn told<T: Answer>(json: bool, answer: anyhow::Result<T>) -> i32 {
    let failed = |why: &str| {
        if json {
            eprintln!("{}", serde_json::json!({ "outcome": "error", "error": why }));
        } else {
            eprintln!("Error: {why}");
        }
        1
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => return failed(&format!("{e:#}")),
    };
    if json {
        match serde_json::to_string(&answer) {
            Ok(text) => println!("{text}"),
            Err(e) => return failed(&e.to_string()),
        }
    } else {
        println!("{}", answer.words());
    }
    match answer.trouble() {
        Some(why) => failed(why),
        None => answer.outcome().code(),
    }
}

/// The text given, or what standard input holds for none or `-`.
fn text_or_stdin(given: Option<String>, what: &str) -> anyhow::Result<String> {
    use std::io::IsTerminal;
    if let Some(text) = given.filter(|t| t != "-") {
        return Ok(text);
    }
    if std::io::stdin().is_terminal() {
        bail!("give {what} as an argument or on standard input");
    }
    let mut bytes = vec![];
    std::io::stdin().take(1 << 20).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

/// The running server of a data folder, found again when it was started anew in the middle of a wait.
struct Server {
    data_dir: PathBuf,
    api: Api,
}

impl Server {
    async fn find(at: &At) -> anyhow::Result<Server> {
        let Some(endpoint) = client::local::running(&at.data_dir).await else {
            bail!("no server answers for {}; start it, or give its folder with --data-dir", at.data_dir.display());
        };
        Ok(Server { data_dir: at.data_dir.clone(), api: Api::new(endpoint) })
    }

    /// Asks what may be asked twice, and again while the server is away.
    async fn patiently<T>(&mut self, ask: impl AsyncFn(&Api) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let since = Instant::now();
        loop {
            match ask(&self.api).await {
                Err(e) if client::unreached(&e) && since.elapsed() < AWAY => {
                    tokio::time::sleep(LOOK_EVERY).await;
                    if let Some(endpoint) = client::local::running(&self.data_dir).await {
                        self.api = Api::new(endpoint);
                    }
                }
                answer => return answer,
            }
        }
    }

    /// The bot named by its id or its name.
    async fn bot(&mut self, named: &str) -> anyhow::Result<Bot> {
        let bots = self.patiently(async |api| api.state().await).await?.bots;
        if let Some(bot) = bots.iter().find(|b| b.id == named) {
            return Ok(bot.clone());
        }
        let wanted = named.trim().to_lowercase();
        let mut same = bots.into_iter().filter(|b| b.archived != Some(true) && b.name.trim().to_lowercase() == wanted);
        match (same.next(), same.next()) {
            (Some(bot), None) => Ok(bot),
            (Some(_), Some(_)) => bail!("more than one bot is called {named:?}; give its id"),
            _ => bail!("no bot is called {named:?}"),
        }
    }

    async fn tasks(&mut self) -> anyhow::Result<Vec<Task>> {
        Ok(self.patiently(async |api| api.tasks().await).await?.tasks)
    }

    /// What waits for the person's answer in `chat`.
    async fn cards(&mut self, chat: &str) -> anyhow::Result<Vec<Asking>> {
        let today = self.patiently(async |api| api.today(server::now_ms(), None).await).await?;
        Ok(today.waiting.iter().filter(|c| c.chat == chat || c.shown_in.as_deref() == Some(chat)).map(Asking::of).collect())
    }

    /// Whether a turn runs in `chat`.
    async fn runs(&mut self, chat: &str) -> anyhow::Result<bool> {
        let state = self.patiently(async |api| api.state().await).await?;
        Ok(state.chats.iter().any(|c| c.id == chat && c.running_turn.is_some()))
    }

    /// How the last turn of `chat` ended, by the bot's last message there; none when the server does not say in time.
    async fn last_turn(&self, chat: &str) -> Option<MessageStatus> {
        let mut feed = client::connect(self.api.endpoint(), None);
        let mut last = None;
        let read = async {
            let mut whole = None;
            while let Some(update) = feed.recv().await {
                let Update::Event(event) = update else { continue };
                if let ServerMsg::Hello { rev, .. } = &event {
                    whole = Some(*rev);
                }
                if let ServerMsg::Message { message, .. } = &event
                    && message.chat == chat
                    && matches!(message.author, Author::Bot { .. })
                    && message.event.is_none()
                {
                    last = Some(message.status);
                }
                if whole.is_some_and(|w| w == 0 || event.rev().is_some_and(|r| r >= w && !matches!(event, ServerMsg::Hello { .. }))) {
                    break;
                }
            }
        };
        let _ = tokio::time::timeout(TOLD_WITHIN, read).await;
        last
    }
}

/// A card that waits for the person, as far as a script can use it.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub(crate) struct Asking {
    id: String,
    question: String,
}

impl Asking {
    fn of(card: &Card) -> Asking {
        let question = match &card.spec {
            CardSpec::Question { questions } => questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join("\n"),
            CardSpec::Form { title, .. } => title.clone(),
            // Another kind is told by its own name for want of a sentence.
            other => serde_json::to_value(other).ok().and_then(|v| v.get("kind")?.as_str().map(str::to_owned)).unwrap_or_default(),
        };
        Asking { id: card.id.clone(), question }
    }
}

fn asked_words(cards: &[Asking]) -> String {
    let lines: Vec<String> = cards.iter().map(|c| format!("- {}", c.question)).collect();
    format!("The bot waits for your answer in the app:\n{}", lines.join("\n"))
}

/// The folder for the files, made before any work is given out: one that cannot be made is known at once.
fn export_folder(folder: Option<PathBuf>) -> anyhow::Result<Option<PathBuf>> {
    folder
        .map(|f| {
            std::fs::create_dir_all(&f).with_context(|| format!("cannot make {}", f.display()))?;
            Ok(f)
        })
        .transpose()
}
