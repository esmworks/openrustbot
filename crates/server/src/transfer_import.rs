//! Another bot app's export imported from an app instead of the command line: the owner sends the file and is shown what
//! it would bring, then starts the import or leaves it. Nothing is written before they start it.

use crate::App;
use crate::access::Caller;
use crate::api::{Body, Failure, body};
use crate::leafbot_import::{Kind, Lines, begin, keep, locale_of, owner_only, receive, remove, shown};
use crate::transfer::{NewerTransfer, NoRoom, NotATransfer};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use i18n::{Key, Text};
use protocol::{ErrorCode, LeafbotImport, StartTransferImport, TransferPreview};
use std::path::PathBuf;
use std::sync::Arc;

/// Why a file was not read or an import failed, in the person's words where the catalog has them.
fn failure_text(e: &anyhow::Error) -> Text {
    if e.downcast_ref::<NotATransfer>().is_some() {
        return Key::TransferNotOne.into();
    }
    if e.downcast_ref::<NewerTransfer>().is_some() {
        return Key::TransferNewer.into();
    }
    if let Some(NoRoom { needed }) = e.downcast_ref() {
        return Text::with(Key::TransferNoRoom, [("mb", needed.div_ceil(1 << 20).to_string())]);
    }
    if e.downcast_ref::<zip::result::ZipError>().is_some() {
        return Key::TransferDamaged.into();
    }
    Text::Raw(format!("{e:#}"))
}

/// `PUT /api/import/transfer/file`: keeps the file the body holds, in place of one sent before, and says what it would
/// bring. One that is no export is not kept.
pub async fn upload(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, headers: HeaderMap, b: axum::body::Body) -> Result<Json<TransferPreview>, Failure> {
    owner_only(&caller)?;
    let locale = locale_of(&app, &caller, &headers);
    let (id, path) = receive(&app, b).await?;
    let (file, owner) = (path.clone(), app.owner.id.clone());
    let read = tokio::task::spawn_blocking(move || crate::transfer::preview(&file, &owner)).await.map_err(anyhow::Error::from).flatten();
    match read {
        Ok(found) => {
            keep(&app, id.clone(), path).await;
            Ok(Json(TransferPreview { upload: id, lines: found.report.lines(locale), files: found.files as u64, bytes: found.bytes }))
        }
        Err(e) => {
            remove(Some(path)).await;
            tracing::warn!("a transfer was not read: {e:#}");
            Err(Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, failure_text(&e)))
        }
    }
}

/// `POST /api/import/transfer`: imports the file sent before. It runs on after the answer; `GET` follows it.
pub async fn start(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, b: Body<StartTransferImport>) -> Result<StatusCode, Failure> {
    owner_only(&caller)?;
    let given = body(b)?;
    let work = move |app: Arc<App>, path: PathBuf| async move {
        let report = crate::transfer::import(&app, &path, given.files).await?;
        Ok(Box::new(move |locale| report.lines(locale)) as Lines)
    };
    begin(app, Kind::Transfer, &given.upload, work, failure_text).await
}

/// `GET /api/import/transfer`: the last such import, in the language the request asks for.
pub async fn status(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, headers: HeaderMap) -> Result<Json<LeafbotImport>, Failure> {
    owner_only(&caller)?;
    Ok(Json(shown(&app, Kind::Transfer, locale_of(&app, &caller, &headers)).await))
}
