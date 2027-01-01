//! What is done to a repository for a task: making its copy, putting the work on its branch, showing what changed,
//! merging it and clearing the copy away. Nothing here knows of tasks or the database.
//!
//! A copy is removed only when git itself holds everything in it: a file not committed, a git operation left half
//! way, a repository inside it, or an answer that did not come, and the folder stays. Files git is told to ignore
//! (build output, installed packages) go with it.

use super::git::{At, Git, args};
use crate::notes::Error;
use i18n::{Key, Text};
use protocol::ChangedFile;
use std::path::{Path, PathBuf};

/// The most of a diff that is shown.
const DIFF_MAX: usize = 400 * 1024;
/// How many names are tried for a branch before giving up.
const NAMES: u32 = 100;
/// What git leaves beside a checkout while an operation in it is half done.
const HALF_DONE: [&str; 8] = ["index.lock", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "BISECT_LOG", "rebase-merge", "rebase-apply", "sequencer"];

type Res<T> = Result<T, Error>;

fn refused<T>(why: impl Into<Text>) -> Res<T> {
    Err(Error::Refused(why.into()))
}

/// A project's repository as it is now.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Repo {
    pub root: PathBuf,
    pub common: PathBuf,
    /// Where in it the project folder is.
    pub sub: String,
    pub branch: String,
    pub head: String,
}

/// A task's copy.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Copy {
    pub root: PathBuf,
    pub common: PathBuf,
    pub path: PathBuf,
    pub git_dir: PathBuf,
    pub branch: String,
    pub base_branch: String,
}

impl Copy {
    fn here(&self) -> At<'_> {
        At::Copy { path: &self.path, git_dir: &self.git_dir }
    }

    fn reference(&self) -> String {
        format!("refs/heads/{}", self.branch)
    }
}

impl Repo {
    /// The repository `project` is in, which has a commit to start from and is on a branch to merge into.
    pub async fn of(git: &Git, project: &Path) -> Res<Repo> {
        let at = At::Folder(project);
        let found = git.run(at, &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir", "--show-prefix"]).await?;
        let text = found.text();
        let mut lines = text.lines();
        let (Some(0), Some(root), Some(common)) = (found.code, lines.next(), lines.next()) else { return refused(Key::TaskWorktreeNotGit) };
        let sub = lines.next().unwrap_or_default().trim_end_matches('/').to_owned();
        let head = git.run(at, &["rev-parse", "--verify", "-q", "HEAD^{commit}"]).await?;
        if head.code != Some(0) {
            return refused(Key::TaskWorktreeNoCommit);
        }
        let branch = git.run(at, &["symbolic-ref", "-q", "--short", "HEAD"]).await?;
        if branch.code != Some(0) {
            return refused(Key::TaskWorktreeNoBranch);
        }
        Ok(Repo { root: root.into(), common: common.into(), sub, branch: branch.text(), head: head.text() })
    }

    /// Whether files git knows are changed there and not committed.
    pub async fn dirty(&self, git: &Git) -> anyhow::Result<bool> {
        Ok(!git.ask(At::Folder(&self.root), &["status", "--porcelain", "-z", "--untracked-files=no"]).await?.is_empty())
    }
}

/// A name for a new branch that no branch there has: `wanted`, or that with a number after it.
pub(super) async fn free_branch(git: &Git, root: &Path, wanted: &str) -> Res<String> {
    for n in 1..=NAMES {
        let name = if n == 1 { wanted.to_owned() } else { format!("{wanted}-{n}") };
        let found = git.run(At::Folder(root), &["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")]).await?;
        match found.code {
            Some(0) => {}
            Some(1) => return Ok(name),
            _ => return Err(Error::Other(anyhow::anyhow!("{}", found.why()))),
        }
    }
    Err(Error::Other(anyhow::anyhow!("every name like {wanted} is taken")))
}

/// Makes the copy at `path`, an empty folder, on the new branch `branch` from `base`, or on `branch` as it is when
/// `base` is none. Gives what git keeps of it in the repository.
pub(super) async fn make(git: &Git, root: &Path, path: &Path, branch: &str, base: Option<&str>) -> Res<PathBuf> {
    let mut words = match base {
        Some(_) => args(&["worktree", "add", "-q", "--no-track", "-b", branch], path),
        None => args(&["worktree", "add", "-q"], path),
    };
    words.push(base.unwrap_or(branch).into());
    let made = git.write(At::Folder(root), &words).await?;
    if made.code != Some(0) {
        return refused(Text::with(Key::TaskWorktreeNotMade, [("error", made.why())]));
    }
    Ok(git.ask(At::Folder(path), &["rev-parse", "--absolute-git-dir"]).await?.into())
}

/// Lets git forget a copy whose folder is gone or never came to be. What it does not know of is as good as forgotten.
pub(super) async fn forget(git: &Git, root: &Path, path: &Path) {
    match git.run(At::Folder(root), &args(&["worktree", "remove", "--force"], path)).await {
        Ok(out) if out.code == Some(0) => {}
        Ok(out) => tracing::debug!(path = %path.display(), "git did not forget a task's folder: {}", out.why()),
        Err(e) => tracing::warn!(path = %path.display(), "git did not forget a task's folder: {e:#}"),
    }
}

/// Deletes a branch that is at `at`, and only there: one with anything more on it stays.
pub(super) async fn drop_branch(git: &Git, root: &Path, branch: &str, at: &str) -> bool {
    matches!(git.run(At::Folder(root), &["update-ref", "-d", &format!("refs/heads/{branch}"), at]).await, Ok(out) if out.code == Some(0))
}

/// The commit `branch` is at; none when there is no such branch.
pub(super) async fn tip(git: &Git, root: &Path, branch: &str) -> Res<Option<String>> {
    let out = git.run(At::Folder(root), &["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}^{{commit}}")]).await?;
    Ok((out.code == Some(0)).then(|| out.text()))
}

/// Whether everything on `commit` is in what the project's checkout is at.
pub(super) async fn contained(git: &Git, root: &Path, commit: &str) -> anyhow::Result<bool> {
    let out = git.run(At::Folder(root), &["merge-base", "--is-ancestor", commit, "HEAD"]).await?;
    match out.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => anyhow::bail!("{}", out.why()),
    }
}

fn half_done(git_dir: &Path) -> bool {
    // A link or something that cannot be looked at counts as there.
    HALF_DONE.iter().any(|name| !matches!(std::fs::symlink_metadata(git_dir.join(name)), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
}

/// Refuses a copy that is not simply on its own branch.
async fn on_its_branch(git: &Git, copy: &Copy) -> Res<()> {
    let head = git.run(copy.here(), &["symbolic-ref", "-q", "HEAD"]).await?;
    if head.code != Some(0) || head.text() != copy.reference() {
        return refused(Text::with(Key::TaskWorktreeLeftBranch, [("branch", copy.branch.clone())]));
    }
    if half_done(&copy.git_dir) {
        return refused(Key::TaskWorktreeHalfDone);
    }
    Ok(())
}

/// Commits what is changed in the copy to its branch.
pub(super) async fn seal(git: &Git, copy: &Copy, message: &str) -> Res<()> {
    on_its_branch(git, copy).await?;
    let failed = |why: String| refused(Text::with(Key::TaskWorktreeNotCommitted, [("error", why)]));
    let added = git.write(copy.here(), &["add", "-A", "--", "."]).await?;
    if added.code != Some(0) {
        return failed(added.why());
    }
    let changed = git.run(copy.here(), &["diff", "--cached", "--quiet", "--no-ext-diff", "--no-textconv"]).await?;
    match changed.code {
        Some(0) => return Ok(()),
        Some(1) => {}
        _ => return failed(changed.why()),
    }
    let done = git.write(copy.here(), &["commit", "-q", "--no-verify", "--no-gpg-sign", "-m", message]).await?;
    if done.code != Some(0) {
        return failed(done.why());
    }
    Ok(())
}

/// How many files in the copy are not on its branch.
pub(super) async fn uncommitted(git: &Git, copy: &Copy) -> anyhow::Result<usize> {
    let status = git.ask(copy.here(), &["status", "--porcelain", "-z", "--no-renames", "--untracked-files=normal"]).await?;
    Ok(status.split('\0').filter(|l| !l.is_empty()).count())
}

/// Whether the copy holds the files of a repository inside it, of which its branch has only the name.
async fn holds_another(git: &Git, copy: &Copy) -> anyhow::Result<bool> {
    let files = git.ask(copy.here(), &["ls-files", "-s", "-z"]).await?;
    Ok(files.split('\0').filter(|l| l.starts_with("160000 ")).filter_map(|l| l.split_once('\t')).any(|(_, path)| std::fs::read_dir(copy.path.join(path)).is_ok_and(|mut d| d.next().is_some())))
}

/// Refuses a copy that holds something git does not.
pub(super) async fn nothing_lost(git: &Git, copy: &Copy) -> Res<()> {
    on_its_branch(git, copy).await?;
    match uncommitted(git, copy).await? {
        0 => {}
        n => return refused(Text::with(Key::TaskWorktreeUnsaved, [("count", n.to_string())])),
    }
    if holds_another(git, copy).await? {
        return refused(Key::TaskWorktreeHoldsAnother);
    }
    Ok(())
}

pub(super) struct Changes {
    pub commit: String,
    pub files: Vec<ChangedFile>,
    pub diff: String,
    pub cut: bool,
}

/// What `commit` has that `base` has not, from where the two parted.
async fn between(git: &Git, root: &Path, base: &str, commit: &str) -> Res<Changes> {
    let at = At::Folder(root);
    let from = git.ask(at, &["merge-base", base, commit]).await?;
    let diff = |how: &'static [&'static str]| ["diff", "--no-color", "--no-ext-diff", "--no-textconv", "-M"].into_iter().chain(how.iter().copied()).chain([from.as_str(), commit, "--"]).collect::<Vec<_>>();
    let files = listed(&git.ask(at, &diff(&["--numstat", "-z"])).await?);
    let out = git.read(at, &diff(&["--patch", "--src-prefix=a/", "--dst-prefix=b/"]), DIFF_MAX).await?;
    Ok(Changes { commit: commit.to_owned(), files, diff: String::from_utf8_lossy(&out.stdout).into_owned(), cut: out.cut })
}

/// What the copy's branch would bring to the project.
pub(super) async fn changes(git: &Git, copy: &Copy) -> Res<Changes> {
    let Some(tip) = tip(git, &copy.root, &copy.branch).await? else { return refused(Text::with(Key::TaskWorktreeBranchGone, [("branch", copy.branch.clone())])) };
    between(git, &copy.root, "HEAD", &tip).await
}

/// What a merge brought.
pub(super) async fn merged(git: &Git, root: &Path, merge: &str) -> Res<Changes> {
    between(git, root, &format!("{merge}^1"), merge).await
}

/// The files of `git diff --numstat -z`: counts and a path, or for a renamed one an empty path with its two names after.
fn listed(numstat: &str) -> Vec<ChangedFile> {
    let mut parts = numstat.split('\0');
    let mut out = vec![];
    while let Some(line) = parts.next() {
        let mut fields = line.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let (path, before) = if path.is_empty() {
            let before = parts.next().unwrap_or_default().to_owned();
            (parts.next().unwrap_or_default().to_owned(), Some(before))
        } else {
            (path.to_owned(), None)
        };
        out.push(ChangedFile { path, before, added: added.parse().ok(), removed: removed.parse().ok() });
    }
    out
}

/// Merges `commit`, which the copy's branch must still be at, into the project's checkout, and gives the commit that
/// did; none when everything on it was there already. The two are merged in the repository first, so a conflict is
/// found without the person's files being touched, and the checkout then only moves on to what came of it.
pub(super) async fn merge(git: &Git, copy: &Copy, commit: &str, message: &str) -> Res<Option<String>> {
    let at = At::Folder(&copy.root);
    let repo = Repo::of(git, &copy.root).await?;
    match tip(git, &copy.root, &copy.branch).await? {
        None => return refused(Text::with(Key::TaskWorktreeBranchGone, [("branch", copy.branch.clone())])),
        Some(tip) if tip != commit => return refused(Key::TaskWorktreeMovedOn),
        Some(_) => {}
    }
    if repo.branch != copy.base_branch {
        return refused(Text::with(Key::TaskWorktreeOtherBranch, [("now", repo.branch), ("branch", copy.base_branch.clone())]));
    }
    if half_done(Path::new(&git.ask(at, &["rev-parse", "--absolute-git-dir"]).await?)) {
        return refused(Key::TaskWorktreeProjectHalfDone);
    }
    if repo.dirty(git).await? {
        return refused(Key::TaskWorktreeProjectDirty);
    }
    if contained(git, &copy.root, commit).await? {
        return Ok(None);
    }
    let failed = |why: String| refused(Text::with(Key::TaskWorktreeNotMerged, [("error", why)]));
    let tried = git.write(at, &["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages", &repo.head, commit]).await?;
    let said = tried.text();
    let mut lines = said.split('\0');
    let tree = match (tried.code, lines.next()) {
        (Some(0), Some(tree)) => tree.to_owned(),
        (Some(1), Some(_)) => {
            let files: Vec<&str> = lines.filter(|l| !l.is_empty()).collect();
            let more = files.len().saturating_sub(10);
            let mut names = files.iter().take(10).copied().collect::<Vec<_>>().join(", ");
            if more > 0 {
                names += &format!(" (+{more})");
            }
            return refused(Text::with(Key::TaskWorktreeConflict, [("files", names)]));
        }
        _ => return failed(tried.why()),
    };
    let made = git.write(at, &["commit-tree", &tree, "-p", &repo.head, "-p", commit, "-m", message]).await?;
    if made.code != Some(0) {
        return failed(made.why());
    }
    let made = made.text();
    let moved = git.write(at, &["merge", "--ff-only", "-q", &made]).await?;
    if git.ask(at, &["rev-parse", "HEAD"]).await? != made {
        return failed(moved.why());
    }
    Ok(Some(made))
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use std::process::Command;

    struct Project {
        _dir: tempfile::TempDir,
        root: PathBuf,
        data: PathBuf,
    }

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    impl Project {
        fn new() -> Project {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path().canonicalize().unwrap();
            let (root, data) = (base.join("project"), base.join("data"));
            std::fs::create_dir_all(root.join("web")).unwrap();
            std::fs::create_dir_all(&data).unwrap();
            sh(&root, &["init", "-q", "-b", "main"]);
            std::fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
            std::fs::write(root.join("web/page"), "page\n").unwrap();
            std::fs::write(root.join(".gitignore"), "built/\n").unwrap();
            sh(&root, &["add", "-A"]);
            sh(&root, &["commit", "-q", "-m", "start"]);
            Project { _dir: dir, root, data }
        }

        async fn copy(&self, name: &str) -> (Git, Copy) {
            let path = self.data.join("worktrees").join(name);
            std::fs::create_dir_all(&path).unwrap();
            let git = Git::new(&self.data, Some(&path)).await.unwrap();
            let repo = Repo::of(&git, &self.root).await.unwrap();
            let branch = free_branch(&git, &self.root, &format!("openrustbot/{name}")).await.unwrap();
            let git_dir = make(&git, &self.root, &path, &branch, Some(&repo.head)).await.unwrap();
            (git, Copy { root: repo.root, common: repo.common, path, git_dir, branch, base_branch: repo.branch })
        }
    }

    fn why<T>(r: Res<T>) -> String {
        match r {
            Err(Error::Refused(t)) => t.render(i18n::Locale::En),
            Err(Error::Other(e)) => panic!("failed instead: {e:#}"),
            Ok(_) => panic!("it was done"),
        }
    }

    #[tokio::test]
    async fn two_copies_change_the_same_file_apart_and_the_project_only_once_merged() {
        let p = Project::new();
        let ((git, one), (git2, two)) = (p.copy("task-1").await, p.copy("task-2").await);
        std::fs::write(one.path.join("a.txt"), "ONE\ntwo\nthree\n").unwrap();
        std::fs::write(one.path.join("new.txt"), "new\n").unwrap();
        std::fs::write(two.path.join("a.txt"), "one\ntwo\nTHREE\n").unwrap();
        seal(&git, &one, "first").await.unwrap();
        seal(&git2, &two, "second").await.unwrap();
        assert_eq!(std::fs::read_to_string(p.root.join("a.txt")).unwrap(), "one\ntwo\nthree\n");

        let seen = changes(&git, &one).await.unwrap();
        assert_eq!(seen.files.iter().map(|f| (f.path.as_str(), f.added, f.removed)).collect::<Vec<_>>(), [("a.txt", Some(1), Some(1)), ("new.txt", Some(1), Some(0))]);
        assert!(seen.diff.contains("+ONE") && seen.diff.contains("-one") && !seen.cut, "{}", seen.diff);

        let made = merge(&git, &one, &seen.commit, "Merge one").await.unwrap().unwrap();
        let second = changes(&git2, &two).await.unwrap();
        assert!(!second.diff.contains("ONE"), "what came to the project meanwhile is not the second's: {}", second.diff);
        merge(&git2, &two, &second.commit, "Merge two").await.unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(p.root.join("a.txt")).unwrap(), "ONE\ntwo\nTHREE\n");
        assert_eq!(sh(&p.root, &["status", "--porcelain"]), "", "the checkout stands at what was merged");
        assert!(merged(&git, &p.root, &made).await.unwrap().diff.contains("+ONE"), "what a merge brought is still told after it");
        assert!(merge(&git, &one, &seen.commit, "again").await.unwrap().is_none(), "merged once is merged");
    }

    #[tokio::test]
    async fn a_merge_that_cannot_be_clean_leaves_the_project_as_it_is() {
        let p = Project::new();
        let (git, copy) = p.copy("task-1").await;
        std::fs::write(copy.path.join("a.txt"), "bot\ntwo\nthree\n").unwrap();
        std::fs::write(copy.path.join("mine.txt"), "bot\n").unwrap();
        seal(&git, &copy, "work").await.unwrap();
        let commit = changes(&git, &copy).await.unwrap().commit;

        std::fs::write(p.root.join("a.txt"), "person\ntwo\nthree\n").unwrap();
        assert!(why(merge(&git, &copy, &commit, "m").await).contains("not committed"));
        assert_eq!(std::fs::read_to_string(p.root.join("a.txt")).unwrap(), "person\ntwo\nthree\n");

        sh(&p.root, &["checkout", "-q", "a.txt"]);
        // A file git does not know in the place of one that would come.
        std::fs::write(p.root.join("mine.txt"), "person\n").unwrap();
        assert!(why(merge(&git, &copy, &commit, "m").await).contains("mine.txt"));
        assert_eq!(std::fs::read_to_string(p.root.join("mine.txt")).unwrap(), "person\n");
        std::fs::remove_file(p.root.join("mine.txt")).unwrap();

        std::fs::write(p.root.join("a.txt"), "person\ntwo\nthree\n").unwrap();
        sh(&p.root, &["commit", "-qam", "person"]);
        let head = sh(&p.root, &["rev-parse", "HEAD"]);
        assert!(why(merge(&git, &copy, &commit, "m").await).contains("a.txt"));
        assert_eq!((sh(&p.root, &["rev-parse", "HEAD"]), sh(&p.root, &["status", "--porcelain"])), (head, String::new()), "a conflict touches nothing");

        assert!(why(merge(&git, &copy, &sh(&p.root, &["rev-parse", "HEAD~1"]), "m").await).contains("changed"), "only what was seen is merged");
        sh(&p.root, &["checkout", "-q", "-b", "elsewhere"]);
        assert!(why(merge(&git, &copy, &commit, "m").await).contains("elsewhere"));
    }

    #[tokio::test]
    async fn a_copy_that_holds_more_than_its_branch_is_not_let_go() {
        let p = Project::new();
        let (git, copy) = p.copy("task-1").await;
        std::fs::create_dir(copy.path.join("built")).unwrap();
        std::fs::write(copy.path.join("built/out"), "x").unwrap();
        nothing_lost(&git, &copy).await.unwrap();

        std::fs::write(copy.path.join("new"), "x").unwrap();
        assert!(why(nothing_lost(&git, &copy).await).contains('1'));
        seal(&git, &copy, "work").await.unwrap();
        nothing_lost(&git, &copy).await.unwrap();

        // Git keeps only the name of a repository inside another.
        let inner = copy.path.join("inner");
        std::fs::create_dir(&inner).unwrap();
        sh(&inner, &["init", "-q"]);
        std::fs::write(inner.join("f"), "x").unwrap();
        sh(&inner, &["add", "-A"]);
        sh(&inner, &["commit", "-q", "-m", "inner"]);
        seal(&git, &copy, "with a repository").await.unwrap();
        why(nothing_lost(&git, &copy).await);
        std::fs::remove_dir_all(&inner).unwrap();
        seal(&git, &copy, "without it").await.unwrap();
        nothing_lost(&git, &copy).await.unwrap();

        std::fs::write(copy.git_dir.join("MERGE_HEAD"), "x").unwrap();
        why(nothing_lost(&git, &copy).await);
        std::fs::remove_file(copy.git_dir.join("MERGE_HEAD")).unwrap();
        sh(&copy.path, &["checkout", "-q", "--detach"]);
        assert!(why(seal(&git, &copy, "m").await).contains(&copy.branch));
    }

    /// A bot can write the repository's settings: what they name must not run at the server's word, and a file that
    /// needed it must not be taken for what it is without it.
    #[tokio::test]
    async fn no_program_the_repository_names_is_started() {
        let p = Project::new();
        let (git, copy) = p.copy("task-1").await;
        let ran = p.root.parent().unwrap().join("ran");
        let program = format!("touch {}; cat", ran.display());
        let hook = p.root.join(".git/hooks/pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", ran.display())).unwrap();
        Command::new("chmod").arg("+x").arg(&hook).status().unwrap();
        for key in ["core.fsmonitor", "core.pager", "diff.external", "diff.odd.textconv"] {
            sh(&p.root, &["config", key, &program]);
        }
        std::fs::write(copy.path.join("a.txt"), "changed\n").unwrap();
        seal(&git, &copy, "work").await.unwrap();
        changes(&git, &copy).await.unwrap();
        assert!(!ran.exists(), "a hook or a setting started a program");

        for key in ["filter.a=b.clean", "merge.odd.driver"] {
            sh(&p.root, &["config", key, &program]);
        }
        std::fs::write(copy.path.join(".gitattributes"), "*.txt merge=odd\n*.odd filter=a=b\n").unwrap();
        std::fs::write(copy.path.join("x.odd"), "x").unwrap();
        why(seal(&git, &copy, "work").await);
        assert!(!ran.exists(), "a filter of the repository's own was started");
    }

    #[tokio::test]
    async fn a_copy_starts_at_the_projects_commit_on_a_name_of_its_own() {
        let p = Project::new();
        sh(&p.root, &["branch", "openrustbot/task-1"]);
        std::fs::write(p.root.join("a.txt"), "not committed\n").unwrap();
        let (git, copy) = p.copy("task-1").await;
        assert_eq!(copy.branch, "openrustbot/task-1-2");
        assert_eq!(std::fs::read_to_string(copy.path.join("a.txt")).unwrap(), "one\ntwo\nthree\n");
        let repo = Repo::of(&git, &p.root.join("web")).await.unwrap();
        assert_eq!((repo.root.as_path(), repo.sub.as_str()), (p.root.as_path(), "web"));
        assert!(repo.dirty(&git).await.unwrap());

        // Lost with its disk, the folder is made again from its branch.
        std::fs::write(copy.path.join("b.txt"), "b\n").unwrap();
        seal(&git, &copy, "work").await.unwrap();
        std::fs::remove_dir_all(&copy.path).unwrap();
        forget(&git, &p.root, &copy.path).await;
        std::fs::create_dir_all(&copy.path).unwrap();
        let again = Git::new(&p.data, Some(&copy.path)).await.unwrap();
        make(&again, &p.root, &copy.path, &copy.branch, None).await.unwrap();
        assert!(copy.path.join("b.txt").exists());

        let none = tempfile::tempdir().unwrap();
        why(Repo::of(&git, none.path()).await);
    }

    #[test]
    fn a_renamed_file_and_one_that_is_not_text_are_listed() {
        let files = listed("3\t1\ta b.txt\0-\t-\tpicture.png\0\x30\t0\t\0old\0new\0");
        assert_eq!(files.iter().map(|f| (f.path.as_str(), f.before.as_deref(), f.added)).collect::<Vec<_>>(), [("a b.txt", None, Some(3)), ("picture.png", None, None), ("new", Some("old"), Some(0))]);
    }
}
