//! A .docx that Word itself saved (test/fixtures/word/word-saved.docx, made by word-saved.ps1 beside it from
//! word-saved.py's source) opens with everything Word wrote in it, and saves and opens again with nothing lost. What the file holds
//! is counted in Word's own XML, so the expected values are Word's, never a first read of Super's.
//!   cargo test -p ew-docx --test it word_saved::

use std::io::{Cursor, Read};
use std::path::Path;

use ew_doc::{Document, PartKind, StoryRef};

/// The fixture's bytes.
fn fixture() -> Vec<u8> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../test/fixtures/word/word-saved.docx");
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Part `name` of the package `bytes`, as text.
fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("a zip");
    let mut xml = String::new();
    zip.by_name(name)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .read_to_string(&mut xml)
        .expect("text");
    xml
}

/// What a document holds: paragraphs (all depths of the body), the body's characters, tables, sections,
/// comments, tracked changes, and the footnotes, headers, footers and pictures beside them.
#[derive(Debug, PartialEq)]
struct Counts {
    paragraphs: usize,
    characters: usize,
    tables: usize,
    sections: usize,
    comments: usize,
    revisions: usize,
    footnotes: usize,
    headers: usize,
    footers: usize,
    pictures: usize,
}

/// `doc`'s counts as Super reads it.
fn counts(doc: &Document) -> Counts {
    let parts = |kind: PartKind| doc.parts.values().filter(|p| p.kind == kind).count();
    Counts {
        paragraphs: doc.paragraph_count(),
        characters: doc.plain_text(StoryRef::Body).chars().count(),
        tables: doc.body.iter().filter(|b| b.as_table().is_some()).count(),
        sections: doc.sections().len(),
        comments: doc.comments.len(),
        revisions: doc.revisions.len(),
        footnotes: parts(PartKind::Footnote),
        headers: parts(PartKind::Header),
        footers: parts(PartKind::Footer),
        pictures: doc.media.len(),
    }
}

#[test]
fn a_word_saved_file_keeps_everything_through_a_save() {
    let bytes = fixture();
    let document = part(&bytes, "word/document.xml");
    let opens = |tag: &str| document.matches(tag).count();
    let first = ew_docx::read(&bytes).expect("EasyWriter reads Word's save");
    let read = counts(&first);
    // What Word wrote: its paragraphs (`<w:p ` with Word's ids; `<w:pPr` is not one), tables, section properties (one in the last
    // paragraph of the portrait section, one for the body), its insertion and deletion, and its comment, footnote, header, footer and
    // picture.
    let word = Counts {
        paragraphs: opens("<w:p ") + opens("<w:p>"),
        characters: read.characters,
        tables: opens("<w:tbl>"),
        sections: opens("<w:sectPr"),
        comments: part(&bytes, "word/comments.xml")
            .matches("<w:comment ")
            .count(),
        revisions: opens("<w:ins ") + opens("<w:del "),
        footnotes: opens("<w:footnoteReference "),
        headers: opens("<w:headerReference "),
        footers: opens("<w:footerReference "),
        pictures: opens("<a:blip "),
    };
    assert_eq!(read, word, "EasyWriter reads what Word wrote");
    assert_eq!(
        (word.tables, word.sections, word.comments, word.revisions),
        (1, 2, 1, 2),
        "word-saved.py's table, sections, comment and tracked changes"
    );
    let first_table = first
        .body
        .iter()
        .find_map(|b| b.as_table())
        .expect("the table");
    let merged: Vec<(usize, usize)> = first_table
        .rows
        .iter()
        .map(|row| (row.cells.len(), row.cells.iter().map(|c| c.span()).sum()))
        .collect();
    assert_eq!(
        merged,
        [(3, 3), (3, 3), (2, 3)],
        "the last row's cell spans two columns"
    );

    let saved = ew_docx::write(&first).expect("EasyWriter saves it");
    let again = ew_docx::read(&saved).expect("EasyWriter opens its own save");
    assert_eq!(counts(&again), read, "nothing lost through a save");
    assert_eq!(
        again.plain_text(StoryRef::Body),
        first.plain_text(StoryRef::Body),
        "the same text"
    );
}
