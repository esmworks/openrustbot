//! A deck written as a PowerPoint file (Office Open XML). Only what the decks of `slides_create` use is written: one master and one blank layout, text boxes, filled
//! rectangles, pictures and speaker notes. Positions are in inches, as the layouts are drawn; the file holds EMUs.

use crate::ooxml::{DECL, REL, esc, rels, zip};
use std::fmt::Write as _;

/// English Metric Units in an inch.
const EMU: f64 = 914_400.0;
/// 16:9, PowerPoint's "Widescreen", in inches.
pub const WIDTH: f64 = 13.333;
pub const HEIGHT: f64 = 7.5;

pub struct Deck {
    pub title: String,
    pub font: &'static str,
    pub slides: Vec<Slide>,
}

pub struct Slide {
    /// The background colour, as six hex digits.
    pub background: String,
    pub shapes: Vec<Shape>,
    pub notes: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub enum Shape {
    Text { at: Area, paragraphs: Vec<Paragraph> },
    Fill { at: Area, color: String },
    Picture { at: Area, data: Vec<u8>, ext: &'static str },
}

pub struct Paragraph {
    pub text: String,
    /// In points.
    pub size: u32,
    pub bold: bool,
    pub color: String,
    pub bullet: bool,
    /// Space after the paragraph, in points.
    pub after: u32,
}

fn emu(inches: f64) -> i64 {
    (inches * EMU).round() as i64
}

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const CT: &str = "application/vnd.openxmlformats-officedocument.presentationml";
const GROUP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
const CLR_MAP: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;

fn xfrm(a: Area) -> String {
    format!(r#"<a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>"#, emu(a.x), emu(a.y), emu(a.w.max(0.01)), emu(a.h.max(0.01)))
}

fn paragraph(p: &Paragraph, font: &str) -> String {
    let after = format!(r#"<a:spcAft><a:spcPts val="{}"/></a:spcAft>"#, p.after * 100);
    let ppr = if p.bullet {
        // The bullet takes the text's colour: left to the reader it is black, unseen on a dark slide.
        format!(r#"<a:pPr marL="342900" indent="-342900">{after}<a:buClr><a:srgbClr val="{}"/></a:buClr><a:buFont typeface="Arial"/><a:buChar char="&#8226;"/></a:pPr>"#, p.color)
    } else {
        format!("<a:pPr>{after}<a:buNone/></a:pPr>")
    };
    let rpr = format!(
        r#"<a:rPr lang="en-US" sz="{}" b="{}" dirty="0"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font}"/><a:cs typeface="{font}"/></a:rPr>"#,
        p.size * 100,
        u8::from(p.bold),
        p.color
    );
    let end = format!(r#"<a:endParaRPr lang="en-US" sz="{}" dirty="0"/>"#, p.size * 100);
    // A line break inside the text is a line of its own in the same paragraph.
    let mut runs = String::new();
    for (i, line) in p.text.lines().enumerate() {
        if i > 0 {
            let _ = write!(runs, "<a:br>{rpr}</a:br>");
        }
        let _ = write!(runs, "<a:r>{rpr}<a:t>{}</a:t></a:r>", esc(line));
    }
    format!("<a:p>{ppr}{runs}{end}</a:p>")
}

/// A slide's XML and the pictures it refers to, which take the relationship ids after its layout's (`rId1`).
fn slide_xml<'a>(slide: &'a Slide, font: &str) -> (String, Vec<(&'a [u8], &'static str)>) {
    let mut tree = String::new();
    let mut pictures = vec![];
    for (i, shape) in slide.shapes.iter().enumerate() {
        let id = i + 2;
        match shape {
            Shape::Text { at, paragraphs } => {
                let body: String = paragraphs.iter().map(|p| paragraph(p, font)).collect();
                let _ = write!(
                    tree,
                    r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:normAutofit/></a:bodyPr><a:lstStyle/>{body}</p:txBody></p:sp>"#,
                    xfrm(*at)
                );
            }
            Shape::Fill { at, color } => {
                let _ = write!(
                    tree,
                    r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{color}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#,
                    xfrm(*at)
                );
            }
            Shape::Picture { at, data, ext } => {
                pictures.push((data.as_slice(), *ext));
                let _ = write!(
                    tree,
                    r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Picture {id}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId{}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#,
                    pictures.len() + 1,
                    xfrm(*at)
                );
            }
        }
    }
    let xml = format!(
        r#"{DECL}<p:sld {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{GROUP}{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
        slide.background
    );
    (xml, pictures)
}

fn notes_xml(text: &str, font: &str) -> String {
    let body: String = text
        .lines()
        .map(|l| format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="1200" dirty="0"><a:latin typeface="{font}"/></a:rPr><a:t>{}</a:t></a:r></a:p>"#, esc(l)))
        .collect();
    let body = if body.is_empty() { "<a:p/>".to_owned() } else { body };
    format!(
        r#"{DECL}<p:notes {NS}><p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#
    )
}

fn theme(font: &str) -> String {
    let colors = [("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "1F2328"), ("lt2", "EEECE1"), ("accent1", "2E7D32"), ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"), ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")];
    let scheme: String = colors.iter().map(|(n, c)| format!(r#"<a:{n}><a:srgbClr val="{c}"/></a:{n}>"#)).collect();
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = r#"<a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#;
    format!(
        r#"{DECL}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Leaf"><a:themeElements><a:clrScheme name="Leaf">{scheme}</a:clrScheme><a:fontScheme name="Leaf"><a:majorFont><a:latin typeface="{font}"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="{font}"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Leaf"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#
    )
}

/// The deck as the bytes of a .pptx file.
pub fn write(deck: &Deck) -> anyhow::Result<Vec<u8>> {
    let font = deck.font;
    let mut parts: Vec<(String, Vec<u8>)> = vec![];
    let mut overrides = vec![
        ("/ppt/presentation.xml".to_owned(), format!("{CT}.presentation.main+xml")),
        ("/ppt/slideMasters/slideMaster1.xml".to_owned(), format!("{CT}.slideMaster+xml")),
        ("/ppt/slideLayouts/slideLayout1.xml".to_owned(), format!("{CT}.slideLayout+xml")),
        ("/ppt/theme/theme1.xml".to_owned(), "application/vnd.openxmlformats-officedocument.theme+xml".to_owned()),
        ("/docProps/core.xml".to_owned(), "application/vnd.openxmlformats-package.core-properties+xml".to_owned()),
        ("/docProps/app.xml".to_owned(), "application/vnd.openxmlformats-officedocument.extended-properties+xml".to_owned()),
    ];
    let has_notes = deck.slides.iter().any(|s| s.notes.is_some());
    let mut media = 0;
    let mut presentation_rels = vec![(format!("{REL}/slideMaster"), "slideMasters/slideMaster1.xml".to_owned()), (format!("{REL}/theme"), "theme/theme1.xml".to_owned())];
    let mut slide_ids = String::new();
    for (i, slide) in deck.slides.iter().enumerate() {
        let n = i + 1;
        let (xml, pictures) = slide_xml(slide, font);
        let mut slide_rels = vec![(format!("{REL}/slideLayout"), "../slideLayouts/slideLayout1.xml".to_owned())];
        for (data, ext) in pictures {
            media += 1;
            let name = format!("image{media}.{ext}");
            parts.push((format!("ppt/media/{name}"), data.to_vec()));
            slide_rels.push((format!("{REL}/image"), format!("../media/{name}")));
        }
        if let Some(notes) = &slide.notes {
            parts.push((format!("ppt/notesSlides/notesSlide{n}.xml"), notes_xml(notes, font).into_bytes()));
            let r = [(format!("{REL}/notesMaster"), "../notesMasters/notesMaster1.xml".to_owned()), (format!("{REL}/slide"), format!("../slides/slide{n}.xml"))];
            parts.push((format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"), rels(&r.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()).into_bytes()));
            overrides.push((format!("/ppt/notesSlides/notesSlide{n}.xml"), format!("{CT}.notesSlide+xml")));
            slide_rels.push((format!("{REL}/notesSlide"), format!("../notesSlides/notesSlide{n}.xml")));
        }
        parts.push((format!("ppt/slides/slide{n}.xml"), xml.into_bytes()));
        parts.push((format!("ppt/slides/_rels/slide{n}.xml.rels"), rels(&slide_rels.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()).into_bytes()));
        overrides.push((format!("/ppt/slides/slide{n}.xml"), format!("{CT}.slide+xml")));
        presentation_rels.push((format!("{REL}/slide"), format!("slides/slide{n}.xml")));
        let _ = write!(slide_ids, r#"<p:sldId id="{}" r:id="rId{}"/>"#, 255 + n, presentation_rels.len());
    }
    let mut notes_master = String::new();
    if has_notes {
        presentation_rels.push((format!("{REL}/notesMaster"), "notesMasters/notesMaster1.xml".to_owned()));
        notes_master = format!(r#"<p:notesMasterIdLst><p:notesMasterId r:id="rId{}"/></p:notesMasterIdLst>"#, presentation_rels.len());
        // The notes' body placeholder is defined here too: a notes slide's placeholder takes its place from the master.
        let body = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>"#;
        parts.push(("ppt/notesMasters/notesMaster1.xml".to_owned(), format!(r#"{DECL}<p:notesMaster {NS}><p:cSld><p:spTree>{GROUP}{body}</p:spTree></p:cSld>{CLR_MAP}</p:notesMaster>"#).into_bytes()));
        parts.push(("ppt/notesMasters/_rels/notesMaster1.xml.rels".to_owned(), rels(&[(&format!("{REL}/theme"), "../theme/theme2.xml")]).into_bytes()));
        parts.push(("ppt/theme/theme2.xml".to_owned(), theme(font).into_bytes()));
        overrides.push(("/ppt/notesMasters/notesMaster1.xml".to_owned(), format!("{CT}.notesMaster+xml")));
        overrides.push(("/ppt/theme/theme2.xml".to_owned(), "application/vnd.openxmlformats-officedocument.theme+xml".to_owned()));
    }
    let presentation = format!(
        r#"{DECL}<p:presentation {NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>{notes_master}<p:sldIdLst>{slide_ids}</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#,
        emu(WIDTH),
        emu(HEIGHT)
    );
    parts.push(("ppt/presentation.xml".to_owned(), presentation.into_bytes()));
    parts.push(("ppt/_rels/presentation.xml.rels".to_owned(), rels(&presentation_rels.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()).into_bytes()));
    parts.push((
        "ppt/slideMasters/slideMaster1.xml".to_owned(),
        format!(r#"{DECL}<p:sldMaster {NS}><p:cSld><p:spTree>{GROUP}</p:spTree></p:cSld>{CLR_MAP}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#).into_bytes(),
    ));
    parts.push(("ppt/slideMasters/_rels/slideMaster1.xml.rels".to_owned(), rels(&[(&format!("{REL}/slideLayout"), "../slideLayouts/slideLayout1.xml"), (&format!("{REL}/theme"), "../theme/theme1.xml")]).into_bytes()));
    parts.push((
        "ppt/slideLayouts/slideLayout1.xml".to_owned(),
        format!(r#"{DECL}<p:sldLayout {NS} type="blank" preserve="1"><p:cSld name="Blank"><p:spTree>{GROUP}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#).into_bytes(),
    ));
    parts.push(("ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_owned(), rels(&[(&format!("{REL}/slideMaster"), "../slideMasters/slideMaster1.xml")]).into_bytes()));
    parts.push(("ppt/theme/theme1.xml".to_owned(), theme(font).into_bytes()));
    parts.push((
        "docProps/core.xml".to_owned(),
        format!(r#"{DECL}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>OpenRustBot</dc:creator></cp:coreProperties>"#, esc(&deck.title)).into_bytes(),
    ));
    parts.push((
        "docProps/app.xml".to_owned(),
        format!(r#"{DECL}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>OpenRustBot</Application><Slides>{}</Slides></Properties>"#, deck.slides.len()).into_bytes(),
    ));
    parts.push((
        "_rels/.rels".to_owned(),
        rels(&[
            (&format!("{REL}/officeDocument"), "ppt/presentation.xml"),
            ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml"),
            (&format!("{REL}/extended-properties"), "docProps/app.xml"),
        ])
        .into_bytes(),
    ));
    let mut types = format!(
        r#"{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/>"#
    );
    for (part, kind) in &overrides {
        let _ = write!(types, r#"<Override PartName="{part}" ContentType="{kind}"/>"#);
    }
    types.push_str("</Types>");
    // The content types come first, as readers of the format expect.
    parts.insert(0, ("[Content_Types].xml".to_owned(), types.into_bytes()));
    zip(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_holds_every_part_with_the_content_types_first() {
        let deck = Deck {
            title: "T".into(),
            font: "Calibri",
            slides: vec![Slide {
                background: "FFFFFF".into(),
                shapes: vec![Shape::Text {
                    at: Area { x: 1.0, y: 1.0, w: 5.0, h: 1.0 },
                    paragraphs: vec![Paragraph { text: "Merhaba".into(), size: 30, bold: true, color: "000000".into(), bullet: false, after: 0 }],
                }],
                notes: Some("say hi".into()),
            }],
        };
        let bytes = write(&deck).unwrap();
        assert_eq!(bytes.get(..4), Some(&b"PK\x03\x04"[..]));
        assert_eq!(bytes.get(30..49), Some(&b"[Content_Types].xml"[..]));
        let names = String::from_utf8_lossy(&bytes);
        for part in ["ppt/slides/slide1.xml", "ppt/notesSlides/notesSlide1.xml", "ppt/notesMasters/notesMaster1.xml", "ppt/presentation.xml"] {
            assert!(names.contains(part), "{part}");
        }
    }
}
