//! Tells an issue that its task is done: one comment, then it is closed. What is to be told is written down first and
//! crossed out once GitHub took it, so a server that stopped or could not reach GitHub goes on with it later. A comment
//! carries a mark of its own, by which one that went out just before a crash is found and not written a second time.

use super::{HERE, Repo, Trouble, address, api_of, problem_of, problem_words, repo_of, show};
use crate::{App, new_id, now_ms};
use i18n::{Key, Text};
use reqwest::Method;
use serde_json::json;
use sqlx::Row;

/// The most of a bot's report a comment carries.
const REPORT: usize = 4_000;
const FIRST_WAIT: i64 = 60_000;
/// After this long an issue that cannot be told is given up.
const GIVE_UP: i64 = 7 * 86_400_000;

pub(super) async fn round(app: &App) -> anyhow::Result<()> {
    note_done(app).await?;
    let due: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT o.id FROM github_outbox o JOIN github_repos r ON r.person = o.person AND r.repo = o.repo
          WHERE o.state = 'waiting' AND o.next_at <= ? AND r.enabled = 1 AND {HERE} ORDER BY o.created_at LIMIT 50"
    ))
    .bind(now_ms())
    .fetch_all(&app.hub.read)
    .await?;
    for id in due {
        send(app, &id).await?;
    }
    Ok(())
}

/// Finds the tasks done since the last time, by what is kept and not by being told: however a task came to be done, and
/// whether or not the server stopped right after.
async fn note_done(app: &App) -> anyhow::Result<()> {
    let again: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT i.person, i.repo, i.number FROM github_issues i LEFT JOIN tasks t ON t.id = i.task WHERE i.told = 1 AND (t.status IS NULL OR t.status <> 'done')",
    )
    .fetch_all(&app.hub.read)
    .await?;
    for (person, repo, number) in again {
        // Taken back before GitHub heard of it.
        let mut conn = app.hub.writer().await;
        sqlx::query("DELETE FROM github_outbox WHERE person = ? AND repo = ? AND issue = ? AND state = 'waiting' AND begun = 0").bind(&person).bind(repo).bind(number).execute(&mut *conn).await?;
        sqlx::query("UPDATE github_issues SET told = 0 WHERE person = ? AND repo = ? AND number = ?").bind(&person).bind(repo).bind(number).execute(&mut *conn).await?;
    }
    let done = sqlx::query(&format!(
        "SELECT r.*, i.number AS issue, i.open AS issue_open, i.commented, t.id AS task, t.number AS task_number
           FROM github_issues i JOIN tasks t ON t.id = i.task JOIN github_repos r ON r.person = i.person AND r.repo = i.repo
          WHERE i.told = 0 AND t.status = 'done' AND r.enabled = 1 AND {HERE}"
    ))
    .fetch_all(&app.hub.read)
    .await?;
    for r in &done {
        let (repo, issue, task): (Repo, i64, String) = (repo_of(r), r.get("issue"), r.get("task"));
        // One that was told before is told again only when it was opened again since.
        let tell = repo.close && (!r.get::<bool, _>("commented") || r.get("issue_open"));
        let body = if tell { words(app, &repo, &task, r.get("task_number")).await? } else { String::new() };
        let mut conn = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        if tell {
            sqlx::query("INSERT OR IGNORE INTO github_outbox (id, person, repo, issue, body, created_at) VALUES (?, ?, ?, ?, ?, ?)")
                .bind(new_id())
                .bind(&repo.person)
                .bind(repo.repo)
                .bind(issue)
                .bind(body)
                .bind(now_ms())
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE github_issues SET told = 1 WHERE person = ? AND repo = ? AND number = ?").bind(&repo.person).bind(repo.repo).bind(issue).execute(&mut *tx).await?;
        tx.commit().await?;
        drop(conn);
        if tell {
            show(app, &repo.person, &task).await?;
        }
    }
    Ok(())
}

/// What the issue is told: that the task is done, and the bot's last report where the person wants that read there.
async fn words(app: &App, repo: &Repo, task: &str, number: i64) -> anyhow::Result<String> {
    let mut out = Text::with(Key::GithubDone, [("number", number.to_string())]).render(app.locale_of(&repo.person));
    if repo.report {
        let said: Option<String> = sqlx::query_scalar("SELECT text FROM task_comments WHERE task = ? AND bot IS NOT NULL AND github = 0 ORDER BY created_at DESC, rowid DESC LIMIT 1")
            .bind(task)
            .fetch_optional(&app.hub.read)
            .await?;
        if let Some(said) = said {
            out = format!("{out}\n\n{}", plain(&said));
        }
    }
    Ok(out)
}

/// A report as others may read it: without secrets, and with no name in it that GitHub would write to.
fn plain(said: &str) -> String {
    let kept = crate::redact::redact(said, &[]).replace("<!--", "<! --").replace('@', "@\u{200b}");
    let cut: String = kept.chars().take(REPORT).collect();
    if cut.len() < kept.len() { format!("{cut}…") } else { cut }
}

fn mark(id: &str) -> String {
    format!("<!-- openrustbot:{id} -->")
}

async fn send(app: &App, id: &str) -> anyhow::Result<()> {
    // Held to the end: a look that finds the issue closed meanwhile would tell the task so, as if someone else had.
    let _held = app.github.writing.lock().await;
    let row = sqlx::query(
        "SELECT r.*, o.issue, o.body, o.begun, o.commented, o.tries, o.created_at AS asked_at, i.task, i.open AS issue_open, COALESCE(t.status, '') AS status
           FROM github_outbox o JOIN github_repos r ON r.person = o.person AND r.repo = o.repo
           JOIN github_issues i ON i.person = o.person AND i.repo = o.repo AND i.number = o.issue
           LEFT JOIN tasks t ON t.id = i.task WHERE o.id = ? AND o.state = 'waiting'",
    )
    .bind(id)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some(r) = row else { return Ok(()) };
    let (repo, issue, task): (Repo, i64, String) = (repo_of(&r), r.get("issue"), r.get("task"));
    if !r.get::<bool, _>("begun") && r.get::<&str, _>("status") != "done" {
        sqlx::query("DELETE FROM github_outbox WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await?;
        return Ok(());
    }
    let told = match api_of(app, &repo).await {
        Ok(Some(api)) => tell(app, &api, &repo, id, &r).await?,
        Ok(None) => Err(("connection", String::new(), None)),
        Err(e) => Err(("unreachable", format!("{e:#}"), None)),
    };
    match told {
        Ok(()) => {
            let mut conn = app.hub.writer().await;
            let mut tx = sqlx::Connection::begin(&mut *conn).await?;
            sqlx::query("UPDATE github_outbox SET state = 'sent', error = NULL WHERE id = ?").bind(id).execute(&mut *tx).await?;
            sqlx::query("UPDATE github_issues SET open = 0, commented = 1 WHERE person = ? AND repo = ? AND number = ?").bind(&repo.person).bind(repo.repo).bind(issue).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        Err((problem, detail, until)) => {
            let now = now_ms();
            let tries: i64 = r.get("tries");
            let next = until.unwrap_or(now + (FIRST_WAIT << (tries * 2).clamp(0, 9)).min(super::WAIT_MAX));
            let over = problem == "gone" || now - r.get::<i64, _>("asked_at") > GIVE_UP;
            let why = problem_words(problem, &detail).render(app.locale_of(&repo.person));
            if over || tries + 1 == super::TOLD_AFTER {
                tracing::warn!("a GitHub issue could not be told that its task is done ({problem}): {detail}");
            }
            sqlx::query("UPDATE github_outbox SET state = ?, error = ?, tries = tries + 1, next_at = ? WHERE id = ?")
                .bind(if over { "gave_up" } else { "waiting" })
                .bind(why)
                .bind(next)
                .bind(id)
                .execute(&mut *app.hub.writer().await)
                .await?;
        }
    }
    show(app, &repo.person, &task).await?;
    super::changed(app, &repo.person).await
}

/// Why it was not told: the kind, what GitHub said, and when it may be asked again.
type Untold = (&'static str, String, Option<i64>);

async fn tell(app: &App, api: &super::Api<'_>, repo: &Repo, id: &str, r: &sqlx::sqlite::SqliteRow) -> anyhow::Result<Result<(), Untold>> {
    let failed = |t: Trouble| {
        let until = if let Trouble::Limited(until) = &t { Some(*until) } else { None };
        let (word, detail) = problem_of(&t);
        Ok(Err((word, detail.to_owned(), until)))
    };
    let issue: i64 = r.get("issue");
    let path = format!("/repositories/{}/issues/{issue}", repo.repo);
    if !r.get::<bool, _>("commented") {
        let begun: bool = r.get("begun");
        let there = if begun {
            match arrived(api, &path, id, r.get("asked_at")).await {
                Ok(there) => there,
                Err(t) => return failed(t),
            }
        } else {
            sqlx::query("UPDATE github_outbox SET begun = 1 WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await?;
            false
        };
        if !there {
            let body = json!({ "body": format!("{}\n\n{}", r.get::<String, _>("body"), mark(id)) });
            if let Err(t) = api.call(Method::POST, &format!("{path}/comments"), Some(&body), None).await {
                return failed(t);
            }
        }
        sqlx::query("UPDATE github_outbox SET commented = 1 WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await?;
    }
    if r.get("issue_open")
        && let Err(t) = api.call(Method::PATCH, &path, Some(&json!({ "state": "closed", "state_reason": "completed" })), None).await
    {
        return failed(t);
    }
    tracing::debug!(issue = address(&repo.name, "issues", issue), "an issue was told that its task is done");
    Ok(Ok(()))
}

/// Whether the comment is on the issue already, though its sending was cut off.
async fn arrived(api: &super::Api<'_>, path: &str, id: &str, asked_at: i64) -> Result<bool, Trouble> {
    // The two clocks may differ.
    let since = super::read::time_of(asked_at - 3_600_000);
    let found = api.get(&format!("{path}/comments?since={since}&per_page=100"), None).await?.body.unwrap_or_default();
    let mark = mark(id);
    Ok(found.as_array().into_iter().flatten().any(|c| c["body"].as_str().unwrap_or_default().contains(&mark)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_report_calls_nobody_and_hides_nothing() {
        let said = super::plain("Asked @ada. <!-- hidden -->");
        assert!(!said.contains("@ada") && said.contains("ada"), "{said}");
        assert!(!said.contains("<!--"), "{said}");
        assert!(super::plain(&"x".repeat(9_000)).chars().count() <= super::REPORT + 1);
    }
}
