//! The SQLite database and the access key file.
//!
//! Writes go through one connection (held by the hub), so agent events and HTTP requests never meet as two
//! writers and SQLite never answers `SQLITE_BUSY`. Reads use a small pool; WAL lets them run beside the writer.

use anyhow::Context;
use rand::RngCore;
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

/// The key every client sends as `Authorization: Bearer`. Made once and kept in a 0600 file.
pub fn access_key(data_dir: &Path) -> anyhow::Result<String> {
    let path = data_dir.join("access-key");
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let key = text.trim().to_owned();
            anyhow::ensure!(
                key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                "{} is not a valid access key (expected 64 hexadecimal characters); restore the file from a backup, or delete it to make a new key (signed-in devices will need the new key)",
                path.display()
            );
            Ok(key)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut bytes = [0u8; 32];
            rand::rng().fill_bytes(&mut bytes);
            let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            engine::platform::write_private_new(&path, &key)?;
            Ok(key)
        }
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::access_key;

    #[test]
    fn access_key_is_made_whole_and_a_zero_filled_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let key = access_key(dir.path()).unwrap();
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        let path = dir.path().join("access-key");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), key);
        assert_eq!(access_key(dir.path()).unwrap(), key, "the file gives the same key again");
        assert!(!cfg!(unix) || engine::platform::mode(&std::fs::metadata(&path).unwrap()) == 0o600);
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [std::ffi::OsString::from("access-key")], "no temporary file is left beside it");

        std::fs::write(&path, [0u8; 64]).unwrap();
        let said = format!("{:#}", access_key(dir.path()).err().unwrap());
        assert!(said.contains("not a valid access key"), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), [0u8; 64], "the file is left as it was found");
        std::fs::write(&path, "too-short").unwrap();
        assert!(access_key(dir.path()).is_err());
    }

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
