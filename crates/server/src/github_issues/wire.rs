//! The repositories of a bot over the API: only its owner reads and sets them, and each change is in the access log.

use super::read::{Trouble, repo_name, time_of};
use super::{COLUMNS, Repo, accounts, api, changed, hook, problem_of, problem_words, repo_of};
use crate::App;
use crate::api::{AppState, Body, Failure, bad, body, own_bot, who_is};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use i18n::{Key, Text};
use protocol::{Bot, ConnectionStatus, EditGithubRepo, ErrorCode, GithubAccount, GithubRepo, GithubRepos, GithubWebhook, NewGithubRepo, Person};
use sqlx::Row;

/// The most repositories on one person's board.
const REPOS: i64 = 20;
const LABELS: usize = 20;

pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, patch, post};
    axum::Router::new()
        .route("/api/bots/{bot}/github-repos", get(list).post(create))
        .route("/api/bots/{bot}/github-repos/{repo}", patch(edit).delete(remove))
        .route("/api/bots/{bot}/github-repos/{repo}/look", post(look))
        .route("/api/bots/{bot}/github-repos/{repo}/webhook", post(open_webhook).delete(close_webhook))
}

fn gone() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchGithubRepo.into())
}

async fn of_bot(app: &App, me: &Person, bot: &str, id: Option<&str>) -> anyhow::Result<Vec<GithubRepo>> {
    let rows = sqlx::query(
        "SELECT r.*, r.secret IS NOT NULL AS webhook,
                (SELECT COUNT(*) FROM github_outbox o WHERE o.person = r.person AND o.repo = r.repo AND o.state = 'waiting') AS waiting
           FROM github_repos r WHERE r.person = ?1 AND r.bot = ?2 AND (?3 IS NULL OR r.id = ?3) ORDER BY r.created_at, r.id",
    )
    .bind(&me.id)
    .bind(bot)
    .bind(id)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let repo = repo_of(r);
            let enabled: bool = r.get("enabled");
            let detail = r.get::<Option<String>, _>("detail").unwrap_or_default();
            GithubRepo {
                problem: repo.problem.as_deref().filter(|_| enabled).map(|p| problem_words(p, &detail).render(app.locale_of(&me.id))),
                id: repo.id,
                bot: repo.bot,
                connection: repo.connection,
                name: repo.name,
                labels: repo.labels,
                start: repo.start,
                close: repo.close,
                report: repo.report,
                merged_done: repo.merged_done,
                enabled,
                webhook: r.get("webhook"),
                polled_at: r.get("polled_at"),
                next_at: r.get::<Option<i64>, _>("next_at").filter(|at| enabled && *at > 0),
                waiting: r.get::<i64, _>("waiting") as u32,
                created_at: repo.created_at,
            }
        })
        .collect())
}

/// The repository `id` of the bot, which has to be the person's own.
async fn own(app: &App, me: &Person, bot: &str, id: &str) -> Result<(Bot, Repo), Failure> {
    let bot = own_bot(app, me, bot).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM github_repos WHERE id = ? AND person = ? AND bot = ?"))
        .bind(id)
        .bind(&me.id)
        .bind(&bot.id)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or_else(gone)?;
    Ok((bot, repo_of(&row)))
}

async fn one(app: &App, me: &Person, bot: &str, id: &str) -> Result<Json<GithubRepo>, Failure> {
    Ok(Json(of_bot(app, me, bot, Some(id)).await?.pop().ok_or_else(gone)?))
}

/// The labels as they are kept: trimmed, none twice.
fn cleaned(labels: &[String]) -> Result<Vec<String>, Failure> {
    let mut out: Vec<String> = vec![];
    for l in labels.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if !out.iter().any(|o| o.to_lowercase() == l.to_lowercase()) {
            out.push(l.to_owned());
        }
    }
    if out.len() > LABELS || out.iter().any(|l| l.chars().count() > 100 || l.chars().any(char::is_control)) {
        return Err(bad(Text::with(Key::GithubLabels, [("max", LABELS.to_string())])));
    }
    Ok(out)
}

/// The connection asked for, or the first the bot may use; signed in, as the repository is looked up with it.
async fn account(app: &App, me: &Person, bot: &Bot, wanted: Option<&str>) -> Result<crate::connections::Row, Failure> {
    let mut found = accounts(app, &me.id, &bot.id).await?.into_iter().filter(|c| c.status == ConnectionStatus::Connected);
    match wanted.filter(|w| !w.is_empty()) {
        Some(id) => found.find(|c| c.id == id),
        None => found.next(),
    }
    .ok_or_else(|| bad(Key::GithubNoConnection))
}

/// GitHub's number and own name for what the person wrote.
async fn looked_up(app: &App, row: &crate::connections::Row, given: &str) -> Result<(i64, String), Failure> {
    let name = repo_name(given).ok_or_else(|| bad(Key::GithubRepoName))?;
    let api = api(app, row).await.map_err(|_| bad(Key::GithubNoConnection))?;
    let mut found = api.get(&format!("/repos/{name}"), None).await;
    // Renamed: GitHub answers with the number it has.
    if let Err(Trouble::Refused(url)) = &found
        && let Some(id) = url.rsplit_once("/repositories/").and_then(|(_, id)| id.parse::<i64>().ok())
    {
        found = api.get(&format!("/repositories/{id}"), None).await;
    }
    let body = match found {
        Ok(r) => r.body.unwrap_or_default(),
        Err(Trouble::Gone) => return Err(bad(Text::with(Key::GithubNoRepo, [("name", name)]))),
        Err(t) => {
            let (word, detail) = problem_of(&t);
            return Err(bad(problem_words(word, detail)));
        }
    };
    let full = body.get("full_name").and_then(serde_json::Value::as_str).and_then(repo_name);
    match (body.get("id").and_then(serde_json::Value::as_i64), full) {
        (Some(id), Some(full)) => Ok((id, full)),
        _ => Err(bad(Text::with(Key::GithubNoRepo, [("name", name)]))),
    }
}

async fn note(app: &App, me: &Person, bot: &Bot, name: &str, fields: &[String]) {
    crate::access_log::record(app, Some(&who_is(me)), "bot.github", &bot.id, Some(&format!("{} · {name}", bot.name)), fields).await;
}

async fn list(State(app): State<AppState>, Extension(me): Extension<Person>, Path(bot): Path<String>) -> Result<Json<GithubRepos>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let accounts = accounts(&app, &me.id, &bot.id).await?.into_iter().filter(|c| c.status == ConnectionStatus::Connected).map(|c| GithubAccount { id: c.id, name: c.name }).collect();
    Ok(Json(GithubRepos { repos: of_bot(&app, &me, &bot.id, None).await?, accounts }))
}

async fn create(State(app): State<AppState>, Extension(me): Extension<Person>, Path(bot): Path<String>, b: Body<NewGithubRepo>) -> Result<Json<GithubRepo>, Failure> {
    let new = body(b)?;
    let bot = own_bot(&app, &me, &bot).await?;
    let labels = cleaned(&new.labels)?;
    let row = account(&app, &me, &bot, new.connection.as_deref()).await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM github_repos WHERE person = ?").bind(&me.id).fetch_one(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if count >= REPOS {
        return Err(bad(Text::with(Key::GithubReposFull, [("max", REPOS.to_string())])));
    }
    let (repo, name) = looked_up(&app, &row, &new.repo).await?;
    let (id, now) = (crate::new_id(), crate::now_ms());
    let made = sqlx::query(
        "INSERT OR IGNORE INTO github_repos (id, person, bot, connection, repo, name, labels, start, close, report, merged_done, since, backfill, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&me.id)
    .bind(&bot.id)
    .bind(&row.id)
    .bind(repo)
    .bind(&name)
    .bind(serde_json::to_string(&labels).map_err(anyhow::Error::from)?)
    .bind(new.start)
    .bind(new.close.unwrap_or(true))
    .bind(new.report)
    .bind(new.merged_done.unwrap_or(true))
    .bind(time_of(now))
    .bind(new.backfill.then_some(1i64))
    .bind(now)
    .execute(&mut *app.hub.writer().await)
    .await
    .map_err(anyhow::Error::from)?;
    if made.rows_affected() == 0 {
        return Err(bad(Text::with(Key::GithubRepoTwice, [("name", name)])));
    }
    // A pull request merged before it was taken off the board is not acted on when it comes back.
    sqlx::query("UPDATE github_pulls SET acted = 1 WHERE person = ? AND repo = ?").bind(&me.id).bind(repo).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    note(&app, &me, &bot, &name, &crate::access_log::fields_of(&new)).await;
    changed(&app, &me.id).await?;
    app.github.now.notify_one();
    one(&app, &me, &bot.id, &id).await
}

async fn edit(State(app): State<AppState>, Extension(me): Extension<Person>, Path((bot, id)): Path<(String, String)>, b: Body<EditGithubRepo>) -> Result<Json<GithubRepo>, Failure> {
    let change = body(b)?;
    let (bot, repo) = own(&app, &me, &bot, &id).await?;
    let labels = change.labels.as_deref().map(cleaned).transpose()?.unwrap_or(repo.labels);
    let connection = match change.connection.as_deref() {
        Some(wanted) => {
            let row = account(&app, &me, &bot, Some(wanted)).await?;
            // Another account may not see it, or see another repository by that name.
            let (number, _) = looked_up(&app, &row, &repo.name).await?;
            if number != repo.repo {
                return Err(bad(Text::with(Key::GithubNoRepo, [("name", repo.name)])));
            }
            Some(row.id)
        }
        None => repo.connection,
    };
    // Read at once with what changed.
    sqlx::query("UPDATE github_repos SET connection = ?, labels = ?, start = ?, close = ?, report = ?, merged_done = ?, enabled = COALESCE(?, enabled), etag = NULL, failures = 0, next_at = 0 WHERE id = ?")
        .bind(connection)
        .bind(serde_json::to_string(&labels).map_err(anyhow::Error::from)?)
        .bind(change.start.unwrap_or(repo.start))
        .bind(change.close.unwrap_or(repo.close))
        .bind(change.report.unwrap_or(repo.report))
        .bind(change.merged_done.unwrap_or(repo.merged_done))
        .bind(change.enabled)
        .bind(&id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    note(&app, &me, &bot, &repo.name, &crate::access_log::fields_of(&change)).await;
    changed(&app, &me.id).await?;
    app.github.now.notify_one();
    one(&app, &me, &bot.id, &id).await
}

/// Takes the repository off the board. Its tasks stay, and so does what is known of its issues.
async fn remove(State(app): State<AppState>, Extension(me): Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let (bot, repo) = own(&app, &me, &bot, &id).await?;
    {
        let mut conn = app.hub.writer().await;
        sqlx::query("DELETE FROM github_outbox WHERE person = ? AND repo = ? AND state = 'waiting'").bind(&me.id).bind(repo.repo).execute(&mut *conn).await.map_err(anyhow::Error::from)?;
        sqlx::query("DELETE FROM github_repos WHERE id = ?").bind(&id).execute(&mut *conn).await.map_err(anyhow::Error::from)?;
    }
    note(&app, &me, &bot, &repo.name, &["removed".to_owned()]).await;
    changed(&app, &me.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn look(State(app): State<AppState>, Extension(me): Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let (_, repo) = own(&app, &me, &bot, &id).await?;
    // Not while GitHub asked to be left alone.
    if repo.problem.as_deref() != Some("limited") {
        sqlx::query("UPDATE github_repos SET next_at = 0 WHERE id = ?").bind(&id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
        app.github.now.notify_one();
    }
    Ok(StatusCode::ACCEPTED)
}

async fn open_webhook(State(app): State<AppState>, Extension(me): Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<Json<GithubWebhook>, Failure> {
    let (bot, repo) = own(&app, &me, &bot, &id).await?;
    let secret = crate::oauth::random_token();
    set_secret(&app, &id, Some(app.secrets.seal(&secret, &hook::bound(&id)))).await?;
    note(&app, &me, &bot, &repo.name, &["webhook".to_owned()]).await;
    changed(&app, &me.id).await?;
    Ok(Json(GithubWebhook { path: super::CALL_PATH.replace("{repo}", &id), secret }))
}

async fn close_webhook(State(app): State<AppState>, Extension(me): Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let (bot, repo) = own(&app, &me, &bot, &id).await?;
    set_secret(&app, &id, None).await?;
    note(&app, &me, &bot, &repo.name, &["webhook".to_owned()]).await;
    changed(&app, &me.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_secret(app: &App, id: &str, sealed: Option<Vec<u8>>) -> anyhow::Result<()> {
    sqlx::query("UPDATE github_repos SET secret = ? WHERE id = ?").bind(sealed).bind(id).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}
