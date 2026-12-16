//! The "only when something came" switches of a routine's settings: mail, WhatsApp messages, and what the person's
//! own work here needs looking after (a card waiting 12 hours, a turn that failed, a task stuck a day), as the server
//! names them in `checkArrived`.

use crate::t;

/// In the order the page shows them, as the server keeps them.
pub(crate) const KINDS: [&str; 5] = ["mail", "whatsapp", "waiting", "failed", "stuck"];

/// A kind's switch title and hint.
pub(crate) fn words(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "mail" => (t!("routine_check_arrived_mail"), t!("routine_check_arrived_mail_hint")),
        "whatsapp" => (t!("routine_check_arrived_whatsapp"), t!("routine_check_arrived_whatsapp_hint")),
        "waiting" => (t!("routine_check_arrived_waiting"), t!("routine_check_arrived_waiting_hint")),
        "failed" => (t!("routine_check_arrived_failed"), t!("routine_check_arrived_failed_hint")),
        _ => (t!("routine_check_arrived_stuck"), t!("routine_check_arrived_stuck_hint")),
    }
}

/// Switches `kind` on or off in the list.
pub(crate) fn flip(list: &mut Vec<String>, kind: &str) {
    if list.iter().any(|a| a == kind) {
        list.retain(|a| a != kind);
    } else {
        list.push(kind.to_owned());
    }
}
