//! An edit of a connection written in one go: its name, whether every bot sees it, its tools' switches and the bots
//! that see it change together or not at all. Also its status, which the person's apps are told of when it changes.

use crate::App;
use crate::connections::{Row, StoredTool, status_str};
use protocol::{ConnectionStatus, ServerMsg};

/// Writes `row`'s edited fields and, when given, the bots that see it in place of those before.
pub(crate) async fn save(app: &App, row: &Row, bots: Option<Vec<String>>) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    let mut w = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query("UPDATE connections SET name = ?1, all_bots = ?2, tools = ?3, updated_at = ?4, opened_at = ?4 WHERE id = ?5")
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
    drop(conn);
    app.hub.tell_group_chats(&app.hub.group_chats_with(&row.id).await?).await?;
    Ok(())
}

/// Notes that the person signed the connection in, maybe to another account: what waits there is new to their bots.
pub(crate) async fn opened(app: &App, id: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE connections SET opened_at = ? WHERE id = ?").bind(crate::now_ms()).bind(id).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

/// Keeps the tools a connection's service listed: it answers, so it is connected, and opened when it was not before.
pub(crate) async fn connected(app: &App, id: &str, tools: &[StoredTool]) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE connections SET tools = ?1, opened_at = CASE status WHEN 'connected' THEN opened_at ELSE ?2 END, status = 'connected', error = NULL, updated_at = ?2
         WHERE id = ?3",
    )
    .bind(serde_json::to_string(tools)?)
    .bind(crate::now_ms())
    .bind(id)
    .execute(&mut *app.hub.writer().await)
    .await?;
    Ok(())
}

/// Keeps a connection's status and why; a change of either is told to its owner's apps.
pub(crate) async fn set_status(app: &App, id: &str, status: ConnectionStatus, error: Option<&str>) -> anyhow::Result<()> {
    let changed: Option<String> = {
        let mut w = app.hub.writer().await;
        sqlx::query_scalar(
            "UPDATE connections SET status = ?1, error = ?2, updated_at = ?3, opened_at = CASE WHEN ?1 = 'connected' AND status != ?1 THEN ?3 ELSE opened_at END
             WHERE id = ?4 AND (status IS NOT ?1 OR error IS NOT ?2) RETURNING owner",
        )
        .bind(status_str(status))
        .bind(error)
        .bind(crate::now_ms())
        .bind(id)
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
