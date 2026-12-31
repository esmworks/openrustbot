//! `trigger`: a script or a CI job on this machine starts a routine, with no address open to the outside. The running
//! server is asked; when none answers, the event is written down in its data folder (`server::trigger_spool`) and taken
//! once it runs. Sent again with the same key, by a script that did not hear the first answer, it starts nothing.

use anyhow::{Context, bail};
use protocol::{EventOutcome, RoutineEvent, RoutineEventTaken};
use server::trigger_spool;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the server has to take the event before it is written down instead; the key keeps it from running twice.
const TAKEN_WITHIN: Duration = Duration::from_secs(20);

#[derive(clap::Args)]
pub(crate) struct Trigger {
    /// The routine's id, as its web address and `GET /api/routines` give it. A name would not do: with the server
    /// stopped there is nobody to ask whose it is.
    routine: String,
    /// Names this event, like a commit or a build number: a second one with the same key starts nothing, for 60 days.
    #[arg(long)]
    key: String,
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// The file with the words the run is given (text or JSON). Without it they are read from standard input, unless that
    /// is a terminal. The bot reads them as data, not as instructions.
    #[arg(long)]
    payload_file: Option<PathBuf>,
    /// Print one JSON object: `{"outcome":"started"|"queued"|"duplicate"|"spooled","run":"…"}`.
    #[arg(long)]
    json: bool,
}

/// The words, read no further than one byte past what is taken, so an endless input ends in a refusal.
fn payload(file: Option<&Path>) -> anyhow::Result<String> {
    use std::io::IsTerminal;
    let most = trigger_spool::PAYLOAD_MAX as u64 + 1;
    let mut bytes = vec![];
    match file {
        Some(path) => {
            let open = std::fs::File::open(path).with_context(|| format!("cannot read {}", path.display()))?;
            open.take(most).read_to_end(&mut bytes)?;
        }
        None if std::io::stdin().is_terminal() => {}
        None => {
            std::io::stdin().take(most).read_to_end(&mut bytes)?;
        }
    }
    if bytes.len() as u64 == most {
        bail!("the payload is longer than {} bytes", trigger_spool::PAYLOAD_MAX);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) async fn trigger(asked: Trigger) -> anyhow::Result<()> {
    // Ids are letters, digits and dashes; anything else is a name or a slip, found now rather than when a server runs.
    if asked.routine.is_empty() || asked.routine.len() > 64 || !asked.routine.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        bail!("{:?} is not a routine's id", asked.routine);
    }
    if !asked.data_dir.join(server::db_seal::DB).exists() {
        bail!("{} is not a server's data folder; give it with --data-dir", asked.data_dir.display());
    }
    let event = RoutineEvent { key: asked.key, payload: payload(asked.payload_file.as_deref())? };
    if let Err(why) = trigger_spool::check(&event) {
        bail!("{why}");
    }
    let taken = match given(&asked.data_dir, &asked.routine, &event).await? {
        Some(taken) => taken,
        None => {
            let first = trigger_spool::write(&asked.data_dir, &asked.routine, event)?;
            RoutineEventTaken { outcome: if first { EventOutcome::Spooled } else { EventOutcome::Duplicate }, run: None }
        }
    };
    if asked.json {
        println!("{}", serde_json::to_string(&taken)?);
        return Ok(());
    }
    match (taken.outcome, taken.run) {
        (EventOutcome::Started, Some(run)) => println!("started run {run}"),
        (EventOutcome::Duplicate, _) => println!("nothing to do: an event with this key came before"),
        (EventOutcome::Spooled, _) => println!("no server answers; the event waits in {} until one runs", asked.data_dir.join(trigger_spool::DIR).display()),
        _ => println!("the event waits in the routine's line"),
    }
    Ok(())
}

/// Gives the running server the event; none when no server answers, and an error when it refused.
async fn given(data_dir: &Path, routine: &str, event: &RoutineEvent) -> anyhow::Result<Option<RoutineEventTaken>> {
    let Some(at) = client::local::running(data_dir).await else { return Ok(None) };
    let api = client::Api::new(at);
    match tokio::time::timeout(TAKEN_WITHIN, api.routine_event(routine, event)).await {
        Ok(Ok(taken)) => Ok(Some(taken)),
        Ok(Err(e)) if client::unreached(&e) => Ok(None),
        Ok(Err(e)) if client::no_such_route(&e) => bail!("the running server is from before this command; restart it with this version"),
        Ok(Err(e)) => Err(e),
        Err(_) => Ok(None),
    }
}
