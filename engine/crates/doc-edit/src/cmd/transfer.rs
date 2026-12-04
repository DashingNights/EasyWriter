//! Moving content between a document and a board, or between two documents (EasyWriter's src/board/transfer.js).
//! A move is two files saved apart, so each half is one message to the actor that owns that
//! file: the selection read as an engine form, a delete that runs only while the selection is still the one read, and a paste of an
//! engine form at a position.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};
use ew_doc::{Block, Pos};

use super::paste::{adopt, insert};
use super::{delete_selection, parse_pos, pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Why `edit.fragment` has nothing to give.
pub const SELECT_FIRST: &str = "Select something to drag first.";
/// Why `edit.deleteIf` deleted nothing: the selection or the top undo step is not the one the fragment read.
pub const CHANGED: &str = "The selection changed, so nothing moved.";

/// The object character a paragraph holds for each object (three bytes in UTF-8).
const OBJ: &str = "\u{FFFC}";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.fragment", "Selection as a Fragment", "Editing", fragment)
            .params(r#"{} → {model: the engine form with only the selection's blocks and parts, anchor: Pos, head: Pos, step: the top undo step's id or null}"#)
            .pure(),
        CommandSpec::new("edit.deleteIf", "Move", "Editing", delete_if)
            .params(r#"{"anchor": Pos, "head": Pos, "step": id | null}  (deletes the selection as one step only while it is anchor..head and the top undo step is step; the clipboard stays)"#),
        CommandSpec::new("edit.insertModel", "Paste", "Editing", insert_model)
            .params(r#"{"model": engine form, "at": Pos, "place"?: {"page": n, "x": pt, "y": pt, "front": bool}}  (pastes the model's body at `at` as one step; with place, one object lands with its top left at that point of the page, in front of the text when front)"#),
    ]
}

/// The selection as an engine form: the session's document with `body` the selection's blocks and `parts` their parts, as a copy
/// builds it (host clip.rs `mark`), the media table whole. The clipboard is not touched.
fn fragment(s: &mut Session, _: &Value) -> CmdResult {
    let whole = super::table::selected_table(s);
    let (a, b) = s.sel.ordered();
    let mut frag = match (whole.as_ref(), s.cell_range()) {
        (Some(tp), _) => s.doc.copy_block(a.story, tp),
        (None, Some(r)) => s.doc.copy_table_cells(r.story, &r.table, r.rows, r.cols),
        (None, None) if a != b => Some(s.doc.copy_range(&a, &b)),
        (None, None) => None,
    }
    .filter(|f| !f.blocks.is_empty())
    .ok_or_else(|| CmdError::Failed(SELECT_FIRST.into()))?;
    // The tracked changes the fragment's text names, and only those: a change elsewhere in the document is not part of it.
    let named = RefCell::new(BTreeSet::new());
    frag.remap_records(&|key| {
        named.borrow_mut().insert(key);
        Some(key)
    });
    let named = named.into_inner();
    let mut doc = s.doc.clone();
    doc.body = frag.blocks.into_iter().map(Arc::new).collect();
    doc.parts = frag.parts;
    doc.revisions.retain(|key, _| named.contains(key));
    let mut model = serde_json::to_value(&doc).map_err(|e| CmdError::Failed(e.to_string()))?;
    // The comments its markers name, and only those (board transfer.rs `refusal` reads the markers and these tables).
    let mut marked = BTreeSet::new();
    for k in ["body", "parts"] {
        comment_ids(&model[k], &mut marked);
    }
    if let Some(comments) = model.get_mut("comments").and_then(Value::as_object_mut) {
        comments.retain(|key, _| marked.contains(key));
    }
    Ok(json!({
        "model": model,
        "anchor": pos_json(&s.sel.anchor),
        "head": pos_json(&s.sel.focus),
        "step": s.top_step_ids().0,
    }))
}

/// The ids of the comment markers in `node`, as the comment table's keys.
fn comment_ids(node: &Value, out: &mut BTreeSet<String>) {
    match node {
        Value::Array(list) => list.iter().for_each(|n| comment_ids(n, out)),
        Value::Object(m) => {
            if matches!(
                m.get("type").and_then(Value::as_str),
                Some("commentStart" | "commentEnd")
            ) && let Some(id) = m.get("id").and_then(Value::as_u64)
            {
                out.insert(id.to_string());
            }
            m.values().for_each(|v| comment_ids(v, out));
        }
        _ => {}
    }
}

fn pos_param(v: &Value, key: &str) -> Result<Pos, CmdError> {
    v.get(key)
        .and_then(parse_pos)
        .ok_or_else(|| CmdError::Params(format!("`{key}` (Pos) is required")))
}

/// Deletes the selection, as Cut does without the clipboard, only while it is exactly `anchor..head` and the top undo step is
/// `step`. The check and the delete are one message to the actor, so nothing queued between them can change what goes
/// (Journal.tla's `AtomicCut`).
fn delete_if(s: &mut Session, v: &Value) -> CmdResult {
    let (anchor, head) = (pos_param(v, "anchor")?, pos_param(v, "head")?);
    let step = v.get("step").and_then(Value::as_u64);
    // The run took its own undo step before this runs, so the step that was on top when the move read it is the one below.
    if s.sel.anchor != anchor || s.sel.focus != head || s.step_below_top() != step {
        return Err(CmdError::Failed(CHANGED.into()));
    }
    let whole = super::table::selected_table(s);
    if whole.is_none() && s.cell_range().is_none() && anchor == head {
        return Err(CmdError::Failed(SELECT_FIRST.into()));
    }
    // A whole table goes as Delete Table takes it; whole cells lose their text and stay (edit.rs `cut`).
    match (whole, s.cell_range().cloned()) {
        (Some(tp), _) if !s.doc.settings.track_changes => {
            super::table::delete_table_at(s, &tp)?;
        }
        (None, Some(range)) => super::table::clear_range_cells(s, &range)?,
        _ => {
            delete_selection(s)?;
        }
    }
    super::controls::restore_placeholder(s)?;
    sel_result(s)
}

/// Whether `blocks` is one paragraph holding one object and nothing else.
fn lone_object(blocks: &[Block]) -> bool {
    matches!(blocks, [Block::Para(p)] if p.text == OBJ && p.objects.len() == 1)
}

/// Pastes the engine form `model` at `at` as one step: its pictures, lists and styles come over renumbered (`paste::adopt`). With
/// `place`, a model that is one object puts it in front of the text (when `front`) with its top left at that point of the page,
/// inside the same step (bd-dragout.md: "joined to the paste's step").
fn insert_model(s: &mut Session, v: &Value) -> CmdResult {
    let model = v
        .get("model")
        .filter(|m| m.is_object())
        .ok_or_else(|| CmdError::Params("`model` (an engine form) is required".into()))?;
    let at = s.doc.clamp(&pos_param(v, "at")?);
    let bytes = serde_json::to_vec(model).map_err(|e| CmdError::Params(e.to_string()))?;
    let mut doc = crate::io::open_bytes("document.json", &bytes).map_err(CmdError::Params)?;
    doc.upgrade().map_err(CmdError::Params)?;
    s.sel = Selection::caret(at.clone());
    let frag = adopt(s, doc);
    let one = lone_object(&frag.blocks);
    insert(s, frag)?;
    // The layout is keyed on the revision, which the run bumps only when the command ends: the place below lays the paste out now.
    s.touch();
    let Some(place) = v.get("place").filter(|_| one) else {
        return sel_result(s);
    };
    s.sel = Selection {
        anchor: at.clone(),
        focus: Pos {
            off: at.off + OBJ.len(),
            ..at
        },
    };
    let num = |k: &str| {
        p::f32(place, k).ok_or_else(|| CmdError::Params(format!("`place.{k}` is required")))
    };
    let (page, x, y) = (p::u64(place, "page").unwrap_or(0), num("x")?, num("y")?);
    // Each joins this command's step (`join_next_undo`), so the paste and its place are one undo.
    if p::bool(place, "front").unwrap_or(false) {
        s.join_next_undo();
        s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"}))?;
    }
    s.join_next_undo();
    s.run("arrange.bounds", &json!({"page": page, "x": x, "y": y}))?;
    sel_result(s)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
