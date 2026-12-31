//! GitHub's own calls, for a server it can reach: signed with the repository's secret, each taken once, and read as the
//! same issue or pull request a look would have found. What a call leaves out or brings late, the next look mends.

use super::read::{Issue, Pull};
use super::{COLUMNS, Repo, issue_seen, pull_seen, repo_of};
use crate::api::{AppState, Failure};
use crate::hook_calls;
use crate::hook_signature::{delivery, event_header, holds};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use i18n::Key;
use protocol::ErrorCode;
use serde_json::{Value, json};
use sqlx::Row;

pub(crate) const CALL_PATH: &str = "/api/hooks/github/{repo}";
/// GitHub sends a call again for days at most.
const KEEP: i64 = 14 * 86_400_000;

/// What a repository's secret is sealed to: its row, so it opens nowhere else.
pub(super) fn bound(id: &str) -> Vec<u8> {
    format!("openrustbot github repo\0{id}").into_bytes()
}

pub(crate) async fn called(State(app): State<AppState>, Path(id): Path<String>, headers: HeaderMap, sent: axum::body::Body) -> Result<Response, Failure> {
    let gone = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchGithubRepo.into());
    let row = sqlx::query(&format!("SELECT {COLUMNS}, secret, enabled FROM github_repos WHERE id = ? AND secret IS NOT NULL"))
        .bind(&id)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or_else(gone)?;
    let repo = repo_of(&row);
    if !hook_calls::owner_here(&app, &repo.person).await? || app.hub.is_guest(&repo.person) {
        return Err(gone());
    }
    let bytes = hook_calls::body(sent).await?;
    let secret = app.secrets.open(row.get("secret"), &bound(&id)).ok_or_else(|| anyhow::anyhow!("the secret of a GitHub address does not open"))?;
    if holds(&secret, &headers, &bytes, crate::now_ms() / 1000).is_none() {
        return Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::WebhookSignature.into()));
    }
    if hook_calls::is_ping(&headers) {
        return Ok(hook_calls::pong());
    }
    let ignored = || (StatusCode::OK, axum::Json(json!({ "ignored": true }))).into_response();
    let event = event_header(&headers).unwrap_or_default();
    if !row.get::<bool, _>("enabled") || !matches!(event.as_str(), "issues" | "pull_request") {
        return Ok(ignored());
    }
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if body.pointer("/repository/id").and_then(Value::as_i64) != Some(repo.repo) {
        return Ok(ignored());
    }
    let Some(delivery) = delivery(&headers, &bytes).filter(|d| d.len() <= 200) else { return Ok(ignored()) };
    let now = crate::now_ms();
    let first = {
        let mut conn = app.hub.writer().await;
        sqlx::query("DELETE FROM github_deliveries WHERE at < ?").bind(now - KEEP).execute(&mut *conn).await.map_err(anyhow::Error::from)?;
        sqlx::query("INSERT OR IGNORE INTO github_deliveries (repo, delivery, at) VALUES (?, ?, ?)")
            .bind(&id)
            .bind(&delivery)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(anyhow::Error::from)?
            .rows_affected()
            == 1
    };
    if !first {
        return Ok(hook_calls::repeated());
    }
    // In a task of its own, so a sender that hangs up does not leave it half taken.
    let on = app.clone();
    let taking = tokio::spawn(async move {
        let app = on;
        let taken = take(&app, &repo, &event, &body).await;
        if taken.is_err() {
            // Its next try is a new one.
            sqlx::query("DELETE FROM github_deliveries WHERE repo = ? AND delivery = ?").bind(&id).bind(&delivery).execute(&mut *app.hub.writer().await).await?;
        }
        taken
    });
    taking.await.map_err(anyhow::Error::from)??;
    app.github.now.notify_one();
    Ok((StatusCode::ACCEPTED, axum::Json(json!({ "taken": true }))).into_response())
}

async fn take(app: &crate::App, repo: &Repo, event: &str, body: &Value) -> anyhow::Result<()> {
    if event == "issues" {
        // One deleted or moved away is not there to be made a task of.
        if matches!(body["action"].as_str(), Some("deleted" | "transferred")) {
            return Ok(());
        }
        if let Some(issue) = Issue::of(&body["issue"]) {
            issue_seen(app, repo, &issue, false).await?;
        }
    } else if let Some(pull) = Pull::of(&body["pull_request"]) {
        pull_seen(app, repo, &pull).await?;
    }
    Ok(())
}
