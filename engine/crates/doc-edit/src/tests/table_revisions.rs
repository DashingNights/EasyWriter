//! A table's rows and cells tracked as inserted and deleted under Track Changes, and those changes accepted and rejected.

use ew_doc::{Pos, RevisionKind, StoryRef, Table};
use serde_json::{Value, json};

use super::revision_checks::{caret_in, cells, run, table, table_session};
use crate::{Selection, Session};

/// [`table_session`] with Track Changes on.
fn tracked() -> Session {
    let mut s = table_session();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s
}

fn the_table(s: &Session) -> &Table {
    table(s).expect("the table")
}

/// The changes `review.changes` lists.
fn changes(s: &mut Session) -> Vec<Value> {
    match run(s, "review.changes", json!({})) {
        Value::Array(list) => list,
        other => panic!("review.changes: {other}"),
    }
}

fn of_kind(s: &mut Session, kind: &str) -> Vec<Value> {
    changes(s)
        .into_iter()
        .filter(|c| c["kind"] == kind)
        .collect()
}

/// Whether every character of cell (`r`, `c`) is a tracked deletion.
fn struck(s: &Session, r: usize, c: usize) -> bool {
    the_table(s).rows[r].cells[c]
        .blocks
        .iter()
        .filter_map(|b| b.as_para())
        .all(|p| p.run_ranges().all(|(_, props)| props.del.is_some()))
}

/// Whether any character of cell (`r`, `c`) is a tracked deletion.
fn any_struck(s: &Session, r: usize, c: usize) -> bool {
    the_table(s).rows[r].cells[c]
        .blocks
        .iter()
        .filter_map(|b| b.as_para())
        .any(|p| p.run_ranges().any(|(_, props)| props.del.is_some()))
}

fn grid_and_gaps(s: &Session) -> (usize, Vec<u32>) {
    let t = the_table(s);
    (
        t.grid.len(),
        t.rows.iter().map(|r| r.props.grid_after).collect(),
    )
}

fn record_kind(s: &Session, key: Option<u32>) -> Option<RevisionKind> {
    key.and_then(|k| s.doc.revisions.get(&k)).map(|r| r.kind)
}

const START: [[&str; 2]; 2] = [["A1", "B1"], ["A2", "B2"]];

#[test]
fn tracked_insert_row_marks_the_row_and_reject_takes_it_out() {
    let inserted = || {
        let mut s = tracked();
        run(&mut s, "table.insertRowBelow", json!({}));
        s
    };
    let mut s = inserted();
    let t = the_table(&s);
    assert_eq!(t.rows.len(), 3, "a row is inserted");
    let ins = t.rows[1].props.ins;
    assert_eq!(
        record_kind(&s, ins),
        Some(RevisionKind::Insert),
        "the new row names an insertion"
    );
    let listed = of_kind(&mut s, "rowInsert");
    assert_eq!(listed.len(), 1, "one rowInsert: {listed:?}");
    assert_eq!(
        listed[0]["rev"],
        json!(ins),
        "the change is the row's record"
    );
    let mut accepted = inserted();
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), START, "Reject All takes the row out");
    assert!(s.doc.revisions.is_empty(), "no record is left");
    run(&mut accepted, "review.acceptAll", json!({}));
    let t = the_table(&accepted);
    assert_eq!(t.rows.len(), 3, "Accept All keeps the row");
    assert!(
        t.rows.iter().all(|r| r.props.ins.is_none()),
        "and it is no longer marked"
    );
}

#[test]
fn tab_in_the_last_cell_adds_an_inserted_row() {
    let mut s = tracked();
    caret_in(&mut s, 1, 1, 2);
    run(&mut s, "text.tab", json!({}));
    let t = the_table(&s);
    assert_eq!(t.rows.len(), 3, "Tab in the last cell adds a row");
    assert_eq!(
        record_kind(&s, t.rows[2].props.ins),
        Some(RevisionKind::Insert),
        "the added row is marked inserted"
    );
}

#[test]
fn tracked_insert_column_marks_each_new_cell_and_reject_takes_the_column_out() {
    let mut s = tracked();
    run(&mut s, "table.insertColumnRight", json!({}));
    let t = the_table(&s);
    assert_eq!(t.grid.len(), 3, "a grid column is inserted");
    for r in 0..2 {
        assert_eq!(
            record_kind(&s, t.rows[r].cells[1].props.ins),
            Some(RevisionKind::Insert),
            "row {r}'s new cell is marked inserted"
        );
        for c in [0, 2] {
            assert!(
                t.rows[r].cells[c].props.ins.is_none(),
                "cell ({r}, {c}) is not new"
            );
        }
    }
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(
        the_table(&s).grid.len(),
        2,
        "Reject All takes the column out"
    );
    assert_eq!(cells(&s), START);
}

#[test]
fn tracked_insert_cells_right_marks_the_new_cell_and_reject_restores_the_grid() {
    let mut s = tracked();
    let start = grid_and_gaps(&s);
    run(&mut s, "table.insertCells", json!({"shift": "right"}));
    let t = the_table(&s);
    assert_eq!(t.rows[0].cells.len(), 3, "a cell is inserted in row 0");
    assert_eq!(
        record_kind(&s, t.rows[0].cells[0].props.ins),
        Some(RevisionKind::Insert),
        "the new cell is marked inserted"
    );
    assert!(
        t.rows[0].cells[1..]
            .iter()
            .chain(&t.rows[1].cells)
            .all(|c| c.props.ins.is_none()),
        "only the new cell is marked"
    );
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), START, "Reject All takes the cell out");
    assert_eq!(
        grid_and_gaps(&s),
        start,
        "the grid and every row's gap are as at the start"
    );
}

#[test]
fn tracked_delete_row_marks_the_row_and_accept_takes_it_out() {
    let deleted = || {
        let mut s = tracked();
        run(&mut s, "table.deleteRow", json!({}));
        s
    };
    let mut s = deleted();
    let t = the_table(&s);
    assert_eq!(t.rows.len(), 2, "the row stays while it is a change");
    assert_eq!(
        record_kind(&s, t.rows[0].props.del),
        Some(RevisionKind::Delete),
        "row 0 is marked deleted"
    );
    assert!(t.rows[1].props.del.is_none(), "row 1 is not");
    assert!(
        struck(&s, 0, 0) && struck(&s, 0, 1),
        "the row's text is marked deleted"
    );
    let mut rejected = deleted();
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(cells(&s), [["A2", "B2"]], "Accept All takes the row out");
    assert!(s.doc.revisions.is_empty(), "no record is left");
    run(&mut rejected, "review.rejectAll", json!({}));
    assert_eq!(cells(&rejected), START, "Reject All gives the start back");
    assert!(
        the_table(&rejected)
            .rows
            .iter()
            .all(|r| r.props.del.is_none()),
        "no row is marked"
    );
}

#[test]
fn tracked_delete_column_marks_its_cells_and_accept_takes_the_column_out() {
    let mut s = tracked();
    run(&mut s, "table.deleteColumn", json!({}));
    let t = the_table(&s);
    assert_eq!(t.grid.len(), 2, "the column stays while it is a change");
    for r in 0..2 {
        assert_eq!(
            record_kind(&s, t.rows[r].cells[0].props.del),
            Some(RevisionKind::Delete),
            "row {r}'s first cell is marked deleted"
        );
        assert!(
            t.rows[r].cells[1].props.del.is_none(),
            "row {r}'s second is not"
        );
    }
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(
        the_table(&s).grid.len(),
        1,
        "Accept All takes the column out"
    );
    assert_eq!(cells(&s), [["B1"], ["B2"]]);
}

#[test]
fn tracked_delete_cells_marks_the_cell_and_accept_takes_it_from_its_row() {
    let mut s = tracked();
    run(&mut s, "table.deleteCells", json!({}));
    assert_eq!(
        record_kind(&s, the_table(&s).rows[0].cells[0].props.del),
        Some(RevisionKind::Delete),
        "A1 is marked deleted"
    );
    assert_eq!(cells(&s), START, "the cell stays while it is a change");
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(
        cells(&s),
        [vec!["B1"], vec!["A2", "B2"]],
        "row 0 keeps B1 only"
    );
}

#[test]
fn an_empty_row_deleted_under_tracking_is_marked() {
    let mut s = Session::new(ew_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    caret_in(&mut s, 0, 0, 0);
    run(&mut s, "table.deleteRow", json!({}));
    let t = the_table(&s);
    assert_eq!(t.rows.len(), 2, "the empty row stays while it is a change");
    assert_eq!(
        record_kind(&s, t.rows[0].props.del),
        Some(RevisionKind::Delete),
        "the empty row is marked deleted"
    );
}

#[test]
fn deleting_an_already_deleted_row_is_refused_with_no_new_record() {
    let mut s = tracked();
    run(&mut s, "table.deleteRow", json!({}));
    caret_in(&mut s, 0, 0, 0);
    let before = s.doc.clone();
    assert!(
        s.run("table.deleteRow", &json!({})).is_err(),
        "the second Delete Rows is refused"
    );
    assert_eq!(s.doc, before, "nothing changed, no record added");
    assert_eq!(
        s.status, "The row is already marked deleted; accept or reject the change first.",
        "the status says why"
    );
}

#[test]
fn accept_and_reject_at_a_caret_in_a_deleted_row() {
    let deleted = || {
        let mut s = tracked();
        run(&mut s, "table.deleteRow", json!({}));
        caret_in(&mut s, 0, 0, 0);
        s
    };
    let (mut s, mut rejected) = (deleted(), deleted());
    run(&mut s, "review.accept", json!({}));
    assert_eq!(
        cells(&s),
        [["A2", "B2"]],
        "Accept at the caret takes the row"
    );
    run(&mut rejected, "review.reject", json!({}));
    assert_eq!(cells(&rejected), START, "Reject at the caret keeps the row");
    assert!(
        the_table(&rejected).rows[0].props.del.is_none(),
        "and it is no longer marked"
    );
    assert!(
        !any_struck(&rejected, 0, 0) && !any_struck(&rejected, 0, 1),
        "its text is back"
    );
    assert!(
        rejected
            .doc
            .cell_of(StoryRef::Body, &rejected.sel.focus.path)
            .is_some(),
        "the caret stays in the table"
    );
}

#[test]
fn review_resolve_by_rev_takes_only_that_rows_change() {
    let mut s = tracked();
    run(&mut s, "table.insertRowBelow", json!({}));
    caret_in(&mut s, 2, 0, 0);
    run(&mut s, "table.deleteRow", json!({}));
    let t = the_table(&s);
    let (ins, del) = (t.rows[1].props.ins, t.rows[2].props.del);
    assert!(
        ins.is_some() && del.is_some(),
        "an inserted and a deleted row"
    );
    run(
        &mut s,
        "review.resolve",
        json!({"accept": true, "revs": [ins]}),
    );
    let t = the_table(&s);
    assert_eq!(t.rows.len(), 3, "no row goes");
    assert!(t.rows[1].props.ins.is_none(), "the insertion is accepted");
    assert_eq!(t.rows[2].props.del, del, "the deletion is still a change");
}

#[test]
fn a_tracked_delete_records_no_formatting_change() {
    let mut s = tracked();
    s.prefs.markup.track_formatting = true;
    run(&mut s, "table.deleteRow", json!({}));
    caret_in(&mut s, 1, 1, 0);
    run(&mut s, "table.deleteCells", json!({}));
    let t = the_table(&s);
    assert!(
        t.rows[0].props.del.is_some() && t.rows[1].cells[1].props.del.is_some(),
        "a row and a cell are marked deleted"
    );
    assert!(
        t.rows.iter().all(|r| r.props.fmt_change.is_none()
            && r.cells.iter().all(|c| c.props.fmt_change.is_none())),
        "no formatting change is recorded"
    );
    caret_in(&mut s, 1, 0, 0);
    run(&mut s, "table.insertRowBelow", json!({}));
    run(&mut s, "table.rowHeight", json!({"height": 30.0}));
    let row = &the_table(&s).rows[2];
    let ins = row.props.ins;
    assert!(ins.is_some(), "the new row is marked inserted");
    let rev = row
        .props
        .fmt_change
        .as_ref()
        .map(|c| c.rev)
        .expect("the height is a formatting change");
    run(
        &mut s,
        "review.resolve",
        json!({"accept": false, "revs": [rev]}),
    );
    let row = &the_table(&s).rows[2];
    assert_eq!(row.props.height, None, "the old height is back");
    assert_eq!(row.props.ins, ins, "the row keeps its insertion");
}

#[test]
fn insert_cells_down_and_delete_cells_up_stay_refused_under_tracking() {
    let mut s = tracked();
    let before = s.doc.clone();
    assert!(
        s.run("table.insertCells", &json!({"shift": "down"}))
            .is_err(),
        "Insert Cells down is refused"
    );
    assert!(
        s.run("table.deleteCells", &json!({"shift": "up"})).is_err(),
        "Delete Cells up is refused"
    );
    assert_eq!(s.doc, before, "nothing changed");
}

#[test]
fn deleting_your_own_inserted_row_removes_it() {
    let mut s = tracked();
    run(&mut s, "table.insertRowBelow", json!({}));
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(cells(&s), START, "the author's own row goes");
    let kinds: Vec<Value> = changes(&mut s)
        .into_iter()
        .map(|c| c["kind"].clone())
        .collect();
    assert!(
        !kinds.contains(&json!("rowInsert")) && !kinds.contains(&json!("rowDelete")),
        "no row change is left: {kinds:?}"
    );
}

#[test]
fn another_authors_delete_of_an_inserted_row_marks_it() {
    let marked = || {
        let mut s = tracked();
        run(&mut s, "table.insertRowBelow", json!({}));
        s.author = "Other".into();
        run(&mut s, "table.deleteRow", json!({}));
        s
    };
    let mut s = marked();
    let t = the_table(&s);
    assert_eq!(t.rows.len(), 3, "the row stays");
    assert!(
        t.rows[1].props.ins.is_some() && t.rows[1].props.del.is_some(),
        "the row holds both marks"
    );
    let mut rejected = marked();
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(cells(&s), START, "Accept All takes the row out");
    run(&mut rejected, "review.rejectAll", json!({}));
    assert_eq!(cells(&rejected), START, "Reject All takes the row out");
}

#[test]
fn deleting_your_own_inserted_cell_restores_the_grid() {
    let mut s = tracked();
    let start = grid_and_gaps(&s);
    run(&mut s, "table.insertCells", json!({"shift": "right"}));
    run(&mut s, "table.deleteCells", json!({}));
    assert_eq!(cells(&s), START, "the author's own cell goes");
    assert_eq!(
        grid_and_gaps(&s),
        start,
        "the grid and every row's gap are as at the start"
    );
}

#[test]
fn reject_at_a_caret_in_a_deleted_row_restores_its_whole_text() {
    let mut s = tracked();
    run(&mut s, "table.deleteRow", json!({}));
    caret_in(&mut s, 0, 1, 2);
    run(&mut s, "review.reject", json!({}));
    assert!(
        the_table(&s).rows[0].props.del.is_none(),
        "the row is no longer marked"
    );
    assert!(
        !any_struck(&s, 0, 0) && !any_struck(&s, 0, 1),
        "neither A1 nor B1 holds deleted text"
    );
}

#[test]
fn accept_at_a_selection_from_a_deleted_paragraph_before_the_table() {
    let mut s = Session::new(ew_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "Lead"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "Next"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    for (i, t) in ["A1", "B1", "A2", "B2"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    let blocks = |s: &Session| -> Vec<String> {
        s.doc
            .body
            .iter()
            .map(|b| {
                b.as_para()
                    .map_or_else(|| "<table>".into(), |p| p.plain_text())
            })
            .collect()
    };
    assert_eq!(
        blocks(&s)[..3],
        ["Lead", "Next", "<table>"],
        "the start document"
    );
    run(&mut s, "review.trackChanges", json!({"value": true}));
    let in_cell = |r: u32, c: u32, off: usize| Pos {
        story: StoryRef::Body,
        path: ew_doc::Path(vec![2, r, c, 0]),
        off,
    };
    s.sel = Selection::caret(in_cell(0, 0, 0));
    run(&mut s, "table.deleteRow", json!({}));
    s.sel = Selection {
        anchor: Pos::body(0, 0),
        focus: Pos::body(1, 0),
    };
    run(&mut s, "text.delete", json!({}));
    s.sel = Selection {
        anchor: Pos::body(0, 0),
        focus: in_cell(0, 0, 2),
    };
    run(&mut s, "review.accept", json!({}));
    assert_eq!(
        blocks(&s)[..2],
        ["Next", "<table>"],
        "the deleted paragraph and the row go"
    );
    assert_eq!(cells(&s), [["A2", "B2"]], "the table holds one row");
}

/// Selects from cell (`r0`, `c0`)'s start to cell (`r1`, `c1`)'s offset `off` of the table at block 0.
fn select(s: &mut Session, (r0, c0): (u32, u32), (r1, c1, off): (u32, u32, usize)) {
    let at = |r, c, off| Pos {
        story: StoryRef::Body,
        path: ew_doc::Path(vec![0, r, c, 0]),
        off,
    };
    s.sel = Selection {
        anchor: at(r0, c0, 0),
        focus: at(r1, c1, off),
    };
}

fn refused(s: &mut Session, id: &str, v: Value) {
    let before = s.doc.clone();
    assert!(s.run(id, &v).is_err(), "{id} {v} is refused");
    assert_eq!(s.doc, before, "{id} {v} changed nothing");
    assert!(
        s.status.contains("accept or reject that change first"),
        "the status says why: {}",
        s.status
    );
}

#[test]
fn merging_a_tracked_row_or_cell_is_refused_so_resolving_it_keeps_the_text() {
    let mut s = tracked();
    run(&mut s, "table.insertColumnLeft", json!({}));
    select(&mut s, (0, 0), (0, 1, 2));
    refused(&mut s, "table.merge", json!({"untracked": true}));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(
        cells(&s),
        START,
        "A1 stays when the inserted cell beside it goes"
    );

    let mut s = tracked();
    run(&mut s, "table.insertRowAbove", json!({}));
    select(&mut s, (0, 0), (1, 0, 2));
    refused(&mut s, "table.merge", json!({"untracked": true}));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(
        cells(&s),
        START,
        "A1 stays when the inserted row above it goes"
    );

    let mut s = tracked();
    run(&mut s, "table.deleteCells", json!({}));
    select(&mut s, (0, 0), (0, 1, 2));
    refused(&mut s, "table.merge", json!({"untracked": true}));
    refused(
        &mut s,
        "table.split",
        json!({"columns": 1, "untracked": true}),
    );
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(
        cells(&s),
        [vec!["B1"], vec!["A2", "B2"]],
        "B1 stays when the deleted A1 goes"
    );

    let mut s = tracked();
    run(&mut s, "table.insertRowAbove", json!({}));
    select(&mut s, (2, 0), (2, 1, 2));
    run(&mut s, "table.merge", json!({"untracked": true}));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(
        cells(&s),
        [vec!["A1", "B1"], vec!["A2B2"]],
        "cells away from the tracked row still merge"
    );
}

#[test]
fn delete_cells_up_through_a_tracked_cell_is_refused_so_resolving_it_keeps_the_text() {
    let mut s = tracked();
    run(&mut s, "table.insertCells", json!({"shift": "right"}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    caret_in(&mut s, 0, 0, 0);
    refused(&mut s, "table.deleteCells", json!({"shift": "up"}));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), START, "A2 stays when the inserted cell goes");
}

#[test]
fn insert_cells_down_through_a_tracked_row_is_refused_so_resolving_it_keeps_the_text() {
    let mut s = tracked();
    run(&mut s, "table.insertRowBelow", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    caret_in(&mut s, 0, 0, 0);
    refused(&mut s, "table.insertCells", json!({"shift": "down"}));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(cells(&s), START, "A1 stays when the inserted row goes");
}
