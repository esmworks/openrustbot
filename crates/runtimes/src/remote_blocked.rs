//! Versions found broken after a release, published apart from it so a server stops running one without being
//! updated. The list only blocks: it names versions, never a download, and a version it does not name is judged by
//! the lock alone. The last list read is kept in the data folder, so it holds from the start, before the network.

use anyhow::{Context, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

/// Where the list is published: a file in the repository, changed without a release.
pub const SOURCE: &str = "https://raw.githubusercontent.com/esmworks/openrustbot/main/crates/runtimes/blocked.json";

/// How often the list is read again.
pub const EVERY: Duration = Duration::from_secs(6 * 3600);

/// The most a list may be.
const LARGEST: usize = 64 << 10;

static BLOCKED: RwLock<BTreeMap<String, Vec<String>>> = RwLock::new(BTreeMap::new());

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    schema: u32,
    blocked: BTreeMap<String, Vec<String>>,
}

/// Whether the published list names `version` of `name`.
pub(crate) fn names(name: &str, version: &str) -> bool {
    BLOCKED.read().unwrap_or_else(std::sync::PoisonError::into_inner).get(name).is_some_and(|v| v.iter().any(|b| b == version))
}

fn kept(data_dir: &Path) -> PathBuf {
    data_dir.join(crate::DIR).join("blocked.json")
}

fn read(bytes: &[u8]) -> anyhow::Result<BTreeMap<String, Vec<String>>> {
    ensure!(bytes.len() <= LARGEST, "the list is larger than expected");
    let list: List = serde_json::from_slice(bytes).context("the list does not read")?;
    ensure!(list.schema == 1, "the list is of an unknown kind ({})", list.schema);
    for (name, versions) in &list.blocked {
        for v in versions {
            ensure!(crate::parse_version(v).as_deref() == Some(v.as_str()), "{name}: {v:?} is not a version");
        }
    }
    Ok(list.blocked)
}

fn take(list: BTreeMap<String, Vec<String>>) {
    *BLOCKED.write().unwrap_or_else(std::sync::PoisonError::into_inner) = list;
}

/// Takes the list kept in the data folder, when there is one that reads.
pub fn load_kept(data_dir: &Path) {
    if let Ok(bytes) = std::fs::read(kept(data_dir))
        && let Ok(list) = read(&bytes)
    {
        take(list);
    }
}

/// Reads the list from `source`, takes it and keeps it in the data folder. A list that does not come or does not read
/// leaves the one held.
pub async fn refresh(client: &reqwest::Client, source: &str, data_dir: &Path) -> anyhow::Result<()> {
    let response = client.get(source).timeout(Duration::from_secs(30)).send().await?.error_for_status()?;
    if let Some(n) = response.content_length() {
        ensure!(n as usize <= LARGEST, "the list is larger than expected");
    }
    let bytes = response.bytes().await?;
    let list = read(&bytes)?;
    let path = kept(data_dir);
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let staged = path.with_extension(format!("{:016x}", rand::random::<u64>()));
    tokio::fs::write(&staged, &bytes).await?;
    tokio::fs::rename(&staged, &path).await?;
    take(list);
    Ok(())
}
