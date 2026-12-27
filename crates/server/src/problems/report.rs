//! Sending a problem to those who make OpenRustBot, once the owner has read what goes and agreed. It goes through the
//! account service this server is linked to, and only to openrustbot.com's: another's is someone else's. The service says
//! whether it takes reports, so the app offers none where they would go nowhere.

use crate::access::{Caller, Kind};
use crate::api::{Body, Failure, body};
use crate::{App, now_ms};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, routing};
use i18n::{Key, Text};
use protocol::{ErrorCode, ProblemReport};
use std::sync::Arc;
use std::time::Duration;

const PATH: &str = "/v1/host/reports";
/// The longest report, in characters.
pub(super) const LONGEST: usize = 4000;
/// How long the service's word on whether it takes reports holds, and how long it is waited for: the page of problems
/// waits with it.
const HOLDS_MS: i64 = 10 * 60_000;
const WAIT: Duration = Duration::from_secs(3);

fn bad(why: impl Into<Text>) -> Failure {
    Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, why.into())
}

/// Where reports go and this server's token there.
async fn service(app: &App) -> Option<(String, String)> {
    let state = app.link.lock().await;
    let link = state.link.as_ref().filter(|l| l.kind == Kind::Openrustbot)?;
    let ours = link.service == crate::hosted::DEFAULT_SERVICE || app.config.reports.as_ref() == Some(&link.service);
    ours.then(|| (link.service.clone(), link.secret.clone()))
}

/// Whether a report can be sent now, asked of the service at most once in a while.
pub(super) async fn taken(app: &App) -> bool {
    let Some((service, token)) = service(app).await else { return false };
    let now = now_ms();
    if let Some((_, takes)) = app.problems.lock().await.reports.filter(|(at, _)| now - at < HOLDS_MS) {
        return takes;
    }
    let takes = app.http.get(format!("{service}{PATH}")).bearer_auth(token).timeout(WAIT).send().await.is_ok_and(|r| r.status().is_success());
    app.problems.lock().await.reports = Some((now, takes));
    takes
}

/// `POST /api/problems/report`. Exactly the words the owner was shown go, not the problem by its id: it may have
/// changed since.
async fn send(State(app): State<Arc<App>>, Extension(caller): Extension<Caller>, b: Body<ProblemReport>) -> Result<StatusCode, Failure> {
    super::owner(&caller)?;
    let report = body(b)?;
    if report.text.trim().is_empty() || report.text.chars().count() > LONGEST {
        return Err(bad(Key::ProblemsReportLength));
    }
    let Some((service, token)) = service(&app).await else { return Err(bad(Key::NotLinkedOpenrustbot)) };
    let unreachable = |why: String| bad(Text::with(Key::AccountServiceUnreachable, [("why", why)]));
    let answer = app.http.post(format!("{service}{PATH}")).bearer_auth(token).json(&report).send().await.map_err(|e| unreachable(e.to_string()))?;
    match answer.status() {
        s if s.is_success() => Ok(StatusCode::NO_CONTENT),
        StatusCode::TOO_MANY_REQUESTS => Err(bad(Key::AccountServiceBusy)),
        s => Err(bad(Text::with(Key::AccountServiceSaid, [("why", s.to_string())]))),
    }
}

pub(super) fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/problems/report", routing::post(send))
}
