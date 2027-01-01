//! Bringing bots over from an export of another bot app: a ZIP archive, or the folder it was unpacked into, with a
//! manifest (`manifest`) and the bots' files beside it.
//!
//! What the file holds is first read into a [`Plan`], which writes nothing; the preview a person sees before the
//! import is that plan's report, so it cannot promise something else than the import does. The import then writes the
//! plan. Every id is made from the person, the file's own id and the kind of record, so the same file, or a newer export
//! of the same bots, adds only what is not here yet and changes nothing the person has changed since.

mod manifest;
mod map;
mod report;
mod schedules;
mod skill_text;
pub mod source;
mod write;

use crate::App;
use crate::hub::Imported;
pub use report::Report;
use source::Source;
use std::path::Path;

/// The file is not an export this server reads.
#[derive(Debug, thiserror::Error)]
#[error("this is not an export of bots this server can read")]
pub struct NotATransfer;

/// The file was made by a version that writes another format.
#[derive(Debug, thiserror::Error)]
#[error("this export was made by a newer version of its app than this server can read")]
pub struct NewerTransfer;

/// The disk has too little room for the files.
#[derive(Debug, thiserror::Error)]
#[error("the files need {needed} bytes more than the disk has to spare")]
pub struct NoRoom {
    pub needed: u64,
}

/// What an import would write, and what it would leave.
#[derive(Default)]
pub struct Plan {
    data: Imported,
    skills: Vec<Skill>,
    files: Vec<File>,
    connections: Vec<Connection>,
    facts: Vec<report::Line>,
}

struct Skill {
    bot: String,
    folder: String,
    text: String,
    /// The files beside its `SKILL.md`.
    files: Vec<File>,
}

/// A file to copy: its name in the transfer, and where it goes under the folder it is for.
struct File {
    from: String,
    /// The bot whose folder it is in; none for the folder the person's bots share.
    bot: Option<String>,
    to: Vec<String>,
    size: u64,
    executable: bool,
}

struct Connection {
    name: String,
    url: String,
}

/// What a person reads before they say yes.
pub struct Preview {
    pub report: Report,
    /// The files of the bots' folders, which come over only when asked for.
    pub files: usize,
    pub bytes: u64,
}

/// Reads what the file holds for `owner`. Plain, long work: not for the threads that answer requests.
fn planned(path: &Path, owner: &str) -> anyhow::Result<(Source, Plan)> {
    let mut source = Source::open(path)?;
    let manifest = manifest::read(&mut source)?;
    let plan = map::plan(&mut source, manifest, owner)?;
    Ok((source, plan))
}

/// What importing the file would do. Nothing is written.
pub fn preview(path: &Path, owner: &str) -> anyhow::Result<Preview> {
    let (_, plan) = planned(path, owner)?;
    Ok(Preview { files: plan.files.len(), bytes: plan.files.iter().map(|f| f.size).sum(), report: Report::before(plan) })
}

/// Imports the file for the server's owner; with `files`, the bots' folders and the shared one too.
pub async fn import(app: &std::sync::Arc<App>, path: &Path, files: bool) -> anyhow::Result<Report> {
    let (path, owner, data_dir) = (path.to_owned(), app.owner.id.clone(), app.config.data_dir.clone());
    let (source, plan) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let (source, mut plan) = planned(&path, &owner)?;
        if !files {
            plan.facts.splice(0..0, report::folders(&plan));
            plan.files.clear();
        }
        // Before the first record: a disk filled halfway would stop the whole server, not only the import.
        write::check_room(&plan, &data_dir, &owner)?;
        Ok((source, plan))
    })
    .await??;
    write::write(app, source, plan).await
}
