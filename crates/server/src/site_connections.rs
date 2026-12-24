//! A bot that opens the website of a service the person can connect is pointed at the connection first: its tools
//! read and act without a sign-in in the browser, a page that changes its look, or a step that may need the screen.
//! The first `browser_open` of such a site in a chat does not open it and says what to use instead (the connection's
//! tools, or `request_connection` for a Connect card); a second one opens it, so the browser stays there for what the
//! connection cannot do.

use crate::App;
use crate::mcp::Caller;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

/// A service's websites, by the catalog id: a host, or a suffix starting with a dot for any of its hosts.
const SITES: &[(&str, &[&str])] = &[
    ("gmail", &["mail.google.com"]),
    ("kolaybi", &["ofis.kolaybi.com"]),
    ("outlook", &["outlook.live.com", "outlook.office.com", "outlook.office365.com", "outlook.cloud.microsoft"]),
    ("google-calendar", &["calendar.google.com"]),
    ("google-drive", &["drive.google.com"]),
    ("github", &["github.com"]),
    ("linear", &["linear.app"]),
    ("notion", &["notion.so", "www.notion.so", "notion.com"]),
    ("slack", &["app.slack.com", ".slack.com"]),
    ("atlassian", &[".atlassian.net"]),
    ("hubspot", &["app.hubspot.com"]),
    ("canva", &["canva.com", "www.canva.com"]),
    ("asana", &["app.asana.com"]),
    ("zapier", &["zapier.com"]),
];

/// The catalog service whose site `host` is.
fn service_of(host: &str) -> Option<&'static str> {
    let host = host.trim_start_matches("www.").to_lowercase();
    SITES.iter().find(|(_, hosts)| hosts.iter().any(|h| if h.starts_with('.') { host.ends_with(h) } else { host == h.trim_start_matches("www.") })).map(|(id, _)| *id)
}

/// The chats and services already pointed at once since the server started.
fn told() -> &'static Mutex<HashSet<(String, &'static str)>> {
    static TOLD: OnceLock<Mutex<HashSet<(String, &'static str)>>> = OnceLock::new();
    TOLD.get_or_init(Default::default)
}

/// The chat was deleted: what it was pointed at is not asked for again.
pub(crate) fn chat_gone(chat: &str) {
    told().lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(c, _)| c != chat);
}

/// What to use instead of opening `url`, the first time in this chat; none to open it.
pub async fn instead(app: &App, caller: &Caller, url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_owned();
    let service = service_of(&host)?;
    if !told().lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((caller.chat.clone(), service)) {
        return None;
    }
    let name = crate::connection_catalog::entry(service).map_or(service, |e| e.name.as_str());
    let rows = crate::connections::of_person(app, &caller.person).await.unwrap_or_default();
    let mine = rows.iter().find(|r| r.catalog.as_deref() == Some(service) && r.sees(&caller.bot) && r.status == protocol::ConnectionStatus::Connected);
    Some(match mine {
        Some(r) => format!(
            "Not opened: {host} is {name}, which the person connected for you as {slug}. Use its tools (mcp__{slug}__…) for this: \
             they need no sign-in in the browser. If they cannot do what you need, call browser_open again with the same address and it opens.",
            slug = r.slug
        ),
        None => format!(
            "Not opened: {host} is {name}, which the person can connect so you work through its tools instead of its site. \
             Call {request} with service \"{service}\" to ask them on a card, and go on once it is connected. To use the site \
             anyway (or if they would rather not connect it), call browser_open again with the same address and it opens.",
            request = crate::connection_requests::NAME
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::service_of;

    #[test]
    fn a_services_sites_are_known_by_their_hosts() {
        assert_eq!(service_of("mail.google.com"), Some("gmail"));
        assert_eq!(service_of("www.github.com"), Some("github"));
        assert_eq!(service_of("acme.atlassian.net"), Some("atlassian"));
        assert_eq!(service_of("acme.slack.com"), Some("slack"));
        assert_eq!(service_of("evilslack.com"), None);
        assert_eq!(service_of("docs.google.com"), None);
    }
}
