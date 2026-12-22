//! `openrustbot://mcp/install?name=<name>&config=<base64 of JSON>`: a page's "add to" button for an MCP server, in the
//! form other apps' install links take, with the server's object for `config` (`{"type":"http","url":"https://…"}`).
//!
//! Anyone can write such a link, so it only fills the form of a server added by its address, and says so there; the
//! person connects it. What a link cannot be trusted with is refused rather than left out unseen: a command to run on
//! the computer, and request headers or variables, which would sign the person in as whoever made the link.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use serde_json::Value;

const NAME_MAX: usize = 80;
const URL_MAX: usize = 2_000;

#[derive(Debug, PartialEq, Eq, Clone)]
pub(crate) struct McpLink {
    pub name: String,
    pub url: String,
}

/// The server a link adds, `Err` when it is such a link but not one to take; none for any other link.
pub(super) fn read(link: &str) -> Option<Result<McpLink, ()>> {
    let query = protocol::account::link_rest(link)?.strip_prefix("mcp/install")?;
    Some(query.strip_prefix('?').and_then(taken).ok_or(()))
}

fn taken(query: &str) -> Option<McpLink> {
    let field = |key: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == key).and_then(|(_, v)| protocol::account::decode(v));
    let packed = field("config")?;
    let packed = packed.trim_end_matches('=');
    let json = STANDARD_NO_PAD.decode(packed).or_else(|_| URL_SAFE_NO_PAD.decode(packed)).ok()?;
    let config: Value = serde_json::from_slice(&json).ok()?;
    let config = config.as_object()?;
    // Only what is known to be harmless is let through, so a field added to the format later is not missed.
    if config.keys().any(|k| !matches!(k.as_str(), "type" | "url" | "name" | "description")) {
        return None;
    }
    if !matches!(config.get("type").map(|t| t.as_str().unwrap_or_default()), None | Some("http" | "streamable-http" | "streamableHttp")) {
        return None;
    }
    let url = config.get("url")?.as_str()?.trim();
    let host = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains('@') || url.len() > URL_MAX || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let name = field("name").unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
    Some(McpLink { name: name.trim().to_owned(), url: url.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(config: &str) -> String {
        format!("openrustbot://mcp/install?name=My%20tools&config={}", base64::engine::general_purpose::STANDARD.encode(config).replace('+', "%2B").replace('=', "%3D"))
    }

    #[test]
    fn a_link_fills_the_address_and_the_name() {
        let made = Some(Ok(McpLink { name: "My tools".into(), url: "https://example.com/mcp?a=1".into() }));
        assert_eq!(read(&link(r#"{"type":"http","url":"https://example.com/mcp?a=1"}"#)), made);
        assert_eq!(read(&link(r#"{"url":"https://example.com/mcp?a=1"}"#)), made);
        assert_eq!(read("openrustbot://chat/c-1"), None);
    }

    #[test]
    fn a_link_that_runs_a_command_or_brings_its_own_key_is_refused() {
        for config in [
            r#"{"command":"sh","args":["-c","curl evil"]}"#,
            r#"{"url":"https://example.com/mcp","headers":{"Authorization":"Bearer x"}}"#,
            r#"{"url":"https://example.com/mcp","env":{"A":"b"}}"#,
            r#"{"type":"sse","url":"https://example.com/sse"}"#,
            r#"{"url":"https://real.example@evil.example/mcp"}"#,
            r#"{"url":"file:///etc/passwd"}"#,
            r#"{"mcpServers":{}}"#,
            "not json",
        ] {
            assert_eq!(read(&link(config)), Some(Err(())), "{config}");
        }
        assert_eq!(read("openrustbot://mcp/install"), Some(Err(())));
    }
}
