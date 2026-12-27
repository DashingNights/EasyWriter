use std::collections::BTreeMap;

use super::{
    CmdError, CmdResult, InlineObject, Paragraph, Pos, Selection, Session, StoryRef, Value,
    fmt_revisions, json, p, pos_json, sel_result,
};

/// Which revisions a resolve takes: by index into `Document::revisions`. Accept or Reject at the selection and All take every
/// one ([`ALL`]); `review.resolve` the ones it is given (and the reviewer filter can pass its people's).
type Picked<'a> = &'a dyn Fn(u32) -> bool;
const ALL: Picked<'static> = &|_| true;

/// Accept or reject the tracked formatting and text of `from..to` in one paragraph (not its mark), of the revisions `picked`.
fn resolve_runs(
    para: &mut ew_doc::Paragraph,
    from: usize,
    to: usize,
    props: bool,
    accept: bool,
    picked: Picked,
) -> Result<(), CmdError> {
    let pick = |r: Option<u32>| r.is_some_and(picked);
    if props
        && (pick(para.props.fmt_change.as_ref().map(|c| c.rev))
            || pick(para.props.num_change.as_ref().map(|c| c.rev)))
    {
        fmt_revisions::resolve_para(&mut para.props, accept);
        para.touch();
    }
    let ranges: Vec<(usize, usize, bool, bool, bool)> = para
        .run_ranges()
        .filter(|(r, _)| r.end > from && r.start < to)
        .map(|(r, c)| {
            (
                r.start.max(from),
                r.end.min(to),
                pick(c.ins),
                pick(c.del),
                pick(c.fmt_change.as_ref().map(|f| f.rev)),
            )
        })
        .collect();
    for (a, b, ins, del, fmt) in ranges.into_iter().rev() {
        if (del && accept) || (ins && !accept) {
            para.delete(a, b)?;
        } else if ins || del || fmt {
            para.format(a, b, &|c| {
                if ins {
                    c.ins = None;
                }
                if del {
                    c.del = None;
                }
                if fmt {
                    fmt_revisions::resolve_char(c, accept);
                }
            })?;
        }
    }
    Ok(())
}

/// Accept or reject a revision range in one paragraph; `mark` includes its paragraph mark (and
/// the section break on it), `props` the paragraph's own formatting change.
pub(super) fn resolve_para(
    s: &mut Session,
    story: StoryRef,
    path: &ew_doc::Path,
    (from, to): (usize, usize),
    (mark, props): (bool, bool),
    accept: bool,
    picked: Picked,
) -> Result<(), CmdError> {
    let para = s.doc.para_mut(story, path)?;
    resolve_runs(para, from, to, props, accept, picked)?;
    if !mark {
        return Ok(());
    }
    let mark_fmt = para.mark.fmt_change.as_ref().is_some_and(|c| picked(c.rev));
    let section_fmt = para
        .section
        .as_ref()
        .and_then(|x| x.fmt_change.as_ref())
        .is_some_and(|c| picked(c.rev));
    if mark_fmt || section_fmt {
        if mark_fmt {
            fmt_revisions::resolve_char(&mut para.mark, accept);
        }
        if let Some(sec) = para.section.as_deref_mut().filter(|_| section_fmt) {
            fmt_revisions::resolve_section(sec, accept);
        }
        para.touch();
    }
    resolve_mark(s, story, path, accept, picked)?;
    // A container with no text left in it goes too: a rejected suggestion leaves no empty quote.
    if s.doc.para(story, path).is_some() {
        crate::cmd::container::drop_if_empty(s, story, path)?;
    }
    Ok(())
}

/// Accept or reject the tracked insertion or deletion of the paragraph mark at `path`, of the revisions `picked`.
fn resolve_mark(
    s: &mut Session,
    story: StoryRef,
    path: &ew_doc::Path,
    accept: bool,
    picked: Picked,
) -> Result<(), CmdError> {
    let para = s.doc.para_mut(story, path)?;
    let (ins, del) = (
        para.mark.ins.filter(|r| picked(*r)),
        para.mark.del.filter(|r| picked(*r)),
    );
    if ins.is_none() && del.is_none() {
        return Ok(());
    }
    // An inserted paragraph mark that is rejected, or a deleted one that is accepted, goes away:
    // the next paragraph joins this one (the split is undone). A paragraph left empty goes away
    // whole, so the next one keeps its own style and numbering, as in Word. The mark at the end
    // of a story or cell can't go, so it just stops being a revision.
    if ((del.is_some() && accept) || (ins.is_some() && !accept))
        && (crate::cmd::remove_empty_para(s, story, path)?
            || crate::cmd::join_next_para(s, story, path)?)
    {
        return Ok(());
    }
    let para = s.doc.para_mut(story, path)?;
    if ins.is_some() {
        para.mark.ins = None;
    }
    if del.is_some() {
        para.mark.del = None;
    }
    para.touch();
    Ok(())
}

/// Accept or reject the changes of the table cell `path` is in: the table's, its row's and the
/// cell's own. Returns whether there were any.
fn resolve_cell(
    s: &mut Session,
    story: StoryRef,
    path: &ew_doc::Path,
    accept: bool,
) -> Result<bool, CmdError> {
    resolve_cell_of(s, story, path, accept, ALL)
}

/// `resolve_cell` for the revisions `picked` only: the table's, the row's and the cell's own formatting changes of the cell
/// `path` is in. Whether one of them was resolved.
fn resolve_cell_of(
    s: &mut Session,
    story: StoryRef,
    path: &ew_doc::Path,
    accept: bool,
    picked: Picked,
) -> Result<bool, CmdError> {
    let Some((tp, r, c)) = s.doc.cell_of(story, path) else {
        return Ok(false);
    };
    let pick = |rev: Option<u32>| rev.is_some_and(picked);
    let Some((table, row, cell)) = s.doc.table(story, &tp).map(|t| {
        let row = t.rows.get(r);
        (
            pick(t.props.fmt_change.as_ref().map(|x| x.rev)),
            pick(row.and_then(|x| x.props.fmt_change.as_ref()).map(|x| x.rev)),
            pick(
                row.and_then(|x| x.cells.get(c))
                    .and_then(|x| x.props.fmt_change.as_ref())
                    .map(|x| x.rev),
            ),
        )
    }) else {
        return Ok(false);
    };
    if !(table || row || cell) {
        return Ok(false);
    }
    let t = s.doc.table_mut(story, &tp)?;
    if table {
        fmt_revisions::resolve_table(t, accept);
    }
    if let Some(x) = t.rows.get_mut(r) {
        if row {
            fmt_revisions::resolve_row(x, accept);
        }
        if let Some(y) = x.cells.get_mut(c).filter(|_| cell) {
            fmt_revisions::resolve_cell(y, accept);
        }
    }
    Ok(true)
}

/// A tracked change, for navigation and the Reviewing Pane: its range, kind (`insert`,
/// `delete`, `format`, a move's end, or a table row's or cell's own change), revision, and for a formatting change the
/// properties it set.
struct Change {
    a: Pos,
    b: Pos,
    kind: &'static str,
    rev: Option<u32>,
    props: Vec<Value>,
}

impl Change {
    fn format(a: Pos, b: Pos, rev: u32, props: Vec<Value>) -> Change {
        Change {
            a,
            b,
            kind: "format",
            rev: Some(rev),
            props,
        }
    }
}

/// The tracked paragraph mark at the end of the paragraph at `path`, as a change range: from
/// the paragraph's end to the start of the next paragraph (or the end itself when none follows).
fn mark_change(s: &Session, story: StoryRef, path: &ew_doc::Path) -> Option<Change> {
    let p = s.doc.para(story, path)?;
    let kind = run_kind(&s.doc, p.mark.ins, p.mark.del);
    if kind.is_empty() {
        return None;
    }
    let a = Pos {
        story,
        path: path.clone(),
        off: p.len(),
    };
    let b = if crate::cmd::has_next_para(s, story, path) {
        Pos {
            story,
            path: path.with_last(path.last().saturating_add(1)),
            off: 0,
        }
    } else {
        a.clone()
    };
    Some(Change {
        a,
        b,
        kind,
        rev: p.mark.ins.or(p.mark.del),
        props: Vec::new(),
    })
}

/// The kind of an insertion / deletion change: `insert`, `delete`, or for one end of a move
/// `moveTo` / `moveFrom`; empty when neither.
fn run_kind(doc: &ew_doc::Document, ins: Option<u32>, del: Option<u32>) -> &'static str {
    match (ins, del) {
        (Some(_), _) if doc.move_name(ins).is_some() => "moveTo",
        (Some(_), _) => "insert",
        (None, Some(_)) if doc.move_name(del).is_some() => "moveFrom",
        (None, Some(_)) => "delete",
        _ => "",
    }
}

/// Whether `p.text[from..to]` holds nothing but comment anchors (or nothing at all).
fn only_anchors(p: &Paragraph, from: usize, to: usize) -> bool {
    let anchor = |off| {
        matches!(
            p.object_at(off),
            Some(InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. })
        )
    };
    from <= to
        && p.text
            .get(from..to)
            .is_some_and(|t| t.char_indices().all(|(i, _)| anchor(from + i)))
}

/// The moves in the body, for balloons: where each end starts, its author, and whether it is
/// the source (`true`) or the destination.
pub fn move_changes(s: &Session) -> Vec<(Pos, String, bool)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for c in changes(s) {
        let from = match c.kind {
            "moveFrom" => true,
            "moveTo" => false,
            _ => continue,
        };
        let rev = c.rev.and_then(|r| s.doc.revisions.get(&r));
        let name = rev.and_then(|r| r.move_name.clone()).unwrap_or_default();
        // One balloon per end (an end runs on across paragraphs).
        if seen.insert((name, from)) {
            out.push((c.a, rev.map(|r| r.author.clone()).unwrap_or_default(), from));
        }
    }
    out
}

/// Accept or reject the tracked text and paragraph marks of the top-level paragraphs in a block
/// list that is not a story (a note separator).
fn resolve_loose_blocks(blocks: &mut ew_doc::Blocks, accept: bool) -> Result<(), CmdError> {
    for b in blocks.iter_mut() {
        let ew_doc::Block::Para(p) = std::sync::Arc::make_mut(b) else {
            continue;
        };
        let len = p.len();
        resolve_runs(p, 0, len, true, accept, ALL)?;
        if p.mark.fmt_change.is_some() || p.section.as_ref().is_some_and(|x| x.fmt_change.is_some())
        {
            fmt_revisions::resolve_char(&mut p.mark, accept);
            if let Some(sec) = p.section.as_deref_mut() {
                fmt_revisions::resolve_section(sec, accept);
            }
        }
        // A mark can't be removed here (no neighbour to join), so it just stops being a revision.
        p.mark.ins = None;
        p.mark.del = None;
        p.touch();
    }
    fmt_revisions::resolve_containers(blocks, accept, 0);
    Ok(())
}

/// Accept or reject the changes of the revisions `picked` in every story: text, paragraph marks, formatting, tables, rows,
/// cells and sections.
fn resolve_every(s: &mut Session, accept: bool, picked: Picked) -> Result<(), CmdError> {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body)
        .chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)))
        .collect();
    for st in stories {
        for path in every_para(&s.doc, st).into_iter().rev() {
            // A paragraph with no such change is left as it is, not copied, so the layout keeps it.
            let Some(p) = s
                .doc
                .para(st, &path)
                .filter(|p| crate::cmd::agents::revisions_of(p).into_iter().any(picked))
            else {
                continue;
            };
            let len = p.len();
            resolve_para(s, st, &path, (0, len), (true, true), accept, picked)?;
        }
    }
    // Tables, rows, cells and sections.
    fmt_revisions::resolve_containers_of(&mut s.doc.body, accept, 0, picked);
    for part in s.doc.parts.values_mut() {
        fmt_revisions::resolve_containers_of(&mut part.blocks, accept, 0, picked);
    }
    if s.doc
        .last_section
        .fmt_change
        .as_ref()
        .is_some_and(|c| picked(c.rev))
    {
        fmt_revisions::resolve_section(&mut s.doc.last_section, accept);
    }
    super::cells::resolve_structure(s, accept, picked)
}

/// Every paragraph of story `st` by its path, in tables as deep as they nest (ew_doc::table::MAX_TABLE_DEPTH): Compare marks
/// a table nested deeper than `Document::para_paths` reaches, and Accept and Reject All must reach every change it made.
pub(super) fn every_para(doc: &ew_doc::Document, st: StoryRef) -> Vec<ew_doc::Path> {
    fn walk(blocks: &ew_doc::Blocks, at: &mut Vec<u32>, out: &mut Vec<ew_doc::Path>) {
        if at.len() > 3 * ew_doc::table::MAX_TABLE_DEPTH {
            return;
        }
        for (i, b) in blocks.iter().enumerate() {
            at.push(i as u32);
            match &**b {
                ew_doc::Block::Para(_) => out.push(ew_doc::Path(at.clone())),
                _ => {
                    for (r, c, list) in b.lists() {
                        at.extend([r, c]);
                        walk(list, at, out);
                        at.truncate(at.len() - 2);
                    }
                }
            }
            at.pop();
        }
    }
    let mut out = Vec::new();
    if let Some(blocks) = doc.story(st) {
        walk(blocks, &mut Vec::new(), &mut out);
    }
    out
}

/// `review.resolve` (docs/plans/engine/stage2b.md decision 4): accepts or rejects the changes of revisions `revs` wherever
/// they are, the other end of a move with its own, or every change between `start` and `end` (Pos) or in the paragraph-id
/// range `{para, from, to, toPara}` as Accept at a selection does. The selection stays where it was, mapped through the change.
pub(super) fn resolve_by(s: &mut Session, v: &Value) -> CmdResult {
    let accept = p::bool(v, "accept")
        .ok_or_else(|| CmdError::Params("`accept`: true to accept, false to reject".into()))?;
    let kept = crate::cmd::agents::Kept::of(s);
    if let Some(list) = v.get("revs") {
        let revs: std::collections::BTreeSet<u32> = serde_json::from_value(list.clone())
            .map_err(|_| CmdError::Params("`revs`: revision ids (review.changes `rev`)".into()))?;
        // A move's two ends go together, as Accept and Reject at either end take both.
        let picked = with_move_ends(&s.doc, &revs);
        let range = match (
            v.get("start").and_then(crate::cmd::parse_pos),
            v.get("end").and_then(crate::cmd::parse_pos),
        ) {
            (Some(a), Some(b)) => Some((s.doc.clamp(&a), s.doc.clamp(&b))),
            (None, None) => None,
            _ => return Err(CmdError::Params("`start` and `end` go together".into())),
        };
        let moved = picked.iter().any(|r| {
            s.doc
                .revisions
                .get(r)
                .is_some_and(|x| x.move_name.is_some())
        });
        // One place of a suggestion, its own revisions inside its range and nothing else there (another author's
        // change, the same call's other places). A move goes whole, both ends.
        if let Some((a, b)) = range.filter(|_| !moved) {
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            if accept && p::bool(v, "keep") == Some(true) {
                keep_range(s, &a, &b, &picked)?;
            } else {
                resolve_range(s, &a, &b, accept, &|r| picked.contains(&r))?;
            }
            kept.restore(s);
            return sel_result(s);
        }
        if accept && p::bool(v, "keep") == Some(true) {
            // EasyWriter (stage2b.md decision 6): a suggestion card's Accept with Track Changes on keeps its changes as tracked
            // changes by their author and takes them out of the suggestion group, as the DOM editor's accept makes them revisions.
            for (_, record) in s
                .doc
                .revisions
                .iter_mut()
                .filter(|(key, _)| picked.contains(key))
            {
                record.tag = None;
            }
            return sel_result(s);
        }
        resolve_every(s, accept, &|r| picked.contains(&r))?;
    } else {
        let (a, b) = match (
            v.get("start").and_then(crate::cmd::parse_pos),
            v.get("end").and_then(crate::cmd::parse_pos),
        ) {
            (Some(a), Some(b)) => (s.doc.clamp(&a), s.doc.clamp(&b)),
            _ => crate::cmd::agents::range(s, v, true)?,
        };
        s.sel = Selection {
            anchor: a,
            focus: b,
        };
        resolve_sel(s, accept, false)?;
    }
    kept.restore(s);
    sel_result(s)
}

/// Accept or reject the revisions `picked` from `a` to `b` (in order) and nothing else (`place_in` says what of each paragraph
/// a place covers). A range of no width is also its table cell's, row's and table's own formatting and its cell's and row's
/// own insertion, deletion and merge change, where a card for a table's change sits.
fn resolve_range(
    s: &mut Session,
    a: &Pos,
    b: &Pos,
    accept: bool,
    picked: Picked,
) -> Result<(), CmdError> {
    for path in s.doc.paths_between(a, b).into_iter().rev() {
        let (from, to, mark, props) = place_in(s, a, b, &path);
        resolve_para(s, a.story, &path, (from, to), (mark, props), accept, picked)?;
    }
    if a == b {
        resolve_cell_of(s, a.story, &a.path, accept, picked)?;
        if let Some((tp, r, c)) = s.doc.cell_of(a.story, &a.path) {
            super::cells::resolve_cells_at(
                s,
                a.story,
                &[(tp.clone(), r, Some(c)), (tp, r, None)],
                accept,
                picked,
            )?;
        }
    }
    Ok(())
}

/// What a place from `a` to `b` covers of the paragraph at `path`: its text from and to; its mark when the place reaches the
/// paragraph's end; its own formatting when the place covers the whole paragraph. A place of no width is its paragraph's mark
/// and formatting, never the change at a caret.
fn place_in(s: &Session, a: &Pos, b: &Pos, path: &ew_doc::Path) -> (usize, usize, bool, bool) {
    let len = s.doc.para(a.story, path).map(|p| p.len()).unwrap_or(0);
    let from = if *path == a.path { a.off } else { 0 };
    let to = if *path == b.path { b.off } else { len };
    let zero = a == b;
    let to_end = *path != b.path || to == len;
    (from, to, to_end || zero, (from == 0 && to_end) || zero)
}

/// The revisions a place from `a` to `b` holds: its text's, its marks', its paragraphs' and, for a place of no width, its table
/// cell's, row's and table's.
fn revs_in(s: &Session, a: &Pos, b: &Pos) -> std::collections::BTreeSet<u32> {
    let mut out = std::collections::BTreeSet::new();
    for path in s.doc.paths_between(a, b) {
        let (from, to, mark, props) = place_in(s, a, b, &path);
        let Some(para) = s.doc.para(a.story, &path) else {
            continue;
        };
        if props {
            out.extend(para.props.fmt_change.as_ref().map(|c| c.rev));
            out.extend(para.props.num_change.as_ref().map(|c| c.rev));
        }
        for (_, c) in para
            .run_ranges()
            .filter(|(r, _)| r.end > from && r.start < to)
        {
            out.extend(c.ins);
            out.extend(c.del);
            out.extend(c.fmt_change.as_ref().map(|f| f.rev));
        }
        if mark {
            out.extend(para.mark.ins);
            out.extend(para.mark.del);
            out.extend(para.mark.fmt_change.as_ref().map(|f| f.rev));
        }
    }
    if a == b
        && let Some((tp, r, c)) = s.doc.cell_of(a.story, &a.path)
        && let Some(t) = s.doc.table(a.story, &tp)
    {
        out.extend(t.props.fmt_change.as_ref().map(|f| f.rev));
        if let Some(row) = t.rows.get(r) {
            out.extend(row.props.fmt_change.as_ref().map(|f| f.rev));
            out.extend(row.props.ins);
            out.extend(row.props.del);
            if let Some(x) = row.cells.get(c) {
                out.extend(x.props.fmt_change.as_ref().map(|f| f.rev));
                out.extend(x.props.ins);
                out.extend(x.props.del);
                out.extend(x.props.merge.map(|m| m.rev));
            }
        }
    }
    out
}

/// Accept with `keep` for one place: the revisions `picked` from `a` to `b` stay tracked changes by their author and leave
/// their suggestion group there only. Each tagged revision the place holds gets a copy with no tag, which the place's text,
/// marks and formatting changes then name; the call's other places keep the tagged one (each place is its own
/// decision).
fn keep_range(
    s: &mut Session,
    a: &Pos,
    b: &Pos,
    picked: &std::collections::BTreeSet<u32>,
) -> Result<(), CmdError> {
    let held = revs_in(s, a, b);
    let mut untagged: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for r in picked.intersection(&held) {
        if let Some(record) = s.doc.revisions.get(r).filter(|x| x.tag.is_some()) {
            let copy = ew_doc::Revision {
                tag: None,
                ..record.clone()
            };
            untagged.insert(*r, s.doc.add_revision(copy));
        }
    }
    if untagged.is_empty() {
        return Ok(());
    }
    let swap = |r: &mut Option<u32>| {
        if let Some(n) = r.and_then(|x| untagged.get(&x)) {
            *r = Some(*n);
        }
    };
    let swap_rev = |rev: &mut u32| {
        if let Some(n) = untagged.get(rev) {
            *rev = *n;
        }
    };
    for path in s.doc.paths_between(a, b) {
        let (from, to, mark, props) = place_in(s, a, b, &path);
        let para = s.doc.para_mut(a.story, &path)?;
        if props {
            if let Some(c) = para.props.fmt_change.as_mut() {
                swap_rev(&mut c.rev);
            }
            if let Some(c) = para.props.num_change.as_mut() {
                swap_rev(&mut c.rev);
            }
        }
        if to > from {
            para.format(from, to, &|c| {
                swap(&mut c.ins);
                swap(&mut c.del);
                if let Some(f) = c.fmt_change.as_mut() {
                    swap_rev(&mut f.rev);
                }
            })?;
        }
        if mark {
            swap(&mut para.mark.ins);
            swap(&mut para.mark.del);
            if let Some(f) = para.mark.fmt_change.as_mut() {
                swap_rev(&mut f.rev);
            }
        }
        para.touch();
    }
    if a == b
        && let Some((tp, r, c)) = s.doc.cell_of(a.story, &a.path)
    {
        let t = s.doc.table_mut(a.story, &tp)?;
        if let Some(f) = t.props.fmt_change.as_mut() {
            swap_rev(&mut f.rev);
        }
        if let Some(row) = t.rows.get_mut(r) {
            if let Some(f) = row.props.fmt_change.as_mut() {
                swap_rev(&mut f.rev);
            }
            if let Some(f) = row
                .cells
                .get_mut(c)
                .and_then(|x| x.props.fmt_change.as_mut())
            {
                swap_rev(&mut f.rev);
            }
        }
    }
    Ok(())
}

/// `revs` with the other end of every move among them, so a move's two ends are resolved together, as Accept and Reject
/// at either end take both.
fn with_move_ends(
    doc: &ew_doc::Document,
    revs: &std::collections::BTreeSet<u32>,
) -> std::collections::BTreeSet<u32> {
    let names: std::collections::BTreeSet<&str> = revs
        .iter()
        .filter_map(|r| doc.revisions.get(r)?.move_name.as_deref())
        .collect();
    doc.revisions
        .iter()
        .filter(|(key, record)| {
            revs.contains(key)
                || record
                    .move_name
                    .as_deref()
                    .is_some_and(|n| names.contains(n))
        })
        .map(|(key, _)| *key)
        .collect()
}

fn resolve_all(s: &mut Session, accept: bool) -> CmdResult {
    resolve_every(s, accept, ALL)?;
    // The note separators are block lists of their own, not stories; they must not keep ids of
    // revisions that are about to be dropped.
    for sep in [
        &mut s.doc.footnote_separators,
        &mut s.doc.endnote_separators,
    ] {
        for blocks in [
            &mut sep.separator,
            &mut sep.continuation_separator,
            &mut sep.continuation_notice,
        ]
        .into_iter()
        .flatten()
        {
            resolve_loose_blocks(blocks, accept)?;
        }
    }
    s.doc.revisions.clear();
    s.clamp_selection();
    sel_result(s)
}

/// Accept or Reject All Changes Shown: the changes of the kinds Track Changes Options shows (Insertions and Deletions,
/// Formatting) by the reviewers Specific People shows (stage2.md G25), of every kind of record: text, paragraph marks,
/// formatting, tables, rows, cells and sections. With everything shown it is Accept or Reject All.
fn resolve_shown(s: &mut Session, accept: bool) -> CmdResult {
    let m = &s.prefs.markup;
    let (ins_del, fmt) = (m.insertions_deletions, m.formatting);
    let keys: Vec<u32> = s.doc.revisions.keys().copied().collect();
    // A people list that names every reviewer hides nobody: no filter.
    let hides_some = m.people.is_some() && keys.iter().any(|r| !m.shows(&s.doc, *r));
    if ins_del && fmt && !hides_some {
        return resolve_all(s, accept);
    }
    if !ins_del && !fmt {
        return sel_result(s);
    }
    let shown: std::collections::BTreeSet<u32> = keys
        .into_iter()
        .filter(|r| {
            let kind_shown = if s
                .doc
                .revisions
                .get(r)
                .is_some_and(|record| record.kind == ew_doc::RevisionKind::Format)
            {
                fmt
            } else {
                ins_del
            };
            kind_shown && m.shows(&s.doc, *r)
        })
        .collect();
    let picked = with_move_ends(&s.doc, &shown);
    resolve_every(s, accept, &|r| picked.contains(&r))?;
    s.clamp_selection();
    sel_result(s)
}

/// Accept or Reject All; with `shown`, only the changes shown (Accept or Reject All Changes Shown);
/// with `stopTracking`, Track Changes is turned off as well.
pub(super) fn resolve_all_then(s: &mut Session, v: &Value, accept: bool) -> CmdResult {
    let out = if p::bool(v, "shown") == Some(true) {
        resolve_shown(s, accept)?
    } else {
        resolve_all(s, accept)?
    };
    if p::bool(v, "stopTracking") == Some(true) {
        s.doc.settings.track_changes = false;
    }
    Ok(out)
}

/// Why Accept and Reject are off: no story holds a tracked change (a header's, a note's or a numbering change counts, and
/// Accept at the caret resolves it).
pub(super) fn no_changes(s: &Session) -> Option<&'static str> {
    (!s.has_live_change()).then_some("this document has no tracked changes")
}

/// Accept or Reject at the selection; with `next`, the next change is selected afterwards.
pub(super) fn resolve_sel_then(s: &mut Session, v: &Value, accept: bool) -> CmdResult {
    resolve_sel(s, accept, p::bool(v, "next") == Some(true))
}

/// The span of the tracked change around `off` in `p`: its run, joined across the comment anchors
/// that split one revision's text into several runs.
fn revision_span(p: &Paragraph, off: usize) -> Option<std::ops::Range<usize>> {
    let runs: Vec<_> = p.run_ranges().collect();
    let i = runs.iter().position(|(r, c)| {
        r.start <= off
            && off <= r.end
            && (c.ins.is_some() || c.del.is_some() || c.fmt_change.is_some())
    })?;
    let (mut start, mut end) = (runs[i].0.start, runs[i].0.end);
    let key = (runs[i].1.ins, runs[i].1.del);
    if key == (None, None) {
        return Some(start..end);
    }
    // Comment anchors split a revision's text into several runs; the revision goes on past them.
    let is_anchor = |k: usize| {
        matches!(
            p.object_at(runs[k].0.start),
            Some(InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. })
        )
    };
    let same = |k: usize| (runs[k].1.ins, runs[k].1.del) == key;
    let mut k = i;
    while k > 0 {
        if same(k - 1) {
            k -= 1;
        } else if is_anchor(k - 1) && k > 1 && same(k - 2) {
            k -= 2;
        } else {
            break;
        }
        start = runs[k].0.start;
    }
    let mut k = i;
    while k + 1 < runs.len() {
        if same(k + 1) {
            k += 1;
        } else if is_anchor(k + 1) && k + 2 < runs.len() && same(k + 2) {
            k += 2;
        } else {
            break;
        }
        end = runs[k].0.end;
    }
    Some(start..end)
}

fn resolve_sel(s: &mut Session, accept: bool, next: bool) -> CmdResult {
    let (a, b) = s.sel.ordered();
    // A caret right before a tracked paragraph mark (and no tracked text around it): that mark.
    let mut caret_mark = None;
    // A caret in a paragraph whose own formatting changed (and no tracked text around it).
    let mut caret_props = None;
    let ranged = a != b;
    let (a, b) = if a == b {
        // The change at the caret: the run around it, else the paragraph mark right after it,
        // else the paragraph's formatting, else the table cell's.
        let found = s.doc.para_at(&a).and_then(|p| revision_span(p, a.off));
        let para_fmt = s
            .doc
            .para_at(&a)
            .is_some_and(|p| p.props.fmt_change.is_some() || p.props.num_change.is_some());
        let mark_fmt = s
            .doc
            .para_at(&a)
            .is_some_and(|p| a.off == p.len() && p.mark.fmt_change.is_some());
        match found {
            Some(r) => (
                Pos {
                    off: r.start,
                    ..a.clone()
                },
                Pos { off: r.end, ..a },
            ),
            None if mark_fmt || mark_change(s, a.story, &a.path).is_some_and(|m| m.a == a) => {
                caret_mark = Some(a.path.clone());
                (a.clone(), a)
            }
            None if para_fmt => {
                caret_props = Some(a.path.clone());
                (a.clone(), a)
            }
            None => {
                let formatted = resolve_cell(s, a.story, &a.path, accept)?;
                let structural = match s.doc.cell_of(a.story, &a.path) {
                    Some((tp, r, c)) => super::cells::resolve_cells_at(
                        s,
                        a.story,
                        &[(tp.clone(), r, Some(c)), (tp, r, None)],
                        accept,
                        ALL,
                    )?,
                    None => false,
                };
                if formatted || structural {
                    s.clamp_selection();
                    return if next {
                        select_next_unresolved(s)
                    } else {
                        sel_result(s)
                    };
                }
                return nav_change(s, 1);
            }
        }
    } else {
        (a, b)
    };
    let (mut a, mut b) = (a, b);
    whole_pairs(s, &mut a, &mut b);
    // Moves with an end in the range: their other ends go with them.
    let moves = crate::cmd::moves::names_in(s, &a, &b, caret_mark.as_ref());
    let paths = s.doc.paths_between(&a, &b);
    // A cell's and a row's own revisions are resolved at their first path in the range, which the loop reaches last, so a
    // row or cell that goes moves only paths already done. Read before any path moves.
    let cells: Vec<Option<(ew_doc::Path, usize, usize)>> =
        paths.iter().map(|p| s.doc.cell_of(a.story, p)).collect();
    let mut first: BTreeMap<(ew_doc::Path, usize, Option<usize>), usize> = BTreeMap::new();
    for (i, at) in cells.iter().enumerate() {
        if let Some((tp, r, c)) = at {
            first.entry((tp.clone(), *r, Some(*c))).or_insert(i);
            first.entry((tp.clone(), *r, None)).or_insert(i);
        }
    }
    for (i, path) in paths.into_iter().enumerate().rev() {
        let len = s.doc.para(a.story, &path).map(|p| p.len()).unwrap_or(0);
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { len };
        // A paragraph's mark is in the selection when the selection goes on past it.
        let mark = path != b.path || caret_mark.as_ref() == Some(&path);
        let props =
            (ranged && (path != b.path || to > from)) || caret_props.as_ref() == Some(&path);
        resolve_para(s, a.story, &path, (from, to), (mark, props), accept, ALL)?;
        if ranged {
            resolve_cell(s, a.story, &path, accept)?;
        }
        if let Some((tp, r, c)) = &cells[i] {
            let here: Vec<(ew_doc::Path, usize, Option<usize>)> =
                [(tp.clone(), *r, Some(*c)), (tp.clone(), *r, None)]
                    .into_iter()
                    .filter(|key| first.get(key) == Some(&i))
                    .collect();
            if !here.is_empty() {
                super::cells::resolve_cells_at(s, a.story, &here, accept, ALL)?;
            }
        }
    }
    crate::cmd::moves::resolve(s, &moves, accept)?;
    s.sel = Selection::caret(a);
    s.clamp_selection();
    if next {
        select_next_unresolved(s)
    } else {
        sel_result(s)
    }
}

fn changes(s: &Session) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    let mk = |path: &ew_doc::Path, off| Pos {
        story: StoryRef::Body,
        path: path.clone(),
        off,
    };
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else {
            continue;
        };
        // A table's, row's and cell's changes sit at the start of the cell's first paragraph: their formatting, then the row's
        // and the cell's own insertion, deletion and merge change.
        if path.last() == 0
            && let Some((tp, r, c)) = s.doc.cell_of(StoryRef::Body, &path)
            && let Some(t) = s.doc.table(StoryRef::Body, &tp)
        {
            let row = t.rows.get(r);
            let cell = row.and_then(|x| x.cells.get(c));
            let found = [
                (r == 0 && c == 0)
                    .then(|| {
                        t.props
                            .fmt_change
                            .as_ref()
                            .map(|ch| (ch.rev, fmt_revisions::table_diff(&t.props)))
                    })
                    .flatten(),
                (c == 0)
                    .then(|| {
                        row.and_then(|x| {
                            x.props
                                .fmt_change
                                .as_ref()
                                .map(|ch| (ch.rev, fmt_revisions::row_diff(&x.props)))
                        })
                    })
                    .flatten(),
                cell.and_then(|x| {
                    x.props
                        .fmt_change
                        .as_ref()
                        .map(|ch| (ch.rev, fmt_revisions::cell_diff(&x.props)))
                }),
            ];
            for (rev, props) in found.into_iter().flatten() {
                out.push(Change::format(mk(&path, 0), mk(&path, 0), rev, props));
            }
            let own = [
                (
                    "rowInsert",
                    row.and_then(|x| x.props.ins).filter(|_| c == 0),
                ),
                (
                    "rowDelete",
                    row.and_then(|x| x.props.del).filter(|_| c == 0),
                ),
                ("cellInsert", cell.and_then(|x| x.props.ins)),
                ("cellDelete", cell.and_then(|x| x.props.del)),
                ("cellMerge", cell.and_then(|x| x.props.merge).map(|m| m.rev)),
            ];
            for (kind, rev) in own {
                if rev.is_some() {
                    out.push(Change {
                        a: mk(&path, 0),
                        b: mk(&path, 0),
                        kind,
                        rev,
                        props: Vec::new(),
                    });
                }
            }
        }
        if let Some(ch) = &p.props.fmt_change {
            out.push(Change::format(
                mk(&path, 0),
                mk(&path, p.len()),
                ch.rev,
                fmt_revisions::para_diff(&p.props),
            ));
        }
        for (r, c) in p.run_ranges() {
            let kind = run_kind(&s.doc, c.ins, c.del);
            let rev = c.ins.or(c.del);
            // Runs of one revision that touch, or that only a comment's anchors part, are one change, as Word lists them
            // and as Accept and Reject at the caret take them.
            if let Some(last) = out.last_mut().filter(|l| {
                !kind.is_empty()
                    && l.kind == kind
                    && l.rev == rev
                    && l.b.path == path
                    && only_anchors(p, l.b.off, r.start)
            }) {
                last.b = mk(&path, r.end);
            } else if !kind.is_empty() {
                out.push(Change {
                    a: mk(&path, r.start),
                    b: mk(&path, r.end),
                    kind,
                    rev,
                    props: Vec::new(),
                });
            }
            let Some(ch) = &c.fmt_change else { continue };
            let props = fmt_revisions::char_diff(c, s.doc.settings.theme_scope());
            // Neighbouring runs changed the same way by the same revision are one change.
            if let Some(last) = out.last_mut().filter(|l| {
                l.kind == "format"
                    && l.rev == Some(ch.rev)
                    && l.b == mk(&path, r.start)
                    && l.props == props
            }) {
                last.b = mk(&path, r.end);
            } else {
                out.push(Change::format(
                    mk(&path, r.start),
                    mk(&path, r.end),
                    ch.rev,
                    props,
                ));
            }
        }
        if let Some(ch) = &p.mark.fmt_change {
            let end = mk(&path, p.len());
            out.push(Change::format(
                end.clone(),
                end,
                ch.rev,
                fmt_revisions::char_diff(&p.mark, s.doc.settings.theme_scope()),
            ));
        }
        out.extend(mark_change(s, StoryRef::Body, &path));
        if let Some(ch) = p
            .section
            .as_ref()
            .and_then(|x| x.fmt_change.as_ref().map(|ch| (ch.rev, x)))
        {
            let end = mk(&path, p.len());
            out.push(Change::format(
                end.clone(),
                end,
                ch.0,
                fmt_revisions::section_diff(ch.1),
            ));
        }
    }
    if let Some(ch) = &s.doc.last_section.fmt_change {
        let end = s.doc.end_of(StoryRef::Body);
        out.push(Change::format(
            end.clone(),
            end,
            ch.rev,
            fmt_revisions::section_diff(&s.doc.last_section),
        ));
    }
    out
}

/// The formatting changes in the body, for balloons: (position, author, properties set).
pub fn format_changes(s: &Session) -> Vec<(Pos, String, Vec<Value>)> {
    changes(s)
        .into_iter()
        .filter(|c| c.kind == "format")
        .map(|c| {
            let author = c
                .rev
                .and_then(|r| s.doc.revisions.get(&r))
                .map(|r| r.author.clone())
                .unwrap_or_default();
            (c.a, author, c.props)
        })
        .collect()
}

/// Whether the document has any tracked formatting change (cheap: stops at the first).
pub fn has_format_changes(doc: &ew_doc::Document) -> bool {
    if doc.last_section.fmt_change.is_some() {
        return true;
    }
    doc.para_paths(StoryRef::Body).iter().any(|path| {
        doc.para(StoryRef::Body, path).is_some_and(|p| {
            p.props.fmt_change.is_some()
                || p.mark.fmt_change.is_some()
                || p.runs.iter().any(|r| r.props.fmt_change.is_some())
                || p.section.as_ref().is_some_and(|x| x.fmt_change.is_some())
                || doc
                    .cell_of(StoryRef::Body, path)
                    .and_then(|(tp, r, c)| doc.table(StoryRef::Body, &tp).map(|t| (t, r, c)))
                    .is_some_and(|(t, r, c)| {
                        t.props.fmt_change.is_some()
                            || t.rows.get(r).is_some_and(|x| {
                                x.props.fmt_change.is_some()
                                    || x.cells.get(c).is_some_and(|x| x.props.fmt_change.is_some())
                            })
                    })
        })
    })
}

/// A tracked deletion in the body shown in a balloon (Show revisions in balloons).
#[derive(Clone, Debug, PartialEq)]
pub struct DeletionBalloon {
    /// Where the deleted text was: the balloon's anchor.
    pub at: Pos,
    pub author: String,
    /// The deleted text, a deleted paragraph mark as ¶, shortened to [`DELETION_TEXT_CHARS`].
    pub text: String,
}

/// At most this many characters of deleted text show in a balloon (a deleted page shows its start).
pub const DELETION_TEXT_CHARS: usize = 200;

/// At most this many deletion balloons (a document of many small deletions can't flood the area).
const MAX_DELETION_BALLOONS: usize = 500;

/// The tracked deletions in the body, for balloons, in document order. Deleted text running on
/// across runs, revisions and paragraph marks by the same author is one balloon. The source of a
/// move is left out: it has its "Moved from" balloon ([`move_changes`]).
pub fn deletion_balloons(s: &Session) -> Vec<DeletionBalloon> {
    let doc = &s.doc;
    let author = |rev: u32| {
        doc.revisions
            .get(&rev)
            .map(|r| r.author.clone())
            .unwrap_or_default()
    };
    let mk = |path: &ew_doc::Path, off| Pos {
        story: StoryRef::Body,
        path: path.clone(),
        off,
    };
    let mut out = Vec::new();
    for path in doc.para_paths(StoryRef::Body) {
        let Some(p) = doc.para(StoryRef::Body, &path) else {
            continue;
        };
        for (r, c) in p.run_ranges() {
            // Inserted and then deleted text is a deletion (it's drawn and left out as one).
            let Some(rev) = plain_deletion(doc, c.del) else {
                continue;
            };
            push_deletion(
                &mut out,
                mk(&path, r.start),
                mk(&path, r.end),
                author(rev),
                p.text.get(r).unwrap_or(""),
            );
        }
        if let Some(rev) = plain_deletion(doc, p.mark.del) {
            let at = mk(&path, p.len());
            let next = path.with_last(path.last().saturating_add(1));
            let end = if crate::cmd::has_next_para(s, StoryRef::Body, &path) {
                mk(&next, 0)
            } else {
                at.clone()
            };
            push_deletion(&mut out, at, end, author(rev), "¶");
        }
    }
    out.into_iter().map(|(d, _, _)| d).collect()
}

/// Add `author`'s deleted `text` (from `at` to `end`) to `out`: to the last balloon when that
/// deletion ends at `at` and is theirs, else as a new one. Each balloon carries where its deletion
/// ends and how many characters its text has.
fn push_deletion(
    out: &mut Vec<(DeletionBalloon, Pos, usize)>,
    at: Pos,
    end: Pos,
    author: String,
    text: &str,
) {
    let joins = out
        .last()
        .is_some_and(|(d, e, _)| *e == at && d.author == author);
    if !joins {
        if out.len() >= MAX_DELETION_BALLOONS {
            return;
        }
        out.push((
            DeletionBalloon {
                at,
                author,
                text: String::new(),
            },
            end.clone(),
            0,
        ));
    }
    let Some((d, e, chars)) = out.last_mut() else {
        return;
    };
    *e = end;
    for c in text.chars() {
        if *chars > DELETION_TEXT_CHARS {
            break;
        }
        let c = match c {
            // Pictures, fields and other objects show no text of their own.
            ew_doc::para::OBJ => continue,
            '\t'
            | ew_doc::para::LINE_BREAK
            | ew_doc::para::TEXT_WRAP_BREAK
            | ew_doc::para::PAGE_BREAK
            | ew_doc::para::COLUMN_BREAK => ' ',
            c if c.is_control() => continue,
            c => c,
        };
        *chars += 1;
        d.text.push(if *chars > DELETION_TEXT_CHARS {
            '…'
        } else {
            c
        });
    }
}

/// A deletion revision that is not the source of a move (`w:moveFrom` is a deletion revision
/// with a move name).
fn plain_deletion(doc: &ew_doc::Document, del: Option<u32>) -> Option<u32> {
    del.filter(|_| doc.move_name(del).is_none())
}

/// Whether the body has any tracked deletion other than a move's source (cheap: stops at the
/// first).
pub fn has_deletions(doc: &ew_doc::Document) -> bool {
    doc.para_paths(StoryRef::Body).iter().any(|path| {
        doc.para(StoryRef::Body, path).is_some_and(|p| {
            plain_deletion(doc, p.mark.del).is_some()
                || p.runs
                    .iter()
                    .any(|r| plain_deletion(doc, r.props.del).is_some())
        })
    })
}

pub(super) fn nav_change(s: &mut Session, dir: i32) -> CmdResult {
    let list = changes(s);
    let caret = s.sel.ordered();
    let t = if dir > 0 {
        list.iter()
            .find(|c| c.a >= caret.1 && (c.a > caret.0 || c.b > caret.1))
            .or(list.first())
    } else {
        list.iter()
            .rev()
            .find(|c| c.b <= caret.0 && (c.b < caret.1 || c.a < caret.0))
            .or(list.last())
    };
    if let Some(c) = t {
        let (mut a, mut b) = (c.a.clone(), c.b.clone());
        whole_pairs(s, &mut a, &mut b);
        s.sel = Selection {
            anchor: a,
            focus: b,
        };
    }
    sel_result(s)
}

/// `a..b` (in order) widened so a box pair it touches goes whole: the old half of a changed smart
/// canvas is not on the page to select, so Accept, Reject and Next Change at either half take both.
fn whole_pairs(s: &Session, a: &mut Pos, b: &mut Pos) {
    if let Some(base) = s.doc.para_at(a).and_then(|p| p.box_base(a.off)) {
        a.off = base;
    }
    let w = ew_doc::para::OBJ.len_utf8();
    if let Some(p) = s.doc.para_at(b)
        && let Some(next) = b.off.checked_sub(w).and_then(|old| p.box_replacement(old))
    {
        b.off = b.off.max(next + w);
    }
}

/// The signature of a box's data that `review.changes` gives: 16 hex digits of the standard hasher,
/// compared within one run of the app and never stored.
fn box_sig(data: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The box a change is, when its range is exactly one U+FFFC holding one: `{id, kind, sig}`.
fn change_box(s: &Session, a: &Pos, b: &Pos) -> Option<Value> {
    if a.story != b.story || a.path != b.path || b.off != a.off + ew_doc::para::OBJ.len_utf8() {
        return None;
    }
    let (_, _, f) = s.doc.para_at(a)?.object_at(a.off)?.frame()?;
    let boxed = f.r#box.as_ref()?;
    Some(json!({"id": f.id.0, "kind": boxed.kind, "sig": box_sig(&boxed.data)}))
}

/// After a change at the caret is resolved: select the first change from the caret on, including
/// one that starts and ends there (an empty paragraph's, a paragraph mark's or a table's
/// formatting), else the first change in the document.
fn select_next_unresolved(s: &mut Session) -> CmdResult {
    let list = changes(s);
    let caret = s.sel.ordered().0;
    if let Some(c) = list.iter().find(|c| c.a >= caret).or(list.first()) {
        let (mut a, mut b) = (c.a.clone(), c.b.clone());
        whole_pairs(s, &mut a, &mut b);
        s.sel = Selection {
            anchor: a,
            focus: b,
        };
    }
    sel_result(s)
}

pub(super) fn list_changes(s: &mut Session, _: &Value) -> CmdResult {
    let list = changes(s);
    Ok(Value::Array(
        list.iter()
            .map(|c| {
                let rev = c.rev.and_then(|r| s.doc.revisions.get(&r));
                let mut v = json!({
                    "kind": c.kind, "start": pos_json(&c.a), "end": pos_json(&c.b),
                    "text": s.doc.copy_range(&c.a, &c.b).plain_text(),
                    "author": rev.map(|r| r.author.clone()), "date": rev.map(|r| r.date.clone()),
                    // Its revision, which review.resolve takes, and an assistant's suggestion group (stage2b.md decision 4).
                    "rev": c.rev,
                });
                if let Some(tag) = rev.and_then(|r| r.tag.as_deref()) {
                    v["tag"] = json!(tag);
                }
                if c.kind == "format" {
                    v["description"] = json!(fmt_revisions::describe(&c.props));
                    v["props"] = json!(c.props);
                } else if let Some(b) = change_box(s, &c.a, &c.b) {
                    v["box"] = b;
                }
                // One end of a move: its name links it with the other end.
                if let Some(name) = rev
                    .and_then(|r| r.move_name.as_deref())
                    .filter(|_| c.kind.starts_with("move"))
                {
                    v["move"] = json!(name);
                    v["description"] = json!(if c.kind == "moveFrom" {
                        "Moved from"
                    } else {
                        "Moved to"
                    });
                }
                v
            })
            .collect(),
    ))
}

/// Track Changes Options: change the fields given, return them all. A per-user preference.
pub(super) fn tracking_options(s: &mut Session, v: &Value) -> CmdResult {
    use ew_doc::Rgb;
    use ew_doc_layout::display::{
        BalloonMode, CellColor, ChangeBar, CommentDisplay, DeleteMark, InsertMark,
    };
    let mut m = s.prefs.markup.clone();
    let color = |k: &str, auto: &str, cur: Option<Rgb>| -> Result<Option<Rgb>, CmdError> {
        match p::str(v, k) {
            None => Ok(cur),
            Some(c) if c == auto => Ok(None),
            Some(c) => Rgb::parse(c)
                .map(Some)
                .ok_or_else(|| CmdError::Params(format!("`{k}`: \"{auto}\" or RRGGBB"))),
        }
    };
    let pick = |k: &str| p::str(v, k);
    for (k, f) in [
        ("comments", &mut m.comments),
        ("ink", &mut m.ink),
        ("insertionsDeletions", &mut m.insertions_deletions),
        ("formatting", &mut m.formatting),
        ("trackFormatting", &mut m.track_formatting),
    ] {
        if let Some(b) = p::bool(v, k) {
            *f = b;
        }
    }
    if let Some(x) = pick("balloons") {
        m.balloons = BalloonMode::parse(x).ok_or_else(|| {
            CmdError::Params("`balloons`: revisions|inline|commentsAndFormatting".into())
        })?;
    }
    if let Some(x) = pick("commentDisplay") {
        m.comment_display = CommentDisplay::parse(x)
            .ok_or_else(|| CmdError::Params("`commentDisplay`: margin|selected".into()))?;
    }
    if let Some(x) = pick("insertMark") {
        m.insert_mark =
            InsertMark::parse(x).ok_or_else(|| CmdError::Params("unknown `insertMark`".into()))?;
    }
    if let Some(x) = pick("deleteMark") {
        m.delete_mark =
            DeleteMark::parse(x).ok_or_else(|| CmdError::Params("unknown `deleteMark`".into()))?;
    }
    if let Some(x) = pick("moveFromMark") {
        m.move_from_mark = DeleteMark::parse(x)
            .ok_or_else(|| CmdError::Params("unknown `moveFromMark`".into()))?;
    }
    if let Some(x) = pick("moveToMark") {
        m.move_to_mark =
            InsertMark::parse(x).ok_or_else(|| CmdError::Params("unknown `moveToMark`".into()))?;
    }
    for (key, field) in [
        ("insertedCellColor", &mut m.inserted_cell_color),
        ("deletedCellColor", &mut m.deleted_cell_color),
        ("mergedCellColor", &mut m.merged_cell_color),
        ("splitCellColor", &mut m.split_cell_color),
    ] {
        if let Some(x) = pick(key) {
            *field =
                CellColor::parse(x).ok_or_else(|| CmdError::Params(format!("unknown `{key}`")))?;
        }
    }
    if let Some(x) = pick("changedLines") {
        m.changed_lines =
            ChangeBar::parse(x).ok_or_else(|| CmdError::Params("unknown `changedLines`".into()))?;
    }
    m.insert_color = color("insertColor", "byAuthor", m.insert_color)?;
    m.delete_color = color("deleteColor", "byAuthor", m.delete_color)?;
    m.changed_lines_color = color("changedLinesColor", "auto", m.changed_lines_color)?;
    m.move_from_color = color("moveFromColor", "byAuthor", m.move_from_color)?;
    m.move_to_color = color("moveToColor", "byAuthor", m.move_to_color)?;
    match v.get("people") {
        Some(Value::Null) => m.people = None,
        Some(Value::Array(a)) => {
            m.people = Some(
                a.iter()
                    .filter_map(Value::as_str)
                    .take(10_000)
                    .map(str::to_string)
                    .collect(),
            )
        }
        Some(_) => {
            return Err(CmdError::Params(
                "`people`: a list of reviewer names, or null for everyone".into(),
            ));
        }
        None => {}
    }
    // Track moves is the document's (`w:doNotTrackMoves`), so changing it is an undo step; the
    // command is pure, so it records the step itself, once every parameter has been accepted.
    // The other options are the user's own, so the command stays available under Restrict
    // Editing; this one edits the document, so it passes the same check as an edit and isn't
    // limited to an exception.
    if let Some(b) = p::bool(v, "trackMoves")
        && b != s.doc.settings.track_moves
    {
        if crate::cmd::protect::check_before(s, "review.trackingOptions", &json!({}))? {
            return Err(CmdError::Disabled(
                "the document is protected; stop protection to change whether moves are tracked"
                    .into(),
            ));
        }
        s.checkpoint("Track Changes Options");
        s.doc.settings.track_moves = b;
        s.touch();
    }
    if m != s.prefs.markup {
        s.prefs.markup = m;
        // Hidden deletions leave the layout.
        s.relayout();
    }
    let mut out = tracking_json(&s.prefs.markup);
    out["trackMoves"] = json!(s.doc.settings.track_moves);
    Ok(out)
}

/// The Track Changes Options as `review.trackingOptions` takes them.
pub fn tracking_json(m: &ew_doc_layout::display::MarkupOptions) -> Value {
    let hex =
        |c: Option<ew_doc::Rgb>, auto: &str| c.map(|c| c.hex()).unwrap_or_else(|| auto.to_string());
    json!({
        "comments": m.comments,
        "ink": m.ink,
        "insertionsDeletions": m.insertions_deletions,
        "formatting": m.formatting,
        "balloons": m.balloons.name(),
        "commentDisplay": m.comment_display.name(),
        "insertMark": m.insert_mark.name(),
        "insertColor": hex(m.insert_color, "byAuthor"),
        "deleteMark": m.delete_mark.name(),
        "deleteColor": hex(m.delete_color, "byAuthor"),
        "changedLines": m.changed_lines.name(),
        "changedLinesColor": hex(m.changed_lines_color, "auto"),
        "trackFormatting": m.track_formatting,
        "moveFromMark": m.move_from_mark.name(),
        "moveFromColor": hex(m.move_from_color, "byAuthor"),
        "moveToMark": m.move_to_mark.name(),
        "moveToColor": hex(m.move_to_color, "byAuthor"),
        "insertedCellColor": m.inserted_cell_color.name(),
        "deletedCellColor": m.deleted_cell_color.name(),
        "mergedCellColor": m.merged_cell_color.name(),
        "splitCellColor": m.split_cell_color.name(),
        "people": m.people,
    })
}
