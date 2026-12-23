//! A bot's command that macOS refused (Apple events -1743, assistive access, screen recording, a protected folder)
//! failed with words the person rarely connects to a switch in System Settings. While the window is on this Mac's own
//! server, the open chat's last answer is read for such a refusal, and a bar over the composer says what macOS wants
//! and opens the pane. Screen recording and accessibility are checked again each time the window is drawn, so coming
//! back from System Settings shows them given; the others macOS does not let an app read, so their bar says to ask
//! the bot to try again.
//!
//! On a server elsewhere a bot's commands run on another machine, whose refusals no switch here changes: there only a
//! step this app itself could not take on this Mac's screen is read.

use crate::actions::button;
use crate::{Host, shell, t};
use protocol::{Author, Part, ToolStatus};
use rune::tok::TextStyle;
use rune::{El, Tx, icon, row, text};
use session_view::palette::Pal;
use std::cell::RefCell;
use std::collections::HashSet;

/// What macOS wanted the bot's command to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    /// Sending Apple events to another app (`osascript` telling Mail or Finder).
    Automation,
    /// Pressing and reading other apps through System Events.
    Accessibility,
    /// Taking a picture of the screen.
    ScreenRecording,
    /// A folder macOS guards (Desktop, Documents, Mail, Messages).
    Files,
}

impl Need {
    fn pane(self) -> &'static str {
        match self {
            Need::Automation => "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation",
            Need::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
            Need::ScreenRecording => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            Need::Files => "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Need::Automation => t!("mac_denied_automation"),
            Need::Accessibility => t!("mac_denied_accessibility"),
            Need::ScreenRecording => t!("mac_denied_screen"),
            Need::Files => t!("mac_denied_files"),
        }
    }

    /// Whether it is given now, for the two macOS lets an app ask about; none for the others. What macOS says of this
    /// window holds for the bot's commands only when a desktop app started the server they run under: one started by
    /// hand, or joined from elsewhere, has the permissions of whatever started it.
    /// A step on the screen is this app's own (`ours`), so there it always holds.
    fn given(self, ours: bool) -> Option<bool> {
        if !ours && crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_none() {
            return None;
        }
        match self {
            Need::ScreenRecording => Some(crate::screen_native::may_capture()),
            Need::Accessibility => Some(crate::screen_native::may_read(false)),
            Need::Automation | Need::Files => None,
        }
    }
}

/// Where in the home folder macOS guards what an app reads: an "Operation not permitted" elsewhere is the ordinary
/// refusal of a file's own permissions, a sandbox or the system's protection, which no switch in Settings changes.
const GUARDED: &[&str] = &[
    "/desktop", "/documents", "/downloads", "/pictures", "/movies", "/music", "/library/mail", "/library/messages", "/library/safari",
    "/library/calendars", "/library/reminders", "/library/mobile documents", "/library/containers", "/library/group containers",
    "/library/application support/addressbook", "/library/cookies",
];

/// The refusal a failed step's words show, if they show one. The narrower signs come first: an `osascript` refused
/// assistive access also says "not allowed".
pub(crate) fn need_in(error: &str) -> Option<Need> {
    let e = error.to_lowercase();
    if e.contains("-1743") || e.contains("not authorized to send apple events") || e.contains("erraeeventnotpermitted") {
        Some(Need::Automation)
    } else if e.contains("assistive access") || e.contains("-25211") || e.contains("(-1719)") {
        Some(Need::Accessibility)
    } else if e.contains("could not create image from display") || e.contains("screen recording") || e.contains("screencapture") && e.contains("not permitted") {
        Some(Need::ScreenRecording)
    } else if e.contains("operation not permitted") && GUARDED.iter().any(|g| e.contains(g)) {
        Some(Need::Files)
    } else {
        None
    }
}

/// The refusal in a failed step's words on a server elsewhere: only of a step this app was to take here.
fn need_from_elsewhere(error: &str) -> Option<Need> {
    error.contains(crate::mac_control::NOT_YET).then(|| need_in(error)).flatten()
}

thread_local! {
    /// The answers whose bar the person closed, for as long as the window is open; the window is drawn on one thread.
    static CLOSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// The refusal in the open chat's running turn, or else in its last answer, with the answer's id.
fn found(s: &Host) -> Option<(String, Need)> {
    if !s.offers_screen() {
        return None;
    }
    let chat = s.chat.as_deref()?;
    let need_in = if s.on_this_mac() { need_in } else { need_from_elsewhere };
    let in_parts = |parts: &[Part]| {
        parts.iter().rev().find_map(|p| match p {
            Part::Tool { status: ToolStatus::Failed, error: Some(error), .. } => need_in(error),
            _ => None,
        })
    };
    if let Some(live) = s.store.live(chat) {
        return in_parts(&live.parts).map(|need| (live.turn.clone(), need));
    }
    let last = s.store.messages(chat).iter().rev().find(|m| matches!(m.author, Author::Bot { .. }))?;
    in_parts(&last.parts).map(|need| (last.turn.clone().unwrap_or_else(|| last.id.clone()), need))
}

pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    let (answer, need) = found(s)?;
    if CLOSED.with(|c| c.borrow().contains(&answer)) {
        return None;
    }
    let given = need.given(!s.on_this_mac());
    let words = if given == Some(true) { t!("mac_denied_given", need = need.name()) } else { t!("mac_denied_needs", need = need.name()) };
    let mut line = row()
        .key("mac-denied")
        .mx(16.0)
        .mb(8.0)
        .pl(12.0)
        .pr(6.0)
        .py(6.0)
        .gap(8.0)
        .radius(10.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .center_y()
        .label(t!("mac_denied_label").to_owned())
        .child(icon(&shell::SHIELD_CHECK, 14.0).color(p.muted))
        .child(text(words).font(TextStyle::new(13.0, 500.0)).color(p.text).grow(1.0).min_w(0.0));
    if given != Some(true) {
        let pane = need.pane();
        line = line.child(button(p, "mac-denied-open".into(), t!("mac_denied_open"), &shell::EXTERNAL_LINK).on_press(move |_: &mut Host| {
            let _ = crate::system_open::open(pane);
        }));
    }
    Some(line.child(button(p, "mac-denied-close".into(), t!("mac_denied_close"), &shell::X).on_press(move |_: &mut Host, tx: &mut Tx| {
        CLOSED.with(|c| c.borrow_mut().insert(answer.clone()));
        tx.instant();
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refusals_macos_gives_are_told_apart() {
        assert_eq!(need_in("Exit code 1 execution error: Not authorized to send Apple events to Mail. (-1743)"), Some(Need::Automation));
        assert_eq!(need_in("System Events got an error: osascript is not allowed assistive access. (-1719)"), Some(Need::Accessibility));
        assert_eq!(need_in("Exit code 1 could not create image from display"), Some(Need::ScreenRecording));
        assert_eq!(need_in("ls: /Users/me/Library/Mail: Operation not permitted"), Some(Need::Files));
        assert_eq!(need_in("ls: nope: No such file or directory"), None);
        assert_eq!(need_in("chmod: /usr/bin/x: Operation not permitted"), None, "not a folder macOS guards");
    }

    #[test]
    fn what_another_machine_refuses_asks_for_nothing_here() {
        assert_eq!(need_from_elsewhere("chown: /data/documents/a.txt: Operation not permitted"), None);
        let ours = format!("{}see the screen yet: the person has to allow it in System Settings › Privacy & Security › Screen Recording.", crate::mac_control::NOT_YET);
        assert_eq!(need_from_elsewhere(&ours), Some(Need::ScreenRecording));
    }
}
