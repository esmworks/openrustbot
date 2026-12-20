//! An edit of a connection written in one go: its name, whether every bot sees it, its tools' switches and the bots
//! that see it change together or not at all. Also its status, which the person's apps are told of when it changes.

use crate::App;
use crate::connections::{Row, status_str};
use protocol::{ConnectionStatus, ServerMsg};

/// Writes `row`'s edited fields and, when given, the bots that see it in place of those before.
pub(crate) async fn save(app: &App, row: &Row, bots: Option<Vec<String>>) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    let mut w = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query("UPDATE connections SET name = ?, all_bots = ?, tools = ?, updated_at = ? WHERE id = ?")
        .bind(&row.name)
        .bind(row.all_bots as i64)
        .bind(serde_json::to_string(&row.tools)?)
        .bind(crate::now_ms())
        .bind(&row.id)
        .execute(&mut *w)
        .await?;
    if let Some(mut bots) = bots {
        // A bot named twice is one bot: the second row would break the key and leave the list half written.
        bots.sort();
        bots.dedup();
        sqlx::query("DELETE FROM connection_bots WHERE connection = ?").bind(&row.id).execute(&mut *w).await?;
        for b in &bots {
            sqlx::query("INSERT INTO connection_bots (connection, bot) VALUES (?, ?)").bind(&row.id).bind(b).execute(&mut *w).await?;
        }
    }
    w.commit().await?;
    Ok(())
}

/// Keeps a connection's status and why; a change of either is told to its owner's apps.
pub(crate) async fn set_status(app: &App, id: &str, status: ConnectionStatus, error: Option<&str>) -> anyhow::Result<()> {
    let changed: Option<String> = {
        let mut w = app.hub.writer().await;
        sqlx::query_scalar("UPDATE connections SET status = ?, error = ?, updated_at = ? WHERE id = ? AND (status IS NOT ? OR error IS NOT ?) RETURNING owner")
            .bind(status_str(status))
            .bind(error)
            .bind(crate::now_ms())
            .bind(id)
            .bind(status_str(status))
            .bind(error)
            .fetch_optional(&mut *w)
            .await?
    };
    // Often changed outside the person's requests (a call the service refused), which their apps would not hear of.
    if let Some(owner) = changed {
        announce(app, &owner).await;
    }
    Ok(())
}

/// Tells the person's clients to read their connections again: a sign-in that finishes in the browser reaches no
/// request of theirs, so without this the app keeps showing the connection as not signed in.
pub(crate) async fn announce(app: &App, person: &str) {
    let mut conn = app.hub.writer().await;
    match crate::hub::write_event(&mut conn, None, Some(person), |rev| ServerMsg::ConnectionsChanged { rev, person: person.into() }).await {
        Ok(event) => {
            drop(conn);
            app.hub.publish(event);
        }
        Err(e) => tracing::warn!("cannot tell clients about a connection: {e:#}"),
    }
}
