//! The level styles the Style dialog of the tables and indexes lists, in a document that defines none of
//! them (a .docx has no TOC 2 before its first table of contents). The expected definitions are Word's
//! (test/fixtures/word/refs/level-styles.json, made by scripts/word-refs/level-styles.ps1 in a Word of its own); TOC 1 to 9 are
//! StyleSheet::builtin()'s.

use serde_json::{Value, json};
use ew_doc_edit::Session;
use ew_doc_edit::doc::{Document, StyleSheet};

const WORD: &str = include_str!("../../../../../test/fixtures/word/refs/level-styles.json");

/// A document whose sheet holds only Normal and Default Paragraph Font, as blank.docx brings it.
fn bare() -> Session {
    let mut s = Session::new(Document::from_text("Entry"));
    let builtin = StyleSheet::builtin();
    let mut sheet = StyleSheet::empty();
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
        if name.starts_with("TOC ") {
            // StyleSheet::builtin()'s own TOC levels, whose indents are not Word's 11 pt steps.
            continue;
        }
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
    let builtin = StyleSheet::builtin();
    let own = builtin.get("TOC2").unwrap();
    assert_eq!(
        (
            toc.name.as_str(),
            toc.builtin,
            toc.para.indent_left,
            toc.chr.bold
        ),
        ("TOC 2", true, own.para.indent_left, Some(true)),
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
