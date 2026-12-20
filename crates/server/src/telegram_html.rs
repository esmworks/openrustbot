//! A bot's Markdown as the HTML Telegram shows: bold, italics, struck words, code, code blocks, links and headings,
//! with lists drawn as bullets. Telegram shows Markdown's marks as they are, so an answer read there was full of
//! stars and backticks. Only what Telegram takes is written; everything else is escaped text.

use crate::code_fence::Fence;

/// `markdown` as Telegram HTML (`parse_mode: HTML`).
pub(crate) fn html(markdown: &str) -> String {
    let mut out = String::new();
    let mut lines = markdown.split('\n').peekable();
    let mut first = true;
    while let Some(line) = lines.next() {
        if !first {
            out.push('\n');
        }
        first = false;
        let trimmed = line.trim_start();
        if let Some(fence) = Fence::opened_by(line) {
            // A code block runs to its closing fence, or to the end when the answer was cut inside it.
            let language = fence.info;
            let mut code = Vec::new();
            for inner in lines.by_ref() {
                if fence.closed_by(inner) {
                    break;
                }
                code.push(inner);
            }
            let body = escape(&code.join("\n"));
            if language.is_empty() || !language.chars().all(|c| c.is_ascii_alphanumeric() || "+-#_.".contains(c)) {
                out.push_str(&format!("<pre>{body}</pre>"));
            } else {
                out.push_str(&format!("<pre><code class=\"language-{language}\">{body}</code></pre>"));
            }
            continue;
        }
        let indent = &line[..line.len() - trimmed.len()];
        if let Some(heading) = heading(trimmed) {
            out.push_str(&format!("<b>{}</b>", inline(heading)));
        } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")).or_else(|| trimmed.strip_prefix("+ ")) {
            out.push_str(indent);
            out.push_str("• ");
            out.push_str(&inline(item));
        } else if let Some(quote) = trimmed.strip_prefix("> ").or_else(|| (trimmed == ">").then_some("")) {
            out.push_str(&format!("<blockquote>{}</blockquote>", inline(quote)));
        } else if trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') {
            out.push_str("──────");
        } else {
            out.push_str(indent);
            out.push_str(&inline(trimmed));
        }
    }
    out
}

/// The words of a `#` heading line.
fn heading(line: &str) -> Option<&str> {
    let marks = line.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&marks).then(|| line[marks..].strip_prefix(' ')).flatten().map(str::trim)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// One line's inline marks: code first (nothing inside it is a mark), then links, then the emphasis around words.
fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let Some(len) = rest[start + 1..].find('`') else { break };
        out.push_str(&emphasis(&rest[..start]));
        out.push_str(&format!("<code>{}</code>", escape(&rest[start + 1..start + 1 + len])));
        rest = &rest[start + 1 + len + 1..];
    }
    out.push_str(&emphasis(rest));
    out
}

/// Links and emphasis in text with no code in it.
fn emphasis(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // [words](address): the address is kept only when it is a web or mail one.
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(end) = address_end(&rest[close + 2..]).map(|i| close + 2 + i) else { break };
        let (words, address) = (&rest[open + 1..close], &rest[close + 2..end]);
        out.push_str(&marks(&rest[..open]));
        if address.starts_with("http://") || address.starts_with("https://") || address.starts_with("mailto:") {
            out.push_str(&format!("<a href=\"{}\">{}</a>", escape(address).replace('"', "&quot;"), marks(words)));
        } else {
            out.push_str(&marks(&rest[open..=end]));
        }
        rest = &rest[end + 1..];
    }
    out.push_str(&marks(rest));
    out
}

/// Where a link's address ends: the `)` that closes it, past the pairs of parentheses the address holds itself, as
/// in `https://en.wikipedia.org/wiki/Rust_(programming_language)`.
fn address_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(i),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `**bold**`, `__bold__`, `~~struck~~` and `*italics*`, each closed on the same line; a lone mark stays as it is.
/// An underscore alone is left: it joins words in names (`snake_case`) far more often than it marks italics.
fn marks(text: &str) -> String {
    let escaped = escape(text);
    let mut out = escaped;
    for (mark, tag) in [("**", "b"), ("__", "b"), ("~~", "s"), ("*", "i")] {
        out = pair(&out, mark, tag);
    }
    out
}

/// Each `mark`words`mark` in `text` as `<tag>words</tag>`, when the words do not start or end with a space and hold
/// whole tags of the marks paired before: `**a *b** c*` would cross `<b>` and `<i>`, and Telegram refuses a message
/// whose tags cross, so the slant is left as written.
fn pair(text: &str, mark: &str, tag: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(mark) {
        let after = &rest[open + mark.len()..];
        let Some(len) = after.find(mark) else { break };
        let words = &after[..len];
        if words.is_empty() || words.starts_with(' ') || words.ends_with(' ') || !whole(words) {
            out.push_str(&rest[..open + mark.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..open]);
        out.push_str(&format!("<{tag}>{words}</{tag}>"));
        rest = &after[len + mark.len()..];
    }
    out.push_str(rest);
    out
}

/// Whether every tag in `text` closes within it, in order. Text is escaped before marks are paired, so a `<` in it
/// starts a tag of a mark.
fn whole(text: &str) -> bool {
    let mut open: Vec<&str> = vec![];
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|i| start + i) else { return false };
        let tag = &rest[start + 1..end];
        match tag.strip_prefix('/') {
            Some(name) if open.pop() != Some(name) => return false,
            Some(_) => {}
            None => open.push(tag),
        }
        rest = &rest[end + 1..];
    }
    open.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_the_html_telegram_shows() {
        assert_eq!(html("**Done**: the *new* file is `a<b>.rs`"), "<b>Done</b>: the <i>new</i> file is <code>a&lt;b&gt;.rs</code>");
        assert_eq!(html("## Plan\n- one\n  - two"), "<b>Plan</b>\n• one\n  • two");
        assert_eq!(html("See [the docs](https://x.test/a?b=1&c=2) or [this](javascript:alert(1))"), "See <a href=\"https://x.test/a?b=1&amp;c=2\">the docs</a> or [this](javascript:alert(1))");
        assert_eq!(
            html("[Rust](https://en.wikipedia.org/wiki/Rust_(programming_language)) (a language)"),
            "<a href=\"https://en.wikipedia.org/wiki/Rust_(programming_language)\">Rust</a> (a language)",
            "an address keeps the parentheses it holds"
        );
        assert_eq!(html("[open](https://x.test/a(b"), "[open](https://x.test/a(b", "an address never closed is no link");
        assert_eq!(html("~~old~~ new"), "<s>old</s> new");
        assert_eq!(html("> said"), "<blockquote>said</blockquote>");
    }

    #[test]
    fn code_keeps_its_marks_and_a_block_cut_short_is_closed() {
        assert_eq!(html("```rust\nlet x = a**b**c;\n```\nafter"), "<pre><code class=\"language-rust\">let x = a**b**c;</code></pre>\nafter");
        assert_eq!(html("```\n<tag> & more"), "<pre>&lt;tag&gt; &amp; more</pre>");
        assert_eq!(
            html("````md\n```rust\nlet a = 1;\n```\n````\nafter"),
            "<pre><code class=\"language-md\">```rust\nlet a = 1;\n```</code></pre>\nafter",
            "a fence shorter than the block's own is its text"
        );
    }

    #[test]
    fn marks_that_mark_nothing_stay_as_they_are() {
        assert_eq!(html("2 * 3 * 4 and snake_case_name"), "2 * 3 * 4 and snake_case_name");
        assert_eq!(html("a lone ** and a lone `"), "a lone ** and a lone `");
        assert_eq!(html("x < y && y > z"), "x &lt; y &amp;&amp; y &gt; z");
        assert_eq!(html("**a *b** c*"), "<b>a *b</b> c*", "marks that cross are not made tags that cross");
        assert_eq!(html("*a **b** c*"), "<i>a <b>b</b> c</i>");
    }
}
