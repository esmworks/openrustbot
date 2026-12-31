//! Issues of a GitHub repository as tasks on a person's board, for the repositories the person asked it for, each with
//! one of their bots to work on them.
//!
//! The server asks GitHub every few minutes for what changed (`look`), with the person's own GitHub connection, so it
//! needs no address GitHub can reach; where it has one, GitHub may call it as well (`hook`). Both end in the same
//! place: an open issue becomes a task once, and a pull request that says it settles one shows on its task. The issue's
//! row is written with its task, so neither a crash nor a second telling makes two, and it stays when the task is
//! deleted, so the issue does not come back.
//!
//! What stands in an issue is written by whoever opened it, often a stranger. It is what the task is about and nothing
//! more: a bot's turns on such a task are held as those an ask key started (`asked_words`), its bot starts by itself
//! only on an issue by someone who works on the repository, and only so many an hour. Later changes to the issue's
//! words do not reach the task; that it was closed or opened again is told there as a comment, and changes nothing.
//!
//! When its task is done, the issue gets one comment and is closed (`tell`). The server itself opens, reviews and merges
//! no pull request.

mod hook;
mod read;
mod tell;
mod wire;

pub(crate) use hook::{CALL_PATH, called};
pub(crate) use wire::routes;

use crate::connections::Row as Connection;
use crate::{App, now_ms};
use i18n::{Key, Text};
use protocol::{EditTask, IssueReport, NewTask, PullState, ServerMsg, TaskIssue, TaskPull, TaskStatus};
use read::{Api, Issue, Pull, Trouble};
use sqlx::{Row, SqliteConnection};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Notify};

const CATALOG: &str = "github";
/// How often a repository is read, and how long one that cannot be read waits at most.
const EVERY: i64 = 5 * 60_000;
const WAIT_MAX: i64 = 6 * 3_600_000;
const TICK: Duration = Duration::from_secs(15);
const PAGE: usize = 100;
/// The pages one look reads, and the pull requests it asks for by themselves; the rest is read the next time.
const PAGES: i64 = 5;
const PULLS: usize = 50;
/// The bots one repository starts within an hour; the tasks past it wait for the person.
const STARTS_AN_HOUR: i64 = 5;
/// After so many failures in a row the server's owner is told.
const TOLD_AFTER: i64 = 3;

#[derive(Default)]
pub(crate) struct Reading {
    /// Held while something of GitHub's is written on a board: a look and a call may bring the same issue at once.
    writing: Mutex<()>,
    /// Wakes the loop before its time.
    now: Notify,
}

struct Repo {
    id: String,
    person: String,
    bot: String,
    connection: Option<String>,
    repo: i64,
    name: String,
    labels: Vec<String>,
    start: bool,
    close: bool,
    report: bool,
    merged_done: bool,
    since: String,
    etag: Option<String>,
    backfill: Option<i64>,
    failures: i64,
    problem: Option<String>,
    /// Never read yet.
    fresh: bool,
    created_at: i64,
}

const COLUMNS: &str = "id, person, bot, connection, repo, name, labels, start, close, report, merged_done, since, etag, backfill, failures, problem, polled_at, created_at";

fn repo_of(r: &sqlx::sqlite::SqliteRow) -> Repo {
    Repo {
        id: r.get("id"),
        person: r.get("person"),
        bot: r.get("bot"),
        connection: r.get("connection"),
        repo: r.get("repo"),
        name: r.get("name"),
        labels: serde_json::from_str(r.get("labels")).unwrap_or_default(),
        start: r.get("start"),
        close: r.get("close"),
        report: r.get("report"),
        merged_done: r.get("merged_done"),
        since: r.get("since"),
        etag: r.get("etag"),
        backfill: r.get("backfill"),
        failures: r.get("failures"),
        problem: r.get("problem"),
        fresh: r.get::<Option<i64>, _>("polled_at").is_none(),
        created_at: r.get("created_at"),
    }
}

/// Why a repository could not be read, as it is kept: a word and what GitHub said.
fn problem_of(t: &Trouble) -> (&'static str, &str) {
    match t {
        Trouble::Limited(_) => ("limited", ""),
        Trouble::Refused(why) => ("refused", why),
        Trouble::Gone => ("gone", ""),
        Trouble::Unreachable(why) => ("unreachable", why),
    }
}

fn problem_words(problem: &str, detail: &str) -> Text {
    let why = || [("why", detail.to_owned())];
    match problem {
        "limited" => Key::GithubLimited.into(),
        "refused" => Text::with(Key::GithubRefused, why()),
        "gone" => Key::GithubGone.into(),
        "connection" => Key::GithubNoConnection.into(),
        _ => Text::with(Key::GithubUnreachable, why()),
    }
}

/// The GitHub connections of `person` that `bot` may use.
async fn accounts(app: &App, person: &str, bot: &str) -> anyhow::Result<Vec<Connection>> {
    Ok(crate::connections::of_person(app, person).await?.into_iter().filter(|c| c.catalog.as_deref() == Some(CATALOG) && c.sees(bot)).collect())
}

/// GitHub as the person's connection sees it; none when that is gone, signed out or kept from the bot.
async fn api_of<'a>(app: &'a App, repo: &Repo) -> anyhow::Result<Option<Api<'a>>> {
    let found = accounts(app, &repo.person, &repo.bot).await?.into_iter().find(|c| Some(&c.id) == repo.connection.as_ref());
    let Some(row) = found.filter(|c| c.status == protocol::ConnectionStatus::Connected) else { return Ok(None) };
    Ok(Some(api(app, &row).await?))
}

async fn api<'a>(app: &'a App, row: &Connection) -> anyhow::Result<Api<'a>> {
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner));
    Ok(Api { client, base: app.connections.github_api(), token: crate::connections::bearer(app, row).await? })
}

pub(crate) fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        loop {
            tokio::select! {
                _ = crate::stopped(&mut stopping) => return,
                _ = round(&app) => {}
            }
            tokio::select! {
                _ = crate::stopped(&mut stopping) => return,
                _ = app.github.now.notified() => {}
                _ = tokio::time::sleep(TICK) => {}
            }
        }
    })
}

/// Whether the person of a repository `r` is on the server as more than a guest: someone taken off who came back for one
/// bot has their old bindings still, and a guest's issues are not worked here.
const HERE: &str = "EXISTS (SELECT 1 FROM people p WHERE p.id = r.person AND p.removed_at IS NULL AND NOT (p.guest = 1 AND p.role = 'member'))";

/// Reads the repositories whose time has come, then deals with what follows from it and from the tasks done since.
/// Each step starts from what is kept, so one cut off is taken up again.
async fn round(app: &Arc<App>) {
    let due = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM github_repos r WHERE enabled = 1 AND next_at <= ?
            AND {HERE}
            AND EXISTS (SELECT 1 FROM bots b WHERE b.id = r.bot AND b.archived_at IS NULL)
          ORDER BY next_at"
    ))
    .bind(now_ms())
    .fetch_all(&app.hub.read)
    .await;
    match due {
        Ok(rows) => {
            for r in &rows {
                let repo = repo_of(r);
                if let Err(e) = look(app, &repo).await {
                    tracing::warn!(repo = repo.name, "cannot bring GitHub issues onto a board: {e:#}");
                    let _ = sqlx::query("UPDATE github_repos SET next_at = ? WHERE id = ?").bind(now_ms() + EVERY).bind(&repo.id).execute(&mut *app.hub.writer().await).await;
                }
            }
        }
        Err(e) => tracing::warn!("cannot read the repositories on the boards: {e:#}"),
    }
    if let Err(e) = merged(app).await {
        tracing::warn!("cannot finish the tasks of merged pull requests: {e:#}");
    }
    if let Err(e) = tell::round(app).await {
        tracing::warn!("cannot tell GitHub of finished tasks: {e:#}");
    }
}

/// Reads what changed in one repository and notes how that went.
async fn look(app: &App, repo: &Repo) -> anyhow::Result<()> {
    let now = now_ms();
    let (trouble, wait) = match api_of(app, repo).await {
        Ok(Some(api)) => match changes(app, &api, repo).await? {
            Ok(()) => (None, EVERY),
            Err(t) => {
                let wait = match &t {
                    Trouble::Limited(until) => until - now,
                    _ => EVERY << repo.failures.clamp(0, 7),
                };
                let (word, detail) = problem_of(&t);
                (Some((word, detail.to_owned())), wait.min(WAIT_MAX))
            }
        },
        // GitHub is not asked, so there is no need to wait longer each time.
        Ok(None) => (Some(("connection", String::new())), EVERY),
        Err(e) => (Some(("unreachable", format!("{e:#}").chars().take(200).collect())), EVERY),
    };
    let failures = if trouble.is_some() { repo.failures + 1 } else { 0 };
    let (problem, detail) = trouble.map_or((None, None), |(p, d)| (Some(p), Some(d)));
    let word = problem.unwrap_or_default();
    if failures == TOLD_AFTER || (failures == 1 && word == "refused") {
        tracing::warn!("issues of a GitHub repository cannot be read ({word}): {}", detail.as_deref().unwrap_or_default());
    }
    sqlx::query("UPDATE github_repos SET polled_at = ?, next_at = ?, failures = ?, problem = ?, detail = ? WHERE id = ?")
        .bind(now)
        .bind(now + wait)
        .bind(failures)
        .bind(problem)
        .bind(detail)
        .bind(&repo.id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    if problem != repo.problem.as_deref() || repo.fresh {
        changed(app, &repo.person).await?;
    }
    Ok(())
}

/// Tells the person's apps that what is known of their repositories changed.
async fn changed(app: &App, person: &str) -> anyhow::Result<()> {
    let event = crate::hub::write_event(&mut *app.hub.writer().await, None, Some(person), |rev| ServerMsg::GithubReposChanged { rev, person: person.into() }).await?;
    app.hub.publish(event);
    Ok(())
}

/// The issues and pull requests changed since the last look, the oldest change first, and the issues that were open
/// before when those were asked for. How far it got is kept after each page, so what a look leaves is read the next time.
async fn changes(app: &App, api: &Api<'_>, repo: &Repo) -> anyhow::Result<Result<(), Trouble>> {
    let list = format!("/repositories/{}/issues", repo.repo);
    let mut pulls = PULLS;
    if let Some(first) = repo.backfill {
        for page in first..first + PAGES {
            let found = match api.get(&format!("{list}?state=open&sort=created&direction=asc&per_page={PAGE}&page={page}"), None).await {
                Ok(r) => r.body.unwrap_or_default(),
                Err(t) => return Ok(Err(t)),
            };
            let items = found.as_array().cloned().unwrap_or_default();
            for v in &items {
                if let Some(issue) = Issue::of(v).filter(|i| !i.is_pull) {
                    issue_seen(app, repo, &issue, true).await?;
                }
            }
            let next = (items.len() == PAGE).then_some(page + 1);
            sqlx::query("UPDATE github_repos SET backfill = ? WHERE id = ?").bind(next).bind(&repo.id).execute(&mut *app.hub.writer().await).await?;
            if next.is_none() {
                break;
            }
        }
    }
    // One place to read from for the whole look: moving it between pages would shift them.
    let mut last = repo.since.clone();
    for page in 1..=PAGES {
        let tag = repo.etag.as_deref().filter(|_| page == 1);
        let reply = match api.get(&format!("{list}?state=all&sort=updated&direction=asc&since={}&per_page={PAGE}&page={page}", repo.since), tag).await {
            Ok(r) => r,
            Err(t) => return Ok(Err(t)),
        };
        let Some(found) = reply.body else { return Ok(Ok(())) };
        let items = found.as_array().cloned().unwrap_or_default();
        for v in &items {
            let Some(issue) = Issue::of(v) else { continue };
            if issue.is_pull {
                // Only of interest next to an issue on the board; the list does not say its branch.
                if !any_issue(app, repo).await? {
                    last = last.max(issue.updated);
                    continue;
                }
                if pulls == 0 {
                    keep_place(app, repo, &last, None).await?;
                    return Ok(Ok(()));
                }
                pulls -= 1;
                match api.get(&format!("/repositories/{}/pulls/{}", repo.repo, issue.number), None).await {
                    Ok(r) => {
                        if let Some(pull) = r.body.as_ref().and_then(Pull::of) {
                            pull_seen(app, repo, &pull).await?;
                        }
                    }
                    Err(Trouble::Gone) => {}
                    Err(t) => {
                        keep_place(app, repo, &last, None).await?;
                        return Ok(Err(t));
                    }
                }
            } else {
                issue_seen(app, repo, &issue, false).await?;
            }
            last = last.max(issue.updated);
        }
        let more = items.len() == PAGE;
        // So many changed within one second that a look does not get past it: the rest of that second is let go.
        if more && page == PAGES && last == repo.since {
            last = read::after(&last);
        }
        // The tag stands for this address, so it holds only while the place read from stays.
        keep_place(app, repo, &last, reply.etag.as_deref().filter(|_| page == 1 && !more && last == repo.since)).await?;
        if !more {
            break;
        }
    }
    Ok(Ok(()))
}

async fn keep_place(app: &App, repo: &Repo, since: &str, etag: Option<&str>) -> anyhow::Result<()> {
    sqlx::query("UPDATE github_repos SET since = ?, etag = ? WHERE id = ?").bind(since).bind(etag).bind(&repo.id).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

async fn any_issue(app: &App, repo: &Repo) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM github_issues WHERE person = ? AND repo = ?)").bind(&repo.person).bind(repo.repo).fetch_one(&app.hub.read).await?)
}

/// The row that ties an issue to the task made of it, written with the task (`tasks::create_of_issue`).
pub(crate) struct Tie<'a> {
    repo: &'a Repo,
    issue: &'a Issue,
}

impl Tie<'_> {
    pub(crate) async fn put(&self, conn: &mut SqliteConnection, task: &str) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO github_issues (person, repo, number, task, name, open, updated) VALUES (?, ?, ?, ?, ?, 1, ?)")
            .bind(&self.repo.person)
            .bind(self.repo.repo)
            .bind(self.issue.number)
            .bind(task)
            .bind(&self.repo.name)
            .bind(&self.issue.updated)
            .execute(conn)
            .await?;
        Ok(())
    }
}

/// An issue as GitHub has it now: a new one that is wanted becomes a task, and one on the board is told closed or
/// opened again. `backfill` when the person asked for those that were open before.
async fn issue_seen(app: &App, repo: &Repo, issue: &Issue, backfill: bool) -> anyhow::Result<()> {
    let _held = app.github.writing.lock().await;
    let known: Option<(String, bool, String)> = sqlx::query_as("SELECT task, open, updated FROM github_issues WHERE person = ? AND repo = ? AND number = ?")
        .bind(&repo.person)
        .bind(repo.repo)
        .bind(issue.number)
        .fetch_optional(&app.hub.read)
        .await?;
    if let Some((task, open, updated)) = known {
        // A call that comes late tells of the past.
        if issue.updated < updated {
            return Ok(());
        }
        let said = (open != issue.open).then_some(if issue.open { Key::GithubIssueReopened } else { Key::GithubIssueClosed });
        let mut conn = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        sqlx::query("UPDATE github_issues SET open = ?, updated = ?, name = ? WHERE task = ?").bind(issue.open).bind(&issue.updated).bind(&repo.name).bind(&task).execute(&mut *tx).await?;
        if let Some(key) = said {
            crate::tasks::github_says(&mut tx, &task, &Text::from(key).render(app.locale_of(&repo.person))).await?;
        }
        tx.commit().await?;
        drop(conn);
        if said.is_some() {
            show(app, &repo.person, &task).await?;
        }
        return Ok(());
    }
    let folded = |l: &String| l.trim().to_lowercase();
    let labelled = issue.labels.iter().any(|l| repo.labels.iter().any(|w| folded(w) == folded(l)));
    // Without labels to go by, an issue from before is not brought in because someone wrote on it. A label chosen for it
    // is often set later, so with labels it is.
    let wanted = if repo.labels.is_empty() { backfill || issue.created >= read::time_of(repo.created_at) } else { labelled };
    if !issue.open || !wanted {
        return Ok(());
    }
    let head = format!("{}\n\n", address(&repo.name, "issues", issue.number));
    let room = crate::tasks::TEXT_MAX.saturating_sub(head.chars().count());
    let new = NewTask {
        title: issue.title.clone(),
        description: format!("{head}{}", issue.body.chars().take(room).collect::<String>()),
        bot: Some(repo.bot.clone()),
        labels: issue.labels.clone(),
        ..Default::default()
    };
    let task = match crate::tasks::create_of_issue(app, &repo.person, &new, &Tie { repo, issue }).await {
        Ok(task) => task,
        Err(crate::notes::Error::Refused(why)) => anyhow::bail!("a task was refused: {}", why.render(i18n::Locale::default())),
        Err(crate::notes::Error::Other(e)) => return Err(e),
    };
    if repo.start && issue.by_member && !backfill && lets_start(app, repo).await? {
        sqlx::query("UPDATE github_issues SET started_at = ? WHERE task = ?").bind(now_ms()).bind(&task.id).execute(&mut *app.hub.writer().await).await?;
        // The task is there already: a bot that cannot start on it leaves it waiting for the person.
        if let Err(e) = crate::tasks::start(app, &repo.person, &task.id).await {
            tracing::info!(task = task.id, "the bot did not start on a GitHub issue: {e:?}");
        }
    }
    Ok(())
}

async fn lets_start(app: &App, repo: &Repo) -> anyhow::Result<bool> {
    let started: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM github_issues WHERE person = ? AND repo = ? AND started_at > ?")
        .bind(&repo.person)
        .bind(repo.repo)
        .bind(now_ms() - 3_600_000)
        .fetch_one(&app.hub.read)
        .await?;
    Ok(started < STARTS_AN_HOUR)
}

/// A pull request as GitHub has it now: it shows on the tasks of the issues it settles, and each that it was opened,
/// merged or closed is told there once.
async fn pull_seen(app: &App, repo: &Repo, pull: &Pull) -> anyhow::Result<()> {
    let _held = app.github.writing.lock().await;
    let linked: Vec<(i64, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT i.number, i.task, p.state, p.updated FROM github_issues i
           LEFT JOIN github_pulls p ON p.person = i.person AND p.repo = i.repo AND p.issue = i.number AND p.number = ?
          WHERE i.person = ? AND i.repo = ?",
    )
    .bind(pull.number)
    .bind(&repo.person)
    .bind(repo.repo)
    .fetch_all(&app.hub.read)
    .await?;
    let named = pull.issues(&repo.name);
    for (issue, task, before, updated) in linked {
        // Once it named the issue it stays with it, whatever its text says later.
        if before.is_none() && !named.contains(&issue) || updated.is_some_and(|u| pull.updated < u) {
            continue;
        }
        let key = match (before.as_deref(), pull.state) {
            (Some(was), is) if was == is => None,
            (None, "open") => Some(Key::GithubPullOpened),
            (Some(_), "open") => Some(Key::GithubPullReopened),
            (_, "merged") => Some(Key::GithubPullMerged),
            _ => Some(Key::GithubPullClosed),
        };
        let mut conn = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        sqlx::query(
            "INSERT INTO github_pulls (person, repo, issue, number, title, branch, state, draft, updated) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (person, repo, issue, number) DO UPDATE SET title = excluded.title, branch = excluded.branch, state = excluded.state, draft = excluded.draft, updated = excluded.updated",
        )
        .bind(&repo.person)
        .bind(repo.repo)
        .bind(issue)
        .bind(pull.number)
        .bind(&pull.title)
        .bind(&pull.branch)
        .bind(pull.state)
        .bind(pull.draft)
        .bind(&pull.updated)
        .execute(&mut *tx)
        .await?;
        if let Some(key) = key {
            let words = Text::with(key, [("number", pull.number.to_string()), ("title", pull.title.clone()), ("url", address(&repo.name, "pull", pull.number))]);
            crate::tasks::github_says(&mut tx, &task, &words.render(app.locale_of(&repo.person))).await?;
        }
        tx.commit().await?;
        drop(conn);
        show(app, &repo.person, &task).await?;
    }
    Ok(())
}

fn address(name: &str, kind: &str, number: i64) -> String {
    format!("https://github.com/{name}/{kind}/{number}")
}

/// Shows a task's new state in the person's apps; one they deleted has none.
async fn show(app: &App, person: &str, task: &str) -> anyhow::Result<()> {
    if crate::tasks::get(app, person, task).await?.is_some() {
        crate::tasks::announce(app, person, task).await?;
    }
    Ok(())
}

/// Moves the tasks of merged pull requests to done, where that is on: once each, and only when no other pull request for
/// the issue is still open. A bot still at work on it is let finish first, so that its report comes along.
async fn merged(app: &App) -> anyhow::Result<()> {
    let waiting = sqlx::query(
        "SELECT p.person, p.repo, p.issue, p.number, i.task, t.status, r.merged_done
           FROM github_pulls p JOIN github_issues i ON i.person = p.person AND i.repo = p.repo AND i.number = p.issue
           JOIN github_repos r ON r.person = p.person AND r.repo = p.repo
           LEFT JOIN tasks t ON t.id = i.task
          WHERE p.state = 'merged' AND p.acted = 0 AND r.enabled = 1
            AND (t.status IS NULL OR t.status <> 'in_progress')
            AND NOT EXISTS (SELECT 1 FROM github_pulls o WHERE o.person = p.person AND o.repo = p.repo AND o.issue = p.issue AND o.state = 'open')",
    )
    .fetch_all(&app.hub.read)
    .await?;
    for r in &waiting {
        let (person, task): (String, String) = (r.get("person"), r.get("task"));
        let status = r.get::<Option<String>, _>("status").map(|s| TaskStatus::parse(&s));
        if r.get("merged_done") && status.is_some_and(|s| !matches!(s, TaskStatus::Done | TaskStatus::WontDo)) {
            let change = EditTask { status: Some(TaskStatus::Done), ..Default::default() };
            if let Err(e) = crate::tasks::edit(app, &person, &task, &change, false).await {
                anyhow::bail!("a task could not be moved to done: {e:?}");
            }
        }
        sqlx::query("UPDATE github_pulls SET acted = 1 WHERE person = ? AND repo = ? AND issue = ? AND number = ?")
            .bind(&person)
            .bind(r.get::<i64, _>("repo"))
            .bind(r.get::<i64, _>("issue"))
            .bind(r.get::<i64, _>("number"))
            .execute(&mut *app.hub.writer().await)
            .await?;
    }
    Ok(())
}

/// Whether a task came from an issue, whose words are not the person's. Not knowing counts as yes.
pub(crate) async fn made(app: &App, task: &str) -> bool {
    match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM github_issues WHERE task = ?)").bind(task).fetch_one(&app.hub.read).await {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!(task, "cannot read whether a task came from GitHub: {e:#}");
            true
        }
    }
}

/// The issues the person's tasks came from, or that of `task`.
pub(crate) async fn of_tasks(app: &App, person: &str, task: Option<&str>) -> anyhow::Result<HashMap<String, TaskIssue>> {
    let rows = sqlx::query(
        "SELECT i.task, i.repo, i.number, i.name, i.open, i.commented, o.state, o.error FROM github_issues i
           LEFT JOIN github_outbox o ON o.rowid = (SELECT MAX(rowid) FROM github_outbox x WHERE x.person = i.person AND x.repo = i.repo AND x.issue = i.number)
          WHERE i.person = ?1 AND (?2 IS NULL OR i.task = ?2)",
    )
    .bind(person)
    .bind(task)
    .fetch_all(&app.hub.read)
    .await?;
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let mut pulls: HashMap<(i64, i64), Vec<TaskPull>> = HashMap::new();
    let found = sqlx::query("SELECT repo, issue, number, title, branch, state, draft FROM github_pulls WHERE person = ? ORDER BY number").bind(person).fetch_all(&app.hub.read).await?;
    for p in &found {
        let (number, state): (i64, &str) = (p.get("number"), p.get("state"));
        pulls.entry((p.get("repo"), p.get("issue"))).or_default().push(TaskPull {
            number: number as u32,
            title: p.get("title"),
            url: String::new(),
            branch: p.get("branch"),
            state: match state {
                "open" => PullState::Open,
                "merged" => PullState::Merged,
                _ => PullState::Closed,
            },
            draft: p.get("draft"),
        });
    }
    let mut out = HashMap::new();
    for r in &rows {
        let (repo, number, name): (i64, i64, String) = (r.get("repo"), r.get("number"), r.get("name"));
        let mut pulls = pulls.remove(&(repo, number)).unwrap_or_default();
        for p in &mut pulls {
            p.url = address(&name, "pull", p.number.into());
        }
        let report = match r.get::<Option<String>, _>("state").as_deref() {
            Some("waiting") => IssueReport::Waiting,
            Some("gave_up") => IssueReport::GaveUp,
            Some("sent") => IssueReport::Sent,
            _ if r.get("commented") => IssueReport::Sent,
            _ => IssueReport::None,
        };
        let report_error = r.get::<Option<String>, _>("error").filter(|_| report != IssueReport::Sent);
        out.insert(r.get("task"), TaskIssue { url: address(&name, "issues", number), repo: name, number: number as u32, open: r.get("open"), pulls, report, report_error });
    }
    Ok(out)
}
