//! How many computers are awake at once. Each bot keeps a computer of its own, its files, browser and sign-ins in it;
//! what is shared is the machine's memory. On the desktop app's own server the computers share the person's own
//! machine, so at most as many wake as fit beside the person's own work: when one more is needed, the one left alone
//! longest is put to sleep first, and wakes again in seconds when its bot needs it. A computer that is at work, waited
//! on, controlled or watched is never put to sleep for another. The computer service of a server elsewhere keeps its
//! own count and refuses one too many; then the same happens there.

use super::{Computers, is_kulube};
use crate::App;
use protocol::ComputerPhase;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

/// The environment variable that sets how many computers may be awake at once.
pub const ENV: &str = "OPENRUSTBOT_COMPUTER_MAX";

/// What is left to the person's own work on the desktop app's machine.
const KEPT_FOR_THE_PERSON: u64 = 8 << 30;

/// The most computers awake at once by default, whatever the memory.
const MOST: u64 = 6;

/// What the computer service says when it already runs as many as it may (`apps/computer`).
const SERVICE_FULL: &str = "computers at once";

/// How many computers may be awake at once: the number set for this server, else, on the desktop app's own server,
/// as many as fit in its memory beside the person's work. None on a server elsewhere, where its service counts.
pub(super) fn most(app: &App, computers: &Computers, bin: &Path) -> Option<usize> {
    if let Some(n) = *computers.most.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
        return Some(n.max(1));
    }
    if let Some(n) = std::env::var(ENV).ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0) {
        return Some(n);
    }
    app.config.local.then(|| fitting(memory(), desktop_bytes(bin)))
}

/// How many desktops of `each` bytes fit in `total`, beside the person's work.
pub fn fitting(total: Option<u64>, each: u64) -> usize {
    let Some(total) = total else { return 2 };
    let n = (total.saturating_sub(KEPT_FOR_THE_PERSON) / each.max(1)).clamp(1, MOST);
    usize::try_from(n).unwrap_or(1)
}

/// What one desktop takes: a virtual machine keeps what it was given, a container grows to its ceiling.
fn desktop_bytes(bin: &Path) -> u64 {
    if is_kulube(bin) { 2 << 30 } else { 4 << 30 }
}

/// This machine's memory, read once.
fn memory() -> Option<u64> {
    static MEMORY: OnceLock<Option<u64>> = OnceLock::new();
    *MEMORY.get_or_init(read_memory)
}

#[cfg(target_os = "macos")]
fn read_memory() -> Option<u64> {
    let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(target_os = "linux")]
fn read_memory() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: u64 = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.split_whitespace().next()?.parse().ok()?;
    kib.checked_mul(1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn read_memory() -> Option<u64> {
    None
}

/// Whether docker refused to start a computer because the service already runs as many as it may.
pub(super) fn service_full(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.to_string().contains(SERVICE_FULL))
}

impl Computers {
    /// Sets how many computers may be awake at once, in place of `OPENRUSTBOT_COMPUTER_MAX` and the machine's memory.
    pub fn set_most(&self, most: Option<usize>) {
        *self.most.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = most;
    }

    /// Puts computers to sleep until `bot`'s can wake beside the others within `most`; an error when the ones
    /// awake are all in use.
    pub(super) async fn make_room(&self, app: &App, bot: &str, most: usize) -> anyhow::Result<()> {
        loop {
            let awake = self.awake_besides(bot);
            if awake < most {
                return Ok(());
            }
            if !self.sleep_one(app, bot).await {
                anyhow::bail!(
                    "{awake} computers are awake and all of them are in use; one goes to sleep once it is left alone, then this one can start."
                );
            }
        }
    }

    fn awake_besides(&self, bot: &str) -> usize {
        let desks = self.desks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        desks.iter().filter(|(b, d)| *b != bot && matches!(d.status, ComputerPhase::Running | ComputerPhase::Starting)).count()
    }

    /// Puts to sleep the computer, other than `bot`'s, left alone longest that nothing uses now. Says whether one was.
    pub(super) async fn sleep_one(&self, app: &App, bot: &str) -> bool {
        for other in self.free_by_age(bot) {
            let lock = self.start_lock(&other).await;
            let Ok(_one) = lock.try_lock() else { continue };
            if !self.free_by_age(bot).contains(&other) {
                continue;
            }
            tracing::info!(bot = %other, waking = bot, "the computer is put to sleep to make room");
            self.stop_running(app, &other).await;
            return true;
        }
        false
    }

    /// The computers awake that nothing uses now, left alone longest first: no step on them or waiting for them, no
    /// person in control or watching, no command left running in the background.
    fn free_by_age(&self, bot: &str) -> Vec<String> {
        let watched: Vec<String> = self
            .screens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(_, viewers)| !viewers.is_empty())
            .map(|(b, _)| b.clone())
            .collect();
        let now = Instant::now();
        let desks = self.desks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut free: Vec<(Option<Instant>, String)> = desks
            .iter()
            .filter(|(b, d)| {
                *b != bot
                    && d.status == ComputerPhase::Running
                    && d.busy == 0
                    && d.waiting == 0
                    && d.controller.is_none()
                    && !watched.contains(b)
                    && d.awake_until.values().all(|t| now >= *t)
            })
            .map(|(b, d)| (d.last_used, b.clone()))
            .collect();
        free.sort();
        free.into_iter().map(|(_, b)| b).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn as_many_desktops_wake_as_fit_beside_the_persons_work() {
        let gib = |n: u64| n << 30;
        assert_eq!(fitting(Some(gib(18)), gib(2)), 5);
        assert_eq!(fitting(Some(gib(18)), gib(4)), 2);
        assert_eq!(fitting(Some(gib(8)), gib(2)), 1, "one at least");
        assert_eq!(fitting(Some(gib(64)), gib(2)), 6, "six at most");
        assert_eq!(fitting(None, gib(2)), 2, "an unknown machine");
    }
}
