//! A bot set to it works on each task in a copy of the project of its own, on a branch of its own: two tasks do not
//! meet in one folder, the checks run where the work is, and the person's own checkout changes only when they merge
//! what they saw. Whatever keeps that from being done leaves the work where it is and is told.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

mod common;

use common::*;
use protocol::{BotTaskWorktrees, Task, TaskChanges, TaskCheckRuns, TaskStatus, Tasks, WorktreeState};
use serde_json::{Value, json};
use sha2::Digest;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ADA: &str = "Bearer d-ada.ada-secret";

/// A member of the server who does not run it.
async fn ada(s: &Server, data: &Path) {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)").bind(hash).execute(&mut conn).await.unwrap();
}

async fn call(s: &Server, method: &str, path: &str, body: Option<Value>) -> (u16, String) {
    s.http(method, path, body.map(|b| b.to_string()).as_deref(), &[]).await
}

async fn done(s: &Server, method: &str, path: &str, body: Option<Value>) -> String {
    let (status, body) = call(s, method, path, body).await;
    assert!((200..300).contains(&status), "{method} {path}: {status} {body}");
    body
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A project with one commit, and the bot's folder in it a part of the repository.
fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    std::fs::create_dir(root.join("web")).unwrap();
    std::fs::write(root.join("web/page"), "one\n").unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "start"]);
    (dir, root)
}

async fn bot_in(s: &Server, folder: &Path) -> String {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    done(s, "PATCH", &format!("/api/bots/{bot}"), Some(json!({ "projectDir": folder.display().to_string() }))).await;
    bot
}

async fn apart(s: &Server, bot: &str) {
    let page: BotTaskWorktrees = serde_json::from_str(&done(s, "PUT", &format!("/api/bots/{bot}/task-worktrees"), Some(json!({ "on": true }))).await).unwrap();
    assert!(page.on && page.why_not.is_none(), "{page:?}");
}

async fn give(s: &Server, bot: &str, title: &str) -> Task {
    serde_json::from_str(&done(s, "POST", "/api/tasks", Some(json!({ "title": title, "bot": bot }))).await).unwrap()
}

async fn task(s: &Server, id: &str) -> Task {
    serde_json::from_str::<Tasks>(&done(s, "GET", "/api/tasks", None).await).unwrap().tasks.into_iter().find(|t| t.id == id).unwrap()
}

async fn settled(s: &Server, id: &str) -> Task {
    let mut last = None;
    for _ in 0..1000 {
        let t = task(s, id).await;
        if t.status != TaskStatus::InProgress {
            return t;
        }
        last = Some(t);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never settled: {last:?}");
}

async fn comes(what: &str, so: impl Fn() -> bool) {
    for _ in 0..500 {
        if so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never {what}");
}

/// Changes a file in the task's copy, as its bot would, and has the bot end a turn on it.
async fn works(s: &Server, t: &Task, copy: &Path, file: &str, text: &str) -> Task {
    std::fs::write(copy.join(file), text).unwrap();
    done(s, "POST", &format!("/api/tasks/{}/comments", t.id), Some(json!({ "text": "devam" }))).await;
    settled(s, &t.id).await
}

async fn changes(s: &Server, t: &Task) -> TaskChanges {
    serde_json::from_str(&done(s, "GET", &format!("/api/tasks/{}/worktree", t.id), None).await).unwrap()
}

async fn merge(s: &Server, t: &Task, commit: &str) -> (u16, String) {
    call(s, "POST", &format!("/api/tasks/{}/worktree/merge", t.id), Some(json!({ "commit": commit }))).await
}

/// Where the agent of the task's chat works.
async fn place(s: &Server, t: &Task) -> PathBuf {
    let chat = s.app.hub.chat(t.chat.as_deref().unwrap()).await.unwrap().unwrap();
    server::project_dir::place(&s.app.config.data_dir, &chat).workdir
}

#[tokio::test]
async fn two_tasks_of_one_project_are_worked_on_checked_and_merged_apart() {
    let dir = tempfile::tempdir().unwrap();
    let (_kept, root) = project();
    let s = Server::start(dir.path()).await;
    let bot = bot_in(&s, &root.join("web")).await;
    apart(&s, &bot).await;
    let rule = json!({ "checks": [{ "command": "pwd; git rev-parse --abbrev-ref HEAD; cat page; echo left[$(git status --porcelain)]; git log -1 --format=%s", "seconds": 20 }], "totalSeconds": 60, "fixes": 0 });
    done(&s, "PUT", &format!("/api/bots/{bot}/checks"), Some(rule)).await;

    let (one, two) = (give(&s, &bot, "Bir").await, give(&s, &bot, "İki").await);
    let (one, two) = (settled(&s, &one.id).await, settled(&s, &two.id).await);
    let copies = dir.path().canonicalize().unwrap().join("worktrees");
    for t in [&one, &two] {
        assert_eq!(t.status, TaskStatus::InReview, "{t:?}");
        let (w, copy) = (t.worktree.as_ref().unwrap(), copies.join(&t.id));
        assert_eq!((w.state, w.branch.clone(), w.base_branch.as_str(), w.folder), (WorktreeState::Open, format!("openrustbot/task-{}", t.number), "main", true));
        assert_eq!(place(&s, t).await, copy.join("web"), "a project that is a part of its repository is that part of the copy");
    }

    works(&s, &one, &copies.join(&one.id), "web/page", "from one\n").await;
    works(&s, &two, &copies.join(&two.id), "web/page", "from two\n").await;
    for (t, text) in [(&one, "from one"), (&two, "from two")] {
        let runs: TaskCheckRuns = serde_json::from_str(&done(&s, "GET", &format!("/api/tasks/{}/checks", t.id), None).await).unwrap();
        let said = &runs.runs[0].results[0].output;
        assert!(said.contains(&format!("{}/web", t.id)) && said.contains(&format!("openrustbot/task-{}", t.number)) && said.contains(text), "checked where it was worked on: {said}");
        assert!(said.contains("left[]") && said.contains(&format!("Task #{}: ", t.number)), "what is checked is on the branch already: {said}");
    }
    assert_eq!(std::fs::read_to_string(root.join("web/page")).unwrap(), "one\n", "the person's own folder is as it was");
    assert_eq!(git(&root, &["status", "--porcelain"]), "");

    let (first, second) = (changes(&s, &one).await, changes(&s, &two).await);
    assert_eq!((first.files[0].path.as_str(), first.why_not.clone(), first.uncommitted), ("web/page", None, 0));
    assert!(first.diff.contains("+from one"), "{}", first.diff);
    assert_eq!(merge(&s, &one, &second.commit).await.0, 400, "only what was shown is merged");
    let (status, body) = merge(&s, &one, &first.commit).await;
    assert_eq!(status, 200, "{body}");
    let merged: Task = serde_json::from_str(&body).unwrap();
    let w = merged.worktree.clone().unwrap();
    assert_eq!((merged.status, w.state, w.folder, w.note), (TaskStatus::Done, WorktreeState::Merged, false, None));
    assert_eq!(std::fs::read_to_string(root.join("web/page")).unwrap(), "from one\n");
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), format!("Merge Task #{}: Bir", one.number));
    assert_eq!(git(&root, &["branch", "--list", "openrustbot/task-1"]), "", "what is merged needs no branch");
    assert!(changes(&s, &one).await.diff.contains("+from one"), "what was merged can still be read");
    assert_ne!(place(&s, &merged).await, root.join("web"), "words written there later do not reach the person's folder");

    // The same place changed twice: the work stays on its branch and the reason with the task.
    let (status, body) = merge(&s, &two, &second.commit).await;
    assert!(status == 400 && body.contains("web/page"), "{status} {body}");
    let stuck = task(&s, &two.id).await;
    assert!(stuck.status == TaskStatus::InReview && stuck.worktree.as_ref().unwrap().note.as_ref().unwrap().contains("web/page"), "{stuck:?}");
    assert_eq!((std::fs::read_to_string(root.join("web/page")).unwrap().as_str(), git(&root, &["status", "--porcelain"]).as_str()), ("from one\n", ""));

    // Left in the folder since, it goes to the branch before the folder does.
    std::fs::write(copies.join(&two.id).join("left"), "left\n").unwrap();
    assert_eq!(changes(&s, &two).await.uncommitted, 1);
    done(&s, "DELETE", &format!("/api/tasks/{}/worktree", two.id), None).await;
    assert!(!copies.join(&two.id).exists());
    assert_eq!(git(&root, &["show", "openrustbot/task-2:left"]), "left");
    assert_eq!(task(&s, &two.id).await.worktree.unwrap().state, WorktreeState::Removed);

    // More work on it goes on from that branch.
    done(&s, "POST", &format!("/api/tasks/{}/comments", two.id), Some(json!({ "text": "devam" }))).await;
    let more = settled(&s, &two.id).await;
    let w = more.worktree.as_ref().unwrap();
    assert_eq!((w.state, w.branch.as_str(), w.folder), (WorktreeState::Open, "openrustbot/task-2", true));
    assert_eq!(std::fs::read_to_string(copies.join(&two.id).join("left")).unwrap(), "left\n");

    // Opened again, a merged task starts from what the project is now.
    done(&s, "PATCH", &format!("/api/tasks/{}", one.id), Some(json!({ "status": "in_progress" }))).await;
    let again = settled(&s, &one.id).await;
    assert_eq!((again.status, again.worktree.as_ref().unwrap().state), (TaskStatus::InReview, WorktreeState::Open));
    assert_eq!(std::fs::read_to_string(place(&s, &again).await.join("page")).unwrap(), "from one\n");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_closes_no_task_of_its_own_branch_and_a_project_with_changes_is_not_merged_into() {
    let dir = tempfile::tempdir().unwrap();
    let (_kept, root) = project();
    let s = Server::start(dir.path()).await;
    let bot = bot_in(&s, &root).await;
    apart(&s, &bot).await;
    let t = give(&s, &bot, "İş").await;
    let t = settled(&s, &t.id).await;
    let copy = place(&s, &t).await;
    works(&s, &t, &copy, "new", "new\n").await;

    let caller = server::mcp::Caller { bot: bot.clone(), chat: t.chat.clone().unwrap(), person: s.app.owner.id.clone() };
    let refused = server::tools::call(&s.app, &caller, "task_update", json!({ "task": "#1", "status": "done" })).await.unwrap_err().to_string();
    assert!(refused.contains("not merged"), "{refused}");

    std::fs::write(root.join("web/page"), "the person's\n").unwrap();
    let seen = changes(&s, &t).await;
    assert_eq!(merge(&s, &t, &seen.commit).await.0, 400);
    assert!(!root.join("new").exists() && std::fs::read_to_string(root.join("web/page")).unwrap() == "the person's\n");
    git(&root, &["commit", "-qam", "theirs"]);
    let (status, body) = merge(&s, &t, &seen.commit).await;
    assert_eq!(status, 200, "{body}");
    assert!(root.join("new").exists() && std::fs::read_to_string(root.join("web/page")).unwrap() == "the person's\n");

    // Its folder removed first, what is on the branch can still be read and merged.
    let t = give(&s, &bot, "Klasörsüz").await;
    let t = settled(&s, &t.id).await;
    let copy = place(&s, &t).await;
    works(&s, &t, &copy, "later", "later\n").await;
    done(&s, "DELETE", &format!("/api/tasks/{}/worktree", t.id), None).await;
    assert!(!copy.exists());
    let (status, body) = merge(&s, &t, &changes(&s, &t).await.commit).await;
    assert!(status == 200 && root.join("later").exists(), "{status} {body}");

    // Deleted with its task, the folder goes and what was not merged stays on its branch.
    let t = give(&s, &bot, "Silinecek").await;
    let t = settled(&s, &t.id).await;
    let copy = place(&s, &t).await;
    std::fs::write(copy.join("kept"), "kept\n").unwrap();
    done(&s, "DELETE", &format!("/api/tasks/{}", t.id), None).await;
    comes("cleared away", || !copy.exists()).await;
    assert_eq!(git(&root, &["show", "openrustbot/task-3:kept"]), "kept");
    s.shutdown().await;
}

#[tokio::test]
async fn it_is_off_until_turned_on_for_a_git_project_and_a_copy_that_cannot_be_made_stops_the_task() {
    let dir = tempfile::tempdir().unwrap();
    let (kept, root) = project();
    let s = Server::start(dir.path()).await;
    let plain = tempfile::tempdir().unwrap();
    let bot = bot_in(&s, plain.path()).await;
    let path = format!("/api/bots/{bot}/task-worktrees");
    let page: BotTaskWorktrees = serde_json::from_str(&done(&s, "GET", &path, None).await).unwrap();
    assert!(!page.on && page.why_not.is_some(), "{page:?}");
    assert_eq!(call(&s, "PUT", &path, Some(json!({ "on": true }))).await.0, 400);

    done(&s, "PATCH", &format!("/api/bots/{bot}"), Some(json!({ "projectDir": root.display().to_string() }))).await;
    let before = give(&s, &bot, "Önce").await;
    let before = settled(&s, &before.id).await;
    assert!(before.worktree.is_none() && place(&s, &before).await == root);
    assert_eq!(call(&s, "GET", &format!("/api/tasks/{}/worktree", before.id), None).await.0, 400);

    apart(&s, &bot).await;
    done(&s, "POST", &format!("/api/tasks/{}/comments", before.id), Some(json!({ "text": "devam" }))).await;
    assert!(settled(&s, &before.id).await.worktree.is_none(), "what was begun in the project goes on there");

    std::fs::remove_dir_all(root.join(".git")).unwrap();
    let t = give(&s, &bot, "Sonra").await;
    let stuck = settled(&s, &t.id).await;
    assert!(stuck.status == TaskStatus::Blocked && stuck.worktree.is_none(), "{stuck:?}");
    assert!(stuck.comments.last().unwrap().text.contains("git"), "{:?}", stuck.comments);
    drop(kept);
    s.shutdown().await;
}

#[tokio::test]
async fn a_copy_the_server_stopped_at_is_taken_back_and_the_task_waits_for_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let (_kept, root) = project();
    let s = Server::start(dir.path()).await;
    let bot = bot_in(&s, &root).await;
    let t = give(&s, &bot, "Yarım").await;
    settled(&s, &t.id).await;
    s.shutdown().await;

    // As it is left when the server ends while git writes the files.
    let half = dir.path().canonicalize().unwrap().join("worktrees").join(&t.id);
    std::fs::create_dir_all(half.parent().unwrap()).unwrap();
    git(&root, &["worktree", "add", "-q", "-b", "openrustbot/task-1", half.to_str().unwrap()]);
    let base = git(&root, &["rev-parse", "HEAD"]);
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE tasks SET status = 'in_progress' WHERE id = ?").bind(&t.id).execute(&mut conn).await.unwrap();
    sqlx::query("INSERT INTO task_worktrees (task, root, common, path, branch, base_branch, base, state, at) VALUES (?, ?, ?, ?, 'openrustbot/task-1', 'main', ?, 'making', 1)")
        .bind(&t.id)
        .bind(root.to_str().unwrap())
        .bind(root.join(".git").to_str().unwrap())
        .bind(half.to_str().unwrap())
        .bind(&base)
        .execute(&mut conn)
        .await
        .unwrap();
    sqlx::Connection::close(conn).await.unwrap();

    let s = Server::start(dir.path()).await;
    let stuck = settled(&s, &t.id).await;
    assert!(stuck.status == TaskStatus::Blocked && stuck.worktree.is_none(), "{stuck:?}");
    assert!(stuck.comments.iter().any(|c| c.text.contains("sunucu durdu") || c.text.contains("server stopped")), "{:?}", stuck.comments);
    assert!(!half.exists());
    assert_eq!(git(&root, &["branch", "--list", "openrustbot/*"]), "");
    s.shutdown().await;
}

#[tokio::test]
async fn one_who_does_not_run_the_server_reaches_none_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    ada(&s, dir.path()).await;
    let own = s.app.hub.create_bot("p-ada", &protocol::CreateBot { name: "Ada'nın".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    let (status, body) = s.http("POST", "/api/tasks", Some(&json!({ "title": "Onun" }).to_string()), &[("Authorization", ADA)]).await;
    assert!((200..300).contains(&status), "{body}");
    let hers: Task = serde_json::from_str(&body).unwrap();
    let (setting, work) = (format!("/api/bots/{own}/task-worktrees"), format!("/api/tasks/{}/worktree", hers.id));
    let merge = format!("{work}/merge");
    for (method, path, body) in [("GET", &setting, None), ("PUT", &setting, Some(r#"{"on":true}"#)), ("GET", &work, None), ("DELETE", &work, None), ("POST", &merge, Some(r#"{"commit":"x"}"#))] {
        let (status, said) = s.http(method, path, body, &[("Authorization", ADA)]).await;
        assert_eq!(status, 403, "{method} {path}: {said}");
    }
    s.shutdown().await;
}
