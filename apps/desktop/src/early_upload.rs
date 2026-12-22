//! Files go up as soon as they are attached, with a ring showing how far each is, so sending a message with a large
//! file does not wait for the whole file then. A file the server has is not sent again: the message names it by the
//! id the server gave. Uploads are keyed by the file's name and bytes, so one attached again (or moved with a draft to
//! another chat) is found; a file removed from the composer leaves its upload on the server, unused.

use crate::{Host, Incoming, t};
use opencode_kit::model::Attachment;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Where an attached file is.
pub(crate) enum Up {
    /// On its way, with the percent handed over.
    Going(Arc<AtomicU32>),
    /// On the server, by its id.
    Done(String),
}

/// What is on its way to the server for a message.
#[derive(Default)]
pub(crate) struct Uploads {
    pub(crate) files: std::collections::HashMap<u64, Up>,
    /// The workbooks whose cells are being changed there, each with the chat its new file goes to.
    pub(crate) cells: Vec<(crate::office_sheet::edit::Shared, Option<String>)>,
}

/// The upload a file is known by.
pub(crate) fn key(f: &Attachment) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    f.name.hash(&mut h);
    f.mime.hash(&mut h);
    f.bytes.hash(&mut h);
    h.finish()
}

/// The percent to show for `sent` of `total` bytes: never 100 before the server answered.
fn percent(sent: u64, total: u64) -> u32 {
    sent.saturating_mul(99).checked_div(total).map_or(0, |p| u32::try_from(p).unwrap_or(99).min(99))
}

impl Host {
    /// Starts sending an attached file, unless it is on its way or there already.
    pub(crate) fn upload_early(&mut self, f: &Attachment) {
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return };
        if self.me.is_none() {
            return;
        }
        let key = key(f);
        if self.uploads.files.contains_key(&key) {
            return;
        }
        let shown = Arc::new(AtomicU32::new(0));
        self.uploads.files.insert(key, Up::Going(shown.clone()));
        let (api, inbox) = (self.api.clone(), self.inbox.clone());
        let (name, mime, bytes) = (f.name.clone(), f.mime.clone(), f.bytes.to_vec());
        rt.spawn(async move {
            let ring = shown.clone();
            let (redraw, wake) = (inbox.clone(), waker.clone());
            let progress = move |sent, total| {
                let now = percent(sent, total);
                // A redraw every few percent is enough to see it move.
                if now >= ring.load(Ordering::Relaxed) + 4 || now == 99 {
                    ring.store(now, Ordering::Relaxed);
                    redraw.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Uploading);
                    wake();
                }
            };
            let result = api.upload_with_progress(&name, &mime, bytes, progress).await.map(|info| info.id).map_err(|e| format!("{e:#}"));
            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Uploaded { key, name, result });
            waker();
        });
    }

    /// An early upload ended. One that failed is forgotten, so sending tries it again with the message, and named.
    pub(crate) fn uploaded(&mut self, key: u64, name: &str, result: Result<String, String>) {
        match result {
            Ok(id) => {
                self.uploads.files.insert(key, Up::Done(id));
            }
            Err(why) => {
                self.uploads.files.remove(&key);
                if self.files.iter().any(|f| self::key(f) == key) {
                    self.note_here(t!("main_attach_failed", name = name, why = why));
                }
            }
        }
        self.rebuild();
    }

    /// How far an attached file is, while it is on its way.
    pub(crate) fn upload_percent(&self, f: &Attachment) -> Option<u32> {
        match self.uploads.files.get(&key(f)) {
            Some(Up::Going(p)) => Some(p.load(Ordering::Relaxed)),
            _ => None,
        }
    }

    /// The server's ids of `files` it has already, in order; none for each still to send.
    pub(crate) fn uploaded_ids(&self, files: &[Attachment]) -> Vec<Option<String>> {
        files
            .iter()
            .map(|f| match self.uploads.files.get(&key(f)) {
                Some(Up::Done(id)) => Some(id.clone()),
                _ => None,
            })
            .collect()
    }

    /// Whether a file in the composer is still on its way; a message waits for it rather than sending it twice.
    pub(crate) fn still_uploading(&self) -> bool {
        self.files.iter().any(|f| matches!(self.uploads.files.get(&key(f)), Some(Up::Going(_))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_shows_how_far_it_is_and_is_known_by_its_file() {
        assert_eq!((percent(0, 100), percent(50, 100), percent(100, 100), percent(5, 0)), (0, 49, 99, 0));
        let file = |name: &str, bytes: &[u8]| Attachment { mime: "text/plain".into(), name: name.into(), bytes: bytes.into(), media: None };
        assert_eq!(key(&file("a.txt", b"hi")), key(&file("a.txt", b"hi")));
        assert_ne!(key(&file("a.txt", b"hi")), key(&file("b.txt", b"hi")));
        assert_ne!(key(&file("a.txt", b"hi")), key(&file("a.txt", b"ho")));
    }
}
