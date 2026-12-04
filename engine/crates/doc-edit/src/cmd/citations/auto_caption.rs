//! AutoCaption: the person's rules, which the app gives each session (`references.autoCaptionRules`),
//! and the caption an insert of a listed kind adds. Every insert passes through `Session::run`, which calls [`after_insert`] once
//! the insert has run and while its undo step is open, so the caption is one undo step with the insert
//! and no insert command carries it.

use serde_json::{Value, json};
use ew_doc::para::OBJ;
use ew_doc::{Pos, StoryRef};

use crate::{CmdError, CmdResult, Selection, Session, p};

/// The insert commands AutoCaption knows, with the kind the app's rules name them by (super-core's `CaptionKind::key`).
const KINDS: [(&str, &str); 7] = [
    ("insert.table", "table"),
    ("insert.picture", "picture"),
    ("insert.chart", "chart"),
    ("insert.equation", "equation"),
    ("insert.smartArt", "diagram"),
    ("insert.textBox", "textBox"),
    ("insert.canvas", "canvas"),
];

/// One kind's rule: the insert command it follows and the `references.caption` params of the caption it adds.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoCaption {
    insert: &'static str,
    caption: Value,
}

/// `references.autoCaptionRules`: the rules replace the session's; a kind no rule names adds no caption. Pure: the rules are the
/// person's, not the document's, so the session is not edited and has no undo step for them (as `file.setAuthor`).
pub(super) fn set_rules(s: &mut Session, v: &Value) -> CmdResult {
    let mut rules = Vec::new();
    for rule in v
        .get("rules")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Params("give `rules`, a list".into()))?
    {
        let kind = p::req_str(rule, "kind")?;
        let (insert, _) = KINDS
            .iter()
            .find(|(_, known)| *known == kind)
            .ok_or_else(|| CmdError::Params(format!("there is no kind {kind}")))?;
        let mut caption = json!({
            "label": p::str(rule, "label").unwrap_or("Figure"),
            "position": if p::str(rule, "position") == Some("above") { "above" } else { "below" },
            "format": p::str(rule, "format").unwrap_or("ARABIC"),
        });
        if let Some(level) = p::u64(rule, "chapter") {
            caption["chapter"] = json!(level);
            caption["separator"] = json!(p::str(rule, "separator").unwrap_or("-"));
        }
        rules.retain(|kept: &AutoCaption| kept.insert != *insert);
        rules.push(AutoCaption { insert, caption });
    }
    let count = rules.len();
    s.auto_captions = rules;
    Ok(json!({"rules": count}))
}

/// Called by `Session::run` after command `id` ran, inside its undo step: when `id` is an insert whose kind has a rule, the
/// caption `references.caption` makes goes above or below the item, and the selection the insert left stays on the item (a
/// composite insert's next step, such as a table's fit or a text box's direction, acts on it).
pub(crate) fn after_insert(s: &mut Session, id: &str) -> Result<(), CmdError> {
    let Some(rule) = s.auto_captions.iter().find(|rule| rule.insert == id) else {
        return Ok(());
    };
    let caption = rule.caption.clone();
    let mut kept = s.sel.clone();
    let mut math = s.math.as_ref().map(|m| m.at.clone());
    // A new text box leaves the caret in its text, as Word's does: the caption is the box's, so the box is selected for it.
    if s.sel.focus.story != StoryRef::Body
        && let Some((at, _)) = crate::cmd::objects::text_box_target(s)
    {
        let end = Pos {
            off: at.off + OBJ.len_utf8(),
            ..at.clone()
        };
        s.sel = Selection {
            anchor: at,
            focus: end,
        };
    }
    // The caption is part of the insert: Repeat repeats the insert, which captions itself again, and a macro records the
    // insert alone.
    let last = s.last_command.clone();
    let recorded = s.recording.as_ref().map(|(_, steps)| steps.len());
    s.run("references.caption", &caption)?;
    s.last_command = last;
    if let (Some(len), Some((_, steps))) = (recorded, s.recording.as_mut()) {
        steps.truncate(len);
    }
    // The caption paragraph is where `references.caption` leaves the caret.
    let added = s.sel.focus.clone();
    shift_past(&mut kept.anchor, &added);
    shift_past(&mut kept.focus, &added);
    if let Some(at) = math.as_mut() {
        shift_past(at, &added);
    }
    s.sel = kept;
    if let (Some(edit), Some(at)) = (s.math.as_mut(), math) {
        edit.at = at;
    }
    Ok(())
}

/// Moves `pos` past a block put in at `added`'s path: a position in the same container at or after that index is one block on.
fn shift_past(pos: &mut Pos, added: &Pos) {
    let at = &added.path.0;
    let Some((&index, parent)) = at.split_last() else {
        return;
    };
    let depth = parent.len();
    if pos.story == added.story
        && pos.path.0.len() > depth
        && pos.path.0.get(..depth) == Some(parent)
        && let Some(own) = pos.path.0.get_mut(depth)
        && *own >= index
    {
        *own += 1;
    }
}
