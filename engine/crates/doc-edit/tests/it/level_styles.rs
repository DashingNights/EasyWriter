//! The level styles the Style dialog of the tables and indexes lists, in a document that defines none of
//! them (a .docx has no TOC 2 before its first table of contents). The expected definitions are Word's
//! (test/fixtures/word/refs/level-styles.json, made by scripts/word-refs/level-styles.ps1 in a Word of its own), whose document
//! set its text to 11 pt. Word steps a level style's indent by the Normal style's text size.

use ew_doc_edit::doc::{Document, Pos, StoryRef, StyleSheet};
use ew_doc_edit::{Selection, Session};
use serde_json::{Value, json};

const WORD: &str = include_str!("../../../../../test/fixtures/word/refs/level-styles.json");

/// A document whose sheet holds only Normal and Default Paragraph Font, as blank.docx brings it, with the probe's 11 pt text
/// (`w:sz w:val="22"` in scripts/word-refs/level-styles.py).
fn bare() -> Session {
    bare_with("Entry")
}

/// [`bare`] holding paragraphs `text`, one a line.
fn bare_with(text: &str) -> Session {
    let mut s = Session::new(Document::from_text(text));
    let builtin = StyleSheet::builtin();
    let mut sheet = StyleSheet::empty();
    sheet.default_chr.size = Some(11.0);
    for id in ["Normal", "DefaultParagraphFont"] {
        sheet.upsert(builtin.get(id).cloned().unwrap());
    }
    s.doc.styles = sheet.into();
    s
}

/// Attribute `name` of the first element `element` in Word's `<w:style>`, in points (twentieths for lengths, halves for a size).
fn points(xml: &str, element: &str, name: &str, per_point: f64) -> Option<f64> {
    let at = xml.find(&format!("<{element} "))?;
    let tag = &xml[at..at + xml[at..].find('>')?];
    let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = &tag[from..from + tag[from..].find('"')?];
    Some(value.parse::<f64>().ok()? / per_point)
}

#[test]
fn every_level_style_reads_as_word_defines_it_while_the_document_lacks_it() {
    let word: Value = serde_json::from_str(WORD).expect("level-styles.json is JSON");
    let mut s = bare();
    for (name, xml) in word["styles"].as_object().expect("styles") {
        let xml = xml.as_str().unwrap();
        let got = s
            .run("styles.get", &json!({ "style": name }))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(got["name"], json!(name), "{got}");
        assert_eq!(got["latent"], json!(true), "{name}");
        assert_eq!(got["builtIn"], json!(true), "{name}: Delete stays off");
        assert_eq!(got["basedOn"], json!("Normal"), "{name}");
        assert_eq!(got["next"], json!("Normal"), "{name}");
        let para = &got["para"];
        let checks = [
            (
                "spacing after",
                points(xml, "w:spacing", "w:after", 20.0),
                &para["spaceAfter"],
            ),
            (
                "spacing before",
                points(xml, "w:spacing", "w:before", 20.0),
                &para["spaceBefore"],
            ),
            (
                "left indent",
                points(xml, "w:ind", "w:left", 20.0),
                &para["indentLeft"],
            ),
            (
                "hanging",
                points(xml, "w:ind", "w:hanging", -20.0),
                &para["indentFirst"],
            ),
            (
                "size",
                points(xml, "w:sz", "w:val", 2.0),
                &got["chr"]["size"],
            ),
        ];
        for (what, want, have) in checks {
            assert_eq!(have.as_f64(), want, "{name}: {what} in {got}");
        }
        assert_eq!(
            got["chr"]["bold"].as_bool(),
            xml.contains("<w:b/>").then_some(true),
            "{name}: bold"
        );
        if xml.contains("w:lineRule=\"auto\"") {
            let line = points(xml, "w:spacing", "w:line", 240.0);
            assert_eq!(para["lineSpacing"]["value"].as_f64(), line, "{name}");
        }
    }
    assert!(
        s.doc.styles.get("TOC2").is_none() && s.doc.styles.get("Index1").is_none(),
        "reading adds nothing"
    );
}

/// Modify Style's OK on a level style the document lacks defines it from its built-in definition, in one undo step.
#[test]
fn modify_style_on_a_latent_level_style_defines_it_from_its_own_definition() {
    let mut s = bare();
    let before = s.doc.clone();
    s.run(
        "styles.define",
        &json!({ "style": "TOC2", "name": "TOC 2", "basedOn": "Normal", "next": "Normal", "chr": { "bold": true } }),
    )
    .expect("defines TOC 2");
    let toc = s
        .doc
        .styles
        .get("TOC2")
        .expect("the document has TOC 2 now");
    assert_eq!(
        (
            toc.name.as_str(),
            toc.builtin,
            toc.para.indent_left,
            toc.chr.bold
        ),
        ("TOC 2", true, Some(11.0), Some(true)),
        "its indent kept, the change on top"
    );
    s.run("edit.undo", &json!({})).expect("undoes");
    assert!(s.doc.same_content(&before), "one undo takes it back");
    assert!(s.doc.styles.get("TOC2").is_none());
    s.run(
        "styles.define",
        &json!({ "style": "Index1", "name": "Index 1", "chr": { "italic": true } }),
    )
    .expect("defines Index 1");
    let index = s.doc.styles.get("Index1").unwrap();
    assert_eq!(
        (index.para.indent_left, index.para.indent_first),
        (Some(11.0), Some(-11.0))
    );
}

/// The left indent and first line of style `name` as `styles.get` reads it.
fn indents(s: &mut Session, name: &str) -> (Value, Value) {
    let got = s
        .run("styles.get", &json!({ "style": name }))
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    (
        got["para"]["indentLeft"].clone(),
        got["para"]["indentFirst"].clone(),
    )
}

/// Word's step is the Normal style's text size: TOC 2 one step in, Index 2 two steps in with its first line hanging back one. A
/// level style the document adds (applying it) is made by the same rule, and a new document, whose text is 12 pt, keeps its
/// 12 pt TOC steps.
#[test]
fn a_level_styles_step_is_the_normal_styles_text_size() {
    let mut s = bare();
    assert_eq!(indents(&mut s, "TOC 2"), (json!(11.0), Value::Null));
    assert_eq!(indents(&mut s, "Index 2"), (json!(22.0), json!(-11.0)));
    s.run("para.style", &json!({ "style": "Index 2" }))
        .expect("applies Index 2");
    let index = s
        .doc
        .styles
        .get("Index2")
        .expect("the document has Index 2 now");
    assert_eq!(
        (index.para.indent_left, index.para.indent_first),
        (Some(22.0), Some(-11.0))
    );

    let mut s = Session::new(Document::from_text("Entry"));
    assert_eq!(
        indents(&mut s, "TOC 2"),
        (json!(12.0), Value::Null),
        "a new document's own TOC 2"
    );
    assert_eq!(indents(&mut s, "TOC 3"), (json!(24.0), Value::Null));
    assert_eq!(indents(&mut s, "Index 2"), (json!(24.0), json!(-12.0)));
}

/// A table of contents inserted into a document that lacks the TOC level styles adds each one its entries use, so its levels
/// lay out indented as Word lays them out.
#[test]
fn a_table_of_contents_adds_the_level_styles_its_entries_use() {
    let mut s = bare_with("One\nTwo\nBody");
    let builtin = StyleSheet::builtin();
    for id in ["Heading1", "Heading2"] {
        s.doc.styles_mut().upsert(builtin.get(id).cloned().unwrap());
    }
    for (k, style) in ["Heading1", "Heading2"].into_iter().enumerate() {
        s.doc
            .para_mut(StoryRef::Body, &Pos::body(k, 0).path)
            .expect("a paragraph")
            .props
            .style = Some(style.to_owned());
    }
    s.sel = Selection::caret(Pos::body(0, 0));
    s.run("references.toc", &json!({ "hyperlinks": false }))
        .expect("inserts a table of contents");
    let toc2 = s.doc.styles.get("TOC2").expect("TOC 2 is added");
    assert_eq!(toc2.para.indent_left, Some(11.0), "one 11 pt step in");
    assert!(s.doc.styles.get("TOC1").is_some(), "TOC 1 is added");
    assert!(
        s.doc.styles.get("TOC3").is_none(),
        "no level the entries leave out"
    );
}
