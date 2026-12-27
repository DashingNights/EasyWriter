//! A table row's tracked insertion and deletion (`w:trPr`'s `w:ins` and `w:del`) and a cell's tracked insertion, deletion and
//! merge change (`w:tcPr`'s `w:cellIns`, `w:cellDel` and `w:cellMerge`), ECMA-376 Part 1 §17.13.5. Fixtures are hand-written
//! from the spec.

use std::io::{Read, Write};

use ew_doc::RevisionKind;
use ew_doc::props::VMerge;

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
            .expect("a zip entry");
        zw.write_all(bytes).expect("the entry's bytes");
    }
    zw.finish().expect("the zip").into_inner()
}

fn document_xml(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    let mut s = String::new();
    z.by_name("word/document.xml")
        .expect("the document part")
        .read_to_string(&mut s)
        .expect("utf-8");
    s
}

const ANN: &str = r#"w:author="Ann" w:date="2026-12-07T10:00:00Z""#;

fn cell(mark: &str, text: &str) -> String {
    format!(
        r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/>{mark}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#
    )
}

fn row(trpr: &str, cells: [String; 2]) -> String {
    format!("<w:tr>{trpr}{}{}</w:tr>", cells[0], cells[1])
}

/// The XML between the first `<open>` and the first `</close>` after it.
fn between<'a>(xml: &'a str, open: &str, close: &str) -> &'a str {
    let a = xml
        .find(open)
        .unwrap_or_else(|| panic!("no {open} in {xml}"));
    let b = xml[a..]
        .find(close)
        .unwrap_or_else(|| panic!("no {close} in {xml}"));
    &xml[a..a + b + close.len()]
}

/// Whether `xml` holds an empty `tag` with some `w:id` and then exactly `rest` as its other attributes.
fn has_mark(xml: &str, tag: &str, rest: &str) -> bool {
    let open = format!("<{tag} w:id=\"");
    xml.match_indices(&open).any(|(at, _)| {
        let after = &xml[at + open.len()..];
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        digits > 0 && after[digits..].starts_with(&format!("\" {rest}/>"))
    })
}

#[test]
fn row_and_cell_revisions_round_trip() {
    let body = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>{}{}{}</w:tbl><w:p/>"#,
        row(
            &format!(r#"<w:trPr><w:ins w:id="1" {ANN}/></w:trPr>"#),
            [cell("", "A1"), cell("", "B1")]
        ),
        row(
            &format!(r#"<w:trPr><w:del w:id="2" {ANN}/></w:trPr>"#),
            [
                cell("", "A2"),
                cell(&format!(r#"<w:cellDel w:id="5" {ANN}/>"#), "B2")
            ]
        ),
        row(
            "",
            [
                cell(&format!(r#"<w:cellIns w:id="3" {ANN}/>"#), "A3"),
                cell(
                    r#"<w:cellMerge w:id="4" w:author="Ben" w:date="2026-12-07T11:00:00Z" w:vMerge="rest" w:vMergeOrig="cont"/>"#,
                    "B3"
                )
            ]
        ),
    );
    let d = ew_docx::read(&docx(&body)).expect("the file reads");
    let t = d.body.iter().find_map(|b| b.as_table()).expect("a table");
    let record = |key: Option<u32>| {
        let r = key
            .and_then(|k| d.revisions.get(&k))
            .unwrap_or_else(|| panic!("no record for {key:?}"));
        (r.kind, r.author.as_str(), r.date.as_str())
    };
    let ann = |kind| (kind, "Ann", "2026-12-07T10:00:00Z");
    assert_eq!(
        record(t.rows[0].props.ins),
        ann(RevisionKind::Insert),
        "row 1's w:ins"
    );
    assert_eq!(
        record(t.rows[1].props.del),
        ann(RevisionKind::Delete),
        "row 2's w:del"
    );
    assert_eq!(
        record(t.rows[2].cells[0].props.ins),
        ann(RevisionKind::Insert),
        "A3's w:cellIns"
    );
    assert_eq!(
        record(t.rows[1].cells[1].props.del),
        ann(RevisionKind::Delete),
        "B2's w:cellDel"
    );
    let merge = t.rows[2].cells[1].props.merge.expect("B3's w:cellMerge");
    assert_eq!(
        (merge.v_merge, merge.v_merge_orig),
        (Some(VMerge::Restart), Some(VMerge::Continue)),
        "w:vMerge is rest and w:vMergeOrig cont"
    );
    assert_eq!(
        record(Some(merge.rev)),
        (RevisionKind::Format, "Ben", "2026-12-07T11:00:00Z"),
        "the merge's record"
    );
    assert!(
        t.rows[0].props.del.is_none()
            && t.rows[2].props.ins.is_none()
            && t.rows[0]
                .cells
                .iter()
                .all(|c| c.props.ins.is_none() && c.props.del.is_none() && c.props.merge.is_none()),
        "nothing else holds a revision"
    );

    let out = ew_docx::write(&d).expect("the document saves");
    let xml = document_xml(&out);
    let rows: Vec<&str> = xml.split("<w:tr>").skip(1).collect();
    assert_eq!(rows.len(), 3, "{xml}");
    assert!(
        has_mark(between(rows[0], "<w:trPr>", "</w:trPr>"), "w:ins", ANN),
        "row 1's w:trPr holds its w:ins: {}",
        rows[0]
    );
    assert!(
        has_mark(between(rows[1], "<w:trPr>", "</w:trPr>"), "w:del", ANN),
        "row 2's w:trPr holds its w:del: {}",
        rows[1]
    );
    let cells = |row: &str| -> Vec<String> {
        row.split("<w:tc>")
            .skip(1)
            .map(|c| between(c, "<w:tcPr>", "</w:tcPr>").to_string())
            .collect()
    };
    let (r2, r3) = (cells(rows[1]), cells(rows[2]));
    assert!(has_mark(&r2[1], "w:cellDel", ANN), "B2: {}", r2[1]);
    assert!(has_mark(&r3[0], "w:cellIns", ANN), "A3: {}", r3[0]);
    assert!(
        has_mark(
            &r3[1],
            "w:cellMerge",
            r#"w:author="Ben" w:date="2026-12-07T11:00:00Z" w:vMerge="rest" w:vMergeOrig="cont""#
        ),
        "B3: {}",
        r3[1]
    );
    for (name, c) in [("A1", &cells(rows[0])[0]), ("A2", &r2[0])] {
        assert!(
            !c.contains("w:cellIns") && !c.contains("w:cellDel") && !c.contains("w:cellMerge"),
            "{name} holds no revision: {c}"
        );
    }
    assert!(
        !rows[2].contains("<w:trPr>"),
        "row 3 writes no w:trPr: {}",
        rows[2]
    );

    let back = ew_docx::read(&out).expect("the save reads");
    assert_eq!(
        back.body.iter().find_map(|b| b.as_table()),
        Some(t),
        "the saved table reads as the first read"
    );
}

#[test]
fn a_row_format_change_holds_no_revision_in_its_old_properties() {
    let body = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>{}</w:tbl><w:p/>"#,
        row(
            &format!(
                r#"<w:trPr><w:cantSplit/><w:ins w:id="1" {ANN}/><w:trPrChange w:id="2" {ANN}><w:trPr/></w:trPrChange></w:trPr>"#
            ),
            [cell("", "A1"), cell("", "B1")]
        ),
    );
    let d = ew_docx::read(&docx(&body)).expect("the file reads");
    let xml = document_xml(&ew_docx::write(&d).expect("the document saves"));
    let trpr = between(&xml, "<w:trPr>", "<w:trPrChange");
    assert!(
        has_mark(trpr, "w:ins", ANN),
        "the row's w:ins comes before its w:trPrChange: {xml}"
    );
    let change = between(&xml, "<w:trPrChange", "</w:trPrChange>");
    assert!(
        !change.contains("<w:ins") && !change.contains("<w:del"),
        "the old properties hold no revision: {change}"
    );
}
