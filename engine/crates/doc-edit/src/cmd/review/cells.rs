//! A table's structural revisions accepted and rejected: a row's tracked insertion and deletion, and a cell's tracked
//! insertion, deletion and merge change.

use std::collections::BTreeSet;

use ew_doc::props::VMerge;
use ew_doc::{Path, StoryRef, Table};

use super::changes::{every_para, resolve_para};
use crate::{CmdError, Session};

/// Accepts or rejects the row and cell revisions `picked` takes in `t`; whether anything changed. `only` None takes the
/// whole table, `Some((r, None))` row `r`'s own insertion and deletion, `Some((r, Some(c)))` cell `c` of row `r`; an `r` or
/// `c` out of range changes nothing. A row whose deletion is accepted or whose insertion is rejected goes, and so does such
/// a cell: with the whole table, a grid column all of whose rows lose a one-column cell there goes with them; any other cell
/// leaves its row shorter by its span (`w:gridAfter`).
pub(crate) fn resolve_table(
    t: &mut Table,
    accept: bool,
    picked: &dyn Fn(u32) -> bool,
    only: Option<(usize, Option<usize>)>,
) -> bool {
    if let Some((r, c)) = only
        && !t
            .rows
            .get(r)
            .is_some_and(|row| c.is_none_or(|c| c < row.cells.len()))
    {
        return false;
    }
    let pick = |k: Option<u32>| k.is_some_and(picked);
    let row_in = |r: usize| only.is_none_or(|(o, c)| o == r && c.is_none());
    let cell_in = |r: usize, c: usize| only.is_none_or(|(o, oc)| o == r && oc == Some(c));
    let goes = |ins: Option<u32>, del: Option<u32>| (accept && pick(del)) || (!accept && pick(ins));
    let mut changed = false;

    for (r, row) in t.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            if !cell_in(r, c) {
                continue;
            }
            if let Some(m) = cell.props.merge.filter(|m| picked(m.rev)) {
                cell.props.vmerge = if accept {
                    m.v_merge.unwrap_or(cell.props.vmerge)
                } else {
                    m.v_merge_orig.unwrap_or(VMerge::None)
                };
                cell.props.merge = None;
                changed = true;
            }
        }
    }

    let mut gone_rows = Vec::new();
    for (r, row) in t.rows.iter_mut().enumerate() {
        let p = &mut row.props;
        if !row_in(r) || !(pick(p.ins) || pick(p.del)) {
            continue;
        }
        changed = true;
        if goes(p.ins, p.del) {
            gone_rows.push(r);
            continue;
        }
        p.ins = p.ins.filter(|k| !picked(*k));
        p.del = p.del.filter(|k| !picked(*k));
    }
    for r in gone_rows.into_iter().rev() {
        t.delete_row(r);
    }

    let mut going = false;
    for (r, row) in t.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            let p = &mut cell.props;
            if !cell_in(r, c) || !(pick(p.ins) || pick(p.del)) {
                continue;
            }
            changed = true;
            if goes(p.ins, p.del) {
                going = true;
                continue;
            }
            p.ins = p.ins.filter(|k| !picked(*k));
            p.del = p.del.filter(|k| !picked(*k));
        }
    }
    if !going {
        return changed;
    }
    let goes_at = |t: &Table, r: usize, c: usize| {
        cell_in(r, c)
            && t.rows
                .get(r)
                .and_then(|row| row.cells.get(c))
                .is_some_and(|x| goes(x.props.ins, x.props.del))
    };
    if only.is_none() {
        for g in (0..t.grid.len()).rev() {
            let whole = (0..t.rows.len()).all(|r| {
                t.cell_at_grid(r, g).is_some_and(|c| {
                    t.grid_col(r, c) == g
                        && t.rows
                            .get(r)
                            .and_then(|row| row.cells.get(c))
                            .is_some_and(|x| x.span() == 1)
                        && goes_at(t, r, c)
                })
            });
            if whole && t.grid.len() > 1 {
                t.delete_col(g);
            }
        }
    }
    for r in 0..t.rows.len() {
        for c in (0..t.rows.get(r).map_or(0, |row| row.cells.len())).rev() {
            if !goes_at(t, r, c) {
                continue;
            }
            if let Some(row) = t.rows.get_mut(r) {
                let span = row.cells.remove(c).span();
                row.props.grid_after = row.props.grid_after.saturating_add(span as u32);
            }
        }
    }
    t.rows.retain(|row| !row.cells.is_empty());
    t.trim_grid();
    changed
}

/// Whether `t` holds a row or cell revision `picked` takes.
fn holds(t: &Table, picked: &dyn Fn(u32) -> bool) -> bool {
    let pick = |k: Option<u32>| k.is_some_and(picked);
    t.rows.iter().any(|row| {
        pick(row.props.ins)
            || pick(row.props.del)
            || row.cells.iter().any(|c| {
                pick(c.props.ins) || pick(c.props.del) || pick(c.props.merge.map(|m| m.rev))
            })
    })
}

/// Accepts or rejects the row and cell revisions `picked` takes in every table of every story, the body first. A nested
/// table is resolved before the table holding it and a later table before an earlier one, so a table that goes only moves
/// paths already done.
pub(super) fn resolve_structure(
    s: &mut Session,
    accept: bool,
    picked: &dyn Fn(u32) -> bool,
) -> Result<(), CmdError> {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body)
        .chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)))
        .collect();
    for story in stories {
        let mut tables: BTreeSet<Path> = BTreeSet::new();
        for path in every_para(&s.doc, story) {
            let mut at = s.doc.cell_of(story, &path);
            while let Some((tp, _, _)) = at {
                at = s.doc.cell_of(story, &tp);
                if !tables.insert(tp) {
                    break;
                }
            }
        }
        for tp in tables.into_iter().rev() {
            if !s.doc.table(story, &tp).is_some_and(|t| holds(t, picked)) {
                continue;
            }
            let t = s.doc.table_mut(story, &tp)?;
            resolve_table(t, accept, picked, None);
            if t.rows.is_empty() {
                s.doc.remove_block(story, &tp)?;
            }
        }
    }
    Ok(())
}

/// Accepts or rejects, of each entry in turn (a table's path, a row, and a cell or None for the row itself), the row's or
/// the cell's own revisions `picked` takes, with the text and paragraph marks under it that name them: Reject of a deleted
/// row at any of its cells restores all the text struck with it. An entry after one that took rows out of its table is
/// skipped, as its row may have moved. Whether anything changed.
pub(super) fn resolve_cells_at(
    s: &mut Session,
    story: StoryRef,
    at: &[(Path, usize, Option<usize>)],
    accept: bool,
    picked: &dyn Fn(u32) -> bool,
) -> Result<bool, CmdError> {
    let mut changed = false;
    let mut moved: Vec<&Path> = Vec::new();
    for (tp, r, c) in at {
        if moved.contains(&tp) {
            continue;
        }
        let Some(t) = s.doc.table(story, tp) else {
            continue;
        };
        let rows = t.rows.len();
        let keys: BTreeSet<u32> = match (t.rows.get(*r), c) {
            (Some(row), None) => [row.props.ins, row.props.del]
                .into_iter()
                .flatten()
                .collect(),
            (Some(row), Some(c)) => row
                .cells
                .get(*c)
                .map(|x| [x.props.ins, x.props.del, x.props.merge.map(|m| m.rev)])
                .into_iter()
                .flatten()
                .flatten()
                .collect(),
            (None, _) => BTreeSet::new(),
        };
        let keys: BTreeSet<u32> = keys.into_iter().filter(|k| picked(*k)).collect();
        if keys.is_empty() {
            continue;
        }
        let pick = |k: u32| keys.contains(&k);
        let prefix: Vec<u32> =
            tp.0.iter()
                .copied()
                .chain([*r as u32])
                .chain(c.map(|c| c as u32))
                .collect();
        let under: Vec<Path> = every_para(&s.doc, story)
            .into_iter()
            .filter(|p| p.0.starts_with(&prefix))
            .collect();
        for path in under.into_iter().rev() {
            let len = s.doc.para(story, &path).map_or(0, |p| p.len());
            resolve_para(s, story, &path, (0, len), (true, false), accept, &pick)?;
        }
        let t = s.doc.table_mut(story, tp)?;
        changed |= resolve_table(t, accept, &pick, Some((*r, *c)));
        if t.rows.len() != rows {
            moved.push(tp);
        }
        if t.rows.is_empty() {
            s.doc.remove_block(story, tp)?;
        }
    }
    Ok(changed)
}
