use super::*;
use crate::documents::blocks::{Block, runs};
use crate::documents::{Paper, docx, xlsx};

fn edits(given: Value) -> Vec<Edit> {
    serde_json::from_value(given).unwrap()
}

fn done(data: &[u8], given: Value) -> Vec<u8> {
    edited(data, &edits(given)).unwrap().0
}

fn refused(data: &[u8], given: Value) -> String {
    edited(data, &edits(given)).unwrap_err().to_string()
}

fn told(data: &[u8], sheet: &str) -> String {
    match File::open(data, Some(sheet)).unwrap() {
        File::Word(w) => w.told(1, MOST),
        File::Deck(d) => d.told(1, MOST),
        File::Book(b) => b.told(Some(sheet), None, 1, MOST).unwrap(),
    }
}

fn part(data: &[u8], name: &str) -> String {
    String::from_utf8(Package::open(data).unwrap().get(name).unwrap_or_default().to_vec()).unwrap()
}

fn letter() -> Vec<u8> {
    let table = Block::Table { header: true, rows: vec![vec![runs("Kalem"), runs("Tutar")], vec![runs("Vida"), runs("10")], vec![runs("Somun"), runs("20")]] };
    let blocks = vec![Block::Heading { level: 1, text: runs("Teklif") }, Block::Paragraph(runs("Sayın **Ali** Bey,")), table, Block::Paragraph(runs("Saygılarımla"))];
    docx::write("Teklif", &blocks, &Paper::default(), "2E7D32").unwrap()
}

/// A workbook written by the sheets' own words, with whatever else a test puts in them.
fn book(sheets: &[(&str, &str)], more: &[(&str, &str)]) -> Vec<u8> {
    let given: Value = sheets.iter().map(|(n, _)| json!({ "name": n, "rows": [["x"]] })).collect();
    let made = xlsx::write("Kitap", &xlsx::read(&given).unwrap(), "E0ECE1").unwrap();
    let mut pkg = Package::open(&made).unwrap();
    for (i, (_, xml)) in sheets.iter().enumerate() {
        let xml = format!(r#"<worksheet xmlns="{}" xmlns:r="{}">{xml}</worksheet>"#, xlsx::MAIN, crate::ooxml::REL);
        pkg.put(&format!("xl/worksheets/sheet{}.xml", i + 1), xml.into_bytes());
    }
    for (name, xml) in more {
        pkg.put(name, xml.as_bytes().to_vec());
    }
    pkg.write().unwrap()
}

const LIST: &str = r#"<dimension ref="A1:C4"/><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Kalem</t></is></c><c r="B1" t="inlineStr"><is><t>Adet</t></is></c><c r="C1" t="inlineStr"><is><t>Tutar</t></is></c></row><row r="2" ht="20"><c r="A2" t="inlineStr"><is><t>Vida</t></is></c><c r="B2"><v>2</v></c><c r="C2"><f t="shared" ref="C2:C3" si="0">B2*10</f><v>20</v></c></row><row r="3"><c t="inlineStr"><is><t>Somun</t></is></c><c><v>3</v></c><c><f t="shared" si="0"/><v>30</v></c></row><row r="4"><c r="C4"><f>SUM(C2:C3)</f><v>50</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A4:B4"/></mergeCells>"#;

#[test]
fn a_word_file_is_read_with_numbers_and_changed_by_them() {
    let file = letter();
    let read = told(&file, "");
    assert!(read.contains("] Teklif\n") && read.contains("Sayın Ali Bey,") && read.contains("[table 1, row 3, column 2") && read.contains("Saygılarımla"), "{read}");
    let number = |words: &str| read.lines().find(|l| l.ends_with(words)).unwrap().split('.').next().unwrap().parse::<usize>().unwrap();
    let (dear, bye) = (number("Sayın Ali Bey,"), number("Saygılarımla"));
    let made = done(
        &file,
        json!([
            { "op": "replace", "find": "Ali Bey", "with": "Ayşe Hanım" },
            { "op": "insert", "after": dear, "texts": ["Bir", "İki & üç"] },
            { "op": "add_rows", "table": 1, "rows": [["Pul", 5]] },
            { "op": "delete_row", "table": 1, "row": 2 },
            { "op": "set_text", "paragraph": bye, "text": "Hoşça kalın" },
        ]),
    );
    let read = told(&made, "");
    let words: Vec<&str> = read.lines().filter_map(|l| l.split_once(". ").map(|(_, w)| w)).map(|w| w.rsplit("] ").next().unwrap_or(w)).collect();
    let words: Vec<&str> = words.into_iter().filter(|w| !w.trim().is_empty()).collect();
    assert_eq!(words, ["Teklif", "Sayın Ayşe Hanım,", "Bir", "İki & üç", "Kalem", "Tutar", "Somun", "20", "Pul", "5", "Hoşça kalın"]);
    // Added twice at one place, they stand in the order they were asked for.
    let twice = done(
        &file,
        json!([
            { "op": "insert", "after": dear, "text": "Bir" }, { "op": "insert", "after": dear, "text": "İki" },
            { "op": "insert", "after": 0, "text": "Üst" }, { "op": "insert", "after": 0, "text": "Alt" },
            { "op": "add_rows", "table": 1, "rows": [["Pul", 5]] }, { "op": "add_rows", "table": 1, "rows": [["Boru", 6]] },
        ]),
    );
    let read = told(&twice, "");
    let at = |words: &str| read.find(words).unwrap_or_else(|| panic!("{words} in {read}"));
    assert!(at("Üst") < at("Alt") && at("Alt") < at("Teklif") && at(" Bir\n") < at("İki") && at("Pul") < at("Boru"), "{read}");
    // What no edit named is byte for byte what it was.
    assert_eq!(part(&made, "word/styles.xml"), part(&file, "word/styles.xml"));
}

#[test]
fn an_edit_that_cannot_be_made_leaves_none_and_says_which() {
    let file = letter();
    let why = refused(&file, json!([{ "op": "replace", "find": "Ali", "with": "Can" }, { "op": "set_text", "paragraph": 99, "text": "x" }]));
    assert!(why.starts_with("Edit 2 (set_text): there is no paragraph 99") && why.ends_with("Nothing was changed."), "{why}");
    assert!(refused(&file, json!([{ "op": "replace", "find": "yok böyle", "with": "" }])).contains("not in the file's text"));
    assert!(refused(&file, json!([{ "op": "set_cells", "cells": { "A1": 1 } }])).contains("there is no edit"));
    assert!(refused(b"hello", json!([{ "op": "replace", "find": "a", "with": "" }])).contains("cannot be read as a Word"));
}

#[test]
fn a_workbooks_cells_are_read_and_written_and_old_values_go() {
    let file = book(&[("Ocak", LIST)], &[]);
    let read = told(&file, "Ocak");
    assert!(read.contains("A3=Somun | B3=3 | C3==B3*10 → 30") && read.contains("Merged: A4:B4"), "{read}");
    let made = done(&file, json!([{ "op": "set_cells", "cells": { "B2": 5, "D1": "=1+", "D2": "'=metin", "A3": "Pul", "E9": true } }]));
    let read = told(&made, "Ocak");
    // The total follows the new number, and what cannot be worked out here keeps no value.
    assert!(read.contains("C2==B2*10 → 50") && read.contains("C4==SUM(C2:C3) → 80"), "{read}");
    assert!(read.contains("D1==1+\n") && read.contains("D2==metin") && read.contains("A3=Pul") && read.contains("E9=TRUE"), "{read}");
    assert!(part(&made, "xl/workbook.xml").contains("fullCalcOnLoad=\"1\"") && !part(&made, "xl/worksheets/sheet1.xml").contains("dimension"));
    assert!(refused(&file, json!([{ "op": "set_cells", "cells": { "B4": 1 } }])).contains("merged cell A4:B4"));
}

#[test]
fn rows_added_before_a_total_are_in_it_and_everything_below_follows() {
    let sheet = format!(
        r#"{LIST}<conditionalFormatting sqref="C2:C3"><cfRule type="expression"><formula>$B2&gt;1</formula></cfRule></conditionalFormatting><hyperlinks><hyperlink ref="C4" location="Ocak!C4"/></hyperlinks>"#
    );
    let file = book(&[("Ocak", &sheet), ("Özet", "<sheetData><row r=\"1\"><c r=\"A1\"><f>Ocak!C4+C4</f></c></row></sheetData>")], &[]);
    let made = done(&file, json!([{ "op": "add_rows", "sheet": "ocak", "after": 3, "rows": [["Pul", 4], ["Boru", 1, 7]] }]));
    let read = told(&made, "Ocak");
    assert!(read.contains("A4=Pul | B4=4 | C4==B4*10 → 40") && read.contains("A5=Boru | B5=1 | C5=7") && read.contains("C6==SUM(C2:C5) → 97"), "{read}");
    let xml = part(&made, "xl/worksheets/sheet1.xml");
    for has in [r#"<mergeCell ref="A6:B6"/>"#, r#"sqref="C2:C5""#, r#"ref="C6" location="Ocak!C6""#, "$B2&gt;1"] {
        assert!(xml.contains(has), "{has} in {xml}");
    }
    assert!(told(&made, "Özet").contains("A1==Ocak!C6+C4"));
    // Without a place they come last, and rows taken out close up again.
    let made = done(&made, json!([{ "op": "delete_rows", "sheet": "Ocak", "row": 2, "to": 3 }, { "op": "add_rows", "sheet": "Ocak", "rows": [["son"]] }]));
    let read = told(&made, "Ocak");
    assert!(read.contains("A2=Pul | B2=4 | C2==B2*10 → 40") && read.contains("C4==SUM(C2:C3) → 47") && read.contains("A5=son"), "{read}");
    // A merged cell of which one cell is left is merged no more.
    let tall = book(&[("Ocak", &LIST.replace("A4:B4", "A2:A3"))], &[]);
    let xml = part(&done(&tall, json!([{ "op": "delete_rows", "row": 3 }])), "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("mergeCell"), "{xml}");
}

#[test]
fn a_table_keeps_its_columns_names_and_takes_in_what_is_added_to_it() {
    let table = r#"<table xmlns="u" id="1" name="T" displayName="T" ref="A1:C3"><autoFilter ref="A1:C3"/><tableColumns count="3"><tableColumn id="1" name="Kalem"/><tableColumn id="2" name="Adet"/><tableColumn id="3" name="Tutar"/></tableColumns></table>"#;
    let rels = format!(r#"<Relationships xmlns="p"><Relationship Id="rId1" Type="{}/table" Target="../tables/table1.xml"/></Relationships>"#, crate::ooxml::REL);
    let sheet = LIST.replace(r#"<row r="4"><c r="C4"><f>SUM(C2:C3)</f><v>50</v></c></row>"#, "").replace("<mergeCells count=\"1\"><mergeCell ref=\"A4:B4\"/></mergeCells>", "");
    let file = book(&[("Ocak", &sheet)], &[("xl/tables/table1.xml", table), ("xl/worksheets/_rels/sheet1.xml.rels", &rels)]);
    let made = done(&file, json!([{ "op": "add_rows", "rows": [["Pul", 1]] }, { "op": "set_cells", "cells": { "B1": 2026 } }]));
    let xml = part(&made, "xl/tables/table1.xml");
    assert!(xml.contains(r#"ref="A1:C4"><autoFilter ref="A1:C4"/>"#) && xml.contains(r#"id="2" name="2026""#), "{xml}");
    assert!(part(&made, "xl/worksheets/sheet1.xml").contains(r#"<t xml:space="preserve">2026</t>"#), "a table's heading is text");
    // What names a column by its heading goes on naming it.
    let named = sheet.replace("<v>2</v></c>", "<v>2</v></c><c r=\"C2\"><f>T[[#This Row],[Adet]]*10</f></c>").replace(r#"<c r="C2"><f t="shared""#, r#"<c r="D2"><f t="shared""#);
    let table_f = table.replace(r#"name="Tutar"/>"#, r#"name="Tutar"><calculatedColumnFormula>T[[#This Row],[Adet]]*10</calculatedColumnFormula></tableColumn>"#);
    let other = "<sheetData><row r=\"1\"><c r=\"A1\"><f>SUM(T[Adet])</f></c></row></sheetData>";
    let file = book(&[("Ocak", &named), ("Özet", other)], &[("xl/tables/table1.xml", &table_f), ("xl/worksheets/_rels/sheet1.xml.rels", &rels)]);
    let made = done(&file, json!([{ "op": "set_cells", "sheet": "Ocak", "cells": { "B1": "Sayı" } }]));
    assert!(told(&made, "Özet").contains("SUM(T[Sayı])") && told(&made, "Ocak").contains("C2==T[[#This Row],[Sayı]]*10"), "{}", told(&made, "Ocak"));
    assert!(part(&made, "xl/tables/table1.xml").contains("T[[#This Row],[Sayı]]*10"));
    assert!(refused(&file, json!([{ "op": "set_cells", "sheet": "Ocak", "cells": { "B1": "kalem" } }])).contains("a name of its own"));
    assert!(refused(&file, json!([{ "op": "delete_rows", "sheet": "Ocak", "row": 2, "to": 3 }])).contains("keeps its header"));
}

#[test]
fn a_file_made_to_take_the_servers_memory_does_not() {
    // One cell far to the right in each of many rows: as a full grid, tens of gigabytes.
    let far = |cell: &str| (2..60_000).map(|r| format!(r#"<row r="{r}">{}</row>"#, cell.replace('#', &r.to_string()))).collect::<String>();
    for (cell, total) in [(r#"<c r="XFD#"/>"#, " → 5"), (r#"<c r="XFD#"><v>1</v></c>"#, "")] {
        let sheet = format!(r#"<sheetData><row r="1"><c r="A1"><v>2</v></c><c r="B1"><f>A1+3</f><v>9</v></c></row>{}</sheetData>"#, far(cell));
        let read = told(&done(&book(&[("Ocak", &sheet)], &[]), json!([{ "op": "set_cells", "cells": { "C1": "x" } }])), "Ocak");
        assert!(read.contains(&format!("B1==A1+3{total} | C1=x")), "{}", read.chars().take(200).collect::<String>());
    }
    // Many parts, each small enough alone.
    let mut pkg = Package::open(&deck()).unwrap();
    for (name, end, many) in [("ppt/slides/slide1.xml", "</p:cSld>", 990_000), ("ppt/slides/slide2.xml", "</p:cSld>", 990_000), ("ppt/presentation.xml", "</p:presentation>", 30_000)] {
        let filled = part(&deck(), name).replace(end, &format!("{}{end}", "<a/>".repeat(many)));
        pkg.put(name, filled.into_bytes());
    }
    assert!(File::open(&pkg.write().unwrap(), None).err().unwrap().to_string().contains("too large"));
}

#[test]
fn a_cell_takes_no_more_than_excel_does() {
    let file = book(&[("Ocak", LIST)], &[]);
    let set = |to: String| json!([{ "op": "set_cells", "cells": { "A2": to } }]);
    assert!(refused(&file, set("ş".repeat(32_768))).contains("at most 32767") && edited(&file, &edits(set("ş".repeat(32_767)))).is_ok());
    assert!(refused(&file, set(format!("={}1", "1+".repeat(5000)))).contains("at most 8192"));
    assert!(refused(&file, json!([{ "op": "replace", "find": "Vida", "with": "x".repeat(40_000) }])).contains("32767"));
}

#[test]
fn dates_are_told_and_taken_as_dates_and_a_sheet_can_be_added() {
    let given = json!([{ "name": "Gün", "columns": [{ "format": "date" }, { "format": "money" }], "rows": [["Tarih", "Tutar"], ["2026-12-21", 5]] }]);
    let file = xlsx::write("Kitap", &xlsx::read(&given).unwrap(), "E0ECE1").unwrap();
    assert!(told(&file, "Gün").contains("A2=2026-12-21 | B2=5"));
    let made = done(&file, json!([{ "op": "add_rows", "rows": [["2027-01-05", 6]] }, { "op": "add_sheet", "name": "Yeni", "rows": [["a", 1], ["b", "=B1*2"]] }]));
    assert!(told(&made, "Gün").contains("A3=2027-01-05 | B3=6"), "{}", told(&made, "Gün"));
    let new = told(&made, "Yeni");
    assert!(new.starts_with("Sheets: Gün, Yeni") && new.contains("A2=b | B2==B1*2 → 2"), "{new}");
    assert!(refused(&file, json!([{ "op": "add_sheet", "name": "gün" }])).contains("already"));
}

const SLIDE: &str = r#"<p:sld xmlns:a="A" xmlns:p="P" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id="2" name="Başlık"/></p:nvSpPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="4"/><a:t>SÖZ</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn deck() -> Vec<u8> {
    let rel = crate::ooxml::REL;
    let types = r#"<Types xmlns="t"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/slides/slide1.xml" ContentType="s"/><Override PartName="/ppt/slides/slide2.xml" ContentType="s"/></Types>"#;
    let main = format!(
        r#"<p:presentation xmlns:p="P" xmlns:r="{rel}"><p:sldIdLst><p:sldId id="256" r:id="rId1"/><p:sldId id="257" r:id="rId2"/></p:sldIdLst><p:extLst><p14:sectionLst><p14:section><p14:sldIdLst><p14:sldId id="256"/><p14:sldId id="257"/></p14:sldIdLst></p14:section></p14:sectionLst></p:extLst></p:presentation>"#
    );
    let link = SLIDE.replace("SÖZ", "iki").replace(r#"<a:rPr sz="4"/>"#, r#"<a:rPr sz="4"><a:hlinkClick r:id="rId7"/></a:rPr>"#);
    let parts = [
        ("[Content_Types].xml", types.to_owned()),
        ("_rels/.rels", format!(r#"<Relationships xmlns="p"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#)),
        ("ppt/presentation.xml", main),
        ("ppt/_rels/presentation.xml.rels", format!(r#"<Relationships xmlns="p"><Relationship Id="rId1" Type="{rel}/slide" Target="slides/slide1.xml"/><Relationship Id="rId2" Type="{rel}/slide" Target="slides/slide2.xml"/></Relationships>"#)),
        ("ppt/slides/slide1.xml", SLIDE.replace("SÖZ", "bir")),
        ("ppt/slides/slide2.xml", link),
        ("ppt/slides/_rels/slide2.xml.rels", format!(r#"<Relationships xmlns="p"><Relationship Id="rId7" Type="{rel}/slide" Target="slide1.xml"/></Relationships>"#)),
    ];
    crate::ooxml::zip(&parts.map(|(n, d)| (n.to_owned(), d.into_bytes()))).unwrap()
}

#[test]
fn slides_are_changed_copied_and_taken_out_with_all_that_names_them() {
    let file = deck();
    assert_eq!(told(&file, ""), "Slide 1:\n1. [Başlık] bir\nSlide 2:\n1. [Başlık] iki\n");
    let made = done(&file, json!([{ "op": "set_text", "slide": 2, "paragraph": 1, "text": "yeni" }, { "op": "copy_slide", "slide": 2 }, { "op": "insert", "slide": 2, "after": 1, "texts": ["alt"] }]));
    assert_eq!(told(&made, ""), "Slide 1:\n1. [Başlık] bir\nSlide 2:\n1. [Başlık] yeni\n2. [Başlık] alt\nSlide 3:\n1. [Başlık] yeni\n");
    let main = part(&made, "ppt/presentation.xml");
    assert!(main.contains(r#"<p:sldId id="258" r:id="rId3"/>"#) && main.contains(r#"<p14:sldId id="257"/><p14:sldId id="258"/>"#), "{main}");

    // What is done to all slides is done to a copy too, and one taken out is not linked to from it.
    let made = done(&file, json!([{ "op": "copy_slide", "slide": 2 }, { "op": "replace", "find": "iki", "with": "üç" }, { "op": "delete_slide", "slide": 1 }]));
    assert_eq!(told(&made, ""), "Slide 1:\n1. [Başlık] üç\nSlide 2:\n1. [Başlık] üç\n");
    let all: String = Package::open(&made).unwrap().parts.iter().map(|(_, d)| String::from_utf8_lossy(d).into_owned()).collect();
    assert!(!all.contains("hlinkClick") && !all.contains("slide1.xml"), "{all}");
    let made = done(&file, json!([{ "op": "copy_slide", "slide": 1 }, { "op": "delete_slide", "slide": 1 }, { "op": "delete_slide", "slide": 2 }]));
    assert_eq!(told(&made, ""), "Slide 1:\n1. [Başlık] bir\n");

    let made = done(&file, json!([{ "op": "delete_slide", "slide": 1 }]));
    assert_eq!(told(&made, ""), "Slide 1:\n1. [Başlık] iki\n");
    let pkg = Package::open(&made).unwrap();
    assert!(pkg.get("ppt/slides/slide1.xml").is_none() && !part(&made, "[Content_Types].xml").contains("slide1.xml"));
    assert!(!part(&made, "ppt/presentation.xml").contains("256") && !part(&made, "ppt/slides/slide2.xml").contains("hlinkClick"), "nothing names the slide that is gone");
    assert!(refused(&file, json!([{ "op": "delete_slide", "slide": 1 }, { "op": "delete_slide", "slide": 2 }])).contains("at least one slide"));
}
