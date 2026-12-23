//! What a chat or social app shows for a page's address when someone sends it: the page's name and what it says about
//! itself, instead of a bare address. The page has them already, as its app's name and its own description.

use super::{blanked, find};

/// The tags to put into the page's head, before anything else: whoever reads them stops after the head's first part,
/// and what the page keeps can be megabytes. A page that brings such tags itself has none added.
pub(super) fn of(page: &str, name: &str) -> String {
    let seen = blanked(page);
    if find(seen.as_bytes(), b"og:title").is_some() {
        return String::new();
    }
    let mut tags = format!(r#"<meta property="og:type" content="website"><meta property="og:title" content="{}">"#, escaped(name));
    if find(seen.as_bytes(), b"og:description").is_none()
        && let Some(about) = description(page, &seen)
    {
        // Taken as the page wrote it, between quotes of the kind it used, so its own escapes still hold.
        tags.push_str(&format!(r#"<meta property="og:description" content={about}>"#));
    }
    tags
}

/// The page's own `<meta name="description">`, with the quotes around it.
fn description<'a>(page: &'a str, seen: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(start) = seen.get(from..)?.find("<meta").map(|i| i + from) {
        let end = start + seen.get(start..)?.find('>')?;
        let tag = seen.get(start..end)?;
        from = end;
        if !(tag.contains("name=\"description\"") || tag.contains("name='description'")) {
            continue;
        }
        let quote_at = start + tag.find("content=")? + "content=".len();
        let quote = seen.get(quote_at..)?.chars().next().filter(|q| matches!(q, '"' | '\''))?;
        // A `>` inside the quotes is part of the words, so the end is looked for from the quote on.
        let len = seen.get(quote_at + 1..)?.find(quote)?;
        return page.get(quote_at..quote_at + len + 2).filter(|_| len > 0);
    }
    None
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sent_page_is_shown_by_its_name_and_its_own_description() {
        let named = r#"<meta property="og:type" content="website"><meta property="og:title" content="Tom &amp; &quot;Co&quot; &lt;b&gt;">"#;
        assert_eq!(of("<head><title>x</title></head>", "Tom & \"Co\" <b>"), named);
        let page = "<head><META charset=utf-8><Meta name='description' content='Göz > \"Kulak\" &amp; more'></head>";
        assert_eq!(of(page, "x").split_once("og:description").unwrap().1, "\" content='Göz > \"Kulak\" &amp; more'>");
        assert!(!of("<meta name=\"description\" content=\"never closed", "x").contains("og:description"));
        assert!(!of("<meta name=\"description\" content=\"\">", "x").contains("og:description"));
    }

    #[test]
    fn a_page_with_tags_of_its_own_keeps_them_and_a_comment_does_not_count() {
        assert_eq!(of(r#"<head><meta property="og:title" content="Mine"></head>"#, "x"), "");
        assert!(of("<!-- og:title --><head></head>", "x").contains("og:title"));
    }
}
