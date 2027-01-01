//! Git as the server runs it in a project and in a task's copy of it. A bot can write a repository's settings and
//! hooks, and git starts the programs they name, so the server's git runs behind the walls a task's checks run behind,
//! without hooks, signing, an editor or the network, and a program the repository's own settings name is not started:
//! a file that needs it stops the step with git's word for it, rather than being kept as something else. The walls are
//! what holds where a setting slips by.

use crate::task_checks::run::{Group, Scratch, walled};
use anyhow::{Context, bail};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};

const QUICK: Duration = Duration::from_secs(120);
/// For what writes a whole checkout.
const LONG: Duration = Duration::from_secs(600);
/// The most read of what git answers, beside a diff, which has a limit of its own.
const ANSWER_MAX: usize = 4 * 1024 * 1024;
const ERROR_MAX: usize = 4 * 1024;

const SETTINGS: [(&str, &str); 17] = [
    ("core.hooksPath", "/dev/null"),
    ("core.fsmonitor", "false"),
    ("core.pager", "cat"),
    ("core.quotepath", "off"),
    ("commit.gpgsign", "false"),
    ("tag.gpgsign", "false"),
    ("merge.verifySignatures", "false"),
    // A merge that first puts the person's changes aside would hide them from them.
    ("merge.autoStash", "false"),
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("submodule.recurse", "false"),
    // What is inside a submodule is not looked at: git would start itself there, under that repository's settings.
    ("diff.ignoreSubmodules", "dirty"),
    ("protocol.allow", "never"),
    ("credential.helper", ""),
    ("worktree.useRelativePaths", "false"),
    ("advice.addEmbeddedRepo", "false"),
    // The person named the folder; in a container it may be another user's.
    ("safe.directory", "*"),
];

/// Where a git command works.
#[derive(Clone, Copy)]
pub(super) enum At<'a> {
    /// In a folder whose own `.git` says where its repository is: the project's.
    Folder(&'a Path),
    /// In a task's copy, whose `.git` its bot can write: what it is a copy of is told from what the server kept.
    Copy { path: &'a Path, git_dir: &'a Path },
}

pub(super) struct Out {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    /// There was more than was asked for, and the rest was not read.
    pub cut: bool,
    pub stderr: String,
}

impl Out {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim_end_matches(['\n', '\0']).to_owned()
    }

    /// Git's own words for why it did not do it.
    pub fn why(&self) -> String {
        let said: Vec<&str> = self.stderr.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let said = said.join(" ");
        if said.is_empty() { format!("git ended with {:?}", self.code) } else { engine::unseen::clean(&said).chars().take(600).collect() }
    }
}

pub(super) struct Git {
    data: PathBuf,
    /// The one folder in the data that it reaches: the task's copy, or the one being made.
    open: Vec<PathBuf>,
    scratch: Scratch,
}

impl Git {
    pub async fn new(data: &Path, copy: Option<&Path>) -> anyhow::Result<Git> {
        Ok(Git { data: data.to_path_buf(), open: copy.map(Path::to_path_buf).into_iter().collect(), scratch: Scratch::new(data).await? })
    }

    /// Whether this git merges two commits without a checkout, which tells a conflict before a file is touched (2.38).
    pub async fn merges_apart(&self, project: &Path) -> anyhow::Result<bool> {
        let said = self.ask(At::Folder(project), &["version"]).await?;
        let mut numbers = said.trim_start_matches("git version ").split('.').map_while(|n| n.parse::<u32>().ok());
        Ok((numbers.next().unwrap_or_default(), numbers.next().unwrap_or_default()) >= (2, 38))
    }

    /// Runs git; what it answers is the caller's to judge.
    pub async fn run<S: AsRef<OsStr>>(&self, at: At<'_>, args: &[S]) -> anyhow::Result<Out> {
        self.start(at, args, &[], QUICK, ANSWER_MAX).await
    }

    /// Runs git and gives what it printed, or its word for why it failed.
    pub async fn ask<S: AsRef<OsStr>>(&self, at: At<'_>, args: &[S]) -> anyhow::Result<String> {
        let out = self.run(at, args).await?;
        if out.code != Some(0) {
            bail!("{}", out.why());
        }
        Ok(out.text())
    }

    /// Runs git for a diff of at most `max` bytes.
    pub async fn read<S: AsRef<OsStr>>(&self, at: At<'_>, args: &[S], max: usize) -> anyhow::Result<Out> {
        let out = self.start(at, args, &[], QUICK, max).await?;
        if out.code != Some(0) && !out.cut {
            bail!("{}", out.why());
        }
        Ok(out)
    }

    /// Runs a step that reads or writes files as the repository keeps them, which its settings can name programs for.
    pub async fn write<S: AsRef<OsStr>>(&self, at: At<'_>, args: &[S]) -> anyhow::Result<Out> {
        let mut settings = self.without_programs(at).await?;
        // A name must be on a commit; the person's own, as on those the bot makes there itself, else the app's.
        if self.run(at, &["config", "user.email"]).await?.code != Some(0) {
            settings.extend([("user.name".to_owned(), "OpenRustBot".to_owned()), ("user.email".to_owned(), "tasks@openrustbot.invalid".to_owned())]);
        }
        self.start(at, args, &settings, LONG, ANSWER_MAX).await
    }

    /// What keeps git from starting the programs this repository's own settings name for filtering and merging files.
    /// One the person set for all their repositories is theirs and stays. `false` in its place makes a file that needs
    /// the program stop the step: passed over, the file would be kept or merged as something else than it is.
    async fn without_programs(&self, at: At<'_>) -> anyhow::Result<Vec<(String, String)>> {
        let out = self.run(at, &["config", "--show-scope", "-z", "--get-regexp", r"^(filter|merge)\..*\.(clean|smudge|process|driver)$"]).await?;
        match out.code {
            Some(0) => {}
            // None is set.
            Some(1) => return Ok(vec![]),
            _ => bail!("{}", out.why()),
        }
        let said = String::from_utf8(out.stdout).context("a program's name in the repository's settings is not text")?;
        let mut fields = said.split('\0');
        let (mut all, mut own) = (vec![], vec![]);
        while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
            let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
            let list = if matches!(scope, "local" | "worktree") { &mut own } else { &mut all };
            list.push((key.to_owned(), value.to_owned()));
        }
        let mut put = vec![];
        for (key, value) in own {
            // The last of the person's own settings is the one that holds.
            if all.iter().rfind(|(k, _)| *k == key).is_some_and(|(_, v)| *v == value) {
                continue;
            }
            if let Some(filter) = key.strip_prefix("filter.").and_then(|k| k.rsplit_once('.')).map(|(name, _)| name) {
                put.push((format!("filter.{filter}.required"), "true".to_owned()));
            }
            put.push((key, "false".to_owned()));
        }
        Ok(put)
    }

    async fn start<S: AsRef<OsStr>>(&self, at: At<'_>, args: &[S], more: &[(String, String)], limit: Duration, max: usize) -> anyhow::Result<Out> {
        let mut command = walled(&self.data, &self.scratch, &self.open, Path::new("git"))?;
        match at {
            At::Folder(dir) => command.current_dir(dir),
            At::Copy { path, git_dir } => command.current_dir(path).arg("--git-dir").arg(git_dir).arg("--work-tree").arg(path),
        };
        command.args(args);
        // By the environment, since a name with `=` in it cannot be given in `-c`.
        let settings = SETTINGS.iter().map(|(k, v)| (*k, *v)).chain(more.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        let mut count = 0;
        for (key, value) in settings {
            command.env(format!("GIT_CONFIG_KEY_{count}"), key).env(format!("GIT_CONFIG_VALUE_{count}"), value);
            count += 1;
        }
        command.env("GIT_CONFIG_COUNT", count.to_string());
        for (name, value) in [
            ("LC_ALL", "C"),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_ASKPASS", "false"),
            ("GIT_EDITOR", "false"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            ("GIT_NO_LAZY_FETCH", "1"),
            ("GIT_NO_REPLACE_OBJECTS", "1"),
            // A path is a file's name, never a pattern.
            ("GIT_LITERAL_PATHSPECS", "1"),
        ] {
            command.env(name, value);
        }
        command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let mut child = engine::platform::spawn_tied(&mut command).context("git did not start")?;
        let _group = Group(child.id());
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let whole = async {
            let ((stdout, cut), (stderr, _)) = tokio::try_join!(up_to(stdout, max), up_to(stderr, ERROR_MAX))?;
            anyhow::Ok((stdout, cut, stderr, child.wait().await?))
        };
        let (stdout, cut, stderr, status) = tokio::time::timeout(limit, whole).await.map_err(|_| anyhow::anyhow!("git did not finish in {} seconds", limit.as_secs()))??;
        Ok(Out { code: status.code(), stdout, cut, stderr: String::from_utf8_lossy(&stderr).into_owned() })
    }
}

/// Up to `max` bytes of `from`, and whether there were more; the pipe is closed then, which ends the one writing.
async fn up_to(from: Option<impl AsyncRead + Unpin>, max: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut read = vec![];
    if let Some(from) = from {
        from.take(max as u64 + 1).read_to_end(&mut read).await?;
    }
    let cut = read.len() > max;
    read.truncate(max);
    Ok((read, cut))
}

/// The arguments of a git command that has a path among them.
pub(super) fn args<'a>(words: &[&'a str], path: &'a Path) -> Vec<OsString> {
    words.iter().map(OsString::from).chain([path.as_os_str().to_owned()]).collect()
}
