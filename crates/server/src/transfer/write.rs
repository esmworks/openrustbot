//! Writes a plan. Records go in first, in one transaction; then the files, each only where there is none yet, so an
//! import cut short is finished by running it again; then the connections, which ask other servers.

use super::report::{Counts, Line, Report};
use super::source::Source;
use super::{File, NoRoom, Plan, Skill};
use crate::App;
use i18n::Key;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is left free on the disk for the server itself.
const SPARE: u64 = 1 << 30;

fn root_of(file: &File, data_dir: &Path, owner: &str) -> PathBuf {
    match &file.bot {
        Some(bot) => crate::project_dir::bot_dir(data_dir, bot),
        None => crate::project_dir::shared_dir(data_dir, owner),
    }
}

/// Refuses a plan whose files the disk has no room for. Files that are here already need none.
pub fn check_room(plan: &Plan, data_dir: &Path, owner: &str) -> anyhow::Result<()> {
    let Some(free) = crate::doctor::free_space(data_dir) else { return Ok(()) };
    let missing = |f: &&File| f.to.iter().fold(root_of(f, data_dir, owner), |p, part| p.join(part)).symlink_metadata().is_err();
    let places = crate::skills::PLACES.len() as u64;
    let skills = plan.skills.iter().flat_map(|s| &s.files).map(|f| f.size.saturating_mul(places));
    let needed = plan.files.iter().filter(missing).map(|f| f.size).chain(skills).fold(SPARE, u64::saturating_add);
    if needed > free {
        return Err(NoRoom { needed: needed - free }.into());
    }
    Ok(())
}

pub async fn write(app: &Arc<App>, mut source: Source, plan: Plan) -> anyhow::Result<Report> {
    let owner = app.owner.clone();
    let written = app.hub.import(&owner.id, &plan.data).await?;
    let mut more = vec![];
    let kept = plan.data.bots.len().saturating_sub(written.bots);
    if kept > 0 {
        more.push(Line::say(Key::TransferKept, vec![("count", kept.to_string())]));
    }
    if written.notes_full > 0 {
        more.push(Line::Because { key: Key::ImportNotesLeftOut, values: vec![("count", written.notes_full.to_string())], why: Key::ImportNoteFull.into() });
    }
    if written.notes_unpinned > 0 {
        more.push(Line::say(Key::TransferNotesUnpinned, vec![("count", written.notes_unpinned.to_string())]));
    }

    let (data_dir, person, skills, files) = (app.config.data_dir.clone(), owner.id.clone(), plan.skills, plan.files);
    let (skills, copied) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let mut made = 0;
        for s in &skills {
            made += usize::from(write_skill(&mut source, s, &data_dir)?);
        }
        let mut copied = Copied::default();
        for f in &files {
            copied.count(copy(&mut source, f, root_of(f, &data_dir, &person), &[]), &f.from)?;
        }
        Ok((made, copied))
    })
    .await??;
    if copied.failed > 0 {
        more.push(Line::say(Key::TransferFilesFailed, vec![("count", copied.failed.to_string())]));
    }

    let mut connections = 0;
    let here: Vec<String> = crate::connections::of_person(app, &owner.id).await?.into_iter().map(|c| address(&c.url)).collect();
    for c in plan.connections.into_iter().filter(|c| !here.contains(&address(&c.url))) {
        // One of the catalog is made as the person would pick it there, with the sign-in it needs.
        let known = crate::connection_catalog::entry_at(&c.url);
        let new = protocol::NewConnection {
            catalog: known.map(|e| e.id.clone()),
            name: Some(c.name.clone()),
            url: Some(c.url),
            ..Default::default()
        };
        match crate::connections::create(app, &owner, new).await {
            Ok(_) => connections += 1,
            Err(why) => more.push(Line::Because { key: Key::TransferConnectionFailed, values: vec![("name", c.name)], why: why.2 }),
        }
    }
    let counts = Counts { bots: written.bots, notes: written.notes, skills, routines: written.routines, connections, files: copied.made };
    Ok(Report::after(counts, more, plan.facts))
}

fn address(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

#[derive(Default)]
struct Copied {
    made: usize,
    failed: usize,
}

impl Copied {
    /// A file that cannot be written (a name the disk does not take, a link in its way) leaves the others to come; a
    /// full disk ends the import.
    fn count(&mut self, done: anyhow::Result<bool>, from: &str) -> anyhow::Result<()> {
        match done {
            Ok(made) => self.made += usize::from(made),
            Err(e) if e.chain().filter_map(|c| c.downcast_ref::<std::io::Error>()).any(|e| e.kind() == std::io::ErrorKind::StorageFull) => return Err(e),
            Err(e) => {
                tracing::warn!(file = from, "a file of a transfer was not copied: {e:#}");
                self.failed += 1;
            }
        }
        Ok(())
    }
}

/// Copies one file into `folders` under `root`; whether there was none yet.
fn copy(source: &mut Source, file: &File, root: PathBuf, folders: &[String]) -> anyhow::Result<bool> {
    let to: Vec<String> = folders.iter().chain(&file.to).cloned().collect();
    let Some((mut out, path)) = crate::project_dir::new_file_inside(&root, &to, file.executable)? else { return Ok(false) };
    let done = source.read_with(&file.from, |r| Ok(std::io::copy(r, &mut out)?));
    if done.is_err() {
        // Half a file would be taken for the whole one the next time.
        let _ = std::fs::remove_file(path);
    }
    done.map(|_| true)
}

/// Writes a skill where the bot has none of its name; whether it did. `SKILL.md` comes last, so that one cut short is
/// written again.
fn write_skill(source: &mut Source, skill: &Skill, data_dir: &Path) -> anyhow::Result<bool> {
    crate::skills::alone(|| {
        let root = crate::project_dir::bot_dir(data_dir, &skill.bot);
        let mut any = false;
        for place in crate::skills::PLACES {
            let folders = [place, "skills", &skill.folder].map(str::to_owned);
            let file = folders.iter().fold(root.clone(), |p, part| p.join(part)).join("SKILL.md");
            if file.symlink_metadata().is_ok() {
                continue;
            }
            for f in &skill.files {
                copy(source, f, root.clone(), &folders)?;
            }
            let to: Vec<String> = folders.iter().cloned().chain(["SKILL.md".to_owned()]).collect();
            if let Some((mut out, _)) = crate::project_dir::new_file_inside(&root, &to, false)? {
                std::io::Write::write_all(&mut out, skill.text.as_bytes())?;
                any = true;
            }
        }
        Ok(any)
    })
}
