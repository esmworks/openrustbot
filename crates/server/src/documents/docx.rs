//! A document's blocks written as a Word file (Office Open XML). Only what the blocks need is written: the styles they
//! are drawn with (headings, quote, list, caption, a bordered table, links), bullet and numbered lists, tables,
//! pictures and page breaks, on an A4 or Letter page.

use super::Paper;
use super::blocks::{Block, Run};
use crate::ooxml::{DECL, REL, esc, zip};
use std::fmt::Write as _;

/// Twentieths of a point in an inch, and English Metric Units in one.
const TWIPS: f64 = 1440.0;
const EMU: f64 = 914_400.0;
/// The page's margins, an inch on each side.
const MARGIN: f64 = 1.0;
const CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#;
const FONT: &str = "Arial";
const BORDERS: &str = r#"<w:top w:val="single" w:sz="4" w:space="0" w:color="D0D7DE"/><w:left w:val="single" w:sz="4" w:space="0" w:color="D0D7DE"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="D0D7DE"/><w:right w:val="single" w:sz="4" w:space="0" w:color="D0D7DE"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="D0D7DE"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="D0D7DE"/>"#;

/// What the body's relationships gather while it is written: pictures and links, numbered from rId3 (rId1 and rId2
/// are the styles and the numbering).
#[derive(Default)]
struct Parts {
    rels: Vec<(String, String, bool)>,
    media: Vec<(String, Vec<u8>)>,
    /// Numbered lists, each counting from one.
    numbered: usize,
}

impl Parts {
    fn rel(&mut self, kind: &str, target: String, external: bool) -> String {
        self.rels.push((format!("{REL}/{kind}"), target, external));
        format!("rId{}", self.rels.len() + 2)
    }
}

pub fn write(title: &str, blocks: &[Block], paper: &Paper, accent: &str) -> anyhow::Result<Vec<u8>> {
    let (page_w, page_h) = paper.inches();
    let (text_w, text_h) = (page_w - 2.0 * MARGIN, page_h - 2.0 * MARGIN);
    let mut parts = Parts::default();
    let mut body = String::new();
    for (i, b) in blocks.iter().enumerate() {
        match b {
            Block::Heading { level, text } => {
                let _ = write!(body, r#"<w:p><w:pPr><w:pStyle w:val="Heading{level}"/></w:pPr>{}</w:p>"#, runs(text, false, &mut parts));
            }
            Block::Paragraph(text) => {
                let _ = write!(body, "<w:p>{}</w:p>", runs(text, false, &mut parts));
            }
            Block::Quote(text) => {
                let _ = write!(body, r#"<w:p><w:pPr><w:pStyle w:val="Quote"/></w:pPr>{}</w:p>"#, runs(text, false, &mut parts));
            }
            Block::List { numbered, items } => {
                let num = if *numbered {
                    parts.numbered += 1;
                    parts.numbered + 1
                } else {
                    1
                };
                for item in items {
                    let _ = write!(
                        body,
                        r#"<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="{num}"/></w:numPr></w:pPr>{}</w:p>"#,
                        runs(item, false, &mut parts)
                    );
                }
            }
            Block::Table { header, rows } => {
                let columns = rows.first().map_or(1, Vec::len).max(1);
                let cell_w = (text_w * TWIPS / columns as f64).floor() as i64;
                // The borders and widths are written on the table too, not only in its style: Quick Look (what an
                // iPhone and a Mac show a Word file with) reads them only there.
                let _ = write!(
                    body,
                    r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="{}" w:type="dxa"/><w:tblBorders>{BORDERS}</w:tblBorders><w:tblLayout w:type="fixed"/><w:tblLook w:val="04A0" w:firstRow="1"/></w:tblPr><w:tblGrid>"#,
                    cell_w * columns as i64
                );
                for _ in 0..columns {
                    let _ = write!(body, r#"<w:gridCol w:w="{cell_w}"/>"#);
                }
                body.push_str("</w:tblGrid>");
                for (r, row) in rows.iter().enumerate() {
                    let head = *header && r == 0;
                    body.push_str(if head { r#"<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>"# } else { r#"<w:tr><w:trPr><w:cantSplit/></w:trPr>"# });
                    for cell in row {
                        let fill = if head { format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{}"/>"#, tint(accent)) } else { String::new() };
                        let _ = write!(
                            body,
                            r#"<w:tc><w:tcPr><w:tcW w:w="{cell_w}" w:type="dxa"/>{fill}</w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr>{}</w:p></w:tc>"#,
                            runs(cell, head, &mut parts)
                        );
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
                // Word keeps a paragraph after a table that ends the document.
                if i + 1 == blocks.len() {
                    body.push_str("<w:p/>");
                }
            }
            Block::Image { picture, caption, width } => {
                let n = parts.media.len() + 1;
                let name = format!("image{n}.{}", picture.ext);
                parts.media.push((name.clone(), picture.data.clone()));
                let id = parts.rel("image", format!("media/{name}"), false);
                // At 96 pixels an inch, never larger than it is, as wide as asked of the text and as tall as a page.
                let ratio = picture.height / picture.width.max(1.0);
                let mut w = (picture.width / 96.0).min(text_w * width);
                if w * ratio > text_h {
                    w = text_h / ratio;
                }
                let (cx, cy) = ((w * EMU).round() as i64, (w * ratio * EMU).round() as i64);
                let _ = write!(
                    body,
                    r#"<w:p><w:pPr><w:jc w:val="center"/><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{n}" name="Picture {n}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{n}" name="{name}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
                );
                if let Some(c) = caption {
                    let _ = write!(body, r#"<w:p><w:pPr><w:pStyle w:val="Caption"/></w:pPr>{}</w:p>"#, runs(c, false, &mut parts));
                }
            }
            // A paragraph that starts a page, not a break inside one, which Quick Look draws as a box.
            Block::PageBreak => body.push_str(r#"<w:p><w:pPr><w:pageBreakBefore/><w:spacing w:after="0"/><w:rPr><w:sz w:val="2"/></w:rPr></w:pPr></w:p>"#),
        }
    }
    let (w, h) = ((page_w * TWIPS).round() as i64, (page_h * TWIPS).round() as i64);
    let orient = if paper.landscape { r#" w:orient="landscape""# } else { "" };
    let m = (MARGIN * TWIPS) as i64;
    let document = format!(
        r#"{DECL}<w:document {NS}><w:body>{body}<w:sectPr><w:pgSz w:w="{w}" w:h="{h}"{orient}/><w:pgMar w:top="{m}" w:right="{m}" w:bottom="{m}" w:left="{m}" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );

    let mut doc_rels = format!(
        r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{REL}/numbering" Target="numbering.xml"/>"#
    );
    for (i, (kind, target, external)) in parts.rels.iter().enumerate() {
        let mode = if *external { r#" TargetMode="External""# } else { "" };
        let _ = write!(doc_rels, r#"<Relationship Id="rId{}" Type="{kind}" Target="{}"{mode}/>"#, i + 3, esc(target));
    }
    doc_rels.push_str("</Relationships>");

    let mut out: Vec<(String, Vec<u8>)> = vec![
        (
            "[Content_Types].xml".into(),
            format!(
                r#"{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Override PartName="/word/document.xml" ContentType="{CT}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{CT}.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="{CT}.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#
            )
            .into_bytes(),
        ),
        (
            "_rels/.rels".into(),
            crate::ooxml::rels(&[(&format!("{REL}/officeDocument"), "word/document.xml"), ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml")]).into_bytes(),
        ),
        ("word/document.xml".into(), document.into_bytes()),
        ("word/_rels/document.xml.rels".into(), doc_rels.into_bytes()),
        ("word/styles.xml".into(), styles(accent).into_bytes()),
        ("word/numbering.xml".into(), numbering(parts.numbered).into_bytes()),
        (
            "docProps/core.xml".into(),
            format!(r#"{DECL}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>OpenRustBot</dc:creator></cp:coreProperties>"#, esc(title)).into_bytes(),
        ),
    ];
    out.extend(parts.media.into_iter().map(|(name, data)| (format!("word/media/{name}"), data)));
    zip(&out)
}

/// The runs as Word's: `bold` for all of them, as in a table's header row.
fn runs(runs: &[Run], bold: bool, parts: &mut Parts) -> String {
    let mut out = String::new();
    for r in runs {
        let mut props = String::new();
        if r.link.is_some() {
            props.push_str(r#"<w:rStyle w:val="Hyperlink"/>"#);
        }
        if r.bold || bold {
            props.push_str("<w:b/>");
        }
        if r.italic {
            props.push_str("<w:i/>");
        }
        let mut run = format!("<w:r><w:rPr>{props}</w:rPr>");
        for (i, line) in r.text.split('\n').enumerate() {
            if i > 0 {
                run.push_str("<w:br/>");
            }
            let _ = write!(run, r#"<w:t xml:space="preserve">{}</w:t>"#, esc(line));
        }
        run.push_str("</w:r>");
        match &r.link {
            Some(url) => {
                let id = parts.rel("hyperlink", url.clone(), true);
                let _ = write!(out, r#"<w:hyperlink r:id="{id}">{run}</w:hyperlink>"#);
            }
            None => out.push_str(&run),
        }
    }
    out
}

/// The accent mixed with white, light enough under black text: a table's header row, in a workbook too.
pub(super) fn tint(accent: &str) -> String {
    let channel = |i: usize| accent.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
    (0..3).map(|c| format!("{:02X}", 255 - (255 - u32::from(channel(c * 2))) * 15 / 100)).collect()
}

fn styles(accent: &str) -> String {
    let heading = |n: u8, size: u32, before: u32| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="{before}" w:after="120"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:color w:val="{accent}"/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:style>"#,
            n - 1
        )
    };
    format!(
        r#"{DECL}<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="{FONT}" w:hAnsi="{FONT}" w:eastAsia="{FONT}" w:cs="{FONT}"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="tr-TR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/><w:rPr><w:rFonts w:ascii="{FONT}" w:hAnsi="{FONT}" w:eastAsia="{FONT}" w:cs="{FONT}"/><w:color w:val="1F2328"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:style>{}{}{}<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="{accent}"/></w:pBdr><w:ind w:left="284"/></w:pPr><w:rPr><w:i/><w:color w:val="59636E"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:ind w:left="720"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:color w:val="59636E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="{accent}"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders>{BORDERS}</w:tblBorders><w:tblCellMar><w:top w:w="60" w:type="dxa"/><w:left w:w="100" w:type="dxa"/><w:bottom w:w="60" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr><w:rPr><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr></w:style></w:styles>"#,
        heading(1, 40, 360),
        heading(2, 30, 280),
        heading(3, 25, 240)
    )
}

/// The bullets (list 1) and `numbered` lists after it, each counting from one.
fn numbering(numbered: usize) -> String {
    let level = |fmt: &str, text: &str| {
        format!(r#"<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>"#)
    };
    let mut s = format!(
        r#"{DECL}<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0">{}</w:abstractNum><w:abstractNum w:abstractNumId="1">{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#,
        level("bullet", "\u{2022}"),
        level("decimal", "%1.")
    );
    for n in 0..numbered {
        let _ = write!(s, r#"<w:num w:numId="{}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#, n + 2);
    }
    s + "</w:numbering>"
}

#[cfg(test)]
mod tests {
    use super::super::blocks::runs as marks;
    use super::*;

    #[test]
    fn each_numbered_list_counts_from_one_and_links_go_out() {
        let blocks = vec![
            Block::List { numbered: true, items: vec![marks("a"), marks("b")] },
            Block::List { numbered: false, items: vec![marks("c")] },
            Block::List { numbered: true, items: vec![marks("[d](https://a.test/?x=1&y=2)")] },
            Block::Table { header: true, rows: vec![vec![marks("Ay"), marks("<Tutar>")]] },
        ];
        let bytes = write("T & U", &blocks, &Paper::default(), "2E7D32").unwrap();
        assert_eq!(bytes.get(..4), Some(&b"PK\x03\x04"[..]));
        let numbering = numbering(2);
        assert!(numbering.contains(r#"<w:num w:numId="3">"#) && !numbering.contains(r#"w:numId="4""#));
        let mut parts = Parts::default();
        let linked = runs(&marks("[d](https://a.test/?x=1&y=2)"), false, &mut parts);
        assert!(linked.contains(r#"<w:hyperlink r:id="rId3">"#), "{linked}");
        assert_eq!(parts.rels.first().map(|r| (r.1.as_str(), r.2)), Some(("https://a.test/?x=1&y=2", true)));
        assert_eq!(tint("2E7D32"), "E0ECE1");
    }
}
