//! A table cell's diagonal borders: `w:tl2br` and `w:tr2bl` in its `w:tcBorders`, after `w:insideV` (ECMA-376 Part 1, 17.4,
//! CT_TcBorders). Fixtures are hand-written from the spec.

use std::io::{Read, Write};

use ew_doc::props::{Border, BorderStyle, Rgb};

fn docx(body: &str) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
    ] {
        zw.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("a part starts");
        zw.write_all(bytes).expect("a part writes");
    }
    zw.finish().expect("the package closes").into_inner()
}

fn document_xml(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("the package opens");
    let mut s = String::new();
    z.by_name("word/document.xml")
        .expect("the body part")
        .read_to_string(&mut s)
        .expect("the body part reads");
    s
}

fn cell(borders: &str, text: &str) -> String {
    format!(
        r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/><w:tcBorders>{borders}</w:tcBorders></w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#
    )
}

#[test]
fn cell_diagonals_round_trip_after_the_inside_lines() {
    let first = r#"<w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:tl2br w:val="single" w:sz="12" w:space="0" w:color="FF0000"/>"#;
    let second = r#"<w:tr2bl w:val="double" w:sz="4" w:space="0" w:color="auto"/>"#;
    let body = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl><w:p/>"#,
        cell(first, "A"),
        cell(second, "B")
    );
    let read = ew_docx::read(&docx(&body)).expect("the package reads");
    let t = read
        .body
        .iter()
        .find_map(|b| b.as_table())
        .expect("a table");
    let (a, b) = (&t.rows[0].cells[0].props, &t.rows[0].cells[1].props);
    // `w:sz` is in eighths of a point: 12 is 1.5 pt and 4 is 0.5 pt.
    assert_eq!(
        a.diagonal_down,
        Some(Border {
            style: BorderStyle::Single,
            width: 1.5,
            color: Some(Rgb(0xff, 0, 0)),
            space: 0.0
        }),
        "the first cell's w:tl2br"
    );
    assert_eq!(a.diagonal_up, None, "the first cell has no w:tr2bl");
    assert!(
        a.borders.is_some_and(|sides| sides.top.is_some()),
        "the first cell keeps its top line: {:?}",
        a.borders
    );
    assert_eq!(
        b.diagonal_up,
        Some(Border {
            style: BorderStyle::Double,
            width: 0.5,
            color: None,
            space: 0.0
        }),
        "the second cell's w:tr2bl"
    );
    assert_eq!(b.diagonal_down, None, "the second cell has no w:tl2br");
    assert_eq!(b.borders, None, "a diagonal alone sets no side");

    let out = ew_docx::write(&read).expect("the document writes");
    let xml = document_xml(&out);
    let sets: Vec<&str> = xml
        .split("<w:tcBorders>")
        .skip(1)
        .filter_map(|rest| rest.split("</w:tcBorders>").next())
        .collect();
    assert_eq!(sets.len(), 2, "one w:tcBorders a cell: {xml}");
    assert!(
        matches!((sets[0].find("<w:top "), sets[0].find("<w:tl2br ")), (Some(top), Some(diagonal)) if top < diagonal),
        "the first cell's diagonal follows its sides: {}",
        sets[0]
    );
    assert!(
        sets[1].contains("<w:tr2bl ") && !sets[1].contains("<w:top "),
        "the second cell writes its diagonal and no side: {}",
        sets[1]
    );

    let back = ew_docx::read(&out).expect("the written package reads");
    let bt = back
        .body
        .iter()
        .find_map(|b| b.as_table())
        .expect("a table");
    assert_eq!(&bt.rows[0].cells[0].props, a, "the first cell reads back");
    assert_eq!(&bt.rows[0].cells[1].props, b, "the second cell reads back");
}
