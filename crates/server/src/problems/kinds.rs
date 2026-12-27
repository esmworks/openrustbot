//! What kind a problem is: its words without what differs from one time to the next. The server's messages are written
//! as "what could not be done: why", so the kind is the part before the colon with ids, numbers, addresses, paths and
//! quoted words left out.

/// What stands where something that differs was.
const GAP: &str = "…";
/// The kind for what comes from a module that has too many already.
pub(super) const OTHER: &str = "…";
const LONGEST: usize = 160;

/// Whether a word differs from one time to the next.
fn varies(word: &str) -> bool {
    let bare = word.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | '.' | ';' | ':'));
    word.contains(|c: char| c.is_ascii_digit()) || word.contains(['@', '•', '[', '{']) || bare.starts_with(['/', '~']) || bare.contains("://") || bare.matches(['/', '\\']).count() > 1
}

pub(super) fn kind(words: &str) -> String {
    let mut out: Vec<String> = vec![];
    // The quote that is open: the words up to its end are what someone wrote or named.
    let mut quote: Option<char> = None;
    for word in words.split_whitespace() {
        let ends = word.ends_with(':');
        let gap = if let Some(q) = quote {
            if word.contains(q) {
                quote = None;
            }
            true
        } else if let Some(q) = word.chars().find(|c| !matches!(c, '(' | '[')).filter(|c| matches!(c, '"' | '\'' | '`' | '“')) {
            let close = if q == '“' { '”' } else { q };
            if word.matches(close).count() < if q == '“' { 1 } else { 2 } {
                quote = Some(close);
            }
            true
        } else {
            varies(word)
        };
        if !gap {
            out.push(word.trim_end_matches(':').to_owned());
        } else if out.last().is_none_or(|w| w != GAP) {
            out.push(GAP.into());
        }
        // One or two words before a colon say who speaks ("sandbox: …"), not what went wrong.
        if ends && quote.is_none() && out.len() > 2 {
            break;
        }
    }
    let kind: String = out.join(" ").chars().take(LONGEST).collect();
    if kind.is_empty() { OTHER.into() } else { kind }
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn the_same_trouble_is_one_kind_whatever_differs_in_its_words() {
        for (words, is) in [
            ("Failed to write packet to [2a02:4e0:511:421f::2ede]:49630 from [::]:42054: io error: Network is unreachable (os error 101)", "Failed to write packet to … from …"),
            ("TURN transaction timed out: TransactionId([180, 110, 224, 178])", "TURN transaction timed out"),
            ("TURN permission request failed: CreatePermission error response (error 403: Forbidden IP)", "TURN permission request failed"),
            ("cannot tell the group chats whose bots a restart cut off: database is locked", "cannot tell the group chats whose bots a restart cut off"),
            ("cannot open /data/files/a b.pdf now", "cannot open … b.pdf now"),
            ("dashboard 0199-aa stays a dashboard: its tiles do not read: x", "dashboard … stays a dashboard"),
            ("the bot \"Mr Price\" is gone", "the bot … is gone"),
            ("sandbox: cannot start the walls: no user namespaces", "sandbox cannot start the walls"),
            ("mail to ada@example.com was not sent", "mail to … was not sent"),
            ("", "…"),
        ] {
            assert_eq!(kind(words), is, "{words}");
        }
    }
}
