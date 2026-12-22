//! `POST /api/files/{file}/cells`: cells of a workbook a person changed by hand while looking at it. As with a bot's
//! own edit (`documents::office`), only the cells named are touched and the file itself is never written over: the
//! changed one is a new file of the person's, which goes with their next message, so the bot is told of the change
//! instead of finding a file it works on different under its hands.

use crate::App;
use crate::api::Failure;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ErrorCode, FileInfo, Person, SheetEdit};
use std::sync::Arc;

/// The most cells one request changes: more than a person types, and a paste of a small table.
const CELLS_MAX: usize = 1_000;

pub(crate) async fn change_cells(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(edit): Json<SheetEdit>,
) -> Result<Json<FileInfo>, Failure> {
    let refused = || Failure(StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::BadRequest, Key::CellNotChanged.into());
    let Some((info, path)) = crate::files::get(&app, &me.id, &id).await? else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into()));
    };
    if edit.cells.is_empty() || edit.cells.len() > CELLS_MAX {
        return Err(refused());
    }
    let data = tokio::fs::read(&path).await.map_err(anyhow::Error::from)?;
    let made = match crate::documents::office::set_cells(data, edit.sheet, edit.cells).await {
        Ok(made) => made,
        Err(why) => {
            tracing::info!("a person's cell edit was refused: {why:#}");
            return Err(refused());
        }
    };
    match crate::files::save(&app, &me.id, &info.name, Some(&info.mime), made.into()).await {
        Ok(new) => Ok(Json(new)),
        Err(crate::files::Refused::TooLarge) => {
            Err(Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::FileTooLarge, [("mb", (crate::files::MAX_BYTES >> 20).to_string())])))
        }
        Err(crate::files::Refused::DayFull) => {
            Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::BadRequest, Text::with(Key::FileDayFull, [("gb", (crate::files::DAY_BYTES >> 30).to_string())])))
        }
        Err(crate::files::Refused::BadName | crate::files::Refused::Empty) => Err(refused()),
        Err(crate::files::Refused::Other(e)) => Err(e.into()),
    }
}
