//! Whether someone wrote to the person's Outlook since a time (`awaited_mail`).

use super::Graph;
use crate::App;
use crate::connections::{self, Row};
use jiff::Timestamp;
use serde_json::Value;
use std::sync::OnceLock;

/// The newest mails one look goes through. It is taken every few minutes, so older ones were gone through before.
const NEWEST: &str = "100";

pub(crate) async fn wrote(app: &App, row: &Row, who: &str, since: i64) -> anyhow::Result<bool> {
    let token = connections::bearer(app, row).await?;
    let api = app.connections.microsoft().api;
    let client = app.connections.outbound.client(connections::private_allowed(app, &row.owner));
    let graph = Graph { client, api: &api, token: &token, signed: Some((app, row)), renewed: OnceLock::new() };
    // Graph has no search by a sender's name that also takes a time, so the names are gone through here.
    let filter = format!("receivedDateTime ge {}", Timestamp::from_millisecond(since)?);
    let query = [("$filter", filter.as_str()), ("$orderby", "receivedDateTime desc"), ("$select", "from,receivedDateTime"), ("$top", NEWEST)];
    let page = graph.get(&["mailFolders", "inbox", "messages"], &query, None).await?;
    anyhow::ensure!(page.get("value").is_some_and(Value::is_array), "Outlook's answer could not be read");
    let word = |mail: &Value, at: &str| mail.pointer(at).and_then(Value::as_str).unwrap_or_default().to_owned();
    Ok(super::rows(&page).iter().any(|mail| crate::awaited_mail::is(who, &word(mail, "/from/emailAddress/name"), &word(mail, "/from/emailAddress/address"))))
}
