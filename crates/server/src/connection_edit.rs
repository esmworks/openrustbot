//! An edit of a connection written in one go: its name, whether every bot sees it, its tools' switches and the bots
//! that see it change together or not at all.

use crate::App;
use crate::connections::Row;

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
