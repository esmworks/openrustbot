//! The tools this server runs itself for a connected service, beside or in place of the service's own: Gmail's
//! (`gmail`), X's repost (`x_repost`), and all of Outlook's (`outlook`), of KolayBi's API (`kolaybi`) and of
//! DİA's (`dia`), which have no tool server of their own. A connection's row keeps them with the service's tools, each on
//! or off as the person left it. Kept apart from `connections`, which reads and calls any service the same way, so each
//! service run here is named in one place.

use crate::App;
use crate::connections::{GMAIL, Row, StoredTool};
use crate::mcp::Caller;
use serde_json::Value;

/// The tools this server runs for the service `catalog`, as this version has them; none for most services.
pub fn current(catalog: Option<&str>) -> Vec<StoredTool> {
    match catalog {
        Some(GMAIL) => crate::gmail::tools(),
        Some(crate::x_repost::CATALOG) => crate::x_repost::tools(),
        Some(crate::outlook::CATALOG) => crate::outlook::tools(),
        Some(crate::kolaybi::CATALOG) => crate::kolaybi::tools(),
        Some(crate::dia::CATALOG) => crate::dia::tools(),
        _ => Vec::new(),
    }
}

/// Whether the service's tools are all this server's, so there is no tool server to ask for them.
pub fn all_here(catalog: Option<&str>) -> bool {
    matches!(catalog, Some(crate::outlook::CATALOG | crate::kolaybi::CATALOG | crate::dia::CATALOG))
}

/// Whether a service of [`all_here`] takes the connection's sign-in.
pub async fn sign_in_works(app: &App, row: &Row, remote: &crate::mcp_client::Remote) -> Result<(), crate::mcp_client::Failure> {
    let token = remote.authorization.as_deref().unwrap_or_default().trim_start_matches("Bearer ");
    match row.catalog.as_deref() {
        Some(crate::kolaybi::CATALOG) => crate::kolaybi::works(app, row, token).await,
        Some(crate::dia::CATALOG) => crate::dia::works(app, row, token).await,
        _ => crate::outlook::works(app, row, token).await,
    }
}

/// The person removed the connection `row`: what this server keeps open at its service is closed.
pub async fn removed(app: &App, row: &Row) {
    if row.catalog.as_deref() == Some(crate::dia::CATALOG) {
        app.connections.dia.leave(&row.id).await;
    }
}

/// Whether the service's own tool `name` is left out, as one of this server's took its place.
pub fn left_out(catalog: Option<&str>, name: &str) -> bool {
    match catalog {
        Some(GMAIL) => crate::gmail::left_out(name),
        Some(crate::x_repost::CATALOG) => crate::x_repost::left_out(name),
        _ => false,
    }
}

/// A connection's tools with the ones this server runs as this version has them, each kept on or off as the person
/// left it: those are written into the row when its tools are read, and a server updated since would otherwise offer
/// the old ones until the person signs in again. A row with no tools read yet stays empty.
pub fn with_current(catalog: Option<&str>, tools: Vec<StoredTool>) -> Vec<StoredTool> {
    let current = current(catalog);
    if current.is_empty() || tools.is_empty() {
        return tools;
    }
    let (own, mut out): (Vec<StoredTool>, Vec<StoredTool>) = tools.into_iter().partition(|t| t.here);
    // The service's own tools kept before one of this server's took their name.
    out.retain(|t| !left_out(catalog, &t.name));
    for t in current {
        let enabled = own.iter().find(|o| o.name == t.name).is_none_or(|o| o.enabled);
        out.push(StoredTool { enabled, ..t });
    }
    out
}

/// Runs this server's tool `name` for the connection `row`, signed in with `token`.
pub async fn call(app: &App, caller: &Caller, row: &Row, token: &str, name: &str, args: &Value) -> anyhow::Result<String> {
    match row.catalog.as_deref() {
        Some(crate::x_repost::CATALOG) => crate::x_repost::call(app, caller, row, token, name, args).await,
        Some(crate::outlook::CATALOG) => crate::outlook::call(app, caller, row, token, name, args).await,
        Some(crate::kolaybi::CATALOG) => crate::kolaybi::call(app, caller, row, token, name, args).await,
        Some(crate::dia::CATALOG) => crate::dia::call(app, row, token, name, args).await,
        _ => crate::gmail::call(app, caller, row, token, name, args).await,
    }
}
