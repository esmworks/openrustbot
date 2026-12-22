//! What a person hears of: questions, approvals, failed work, routines and answers, each for all their bots and, as an
//! exception, for one. It holds on their phones and on their computers; a phone's own level and a muted bot still
//! keep more quiet.

use crate::App;
use crate::access::Caller;
use crate::api::{Failure, bad};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{ErrorCode, NoticeChoice, NoticeKind};
use sqlx::Row;

fn name(kind: NoticeKind) -> Option<&'static str> {
    match kind {
        NoticeKind::Question => Some("question"),
        NoticeKind::Approval => Some("approval"),
        NoticeKind::Error => Some("error"),
        NoticeKind::Routine => Some("routine"),
        NoticeKind::Reply => Some("reply"),
        NoticeKind::Unknown => None,
    }
}

pub(crate) async fn chosen(app: &App, person: &str) -> anyhow::Result<Vec<NoticeChoice>> {
    let rows = sqlx::query("SELECT kind, bot, told FROM push_kinds WHERE person = ? ORDER BY bot, kind").bind(person).fetch_all(&app.hub.read).await?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let kind = NoticeKind::ALL.into_iter().find(|k| name(*k) == Some(r.get::<&str, _>(0)))?;
            Some(NoticeChoice { kind, bot: r.get(1), on: r.get(2) })
        })
        .collect())
}

/// `PUT /api/push/choices`: every choice the person has then.
pub async fn choose(app: &App, caller: &Caller, given: protocol::EditNoticeChoice) -> Result<Vec<NoticeChoice>, Failure> {
    let person = &caller.person.id;
    // A kind a newer app names is not kept rather than kept as something else.
    let Some(kind) = name(given.kind) else { return Err(bad(Key::PushUnknownKind)) };
    if given.bot.as_ref().is_some_and(|bot| app.hub.use_of(person, bot).is_none()) {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into()));
    }
    {
        let mut w = app.hub.writer().await;
        let done = match given.on {
            Some(on) => {
                sqlx::query("INSERT INTO push_kinds (person, bot, kind, told) VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET told = excluded.told")
                    .bind(person)
                    .bind(&given.bot)
                    .bind(kind)
                    .bind(on)
                    .execute(&mut *w)
                    .await
            }
            None => sqlx::query("DELETE FROM push_kinds WHERE person = ? AND bot IS ? AND kind = ?").bind(person).bind(&given.bot).bind(kind).execute(&mut *w).await,
        };
        done.map_err(anyhow::Error::from)?;
    }
    // Their open apps go by the choices themselves, whichever of them this one was made in.
    app.hub.publish(protocol::ServerMsg::NoticeChoicesChanged { person: person.clone() });
    Ok(chosen(app, person).await?)
}

/// Whether `person` hears of this from `bot`. When it cannot be read they do: a notice too many is better than one that
/// never comes.
pub(crate) async fn told(app: &App, person: &str, kind: NoticeKind, bot: Option<&str>) -> bool {
    chosen(app, person).await.map_or(true, |choices| protocol::notice_told(&choices, kind, bot))
}

/// What the answer of `turn` is about: a routine's run, whichever chat it writes to, or the person's own words, those
/// written in a routine's chat among them.
pub(crate) async fn of_answer(app: &App, turn: Option<&str>) -> NoticeKind {
    let routine: Result<bool, _> = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(turn).fetch_one(&app.hub.read).await;
    if routine.unwrap_or(false) { NoticeKind::Routine } else { NoticeKind::Reply }
}
