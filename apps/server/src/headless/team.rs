//! `team apply`: makes the team a file describes, once for each run id. Its tasks are not started and its routines come
//! switched off, as when a team is made in the app.

use super::{Answer, At, Outcome, Server, told};
use anyhow::Context;
use protocol::{TemplateAnswer, TemplateMade, UseTemplate};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[derive(clap::Subcommand)]
pub(crate) enum Team {
    /// Make the team a file describes, or go on with the one this run began.
    Apply(Apply),
}

#[derive(clap::Args)]
pub(crate) struct Apply {
    /// The team's JSON file (see docs/team-files.md).
    file: PathBuf,
    /// Names this making: 8 to 64 letters, digits and `-`. The same one again gives the same team. Left out, it follows
    /// from the file, the parameters and the time zone, so the same command makes one team; give another for a second.
    #[arg(long)]
    run: Option<String>,
    /// An answer to what the team asks, as `key=value`; may be given more than once.
    #[arg(long = "param", value_parser = param)]
    params: Vec<(String, String)>,
    /// The IANA time zone its routines run in; UTC when left out.
    #[arg(long)]
    timezone: Option<String>,
    #[command(flatten)]
    at: At,
}

fn param(text: &str) -> Result<(String, String), String> {
    let (key, value) = text.split_once('=').ok_or("write it as key=value")?;
    Ok((key.trim().to_owned(), value.to_owned()))
}

#[derive(Serialize)]
struct Part {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    number: Option<u32>,
}

#[derive(Serialize)]
struct Made {
    outcome: Outcome,
    run: String,
    bots: Vec<Part>,
    tasks: Vec<Part>,
    routines: Vec<Part>,
    notes: Vec<String>,
}

impl Made {
    fn of(run: String, made: TemplateMade) -> Made {
        Made {
            outcome: Outcome::Done,
            run,
            bots: made.bots.into_iter().map(|b| Part { id: b.id, name: b.name, number: None }).collect(),
            tasks: made.tasks.into_iter().map(|t| Part { id: t.id, name: t.title, number: Some(t.number) }).collect(),
            routines: made.routines.into_iter().map(|r| Part { id: r.id, name: r.name, number: None }).collect(),
            notes: made.notes,
        }
    }
}

impl Answer for Made {
    fn outcome(&self) -> Outcome {
        self.outcome
    }

    fn words(&self) -> String {
        let mut lines = vec![];
        for (kind, parts) in [("bot", &self.bots), ("task", &self.tasks), ("routine", &self.routines)] {
            for part in parts {
                let number = part.number.map(|n| format!("#{n} ")).unwrap_or_default();
                lines.push(format!("{kind} {} {number}{}", part.id, part.name));
            }
        }
        lines.extend(self.notes.iter().map(|n| format!("note: {n}")));
        lines.join("\n")
    }
}

/// The run id of a command that names none: the same for the same team, however its file is laid out.
fn derived(file: &serde_json::Value, params: &[(String, String)], timezone: Option<&str>) -> String {
    let mut params = params.to_vec();
    params.sort();
    let whole = serde_json::json!([file, params, timezone]).to_string();
    let hash: String = Sha256::digest(whole.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("cli-{hash}")
}

pub(crate) async fn run(Team::Apply(apply): Team) -> i32 {
    told(apply.at.json, applied(apply).await)
}

async fn applied(apply: Apply) -> anyhow::Result<Made> {
    let text = std::fs::read(&apply.file).with_context(|| format!("cannot read {}", apply.file.display()))?;
    let file: serde_json::Value = serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", apply.file.display()))?;
    let run = apply.run.unwrap_or_else(|| derived(&file, &apply.params, apply.timezone.as_deref()));
    let mut server = Server::find(&apply.at).await?;
    // Both may be asked twice: a file is kept once, and a run goes on where it was cut.
    let kept = server.patiently(async |api| api.keep_template(&file).await).await?;
    let params = apply.params.into_iter().map(|(key, value)| TemplateAnswer { key, value }).collect();
    let given = UseTemplate { run: run.clone(), params, timezone: apply.timezone };
    let made = server.patiently(async |api| api.use_template(&kept.id, &given).await).await?;
    Ok(Made::of(run, made))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_team_has_the_same_run_and_another_answer_another() {
        let file = serde_json::json!({ "name": "Team" });
        let (a, b) = (("a".to_owned(), "1".to_owned()), ("b".to_owned(), "2".to_owned()));
        let one = derived(&file, &[a.clone(), b.clone()], None);
        assert_eq!(one, derived(&file, &[b, a.clone()], None));
        assert_ne!(one, derived(&file, std::slice::from_ref(&a), None));
        assert_ne!(derived(&file, &[], None), derived(&file, &[], Some("Europe/Istanbul")));
        assert!((8..=64).contains(&one.len()));
    }
}
