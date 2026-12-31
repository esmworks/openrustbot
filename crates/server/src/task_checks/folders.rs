//! One project folder is one place: a check that builds there while another bot changes the files would tell of neither
//! one's work. So checks of the same folder, or of one inside the other, run one at a time in the order they came, a
//! check starts once no bot works in the folder, and tasks and routine runs that would start there wait for it to end.
//! What the person writes in a chat of their own waits for nothing.

use crate::App;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_millis(300);

static TAKEN: Mutex<Vec<(u64, PathBuf)>> = Mutex::new(vec![]);
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A place in the line for a folder, left when it is dropped.
pub(super) struct Place {
    number: u64,
    dir: PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        TAKEN.lock().unwrap_or_else(PoisonError::into_inner).retain(|(n, _)| *n != self.number);
    }
}

pub(super) fn same_place(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Whether a check of `dir` runs or waits, besides those that came after `before`.
fn checked(dir: &Path, before: Option<u64>) -> bool {
    TAKEN.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(n, d)| before.is_none_or(|b| *n < b) && same_place(d, dir))
}

/// The next place in the line for `dir`.
pub(super) fn line_up(dir: &Path) -> Place {
    let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    taken.push((number, dir.to_path_buf()));
    Place { number, dir: dir.to_path_buf() }
}

impl Place {
    /// Whether the folder is this one's now: no check before it, and no bot at work there but in `chat`.
    pub(super) async fn is_free(&self, app: &App, chat: &str) -> bool {
        !checked(&self.dir, Some(self.number)) && !app.hub.works_in(&self.dir, chat).await
    }

    /// Waits until the folder is free, for at most `long`; whether it was.
    pub(super) async fn wait(&self, app: &App, chat: &str, long: Duration) -> bool {
        let by = tokio::time::Instant::now() + long;
        while !self.is_free(app, chat).await {
            if tokio::time::Instant::now() >= by {
                return false;
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        true
    }
}

/// The folder `bot` works in that its checks run in too.
fn project(bot: &protocol::Bot) -> Option<&Path> {
    bot.project_dir.as_deref().filter(|d| !d.is_empty()).map(Path::new)
}

/// Hands a task's or a routine run's turn to `chat`: at once, or when the checks of its folder are over, if it is
/// `still` wanted then.
pub(crate) async fn start_when_free<F>(app: &App, chat: &crate::hub::ChatRow, command: crate::runner::Command, still: impl FnOnce(std::sync::Arc<App>) -> F + Send + 'static)
where
    F: Future<Output = bool> + Send,
{
    let dir = project(&chat.bot).filter(|d| checked(d, None)).map(Path::to_path_buf);
    let (Some(dir), Some(app)) = (dir, app.runners.app()) else {
        app.runners.send(chat, command).await;
        return;
    };
    let chat = chat.clone();
    tokio::spawn(async move {
        while checked(&dir, None) {
            tokio::time::sleep(LOOK_EVERY).await;
        }
        if still(app.clone()).await {
            app.runners.send(&chat, command).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_of_one_folder_and_of_one_inside_it_stand_in_line() {
        let (all, part, other) = (Path::new("/w/one"), Path::new("/w/one/web"), Path::new("/w/one-more"));
        let first = line_up(all);
        let second = line_up(part);
        let third = line_up(other);
        assert!(!checked(all, Some(first.number)), "nobody is before the first");
        assert!(checked(part, Some(second.number)));
        assert!(!checked(other, Some(third.number)), "a name that begins the same is another folder");
        drop(first);
        assert!(!checked(part, Some(second.number)));
        drop(second);
        assert!(!checked(all, None));
    }
}
