//! The work notes need beside a turn, kept off the paths that wrote them: making the vectors of notes (a write must
//! not wait for a provider) and the reviews of chats (a model reads a conversation for minutes). A handler that has
//! only the app wakes the worker; the worker owns the long calls.

use crate::App;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, Semaphore};

/// How often vectors are looked for without a write, for a note that failed once or a model that was changed.
const EVERY: Duration = Duration::from_secs(15 * 60);
const FIRST: Duration = Duration::from_secs(60);

/// One review at a time on the whole server: each costs a model's work and reads private conversations.
static ONE_REVIEW: Semaphore = Semaphore::const_new(1);

#[derive(Default)]
pub struct Queue {
    wake: Notify,
    /// Chats due for a review, each once however often it came up.
    reviews: std::sync::Mutex<HashSet<String>>,
}

impl Queue {
    /// A note was written or changed, or the embeddings model was: its vector is made soon.
    pub fn notes_changed(&self) {
        self.wake.notify_one();
    }

    /// A chat has had enough turns for its bot to go over it.
    pub fn review_due(&self, chat: &str) {
        self.reviews.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat.to_owned());
        self.wake.notify_one();
    }

    fn take_reviews(&self) -> Vec<String> {
        self.reviews.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain().collect()
    }
}

pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let mut wait = FIRST;
        loop {
            let stop = tokio::select! {
                _ = tokio::time::sleep(wait) => false,
                _ = app.memory_work.wake.notified() => false,
                _ = crate::stopped(&mut stopping) => true,
            };
            if stop {
                return;
            }
            wait = EVERY;
            if let Err(e) = crate::memory_quiet::queue_quiet(&app).await {
                tracing::warn!("cannot look for chats that went quiet: {e:#}");
            }
            for chat in app.memory_work.take_reviews() {
                let app = app.clone();
                tokio::spawn(async move {
                    let mut stopping = app.stopping.subscribe();
                    tokio::select! {
                        _ = review(&app, &chat) => {}
                        _ = crate::stopped(&mut stopping) => {}
                    }
                });
            }
            tokio::select! {
                _ = crate::memory_meaning::index_everyone(&app) => {}
                _ = crate::stopped(&mut stopping) => return,
            }
            // The weekly tidy-up of whole sets of notes looks at every round; a set is due a week after its last one.
            let tidy = app.clone();
            tokio::spawn(async move {
                let mut stopping = tidy.stopping.subscribe();
                tokio::select! {
                    _ = crate::memory_tidy::run_due(&tidy) => {}
                    _ = crate::stopped(&mut stopping) => {}
                }
            });
            // Repeated work a skill could be proposed for is looked for a week after a bot's last look, where that is on.
            let finder = app.clone();
            tokio::spawn(async move {
                let mut stopping = finder.stopping.subscribe();
                tokio::select! {
                    _ = crate::skill_finder::run_due(&finder) => {}
                    _ = crate::stopped(&mut stopping) => {}
                }
            });
            // What the bots' finished tasks and routine runs taught, for the bots whose owner turned that on.
            let lessons = app.clone();
            tokio::spawn(async move {
                let mut stopping = lessons.stopping.subscribe();
                tokio::select! {
                    _ = crate::run_lessons::run_due(&lessons) => {}
                    _ = crate::stopped(&mut stopping) => {}
                }
            });
            // How each person writes to others is learned again a week after the last look at what they sent.
            let voice = app.clone();
            tokio::spawn(async move {
                let mut stopping = voice.stopping.subscribe();
                tokio::select! {
                    _ = crate::writing_voice::run_due(&voice) => {}
                    _ = crate::stopped(&mut stopping) => {}
                }
            });
            // The pages notes were read from are looked at again a week after their last look.
            let pages = app.clone();
            tokio::spawn(async move {
                let mut stopping = pages.stopping.subscribe();
                tokio::select! {
                    _ = crate::note_sources::check_due(&pages) => {}
                    _ = crate::stopped(&mut stopping) => {}
                }
            });
        }
    })
}

async fn review(app: &App, chat: &str) {
    let Ok(_turn) = ONE_REVIEW.acquire().await else { return };
    match crate::memory_review::review_chat(app, chat).await {
        Ok(n) if n > 0 => tracing::info!(chat, "a review changed {n} notes"),
        Ok(_) => {}
        Err(e) => tracing::warn!(chat, "the review of a chat failed: {e:#}"),
    }
}
