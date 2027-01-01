//! A bot's work on each task in a copy of the project of its own: turned on beside the checks on the bot's page, and in
//! an open task what the work changed, its merging into the project and the removal of its folder. The work is merged
//! only after its changes were shown, and as they were shown: the server refuses it when the branch moved on since.

use crate::panels::Loaded;
use crate::settings::card;
use crate::text::t;
use crate::{Host, Incoming};
use protocol::{BotTaskWorktrees, ChangedFile, Task, TaskChanges, WorktreeState};
use rune::tok::type_;
use rune::{El, TextStyle, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use session_view::turn_diff::TurnDiffFile;
use std::collections::HashMap;

/// How many files without a diff to open are named one by one.
const NAMED: usize = 50;

/// What the server answered.
pub(crate) enum Read {
    Setting(String, BotTaskWorktrees),
    Changes(String, Box<TaskChanges>),
    /// Merged, or its folder removed.
    Settled(Box<Task>),
    /// What was asked about the task was refused, and why.
    Refused(String, String),
}

/// What is shown of one task's work, the last one looked at.
#[derive(Default)]
pub(crate) struct Seen {
    task: String,
    busy: bool,
    changes: Option<TaskChanges>,
    /// The files whose lines can be opened, and the others.
    files: Vec<TurnDiffFile>,
    others: Vec<ChangedFile>,
}

/// Each file's part of a unified diff, by the file's path.
fn parts(diff: &str) -> HashMap<&str, &str> {
    let starts = std::iter::once(0).chain(diff.match_indices("\ndiff --git ").map(|(at, _)| at + 1)).chain([diff.len()]).collect::<Vec<_>>();
    let mut out = HashMap::new();
    for pair in starts.windows(2) {
        let &[from, to] = pair else { continue };
        let Some(part) = diff.get(from..to) else { continue };
        // Only the head names the file: a changed line may read like one of its lines.
        let head = || part.lines().take_while(|l| !l.starts_with("@@"));
        let named = |mark: &str| head().find_map(|l| l.strip_prefix(mark)).map(|n| n.trim_end_matches('\t'));
        if let Some(path) = named("+++ b/").or_else(|| named("--- a/")) {
            out.insert(path, part);
        }
    }
    out
}

/// The files as the chat's own cards of changed files take them, and those with no lines to open: a picture, one that
/// was only renamed, and one the diff ended before.
fn split(c: &TaskChanges) -> (Vec<TurnDiffFile>, Vec<ChangedFile>) {
    // A diff that was cut ends inside its last file.
    let whole = if c.cut { c.diff.rfind("\ndiff --git ").and_then(|at| c.diff.get(..=at)).unwrap_or_default() } else { &c.diff };
    let parts = parts(whole);
    let (mut files, mut others) = (vec![], vec![]);
    for f in &c.files {
        let (added, removed) = (f.added.unwrap_or_default(), f.removed.unwrap_or_default());
        match parts.get(f.path.as_str()).filter(|_| added + removed > 0) {
            Some(patch) => {
                let head = |mark: &str| patch.lines().take_while(|l| !l.starts_with("@@")).any(|l| l.starts_with(mark));
                let status = if head("new file mode") { "added" } else if head("deleted file mode") { "deleted" } else { "modified" };
                files.push(TurnDiffFile::from_value(serde_json::json!({ "file": f.path, "status": status, "additions": added, "deletions": removed, "patch": patch })));
            }
            None => others.push(f.clone()),
        }
    }
    (files, others)
}

/// The switch on the bot's page, or why it cannot be turned on.
pub(super) fn setting(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    let (of, page) = s.bot_rules.own_branch.as_ref()?;
    if of != bot {
        return None;
    }
    let on = page.on;
    let hint = match &page.why_not {
        Some(why) => format!("{} {why}", t!("own_branch_hint")),
        None => t!("own_branch_hint").to_owned(),
    };
    let line = crate::botpage::parts::switch_row(p, "own-branch", t!("own_branch_title"), &hint, on);
    // One that cannot be turned on can still be turned off.
    let line = if on || page.why_not.is_none() { line.on_press(move |s: &mut Host| s.set_own_branch(!on)) } else { line.opacity(0.6) };
    Some(card(p, "own-branch-card", None, None, vec![line]))
}

fn state_words(state: WorktreeState) -> &'static str {
    match state {
        WorktreeState::Making => t!("own_branch_making"),
        WorktreeState::Open => t!("own_branch_open"),
        WorktreeState::Merged => t!("own_branch_merged"),
        WorktreeState::Removed => t!("own_branch_removed"),
        WorktreeState::Unknown => t!("own_branch_unknown"),
    }
}

fn other_row(p: &Pal, i: usize, f: &ChangedFile) -> El {
    let name = f.before.as_ref().map_or_else(|| f.path.clone(), |before| format!("{before} → {}", f.path));
    let counts = match (f.added, f.removed) {
        (Some(0), Some(0)) if f.before.is_some() => t!("own_branch_renamed").to_owned(),
        (Some(added), Some(removed)) => format!("+{added} -{removed}"),
        _ => t!("own_branch_not_text").to_owned(),
    };
    row()
        .key(format!("own-branch-other-{i}"))
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(name).font(TextStyle::new(12.0, 400.0).mono()).color(p.text).truncate().shrink().min_w(0.0))
        .child(spacer())
        .child(text(counts).font(type_::LABEL).color(p.faint))
}

/// What the work changed, once it was asked for.
fn shown(s: &Host, p: &Pal, seen: &Seen, c: &TaskChanges) -> El {
    let quiet = |words: String| text(words).font(type_::LABEL).color(p.muted).wrap();
    let mut out = col().key("own-branch-changes").w_full().gap(8.0);
    if c.files.is_empty() {
        out = out.child(quiet(t!("own_branch_no_changes").into()));
    }
    if !seen.files.is_empty() {
        let session = format!("task-{}", seen.task);
        let cx = session_view::tools::Ctx { session: &session, live: false, sticky: 0.0 };
        // A new commit is a new set of cards, so none opens on lines that are not there any more.
        out = out.child(session_view::tools::shut_files(s, p, cx, &format!("own-branch-{}", c.commit), &seen.files, seen.files.len(), false));
    }
    out = out.children(seen.others.iter().take(NAMED).enumerate().map(|(i, f)| other_row(p, i, f)));
    if seen.others.len() > NAMED {
        out = out.child(quiet(t!("own_branch_more", count = seen.others.len() - NAMED)));
    }
    if c.cut {
        out = out.child(quiet(t!("own_branch_cut").into()));
    }
    if c.uncommitted > 0 {
        out = out.child(quiet(t!("own_branch_uncommitted", count = c.uncommitted)));
    }
    out
}

/// An open task's branch: where the work is, what it changed, and what the person can do with it.
pub(crate) fn section(s: &Host, p: &Pal, t: &Task) -> Option<El> {
    let w = t.worktree.as_ref()?;
    let seen = Some(&s.board.own_branch).filter(|x| x.task == t.id);
    let (busy, changes) = (seen.is_some_and(|x| x.busy), seen.and_then(|x| x.changes.as_ref()));
    let can = s.manages() && !s.is_guest();
    let id = t.id.clone();
    // Removed, its folder is gone but its branch can still be read and merged.
    let waits = matches!(w.state, WorktreeState::Open | WorktreeState::Removed);
    let look = (can && (waits || w.state == WorktreeState::Merged)).then(|| {
        let words = if changes.is_some() { t!("own_branch_look_again") } else { t!("own_branch_look") };
        button(p, "own-branch-look", words, Variant::GhostMuted, None, !busy).on_press(move |s: &mut Host| s.look_at_work(&id))
    });
    let mut out = col()
        .key("task-own-branch")
        .w_full()
        .gap(8.0)
        .child(row().key("own-branch-head").w_full().gap(8.0).center_y().child(crate::board::small_heading(p, t!("own_branch_heading"))).child(spacer()).children(look))
        .child(text(state_words(w.state)).font(type_::LABEL).color(p.muted).wrap());
    if !w.branch.is_empty() {
        out = out.child(text(format!("{} → {}", w.branch, w.base_branch)).font(TextStyle::new(12.0, 500.0).mono()).color(p.text).selectable(true).wrap_anywhere());
    }
    let why = changes.and_then(|c| c.why_not.as_ref()).filter(|_| waits);
    if let Some(note) = why.or(w.note.as_ref()) {
        out = out.child(text(note.clone()).font(type_::LABEL).color(p.danger).wrap());
    }
    if let (Some(seen), Some(c)) = (seen, changes) {
        out = out.child(shown(s, p, seen, c));
    }
    let commit = changes.filter(|c| waits && !c.files.is_empty()).map(|c| c.commit.clone());
    // One that was merged keeps its folder when that holds more than its branch.
    let removes = w.folder && w.state != WorktreeState::Making;
    if can && (commit.is_some() || removes) {
        let (merge, remove) = (t.id.clone(), t.id.clone());
        let mut acts = row().key("own-branch-acts").w_full().gap(8.0).center_y();
        if let Some(commit) = commit {
            acts = acts.child(button(p, "own-branch-merge", t!("own_branch_merge"), Variant::Submit, None, !busy).on_press(move |s: &mut Host| s.merge_work(&merge, commit.clone())));
        }
        if removes {
            acts = acts.child(button(p, "own-branch-remove", t!("own_branch_remove"), Variant::GhostMuted, None, !busy).on_press(move |s: &mut Host| s.remove_work_folder(&remove)));
        }
        out = out.child(acts).children(removes.then(|| text(t!("own_branch_remove_hint", branch = w.branch)).font(type_::LABEL).color(p.faint).w_full().wrap()));
    }
    Some(out)
}

fn failed(e: &anyhow::Error) -> String {
    t!("ui_failed", error = format!("{e:#}"))
}

impl Host {
    /// Read quietly: a server from before it has none, and only one who runs the server may.
    pub(super) fn load_own_branch(&mut self, bot: &str) {
        self.bot_rules.own_branch = None;
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.bot_task_worktrees(&bot).await.ok().map(|page| Incoming::OwnBranch(Read::Setting(bot, page))) });
    }

    fn set_own_branch(&mut self, on: bool) {
        let Some((bot, _)) = &self.bot_rules.own_branch else { return };
        let (api, bot) = (self.api.clone(), bot.clone());
        self.spawn(async move {
            Some(match api.set_bot_task_worktrees(&bot, on).await {
                Ok(page) => Incoming::OwnBranch(Read::Setting(bot, page)),
                Err(e) => Incoming::Panel(Loaded::Failed(failed(&e))),
            })
        });
    }

    /// Asks the server one thing about a task's work; the buttons wait for its answer.
    fn ask_of_work(&mut self, task: &str, ask: impl std::future::Future<Output = anyhow::Result<Read>> + Send + 'static) {
        if self.board.own_branch.task != task {
            self.board.own_branch = Seen { task: task.to_owned(), ..Default::default() };
        }
        self.board.own_branch.busy = true;
        let task = task.to_owned();
        self.spawn(async move { Some(Incoming::OwnBranch(ask.await.unwrap_or_else(|e| Read::Refused(task, failed(&e))))) });
    }

    fn look_at_work(&mut self, task: &str) {
        let (api, id) = (self.api.clone(), task.to_owned());
        self.ask_of_work(task, async move { Ok(Read::Changes(id.clone(), Box::new(api.task_changes(&id).await?))) });
    }

    fn merge_work(&mut self, task: &str, commit: String) {
        let (api, id) = (self.api.clone(), task.to_owned());
        self.ask_of_work(task, async move { Ok(Read::Settled(Box::new(api.merge_task(&id, &protocol::MergeTask { commit }).await?))) });
    }

    fn remove_work_folder(&mut self, task: &str) {
        let (api, id) = (self.api.clone(), task.to_owned());
        self.ask_of_work(task, async move { Ok(Read::Settled(Box::new(api.remove_task_worktree(&id).await?))) });
    }

    pub(crate) fn own_branch_read(&mut self, read: Read) {
        let seen = &mut self.board.own_branch;
        match read {
            // Answered after another bot's page was opened, it is that bot's no more.
            Read::Setting(bot, page) if self.bot_rules.checks.bot == bot => self.bot_rules.own_branch = Some((bot, page)),
            Read::Setting(..) => {}
            Read::Changes(task, changes) => {
                if seen.task == task {
                    let (files, others) = split(&changes);
                    *seen = Seen { task, busy: false, changes: Some(*changes), files, others };
                }
            }
            Read::Settled(task) => {
                if seen.task == task.id {
                    *seen = Seen::default();
                }
                self.apply_loaded(Loaded::TaskSaved(*task));
            }
            Read::Refused(task, why) => {
                if seen.task == task {
                    seen.busy = false;
                }
                self.apply_loaded(Loaded::Failed(why));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/old b/old\ndeleted file mode 100644\n--- a/old\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\ndiff --git a/a b.md b/a b.md\nindex 1..2 100644\n--- a/a b.md\t\n+++ b/a b.md\t\n@@ -1 +1 @@\n--- a/old\n+++ b/fake\n";

    fn file(path: &str, added: Option<u32>, removed: Option<u32>) -> ChangedFile {
        ChangedFile { path: path.into(), before: None, added, removed }
    }

    #[test]
    fn each_file_opens_to_its_own_lines() {
        let files = vec![file("old", Some(0), Some(1)), file("a b.md", Some(1), Some(1)), file("logo.png", None, None)];
        let (cards, others) = split(&TaskChanges { files, diff: DIFF.into(), ..Default::default() });
        assert_eq!(cards.iter().map(|f| f.file.as_deref().unwrap()).collect::<Vec<_>>(), ["old", "a b.md"]);
        assert!(cards[0].patch().unwrap().ends_with("-gone\n") && cards[1].patch().unwrap().ends_with("+++ b/fake\n"), "a line that reads like a head is a line");
        assert_eq!(others, [file("logo.png", None, None)]);
    }

    #[test]
    fn the_file_a_long_diff_ended_in_is_only_named() {
        let files = vec![file("old", Some(0), Some(1)), file("a b.md", Some(1), Some(1))];
        let (cards, others) = split(&TaskChanges { files, diff: DIFF.into(), cut: true, ..Default::default() });
        assert_eq!((cards.len(), others.len()), (1, 1));
        let one = TaskChanges { files: vec![file("old", Some(0), Some(1))], diff: "diff --git a/old b/old\n--- a/old\n".into(), cut: true, ..Default::default() };
        assert!(split(&one).0.is_empty());
    }
}
