//! Keeping the bots' browsers small on the desktop app's own server, where they share the person's computer: a
//! browser left alone is closed after a few minutes rather than ten, after half a minute while the computer runs low
//! on memory, and the windows a site opens on its own are closed, since the bot drives only its one page and nobody
//! sees the others. A server elsewhere keeps a browser left alone ten minutes, and half a minute too while its machine
//! or its container runs low on memory: a browser takes hundreds of megabytes, and a server out of memory is stopped
//! by the system, turns and all. A browser on a bot's own computer takes none of this one's memory, and keeps its ten
//! minutes (`Browsers::close_idle`). A page the bot keeps open for the person (`browser_tabs`) stays as long as it said,
//! unless memory runs low. The agents left open without a turn go too while it does (`Runners::close_idle`): each holds
//! as much as a browser, and a small machine would swap to a standstill under them.

use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How long a browser left alone stays open on the desktop app's own server.
pub const LOCAL_IDLE: Duration = Duration::from_secs(3 * 60);
/// The same while the computer runs low on memory.
pub const LOW_MEMORY_IDLE: Duration = Duration::from_secs(30);

/// Closes browsers that sat unused, once in a while, until the server stops.
pub fn spawn_reaper(app: std::sync::Arc<crate::App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        loop {
            let stop = tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(30)) => false,
                _ = stopping.wait_for(|s| *s) => true,
            };
            if stop {
                return;
            }
            let low = memory_low().await;
            app.browsers.close_idle(idle(&app, low)).await;
            if low {
                app.runners.close_idle(crate::runner_watch::LOW_MEMORY_IDLE).await;
            }
        }
    })
}

impl crate::browser::Browsers {
    /// Closes the browsers here nobody has used for `idle`, and one on a bot's computer after [`crate::browser::IDLE`].
    pub async fn close_idle(&self, idle: Duration) {
        let slots: Vec<_> = self.slots.lock().await.iter().map(|(bot, slot)| (bot.clone(), slot.clone())).collect();
        for (bot, slot) in slots {
            // One in use now is not idle, nor one its owner watches.
            if self.watched(&bot) {
                continue;
            }
            let Ok(mut slot) = slot.try_lock() else { continue };
            // One on the bot's computer takes nothing of this one's memory, so it keeps the usual time there.
            let idle = |s: &crate::browser::Session| if s.desktop() { crate::browser::IDLE } else { idle };
            if slot.session.as_ref().is_some_and(|s| closes(s.last_used.elapsed(), idle(s), s.kept_open.is_some_and(|t| t > Instant::now())))
                && let Some(session) = slot.session.take()
            {
                session.kill().await;
                self.show(&bot, None);
            }
        }
    }
}

/// Whether a browser nobody used for `unused` closes, when one left alone stays open for `idle`: one `kept` for the
/// person only gives way to a shortage of memory.
fn closes(unused: Duration, idle: Duration, kept: bool) -> bool {
    unused >= idle && (!kept || idle <= LOW_MEMORY_IDLE)
}

/// How long a browser left alone stays open, with the computer `low` on memory or not.
fn idle(app: &crate::App, low: bool) -> Duration {
    if app.config.local { idle_for(low) } else if low { LOW_MEMORY_IDLE } else { crate::browser::IDLE }
}

fn idle_for(low: bool) -> Duration {
    if low { LOW_MEMORY_IDLE } else { LOCAL_IDLE }
}

/// Whether the computer runs low on memory: the system says it is critical on a Mac, and less than a tenth is
/// available on Linux. A Mac says it is pressed (its warning level) as soon as it compresses memory, which a busy one
/// does most of the time, so only critical gives way, on the person's own Mac as on a server.
async fn memory_low() -> bool {
    if cfg!(target_os = "macos") {
        return mac_level().await.is_some_and(|l| mac_critical(&l));
    }
    // A container sees the machine's memory in `/proc/meminfo`, not the share it may take: that is in its cgroup, by
    // the files of version 2, or of version 1 on hosts that still use it.
    let read = async |path: &str| tokio::fs::read_to_string(path).await.ok();
    let v2 = async {
        let (max, current) = (read("/sys/fs/cgroup/memory.max").await?, read("/sys/fs/cgroup/memory.current").await?);
        Some(cgroup_low(&max, &current, &read("/sys/fs/cgroup/memory.stat").await.unwrap_or_default(), "inactive_file"))
    };
    let v1 = async {
        let max = read("/sys/fs/cgroup/memory/memory.limit_in_bytes").await?;
        let current = read("/sys/fs/cgroup/memory/memory.usage_in_bytes").await?;
        let stat = read("/sys/fs/cgroup/memory/memory.stat").await.unwrap_or_default();
        Some(cgroup_low(&max, &current, &stat, "total_inactive_file"))
    };
    let cgroup = match v2.await {
        Some(low) => low,
        None => v1.await.unwrap_or(false),
    };
    cgroup || read("/proc/meminfo").await.is_some_and(|text| linux_low(&text))
}

/// Version 1 writes no limit as the largest page-aligned number it holds; anything this big is none.
const NO_CGROUP_LIMIT: u64 = 1 << 62;

/// Whether less than a tenth of a cgroup's limit is left; one with no limit (`max`, or the huge number version 1
/// writes) is never low by it. What it uses counts the files it read lately, which the kernel lets go of when memory
/// is wanted (`cached`, named in its `memory.stat`): a server that reads its database fills its limit with them and is
/// not short of memory for that.
fn cgroup_low(max: &str, current: &str, stat: &str, cached: &str) -> bool {
    let cached = stat.lines().find_map(|l| l.strip_prefix(cached)?.strip_prefix(' ')?.trim().parse::<u64>().ok()).unwrap_or(0);
    match (max.trim().parse::<u64>(), current.trim().parse::<u64>()) {
        (Ok(max), Ok(current)) if max > 0 && max < NO_CGROUP_LIMIT => max.saturating_sub(current.saturating_sub(cached)) < max / 10,
        _ => false,
    }
}

/// The Mac's memory pressure level as the system gives it, if it does.
async fn mac_level() -> Option<String> {
    let asked = tokio::process::Command::new("/usr/sbin/sysctl").args(["-n", "kern.memorystatus_vm_pressure_level"]).kill_on_drop(true).output();
    match tokio::time::timeout(Duration::from_secs(5), asked).await {
        Ok(Ok(out)) if out.status.success() => Some(String::from_utf8_lossy(&out.stdout).into_owned()),
        _ => None,
    }
}

/// The Mac's pressure level: 1 normal, 2 warning, 4 critical.
fn mac_critical(level: &str) -> bool {
    level.trim().parse::<u32>().is_ok_and(|l| l >= 4)
}

fn linux_low(meminfo: &str) -> bool {
    let field = |name: &str| {
        meminfo.lines().find_map(|l| l.strip_prefix(name)?.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
    };
    match (field("MemAvailable:"), field("MemTotal:")) {
        (Some(available), Some(total)) if total > 0 => available * 10 < total,
        _ => false,
    }
}

/// The pages of a browser the server started besides the one the bot drives. One that a site opened in a step is
/// closed at the end of the next, so a window that finishes its work and closes itself is given that long.
pub struct Strays {
    devtools: crate::browser_devtools::Devtools,
    driven: String,
    seen: HashSet<String>,
    /// Tabs the bot opened itself (`browser_tabs`), which stay.
    kept: HashSet<String>,
}

impl Strays {
    /// For the browser with `devtools`, whose page `driven` (its DevTools address or id) the bot drives.
    pub(crate) fn new(devtools: crate::browser_devtools::Devtools, driven: &str) -> Self {
        Strays { devtools, driven: driven.rsplit('/').next().unwrap_or_default().to_owned(), seen: HashSet::new(), kept: HashSet::new() }
    }

    /// The bot drives tab `target` now: that one stays, and the one it left is its own and stays too.
    pub fn drive(&mut self, target: &str) {
        let left = std::mem::replace(&mut self.driven, target.to_owned());
        self.kept.insert(left);
    }

    /// Keeps tab `target` from the sweep, or no longer (it was closed).
    pub fn keep(&mut self, target: &str, kept: bool) {
        if kept {
            self.kept.insert(target.to_owned());
        } else {
            self.kept.remove(target);
        }
    }

    /// Closes the other pages seen at the last sweep and still open. A failure leaves them for the browser's own end.
    pub async fn sweep(&mut self, http: &reqwest::Client) {
        let Ok(pages) = self.devtools.pages(http).await else { return };
        let others: HashSet<String> = pages.into_iter().filter(|id| *id != self.driven && !self.kept.contains(id)).collect();
        for id in others.intersection(&self.seen) {
            self.devtools.close(http, id).await;
        }
        self.seen = others.difference(&self.seen).cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn low_memory_is_read_from_the_system() {
        assert!(!mac_critical("1\n") && !mac_critical("2\n") && mac_critical("4\n") && !mac_critical("garbage"));
        assert!(linux_low("MemTotal:       16000000 kB\nMemFree: 1 kB\nMemAvailable:    1000000 kB\n"));
        assert!(!linux_low("MemTotal:       16000000 kB\nMemAvailable:    8000000 kB\n"));
        assert!(!linux_low("nothing here"));
        let v2 = "inactive_file";
        assert!(cgroup_low("1000000000\n", "950000000\n", "", v2) && !cgroup_low("1000000000", "500000000", "", v2));
        assert!(!cgroup_low("max\n", "950000000", "", v2) && !cgroup_low("", "", "", v2));
        let stat = "anon 400000000\nfile 550000000\nactive_file 50000000\ninactive_file 500000000\n";
        assert!(!cgroup_low("1000000000", "950000000", stat, v2), "files read lately that the kernel can drop are not a shortage");
        // Version 1 names the files differently, and writes no limit as a huge number.
        let v1 = "total_inactive_file";
        let stat = "cache 600000000\ninactive_file 1\ntotal_inactive_file 500000000\n";
        assert!(cgroup_low("2147483648\n", "2100000000\n", "", v1));
        assert!(!cgroup_low("1000000000", "950000000", stat, v1), "version 1's files read lately are not a shortage either");
        assert!(!cgroup_low("9223372036854771712\n", "9000000000000000000", "", v1), "no limit is never low");
        assert_eq!((idle_for(false), idle_for(true)), (LOCAL_IDLE, LOW_MEMORY_IDLE));
        assert!(LOCAL_IDLE < crate::browser::IDLE);
    }

    #[test]
    fn a_page_kept_for_the_person_gives_way_only_to_a_shortage_of_memory() {
        assert!(closes(LOCAL_IDLE, LOCAL_IDLE, false) && !closes(Duration::from_secs(60), LOCAL_IDLE, false));
        assert!(!closes(Duration::from_secs(1800), LOCAL_IDLE, true));
        assert!(closes(Duration::from_secs(1800), LOW_MEMORY_IDLE, true));
    }

    #[tokio::test]
    async fn a_page_a_site_opened_is_closed_at_the_end_of_the_next_step_and_the_drivens_never() {
        use axum::extract::{Path, State};
        use axum::routing::get;
        type Shared = Arc<Mutex<(Vec<&'static str>, Vec<String>)>>;
        let state: Shared = Arc::new(Mutex::new((vec!["driven", "popup", "own", "left"], vec![])));
        let router = axum::Router::new()
            .route(
                "/json/list",
                get(|State(s): State<Shared>| async move {
                    let open = s.lock().unwrap().0.clone();
                    let mut list: Vec<serde_json::Value> = open.iter().map(|id| serde_json::json!({ "id": id, "type": "page" })).collect();
                    list.push(serde_json::json!({ "id": "worker", "type": "service_worker" }));
                    axum::Json(serde_json::Value::Array(list))
                }),
            )
            .route(
                "/json/close/{id}",
                get(|State(s): State<Shared>, Path(id): Path<String>| async move {
                    let mut s = s.lock().unwrap();
                    s.0.retain(|o| *o != id);
                    s.1.push(id);
                }),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let http = reqwest::Client::new();
        let mut strays = Strays::new(crate::browser_devtools::Devtools::Port(port), "ws://127.0.0.1:1/devtools/page/left");
        strays.sweep(&http).await;
        assert!(state.lock().unwrap().1.is_empty(), "the step that opened it keeps it");
        // The bot opened one tab itself and went on in another; the one it left is its own too.
        strays.keep("own", true);
        strays.drive("driven");
        strays.sweep(&http).await;
        assert_eq!(state.lock().unwrap().1, vec!["popup".to_owned()]);
        assert_eq!(state.lock().unwrap().0, vec!["driven", "own", "left"]);
        // One it closed is no longer kept.
        strays.keep("own", false);
        strays.sweep(&http).await;
        strays.sweep(&http).await;
        assert_eq!(state.lock().unwrap().0, vec!["driven", "left"]);
    }
}
