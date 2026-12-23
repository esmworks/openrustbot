//! Whether someone wrote to the person's Outlook since a time (`awaited_mail`).

use super::Graph;
use crate::App;
use crate::connections::{self, Row};
use jiff::Timestamp;
use serde_json::Value;
use std::sync::OnceLock;

/// The newest mails one look goes through. It is taken every few minutes, or after a night when the person put the
/// matter off, so older ones were gone through before.
const NEWEST: &str = "500";
/// Folders whose mail nobody wrote to the person, or that they are not to see. One a rule files elsewhere counts.
const LEFT_OUT: &[&str] = &["sentitems", "drafts", "junkemail", "deleteditems"];

pub(crate) async fn wrote(app: &App, row: &Row, who: &str, since: i64) -> anyhow::Result<bool> {
    let token = connections::bearer(app, row).await?;
    let api = app.connections.microsoft().api;
    let client = app.connections.outbound.client(connections::private_allowed(app, &row.owner));
    let graph = Graph { client, api: &api, token: &token, signed: Some((app, row)), renewed: OnceLock::new() };
    // Graph has no search by a sender's name that also takes a time, so the names are gone through here.
    let filter = format!("receivedDateTime ge {}", Timestamp::from_millisecond(since)?);
    let query = [("$filter", filter.as_str()), ("$orderby", "receivedDateTime desc"), ("$select", "from,receivedDateTime,parentFolderId"), ("$top", NEWEST)];
    let page = graph.get(&["messages"], &query, None).await?;
    anyhow::ensure!(page.get("value").is_some_and(Value::is_array), "Outlook's answer could not be read");
    let word = |mail: &Value, at: &str| mail.pointer(at).and_then(Value::as_str).unwrap_or_default().to_owned();
    let theirs = super::rows(&page).iter().filter(|mail| crate::awaited_mail::is(who, &word(mail, "/from/emailAddress/name"), &word(mail, "/from/emailAddress/address")));
    let mut folders: Vec<String> = theirs.map(|mail| word(mail, "/parentFolderId")).collect();
    // A mail names its folder by id alone, so these are asked for only once one of theirs is there.
    for name in LEFT_OUT {
        if folders.is_empty() {
            break;
        }
        let folder = graph.get(&["mailFolders", name], &[("$select", "id")], None).await?;
        let id = word(&folder, "/id");
        folders.retain(|f| *f != id);
    }
    Ok(!folders.is_empty())
}
