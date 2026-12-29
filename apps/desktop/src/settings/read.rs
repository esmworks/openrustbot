//! Whether the settings have what they show, so a picture of them is not taken half read.

use super::Tab;
use crate::Host;

/// `pairing` also waits for the phone's code.
pub(crate) fn read(s: &Host, pairing: bool) -> bool {
    let f = &s.settings;
    let tab = match f.tab {
        Tab::Connections => f.connect.list.is_some(),
        Tab::Vault => f.connect.keys.is_some() && f.connect.logins.list.is_some() && f.connect.contacts.list.is_some() && f.connect.payment.list.is_some() && f.connect.apis.list.is_some() && f.connect.managers.list.is_some(),
        Tab::Notices => f.notices.push.is_some(),
        Tab::Problems => !s.owns_server() || f.problems.answered(),
        Tab::Usage => f.usage.report.is_some(),
        Tab::WhatsApp => f.whatsapp.links.is_some() && f.whatsapp.chats.drafts.is_some() && (f.whatsapp.shown().is_none() || f.whatsapp.chats.list.is_some()),
        Tab::Memory => f.memory.is_some(),
        Tab::Services => f.memory.is_some() && s.voice.settings.is_some(),
        // The model choices and the subscriptions are shown to whoever manages the server.
        Tab::Providers => !s.manages() || (f.subs.list.is_some() && f.server.is_some()),
        Tab::Features => f.server.is_some(),
        Tab::Connection => f.here_running.is_some(),
        _ => true,
    };
    f.providers.is_some() && f.notes.is_some() && f.sessions.is_some() && (!pairing || f.pair.is_some()) && tab
}
