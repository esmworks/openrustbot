//! `computer_run`: a command is run with its output going to files in the computer, not down docker's pipe, so one
//! that is still working when its time is up can be left to finish instead of being killed. A build killed at its last
//! step loses all of it, and what a command did before it was killed nobody knows.

use super::*;
use std::sync::LazyLock;

/// How long past the command's own time docker's client is waited for: starting and reading back take a moment.
const GRACE: Duration = Duration::from_secs(20);
/// How long a command left running may go on, in seconds: a server or a `tail -f` never ends by itself, and one the
/// bot forgot must not run for as long as the computer does.
const LEFT_MAX: u64 = 2 * 60 * 60;
/// Past this many 512-byte blocks (64 MB) an output file is cut to its end, or a command that prints without stopping
/// fills the disk.
const FILE_BLOCKS: u32 = 131_072;
/// How many bytes of the end such a file keeps, and the most read back: far more than the bot is shown.
const TOLD: u32 = 1_000_000;

/// Runs `$3` for at most `$2` seconds, with the files `orb-job` keeps for a job, so a command left running is asked
/// about as any other job is. In time: its output, its error output and its exit code are the script's own, and the
/// files go. Out of time: what it wrote so far, then `$1 left` as the last of the error output. The command has a
/// process group of its own, which `orb-job stop` ends. A computer whose home cannot be written to runs the command
/// as it is. A file is cut in place, since the
/// command holds it open; a cut the command's end broke off leaves its `.end`, which a later command clears away.
static SCRIPT: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"d=/root/.orb-jobs; f=$d/$1
if ! {{ mkdir -p "$d" && : >"$f.log" && : >"$f.err" && date +%s >"$f.start"; }} 2>/dev/null; then exec sh -lc "$3"; fi
find "$d" -name '*.end' -mmin +5 -delete 2>/dev/null
own=$(command -v setsid)
$own sh -c 'f=$2
( n=0
  while [ $n -lt {LEFT_MAX} ]; do
    sleep 1; n=$((n+1))
    for o in "$f.log" "$f.err"; do
      if [ -n "$(find "$o" -size +{FILE_BLOCKS} 2>/dev/null)" ]; then tail -c {TOLD} "$o" >"$o.end" && cat "$o.end" >"$o"; rm -f "$o.end"; fi
    done
  done
  echo 137 >"$f.exit"; kill -KILL -- "-$$" ) >/dev/null 2>&1 &
guard=$!
sh -lc "$1" >>"$f.log" 2>>"$f.err"
code=$?
kill $guard 2>/dev/null
echo $code >"$f.exit.new"; mv "$f.exit.new" "$f.exit"' sh "$3" "$f" </dev/null >/dev/null 2>&1 &
echo $! >"$f.pid"
end=$(( $(date +%s) + $2 )); n=0
while [ ! -f "$f.exit" ] && [ "$(date +%s)" -lt "$end" ]; do
  n=$((n+1)); if [ $n -lt 40 ]; then sleep 0.05 2>/dev/null || sleep 1; else sleep 0.3 2>/dev/null || sleep 1; fi
done
tail -c {TOLD} "$f.log"; tail -c {TOLD} "$f.err" >&2
if [ -f "$f.exit" ]; then code=$(cat "$f.exit"); rm -f "$f".*; exit "$code"; fi
printf '%s' "$1 left" >&2"#
    )
});

/// Says `ended` when job `$1` has, or is not known. Read from its files, as only the desktop's image has `orb-job`.
pub(super) const JOB_ENDED: &str = r#"f=/root/.orb-jobs/$1; if [ ! -f "$f.start" ] || [ -f "$f.exit" ]; then echo ended; fi"#;

impl Computers {
    /// What the bot is told, and whether the command is known to have ended with exit code 0.
    pub(super) async fn run_command(&self, app: &App, bot: &str, command: &str, seconds: u64) -> anyhow::Result<(String, bool)> {
        let id = screen_tools::job_id();
        let marker = format!("ORB_RUN={}", crate::new_id());
        let limit = Duration::from_secs(seconds) + GRACE;
        let wait = seconds.to_string();
        let mut out = self
            .in_container(app, bot, |bin, name| Run::new(bin, &["exec", "-w", "/root", "-e", &marker, name, "sh", "-c", &SCRIPT, "sh", &id, &wait, command], limit))
            .await?;
        if out.timed_out {
            self.kill_marked(bot, &marker).await;
            return Ok((describe(&out, seconds), out.ok()));
        }
        let mark = format!("{id} left");
        if !out.stderr.bytes.ends_with(mark.as_bytes()) {
            return Ok((describe(&out, seconds), out.ok()));
        }
        out.stderr.bytes.truncate(out.stderr.bytes.len() - mark.len());
        self.keep_awake(bot, &id, Duration::from_secs(LEFT_MAX));
        let mut text = left(&id, seconds, self.with_desk(bot, |d| d.desktop == Some(true)));
        streams(&mut text, &out);
        Ok((text, false))
    }
}

/// What the bot is told about a command left running as job `id`. A computer without the desktop has no
/// `computer_job`, so there it is told where to look itself.
fn left(id: &str, seconds: u64, desktop: bool) -> String {
    let look = if desktop {
        format!("Check it with computer_job (id {id})")
    } else {
        format!("Check it with computer_run: /root/.orb-jobs/{id}.exit holds its exit code once it has ended")
    };
    format!(
        "The command did not finish in {seconds} seconds, so it goes on in the background as job {id}; don't run it again. {look}; \
         its output goes to /root/.orb-jobs/{id}.log, its error output to {id}.err beside it. To end it: kill -KILL -- -$(cat /root/.orb-jobs/{id}.pid). \
         What it wrote so far:"
    )
}
