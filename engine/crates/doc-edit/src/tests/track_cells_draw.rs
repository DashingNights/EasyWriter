//! Merge Cells and Split Cells under Track Changes, which Word makes untracked once the person agrees, the four table cell
//! colours of Track Changes Options, and the rows Display for Review leaves out. Expected values are Word's.

use ew_doc_layout::Placed;
use serde_json::{Value, json};

use super::revision_checks::{caret_in, cells, run, table, table_session};
use crate::Session;

/// [`table_session`] with Track Changes on.
fn tracked() -> Session {
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s
}

fn changes(s: &mut Session) -> Vec<Value> {
    match run(s, "review.changes", json!({})) {
        Value::Array(list) => list,
        other => panic!("review.changes: {other}"),
    }
}

fn row_cells(s: &Session, r: usize) -> usize {
    table(s).map_or(0, |t| t.rows[r].cells.len())
}

fn refused_untracked(s: &mut Session, id: &str, v: Value) {
    let before = s.doc.clone();
    let e = s.run(id, &v).expect_err("refused while tracking");
    assert!(
        e.to_string().contains("untracked"),
        "{id} {v} names the flag: {e}"
    );
    assert_eq!(s.doc, before, "{id} {v} changed nothing");
}

#[test]
fn merge_under_tracking_refuses_without_untracked() {
    let mut s = tracked();
    run(&mut s, "table.selectRow", json!({}));
    refused_untracked(&mut s, "table.merge", json!({}));
    assert_eq!(row_cells(&s, 0), 2, "row 0 keeps its two cells");
}

#[test]
fn split_under_tracking_refuses_without_untracked() {
    let mut s = tracked();
    refused_untracked(&mut s, "table.split", json!({"columns": 2, "rows": 1}));
    assert_eq!(row_cells(&s, 0), 2, "row 0 keeps its two cells");
}

#[test]
fn untracked_merge_and_split_leave_no_change() {
    let mut s = tracked();
    run(&mut s, "table.selectRow", json!({}));
    run(&mut s, "table.merge", json!({"untracked": true}));
    assert_eq!(cells(&s)[0], ["A1B1"], "one cell holding A1 and B1's text");
    assert!(changes(&mut s).is_empty(), "the merge lists no change");
    assert!(s.doc.revisions.is_empty(), "the merge made no record");
    run(
        &mut s,
        "table.split",
        json!({"columns": 2, "rows": 1, "untracked": true}),
    );
    assert_eq!(row_cells(&s, 0), 2, "the split gives two cells again");
    assert!(changes(&mut s).is_empty(), "the split lists no change");
    assert!(s.doc.revisions.is_empty(), "the split made no record");
}

#[test]
fn untracked_split_merges_first_with_no_change() {
    let mut s = tracked();
    run(&mut s, "table.selectRow", json!({}));
    run(
        &mut s,
        "table.split",
        json!({"columns": 3, "rows": 1, "untracked": true}),
    );
    assert_eq!(row_cells(&s, 0), 3, "merged, then split in three");
    assert!(changes(&mut s).is_empty(), "no change listed");
}

#[test]
fn a_vertical_merge_untracked_leaves_no_formatting_change() {
    let mut s = tracked();
    run(
        &mut s,
        "review.trackingOptions",
        json!({"trackFormatting": true}),
    );
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "table.merge", json!({"untracked": true}));
    let t = table(&s).expect("the table");
    assert!(
        t.rows.iter().all(|r| r.props.fmt_change.is_none()
            && r.cells.iter().all(|c| c.props.fmt_change.is_none())),
        "no row or cell holds a formatting change"
    );
    assert!(changes(&mut s).is_empty(), "no change listed");
}

#[test]
fn merge_without_tracking_needs_no_flag() {
    let mut s = table_session();
    run(&mut s, "table.selectRow", json!({}));
    run(&mut s, "table.merge", json!({}));
    assert_eq!(row_cells(&s, 0), 1, "row 0 is one cell");
}

#[test]
fn the_cell_colours_are_options() {
    let mut s = table_session();
    let o = run(&mut s, "review.trackingOptions", json!({}));
    assert_eq!(
        (
            &o["insertedCellColor"],
            &o["deletedCellColor"],
            &o["mergedCellColor"],
            &o["splitCellColor"]
        ),
        (
            &json!("lightBlue"),
            &json!("pink"),
            &json!("lightYellow"),
            &json!("lightOrange")
        ),
        "Word's defaults"
    );
    let o = run(
        &mut s,
        "review.trackingOptions",
        json!({"insertedCellColor": "pink"}),
    );
    assert_eq!(o["insertedCellColor"], "pink", "the colour changed");
    assert_eq!(
        (
            &o["deletedCellColor"],
            &o["mergedCellColor"],
            &o["splitCellColor"]
        ),
        (&json!("pink"), &json!("lightYellow"), &json!("lightOrange")),
        "the other three stay"
    );
    assert!(
        s.run("review.trackingOptions", &json!({"mergedCellColor": "red"}))
            .is_err(),
        "an unknown colour is refused"
    );
}

/// Row `r`'s first cell on the first page, as many times as it is placed.
fn placed_rows(s: &mut Session, r: usize) -> usize {
    s.layout().pages[0]
        .items
        .iter()
        .filter(|it| matches!(it, Placed::Cell { row, cell: 0, .. } if *row == r))
        .count()
}

#[test]
fn no_markup_lays_a_deleted_row_out_of_the_page() {
    let mut s = tracked();
    run(&mut s, "table.deleteRow", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    assert_eq!(placed_rows(&mut s, 0), 0, "the deleted row is left out");
    assert_eq!(placed_rows(&mut s, 1), 1, "the row below stays");
    run(&mut s, "review.markup", json!({"value": "allMarkup"}));
    assert_eq!(placed_rows(&mut s, 0), 1, "All Markup shows it");
    assert_eq!(placed_rows(&mut s, 1), 1, "and the row below");
}

#[test]
fn the_caret_in_a_row_no_markup_leaves_out_moves_without_a_panic() {
    let mut s = tracked();
    run(&mut s, "table.deleteRow", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    caret_in(&mut s, 0, 0, 1);
    let before = cells(&s);
    for id in ["caret.right", "caret.left", "caret.down", "caret.up"] {
        assert!(s.run(id, &json!({})).is_ok(), "{id} runs");
        let _ = s.layout();
    }
    assert_eq!(cells(&s), before, "moving the caret changes no text");
}

/// A three by two table typed untracked, A1 to B3, then Track Changes on.
fn three_rows_tracked() -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 2}));
    for (i, t) in ["A1", "B1", "A2", "B2", "A3", "B3"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s
}

fn focus(s: &Session) -> (Vec<u32>, usize) {
    (s.sel.focus.path.0.clone(), s.sel.focus.off)
}

#[test]
fn text_typed_after_delete_rows_in_simple_markup_survives_accept_all() {
    let mut s = three_rows_tracked();
    run(&mut s, "review.markup", json!({"value": "simpleMarkup"}));
    caret_in(&mut s, 1, 0, 0);
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(
        focus(&s),
        (vec![0, 2, 0, 0], 0),
        "the caret is in the row below"
    );
    run(&mut s, "text.insert", json!({"text": "Typed"}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(
        cells(&s),
        [["A1", "B1"], ["TypedA3", "B3"]],
        "the typed text stays"
    );
}

#[test]
fn delete_rows_puts_the_caret_below_else_above_else_after_the_table() {
    let mut s = three_rows_tracked();
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    caret_in(&mut s, 1, 0, 0);
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(focus(&s).0, [0, 2, 0, 0], "the next row shown");
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(focus(&s).0, [0, 0, 0, 0], "no row below: the row above");
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(focus(&s), (vec![1], 0), "no row shown: after the table");
    run(&mut s, "review.markup", json!({"value": "allMarkup"}));
    run(&mut s, "review.rejectAll", json!({}));
    caret_in(&mut s, 1, 0, 0);
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(focus(&s).0, [0, 1, 0, 0], "All Markup shows the row");
}

/// Right, Left, Tab and Shift+Tab from the cells beside row 1, which the view leaves out, land in rows 0 and 2.
fn steps_over_row_1(s: &mut Session, view: &str) {
    for (from, id, to) in [
        ((0, 1, 2), "caret.right", (vec![0, 2, 0, 0], 0)),
        ((2, 0, 0), "caret.left", (vec![0, 0, 1, 0], 2)),
        ((0, 1, 0), "text.tab", (vec![0, 2, 0, 0], 2)),
        ((2, 0, 0), "text.backTab", (vec![0, 0, 1, 0], 0)),
        ((0, 1, 2), "caret.paraDown", (vec![0, 2, 0, 0], 0)),
        ((2, 0, 0), "caret.paraUp", (vec![0, 0, 1, 0], 0)),
    ] {
        caret_in(s, from.0, from.1, from.2);
        run(s, id, json!({}));
        assert_eq!(focus(s), to, "{view}: {id} from {from:?}");
    }
}

#[test]
fn the_caret_steps_over_a_deleted_row_simple_markup_leaves_out() {
    let mut s = three_rows_tracked();
    caret_in(&mut s, 1, 0, 0);
    run(&mut s, "table.deleteRow", json!({}));
    run(&mut s, "review.markup", json!({"value": "simpleMarkup"}));
    steps_over_row_1(&mut s, "Simple Markup");
    assert_eq!(
        cells(&s)[1],
        ["A2", "B2"],
        "the hidden row's text is untouched"
    );
}

#[test]
fn the_caret_steps_over_an_inserted_row_original_leaves_out() {
    let mut s = three_rows_tracked();
    caret_in(&mut s, 0, 0, 0);
    run(&mut s, "table.insertRowBelow", json!({}));
    run(&mut s, "review.markup", json!({"value": "original"}));
    assert_eq!(cells(&s)[2], ["A2", "B2"], "the old row 1 is row 2");
    steps_over_row_1(&mut s, "Original");
}
