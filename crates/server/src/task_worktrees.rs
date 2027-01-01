//! A task worked on in a copy of the project of its own: a git worktree on a branch of its own. Two tasks of one
//! project then do not write over each other, and the person's own checkout stays as it is until they have read what
//! changed and merged it themselves.
//!
//! It is off until the owner of a bot turns it on (only one who runs or administers the server, as with the project
//! folder). A task the bot starts on after that gets a copy from the commit the project is on; one it had begun goes on
//! where it is. The copy is the task's, not the bot's: given to another bot of the same owner, the work goes on in it.
//! What a turn leaves changed is committed to the branch as the turn ends, before the checks run (`task_checks`), so
//! what was checked, what is shown and what is merged are one commit.
//!
//! Only the person merges. The branch is merged where the project is at that moment, if it is still on the branch the
//! work started from with nothing uncommitted; a conflict is found before a file is touched, and the work stays on its
//! branch. The folder goes once git holds all that is in it ([`copy`]), and when that is not sure it stays and the
//! person is told. After that the task's chat works in the bot's own folder, not in the project, until the task is
//! taken up again in a new copy.
//!
//! This keeps work apart; it is no wall around the project. A bot with full access reaches the person's own checkout
//! as it reaches the rest of the computer, and is told to leave it alone.

mod copy;
mod git;
mod wire;

use crate::hub::ChatRow;
use crate::notes::Error;
use crate::project_dir::Place;
use crate::{App, now_ms};
use anyhow::bail;
use copy::{Copy, Repo};
use git::Git;
use i18n::{Key, Text};
use protocol::{Bot, Task, TaskChanges, TaskStatus, TaskWorktree, WorktreeState};
use sqlx::Row as _;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub(crate) use wire::routes;

/// Where the copies are, in the server's data, each named by its task.
pub(crate) const DIR: &str = "worktrees";

type Res<T> = Result<T, Error>;

/// Copies are made, merged and cleared away one at a time: two that change one repository at once would fail on each
/// other's locks.
static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// A chat's task has a copy of the project, as the chat's agent is told of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    /// The bot's project folder in it: a part of it when the project is a part of its repository.
    pub dir: PathBuf,
    /// False once the work was merged or its folder removed.
    pub open: bool,
    pub common: PathBuf,
    pub root: PathBuf,
    pub branch: String,
    pub base_branch: String,
}

impl Folder {
    /// From `path, sub, state, common, root, branch, base_branch` of a row, from the column `at` on.
    pub(crate) fn of(r: &sqlx::sqlite::SqliteRow, at: usize) -> Option<Folder> {
        let path = PathBuf::from(r.get::<Option<String>, _>(at)?);
        let text = |n: usize| r.get::<String, _>(at + n);
        Some(Folder {
            dir: inside(&path, &text(1)),
            path,
            open: WorktreeState::parse(&text(2)) == WorktreeState::Open,
            common: text(3).into(),
            root: text(4).into(),
            branch: text(5),
            base_branch: text(6),
        })
    }

    /// Where the chat's agent works, with the bot's `own` folder and its owner's `shared` one beside it.
    pub(crate) fn place(&self, own: PathBuf, shared: PathBuf) -> Place {
        let beside = format!(
            "- Your own folder, where your skills and the files sent to you are kept: {}.\n- A folder the person's other bots also reach, to hand files from \
             one bot to another: {}.",
            own.display(),
            shared.display()
        );
        if !self.open || !self.dir.is_dir() {
            let note = format!(
                "Folders (full paths):\n{beside}\nThe copy of the project this task was worked on in is no longer there: its branch `{}` was merged or its \
                 folder removed. Change nothing in the project from this chat; if there is more to do on it, ask the person to write it as a comment on the \
                 task, which starts you on it in a new copy.",
                self.branch
            );
            return Place { workdir: own, extra: vec![shared], note: Some(note) };
        }
        let note = format!(
            "Folders (full paths):\n- The project you work on, your working folder: {}. It is a copy made for this task alone, a git worktree on the branch \
             `{}`, which started from `{}`. Work on the project here. The person's own checkout is another folder, {}: change nothing there.\n{beside}\nWhat \
             you leave changed in your working folder is committed to the branch when your turn ends; you may commit there yourself too. Stay on the branch, and \
             do not merge it, push it or remove the folder: the person reads the changes and merges them. Files git does not keep are not in the copy (.env, \
             installed packages, build output); install or build what the work needs.",
            self.dir.display(),
            self.branch,
            self.base_branch,
            self.root.display()
        );
        let mut extra = vec![own, shared, self.common.clone()];
        if self.dir != self.path {
            extra.push(self.path.clone());
        }
        Place { workdir: self.dir.clone(), extra, note: Some(note) }
    }
}

fn inside(path: &Path, sub: &str) -> PathBuf {
    if sub.is_empty() { path.to_path_buf() } else { path.join(sub) }
}

/// The copy `dir` is in, if it is in one.
pub(crate) fn around(data: &Path, dir: &Path) -> Option<PathBuf> {
    let (all, dir) = (data.join(DIR).canonicalize().ok()?, dir.canonicalize().ok()?);
    let name = dir.strip_prefix(&all).ok()?.components().next()?;
    Some(all.join(name))
}

/// What is kept of a task's copy.
struct Row {
    task: String,
    copy: Copy,
    base: String,
    state: WorktreeState,
    merge_commit: Option<String>,
    note: Option<String>,
}

const COLUMNS: &str = "task, root, common, path, git_dir, branch, base_branch, base, state, merge_commit, note";

fn row_of(r: &sqlx::sqlite::SqliteRow) -> Row {
    Row {
        task: r.get(0),
        copy: Copy {
            root: r.get::<String, _>(1).into(),
            common: r.get::<String, _>(2).into(),
            path: r.get::<String, _>(3).into(),
            git_dir: r.get::<Option<String>, _>(4).unwrap_or_default().into(),
            branch: r.get(5),
            base_branch: r.get(6),
        },
        base: r.get(7),
        state: WorktreeState::parse(r.get(8)),
        merge_commit: r.get(9),
        note: r.get(10),
    }
}

impl Row {
    fn shown(&self) -> TaskWorktree {
        TaskWorktree {
            state: self.state,
            branch: self.copy.branch.clone(),
            base_branch: self.copy.base_branch.clone(),
            folder: self.copy.path.is_dir(),
            note: self.note.clone(),
        }
    }
}

async fn row(app: &App, task: &str) -> anyhow::Result<Option<Row>> {
    Ok(sqlx::query(&format!("SELECT {COLUMNS} FROM task_worktrees WHERE task = ?")).bind(task).fetch_optional(&app.hub.read).await?.map(|r| row_of(&r)))
}

/// The copies of `owner`'s tasks, or of `task` alone, as they go with the task.
pub(crate) async fn of_tasks(app: &App, owner: &str, task: Option<&str>) -> anyhow::Result<HashMap<String, TaskWorktree>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM task_worktrees WHERE task IN (SELECT id FROM tasks WHERE owner = ?1 AND (?2 IS NULL OR id = ?2))"))
        .bind(owner)
        .bind(task)
        .fetch_all(&app.hub.read)
        .await?;
    Ok(rows.iter().map(row_of).map(|r| (r.task.clone(), r.shown())).collect())
}

async fn on(app: &App, bot: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT 1 FROM bot_task_worktrees WHERE bot = ?").bind(bot).fetch_optional(&app.hub.read).await?.is_some())
}

/// The repository `bot`'s tasks are copied from, or why they cannot be.
async fn source(app: &App, git: &Git, bot: &Bot) -> Res<Repo> {
    let Some(project) = bot.project_dir.as_deref().filter(|d| !d.is_empty()).map(Path::new) else { return refused(Key::TaskWorktreeNoProject) };
    if engine::walls::available().is_err() {
        return refused(Key::TaskWorktreeNoWalls);
    }
    if !crate::turn_files::git_here().await {
        return refused(Key::TaskWorktreeNoGit);
    }
    if !project.is_dir() {
        return refused(Key::TaskChecksFolderGone);
    }
    if !git.merges_apart(project).await? {
        return refused(Key::TaskWorktreeOldGit);
    }
    let repo = Repo::of(git, project).await?;
    // A project in a repository of the whole home would be copied with all the home keeps.
    if let Some(home) = engine::platform::home() {
        crate::project_dir::check(&repo.root.display().to_string(), &home, &app.config.data_dir).map_err(Error::Refused)?;
    }
    Ok(repo)
}

fn refused<T>(why: impl Into<Text>) -> Res<T> {
    Err(Error::Refused(why.into()))
}

/// Why `bot`'s tasks cannot get copies as things are.
async fn why_not(app: &App, bot: &Bot) -> anyhow::Result<Option<Text>> {
    let git = Git::new(&app.config.data_dir, None).await?;
    match source(app, &git, bot).await {
        Ok(_) => Ok(None),
        Err(Error::Refused(why)) => Ok(Some(why)),
        Err(Error::Other(e)) => Err(e),
    }
}

/// Whether the bot needs a copy made before it starts on `task`: its first work on it, when it is set to, or more work
/// on one whose copy is gone.
async fn needs_one(app: &App, owner: &str, task: &Task, bot: &Bot) -> anyhow::Result<bool> {
    if bot.owner.as_deref().is_some_and(|o| o != owner) {
        return Ok(false);
    }
    Ok(match row(app, &task.id).await? {
        Some(row) => row.state != WorktreeState::Open || !row.copy.path.is_dir(),
        None => task.chat.is_none() && on(app, &bot.id).await?,
    })
}

/// Has `bot` start on `task` in `chat` as `prompt` says, in a copy of its own when it is to have one. Making that can
/// take a while in a large project, so nobody waits for it here; when it cannot be made the task is blocked and says
/// why, rather than worked on in the person's folder.
pub(crate) async fn start(app: &App, owner: &str, task: &Task, bot: &Bot, chat: &ChatRow, prompt: String) -> anyhow::Result<()> {
    let shared = if needs_one(app, owner, task, bot).await? { app.runners.app() } else { None };
    let Some(app) = shared else {
        crate::tasks::send_turn(app, chat, prompt, &task.id).await;
        return Ok(());
    };
    let (owner, task, bot, chat) = (owner.to_owned(), task.clone(), bot.clone(), chat.id.clone());
    tokio::spawn(async move {
        let ready = {
            let _held = ONE_AT_A_TIME.lock().await;
            ready(&app, &task, &bot).await
        };
        let done = match ready {
            Ok(more) => begin(&app, &task.id, &chat, format!("{prompt}{more}")).await,
            Err(why) => not_started(&app, &owner, &task.id, &bot.id, &chat, why).await,
        };
        if let Err(e) = done {
            tracing::error!(task = task.id, "cannot start a task in a copy of its project: {e:#}");
        }
    });
    Ok(())
}

async fn in_progress_in(app: &App, task: &str, chat: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT 1 FROM tasks WHERE id = ? AND chat = ? AND status = 'in_progress'").bind(task).bind(chat).fetch_optional(&app.hub.read).await?.is_some())
}

async fn begin(app: &App, task: &str, chat: &str, prompt: String) -> anyhow::Result<()> {
    // Taken from the bot, or closed, while the copy was made.
    if !in_progress_in(app, task, chat).await? {
        return Ok(());
    }
    if let Some(row) = app.hub.chat(chat).await? {
        crate::tasks::send_turn(app, &row, prompt, task).await;
    }
    Ok(())
}

async fn not_started(app: &App, owner: &str, task: &str, bot: &str, chat: &str, why: Error) -> anyhow::Result<()> {
    let why = match why {
        Error::Refused(why) => why,
        Error::Other(e) => Text::with(Key::TaskWorktreeNotMade, [("error", format!("{e:#}"))]),
    };
    if !in_progress_in(app, task, chat).await? {
        return Ok(());
    }
    let locale = app.locale_of(owner);
    let said = Text::with(Key::TaskWorktreeNotStarted, [("why", why.render(locale))]).render(locale);
    crate::tasks::add_comment(app, task, Some(bot), &said).await?;
    crate::tasks::settle(app, task, chat, false, "").await?;
    crate::tasks::announce(app, owner, task).await?;
    Ok(())
}

/// Sees to it that `task` has its copy, and gives what its bot is to be told beside.
async fn ready(app: &App, task: &Task, bot: &Bot) -> Res<String> {
    let old = row(app, &task.id).await?;
    if let Some(old) = &old {
        if old.state == WorktreeState::Making {
            undo(app, old).await?;
        } else if old.copy.path.is_dir() {
            // Kept though it was merged, for what it held: the work goes on in it.
            if old.state != WorktreeState::Open {
                leave(app, &task.id).await?;
                set(app, &task.id, WorktreeState::Open, None).await?;
            }
            return Ok(String::new());
        } else if old.state == WorktreeState::Open {
            again(app, old).await?;
            return Ok(String::new());
        } else if old.state == WorktreeState::Removed && branch_there(app, old).await? {
            // The person had only the folder removed. The work on the branch is not merged, so more work goes on from
            // it; a new branch in its place would leave it where no one is shown it.
            again(app, old).await?;
            set(app, &task.id, WorktreeState::Open, None).await?;
            return Ok(String::new());
        }
    }
    let git = Git::new(&app.config.data_dir, None).await?;
    let repo = source(app, &git, bot).await?;
    let branch = copy::free_branch(&git, &repo.root, &format!("openrustbot/task-{}", task.number)).await?;
    let path = empty_folder(app, &task.id).await?;
    sqlx::query(
        "INSERT OR REPLACE INTO task_worktrees (task, root, common, path, sub, branch, base_branch, base, state, at) VALUES (?, ?, ?, ?, '', ?, ?, ?, 'making', ?)",
    )
    .bind(&task.id)
    .bind(repo.root.to_string_lossy().as_ref())
    .bind(repo.common.to_string_lossy().as_ref())
    .bind(path.to_string_lossy().as_ref())
    .bind(&branch)
    .bind(&repo.branch)
    .bind(&repo.head)
    .bind(now_ms())
    .execute(&mut *app.hub.writer().await)
    .await
    .map_err(anyhow::Error::from)?;
    let git = Git::new(&app.config.data_dir, Some(&path)).await?;
    let git_dir = match copy::make(&git, &repo.root, &path, &branch, Some(&repo.head)).await {
        Ok(dir) => dir,
        Err(why) => {
            if let Some(row) = row(app, &task.id).await? {
                undo(app, &row).await?;
            }
            return Err(why);
        }
    };
    // A project folder no commit holds is not in the copy; the work is then at its root.
    let sub = if path.join(&repo.sub).is_dir() { repo.sub.as_str() } else { "" };
    leave(app, &task.id).await?;
    sqlx::query("UPDATE task_worktrees SET state = 'open', git_dir = ?, sub = ? WHERE task = ?")
        .bind(git_dir.to_string_lossy().as_ref())
        .bind(sub)
        .bind(&task.id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(if repo.dirty(&git).await? {
        "\n\nThe person's own checkout has changes that are not committed, so they are not in your copy. If the work needs them, say so in your reply.".to_owned()
    } else {
        String::new()
    })
}

/// Whether the branch is still there: one the project had all of went with its folder.
async fn branch_there(app: &App, old: &Row) -> Res<bool> {
    let git = Git::new(&app.config.data_dir, None).await?;
    Ok(old.copy.root.is_dir() && copy::tip(&git, &old.copy.root, &old.copy.branch).await?.is_some())
}

/// The folder a task's copy is made in, empty.
async fn empty_folder(app: &App, task: &str) -> anyhow::Result<PathBuf> {
    let all = std::path::absolute(app.config.data_dir.join(DIR))?;
    tokio::fs::create_dir_all(&all).await?;
    // As git keeps it: with links followed.
    let path = tokio::fs::canonicalize(&all).await?.join(task);
    tokio::fs::create_dir(&path).await?;
    Ok(path)
}

/// Makes the folder of work that is not merged again, from its branch.
async fn again(app: &App, old: &Row) -> Res<()> {
    let git = Git::new(&app.config.data_dir, None).await?;
    if copy::tip(&git, &old.copy.root, &old.copy.branch).await?.is_none() {
        return refused(Text::with(Key::TaskWorktreeBranchGone, [("branch", old.copy.branch.clone())]));
    }
    copy::forget(&git, &old.copy.root, &old.copy.path).await;
    let path = empty_folder(app, &old.task).await?;
    let git = Git::new(&app.config.data_dir, Some(&path)).await?;
    let git_dir = match copy::make(&git, &old.copy.root, &path, &old.copy.branch, None).await {
        Ok(dir) => dir,
        Err(why) => {
            remove_folder(&path).await?;
            return Err(why);
        }
    };
    sqlx::query("UPDATE task_worktrees SET path = ?, git_dir = ? WHERE task = ?")
        .bind(path.to_string_lossy().as_ref())
        .bind(git_dir.to_string_lossy().as_ref())
        .bind(&old.task)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    leave(app, &old.task).await?;
    Ok(())
}

/// Takes back a copy that was not made whole. No bot was in it, so nothing in it is anyone's work.
async fn undo(app: &App, row: &Row) -> anyhow::Result<()> {
    let git = Git::new(&app.config.data_dir, None).await?;
    remove_folder(&row.copy.path).await?;
    copy::forget(&git, &row.copy.root, &row.copy.path).await;
    copy::drop_branch(&git, &row.copy.root, &row.copy.branch, &row.base).await;
    sqlx::query("DELETE FROM task_worktrees WHERE task = ?").bind(&row.task).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

async fn remove_folder(path: &Path) -> anyhow::Result<()> {
    match tokio::fs::remove_dir_all(path).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => bail!("{} cannot be removed: {e}", path.display()),
        _ => Ok(()),
    }
}

async fn chats_of(app: &App, task: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT id FROM chats WHERE task = ?").bind(task).fetch_all(&app.hub.read).await?)
}

/// Closes the agents of the task's chats: the folder they work in changes. Their sessions are found by that folder, so
/// each chat gets a new one that is told what was said.
async fn leave(app: &App, task: &str) -> anyhow::Result<()> {
    for chat in chats_of(app, task).await? {
        app.runners.close(&chat).await;
        if app.hub.chat(&chat).await?.is_some_and(|c| c.session_started) {
            app.hub.renew_session(&chat).await?;
        }
    }
    Ok(())
}

async fn set(app: &App, task: &str, state: WorktreeState, note: Option<&str>) -> anyhow::Result<()> {
    sqlx::query("UPDATE task_worktrees SET state = ?, note = ? WHERE task = ?").bind(state.as_str()).bind(note).bind(task).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

/// A turn in `chat` ends: what it left changed in its task's copy is committed to the branch. What keeps that from
/// being done is shown with the task.
pub(crate) async fn turn_ended(app: &App, chat: &str) {
    if let Err(e) = commit_turn(app, chat).await {
        tracing::error!(chat, "cannot commit what a turn changed in its task's copy: {e:#}");
    }
}

async fn commit_turn(app: &App, chat: &str) -> anyhow::Result<()> {
    let Some(chat) = app.hub.chat(chat).await? else { return Ok(()) };
    if !chat.of_owner() || !chat.worktree.as_ref().is_some_and(|w| w.open) {
        return Ok(());
    }
    let found: Option<(String, String)> = sqlx::query_as("SELECT t.owner, t.id FROM tasks t JOIN chats c ON c.task = t.id WHERE c.id = ?").bind(&chat.id).fetch_optional(&app.hub.read).await?;
    let Some((owner, task)) = found else { return Ok(()) };
    let Some(row) = row(app, &task).await?.filter(|r| r.copy.path.is_dir()) else { return Ok(()) };
    let git = Git::new(&app.config.data_dir, Some(&row.copy.path)).await?;
    let note = match copy::seal(&git, &row.copy, &message(app, &task).await?).await {
        Ok(()) => None,
        Err(Error::Refused(why)) => Some(why.render(app.locale_of(&owner))),
        Err(Error::Other(e)) => Some(Text::with(Key::TaskWorktreeNotCommitted, [("error", format!("{e:#}"))]).render(app.locale_of(&owner))),
    };
    if note != row.note {
        set(app, &task, WorktreeState::Open, note.as_deref()).await?;
        crate::tasks::announce(app, &owner, &task).await?;
    }
    Ok(())
}

/// What the work of a task deleted since is called.
const NAMELESS: &str = "Work on a deleted task";

fn named(number: i64, title: &str) -> String {
    format!("Task #{number}: {title}")
}

/// What a commit of the task's work is called.
async fn message(app: &App, task: &str) -> anyhow::Result<String> {
    let found: Option<(i64, String)> = sqlx::query_as("SELECT number, title FROM tasks WHERE id = ?").bind(task).fetch_optional(&app.hub.read).await?;
    Ok(found.map_or_else(|| NAMELESS.to_owned(), |(number, title)| named(number, &title)))
}

/// Why nothing is to be done with the task's copy now: its bot works in it, or its checks run there.
async fn at_work(app: &App, task: &Task) -> anyhow::Result<bool> {
    if task.status == TaskStatus::InProgress {
        return Ok(true);
    }
    for chat in chats_of(app, &task.id).await? {
        if crate::task_checks::runs_in(&chat) || app.hub.running_turn(&chat).await.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What the task's work changed, for the person to read before they merge it.
async fn changes(app: &App, owner: &str, task: &Task) -> Res<TaskChanges> {
    let Some(row) = row(app, &task.id).await?.filter(|r| r.state != WorktreeState::Making) else { return refused(Key::TaskWorktreeNone) };
    if !row.copy.root.is_dir() {
        return refused(Key::TaskChecksFolderGone);
    }
    let folder = row.copy.path.is_dir();
    let git = Git::new(&app.config.data_dir, folder.then_some(row.copy.path.as_path())).await?;
    let found = match (row.state, &row.merge_commit) {
        (WorktreeState::Merged, Some(merge)) => copy::merged(&git, &row.copy.root, merge).await?,
        (WorktreeState::Merged, None) => return refused(Key::TaskWorktreeNothing),
        _ => copy::changes(&git, &row.copy).await?,
    };
    let why_not = if row.state == WorktreeState::Merged {
        None
    } else if at_work(app, task).await? {
        Some(Key::TaskChecksAtWork)
    } else {
        found.files.is_empty().then_some(Key::TaskWorktreeNothing)
    };
    // A copy that cannot be looked at says why in its note.
    let uncommitted = if folder { copy::uncommitted(&git, &row.copy).await.unwrap_or_default() } else { 0 };
    Ok(TaskChanges {
        worktree: row.shown(),
        commit: found.commit,
        files: found.files,
        diff: found.diff,
        cut: found.cut,
        uncommitted: uncommitted.try_into().unwrap_or(u32::MAX),
        why_not: why_not.map(|k| Text::from(k).render(app.locale_of(owner))),
    })
}

/// Keeps what stood in the way with the task, so it is still told when the answer to the press is gone.
async fn noted<T>(app: &App, owner: &str, row: &Row, done: Res<T>) -> Res<T> {
    if let Err(Error::Refused(why)) = &done {
        set(app, &row.task, row.state, Some(&why.render(app.locale_of(owner)))).await?;
        crate::tasks::announce(app, owner, &row.task).await?;
    }
    done
}

/// Merges the task's work as the person saw it, at `commit`, and closes the task as done.
async fn merge(app: &App, owner: &str, task: &Task, commit: &str) -> Res<()> {
    {
        let _held = ONE_AT_A_TIME.lock().await;
        let Some(row) = row(app, &task.id).await?.filter(|r| matches!(r.state, WorktreeState::Open | WorktreeState::Removed)) else { return refused(Key::TaskWorktreeNone) };
        if at_work(app, task).await? {
            return refused(Key::TaskChecksAtWork);
        }
        let merged = async {
            if !row.copy.root.is_dir() {
                return refused(Key::TaskChecksFolderGone);
            }
            // The project is one place: nothing is checked or begun there while its files change.
            let project = crate::task_checks::folders::line_up(&row.copy.root);
            if !project.is_free(app, "").await {
                return refused(Key::TaskWorktreeProjectBusy);
            }
            // Its folder may have been removed before; the branch is all a merge needs.
            let git = Git::new(&app.config.data_dir, row.copy.path.is_dir().then_some(row.copy.path.as_path())).await?;
            copy::merge(&git, &row.copy, commit, &format!("Merge {}", message(app, &task.id).await?)).await
        };
        let merged = noted(app, owner, &row, merged.await).await?;
        sqlx::query("UPDATE task_worktrees SET state = 'merged', merge_commit = ?, note = NULL WHERE task = ?").bind(&merged).bind(&task.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
        leave(app, &task.id).await?;
        let row = Row { state: WorktreeState::Merged, merge_commit: merged, note: None, ..row };
        // The merge is done whatever comes of the folder.
        if let Err(e) = noted(app, owner, &row, clear(app, &row).await).await {
            tracing::warn!(task = task.id, "the folder of a merged task stays: {e}");
        }
    }
    let done = protocol::EditTask { status: Some(TaskStatus::Done), ..Default::default() };
    crate::tasks::edit(app, owner, &task.id, &done, true).await?;
    Ok(())
}

/// Removes the task's folder on the person's word, with everything in it on the branch first. The branch stays unless
/// the project has all of it.
async fn remove(app: &App, owner: &str, task: &Task) -> Res<()> {
    let _held = ONE_AT_A_TIME.lock().await;
    let Some(row) = row(app, &task.id).await?.filter(|r| r.state != WorktreeState::Making) else { return refused(Key::TaskWorktreeNone) };
    if at_work(app, task).await? {
        return refused(Key::TaskChecksAtWork);
    }
    for chat in chats_of(app, &task.id).await? {
        app.runners.close(&chat).await;
    }
    noted(app, owner, &row, put_away(app, &row, &message(app, &row.task).await?).await).await?;
    if row.state == WorktreeState::Open {
        set(app, &task.id, WorktreeState::Removed, None).await?;
        leave(app, &task.id).await?;
    } else {
        set(app, &task.id, row.state, None).await?;
    }
    crate::tasks::announce(app, owner, &task.id).await?;
    Ok(())
}

/// Commits what is left in the folder and clears it away.
async fn put_away(app: &App, row: &Row, message: &str) -> Res<()> {
    if row.copy.path.is_dir() {
        let git = Git::new(&app.config.data_dir, Some(&row.copy.path)).await?;
        copy::seal(&git, &row.copy, message).await?;
    }
    clear(app, row).await
}

/// Removes the folder when git holds all that is in it, and the branch when the project does.
async fn clear(app: &App, row: &Row) -> Res<()> {
    let (copy, there) = (&row.copy, row.copy.path.is_dir());
    let git = Git::new(&app.config.data_dir, there.then_some(copy.path.as_path())).await?;
    if there {
        copy::nothing_lost(&git, copy).await?;
        remove_folder(&copy.path).await?;
        // What a rewind would put back in it has no place to go to any more.
        remove_folder(&crate::turn_files::repo_of(app, &copy.path)).await?;
    }
    if !copy.root.is_dir() {
        return Ok(());
    }
    copy::forget(&git, &copy.root, &copy.path).await;
    if let Some(tip) = copy::tip(&git, &copy.root, &copy.branch).await?
        && copy::contained(&git, &copy.root, &tip).await?
    {
        copy::drop_branch(&git, &copy.root, &copy.branch, &tip).await;
    }
    Ok(())
}

/// The task is deleted: its folder goes, with the work that was not merged left on its branch. Done on the side, as a
/// large folder takes a while; one that cannot go stays and is tried again when the server starts.
pub(crate) fn task_deleted(app: &App, task: &Task) {
    let (Some(app), message, task) = (app.runners.app(), named(task.number.into(), &task.title), task.id.clone()) else { return };
    tokio::spawn(async move {
        if let Err(e) = let_go(&app, &task, &message).await {
            tracing::warn!(task, "the folder of a deleted task stays: {e:#}");
        }
    });
}

async fn let_go(app: &App, task: &str, message: &str) -> anyhow::Result<()> {
    let _held = ONE_AT_A_TIME.lock().await;
    let Some(row) = row(app, task).await? else { return Ok(()) };
    if row.state == WorktreeState::Making {
        return undo(app, &row).await;
    }
    put_away(app, &row, message).await.map_err(|e| anyhow::anyhow!("{}: {e}", row.copy.path.display()))?;
    sqlx::query("DELETE FROM task_worktrees WHERE task = ?").bind(task).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

/// After the server stopped: a bot whose copy was being made did not start, which the person is told, and the folders
/// of tasks deleted since are cleared away.
pub(crate) async fn resume(app: Arc<App>) {
    if let Err(e) = resumed(&app).await {
        tracing::error!("cannot go on with the tasks' copies of their projects: {e:#}");
    }
}

async fn resumed(app: &App) -> anyhow::Result<()> {
    {
        // Copies are made while this is held, so one that is being made now belongs to the server that stopped.
        let _held = ONE_AT_A_TIME.lock().await;
        type Cut = (String, String, Option<String>, Option<String>);
        let cut: Vec<Cut> =
            sqlx::query_as("SELECT t.id, t.owner, t.bot, t.chat FROM task_worktrees w JOIN tasks t ON t.id = w.task WHERE w.state = 'making'").fetch_all(&app.hub.read).await?;
        for (task, owner, bot, chat) in cut {
            if let Some(row) = row(app, &task).await? {
                // Kept when its folder cannot go, and tried again when the bot starts on the task.
                if let Err(e) = undo(app, &row).await {
                    tracing::warn!(task, "a copy of a project that was not made whole stays: {e:#}");
                }
            }
            if let (Some(bot), Some(chat)) = (bot, chat) {
                not_started(app, &owner, &task, &bot, &chat, Error::Refused(Key::TaskWorktreeServerStopped.into())).await?;
            }
        }
    }
    let gone: Vec<String> = sqlx::query_scalar("SELECT task FROM task_worktrees WHERE task NOT IN (SELECT id FROM tasks)").fetch_all(&app.hub.read).await?;
    for task in gone {
        if let Err(e) = let_go(app, &task, NAMELESS).await {
            tracing::warn!(task, "the folder of a deleted task stays: {e:#}");
        }
    }
    Ok(())
}

/// Refuses a bot that would close a task whose work is not merged: what waits for it would start without that work.
pub(crate) async fn hold(app: &App, task: &Task, to: Option<TaskStatus>) -> anyhow::Result<()> {
    if to == Some(TaskStatus::Done) && task.status != TaskStatus::Done && row(app, &task.id).await?.is_some_and(|r| r.state == WorktreeState::Open) {
        bail!("The work on task #{} is on a branch of its own that the person has not merged yet, and merging it closes the task. Leave it in review.", task.number);
    }
    Ok(())
}
