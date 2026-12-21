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

/// How often the count is read; a report goes only when something was used since the last one.
const LOOK_EVERY: Duration = Duration::from_secs(8);
/// How long it says nothing after the server answered that no phone waits for it, or did not take it.
const NO_PHONE: Duration = Duration::from_secs(5 * 60);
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
        let shows = if crate::os_notice::allowed() { wanted } else { PushLevel::Off };
        // That it shows nothing is said once, whoever is at it; what it shows only stands while it is used.
        let same = last.filter(|(_, level)| *level == shows);
        let idle_seconds = if shows == PushLevel::Off {
            if same.is_some() {
                continue;
            }
            0
        } else {
            let Some(idle) = imp::idle() else { continue };
            let Some(seconds) = to_report(idle, crate::mac_control::since_press(), same.map(|(at, _)| at.elapsed())) else { continue };
            seconds
        };
        let now = Instant::now();
        match api.at_computer(AtComputer { idle_seconds, shows }).await {
            Ok(phones) => {
                last = Some((now, shows));
                quiet_until = (!phones && shows != PushLevel::Off).then(|| now + NO_PHONE);
            }
            // A server from before this, or one that cannot be reached now.
            Err(_) => quiet_until = Some(now + NO_PHONE),
        }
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
