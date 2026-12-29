//! The SQLite database and the access key file.
//!
//! Writes go through one connection (held by the hub), so agent events and HTTP requests never meet as two
//! writers and SQLite never answers `SQLITE_BUSY`. Reads use a small pool; WAL lets them run beside the writer.

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::{ConnectOptions, SqliteConnection, SqlitePool};
use std::path::Path;

/// The database migrations this server knows; a backup from a server with more is refused.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Opens the database, encrypting or decrypting it first when the person changed that (see `db_seal`); `key` is
/// the one the file is encrypted with.
pub async fn open(data_dir: &Path, key: &[u8; 32]) -> anyhow::Result<(SqliteConnection, SqlitePool)> {
    let key = crate::db_seal::prepare(data_dir, key).await?;
    let options = crate::db_seal::server_options(data_dir, key.as_ref());
    let mut writer = options.clone().connect().await?;
    MIGRATOR.run(&mut writer).await.map_err(|e| match e {
        sqlx::migrate::MigrateError::VersionMissing(_) => anyhow::Error::new(NewerData),
        e => e.into(),
    })?;
    crate::search::refold(&mut writer).await?;
    let read = SqlitePoolOptions::new().max_connections(4).connect_with(options.read_only(true)).await?;
    Ok((writer, read))
}

/// The database holds migrations this server does not know: a newer version wrote it, and going back is not possible.
#[derive(Debug)]
pub struct NewerData;

impl std::fmt::Display for NewerData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("this data was saved by a newer version of the server, which this one cannot open; update it")
    }
}

impl std::error::Error for NewerData {}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn data_from_a_newer_version_is_named_so() {
        let dir = tempfile::tempdir().unwrap();
        let (mut writer, read) = super::open(dir.path(), &[7; 32]).await.unwrap();
        sqlx::query("INSERT INTO _sqlx_migrations (version, description, installed_on, success, checksum, execution_time) VALUES (99999, 'later', CURRENT_TIMESTAMP, 1, x'00', 0)")
            .execute(&mut writer)
            .await
            .unwrap();
        drop(writer);
        read.close().await;
        let e = super::open(dir.path(), &[7; 32]).await.map(drop).expect_err("a newer database is not opened");
        assert!(e.chain().any(|c| c.is::<super::NewerData>()), "{e:#}");
    }

    #[tokio::test]
    async fn each_connection_keeps_more_pages_than_sqlites_default() {
        let dir = tempfile::tempdir().unwrap();
        let (mut writer, read) = super::open(dir.path(), &[7; 32]).await.unwrap();
        let w: i64 = sqlx::query_scalar("PRAGMA cache_size").fetch_one(&mut writer).await.unwrap();
        let r: i64 = sqlx::query_scalar("PRAGMA cache_size").fetch_one(&read).await.unwrap();
        assert_eq!((w, r), (-8192, -8192));
    }
}
