//! A document's blocks as one HTML file, its pictures inside it: what is printed to a PDF, and what is given as the
//! document's HTML. It loads nothing, so it opens the same anywhere, offline too.

use super::blocks::{Block, Run};
use std::fmt::Write as _;

/// Text characters a browser takes for markup, written so they are shown as they are.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn runs(runs: &[Run]) -> String {
    let mut out = String::new();
    for r in runs {
        let mut text = esc(&r.text).replace('\n', "<br>");
        if r.italic {
            text = format!("<em>{text}</em>");
        }
        if r.bold {
            text = format!("<strong>{text}</strong>");
        }
        if let Some(url) = &r.link {
            text = format!("<a href=\"{}\">{text}</a>", esc(url));
        }
        out.push_str(&text);
    }
    out
}

/// The whole page: `accent` (six hex digits) colours the headings and the tables' header rows.
pub fn page(title: &str, blocks: &[Block], accent: &str) -> String {
    let mut body = String::new();
    for b in blocks {
        match b {
            Block::Heading { level, text } => {
                let _ = write!(body, "<h{level}>{}</h{level}>", runs(text));
            }
            Block::Paragraph(text) => {
                let _ = write!(body, "<p>{}</p>", runs(text));
            }
            Block::Quote(text) => {
                let _ = write!(body, "<blockquote>{}</blockquote>", runs(text));
            }
            Block::List { numbered, items } => {
                let tag = if *numbered { "ol" } else { "ul" };
                let _ = write!(body, "<{tag}>");
                for item in items {
                    let _ = write!(body, "<li>{}</li>", runs(item));
                }
                let _ = write!(body, "</{tag}>");
            }
            Block::Table { header, rows } => {
                body.push_str("<table>");
                for (i, row) in rows.iter().enumerate() {
                    let head = *header && i == 0;
                    body.push_str(if head { "<thead><tr>" } else { "<tr>" });
                    for cell in row {
                        let tag = if head { "th" } else { "td" };
                        let _ = write!(body, "<{tag}>{}</{tag}>", runs(cell));
                    }
                    body.push_str(if head { "</tr></thead>" } else { "</tr>" });
                }
                body.push_str("</table>");
            }
            Block::Image { picture, caption, width } => {
                use base64::Engine;
                let data = base64::engine::general_purpose::STANDARD.encode(&picture.data);
                let caption = caption.as_deref().map(|c| format!("<figcaption>{}</figcaption>", runs(c))).unwrap_or_default();
                let _ = write!(
                    body,
                    "<figure><img src=\"data:image/{};base64,{data}\" style=\"width:{:.0}%;max-width:{}px\" alt=\"\">{caption}</figure>",
                    picture.ext,
                    width * 100.0,
                    picture.width.round()
                );
            }
            Block::PageBreak => body.push_str("<div class=\"page-break\"></div>"),
        }
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{}</title><style>{}</style></head><body>{body}</body></html>",
        esc(title),
        style(accent)
    )
}

fn style(accent: &str) -> String {
    format!(
        "body{{font-family:Arial,\"Liberation Sans\",Helvetica,sans-serif;font-size:11pt;line-height:1.45;color:#1f2328;max-width:46rem;margin:2rem auto;padding:0 1rem}}\
         @media print{{body{{max-width:none;margin:0;padding:0}}}}\
         h1,h2,h3{{color:#{accent};line-height:1.2;margin:1.4em 0 .5em;break-after:avoid}}\
         h1{{font-size:20pt}}h2{{font-size:15pt}}h3{{font-size:12.5pt}}\
         body>:first-child{{margin-top:0}}\
         p,ul,ol,blockquote,table,figure{{margin:0 0 .8em}}\
         blockquote{{border-left:3px solid #{accent};padding:.2em 0 .2em 1em;color:#59636e}}\
         table{{border-collapse:collapse;width:100%;font-size:10pt}}\
         th,td{{border:1px solid #d0d7de;padding:.35em .55em;text-align:left;vertical-align:top}}\
         th{{background:#{accent}1f}}\
         thead{{display:table-header-group}}tr{{break-inside:avoid}}\
         figure{{text-align:center;break-inside:avoid}}img{{height:auto}}\
         figcaption{{font-size:9pt;color:#59636e;margin-top:.3em}}\
         a{{color:#{accent}}}\
         .page-break{{break-after:page}}"
    )
}

#[cfg(test)]
mod tests {
    use super::super::blocks::runs as marks;
    use super::*;

    #[test]
    fn the_bots_words_are_shown_and_never_run_as_markup() {
        let blocks = vec![
            Block::Heading { level: 2, text: marks("Özet <script>") },
            Block::Paragraph(marks("**Satış** arttı\nikinci satır")),
            Block::Table { header: true, rows: vec![vec![marks("Ay"), marks("Tutar")], vec![marks("Ocak"), marks("1.200")]] },
            Block::List { numbered: true, items: vec![marks("bir"), marks("[iki](https://a.test/?a=1&b=\"2\")")] },
        ];
        let html = page("Rapor & özet", &blocks, "2E7D32");
        assert!(html.contains("<title>Rapor &amp; özet</title>"));
        assert!(html.contains("<h2>Özet &lt;script&gt;</h2>") && !html.contains("<script>"));
        assert!(html.contains("<p><strong>Satış</strong> arttı<br>ikinci satır</p>"));
        assert!(html.contains("<thead><tr><th>Ay</th><th>Tutar</th></tr></thead><tr><td>Ocak</td>"));
        assert!(html.contains("<a href=\"https://a.test/?a=1&amp;b=&quot;2&quot;\">iki</a>"));
    }
}
