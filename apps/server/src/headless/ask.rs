//! `ask`: words for a bot in the person's main chat with it, and its answer. They are a script's words, not the
//! person's: the bot changes nothing lasting for them, and they answer no card.

use super::{Answer, Asking, At, Outcome, Server, asked_words, export, export_folder, text_or_stdin, told};
use protocol::MessageStatus;
use serde::Serialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long one request waits before the wait looks for cards and asks on with the same nonce. The route itself waits
/// ten minutes at most; asking on has no such end.
const STEP: Duration = Duration::from_secs(5);

#[derive(clap::Args)]
pub(crate) struct Ask {
    /// The bot's id or name.
    bot: String,
    /// The words; read from standard input when left out or `-`.
    text: Option<String>,
    /// How many seconds to wait for the answer. It still comes in the chat after that.
    #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u32).range(1..))]
    wait: u32,
    /// Names this ask: sent again with the same one, it waits for the same answer instead of asking twice.
    #[arg(long)]
    nonce: Option<String>,
    /// Write the files the bot makes for the answer into this folder.
    #[arg(long)]
    export: Option<PathBuf>,
    #[command(flatten)]
    at: At,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answered {
    outcome: Outcome,
    bot: String,
    chat: String,
    message: String,
    status: Option<MessageStatus>,
    answer: Option<String>,
    cards: Vec<Asking>,
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    export_error: Option<String>,
}

impl Answer for Answered {
    fn outcome(&self) -> Outcome {
        self.outcome
    }

    fn words(&self) -> String {
        match (self.outcome, &self.answer) {
            (_, Some(answer)) => answer.clone(),
            (Outcome::Blocked, None) => asked_words(&self.cards),
            _ => format!("No answer yet; it will be in the chat {}", self.chat),
        }
    }

    fn trouble(&self) -> Option<&str> {
        self.export_error.as_deref()
    }
}

pub(crate) async fn run(ask: Ask) -> i32 {
    told(ask.at.json, asked(ask).await)
}

async fn asked(ask: Ask) -> anyhow::Result<Answered> {
    let text = text_or_stdin(ask.text, "the words")?;
    let out = export_folder(ask.export)?;
    let mut server = Server::find(&ask.at).await?;
    let bot = server.bot(&ask.bot).await?.id;
    let nonce = ask.nonce.unwrap_or_else(server::new_id);
    let since = server::now_ms();
    let over = Instant::now() + Duration::from_secs(ask.wait.into());
    let mut cards = vec![];
    let (outcome, asked) = loop {
        let wait = over.saturating_duration_since(Instant::now()).min(STEP).as_secs().max(1) as u32;
        let words = protocol::Ask { text: text.clone(), wait: Some(wait), nonce: Some(nonce.clone()) };
        let asked = server.patiently(async |api| api.ask(&bot, &words).await).await?;
        if asked.done {
            break (if matches!(asked.status, None | Some(MessageStatus::Done)) { Outcome::Done } else { Outcome::Failed }, asked);
        }
        // One seen at two looks waits for the person; the bot's reviewer may answer one within moments.
        let now = server.cards(&asked.chat).await?;
        if now.iter().any(|c| cards.contains(c)) {
            cards = now;
            break (Outcome::Blocked, asked);
        }
        cards = now;
        if Instant::now() >= over {
            break (Outcome::TimedOut, asked);
        }
    };
    let (files, export_error) = match &out {
        Some(out) => match export::files(&mut server, &bot, &asked.chat, since, out).await {
            Ok(files) => (files, None),
            Err(e) => (vec![], Some(format!("the files were not all written: {e:#}"))),
        },
        None => (vec![], None),
    };
    if outcome != Outcome::Blocked {
        cards.clear();
    }
    Ok(Answered { outcome, bot, chat: asked.chat, message: asked.message, status: asked.status, answer: asked.answer, cards, files, export_error })
}
