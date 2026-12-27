//! A tracked change of a table cell or its row painted in Track Changes Options' cell colours under the cell's text, and the
//! rows Display for Review leaves out. Word keeps the colours as the person's options, light blue for inserted cells, pink for
//! deleted and light yellow for merged by default, and No Markup and Simple Markup leave a deleted row out where Original
//! leaves an inserted row out. The RGB values are
//! Super's own, as Word's were not read.

use ew_doc::props::{CellMerge, HeightRule, Rgb};
use ew_doc::{Block, CharProps, Document, Paragraph, Revision, RevisionKind, Table};

use crate::display::{CellColor, DisplayOptions, Draw, page_display};
use crate::{Arc, HideDeleted, LayoutCache, LayoutOptions, Placed, layout};

const LIGHT_BLUE: Rgb = Rgb(0xcc, 0xe5, 0xff);
const PINK: Rgb = Rgb(0xff, 0xcc, 0xe5);
const LIGHT_YELLOW: Rgb = Rgb(0xff, 0xf5, 0xb3);

fn record(d: &mut Document, kind: RevisionKind) -> u32 {
    d.add_revision(Revision::new(kind, "Ann", "2026-12-09T10:00:00Z"))
}

/// A 2 by 2 table holding A1 B1 / A2 B2 and a paragraph after it; `mark` sets its tracked changes.
fn marked(mark: impl FnOnce(&mut Document, &mut Table)) -> Document {
    let mut d = Document::new();
    let mut t = Table::new(2, 2, 432.0);
    for (r, row) in t.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            let text = format!("{}{}", ["A", "B"][c], r + 1);
            cell.blocks = vec![ew_doc::para_block(Paragraph::with_text(
                &text,
                CharProps::default(),
            ))];
        }
    }
    mark(&mut d, &mut t);
    d.body = vec![
        Arc::new(Block::Table(t)),
        ew_doc::para_block(Paragraph::with_text("After", CharProps::default())),
    ];
    d
}

fn draws(d: &Document, opts: &DisplayOptions) -> Vec<Draw> {
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    page_display(d, &l.pages[0], opts)
}

fn fills(items: &[Draw], color: Rgb) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i, Draw::Fill { color: c, .. } if *c == color))
        .map(|(n, _)| n)
        .collect()
}

/// A cell (0, 0) inserted, (0, 1) deleted and (1, 0) merged.
fn three_marks() -> Document {
    marked(|d, t| {
        t.rows[0].cells[0].props.ins = Some(record(d, RevisionKind::Insert));
        t.rows[0].cells[1].props.del = Some(record(d, RevisionKind::Delete));
        t.rows[1].cells[0].props.merge = Some(CellMerge {
            rev: record(d, RevisionKind::Format),
            ..Default::default()
        });
    })
}

#[test]
fn marked_cells_paint_their_colours_under_their_text() {
    let items = draws(&three_marks(), &DisplayOptions::default());
    let blue = fills(&items, LIGHT_BLUE);
    assert_eq!(blue.len(), 1, "one inserted cell in light blue");
    assert_eq!(fills(&items, PINK).len(), 1, "one deleted cell in pink");
    assert_eq!(
        fills(&items, LIGHT_YELLOW).len(),
        1,
        "one merged cell in light yellow"
    );
    let a1 = items
        .iter()
        .position(|i| matches!(i, Draw::Glyphs { text, .. } if text.starts_with("A1")))
        .expect("A1's glyph run");
    assert!(blue[0] < a1, "the colour lies under the cell's text");
}

#[test]
fn a_marked_row_paints_its_cells() {
    let d = marked(|d, t| t.rows[1].props.del = Some(record(d, RevisionKind::Delete)));
    let items = draws(&d, &DisplayOptions::default());
    assert_eq!(
        fills(&items, PINK).len(),
        2,
        "both cells of the deleted row"
    );
}

#[test]
fn no_cell_colour_without_markup() {
    let d = three_marks();
    let off = DisplayOptions {
        markup: false,
        ..DisplayOptions::default()
    };
    let mut hidden = DisplayOptions::default();
    hidden.revisions.insertions_deletions = false;
    for opts in [off, hidden] {
        let items = draws(&d, &opts);
        for color in [LIGHT_BLUE, PINK, LIGHT_YELLOW] {
            assert!(
                fills(&items, color).is_empty(),
                "{color:?} needs markup and insertions and deletions shown"
            );
        }
    }
}

#[test]
fn by_author_and_no_highlight() {
    let d = three_marks();
    let mut opts = DisplayOptions::default();
    opts.revisions.inserted_cell_color = CellColor::ByAuthor;
    assert_eq!(
        fills(&draws(&d, &opts), Rgb(0xec, 0xc7, 0xe3)).len(),
        1,
        "the first author's colour at a quarter strength"
    );
    opts.revisions.inserted_cell_color = CellColor::None;
    let items = draws(&d, &opts);
    assert!(
        fills(&items, LIGHT_BLUE).is_empty() && fills(&items, Rgb(0xec, 0xc7, 0xe3)).is_empty(),
        "no highlight draws no fill"
    );
}

/// The top and height of each row's cell on the first page, by row.
fn rows_placed(d: &Document, opts: &LayoutOptions) -> Vec<(usize, f32, f32)> {
    let l = layout(d, &mut LayoutCache::new(), opts);
    l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Cell { row, rect, .. } => Some((*row, rect.y, rect.h)),
            _ => None,
        })
        .collect()
}

#[test]
fn views_leave_rows_out() {
    let mut d = Document::new();
    let mut t = Table::new(3, 1, 432.0);
    t.props.style = None;
    t.props.cell_margins = Some([0.0; 4]);
    for row in &mut t.rows {
        row.props.height = Some(20.0);
        row.props.height_rule = HeightRule::Exact;
    }
    t.rows[1].props.del = Some(record(&mut d, RevisionKind::Delete));
    t.rows[2].props.ins = Some(record(&mut d, RevisionKind::Insert));
    d.body = vec![
        Arc::new(Block::Table(t)),
        ew_doc::para_block(Paragraph::with_text("After", CharProps::default())),
    ];
    let rows = |opts: &LayoutOptions| -> Vec<usize> {
        rows_placed(&d, opts).iter().map(|r| r.0).collect()
    };
    assert_eq!(
        rows(&LayoutOptions::default()),
        [0, 1, 2],
        "All Markup keeps every row"
    );
    let no_markup = LayoutOptions {
        hide_deleted: true,
        ..LayoutOptions::default()
    };
    assert_eq!(rows(&no_markup), [0, 2], "the deleted row is left out");
    let placed = rows_placed(&d, &no_markup);
    assert!(
        (placed[1].1 - (placed[0].1 + 20.0)).abs() < 0.01,
        "the row below moves up to row 0's bottom: {placed:?}"
    );
    let original = LayoutOptions {
        hide_marked: HideDeleted::ORIGINAL,
        ..LayoutOptions::default()
    };
    assert_eq!(
        rows(&original),
        [0, 1],
        "Original leaves the inserted row out"
    );
}
