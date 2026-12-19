//! A bot's Markdown as Slack's own marks (mrkdwn): Slack bolds `*words*`, slants `_words_`, strikes `~words~` and
//! writes a link as `<address|words>`, so Markdown's `**bold**` and `[words](address)` showed with their marks.
//! Code and code blocks are the same in both and pass as they are; `&`, `<` and `>` are escaped as Slack asks, except
//! in Slack's mentions of a person or a channel (`<@U123>`, `<#C123>`), which a bot writes to reach someone, and a
//! quote's `>`. One that calls everyone (`<!channel>`, `<!here>`) stays escaped: a bot does not page a whole channel.

use crate::code_fence::Fence;

/// `markdown` as Slack mrkdwn.
pub(crate) fn mrkdwn(markdown: &str) -> String {
    let mut out = Vec::new();
    let mut code: Option<Fence> = None;
    for line in markdown.split('\n') {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        match code {
            Some(open) if !open.closed_by(line) => {
                // Slack's block ends at the next three backticks wherever they are and knows no longer fence, so a
                // run of them inside the block, as in a Markdown example, is broken with a zero-width space.
                let text = if line.contains("```") { line.replace("``", "`\u{200B}`") } else { line.to_owned() };
                out.push(escape(&text));
            }
            Some(_) => {
                code = None;
                out.push(format!("{indent}```"));
            }
            None => match Fence::opened_by(line) {
                Some(open) => {
                    code = Some(open);
                    // Slack's block takes no language name, nor a fence longer than three.
                    out.push(format!("{indent}```"));
                }
                None => out.push(line_of_words(trimmed, indent)),
            },
        }
    }
    out.join("\n")
}

/// A line of words, outside a code block, in Slack's marks.
fn line_of_words(trimmed: &str, indent: &str) -> String {
    let marks = trimmed.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&marks) && trimmed[marks..].starts_with(' ') {
        format!("*{}*", inline(trimmed[marks..].trim()).replace('*', ""))
    } else if let Some(quoted) = trimmed.strip_prefix("> ").or_else(|| (trimmed == ">").then_some("")) {
        format!("{indent}> {}", inline(quoted)).trim_end().to_owned()
    } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")).or_else(|| trimmed.strip_prefix("+ ")) {
        format!("{indent}• {}", inline(item))
    } else {
        format!("{indent}{}", inline(trimmed))
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// [`escape`], with Slack's mentions of a person or a channel kept as they are.
fn escape_words(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        let end = after.find('>').filter(|&end| {
            let inner = &after[..end];
            let mut chars = inner.chars();
            matches!(chars.next(), Some('@' | '#')) && chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) && !inner.contains(['<', '\n']) && inner.len() <= 120
        });
        match end {
            Some(end) => {
                out.push_str(&escape(&rest[..open]));
                out.push_str(&rest[open..open + 1 + end + 1]);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&escape(&rest[..=open]));
                rest = after;
            }
        }
    }
    out.push_str(&escape(rest));
    out
}

/// A line's marks, leaving code as it is.
fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let Some(len) = rest[start + 1..].find('`') else { break };
        out.push_str(&words(&rest[..start]));
        out.push_str(&format!("`{}`", escape(&rest[start + 1..start + 1 + len])));
        rest = &rest[start + 1 + len + 1..];
    }
    out.push_str(&words(rest));
    out
}

/// Links and emphasis in text with no code in it.
fn words(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(end) = rest[close + 2..].find(')').map(|i| close + 2 + i) else { break };
        let (label, address) = (&rest[open + 1..close], &rest[close + 2..end]);
        out.push_str(&emphasis(&rest[..open]));
        if address.starts_with("http://") || address.starts_with("https://") || address.starts_with("mailto:") {
            let address = address.replace('&', "&amp;").replace('<', "%3C").replace('>', "%3E").replace('|', "%7C");
            out.push_str(&format!("<{address}|{}>", emphasis(label)));
        } else {
            out.push_str(&emphasis(&rest[open..=end]));
        }
        rest = &rest[end + 1..];
    }
    out.push_str(&emphasis(rest));
    out
}

/// `**bold**` and `__bold__` to `*bold*`, `*slanted*` to `_slanted_`, `~~struck~~` to `~struck~`.
fn emphasis(text: &str) -> String {
    let mut out = escape_words(text);
    // Bold first, held apart while single stars become slants.
    for (mark, into) in [("**", "\u{1}"), ("__", "\u{1}"), ("~~", "~")] {
        out = pair(&out, mark, into);
    }
    out = pair(&out, "*", "_");
    out.replace('\u{1}', "*")
}

/// Each `mark`words`mark` as `into`words`into`, when the words do not start or end with a space.
fn pair(text: &str, mark: &str, into: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(mark) {
        let after = &rest[open + mark.len()..];
        let Some(len) = after.find(mark) else { break };
        let words = &after[..len];
        if words.is_empty() || words.starts_with(' ') || words.ends_with(' ') {
            out.push_str(&rest[..open + mark.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..open]);
        out.push_str(&format!("{into}{words}{into}"));
        rest = &after[len + mark.len()..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_slacks_own_marks() {
        assert_eq!(mrkdwn("**Done**: the *new* file, ~~old~~"), "*Done*: the _new_ file, ~old~");
        assert_eq!(mrkdwn("## Plan\n- see [the docs](https://x.test/a?b=1)"), "*Plan*\n• see <https://x.test/a?b=1|the docs>");
        assert_eq!(mrkdwn("x < y & `a**b**<c>`"), "x &lt; y &amp; `a**b**&lt;c&gt;`");
        assert_eq!(mrkdwn("```rust\nlet a = **b**;\n```"), "```\nlet a = **b**;\n```");
        assert_eq!(
            mrkdwn("````md\n```rust\nlet a = **b**;\n```\n````\n**after**"),
            "```\n`\u{200B}``rust\nlet a = **b**;\n`\u{200B}``\n```\n*after*",
            "a fence shorter than the block's own is its text, broken so Slack does not end the block there"
        );
        assert_eq!(mrkdwn("```x``` is **inline**"), "```x``` is *inline*");
        assert_eq!(mrkdwn("2 * 3 * 4 and snake_case"), "2 * 3 * 4 and snake_case");
        assert_eq!(mrkdwn("ask <@U123> and <!here> in <#C9|plans>, not <b>"), "ask <@U123> and &lt;!here&gt; in <#C9|plans>, not &lt;b&gt;");
        assert_eq!(mrkdwn("> said **this**\n>\nok"), "> said *this*\n>\nok");
    }
}
