//! Where a Markdown code block opens and closes, as Markdown has it for backticks: a run of three or more opens one,
//! and only a run as long or longer, with nothing after it, closes it. Cutting an answer into pieces, showing it in a
//! chat app and saying it in a call read code blocks alike, so a Markdown example shown inside a four-backtick block,
//! with ``` lines of its own, stays the block's text in each of them.

/// A code block's opening fence.
#[derive(Clone, Copy)]
pub(crate) struct Fence<'a> {
    /// How many backticks opened it.
    pub(crate) ticks: usize,
    /// The words after them, trimmed: the code's language, if it names one.
    pub(crate) info: &'a str,
}

impl<'a> Fence<'a> {
    /// The fence `line` opens, if it opens one: three backticks or more, and none in the words after them, so inline
    /// code at the start of a line is not taken for a code block.
    pub(crate) fn opened_by(line: &'a str) -> Option<Self> {
        let (ticks, after) = backticks(line);
        (ticks >= 3 && !after.contains('`')).then(|| Fence { ticks, info: after.trim() })
    }

    /// Whether `line` closes this block: as many backticks or more, and nothing after them. A shorter run, or one with a
    /// language after it, is the block's own text.
    pub(crate) fn closed_by(&self, line: &str) -> bool {
        let (ticks, after) = backticks(line);
        ticks >= self.ticks && after.trim().is_empty()
    }

    /// The fence line that opens this block again: its backticks, and its language up to `kept` characters.
    pub(crate) fn line(&self, kept: usize) -> String {
        let language: String = self.info.chars().take(kept).collect();
        format!("{}{language}", self.close())
    }

    /// The fence line that closes this block.
    pub(crate) fn close(&self) -> String {
        "`".repeat(self.ticks)
    }
}

/// How many backticks start `line` after its indent, and the rest of it.
pub(crate) fn backticks(line: &str) -> (usize, &str) {
    let line = line.trim_start();
    let after = line.trim_start_matches('`');
    (line.len() - after.len(), after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_closes_only_on_a_fence_as_long_with_nothing_after_it() {
        let outer = Fence::opened_by("  ````md").unwrap();
        assert_eq!((outer.ticks, outer.info), (4, "md"));
        assert!(!outer.closed_by("```"), "shorter");
        assert!(!outer.closed_by("`````rust"), "a language after it");
        assert!(outer.closed_by("````"));
        assert!(outer.closed_by("  `````  "));
        assert_eq!(outer.line(1), "````m");
        assert_eq!(outer.close(), "````");
        assert!(Fence::opened_by("```x``` is inline code").is_none());
        assert!(Fence::opened_by("`` two").is_none());
    }
}
