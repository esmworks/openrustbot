//! How an agent counts the tokens it read from the provider's cache. The protocol leaves open whether they are inside
//! `inputTokens` or beside it, and agents do both: taken out where they were never in, the input of a cached turn is
//! counted as nothing.

/// The counts of a prompt's answer; `total` is 0 when the agent gives none.
#[derive(Debug, Clone, Copy)]
pub(super) struct Counted {
    pub input: u64,
    pub output: u64,
    pub thought: u64,
    pub cached: u64,
    pub total: u64,
}

impl Counted {
    /// The input the provider did not have in its cache.
    pub fn uncached(self) -> u64 {
        if self.beside() { self.input } else { self.input.saturating_sub(self.cached) }
    }

    /// What the model wrote, its thinking with it: that is paid as output, and an agent that names it apart may leave it
    /// out of `output`. Only the total tells.
    pub fn written(self) -> u64 {
        let apart = self.uncached() + self.cached + self.output + self.thought == self.total;
        if apart { self.output + self.thought } else { self.output }
    }

    /// Whether the cached tokens are beside the input: there are more of them than of it, or only with them do the
    /// counts add up to the total, in which an agent may or may not name its thinking apart.
    fn beside(self) -> bool {
        let apart = self.input + self.output;
        let adds_up = |more: u64| [apart + more, apart + self.thought + more].contains(&self.total);
        self.cached > self.input || (!adds_up(0) && adds_up(self.cached))
    }
}

#[cfg(test)]
mod tests {
    use super::Counted;

    #[test]
    fn cached_tokens_are_taken_out_of_the_input_only_where_they_are_in_it() {
        let turn = Counted { input: 1000, output: 200, thought: 0, cached: 600, total: 0 };
        // Nothing tells: inside, as most agents count.
        assert_eq!(turn.uncached(), 400);
        assert_eq!(Counted { total: 1200, ..turn }.uncached(), 400);
        assert_eq!(Counted { total: 1800, ..turn }.uncached(), 1000);
        assert_eq!(Counted { thought: 50, total: 1250, ..turn }.uncached(), 400);
        assert_eq!(Counted { thought: 50, total: 1850, ..turn }.uncached(), 1000);
        // More from the cache than there is input cannot be inside it.
        assert_eq!(Counted { cached: 9000, ..turn }.uncached(), 1000);
        assert_eq!(Counted { cached: 9000, total: 10_200, ..turn }.uncached(), 1000);
    }

    #[test]
    fn thinking_is_added_to_the_output_only_where_it_is_not_in_it() {
        let turn = Counted { input: 1000, output: 200, thought: 50, cached: 600, total: 0 };
        assert_eq!(turn.written(), 200, "nothing tells");
        for (total, written) in [(1200, 200), (1800, 200), (1250, 250), (1850, 250)] {
            assert_eq!(Counted { total, ..turn }.written(), written, "{total}");
        }
    }
}
