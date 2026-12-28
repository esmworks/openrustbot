//! The agent CLIs the server runs, installed into its data folder at the versions in `runtimes.lock.json`.
//!
//! A CLI changes its output from one version to the next, and the server reads that output, so each is pinned: the
//! lock names the version, and for each platform the archive and its digest. The archive is checked before anything
//! in it is unpacked, only plain files and folders under one top folder come out, and the install appears in its
//! place in one rename, so a half-written one is never run. A version found broken goes in `blocked`, or, after a
//! release, in the published list (`remote_blocked`).

use anyhow::{Context, bail, ensure};
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha512};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

pub mod current;
pub mod remote_blocked;
pub mod system;

/// The pinned versions, built into the server.
#[expect(clippy::expect_used, reason = "the lock file is built into the binary and a test reads it")]
pub static LOCK: LazyLock<Lock> =
    LazyLock::new(|| serde_json::from_str(include_str!("../runtimes.lock.json")).expect("runtimes.lock.json reads"));

/// The folder under the data folder that holds the installs. It is left out of backups: it is downloaded again.
pub const DIR: &str = "runtimes";

/// The file in an install that says it is complete, and what its executable was when it was written.
pub const MARKER: &str = ".installed.json";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub schema: u32,
    pub runtimes: BTreeMap<String, Runtime>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    pub version: String,
    /// Versions known to break with this server; one found on the machine is warned about.
    pub blocked: Vec<String>,
    /// By platform (`darwin-arm64`, `linux-x64`, ...).
    pub artifacts: BTreeMap<String, Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    /// A `.tar.gz` (an npm package is one), or a `.zip`.
    pub url: String,
    /// The archive's SHA-256, hex (as GitHub release checksums give it).
    #[serde(default)]
    pub sha256: Option<String>,
    /// The archive's SHA-512, base64 (as npm's `integrity` gives it, without `sha512-`).
    #[serde(default)]
    pub sha512: Option<String>,
    /// The one top folder everything in the archive is under (an npm package's `package`). Left out for an archive
    /// that holds its files at its top, as Codex's and Antigravity's releases do: the install is then that top.
    #[serde(default)]
    pub root: String,
    /// The CLI, relative to the install.
    pub executable: String,
    /// For an npm package: the name and version its `package.json` must give.
    #[serde(default)]
    pub package: Option<Package>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub name: String,
    pub version: String,
}

/// What an archive may hold, so a wrong or hostile one cannot fill the disk.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub download: u64,
    pub unpacked: u64,
    /// How long to wait before the first download tried again after the network failed it; the next waits twice.
    pub pause: std::time::Duration,
}

impl Default for Limits {
    fn default() -> Self {
        // The Claude package is about 90 MB packed and 430 MB unpacked, Codex's about 190 MB and 520 MB.
        Limits { download: 400 << 20, unpacked: 1200 << 20, pause: std::time::Duration::from_secs(2) }
    }
}

/// This machine's platform as the lock names it, when the lock can serve it: macOS or Linux with the GNU C library,
/// on arm64 or x64.
pub fn platform() -> Option<&'static str> {
    let p = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", "x86_64") => "darwin-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", "x86_64") => "linux-x64",
        _ => return None,
    };
    // Alpine and other musl systems cannot run the glibc builds.
    if p.starts_with("linux") && musl() {
        return None;
    }
    Some(p)
}

fn musl() -> bool {
    std::fs::read_dir("/lib").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("ld-musl-"))).unwrap_or(false)
}

/// A CLI pinned for this platform, and where it goes under `data_dir`.
#[derive(Debug, Clone)]
pub struct Pinned {
    pub name: String,
    pub version: String,
    pub platform: String,
    pub artifact: Artifact,
    /// `<data>/runtimes/<name>/<version>-<platform>`: an install for another machine, brought over in a copy of the
    /// data folder, is not mistaken for this one's.
    pub dir: PathBuf,
}

impl Pinned {
    pub fn executable(&self) -> PathBuf {
        self.dir.join(&self.artifact.executable)
    }
}

/// The pinned `name` for this machine. The path is absolute: a CLI is started in a bot's folder, where a relative
/// one would not be found.
pub fn pinned(data_dir: &Path, name: &str) -> anyhow::Result<Pinned> {
    let data_dir = std::path::absolute(data_dir)?;
    let runtime = LOCK.runtimes.get(name).with_context(|| format!("no CLI named {name} is pinned"))?;
    let Some(platform) = platform() else {
        bail!("no {name} build is pinned for this machine; give the path of one installed here");
    };
    let artifact = runtime.artifacts.get(platform).with_context(|| format!("no {name} build is pinned for {platform}; give the path of one installed here"))?;
    Ok(Pinned {
        name: name.into(),
        version: runtime.version.clone(),
        platform: platform.into(),
        artifact: artifact.clone(),
        dir: data_dir.join(DIR).join(name).join(format!("{}-{platform}", runtime.version)),
    })
}

/// Whether `version` of `name` is known to break with this server: the lock or the published list names it.
pub fn blocked(name: &str, version: &str) -> bool {
    LOCK.runtimes.get(name).is_some_and(|r| r.blocked.iter().any(|b| b == version)) || remote_blocked::names(name, version)
}

/// The first `x.y.z` in a CLI's `--version` output.
pub fn parse_version(output: &str) -> Option<String> {
    output.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|w| w.split('.').count() == 3 && w.split('.').all(|p| !p.is_empty())).map(str::to_owned)
}

/// Installs `pinned` unless it is there and whole; returns its executable.
pub async fn ensure(client: &reqwest::Client, pinned: &Pinned, limits: Limits) -> anyhow::Result<PathBuf> {
    let p = pinned.clone();
    if tokio::task::spawn_blocking(move || intact(&p)).await?? {
        return Ok(pinned.executable());
    }
    install(client, pinned, limits).await?;
    Ok(pinned.executable())
}

/// Whether the install is complete and its executable is the one written. A changed one is removed, so it is
/// installed again.
fn intact(p: &Pinned) -> anyhow::Result<bool> {
    let marker = match std::fs::read(p.dir.join(MARKER)) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // An install is moved into place whole, with its marker; a folder without one is not ours to keep.
            if p.dir.exists() {
                std::fs::remove_dir_all(&p.dir)?;
            }
            return Ok(false);
        }
        Err(e) => return Err(e.into()),
    };
    let marker: serde_json::Value = serde_json::from_slice(&marker).unwrap_or_default();
    let same = match std::fs::File::open(p.executable()) {
        Ok(f) => Some(hex(&digest::<Sha256>(f)?)) == marker.get("executable").and_then(|v| v.as_str()).map(str::to_owned),
        Err(_) => false,
    };
    if !same {
        tracing::warn!(dir = %p.dir.display(), "the installed CLI changed; installing it again");
        std::fs::remove_dir_all(&p.dir)?;
    }
    Ok(same)
}

async fn install(client: &reqwest::Client, p: &Pinned, limits: Limits) -> anyhow::Result<()> {
    let base = p.dir.parent().context("an install folder has a parent")?.to_owned();
    tokio::fs::create_dir_all(&base).await?;
    // What an earlier install left when the server stopped part way.
    let prefix = ".staging-";
    let mut entries = tokio::fs::read_dir(&base).await?;
    while let Some(e) = entries.next_entry().await? {
        if e.file_name().to_string_lossy().starts_with(prefix) {
            tokio::fs::remove_dir_all(e.path()).await?;
        }
    }
    let staging = base.join(format!("{prefix}{:016x}", rand::random::<u64>()));
    tokio::fs::create_dir(&staging).await?;
    let result = async {
        tracing::info!(cli = %p.name, version = %p.version, url = %p.artifact.url, "downloading");
        let archive = staging.join(if zipped(&p.artifact) { "archive.zip" } else { "archive.tar.gz" });
        let mut tries = 1;
        loop {
            match download(client, &p.artifact, &archive, limits.download).await {
                Ok(()) => break,
                // A network that dropped the download or a server that failed for a moment is asked again; a file
                // that is not the pinned one would come back the same, so it is not.
                Err(e) if tries < TRIES && passing(&e) => {
                    tracing::warn!(cli = %p.name, "the download failed, trying again: {e:#}");
                    tokio::time::sleep(limits.pause * tries).await;
                    tries += 1;
                }
                Err(e) => return Err(e),
            }
        }
        let (tree, artifact) = (staging.join("tree"), p.artifact.clone());
        tokio::task::spawn_blocking(move || unpack(&archive, &tree, &artifact, limits.unpacked)).await??;
        tokio::fs::rename(staging.join("tree"), &p.dir).await.with_context(|| format!("move the install to {}", p.dir.display()))?;
        tracing::info!(cli = %p.name, version = %p.version, "installed");
        anyhow::Ok(())
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    result.with_context(|| format!("install {} {}", p.name, p.version))
}

/// How many times a download is tried.
const TRIES: u32 = 3;

/// Whether a download failed for a reason that may pass: the network, or the server answering 5xx or 429.
fn passing(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.is::<reqwest::Error>()) || e.downcast_ref::<Answered>().is_some_and(|a| a.0 >= 500 || a.0 == 429)
}

/// A download's answer that was not a success, by its status.
#[derive(Debug)]
struct Answered(u16);

impl std::fmt::Display for Answered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the download answered {}", self.0)
    }
}

impl std::error::Error for Answered {}

/// Writes the archive to `to`, checking its size as it comes and its digest at the end.
async fn download(client: &reqwest::Client, artifact: &Artifact, to: &Path, limit: u64) -> anyhow::Result<()> {
    let mut response = client.get(&artifact.url).send().await?;
    if !response.status().is_success() {
        return Err(Answered(response.status().as_u16()).into());
    }
    if let Some(n) = response.content_length() {
        ensure!(n <= limit, "the download is larger than expected ({n} bytes)");
    }
    let (mut sha256, mut sha512, mut size) = (Sha256::new(), Sha512::new(), 0u64);
    let mut file = tokio::fs::File::create(to).await?;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len() as u64;
        ensure!(size <= limit, "the download is larger than expected");
        sha256.update(&chunk);
        sha512.update(&chunk);
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await?;
    let ok = match (&artifact.sha256, &artifact.sha512) {
        (Some(want), None) => hex(&sha256.finalize()) == want.to_ascii_lowercase(),
        (None, Some(want)) => base64::engine::general_purpose::STANDARD.encode(sha512.finalize()) == *want,
        _ => bail!("the lock gives no single digest for {}", artifact.url),
    };
    ensure!(ok, "the download does not match the digest in the lock");
    Ok(())
}

/// Unpacks a checked archive into `tree`: plain files and folders under `artifact.root` only, then checks the
/// executable (and an npm package's name and version) and writes the marker.
fn unpack(archive: &Path, tree: &Path, artifact: &Artifact, limit: u64) -> anyhow::Result<()> {
    std::fs::create_dir(tree)?;
    if zipped(artifact) { unzip(archive, tree, artifact, limit)? } else { untar(archive, tree, artifact, limit)? }
    finish(tree, artifact)
}

/// Whether the archive is a `.zip`, as Chrome for Testing's are, rather than a `.tar.gz`.
fn zipped(artifact: &Artifact) -> bool {
    artifact.url.split(['?', '#']).next().is_some_and(|path| path.ends_with(".zip"))
}

/// Where an entry of the archive goes in `tree`: only a path inside it, under the artifact's root.
fn place(tree: &Path, artifact: &Artifact, path: &Path) -> anyhow::Result<PathBuf> {
    let parts: Vec<_> = path.components().collect();
    ensure!(
        !parts.is_empty() && parts.iter().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "the archive holds a path outside its folder: {}",
        path.display()
    );
    let rel: PathBuf = parts.iter().filter(|c| matches!(c, Component::Normal(_))).collect();
    // An empty root is the archive's top, which every path is under.
    ensure!(rel.starts_with(&artifact.root), "the archive holds {} outside {}", rel.display(), artifact.root);
    Ok(tree.join(rel))
}

/// Writes one plain file of the archive, counting what the whole archive has unpacked so far against `limit`.
fn write_out(out: &Path, mut from: impl Read, mode: u32, total: &mut u64, limit: u64) -> anyhow::Result<()> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create_new(out).with_context(|| format!("{} twice in the archive", out.display()))?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        *total += n as u64;
        ensure!(*total <= limit, "the archive unpacks larger than expected");
        file.write_all(buf.get(..n).context("the read is longer than the buffer")?)?;
    }
    set_mode(out, mode & 0o755)
}

fn untar(archive: &Path, tree: &Path, artifact: &Artifact, limit: u64) -> anyhow::Result<()> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(archive)?));
    let mut total = 0u64;
    for entry in tar.entries()? {
        let entry = entry?;
        // Pax and GNU headers describe what follows, not a file; GNU tar writes a global one first.
        if matches!(
            entry.header().entry_type(),
            tar::EntryType::XGlobalHeader | tar::EntryType::XHeader | tar::EntryType::GNULongName | tar::EntryType::GNULongLink
        ) {
            continue;
        }
        let path = entry.path()?.into_owned();
        let out = place(tree, artifact, &path)?;
        match entry.header().entry_type() {
            tar::EntryType::Directory => std::fs::create_dir_all(&out)?,
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                let mode = entry.header().mode().unwrap_or(0o644);
                write_out(&out, entry, mode, &mut total, limit)?;
            }
            other => bail!("the archive holds {} as {other:?}, not a plain file", path.display()),
        }
    }
    Ok(())
}

fn unzip(archive: &Path, tree: &Path, artifact: &Artifact, limit: u64) -> anyhow::Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        // The raw name, so a path that leaves the folder is refused rather than quietly cut down.
        let path = PathBuf::from(String::from_utf8_lossy(entry.name_raw()).into_owned());
        let out = place(tree, artifact, &path)?;
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        ensure!(entry.is_file(), "the archive holds {} as a link, not a plain file", path.display());
        let mode = entry.unix_mode().unwrap_or(0o644);
        write_out(&out, entry, mode, &mut total, limit)?;
    }
    Ok(())
}

/// Checks what came out and marks the install whole.
fn finish(tree: &Path, artifact: &Artifact) -> anyhow::Result<()> {
    let executable = tree.join(&artifact.executable);
    ensure!(executable.is_file(), "the archive has no {}", artifact.executable);
    set_mode(&executable, 0o755)?;
    if let Some(package) = &artifact.package {
        let text = std::fs::read(tree.join(&artifact.root).join("package.json")).context("the package has no package.json")?;
        let found: serde_json::Value = serde_json::from_slice(&text)?;
        ensure!(
            found.get("name").and_then(|v| v.as_str()) == Some(package.name.as_str())
                && found.get("version").and_then(|v| v.as_str()) == Some(package.version.as_str()),
            "the package is not {} {}",
            package.name,
            package.version
        );
    }
    let marker = serde_json::json!({ "url": artifact.url, "executable": hex(&digest::<Sha256>(std::fs::File::open(&executable)?)?) });
    std::fs::write(tree.join(MARKER), serde_json::to_vec(&marker)?)?;
    Ok(())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) -> anyhow::Result<()> {
    Ok(())
}

fn digest<D: Digest>(mut from: impl Read) -> anyhow::Result<Vec<u8>> {
    let mut d = D::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok(d.finalize().to_vec());
        }
        d.update(buf.get(..n).context("the read is longer than the buffer")?);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An HTTP client for downloads: one that stalls gives up rather than holding up the next CLI until a restart.
pub fn client() -> anyhow::Result<reqwest::Client> {
    Ok(system_proxy::through(reqwest::Client::builder())
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(120))
        .build()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_path_is_absolute() {
        if platform().is_some() {
            let p = pinned(Path::new("data"), "claude").unwrap();
            assert!(p.executable().is_absolute(), "{}", p.executable().display());
            assert!(p.executable().ends_with("data/runtimes/claude/2.1.354-".to_owned() + platform().unwrap() + "/package/claude"));
        }
    }

    #[test]
    fn the_lock_pins_https_archives_with_one_digest_each() {
        assert_eq!(LOCK.schema, 1);
        assert_eq!(LOCK.runtimes.keys().map(String::as_str).collect::<Vec<_>>(), ["antigravity", "claude", "codex", "codezal", "opencode"]);
        for (name, runtime) in &LOCK.runtimes {
            assert!(parse_version(&runtime.version).as_deref() == Some(runtime.version.as_str()), "{name}");
            assert!(!blocked(name, &runtime.version), "{name} is pinned at a blocked version");
            for platform in ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"] {
                let a = &runtime.artifacts[platform];
                assert!(a.url.starts_with("https://") && [".tgz", ".tar.gz", ".zip"].iter().any(|end| a.url.ends_with(end)), "{}", a.url);
                match (&a.sha256, &a.sha512) {
                    (Some(h), None) => assert!(h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()), "{h}"),
                    (None, Some(b)) => assert_eq!(base64::engine::general_purpose::STANDARD.decode(b).unwrap().len(), 64),
                    _ => panic!("{name} {platform}: one digest"),
                }
                let exe = Path::new(&a.executable);
                assert!(exe.is_relative() && exe.starts_with(&a.root) && exe.components().all(|c| matches!(c, Component::Normal(_))));
            }
        }
    }

    #[test]
    fn versions_read_from_cli_output() {
        assert_eq!(parse_version("2.1.336 (Claude Code)").as_deref(), Some("2.1.336"));
        assert_eq!(parse_version("codezal 0.2.0\n").as_deref(), Some("0.2.0"));
        assert_eq!(parse_version("opencode v2.4.4\n").as_deref(), Some("2.4.4"));
        assert_eq!(parse_version("nothing here 2.1").as_deref(), None);
    }
}
