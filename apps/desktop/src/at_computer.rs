//! Telling the server the person is at this computer, so their phones stay quiet while the news shows here
//! (`POST /api/push/computer`). It goes by the system's own count of the time since a key or the pointer was last
//! used, in any app; what was used is not known here and not told.
//!
//! Only a computer that shows the news may keep a phone quiet: with this computer's notifications off, or refused in
//! the system's settings, the server is told it shows none.

use crate::prefs::Notify;
use protocol::{AtComputer, PushLevel};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// How often the count is read, so the first touch after a pause is told before the server takes the person for gone.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// A report goes only when something was used since the last one, and not sooner after it than this.
const SAY_EVERY: Duration = Duration::from_secs(8);
/// The same while no phone waits for it. Shorter than the least time a person may choose, so the server knows of them
/// already when a phone is added or the choice made on one.
const NO_PHONE: Duration = Duration::from_secs(20);
/// How long a server from before this is not asked again.
const OLD_SERVER: Duration = Duration::from_secs(5 * 60);
/// How long a report may take: less than the lateness the server allows for a touch (`push_away`).
const ANSWER_WITHIN: Duration = Duration::from_secs(4);
/// A press of a bot's own and the system's count of it are this close together.
const BOTS_OWN: Duration = Duration::from_secs(1);

/// What this computer's notifications show, for the task that reports; gone with the server the window leaves.
#[derive(Default)]
pub(crate) struct AtThis(Option<watch::Sender<(PushLevel, u64)>>);

impl AtThis {
    /// Has the next report go at once, to be called after the person changed when their phones are told.
    pub(crate) fn again(&self) -> impl FnOnce() + Send + 'static {
        let told = self.0.clone();
        move || {
            if let Some(told) = told {
                told.send_modify(|now| now.1 += 1);
            }
        }
    }
}

fn level(notify: Notify) -> PushLevel {
    match notify {
        Notify::All => PushLevel::All,
        Notify::NeedsYou => PushLevel::NeedsYou,
        Notify::Off => PushLevel::Off,
    }
}

/// The seconds to report: rounded up, so the server never takes the last touch for later than it was. None when
/// nothing was used since the last report, or the last touch was a bot's (`bot` ago) rather than the person's.
fn to_report(idle: Duration, bot: Option<Duration>, reported: Option<Duration>) -> Option<u32> {
    if bot.is_some_and(|b| idle + BOTS_OWN >= b) || reported.is_some_and(|r| idle >= r) {
        return None;
    }
    u32::try_from(idle.as_millis().div_ceil(1000)).ok()
}

impl crate::Host {
    /// Starts the reports over, for a changed `api`: the task under way speaks for the one it was started with.
    pub(crate) fn at_computer_anew(&mut self) {
        self.this_mac.at = AtThis::default();
        self.at_computer_sync();
    }

    /// Starts the reports for the server in the window, and keeps them to what this computer shows.
    pub(crate) fn at_computer_sync(&mut self) {
        let shows = level(self.prefs.notify);
        if let Some(told) = &self.this_mac.at.0 {
            told.send_if_modified(|now| std::mem::replace(&mut now.0, shows) != shows);
            return;
        }
        if rune::is_headless() || !self.connected {
            return;
        }
        let Some(rt) = &self.runtime else { return };
        let (tell, told) = watch::channel((shows, 0));
        rt.spawn(report(self.api.clone(), told));
        self.this_mac.at.0 = Some(tell);
    }
}

async fn report(api: client::Api, mut told: watch::Receiver<(PushLevel, u64)>) {
    let computer = tokio::task::spawn_blocking(crate::servers::device_name).await.ok();
    let mut last: Option<(Instant, PushLevel)> = None;
    let mut quiet_until: Option<Instant> = None;
    loop {
        tokio::select! {
            () = tokio::time::sleep(LOOK_EVERY) => {}
            changed = told.changed() => {
                if changed.is_err() {
                    return;
                }
                quiet_until = None;
            }
        }
        if quiet_until.is_some_and(|t| Instant::now() < t) {
            continue;
        }
        let wanted = told.borrow_and_update().0;
        let said = |level: PushLevel| last.filter(|(_, l)| *l == level).map(|(at, _)| at.elapsed());
        let touched = imp::idle().and_then(|idle| to_report(idle, crate::mac_control::since_press(), said(wanted)));
        // That it shows nothing is said once, whoever is at it; what it shows only stands while it is used.
        let (idle_seconds, shows) = match touched {
            _ if wanted == PushLevel::Off => (0, PushLevel::Off),
            Some(_) if !crate::os_notice::allowed() => (0, PushLevel::Off),
            Some(seconds) => (seconds, wanted),
            None => continue,
        };
        if shows == PushLevel::Off && said(PushLevel::Off).is_some() {
            continue;
        }
        let now = Instant::now();
        let at = AtComputer { idle_seconds, shows, computer: computer.clone() };
        // A connection that died while the computer slept may never answer, nor fail.
        let wait = match tokio::time::timeout(ANSWER_WITHIN, api.at_computer(&at)).await {
            Ok(Ok(Some(phones))) => {
                last = Some((now, shows));
                if phones || shows == PushLevel::Off { SAY_EVERY } else { NO_PHONE }
            }
            Ok(Ok(None)) => OLD_SERVER,
            // Not taken now, as while the server starts again: the same touch is said at the next turn.
            Ok(Err(_)) | Err(_) => SAY_EVERY,
        };
        quiet_until = Some(now + wait);
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::time::Duration;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    }

    /// The keyboard and pointer themselves, and any kind of event from them.
    const HID_STATE: i32 = 1;
    const ANY_INPUT: u32 = u32::MAX;

    pub fn idle() -> Option<Duration> {
        // SAFETY: takes two numbers and gives one; it needs no permission.
        let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(HID_STATE, ANY_INPUT) };
        Duration::try_from_secs_f64(seconds).ok()
    }
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    #[repr(C)]
    struct LastInput {
        size: u32,
        /// The system's tick count, in milliseconds, which starts over every 49 days.
        tick: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(info: *mut LastInput) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount() -> u32;
    }

    pub fn idle() -> Option<Duration> {
        let mut last = LastInput { size: 8, tick: 0 };
        // SAFETY: `last` is a LASTINPUTINFO with its size set, alive for the call.
        let (read, now) = unsafe { (GetLastInputInfo(&raw mut last), GetTickCount()) };
        (read != 0).then(|| Duration::from_millis(u64::from(now.wrapping_sub(last.tick))))
    }
}

/// Linux desktops each count this their own way, and some not at all: nothing is reported, and the phones are told as
/// they were.
#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    pub fn idle() -> Option<std::time::Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_is_reported_once_and_a_bots_press_is_not_the_persons() {
        let s = Duration::from_secs;
        assert_eq!(to_report(Duration::from_millis(1200), None, None), Some(2), "never later than it was");
        assert_eq!(to_report(s(3), None, Some(s(8))), Some(3), "used since the last report");
        assert_eq!(to_report(s(20), None, Some(s(8))), None, "not used since");
        assert_eq!(to_report(s(2), Some(s(2)), None), None, "the bot pressed last");
        assert_eq!(to_report(s(2), Some(s(40)), None), Some(2), "the person did, after the bot");
    }
}
