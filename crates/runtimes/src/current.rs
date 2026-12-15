//! Which install of a CLI the server runs. The engines are given `<data>/runtimes/<name>/current-<platform>` and the
//! executable under it, a link to one install beside it, so a version is taken by moving the link: the chats at work
//! go on with the program they started, and the next one starts the one linked. A new install is linked only once it
//! starts and names its version; turns wait for that, as a server built for one version may misread another. When it
//! cannot be had or does not start, the install before it is run. The link moves off a version found broken to the
//! newest earlier install that is not, and one earlier install is kept besides the one in use.

use crate::{MARKER, Pinned, blocked, digest, hex};
use anyhow::{Context, ensure};
use sha2::Sha256;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a new install has to name its version.
const STARTS_WITHIN: Duration = Duration::from_secs(30);

/// How often a start refused because the file is still open for writing is tried again, and how long apart.
const BUSY_TRIES: u32 = 20;
const BUSY_PAUSE: Duration = Duration::from_millis(50);

impl Pinned {
    /// The link the engines are given, beside the installs.
    pub fn current(&self) -> PathBuf {
        self.base().join(format!("current-{}", self.platform))
    }

    /// The executable through the link: what the engines run.
    pub fn current_executable(&self) -> PathBuf {
        self.current().join(&self.artifact.executable)
    }

    fn base(&self) -> PathBuf {
        self.dir.parent().map_or_else(|| self.dir.clone(), Path::to_path_buf)
    }

    /// The installs of this CLI for this platform, by version.
    fn installs(&self) -> Vec<(Vec<u64>, String)> {
        let suffix = format!("-{}", self.platform);
        let mut found: Vec<_> = std::fs::read_dir(self.base())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let version = numbers(name.strip_suffix(&suffix)?)?;
                e.file_type().ok()?.is_dir().then_some((version, name))
            })
            .collect();
        found.sort();
        found
    }

    /// The version of the install `name` (`2.1.336-darwin-arm64`).
    fn version_of<'a>(&self, name: &'a str) -> Option<&'a str> {
        name.strip_suffix(&format!("-{}", self.platform))
    }

    /// Whether the install `name` is whole, holds this CLI's executable where the lock puts it, and is not blocked.
    fn usable(&self, name: &str) -> bool {
        let Some(version) = self.version_of(name) else { return false };
        !blocked(&self.name, version) && whole(&self.base().join(name), &self.artifact.executable)
    }

    /// The install the link names now.
    pub fn in_use(&self) -> Option<String> {
        let target = std::fs::read_link(self.current()).ok()?;
        let name = target.file_name()?.to_string_lossy().into_owned();
        (target == Path::new(&name)).then_some(name)
    }

    /// Readies the link before the server answers. Says whether it names the pinned install, whole, so turns need
    /// not wait: when it does not, they wait for [`Pinned::take_pinned`] or [`Pinned::fall_back`], as a server built
    /// for one version may misread another. A pinned install made before the link existed was run as it is, and is
    /// linked at once.
    pub fn prepare(&self) -> anyhow::Result<bool> {
        let pinned = self.dir_name();
        if !self.usable(&pinned) {
            return Ok(false);
        }
        match self.in_use() {
            Some(name) if name == pinned => Ok(true),
            Some(_) => Ok(false),
            None => {
                self.point_at(&pinned)?;
                Ok(true)
            }
        }
    }

    /// When the pinned install could not be had or did not start: keeps the install in use if it is still usable,
    /// else links the newest earlier one that is. Returns the version run meanwhile, none when there is none.
    pub fn fall_back(&self) -> anyhow::Result<Option<String>> {
        let pinned = self.dir_name();
        let keep = self.in_use().filter(|name| *name != pinned && self.usable(name));
        let name = match keep {
            Some(name) => name,
            None => match self.installs().into_iter().rev().map(|(_, n)| n).find(|n| *n != pinned && self.usable(n)) {
                Some(name) => {
                    self.point_at(&name)?;
                    name
                }
                None => return Ok(None),
            },
        };
        Ok(self.version_of(&name).map(str::to_owned))
    }

    /// Takes the pinned install once it is whole: when it starts and names its version, the link moves to it and the
    /// installs older than the one it replaced are removed. A new install that does not start leaves the link where it
    /// was, and says why.
    pub async fn take_pinned(&self) -> anyhow::Result<()> {
        let pinned = self.dir_name();
        if self.in_use().as_deref() == Some(pinned.as_str()) {
            return Ok(());
        }
        if blocked(&self.name, &self.version) {
            anyhow::bail!("{} {} is known to break with this server; the install before it stays in use", self.name, self.version);
        }
        starts(&self.executable(), &self.version).await.with_context(|| {
            format!("{} {} did not start; the install before it stays in use", self.name, self.version)
        })?;
        let before = self.in_use();
        self.point_at(&pinned)?;
        tracing::info!(cli = %self.name, version = %self.version, "now in use");
        self.prune(before.as_deref());
        Ok(())
    }

    /// Moves the link off an install found broken since it was taken, to the newest earlier one that is not.
    /// Returns the version moved to; an error when there is none to move to, and the broken one stays.
    pub fn leave_blocked(&self) -> anyhow::Result<Option<String>> {
        let Some(name) = self.in_use() else { return Ok(None) };
        let Some(version) = self.version_of(&name) else { return Ok(None) };
        if !blocked(&self.name, version) {
            return Ok(None);
        }
        let to = self.newest_usable().with_context(|| format!("{} {version} is known to break and no earlier install is here", self.name))?;
        self.point_at(&to)?;
        tracing::warn!(cli = %self.name, from = version, to = %to, "left a version known to break");
        Ok(self.version_of(&to).map(str::to_owned))
    }

    fn dir_name(&self) -> String {
        self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn newest_usable(&self) -> Option<String> {
        self.installs().into_iter().rev().map(|(_, name)| name).find(|name| self.usable(name))
    }

    /// Points the link at `name` in one rename, so a chat starting meanwhile finds one install or the other. The
    /// link is relative: the data folder may be moved or copied whole.
    fn point_at(&self, name: &str) -> anyhow::Result<()> {
        let link = self.current();
        let staged = self.base().join(format!(".current-{}-{:016x}", self.platform, rand::random::<u64>()));
        symlink(Path::new(name), &staged).with_context(|| format!("link {}", staged.display()))?;
        if let Err(e) = std::fs::rename(&staged, &link) {
            let _ = std::fs::remove_file(&staged);
            return Err(e).with_context(|| format!("move {} to {name}", link.display()));
        }
        Ok(())
    }

    /// Removes this platform's installs other than the one in use and `kept`, the one it replaced.
    fn prune(&self, kept: Option<&str>) {
        let in_use = self.in_use();
        for (_, name) in self.installs() {
            if Some(name.as_str()) == in_use.as_deref() || Some(name.as_str()) == kept {
                continue;
            }
            match std::fs::remove_dir_all(self.base().join(&name)) {
                Ok(()) => tracing::info!(cli = %self.name, install = %name, "removed an install no longer kept"),
                Err(e) => tracing::warn!(cli = %self.name, install = %name, "could not remove an old install: {e}"),
            }
        }
    }
}

/// `2.1.336` as numbers, for ordering installs.
fn numbers(version: &str) -> Option<Vec<u64>> {
    version.split('.').map(|p| p.parse().ok()).collect()
}

/// Whether the install in `dir` is complete and its executable is the one it was written with. Unlike the check
/// before an install, it changes nothing.
fn whole(dir: &Path, executable: &str) -> bool {
    let Ok(marker) = std::fs::read(dir.join(MARKER)) else { return false };
    let marker: serde_json::Value = serde_json::from_slice(&marker).unwrap_or_default();
    let Ok(file) = std::fs::File::open(dir.join(executable)) else { return false };
    digest::<Sha256>(file).is_ok_and(|d| Some(hex(&d).as_str()) == marker.get("executable").and_then(|v| v.as_str()))
}

/// Runs `bin --version` and checks it names `version`.
async fn starts(bin: &Path, version: &str) -> anyhow::Result<()> {
    let mut busy = 0;
    let out = loop {
        let run = tokio::process::Command::new(bin).arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true).output();
        match tokio::time::timeout(STARTS_WITHIN, run).await.context("it did not answer in time")? {
            // A process forked elsewhere in the server while the install was being written still holds the file open
            // for writing until it runs its own program, which takes moments; until then Linux refuses to run it.
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && busy < BUSY_TRIES => {
                busy += 1;
                tokio::time::sleep(BUSY_PAUSE).await;
            }
            out => break out?,
        }
    };
    ensure!(out.status.success(), "it ended with {}", out.status);
    let named = crate::parse_version(&String::from_utf8_lossy(&out.stdout));
    ensure!(named.as_deref() == Some(version), "it names version {}", named.as_deref().unwrap_or("none"));
    Ok(())
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}
