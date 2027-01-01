//! What a person's turn changed in the bot's folder, so rewinding the chat puts the files back too. Before and after
//! each such turn the folder is written into a git repository of the server's own beside it (the folder's own
//! repository, if it has one, is not touched, and what its `.gitignore` leaves out is left out here too). Rewinding to
//! a message undoes, newest first, the turns that started from it on: each file a turn changed gets the content it had
//! before, unless it changed again since (by another chat, or by hand), which is kept and said.
//!
//! Without git on the computer nothing is kept, and a rewind takes back only the messages, as before. What the
//! server itself writes in the folder (mail, files the person sent, files made for them) is left out: it is not the
//! turn's to take back. A turn another turn of the bot ran beside is not undone either, as what each did cannot be
//! told apart, nor one another bot working in the same folder ran beside; its files are said to be kept.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use protocol::RewoundFile;
use sha2::Digest;
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::App;
use crate::hub::ChatRow;

/// How long what a turn changed is kept for a rewind.
const KEEP_MS: i64 = 30 * 86_400_000;
/// The longest one look at the folder may take; a folder that takes longer is not kept.
const LOOK_MAX: Duration = Duration::from_secs(30);
/// The most files one rewind puts back.
const FILES_MAX: usize = 500;
/// What is never kept, beside what the folder's `.gitignore` leaves out.
const LEFT_OUT: &str = ".git/\nnode_modules/\ntarget/\n.venv/\nvenv/\n__pycache__/\n.next/\n.cache/\n.DS_Store\n/mail/\n/attachments/\n/mcp-results/\n";

/// Whether git can be run here, asked once. A Mac without its developer tools has a `git` that asks to install
/// them in a window each time it runs, so there it counts only once the tools are in.
static GIT: tokio::sync::OnceCell<bool> = tokio::sync::OnceCell::const_new();

pub(crate) async fn git_here() -> bool {
    *GIT.get_or_init(|| async {
        let ok = |mut c: Command| async move {
            c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
            tokio::time::timeout(Duration::from_secs(10), c.status()).await.is_ok_and(|s| s.is_ok_and(|s| s.success()))
        };
        if cfg!(target_os = "macos")
            && !ok({
                let mut c = Command::new("xcode-select");
                c.arg("-p");
                c
            })
            .await
        {
            return false;
        }
        ok({
            let mut c = Command::new("git");
            c.arg("--version");
            c
        })
        .await
    })
    .await
}

/// One look at a time in each repository: git keeps one index.
static LOCKS: LazyLock<std::sync::Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(Default::default);

/// Folders a look took too long in, and when: they are not looked at again for a day, so a turn does not wait on a
/// folder too large to keep each time it starts.
static TOO_LARGE: LazyLock<std::sync::Mutex<HashMap<PathBuf, i64>>> = LazyLock::new(Default::default);
const TOO_LARGE_FOR_MS: i64 = 86_400_000;

fn too_large(folder: &Path) -> bool {
    TOO_LARGE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(folder).is_some_and(|at| crate::now_ms() - at < TOO_LARGE_FOR_MS)
}

fn mark_too_large(folder: &Path, e: &anyhow::Error) {
    if e.to_string().contains("took too long") {
        tracing::info!(folder = %folder.display(), "a folder is too large to keep its files for a rewind; tried again tomorrow");
        TOO_LARGE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(folder.to_owned(), crate::now_ms());
    }
}

fn lock_of(repo: &Path) -> Arc<Mutex<()>> {
    LOCKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(repo.to_owned()).or_default().clone()
}

/// The folder a chat's turns work in, when it is one kept here: a person's own chat with a bot, not a group's or a
/// guest's.
pub fn folder_of(app: &App, chat: &ChatRow) -> Option<PathBuf> {
    if chat.group || chat.guest.is_some() {
        return None;
    }
    Some(crate::project_dir::place(&app.config.data_dir, chat).workdir)
}

/// The repository that keeps a folder's looks.
pub(crate) fn repo_of(app: &App, folder: &Path) -> PathBuf {
    let hash = sha2::Sha256::digest(folder.to_string_lossy().as_bytes());
    let name: String = hash.iter().take(10).map(|b| format!("{b:02x}")).collect();
    app.config.data_dir.join("turn-files").join(format!("{name}.git"))
}

/// A git command on `repo` with `folder` as its files.
fn git(repo: &Path, folder: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("--git-dir")
        .arg(repo)
        .arg("--work-tree")
        .arg(folder)
        .args(["-c", "core.autocrlf=false", "-c", "core.quotepath=off", "-c", "gc.auto=0", "-c", "core.fsmonitor=false"])
        .current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // A path is a file's name, never a pattern: a file called `*` is that file alone.
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_AUTHOR_NAME", "OpenRustBot")
        .env("GIT_AUTHOR_EMAIL", "turns@openrustbot.invalid")
        .env("GIT_COMMITTER_NAME", "OpenRustBot")
        .env("GIT_COMMITTER_EMAIL", "turns@openrustbot.invalid")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    c
}

/// What a git command printed, or why it failed.
async fn run(mut c: Command) -> anyhow::Result<Vec<u8>> {
    let out = tokio::time::timeout(LOOK_MAX, c.output()).await.map_err(|_| anyhow::anyhow!("git took too long"))??;
    anyhow::ensure!(out.status.success(), "git failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(out.stdout)
}

fn line(out: &[u8]) -> String {
    String::from_utf8_lossy(out).trim().to_owned()
}

/// Writes the folder as it is now into its repository, and gives the commit that keeps it.
async fn look(repo: &Path, folder: &Path, turn: &str, when: &str) -> anyhow::Result<String> {
    if !repo.join("HEAD").exists() {
        std::fs::create_dir_all(repo)?;
        run({
            let mut c = Command::new("git");
            c.args(["init", "--bare", "-q"]).arg(repo).env("GIT_CONFIG_NOSYSTEM", "1").kill_on_drop(true);
            c
        })
        .await?;
    }
    // Written each time, so a repository made before a folder was left out leaves it out too.
    std::fs::create_dir_all(repo.join("info"))?;
    std::fs::write(repo.join("info").join("exclude"), LEFT_OUT)?;
    // A look cut short (a stop, the time limit) leaves git's lock behind; only this server writes here, under the
    // repository's own lock, so a lock found now is such a one.
    let _ = std::fs::remove_file(repo.join("index.lock"));
    run({
        let mut c = git(repo, folder);
        c.args(["add", "-A", "--ignore-errors", "--", "."]);
        c
    })
    .await?;
    let tree = line(&run({
        let mut c = git(repo, folder);
        c.arg("write-tree");
        c
    })
    .await?);
    let commit = line(&run({
        let mut c = git(repo, folder);
        c.args(["commit-tree", &tree, "-m", turn]);
        c
    })
    .await?);
    // A reference keeps the look from being thrown away until the turn is let go of.
    run({
        let mut c = git(repo, folder);
        c.args(["update-ref", &format!("refs/turns/{turn}-{when}"), &commit]);
        c
    })
    .await?;
    Ok(commit)
}

/// Looks at the folder before a person's turn; the look is kept once the turn has its id ([`started`]).
pub async fn before(app: &App, chat: &ChatRow) -> Option<(PathBuf, String)> {
    let folder = folder_of(app, chat)?;
    if !folder.is_dir() || too_large(&folder) || !git_here().await {
        return None;
    }
    let repo = repo_of(app, &folder);
    let lock = lock_of(&repo);
    let _held = lock.lock().await;
    let pending = format!("pending-{}", chat.id);
    match look(&repo, &folder, &pending, "start").await {
        Ok(commit) => Some((folder, commit)),
        Err(e) => {
            mark_too_large(&folder, &e);
            tracing::debug!(chat = chat.id, "the folder was not kept before the turn: {e:#}");
            None
        }
    }
}

/// Keeps the look taken before `turn`.
pub async fn started(app: &App, chat: &ChatRow, turn: &str, (folder, commit): (PathBuf, String)) {
    let repo = repo_of(app, &folder);
    let lock = lock_of(&repo);
    let _held = lock.lock().await;
    let kept = run({
        let mut c = git(&repo, &folder);
        c.args(["update-ref", &format!("refs/turns/{turn}-start"), &commit]);
        c
    })
    .await;
    if let Err(e) = kept {
        return tracing::debug!(chat = chat.id, "the look before the turn was not kept: {e:#}");
    }
    let now = crate::now_ms();
    let result = sqlx::query("INSERT OR REPLACE INTO turn_files (turn, chat, folder, start_commit, started_at) VALUES (?, ?, ?, ?, ?)")
        .bind(turn)
        .bind(&chat.id)
        .bind(folder.to_string_lossy().as_ref())
        .bind(&commit)
        .bind(now)
        .execute(&mut *app.hub.writer().await)
        .await;
    if let Err(e) = result {
        tracing::warn!(chat = chat.id, "cannot note the look before a turn: {e}");
    }
    // Letting go of old looks may take a while; the turn does not wait for it.
    if let Some(app) = app.runners.app() {
        tokio::spawn(async move {
            let lock = lock_of(&repo);
            let _held = lock.lock().await;
            if let Err(e) = forget_old(&app, &repo, &folder, now).await {
                tracing::debug!("old looks were not let go of: {e:#}");
            }
        });
    }
}

/// Looks at the folder again as a turn ends.
pub async fn ended(app: &App, chat: &str, turn: &str) {
    let Ok(Some(folder)) = sqlx::query_scalar::<_, String>("SELECT folder FROM turn_files WHERE turn = ? AND end_commit IS NULL").bind(turn).fetch_optional(&app.hub.read).await
    else {
        return;
    };
    let folder = PathBuf::from(folder);
    let repo = repo_of(app, &folder);
    let lock = lock_of(&repo);
    let _held = lock.lock().await;
    let commit = match look(&repo, &folder, turn, "end").await {
        Ok(c) => c,
        Err(e) => {
            mark_too_large(&folder, &e);
            return tracing::debug!(chat, "the folder was not kept after the turn: {e:#}");
        }
    };
    let result = sqlx::query("UPDATE turn_files SET end_commit = ? WHERE turn = ?").bind(&commit).bind(turn).execute(&mut *app.hub.writer().await).await;
    if let Err(e) = result {
        tracing::warn!(chat, "cannot note the look after a turn: {e}");
    }
}

/// The files `turn` left changed in the bot's folder and still there, as paths in it, once its end was looked at.
/// None when nothing was looked at (not a person's turn, or no git), or when another turn of the bot ran beside it, as
/// what each did cannot be told apart.
pub async fn changed_by(app: &App, turn: &str) -> Option<Vec<String>> {
    let (folder, start, end): (String, String, String) =
        sqlx::query_as("SELECT folder, start_commit, end_commit FROM turn_files WHERE turn = ? AND end_commit IS NOT NULL").bind(turn).fetch_optional(&app.hub.read).await.ok()??;
    let folder = PathBuf::from(folder);
    if ran_beside(app, turn).await || other_bot_beside(app, turn, &folder).await {
        return None;
    }
    let repo = repo_of(app, &folder);
    let paths = changed(&repo, &folder, &start, &end).await.ok()?;
    Some(paths.into_iter().filter(|p| folder.join(p).is_file()).collect())
}

/// When each repository last let go of old looks: once a day is enough.
static SWEPT: LazyLock<std::sync::Mutex<HashMap<PathBuf, i64>>> = LazyLock::new(Default::default);

/// Lets go of the looks of turns past [`KEEP_MS`], and of those whose chat is gone, so the repository does not grow
/// without end.
async fn forget_old(app: &App, repo: &Path, folder: &Path, now: i64) -> anyhow::Result<()> {
    {
        let mut swept = SWEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if swept.get(repo).is_some_and(|at| now - at < 86_400_000) {
            return Ok(());
        }
        swept.insert(repo.to_owned(), now);
    }
    sqlx::query("DELETE FROM turn_files WHERE folder = ? AND started_at < ?")
        .bind(folder.to_string_lossy().as_ref())
        .bind(now - KEEP_MS)
        .execute(&mut *app.hub.writer().await)
        .await?;
    let kept: std::collections::HashSet<String> =
        sqlx::query_scalar("SELECT turn FROM turn_files WHERE folder = ?").bind(folder.to_string_lossy().as_ref()).fetch_all(&app.hub.read).await?.into_iter().collect();
    let refs = run({
        let mut c = git(repo, folder);
        c.args(["for-each-ref", "--format=%(refname)", "refs/turns/"]);
        c
    })
    .await?;
    for name in String::from_utf8_lossy(&refs).lines() {
        let Some(turn) = name.strip_prefix("refs/turns/").and_then(|n| n.strip_suffix("-start").or_else(|| n.strip_suffix("-end"))) else { continue };
        if turn.starts_with("pending-") || kept.contains(turn) {
            continue;
        }
        let _ = run({
            let mut c = git(repo, folder);
            c.args(["update-ref", "-d", name]);
            c
        })
        .await;
    }
    gc(repo, folder).await
}

async fn gc(repo: &Path, folder: &Path) -> anyhow::Result<()> {
    run({
        let mut c = git(repo, folder);
        c.args(["gc", "-q", "--prune=now"]);
        c
    })
    .await?;
    Ok(())
}

/// Lets go of a turn's looks.
async fn drop_refs(repo: &Path, folder: &Path, turn: &str) {
    for when in ["start", "end"] {
        let _ = run({
            let mut c = git(repo, folder);
            c.args(["update-ref", "-d", &format!("refs/turns/{turn}-{when}")]);
            c
        })
        .await;
    }
}

/// Whether another turn of the same bot ran while `turn` did; one that cannot be told counts as one.
pub(crate) async fn ran_beside(app: &App, turn: &str) -> bool {
    let found: Result<Option<i64>, _> = sqlx::query_scalar(
        "SELECT 1 FROM turns o JOIN turns t ON t.id = ? WHERE o.bot = t.bot AND o.id != t.id
           AND o.started_at < COALESCE(t.ended_at, 9223372036854775807) AND COALESCE(o.ended_at, 9223372036854775807) > t.started_at LIMIT 1",
    )
    .bind(turn)
    .fetch_optional(&app.hub.read)
    .await;
    found.map_or(true, |f| f.is_some())
}

/// Whether a turn of another bot that works in the same folder (a project folder bots share) ran while `turn` did; one
/// that cannot be told counts as one.
async fn other_bot_beside(app: &App, turn: &str, folder: &Path) -> bool {
    let found: Result<Vec<String>, _> = sqlx::query_scalar(
        "SELECT DISTINCT o.chat FROM turns o JOIN turns t ON t.id = ? WHERE o.bot != t.bot
           AND o.started_at < COALESCE(t.ended_at, 9223372036854775807) AND COALESCE(o.ended_at, 9223372036854775807) > t.started_at LIMIT 500",
    )
    .bind(turn)
    .fetch_all(&app.hub.read)
    .await;
    let Ok(chats) = found else { return true };
    for chat in chats {
        match app.hub.chat(&chat).await {
            Ok(Some(row)) if folder_of(app, &row).as_deref() == Some(folder) => return true,
            Ok(_) => {}
            Err(_) => return true,
        }
    }
    false
}

/// The object a path has in a commit, or none.
async fn object(repo: &Path, folder: &Path, commit: &str, path: &str) -> Option<String> {
    let out = run({
        let mut c = git(repo, folder);
        c.args(["rev-parse", "--verify", "-q", &format!("{commit}:{path}")]);
        c
    })
    .await
    .ok()?;
    Some(line(&out)).filter(|o| !o.is_empty())
}

/// The object the file would be now, or none when it is gone.
async fn object_now(repo: &Path, folder: &Path, path: &str) -> Option<String> {
    let at = folder.join(path);
    if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let out = run({
        let mut c = git(repo, folder);
        c.args(["hash-object", "--"]).arg(&at);
        c
    })
    .await
    .ok()?;
    Some(line(&out))
}

/// The paths two commits differ in.
async fn changed(repo: &Path, folder: &Path, from: &str, to: &str) -> anyhow::Result<Vec<String>> {
    let out = run({
        let mut c = git(repo, folder);
        c.args(["diff-tree", "-r", "-z", "--no-renames", "--name-only", from, to]);
        c
    })
    .await?;
    Ok(out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
}

/// Puts back what the chat's turns from `since` on changed, newest first, and says what happened to each file.
pub async fn rewind(app: &App, chat: &str, since: i64) -> Vec<RewoundFile> {
    let rows: Vec<(String, String, String, Option<String>)> = match sqlx::query_as(
        "SELECT turn, folder, start_commit, end_commit FROM turn_files WHERE chat = ? AND started_at >= ? ORDER BY started_at DESC",
    )
    .bind(chat)
    .bind(since)
    .fetch_all(&app.hub.read)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(chat, "cannot read what the turns changed: {e}");
            return Vec::new();
        }
    };
    let mut out: Vec<RewoundFile> = Vec::new();
    for (turn, folder, start, end) in rows {
        // Past the most one rewind puts back, the turns left keep their looks, so a rewind to an earlier message can
        // still put their files back.
        if out.len() >= FILES_MAX {
            tracing::warn!(chat, turn, "a rewind put back as many files as it may; older turns' files stay as they are");
            break;
        }
        let Some(end) = end else { continue };
        let folder = PathBuf::from(folder);
        let repo = repo_of(app, &folder);
        let lock = lock_of(&repo);
        let _held = lock.lock().await;
        let beside = ran_beside(app, &turn).await || other_bot_beside(app, &turn, &folder).await;
        let paths = match changed(&repo, &folder, &start, &end).await {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(chat, turn, "cannot read what a turn changed: {e:#}");
                continue;
            }
        };
        let mut paths = paths.into_iter();
        while let Some(path) = paths.next() {
            // The rest of the turn's files are said to stay as they are, and the turn keeps its looks.
            if out.len() >= FILES_MAX {
                out.extend(std::iter::once(path).chain(paths.by_ref()).map(|path| RewoundFile { path, how: "kept".into() }));
                break;
            }
            let (was, left) = (object(&repo, &folder, &start, &path).await, object(&repo, &folder, &end, &path).await);
            // Changed again since the turn, or perhaps by a turn beside it: someone else's work, which stays.
            if beside || object_now(&repo, &folder, &path).await != left {
                out.push(RewoundFile { path, how: "kept".into() });
                continue;
            }
            let at = folder.join(&path);
            let how = match was {
                Some(_) => {
                    let put = run({
                        let mut c = git(&repo, &folder);
                        c.args(["checkout", &start, "--", &path]);
                        c
                    })
                    .await;
                    match put {
                        Ok(_) => "restored",
                        Err(e) => {
                            tracing::warn!(chat, path, "cannot put a file back: {e:#}");
                            "kept"
                        }
                    }
                }
                None => match std::fs::remove_file(&at) {
                    Ok(()) => "removed",
                    Err(_) => "kept",
                },
            };
            out.push(RewoundFile { path, how: how.into() });
        }
        if out.len() > FILES_MAX {
            tracing::warn!(chat, turn, "a rewind put back as many files as it may; the turn's other files stay as they are");
            break;
        }
        let _ = sqlx::query("DELETE FROM turn_files WHERE turn = ?").bind(&turn).execute(&mut *app.hub.writer().await).await;
        drop_refs(&repo, &folder, &turn).await;
    }
    // A file several turns changed is said once, as it is left: what the oldest of them did to it.
    let mut seen = std::collections::HashSet::new();
    let mut last: Vec<RewoundFile> = out.into_iter().rev().filter(|f| seen.insert(f.path.clone())).collect();
    last.sort_by(|a, b| a.path.cmp(&b.path));
    last
}
