//! The pictures and videos' frames the chats show, decoded, by their place. Each takes over a megabyte, so what the
//! chats looked at before showed is let go of past [`BUDGET`] when another chat opens, the one drawn longest ago
//! first. Never while a chat stays open: a picture let go of while the chat draws it would be fetched again at once,
//! and that one would push out the next. One let go of comes back from its copy on the disk when its chat is opened.

use crate::chat_media::Shown;
use std::collections::HashMap;

/// The bytes of pixels kept as another chat opens: some fifty pictures.
const BUDGET: usize = 64 << 20;

struct Kept {
    shown: Shown,
    /// When it was last drawn, by `Files::drawn`.
    drawn: u64,
}

#[derive(Default)]
pub(crate) struct Files {
    kept: HashMap<String, Kept>,
    /// Counts the times a file was drawn.
    drawn: u64,
}

impl Files {
    pub fn insert(&mut self, place: String, shown: Shown) {
        self.drawn += 1;
        self.kept.insert(place, Kept { shown, drawn: self.drawn });
    }

    /// What is known of the file, for drawing it.
    pub fn get(&mut self, place: &str) -> Option<Shown> {
        self.drawn += 1;
        let kept = self.kept.get_mut(place)?;
        kept.drawn = self.drawn;
        Some(kept.shown.clone())
    }

    pub fn fetching(&self) -> bool {
        self.kept.values().any(|k| matches!(k.shown, Shown::Fetching))
    }

    pub fn forget_missing(&mut self) {
        self.kept.retain(|_, k| !matches!(k.shown, Shown::Missing));
    }

    /// Another chat opens: lets go of what was drawn longest ago, past the budget.
    pub fn chat_changed(&mut self) {
        self.trim(BUDGET);
    }

    fn trim(&mut self, budget: usize) {
        let mut held: Vec<(u64, usize, String)> =
            self.kept.iter().map(|(place, k)| (k.drawn, bytes(&k.shown), place.clone())).filter(|(_, bytes, _)| *bytes > 0).collect();
        held.sort_unstable_by(|a, b| b.cmp(a));
        let mut total = 0;
        for (_, bytes, place) in held {
            total += bytes;
            if total > budget {
                self.kept.remove(&place);
            }
        }
    }
}

fn bytes(shown: &Shown) -> usize {
    match shown {
        Shown::Ready { pixels: Some(pixels), .. } => {
            let (w, h) = pixels.size();
            w as usize * h as usize * 4
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Pixels;

    fn picture() -> Shown {
        Shown::Ready { pixels: Some(Pixels::from_rgba(10, 10, vec![0; 400])), size: Some((10, 10)) }
    }

    #[test]
    fn what_was_drawn_longest_ago_goes_first_and_what_is_on_its_way_stays() {
        let mut files = Files::default();
        files.insert("coming".into(), Shown::Fetching);
        for place in ["a", "b", "c"] {
            files.insert(place.into(), picture());
        }
        assert!(files.get("a").is_some(), "drawn again, so it is the latest");
        files.trim(800);
        assert!(files.get("b").is_none());
        assert!(files.get("a").is_some() && files.get("c").is_some());
        assert!(files.fetching(), "the one on its way is not asked for twice");
    }
}
