//! Links opened from outside the app, `openrustbot://`: a chat's address opens that chat; a pairing link fills the
//! form that adds its server, and an install link (`mcp`) the form that connects an MCP server. A link can come
//! from any page or message, so it only opens and fills: adding waits for the person to press the button.

use crate::Host;
use crate::chat_menu::chat_of_link;
use crate::text::t;
use rune::{TextEdit, Tx};
use std::sync::OnceLock;

mod mcp;

/// Brings the window forward; it may be closed while the app keeps running.
static FRONT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn bring_forward_with(front: impl Fn() + Send + Sync + 'static) {
    let _ = FRONT.set(Box::new(front));
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Link<'a> {
    Chat(&'a str),
    Pair(&'a str),
    /// An MCP server to connect, or an install link that is refused.
    Mcp(Result<mcp::McpLink, ()>),
}

pub(crate) fn read(url: &str) -> Option<Link<'_>> {
    let url = url.trim();
    if let Some(chat) = chat_of_link(url) {
        return Some(Link::Chat(chat));
    }
    if let Some(server) = mcp::read(url) {
        return Some(Link::Mcp(server));
    }
    protocol::account::PairCode::from_link(url).map(|_| Link::Pair(url))
}

impl Host {
    /// The system's hook: a link opened with this app.
    pub(crate) fn link_opened(&mut self, url: &str, _tx: &mut Tx) {
        if read(url).is_some()
            && let Some(front) = FRONT.get()
        {
            front();
        }
        self.open_outside_link(url);
    }

    pub(crate) fn open_outside_link(&mut self, url: &str) {
        match read(url) {
            // The link that started the app comes before the chats: it waits for them.
            Some(Link::Chat(_) | Link::Mcp(_)) if !self.chat_chosen => self.link_waiting = Some(url.to_owned()),
            Some(Link::Chat(chat)) => {
                let chat = chat.to_owned();
                self.open_chat_link(&chat);
            }
            Some(Link::Pair(link)) => {
                let link = link.to_owned();
                self.open_settings();
                self.open_tab(crate::panels::Tab::Connection);
                self.open_server_form();
                self.settings.server_address = TextEdit::new(&link);
            }
            Some(Link::Mcp(Ok(server))) => {
                self.open_tool(crate::today::Tool::Discover);
                self.open_discover(crate::discover::Part::Connections);
                self.open_custom();
                self.discover.apps.name = TextEdit::new(&server.name);
                self.discover.apps.url = TextEdit::new(&server.url);
                self.discover.apps.from_link = true;
            }
            Some(Link::Mcp(Err(()))) => self.say(t!("discover_link_refused"), None),
            None => {}
        }
        self.rebuild();
    }

    /// The chats came: what a link named opens now.
    pub(crate) fn open_waiting_link(&mut self) {
        if let Some(link) = self.link_waiting.take() {
            self.open_outside_link(&link);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_from_outside_opens_a_chat_or_fills_the_pairing_form() {
        assert_eq!(read(" openrustbot://chat/c-1 "), Some(Link::Chat("c-1")));
        let pair = "openrustbot://pair?url=https%3A%2F%2Fbot.example.com&code=AB-1";
        assert_eq!(read(pair), Some(Link::Pair(pair)));
        assert_eq!(read("openrustbot://connect?code=x"), None);
        assert_eq!(read("leafbot://chat/c-1"), None);
        assert_eq!(read("https://example.com/chat/c-1"), None);
    }
}
