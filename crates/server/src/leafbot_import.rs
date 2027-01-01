//! A Leaf Bot backup imported from an app instead of the command line: the owner sends the file, then its password,
//! and reads the report once the import is done. One import runs at a time, of whatever kind (`transfer_import` brings
//! another and shares what keeps and runs them here). The file is kept only until it is read, or for an hour when the
//! import is never started; the password is never written down.

use crate::App;
use crate::access::Caller;
use crate::api::{Body, Failure, body};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use futures_util::StreamExt;
use i18n::{Key, Locale, Text};
use protocol::account::Role;
use protocol::{ErrorCode, LeafbotImport, LeafbotImportState, LeafbotUpload, StartLeafbotImport};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// How long a file sent waits for its import to be started.
const KEEP_UPLOAD: Duration = Duration::from_secs(60 * 60);
const UPLOAD_PREFIX: &str = ".leafbot-upload-";
const WORK_PREFIX: &str = ".leafbot-import";
/// The largest backup taken: what the importer unpacks at most.
const MAX_UPLOAD: u64 = 64 << 30;

/// The backup waiting for its password, and the last import.
#[derive(Default)]
pub struct Imports(std::sync::Mutex<Inner>);

#[derive(Default)]
struct Inner {
    upload: Option<Upload>,
    run: Run,
}

struct Upload {
    id: String,
    path: PathBuf,
    at: Instant,
}

/// What an import reads. An app shows each kind's last import in a place of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Leafbot,
    Transfer,
}

/// What an import did, line by line, in a language.
pub(crate) type Lines = Box<dyn Fn(Locale) -> Vec<String> + Send>;

#[derive(Default)]
enum Run {
    #[default]
    Idle,
    Running(Kind),
    Done(Kind, Lines),
    Failed(Kind, Text),
}

impl Imports {
    /// Takes the backup that waited too long, whose file the caller removes.
    fn expired(inner: &mut Inner) -> Option<PathBuf> {
        if inner.upload.as_ref().is_some_and(|u| u.at.elapsed() >= KEEP_UPLOAD) {
            return inner.upload.take().map(|u| u.path);
        }
        None
    }
}

/// Removes the backups and work folders a run before this one left behind.
pub fn clear_leftovers(data_dir: &Path) -> std::io::Result<()> {
    let Ok(entries) = std::fs::read_dir(data_dir) else { return Ok(()) };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(UPLOAD_PREFIX) {
            std::fs::remove_file(e.path())?;
        } else if name.starts_with(WORK_PREFIX) && e.path().is_dir() {
            std::fs::remove_dir_all(e.path())?;
        }
    }
    Ok(())
}

pub(crate) fn owner_only(caller: &Caller) -> Result<(), Failure> {
    if caller.role != Role::Owner {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::ImportOwnerOnly.into()));
    }
    Ok(())
}

fn busy() -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Busy, Key::ImportBusy.into())
}

pub(crate) async fn remove(path: Option<PathBuf>) {
    if let Some(path) = path {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// Writes a request's body to a file of its own under the data folder; its id and path.
pub(crate) async fn receive(app: &App, b: axum::body::Body) -> Result<(String, PathBuf), Failure> {
    if matches!(app.leafbot_imports.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).run, Run::Running(_)) {
        return Err(busy());
    }
    let id = crate::new_id();
    let path = app.config.data_dir.join(format!("{UPLOAD_PREFIX}{id}"));
    let written = async {
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Only the server reads it: it holds everything the earlier app kept.
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&path).await?;
        let mut size = 0u64;
        let mut stream = b.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow::anyhow!("reading the backup: {e}"))?;
            size += chunk.len() as u64;
            if size > MAX_UPLOAD {
                return Ok(false);
            }
            file.write_all(&chunk).await?;
        }
        file.sync_all().await?;
        anyhow::Ok(true)
    }
    .await;
    match written {
        Ok(true) => Ok((id, path)),
        Ok(false) => {
            remove(Some(path)).await;
            Err(Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::ImportTooLarge, [("gb", (MAX_UPLOAD >> 30).to_string())])))
        }
        Err(e) => {
            remove(Some(path)).await;
            Err(e.into())
        }
    }
}

/// Keeps a file received for the import that names it, in place of one sent before, and removes it when none does in
/// time.
pub(crate) async fn keep(app: &Arc<App>, id: String, path: PathBuf) {
    let before = app.leafbot_imports.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).upload.replace(Upload { id, path, at: Instant::now() });
    remove(before.map(|u| u.path)).await;
    let app = Arc::downgrade(app);
    tokio::spawn(async move {
        tokio::time::sleep(KEEP_UPLOAD).await;
        let Some(app) = app.upgrade() else { return };
        let stale = Imports::expired(&mut app.leafbot_imports.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        remove(stale).await;
    });
}

/// `PUT /api/import/leafbot/file`: keeps the backup the body holds, in place of one sent before.
pub async fn upload(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, b: axum::body::Body) -> Result<Json<LeafbotUpload>, Failure> {
    owner_only(&caller)?;
    let (id, path) = receive(&app, b).await?;
    keep(&app, id.clone(), path).await;
    Ok(Json(LeafbotUpload { upload: id }))
}

/// Runs `work` on the file sent before as `upload`, and keeps what came of it. It runs on after the answer. `told` puts
/// a failure in the person's words.
pub(crate) async fn begin<F>(app: Arc<App>, kind: Kind, upload: &str, work: impl FnOnce(Arc<App>, PathBuf) -> F, told: fn(&anyhow::Error) -> Text) -> Result<StatusCode, Failure>
where
    F: Future<Output = anyhow::Result<Lines>> + Send + 'static,
{
    let (path, stale) = {
        let mut inner = app.leafbot_imports.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(inner.run, Run::Running(_)) {
            return Err(busy());
        }
        let stale = Imports::expired(&mut inner);
        match inner.upload.take_if(|u| u.id == upload) {
            Some(u) => {
                inner.run = Run::Running(kind);
                (Some(u.path), stale)
            }
            None => (None, stale),
        }
    };
    remove(stale).await;
    let Some(path) = path else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::ImportNoUpload.into()));
    };
    let work = tokio::spawn(work(app.clone(), path.clone()));
    tokio::spawn(async move {
        let run = match work.await {
            Ok(Ok(lines)) => Run::Done(kind, lines),
            Ok(Err(e)) => {
                tracing::warn!(error = %format!("{e:#}"), "an import failed");
                Run::Failed(kind, told(&e))
            }
            // The import panicked.
            Err(_) => Run::Failed(kind, Key::Internal.into()),
        };
        remove(Some(path)).await;
        app.leafbot_imports.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).run = run;
    });
    Ok(StatusCode::ACCEPTED)
}

/// `POST /api/import/leafbot`: imports the backup sent before. It runs on after the answer; `GET` follows it.
pub async fn start(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, b: Body<StartLeafbotImport>) -> Result<StatusCode, Failure> {
    owner_only(&caller)?;
    let given = body(b)?;
    let work = |app: Arc<App>, path: PathBuf| async move {
        let report = crate::leafbot::import(&app, &path, &given.password).await?;
        Ok(Box::new(move |locale| report.lines(locale)) as Lines)
    };
    begin(app, Kind::Leafbot, &given.upload, work, failure_text).await
}

/// Why an import failed, in the person's words where the catalog has them.
fn failure_text(e: &anyhow::Error) -> Text {
    if e.downcast_ref::<crate::leafbot::NotABackup>().is_some() {
        return Key::ImportNotABackup.into();
    }
    if e.downcast_ref::<crate::leafbot::WrongPassword>().is_some() {
        return Key::ImportWrongPassword.into();
    }
    if let Some(crate::leafbot::OlderSchema(version)) = e.downcast_ref() {
        return Text::with(Key::ImportOlderSchema, [("version", version.to_string())]);
    }
    Text::Raw(format!("{e:#}"))
}

/// `GET /api/import/leafbot`: the last import, in the language the request asks for.
pub async fn status(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, headers: HeaderMap) -> Result<Json<LeafbotImport>, Failure> {
    owner_only(&caller)?;
    Ok(Json(shown(&app, Kind::Leafbot, locale_of(&app, &caller, &headers)).await))
}

pub(crate) fn locale_of(app: &App, caller: &Caller, headers: &HeaderMap) -> Locale {
    headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|h| h.to_str().ok())
        .map(Locale::from_accept_language)
        .unwrap_or_else(|| app.locale_of(&caller.person.id))
}

/// The last import when it was of this kind.
pub(crate) async fn shown(app: &App, kind: Kind, locale: Locale) -> LeafbotImport {
    let (shown, stale) = {
        let mut inner = app.leafbot_imports.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let stale = Imports::expired(&mut inner);
        let shown = match &inner.run {
            Run::Running(k) if *k == kind => LeafbotImport { state: LeafbotImportState::Running, ..Default::default() },
            Run::Done(k, lines) if *k == kind => LeafbotImport { state: LeafbotImportState::Done, lines: lines(locale), error: None },
            Run::Failed(k, why) if *k == kind => LeafbotImport { state: LeafbotImportState::Failed, lines: vec![], error: Some(why.render(locale)) },
            _ => LeafbotImport { state: LeafbotImportState::Idle, ..Default::default() },
        };
        (shown, stale)
    };
    remove(stale).await;
    shown
}
