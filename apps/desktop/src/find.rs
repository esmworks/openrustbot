//! Find in the open chat (⌘F), with the find bar and the timeline's highlights of the session view's own Find
//! (opencode-rune's `opencode-feature-find`, MIT, a dependency). This file only tells it where the
//! chat, its transcript and the folds are.

use crate::Host;
use opencode_feature_find::{Find, FindHost};
use opencode_kit::model::Transcript;
use session_view::TimelineHost;
use session_view::disclosure::Disclosures;

impl opencode_kernel::AppEnv for Host {
    fn clock(&self) -> f64 {
        self.clock
    }
    fn now_ms(&self) -> i64 {
        self.now_ms
    }
    fn waker(&self) -> Option<rune::Waker> {
        self.waker.clone()
    }
    fn active_session_id(&self) -> Option<&str> {
        self.chat.as_deref()
    }
}

impl FindHost for Host {
    fn find(&self) -> &Find {
        &self.find
    }
    fn find_mut(&mut self) -> &mut Find {
        &mut self.find
    }
    fn transcript(&self, session: &str) -> Option<&Transcript> {
        (self.findable.session == session).then_some(&self.findable)
    }
    fn transcript_version(&self, _session: &str) -> u64 {
        self.version
    }
    fn expanded(&self) -> &Disclosures {
        TimelineHost::expanded(self)
    }
    fn expanded_mut(&mut self) -> &mut Disclosures {
        TimelineHost::expanded_mut(self)
    }
    fn composer_focused_mut(&mut self) -> &mut bool {
        &mut self.edit.focused
    }
    fn settings_open(&self) -> bool {
        self.screen != crate::panels::Screen::Chat
    }
}

/// The chat with what the host draws itself taken out, so Find counts only words on screen. A part drawn as a card
/// becomes empty rather than going, so each hit keeps its part's place; a prompt keeps the lines its bubble shows,
/// so a hit's place in them is the place drawn.
pub(crate) fn findable(talk: &Transcript) -> Transcript {
    Transcript::new(talk.session.clone(), findable_rows(&talk.messages))
}

/// `findable` of some of a transcript's rows, each in its place.
pub(crate) fn findable_rows(messages: &[opencode_kit::model::Message]) -> Vec<opencode_kit::model::Message> {
    use opencode_kit::model::{Message, Part};
    use session_view::{HOST_PART, without_host_lines};
    messages
        .iter()
        .map(|m| match m {
            Message::User { id, text } if text.with_str(|t| t.contains(HOST_PART)) => {
                Message::User { id: id.clone(), text: text.with_str(without_host_lines).into() }
            }
            Message::Assistant(a) if a.parts.iter().any(|p| matches!(p, Part::Text { text } if text.with_str(|t| t.starts_with(HOST_PART)))) => {
                let mut a = a.clone();
                a.parts.update_each(|_, p| match p {
                    Part::Text { text } if text.with_str(|t| t.starts_with(HOST_PART)) => {
                        *text = "".into();
                        true
                    }
                    _ => false,
                });
                Message::Assistant(a)
            }
            m => m.clone(),
        })
        .collect()
}
