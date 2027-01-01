//! The server's own backup: the whole data folder (the access key, the CLI logins and the bots' folders included) in
//! one archive, sealed with a password by default because those files open the server.
//!
//! A backup can be taken while the server runs: the database is copied with `VACUUM INTO`, which reads one
//! consistent snapshot beside the writer; the other files are read as they are.
//!
//! Layout: a tar stream, gzip-compressed, holding `data/<path>` for each file and `MANIFEST.json` last, which names
//! every file with its size and SHA-256. A sealed archive wraps that stream:
//!
//! ```text
//! "ORBBAK1\n" | log2 N | r | p | salt (16) | nonce (7) | STREAM chunks (AES-256-GCM, 64 KiB each + 16-byte tag)
//! ```
//!
//! The key is scrypt(NFC password, salt); the header is bound to every chunk as associated data, and the last chunk
//! is marked, so a cut or reordered archive does not open. An unsealed archive is the plain `.tar.gz`.

use aes_gcm::aead::stream::{DecryptorBE32, EncryptorBE32};
use aes_gcm::aead::{KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use anyhow::{bail, ensure, Context};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

const MAGIC: &[u8; 8] = b"ORBBAK1\n";
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
const SALT: usize = 16;
const NONCE: usize = 7;
const HEADER: usize = MAGIC.len() + 3 + SALT + NONCE;
/// scrypt cost of new archives: N = 2^17, r = 8, p = 1 (128 MiB, about a second).
const COST: (u8, u8, u8) = (17, 8, 1);
pub const MIN_PASSWORD: usize = 12;
const FORMAT: &str = "openrustbot-backup";
const DB: &str = "openrustbot.sqlite";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    /// The number of database migrations of the server that wrote it; a server with fewer refuses to restore it.
    pub migrations: usize,
    pub server_version: String,
    pub created_at: i64,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// Relative to the data folder, with `/` separators.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub mode: u32,
    /// The target, for a symbolic link; `size` and `sha256` then describe the target text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// How an archive is protected.
pub enum Seal {
    Password(String),
    None,
}

/// What `backup` wrote.
#[derive(Debug)]
pub struct Summary {
    pub files: usize,
    pub bytes: u64,
    /// Files left out, or packed while they changed, in words for the person: a server that runs keeps writing, and
    /// a backup that stopped at one such file would leave none at all.
    pub notes: Vec<String>,
}

/// Writes the data folder to `out`. `out` must not exist yet and must lie outside the data folder, because the
/// archive holds the keys of the server.
pub async fn backup(data_dir: &Path, out: &Path, seal: Seal) -> anyhow::Result<Summary> {
    let data_dir = data_dir.canonicalize().with_context(|| format!("data folder {}", data_dir.display()))?;
    let out_parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let out_parent = out_parent.canonicalize().with_context(|| format!("folder of {}", out.display()))?;
    ensure!(!out_parent.starts_with(&data_dir), "the backup must be written outside the data folder");
    ensure!(data_dir.join(DB).exists(), "{} has no database", data_dir.display());
    if let Seal::Password(p) = &seal {
        check_password(p)?;
    }

    // The snapshot sits beside the archive until it is packed, never in the data folder.
    let snapshot = tempfile::Builder::new().prefix(".openrustbot-snapshot").tempdir_in(&out_parent)?;
    let db_copy = snapshot.path().join(DB);
    let key = crate::db_seal::folder_key(&data_dir)?;
    snapshot_db(&data_dir.join(DB), &db_copy, key.as_ref()).await?;

    let out = out.to_owned();
    tokio::task::spawn_blocking(move || {
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&out)
            .with_context(|| format!("create {}", out.display()))?;
        engine::platform::set_mode(&out, 0o600)?;
        let result = (|| -> anyhow::Result<Summary> {
            let file = io::BufWriter::new(file);
            let (summary, file) = match &seal {
                Seal::Password(p) => {
                    let (summary, mut sealed) = pack(&data_dir, &db_copy, SealWriter::new(file, p)?)?;
                    (summary, sealed.finish()?)
                }
                Seal::None => pack(&data_dir, &db_copy, file)?,
            };
            let file = file.into_inner().map_err(|e| e.into_error())?;
            file.sync_all()?;
            Ok(summary)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&out);
        }
        result
    })
    .await?
}

/// Reads the whole archive and checks every file against the manifest, then checks the database snapshot with
/// `PRAGMA integrity_check`. Returns the manifest.
pub async fn verify(archive: &Path, password: Option<String>) -> anyhow::Result<Manifest> {
    let work = tempfile::Builder::new().prefix("openrustbot-verify").tempdir()?;
    let target = work.path().join("data");
    let manifest = unpack_checked(archive, password, &target).await?;
    integrity_check(&target).await?;
    Ok(manifest)
}

/// Restores an archive into `data_dir`, which must be missing or empty but for its lock file. The files are unpacked
/// beside their place and moved into it only after every check passed, so a failed restore leaves nothing half
/// written.
///
/// An existing empty folder is filled in place rather than replaced, because in a container it is usually a
/// volume's mount point, which can be neither removed nor renamed onto.
pub async fn restore(archive: &Path, password: Option<String>, data_dir: &Path, known_migrations: usize) -> anyhow::Result<Manifest> {
    let in_place = data_dir.exists();
    if in_place {
        // The lock the restoring command holds, so no server starts in the folder meanwhile, is all it may hold.
        for entry in std::fs::read_dir(data_dir)? {
            ensure!(entry?.file_name() == crate::LOCK_FILE, "{} is not empty", data_dir.display());
        }
    }
    let parent = data_dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    // Inside the folder itself when it exists, so the final moves stay on its file system.
    let work = tempfile::Builder::new().prefix(".openrustbot-restore").tempdir_in(if in_place { data_dir } else { parent })?;
    let target = work.path().join("data");
    let manifest = unpack_checked(archive, password, &target).await?;
    ensure!(
        manifest.migrations <= known_migrations,
        "the backup comes from a newer server (database version {}, this server knows {}); update the server first",
        manifest.migrations,
        known_migrations
    );
    integrity_check(&target).await?;
    if in_place {
        for entry in std::fs::read_dir(&target)? {
            let entry = entry?;
            // The backup's lock file would replace the one held now, and the lock with it.
            if entry.file_name() == crate::LOCK_FILE {
                continue;
            }
            std::fs::rename(entry.path(), data_dir.join(entry.file_name()))
                .with_context(|| format!("move the restored files to {}", data_dir.display()))?;
        }
    } else {
        std::fs::rename(&target, data_dir).with_context(|| format!("move the restored files to {}", data_dir.display()))?;
    }
    drop(work);
    engine::platform::set_mode(data_dir, 0o700)?;
    Ok(manifest)
}

/// Whether the archive is sealed, from its first bytes.
pub fn is_sealed(archive: &Path) -> anyhow::Result<bool> {
    let mut head = [0u8; 8];
    let mut f = std::fs::File::open(archive).with_context(|| format!("open {}", archive.display()))?;
    let n = read_full(&mut f, &mut head)?;
    if n == MAGIC.len() && &head == MAGIC {
        return Ok(true);
    }
    ensure!(n >= 2 && head[..2] == [0x1f, 0x8b], "{} is not an OpenRustBot server backup", archive.display());
    Ok(false)
}

pub fn check_password(p: &str) -> anyhow::Result<()> {
    ensure!(p.chars().count() >= MIN_PASSWORD, "the backup password needs at least {MIN_PASSWORD} characters");
    Ok(())
}

/// An encrypted database's copy is encrypted with the same key, so the archive holds no plain conversation either.
async fn snapshot_db(db: &Path, copy: &Path, key: Option<&[u8; 32]>) -> anyhow::Result<()> {
    use sqlx::{ConnectOptions, Connection};
    let mut conn = crate::db_seal::options(db, key)
        .create_if_missing(false)
        .busy_timeout(std::time::Duration::from_secs(30))
        .connect()
        .await
        .with_context(|| format!("open {}", db.display()))?;
    let target = copy.to_str().context("the backup path is not UTF-8")?;
    sqlx::query("VACUUM INTO ?").bind(target).execute(&mut conn).await.context("copy the database")?;
    conn.close().await?;
    Ok(())
}

/// Checks the database of an unpacked data folder, with the folder's own secret key when it is encrypted.
async fn integrity_check(data_dir: &Path) -> anyhow::Result<()> {
    use sqlx::{ConnectOptions, Connection};
    let key = crate::db_seal::folder_key(data_dir)?;
    let mut conn = crate::db_seal::options(&data_dir.join(DB), key.as_ref()).read_only(true).connect().await?;
    let result: String = sqlx::query_scalar("PRAGMA integrity_check").fetch_one(&mut conn).await?;
    conn.close().await?;
    ensure!(result == "ok", "the database in the backup is damaged: {result}");
    Ok(())
}

fn pack<W: Write>(data_dir: &Path, db_copy: &Path, sink: W) -> anyhow::Result<(Summary, W)> {
    let gz = flate2::write::GzEncoder::new(sink, flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    tar.follow_symlinks(false);
    let mut packed = Packed::default();

    add_file(&mut tar, &mut packed, db_copy, DB)?;
    ensure!(packed.files.iter().any(|f| f.path == DB), "the database snapshot is missing");
    for entry in walk(data_dir)? {
        // The archive names every file with `/`, on Windows too, as `tar` writes it and `unpack` reads it back.
        let Some(rel) = archive_path(entry.strip_prefix(data_dir)?) else {
            packed.notes.push(format!("{} is left out: its name is not UTF-8", entry.display()));
            continue;
        };
        // The installed CLIs are downloaded again when the server starts, for the machine it starts on.
        let half_written = Path::new(&rel).starts_with("files") && Path::new(&rel).file_name().is_some_and(|n| n.to_string_lossy().starts_with(crate::files::UPLOAD_PREFIX));
        // Where the server serves now says nothing about the restored one.
        let serving = rel == protocol::LOCAL_SERVER_FILE || rel == protocol::LOCAL_KEY_FILE;
        // An event waits for the server that runs here; a copy restored later must not run it again.
        let waits = Path::new(&rel).starts_with(crate::trigger_spool::DIR);
        // A task's copy of a project is made again from its branch, which is in the project, outside this folder.
        let copied = Path::new(&rel).starts_with(crate::task_worktrees::DIR);
        if copied || is_live_db_file(&rel) || is_chat_opencode_file(&rel) || Path::new(&rel).starts_with(runtimes::DIR) || half_written || serving || waits {
            continue;
        }
        let kind = match std::fs::symlink_metadata(&entry) {
            Ok(meta) => meta.file_type(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                packed.notes.push(removed(&rel));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if kind.is_file() || kind.is_symlink() {
            add_file(&mut tar, &mut packed, &entry, &rel)?;
        }
    }

    let manifest = Manifest {
        format: FORMAT.into(),
        version: 1,
        migrations: crate::db::MIGRATOR.migrations.len(),
        server_version: env!("CARGO_PKG_VERSION").into(),
        created_at: crate::now_ms(),
        files: packed.files,
    };
    let json = serde_json::to_vec_pretty(&manifest)?;
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o600);
    header.set_size(json.len() as u64);
    header.set_mtime((manifest.created_at / 1000) as u64);
    tar.append_data(&mut header, "MANIFEST.json", json.as_slice())?;
    let gz = tar.into_inner()?;
    let sink = gz.finish()?;
    Ok((Summary { files: manifest.files.len(), bytes: packed.bytes, notes: packed.notes }, sink))
}

/// What `pack` has written so far.
#[derive(Default)]
struct Packed {
    files: Vec<FileEntry>,
    bytes: u64,
    notes: Vec<String>,
}

/// Adds one file or link. One that is gone by the time it is read (the server deleted it after `walk` listed it) is
/// left out and noted rather than ending the backup.
fn add_file<W: Write>(tar: &mut tar::Builder<W>, packed: &mut Packed, source: &Path, rel: &str) -> anyhow::Result<()> {
    let meta = match std::fs::symlink_metadata(source) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            packed.notes.push(removed(rel));
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let mode = engine::platform::mode(&meta);
    let mut header = tar::Header::new_gnu();
    header.set_mode(mode);
    header.set_mtime(engine::platform::mtime(&meta).max(0) as u64);
    if meta.file_type().is_symlink() {
        let target = match std::fs::read_link(source) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                packed.notes.push(removed(rel));
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        let Some(text) = target.to_str().map(str::to_owned) else {
            packed.notes.push(format!("{rel} is left out: the link's target is not UTF-8"));
            return Ok(());
        };
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, format!("data/{rel}"), &target)?;
        packed.files.push(FileEntry {
            path: rel.to_owned(),
            size: text.len() as u64,
            sha256: hex(&Sha256::digest(text.as_bytes())),
            mode,
            link: Some(text),
        });
        return Ok(());
    }
    let file = match std::fs::File::open(source) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            packed.notes.push(removed(rel));
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    // The size is taken from the open file, and the bytes are hashed as they are packed, so a file that grows while
    // it is read is packed and hashed at one length. The header holds that length before the bytes follow, so a file
    // cut shorter meanwhile has its missing end packed as zeros, which keeps the archive whole; it is noted.
    let size = file.metadata()?.len();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_size(size);
    let mut from_file = Counted { inner: file.take(size), read: 0 };
    let sha256 = {
        let mut reader = HashingReader { inner: (&mut from_file).chain(io::repeat(0)).take(size), hash: Sha256::new(), read: 0 };
        tar.append_data(&mut header, format!("data/{rel}"), &mut reader)?;
        ensure!(reader.read == size, "{rel} was packed at {} bytes, not {size}", reader.read);
        hex(&reader.hash.finalize())
    };
    if from_file.read < size {
        packed.notes.push(format!("{rel} shrank while it was read; its last {} bytes are zeros in the backup", size - from_file.read));
    }
    packed.files.push(FileEntry { path: rel.to_owned(), size, sha256, mode, link: None });
    packed.bytes += size;
    Ok(())
}

fn removed(rel: &str) -> String {
    format!("{rel} is left out: it was removed while the backup was taken")
}

/// `rel` as the archive names it: its parts joined by `/` on every system. None when a part is not UTF-8.
fn archive_path(rel: &Path) -> Option<String> {
    let parts = rel
        .components()
        .map(|c| match c {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<&str>>>()?;
    Some(parts.join("/"))
}

/// The database and its WAL files; the snapshot stands in for them.
fn is_live_db_file(rel: &str) -> bool {
    [DB, "openrustbot.sqlite-wal", "openrustbot.sqlite-shm", "openrustbot.sqlite-journal"].contains(&rel)
}

/// A chat's own OpenCode database, and the folders keys are copied through on the way to it. Copied while an agent writes
/// it, a database can be torn, and a chat without it starts a new session told the exchange the server kept. Only the
/// folders the server makes: a bot's home lies beside them, where it may name its own as it likes.
fn is_chat_opencode_file(rel: &str) -> bool {
    let mut parts = rel.split('/');
    if parts.next() != Some("private") || parts.next().is_none_or(|chat| chat.starts_with("opencode-sync-")) {
        return rel.starts_with("private/opencode-sync-");
    }
    parts.find(|p| ["home", "opencode", "opencode-next"].contains(p)).is_some_and(|p| p != "home")
}

/// Every file and link under `dir`, in a stable order, without following links.
fn walk(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        // A folder the server removed after it was listed (a deleted chat's) has nothing left to pack.
        let listing = match std::fs::read_dir(&d) {
            Ok(l) => l,
            Err(e) if e.kind() == io::ErrorKind::NotFound && d != dir => continue,
            Err(e) => return Err(e.into()),
        };
        let mut entries: Vec<_> = listing.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries.into_iter().rev() {
            let kind = e.file_type()?;
            if kind.is_dir() {
                stack.push(e.path());
            } else {
                out.push(e.path());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Unpacks into `target` (which must not exist), checking each file against the manifest at the end.
async fn unpack_checked(archive: &Path, password: Option<String>, target: &Path) -> anyhow::Result<Manifest> {
    let archive = archive.to_owned();
    let target = target.to_owned();
    tokio::task::spawn_blocking(move || {
        let sealed = is_sealed(&archive)?;
        let file = io::BufReader::new(std::fs::File::open(&archive)?);
        let source: Box<dyn Read> = if sealed {
            let password = password.context("the backup is sealed; give its password")?;
            Box::new(OpenReader::new(file, &password)?)
        } else {
            Box::new(file)
        };
        unpack(source, &target)
    })
    .await?
}

fn unpack(source: Box<dyn Read>, target: &Path) -> anyhow::Result<Manifest> {
    std::fs::create_dir_all(target)?;
    engine::platform::set_mode(target, 0o700)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(source));
    let mut seen: BTreeMap<String, FileEntry> = BTreeMap::new();
    let mut manifest: Option<Manifest> = None;
    for entry in tar.entries()? {
        let mut entry = entry?;
        ensure!(manifest.is_none(), "the backup has files after its manifest");
        let path = entry.path()?.into_owned();
        let name = path.to_str().context("a file name is not UTF-8")?.to_owned();
        if name == "MANIFEST.json" {
            let mut json = Vec::new();
            entry.read_to_end(&mut json)?;
            manifest = Some(serde_json::from_slice(&json).context("read the manifest")?);
            continue;
        }
        let rel = name.strip_prefix("data/").with_context(|| format!("unexpected file {name} in the backup"))?;
        let rel_path = Path::new(rel);
        ensure!(
            !rel.is_empty() && rel_path.components().all(|c| matches!(c, Component::Normal(_))),
            "unsafe path {name} in the backup"
        );
        let dest = target.join(rel_path);
        make_parents(target, rel_path)?;
        let mode = entry.header().mode()? & 0o7777;
        let item = match entry.header().entry_type() {
            tar::EntryType::Regular => {
                let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(&dest)?;
                let mut hash = Sha256::new();
                let mut buf = vec![0u8; CHUNK];
                let mut size = 0u64;
                loop {
                    let n = entry.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    let read = buf.get(..n).context("a read returned more than the buffer holds")?;
                    hash.update(read);
                    out.write_all(read)?;
                    size += n as u64;
                }
                engine::platform::set_mode(&dest, mode)?;
                FileEntry { path: rel.to_owned(), size, sha256: hex(&hash.finalize()), mode, link: None }
            }
            tar::EntryType::Symlink => {
                let link = entry.link_name()?.context("a link without a target")?.into_owned();
                let text = link.to_str().context("a link target is not UTF-8")?.to_owned();
                engine::platform::symlink(&link, &dest)?;
                FileEntry {
                    path: rel.to_owned(),
                    size: text.len() as u64,
                    sha256: hex(&Sha256::digest(text.as_bytes())),
                    mode,
                    link: Some(text),
                }
            }
            other => bail!("unexpected entry {other:?} for {name}"),
        };
        ensure!(seen.insert(item.path.clone(), item).is_none(), "{rel} is twice in the backup");
    }
    let manifest = manifest.context("the backup has no manifest; it is cut short")?;
    ensure!(manifest.format == FORMAT, "not an OpenRustBot server backup ({})", manifest.format);
    ensure!(manifest.version == 1, "backup format {} is newer than this server", manifest.version);
    let listed: BTreeMap<_, _> = manifest.files.iter().map(|f| (f.path.clone(), f.clone())).collect();
    ensure!(listed.len() == manifest.files.len(), "the manifest names a file twice");
    for (path, entry) in &listed {
        let got = seen.get(path).with_context(|| format!("{path} is missing from the backup"))?;
        ensure!(got == entry, "{path} does not match its checksum");
    }
    ensure!(seen.len() == listed.len(), "the backup holds files its manifest does not name");
    ensure!(listed.contains_key(DB), "the backup has no database");
    Ok(manifest)
}

/// Makes the folders of `rel` under `target`, refusing to pass through a link: an archive that holds a link `a`
/// and then a file `a/b` would otherwise write wherever `a` points.
fn make_parents(target: &Path, rel: &Path) -> anyhow::Result<()> {
    let mut at = target.to_owned();
    let mut parts: Vec<_> = rel.components().collect();
    parts.pop();
    for part in parts {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => bail!("the backup writes through the link {}", at.display()),
            Ok(m) if m.is_dir() => {}
            Ok(_) => bail!("{} is a file and a folder in the backup", at.display()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::create_dir(&at)?,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Counts the bytes that came from the file itself, before any zeros that stand in for its missing end.
struct Counted<R> {
    inner: R,
    read: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        Ok(n)
    }
}

struct HashingReader<R> {
    inner: R,
    hash: Sha256,
    read: u64,
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        let read = buf.get(..n).ok_or_else(|| io::Error::other("a read returned more than the buffer holds"))?;
        self.hash.update(read);
        self.read += n as u64;
        Ok(n)
    }
}

fn derive_key(password: &str, salt: &[u8], (log_n, r, p): (u8, u8, u8)) -> anyhow::Result<[u8; 32]> {
    ensure!((10..=20).contains(&log_n) && (1..=32).contains(&r) && (1..=16).contains(&p), "unsupported key cost");
    let params = scrypt::Params::new(log_n, r.into(), p.into(), 32).map_err(|e| anyhow::anyhow!("{e}"))?;
    let password: String = password.nfc().collect();
    let mut key = [0u8; 32];
    scrypt::scrypt(password.as_bytes(), salt, &params, &mut key).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(key)
}

/// Encrypts what is written to it in 64 KiB chunks. `finish` writes the last chunk; without it the archive does
/// not open, which is what a cut archive should do.
struct SealWriter<W: Write> {
    inner: Option<W>,
    enc: Option<EncryptorBE32<Aes256Gcm>>,
    header: Vec<u8>,
    buf: Vec<u8>,
}

impl<W: Write> SealWriter<W> {
    fn new(mut inner: W, password: &str) -> anyhow::Result<Self> {
        let mut salt = [0u8; SALT];
        let mut nonce = [0u8; NONCE];
        rand::rng().fill_bytes(&mut salt);
        rand::rng().fill_bytes(&mut nonce);
        let key = derive_key(password, &salt, COST)?;
        let mut header = Vec::with_capacity(HEADER);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&[COST.0, COST.1, COST.2]);
        header.extend_from_slice(&salt);
        header.extend_from_slice(&nonce);
        inner.write_all(&header)?;
        let cipher = Aes256Gcm::new(&key.into());
        let enc = EncryptorBE32::from_aead(cipher, nonce.as_slice().into());
        Ok(SealWriter { inner: Some(inner), enc: Some(enc), header, buf: Vec::with_capacity(CHUNK) })
    }

    /// Writes the last chunk and gives back the inner writer.
    fn finish(&mut self) -> io::Result<W> {
        let (Some(enc), Some(mut inner)) = (self.enc.take(), self.inner.take()) else {
            return Err(io::Error::other("already finished"));
        };
        let chunk = enc
            .encrypt_last(Payload { msg: &self.buf, aad: &self.header })
            .map_err(|_| io::Error::other("encrypt"))?;
        inner.write_all(&chunk)?;
        inner.flush()?;
        Ok(inner)
    }
}

impl<W: Write> Write for SealWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut rest = data;
        while !rest.is_empty() {
            // A full chunk is sent only when more data follows, so the last chunk always comes from `finish`.
            if self.buf.len() == CHUNK {
                let enc = self.enc.as_mut().ok_or_else(|| io::Error::other("closed"))?;
                let chunk = enc
                    .encrypt_next(Payload { msg: &self.buf, aad: &self.header })
                    .map_err(|_| io::Error::other("encrypt"))?;
                self.inner.as_mut().ok_or_else(|| io::Error::other("closed"))?.write_all(&chunk)?;
                self.buf.clear();
            }
            let n = (CHUNK - self.buf.len()).min(rest.len());
            // `n` is at most `rest.len()`.
            let (head, tail) = rest.split_at(n);
            self.buf.extend_from_slice(head);
            rest = tail;
        }
        Ok(data.len())
    }

    /// Only the inner writer is flushed; the open chunk stays until `finish`.
    fn flush(&mut self) -> io::Result<()> {
        match self.inner.as_mut() {
            Some(w) => w.flush(),
            None => Ok(()),
        }
    }
}

/// Decrypts a sealed archive chunk by chunk; a wrong password fails on the first chunk.
struct OpenReader<R: Read> {
    inner: R,
    dec: Option<DecryptorBE32<Aes256Gcm>>,
    header: Vec<u8>,
    out: Vec<u8>,
    pos: usize,
    /// One byte read ahead to tell whether the chunk in hand is the last.
    ahead: Option<u8>,
}

impl<R: Read> OpenReader<R> {
    fn new(mut inner: R, password: &str) -> anyhow::Result<Self> {
        let mut header = vec![0u8; HEADER];
        ensure!(read_full(&mut inner, &mut header)? == HEADER, "the backup is cut short");
        ensure!(header.starts_with(MAGIC), "not a sealed OpenRustBot server backup");
        let Some(([log_n, r, p], after)) = header.get(MAGIC.len()..).and_then(<[u8]>::split_first_chunk::<3>) else {
            bail!("the backup is cut short");
        };
        let cost = (*log_n, *r, *p);
        let Some((salt, nonce)) = after.split_at_checked(SALT) else { bail!("the backup is cut short") };
        let key = derive_key(password, salt, cost)?;
        let dec = DecryptorBE32::from_aead(Aes256Gcm::new(&key.into()), nonce.into());
        Ok(OpenReader { inner, dec: Some(dec), header, out: Vec::new(), pos: 0, ahead: None })
    }

    fn next_chunk(&mut self) -> io::Result<()> {
        let Some(dec) = self.dec.as_mut() else { return Ok(()) };
        let mut chunk = Vec::with_capacity(CHUNK + TAG);
        if let Some(b) = self.ahead.take() {
            chunk.push(b);
        }
        let start = chunk.len();
        chunk.resize(CHUNK + TAG, 0);
        // `start` is at most the length just resized to.
        let n = read_full(&mut self.inner, chunk.split_at_mut(start).1)?;
        chunk.truncate(start + n);
        let mut probe = [0u8; 1];
        let last = chunk.len() < CHUNK + TAG || read_full(&mut self.inner, &mut probe)? == 0;
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "wrong password, or the backup is damaged");
        self.out = if last {
            let Some(dec) = self.dec.take() else { return Ok(()) };
            dec.decrypt_last(Payload { msg: &chunk, aad: &self.header }).map_err(|_| bad())?
        } else {
            self.ahead = Some(probe[0]);
            dec.decrypt_next(Payload { msg: &chunk, aad: &self.header }).map_err(|_| bad())?
        };
        self.pos = 0;
        Ok(())
    }
}

impl<R: Read> Read for OpenReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.pos == self.out.len() {
            if self.dec.is_none() {
                return Ok(0);
            }
            self.next_chunk()?;
        }
        let n = (self.out.len() - self.pos).min(buf.len());
        let src = self.out.get(self.pos..self.pos + n).ok_or_else(|| io::Error::other("the chunk position is out of range"))?;
        buf.get_mut(..n).ok_or_else(|| io::Error::other("a read asked for more than the buffer holds"))?.copy_from_slice(src);
        self.pos += n;
        Ok(n)
    }
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while let Some(rest) = buf.get_mut(n..).filter(|rest| !rest.is_empty()) {
        match r.read(rest) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_opencode_databases_and_copy_scratch_are_left_out_of_a_backup() {
        for rel in [
            "private/chat-1/opencode/opencode.db",
            "private/chat-1/opencode/opencode.db-wal",
            "private/chat-1/opencode-next/opencode.db",
            "private/chat-1/routine/opencode/opencode.db",
            "private/group-1/bot-1/routine/opencode/opencode.db",
            "private/opencode-sync-1/work/auth.json",
        ] {
            assert!(is_chat_opencode_file(rel), "{rel}");
        }
        for kept in ["private/chat-1/home/opencode/main.rs", "private/chat-1/home/opencode-notes.md", "private/group-1/bot-1/home/src/opencode/x", "private/chat-1/opencode-database"] {
            assert!(!is_chat_opencode_file(kept), "{kept}");
        }
        assert!(!is_chat_opencode_file("private/chat-1/notes.md"));
        assert!(!is_chat_opencode_file("accounts/acc-1/opencode.db"));
    }

    #[test]
    fn archive_paths_are_joined_with_slashes_on_every_system() {
        let rel: PathBuf = ["private", "chat-1", "notes.md"].iter().collect();
        assert_eq!(archive_path(&rel).as_deref(), Some("private/chat-1/notes.md"));
    }

    #[test]
    fn a_file_gone_before_it_is_read_is_left_out_and_noted() {
        let dir = tempfile::tempdir().unwrap();
        let mut tar = tar::Builder::new(Vec::new());
        let mut packed = Packed::default();
        add_file(&mut tar, &mut packed, &dir.path().join("deleted.txt"), "workspaces/b1/deleted.txt").unwrap();
        assert!(packed.files.is_empty());
        assert_eq!(packed.notes.len(), 1);
        assert!(packed.notes[0].starts_with("workspaces/b1/deleted.txt"), "{:?}", packed.notes);
    }

    #[test]
    fn walk_lists_the_files_and_needs_its_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a")).unwrap();
        std::fs::write(dir.path().join("a/x"), "x").unwrap();
        // Only a folder below the root may be gone: a missing root is no backup at all.
        assert!(walk(&dir.path().join("missing")).is_err());
        assert_eq!(walk(dir.path()).unwrap(), vec![dir.path().join("a/x")]);
    }
}
