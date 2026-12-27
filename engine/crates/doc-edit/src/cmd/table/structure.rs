use super::cells::{cell, refuse_marked, selected_cells};
use super::clear::{cell_prefix, guard_delete, mark_deleted, own_insertion, text_spans};
use super::layout::{fix_caret, sync_cell_widths};
use super::{
    Block, CmdError, CmdResult, Paragraph, Pos, Selection, Session, Value, json, p, sel_result,
    tracked_insertion,
};
use crate::cmd::review::resolve_table;
use ew_doc::{Path, Table};

/// Insert Above / Below: rows like the caret's, as many as the selection spans; the caret goes into the first. Under Track
/// Changes each new row is marked inserted.
pub(in crate::cmd) fn row(s: &mut Session, below: bool) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let cells = selected_cells(s);
    let n = cells
        .iter()
        .map(|x| x.0)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        .max(1);
    let rid = tracked_insertion(s);
    let at = if below { r + 1 } else { r };
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    let before = t.rows.len();
    for _ in 0..n {
        t.insert_row(at, r);
    }
    let added = t.rows.len() - before;
    for row in t.rows.iter_mut().skip(at).take(added) {
        row.props.ins = rid;
    }
    fix_caret(s, &tp, at, c)
}

/// Insert Left / Right: a column beside the caret's cell; the caret goes into it. Under Track Changes each cell the column
/// adds is marked inserted (a cell that spans it widens and is not).
pub(in crate::cmd) fn col(s: &mut Session, right: bool) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let rid = tracked_insertion(s);
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    let g = t.grid_col(r, c);
    let span = t
        .rows
        .get(r)
        .and_then(|x| x.cells.get(c))
        .map(|x| x.span())
        .unwrap_or(1);
    let at = if right { g + span } else { g };
    let cols = t.grid.len();
    t.insert_col(at);
    if t.grid.len() > cols {
        for ri in 0..t.rows.len() {
            if let Some(i) = t.cell_at_grid(ri, at).filter(|&i| t.grid_col(ri, i) == at)
                && let Some(new) = t.rows.get_mut(ri).and_then(|row| row.cells.get_mut(i))
            {
                new.props.ins = rid;
            }
        }
    }
    // Keep the table within its width: shrink all columns proportionally.
    let total: f32 = t.grid.iter().sum();
    let before: f32 = total - t.grid.get(at).copied().unwrap_or(0.0);
    if before > 0.0 {
        let k = before / total;
        t.grid.iter_mut().for_each(|w| *w *= k);
    }
    // The inserted cells carry the pre-scale column width, and the layout prefers a cell width
    // over the grid: sync them, or the shrink never reaches the layout or the saved `w:tcW`.
    sync_cell_widths(t);
    fix_caret(s, &tp, r, if right { c + 1 } else { c })
}

pub(super) fn del_row(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, _) = cell(s)?;
    let rows: std::collections::BTreeSet<usize> =
        selected_cells(s).into_iter().map(|x| x.0).collect();
    let story = s.sel.focus.story;
    let prefix = |rr: usize| -> Vec<u32> { tp.0.iter().copied().chain([rr as u32]).collect() };
    if s.doc.settings.track_changes {
        let targets: Vec<Target> = rows.iter().map(|&row| Target { row, cell: None }).collect();
        if delete_tracked(s, &tp, &targets, "row")?
            && s.doc.table(story, &tp).is_some_and(|t| t.rows.is_empty())
        {
            return remove_table(s, &tp);
        }
        return fix_caret(s, &tp, rows.first().copied().unwrap_or(r), 0);
    }
    if rows.len() >= s.doc.table(story, &tp).map_or(0, |t| t.rows.len()) {
        return del_table(s, &Value::Null);
    }
    let prefixes: Vec<Vec<u32>> = rows.iter().map(|&rr| prefix(rr)).collect();
    let spans = text_spans(s, story, &prefixes);
    if let Some(done) = guard_delete(s, &spans)? {
        return Ok(done);
    }
    let t = s.doc.table_mut(story, &tp)?;
    for rr in rows.iter().rev() {
        t.delete_row(*rr);
    }
    fix_caret(s, &tp, r, 0)
}

pub(super) fn del_col(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let cells = selected_cells(s);
    let story = s.sel.focus.story;
    let tracking = s.doc.settings.track_changes;
    let Some(t) = s.doc.table(story, &tp) else {
        return Err(CmdError::Failed("no table".into()));
    };
    if !tracking && t.grid.len() <= 1 {
        return del_table(s, &Value::Null);
    }
    // Every grid column a selected cell covers goes (the caret's alone without a selection).
    let mut cols = std::collections::BTreeSet::new();
    for (rr, cc) in cells {
        let g = t.grid_col(rr, cc);
        let span = t
            .rows
            .get(rr)
            .and_then(|x| x.cells.get(cc))
            .map_or(1, ew_doc::Cell::span);
        cols.extend(g..g.saturating_add(span).min(t.grid.len()));
    }
    if cols.is_empty() {
        cols.insert(t.grid_col(r, c));
    }
    if !tracking && cols.len() >= t.grid.len() {
        return del_table(s, &Value::Null);
    }
    // The cells that go with those columns, and their text: those all of whose columns go
    // (a merged cell that also spans a kept column just narrows, keeping its text).
    let mut gone = Vec::new();
    for (rr, row) in t.rows.iter().enumerate() {
        for (cc, x) in row.cells.iter().enumerate() {
            let g = t.grid_col(rr, cc);
            let covered = g..g.saturating_add(x.span()).min(t.grid.len());
            if !covered.is_empty() && covered.clone().all(|k| cols.contains(&k)) {
                gone.push((rr, cc));
            }
        }
    }
    let prefixes: Vec<Vec<u32>> = gone
        .iter()
        .map(|&(rr, cc)| cell_prefix(&tp, rr, cc))
        .collect();
    let spans = text_spans(s, story, &prefixes);
    if tracking {
        let targets: Vec<Target> = gone
            .iter()
            .map(|&(row, cell)| Target {
                row,
                cell: Some(cell),
            })
            .collect();
        let own = |&target: &Target| {
            own_insertion(s, revisions(t, target).and_then(|found| found.ins)).is_some()
        };
        if !targets.iter().all(own) {
            return if delete_tracked(s, &tp, &targets, "column")? {
                fix_caret(s, &tp, r, c.saturating_sub(1))
            } else {
                sel_result(s)
            };
        }
        // Every cell that goes is the author's own insertion: the columns go as without tracking.
        for (a, b) in &spans {
            crate::cmd::controls::check_delete(s, a, b)?;
        }
        let t = s
            .doc
            .table(story, &tp)
            .ok_or_else(|| CmdError::Failed("no table".into()))?;
        if t.grid.len() <= 1 || cols.len() >= t.grid.len() {
            return del_table(s, &Value::Null);
        }
    } else if let Some(done) = guard_delete(s, &spans)? {
        return Ok(done);
    }
    let t = s.doc.table_mut(story, &tp)?;
    for g in cols.iter().rev() {
        t.delete_col(*g);
    }
    // Rows left without cells are dropped; if that was every row, no table is left.
    if t.rows.is_empty() {
        return del_table(s, &Value::Null);
    }
    fix_caret(s, &tp, r, c.saturating_sub(1))
}

/// Delete Cells: with `shift` up the selected columns move up; else the caret's cell goes and the row's later cells move
/// left. Under Track Changes the cell is marked deleted, or removed when the author inserted it.
pub(super) fn del_cells(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "shift") == Some("up") {
        return super::shift::delete_cells_up(s);
    }
    let (tp, r, c) = cell(s)?;
    let story = s.sel.focus.story;
    // A row's last cell stays.
    if !s
        .doc
        .table(story, &tp)
        .and_then(|t| t.rows.get(r))
        .is_some_and(|row| row.cells.len() > 1 && c < row.cells.len())
    {
        return fix_caret(s, &tp, r, 0);
    }
    if s.doc.settings.track_changes {
        let target = Target {
            row: r,
            cell: Some(c),
        };
        return if delete_tracked(s, &tp, &[target], "cell")? {
            fix_caret(s, &tp, r, 0)
        } else {
            sel_result(s)
        };
    }
    let spans = text_spans(s, story, &[cell_prefix(&tp, r, c)]);
    if let Some(done) = guard_delete(s, &spans)? {
        return Ok(done);
    }
    if let Some(row) = s.doc.table_mut(story, &tp)?.rows.get_mut(r)
        && c < row.cells.len()
    {
        row.cells.remove(c);
    }
    fix_caret(s, &tp, r, 0)
}

/// A row of a table, or one cell of a row, that Delete Rows, Columns or Cells takes.
#[derive(Clone, Copy)]
struct Target {
    row: usize,
    /// The cell's index in its row, or None for the whole row.
    cell: Option<usize>,
}

/// The revisions that marked a target inserted and deleted.
struct Revisions {
    ins: Option<u32>,
    del: Option<u32>,
}

/// The tracked insertion and deletion of `target`, if it exists.
fn revisions(t: &Table, target: Target) -> Option<Revisions> {
    let row = t.rows.get(target.row)?;
    let (ins, del) = match target.cell {
        None => (row.props.ins, row.props.del),
        Some(c) => {
            let cell = row.cells.get(c)?;
            (cell.props.ins, cell.props.del)
        }
    };
    Some(Revisions { ins, del })
}

/// A tracked Delete Rows, Columns or Cells of `targets` in table `tp`: refuses when it deletes locked content; marks the
/// targets this author did not insert deleted with one Delete record, which refuses when all of those are marked already
/// and none is the author's own ([`mark_deleted`]); and takes the author's own insertions out, last first, as rejecting them
/// does. Whether any of the author's own went.
fn delete_tracked(
    s: &mut Session,
    tp: &Path,
    targets: &[Target],
    what: &str,
) -> Result<bool, CmdError> {
    let story = s.sel.focus.story;
    let t = s
        .doc
        .table(story, tp)
        .ok_or_else(|| CmdError::Failed("no table".into()))?;
    let mut own = Vec::new();
    let mut rest = Vec::new();
    let mut unmarked = Vec::new();
    for &target in targets {
        let found = revisions(t, target);
        match own_insertion(s, found.as_ref().and_then(|found| found.ins)) {
            Some(ins) => own.push((target, ins)),
            None => {
                rest.push(target);
                if found.is_some_and(|found| found.del.is_none()) {
                    unmarked.push(target);
                }
            }
        }
    }
    let prefix = |target: &Target| -> Vec<u32> {
        tp.0.iter()
            .copied()
            .chain([target.row as u32])
            .chain(target.cell.map(|c| c as u32))
            .collect()
    };
    let own_prefixes: Vec<Vec<u32>> = own.iter().map(|(target, _)| prefix(target)).collect();
    for (a, b) in &text_spans(s, story, &own_prefixes) {
        crate::cmd::controls::check_delete(s, a, b)?;
    }
    if own.is_empty() || !unmarked.is_empty() {
        let prefixes: Vec<Vec<u32>> = rest.iter().map(prefix).collect();
        let spans = text_spans(s, story, &prefixes);
        let rid = mark_deleted(s, &spans, unmarked.len(), what)?;
        let t = s.doc.table_mut(story, tp)?;
        for target in unmarked {
            let Some(row) = t.rows.get_mut(target.row) else {
                continue;
            };
            let del = match target.cell {
                None => Some(&mut row.props.del),
                Some(c) => row.cells.get_mut(c).map(|x| &mut x.props.del),
            };
            if let Some(del) = del {
                *del = Some(rid);
            }
        }
    }
    let t = s.doc.table_mut(story, tp)?;
    for &(target, ins) in own.iter().rev() {
        resolve_table(t, false, &|k| k == ins, Some((target.row, target.cell)));
    }
    Ok(!own.is_empty())
}

pub(super) fn del_table(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    delete_table_at(s, &tp)
}

/// The table the selection covers whole (Select Table, a drag over all of it), if it does (#1744).
pub(in crate::cmd) fn selected_table(s: &Session) -> Option<Path> {
    if let Some(r) = s.cell_range()
        && let Some(t) = s.doc.table(r.story, &r.table)
        && r.rows == (0, t.rows.len().saturating_sub(1))
        && r.cols == (0, t.cols().saturating_sub(1))
    {
        return Some(r.table.clone());
    }
    let (a, b) = s.sel.ordered();
    // A whole quote, code block or box is not a table to Delete Table.
    s.doc
        .whole_table(&a, &b)
        .filter(|tp| s.doc.table(a.story, tp).is_some())
}

/// Delete Table for the table at `tp` (in the selection's story): tracked when Track Changes is on.
pub(in crate::cmd) fn delete_table_at(s: &mut Session, tp: &Path) -> CmdResult {
    let story = s.sel.focus.story;
    let spans = text_spans(s, story, std::slice::from_ref(&tp.0));
    if let Some(done) = guard_delete(s, &spans)? {
        return Ok(done);
    }
    remove_table(s, tp)
}

/// Takes the table at `tp` out of the selection's story and puts the caret where it was.
fn remove_table(s: &mut Session, tp: &Path) -> CmdResult {
    let story = s.sel.focus.story;
    s.doc.remove_block(story, tp)?;
    s.sel = Selection::caret(s.doc.clamp(&Pos {
        story,
        path: tp.clone(),
        off: 0,
    }));
    sel_result(s)
}

/// Word asks before it merges or splits cells under Track Changes and makes the change with no mark once the person agrees. A
/// call while tracking says the person agreed with `untracked`, or is refused.
fn untracked_or_refuse(s: &Session, v: &Value, what: &str) -> Result<(), CmdError> {
    if s.doc.settings.track_changes && p::bool(v, "untracked") != Some(true) {
        return Err(CmdError::Failed(format!(
            "{what} can't be tracked; run it with untracked set to make it without a mark."
        )));
    }
    Ok(())
}

pub(super) fn merge(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    untracked_or_refuse(s, v, "Merge Cells")?;
    let cells = selected_cells(s);
    if cells.len() < 2 {
        return Err(CmdError::Failed("select two or more cells to merge".into()));
    }
    let story = s.sel.focus.story;
    let (r0, r1) = (
        cells.iter().map(|x| x.0).min().unwrap_or(0),
        cells.iter().map(|x| x.0).max().unwrap_or(0),
    );
    let t = s.doc.table_mut(story, &tp)?;
    let c0 = cells.iter().map(|x| x.1).min().unwrap_or(0);
    let c1 = cells.iter().map(|x| x.1).max().unwrap_or(0);
    let g0 = t.grid_col(r0, c0);
    let g1 = t.grid_col(r0, c1)
        + t.rows
            .get(r0)
            .and_then(|r| r.cells.get(c1))
            .map(|c| c.span())
            .unwrap_or(1)
        - 1;
    let ends = |r| t.cell_at_grid(r, g0).zip(t.cell_at_grid(r, g1));
    refuse_marked(
        t,
        |r, c| (r0..=r1).contains(&r) && ends(r).is_some_and(|(a, b)| (a..=b).contains(&c)),
        "merge",
    )?;
    t.merge(r0, r1, g0, g1);
    fix_caret(s, &tp, r0, c0)
}

/// The selected cells as Split Cells sees them: one entry per cell, a vertically merged cell
/// once (its top row), each as (top row, grid column).
pub fn split_targets(s: &Session) -> Vec<(usize, usize)> {
    let Ok((tp, _, _)) = cell(s) else {
        return Vec::new();
    };
    let Some(t) = s.doc.table(s.sel.focus.story, &tp) else {
        return Vec::new();
    };
    let mut v: Vec<(usize, usize)> = selected_cells(s)
        .into_iter()
        .filter(|&(r, c)| t.rows.get(r).is_some_and(|row| c < row.cells.len()))
        .map(|(r, c)| {
            (
                t.vertical_extent(r, c).map_or(r, |(top, _)| top),
                t.grid_col(r, c),
            )
        })
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Split Cells: the caret's cell, or the selected cells (merged first unless `mergeFirst` is
/// false), into `columns` × `rows` cells.
pub(super) fn split(s: &mut Session, v: &Value) -> CmdResult {
    untracked_or_refuse(s, v, "Split Cells")?;
    let cols = p::u64(v, "columns").unwrap_or(2).clamp(1, 63) as usize;
    let rows = p::u64(v, "rows").unwrap_or(1).clamp(1, 63) as usize;
    let mut cells = split_targets(s);
    let merge_first = cells.len() > 1 && p::bool(v, "mergeFirst").unwrap_or(true);
    if merge_first {
        // As in Word: the merged cell splits into at most the rows it covered.
        let mut sel_rows: Vec<usize> = selected_cells(s).iter().map(|&(r, _)| r).collect();
        sel_rows.sort_unstable();
        sel_rows.dedup();
        if rows > sel_rows.len() {
            return Err(CmdError::Params(format!(
                "The number must be between 1 and {}.",
                sel_rows.len()
            )));
        }
        merge(s, &json!({"untracked": true}))?;
        cells.clear();
    } else if cells.len() > 1 && rows > 1 {
        // Word greys out the row count when the cells split one by one.
        return Err(CmdError::Params(
            "several cells split one by one keep their rows: `rows` must be 1".into(),
        ));
    }
    let (tp, r, c) = cell(s)?;
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    if cells.is_empty() {
        cells.push((
            t.vertical_extent(r, c).map_or(r, |(top, _)| top),
            t.grid_col(r, c),
        ));
    }
    // As in Word: a merged cell splits into 1 to its height rows; it never adds rows.
    if let [(top, g)] = cells[..]
        && let Some((_, k)) = t
            .cell_at_grid(top, g)
            .and_then(|ci| t.vertical_extent(top, ci))
        && k > 1
        && rows > k
    {
        return Err(CmdError::Params(format!(
            "The number must be between 1 and {k}."
        )));
    }
    // Rightmost grid column first, bottom up: a split only adds grid columns inside the cell it
    // splits, so the cells still to split keep their grid places. Each is found again by its grid
    // column when its turn comes.
    let first = cells.first().copied();
    cells.sort_unstable_by_key(|&(top, g)| std::cmp::Reverse((g, top)));
    for &(top, g) in &cells {
        let Some(ci) = t.cell_at_grid(top, g) else {
            continue;
        };
        // 1 × 1 on a cell that was already merged down changes nothing in Word, at any height; a
        // cell just merged by Merge cells before split stays one cell.
        let height = t.vertical_extent(top, ci).map_or(1, |(_, k)| k);
        if !merge_first && cols == 1 && rows == 1 && height > 1 {
            continue;
        }
        if height > 1 && rows > 1 && !height.is_multiple_of(rows) {
            return Err(CmdError::Params(format!(
                "The number must be a divisor of {height}."
            )));
        }
        if !t.split_cell_grid(top, ci, cols, rows) {
            return Err(CmdError::Failed(format!(
                "can't split into {rows} rows: the table would get too many rows"
            )));
        }
    }
    // The caret goes to the first part of the first cell (the top of a merged cell).
    let (top, g) = first.unwrap_or((r, 0));
    let c = t.cell_at_grid(top, g).unwrap_or(c);
    fix_caret(s, &tp, top, c)
}

pub(super) fn split_table(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, _) = cell(s)?;
    if r == 0 {
        return Err(CmdError::Failed("can't split at the first row".into()));
    }
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &tp)?;
    let tail = t.split_off(r);
    let after = tp.with_last(tp.last() + 1);
    s.doc
        .insert_block(story, &after, Block::Para(Paragraph::new()))?;
    s.doc.insert_block(
        story,
        &after.with_last(after.last() + 1),
        Block::Table(tail),
    )?;
    s.sel = Selection::caret(Pos {
        story,
        path: after,
        off: 0,
    });
    sel_result(s)
}

/// Why a page break can't go at the caret, for every caller (`text.pageBreak` checks it itself, so `layout.break` and the API
/// cannot skip the gate). Measured through Word 16 COM: `Selection.InsertBreak(wdPageBreak)` raises an error and
/// changes nothing in a header or footer, in a footnote, endnote or comment, and in a one-line plain text control. A quote,
/// code block or box has no page break either. In a table cell the table splits, which waits for Track Changes to be off (the
/// split would not be tracked, as with Insert and Delete Cells' shifting forms).
pub(crate) fn page_break_off(s: &Session) -> Option<&'static str> {
    if s.doc
        .container_of(s.sel.focus.story, &s.sel.focus.path)
        .is_some()
    {
        return Some("a page break can't go in a quote, code block or box");
    }
    if s.sel.focus.story != ew_doc::StoryRef::Body {
        return Some("a page break goes in the main text");
    }
    if crate::cmd::controls::refuses_paragraph(s) {
        return Some("a page break can't go in a one-line control");
    }
    s.doc.cell_of(s.sel.focus.story, &s.sel.focus.path)?;
    s.doc
        .settings
        .track_changes
        .then_some("a table can't split at a page break while Track Changes is on")
}

/// Insert › Page Break (Ctrl+Enter) in a table cell, as Word does: the table splits above the caret's row and a paragraph holding
/// the page break goes between the two parts, so that row starts the next page; in the first row the break goes before the
/// table. The caret stays in its cell.
pub(crate) fn page_break_in_cell(s: &mut Session) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let story = s.sel.focus.story;
    let brk = || Block::Para(Paragraph::with_text("\u{000C}", Default::default()));
    if r == 0 {
        s.doc.insert_block(story, &tp, brk())?;
        return fix_caret(s, &tp.with_last(tp.last() + 1), 0, c);
    }
    let tail = s.doc.table_mut(story, &tp)?.split_off(r);
    let after = tp.with_last(tp.last() + 1);
    s.doc.insert_block(story, &after, brk())?;
    let second = after.with_last(after.last() + 1);
    s.doc.insert_block(story, &second, Block::Table(tail))?;
    fix_caret(s, &second, 0, c)
}
