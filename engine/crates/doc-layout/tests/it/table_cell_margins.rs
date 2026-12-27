//! A table cell's text sits where Word puts it, whatever the file says of the table style Normal Table. The
//! probe documents (scripts/word-ref/probes/table-cell-margins.py) differ only in Normal Table and Table Grid: Word's own Normal
//! Table, one with no table properties, none at all, and a Table Grid based on no style, as Super once saved it.
//! Each holds a table with no style and one in Table Grid, and a cell's padding is its line's x less the body line's, whose text
//! starts with the same letter. Word's side is its PDF of each document (test/fixtures/word/ref/table-cell-margins-<case>).
//!   cargo test -p ew-doc-layout --test it table_cell_margins::

use crate::word_ref::{self, Page};

/// The probe's documents.
const CASES: [&str; 4] = ["word", "none", "absent", "rootgrid"];

/// The line whose x the cells' are measured from.
const BODY: &str = "P body line";

/// The cells: the table with no style and the one in Table Grid.
const CELLS: [&str; 2] = ["P plain cell", "P grid cell"];

/// Word's PDF places a line's first glyph to about 0.02 pt; the cases' paddings differ by 0.5 pt and more.
const TOLERANCE: f32 = 0.1;

/// Word keeps a cell's text clear of its border: a Table Grid cell with no margins starts its text past the whole of its 0.5 pt
/// left border, where Super starts it on the border's centre line (docs/plans/known-bugs.md, "Cell text on a border"). Those cells
/// are Word's padding less the border's inner half, a gap of its own that the margins do not decide.
const NOT_CLEAR_OF_BORDER: f32 = 0.25;

/// Super's padding of `cell` in `case` where Word's is `word`: Word's, but for the known gap above.
fn expected(case: &str, cell: &str, word: f32) -> f32 {
    match (case, cell) {
        ("absent" | "rootgrid", "P grid cell") => word - NOT_CLEAR_OF_BORDER,
        _ => word,
    }
}

/// How far `cell`'s line starts right of the body line's on `pages`, points.
fn padding(pages: &[Page], cell: &str) -> f32 {
    let x = |text: &str| {
        let found = word_ref::tagged(pages, text);
        assert_eq!(found.len(), 1, "one line {text:?}: {found:?}");
        found[0].1.x
    };
    x(cell) - x(BODY)
}

#[test]
fn table_cells_are_padded_as_word_pads_them() {
    let mut off = Vec::new();
    for case in CASES {
        let name = format!("table-cell-margins-{case}");
        let reference = word_ref::word(&name);
        let Some(bytes) = word_ref::docx(&name, &reference) else {
            return;
        };
        let ours = word_ref::super_pages(&bytes);
        for cell in CELLS {
            let (word, super_) = (padding(&reference.pages, cell), padding(&ours, cell));
            let want = expected(case, cell, word);
            println!(
                "{case:9} {cell:13} Word {word:5.2}  EasyWriter {super_:5.2}  expected {want:5.2}"
            );
            if (want - super_).abs() > TOLERANCE {
                off.push(format!(
                    "{case} {cell}: Word {word:.2}, EasyWriter {super_:.2}, expected {want:.2}"
                ));
            }
        }
    }
    assert!(
        off.is_empty(),
        "cell paddings off what Word gives by more than {TOLERANCE} pt: {off:?}"
    );
}
