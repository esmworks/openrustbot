//! The one command a routine's command step runs in the routine bot's own computer: what the step before gave is its
//! standard input, the run's values are its environment, and what it prints is what the step gives. Nothing here
//! can reach the server's own host: with no computer to run it in, it fails.

use super::{Computers, Keep, Run};
use crate::App;
use std::time::Duration;

/// How much of a command's output a step keeps: its beginning.
pub(crate) const STEP_OUT_MAX: usize = 256 * 1024;

/// How a step's command ended.
pub(crate) struct StepRun {
    pub stdout: String,
    pub stderr: String,
    /// None when it was killed.
    pub code: Option<i32>,
    pub timed_out: bool,
    /// The run was stopped while it went.
    pub cancelled: bool,
}

/// What a step's command is run with.
pub(crate) struct StepCommand<'a> {
    pub command: &'a str,
    /// Its standard input.
    pub stdin: &'a [u8],
    /// Its environment, `NAME=value` each.
    pub env: &'a [String],
    pub seconds: u64,
}

impl Computers {
    /// Runs the command in `bot`'s computer for at most its seconds. `cancel` kills it, in the computer too. Fails
    /// when the computer cannot be reached.
    pub(crate) async fn run_for_step(&self, app: &App, bot: &str, what: &StepCommand<'_>, cancel: &tokio::sync::Notify) -> anyhow::Result<StepRun> {
        let StepCommand { command, stdin, env, seconds } = *what;
        let marker = format!("ORB_RUN={}", crate::new_id());
        let limit = Duration::from_secs(seconds);
        let running = self.in_container(app, bot, |bin, name| {
            // Only the names go on docker's command line, which other processes on the host can read; `-e NAME`
            // takes the value from docker's own environment, where the run's values are set.
            let pairs: Vec<(String, String)> = env.iter().filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
            let mut args: Vec<&str> = vec!["exec", "-i", "-w", "/root", "-e", &marker];
            for (k, _) in &pairs {
                args.extend(["-e", k.as_str()]);
            }
            args.extend([name, "sh", "-lc", command]);
            let mut run = Run::new(bin, &args, limit);
            run.env = pairs.clone();
            run.stdin = Some(stdin.to_vec());
            run.out = Keep::Head(STEP_OUT_MAX);
            run
        });
        tokio::select! {
            // The stop is looked at first, so a command stopped before it started never starts.
            biased;
            // Dropping the call ends docker's client; what it started in the computer is found by its mark.
            () = cancel.notified() => {
                self.kill_marked(bot, &marker).await;
                Ok(StepRun { stdout: String::new(), stderr: String::new(), code: None, timed_out: false, cancelled: true })
            }
            out = running => {
                let out = out?;
                if out.timed_out {
                    self.kill_marked(bot, &marker).await;
                }
                Ok(StepRun { stdout: out.stdout.text(), stderr: out.stderr.text(), code: out.code, timed_out: out.timed_out, cancelled: false })
            }
        }
    }
}
