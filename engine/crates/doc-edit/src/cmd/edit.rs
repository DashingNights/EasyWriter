//! Undo, clipboard, find & replace, Go To, Format Painter.

use ew_doc::edit::Fragment;
use ew_doc::{CharProps, Path, Pos, StoryRef};
use serde_json::{Value, json};

use super::{delete_selection, find_pattern, pos_json, sel_result};
use crate::session::FindDirection;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

mod find_format;
mod find_objects;
mod paste_options;
mod shrink_move;

/// Undo several steps at once: the Undo button's list (#701). `count` is validated here and
/// clamped to the undo depth, so hostile numbers never reach the stack.
fn undo_to(s: &mut Session, v: &Value) -> CmdResult {
    let n = p::u64(v, "count")
        .ok_or_else(|| CmdError::Params("`count` (whole number, 1 or more) is required".into()))?;
    if n == 0 {
        return Err(CmdError::Params("`count` must be 1 or more".into()));
    }
    let n = usize::try_from(n).unwrap_or(usize::MAX).min(s.undo_depth());
    s.history_refusal()?;
    if s.step_lifts_protection(false) {
        return Err(CmdError::Disabled(
            "use Stop Protection to lift the document's protection".into(),
        ));
    }
    let undone = s.undo_steps(n);
    let mut r = sel_result(s)?;
    if let Some(m) = r.as_object_mut() {
        m.insert("undone".into(), json!(undone));
        m.insert("depth".into(), json!(s.undo_depth()));
    }
    Ok(r)
}

/// Something the Spike can collect: text (it doesn't take empty cells).
fn has_text_sel(s: &Session) -> Option<&'static str> {
    if s.sel.is_collapsed() {
        Some("nothing is selected")
    } else {
        None
    }
}

/// Something to cut: text, or whole table cells (an empty cell's selection has no length, #1744).
fn has_sel(s: &Session) -> Option<&'static str> {
    if s.sel.is_collapsed() && s.cell_range().is_none() {
        Some("nothing is selected")
    } else {
        None
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.undo", "Undo", "Quick Access Toolbar", |s, _| {
            s.history_refusal()?;
            if s.step_lifts_protection(false) {
                return Err(CmdError::Disabled("use Stop Protection to lift the document's protection".into()));
            }
            s.undo();
            sel_result(s)
        })
        .key("Mod+Z")
        .pure(),
        CommandSpec::new("edit.undoTo", "Undo Actions", "Quick Access Toolbar", undo_to)
            .params(r#"{"count": n (1 = the newest step, like edit.undo; n undoes the newest n steps at once; at most the undo depth)}"#)
            .when(|s| if s.can_undo() { None } else { Some("there is nothing to undo") })
            .pure(),
        CommandSpec::new("edit.undoHistory", "Undo History", "Quick Access Toolbar", |s, _| {
            Ok(json!({"undo": s.undo_history(), "depth": s.undo_depth(), "redo": s.redo_label()}))
        })
        .pure(),
        CommandSpec::new("edit.redo", "Redo", "Quick Access Toolbar", |s, _| {
            s.history_refusal()?;
            if s.step_lifts_protection(true) {
                return Err(CmdError::Disabled("use Stop Protection to lift the document's protection".into()));
            }
            s.redo();
            sel_result(s)
        })
        .key("Mod+Y / Mod+Shift+Z")
        // Its ribbon state's value: whether there is a step to redo (Word's Redo or Repeat button, the canvas row, reads it).
        .state(|s| (Value::Null, json!(s.can_redo())))
        .pure(),
        CommandSpec::new("edit.cut", "Cut", "Home › Clipboard", cut).key("Mod+X").when(has_sel),
        CommandSpec::new("edit.copy", "Copy", "Home › Clipboard", copy).key("Mod+C / Mod+Insert").pure(),
        // Word's Spike (Ctrl+F3, Ctrl+Shift+F3; ⌘ on the Mac): the AutoText entry "Spike", so Quick
        // Parts and AutoText insert it without emptying it, as in Word.
        CommandSpec::new("edit.spike", "Spike", "Editing", spike).key("Mod+F3").when(has_text_sel),
        CommandSpec::new("edit.insertSpike", "Insert Spike", "Editing", insert_spike).key("Mod+Shift+F3").when(|s| {
            if s.math.is_some() {
                Some("leave the equation first")
            } else if s.building_blocks.contains_key(SPIKE) {
                None
            } else {
                Some("the Spike is empty")
            }
        }),
        CommandSpec::new("edit.paste", "Paste", "Home › Clipboard", paste).key("Mod+V / Shift+Insert").params(r#"{"text"?: string, "html"?: string, "rtf"?: string}"#),
        CommandSpec::new("edit.pasteText", "Paste: Keep Text Only", "Home › Clipboard › Paste", paste_text)
            .params(r#"{"text"?: string}"#)
            .key("Mod+Shift+Alt+V"),
        CommandSpec::new("edit.pasteMerge", "Paste: Merge Formatting", "Home › Clipboard › Paste", paste_merge)
            .params(r#"{"text"?: string, "html"?: string, "rtf"?: string}"#),
        CommandSpec::new("edit.clipboardPane", "Clipboard Pane", "Home › Clipboard", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!s.view.clipboard_pane);
            s.view.clipboard_pane = on;
            Ok(json!({"value": on, "count": s.clip_history.len()}))
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("edit.clipboardItems", "Clipboard Items", "Home › Clipboard › Clipboard Pane", |s, _| Ok(s.clip_history.describe())).pure(),
        CommandSpec::new("edit.pasteClipboardItem", "Paste Clipboard Item", "Home › Clipboard › Clipboard Pane", paste_clip_item)
            .params(r#"{"index": n (0 = newest)}"#)
            .when(has_clips),
        CommandSpec::new("edit.pasteAllClipboard", "Paste All", "Home › Clipboard › Clipboard Pane", paste_all_clips).when(has_clips),
        CommandSpec::new("edit.deleteClipboardItem", "Delete Clipboard Item", "Home › Clipboard › Clipboard Pane", |s, v| {
            let i = clip_index(s, v)?;
            s.clip_history.items.remove(i);
            Ok(s.clip_history.describe())
        })
        .params(r#"{"index": n (0 = newest)}"#)
        .when(has_clips)
        .pure(),
        CommandSpec::new("edit.clearClipboard", "Clear All", "Home › Clipboard › Clipboard Pane", |s, _| {
            s.clip_history.items.clear();
            Ok(s.clip_history.describe())
        })
        .pure(),
        CommandSpec::new("edit.find", "Find", "Home › Editing", find)
            .key("Mod+F")
            .params(r#"{"text": string, "snippets"?: bool (each match's words around it), "matchCase"?: bool, "wholeWord"?: bool, "matchPrefix"?: bool, "matchSuffix"?: bool, "ignorePunct"?: bool, "ignoreSpace"?: bool, "wildcards"?: bool, "special"?: bool (^p ^t ^# … codes, default true), "regex"?: bool}"#)
            .pure(),
        CommandSpec::new("edit.findCount", "Find Count", "Home › Editing › Find", find_count)
            .params(r#"{"text": string, …options of edit.find} → {count, index (the match at or after the caret, 0 past the last)}"#)
            .pure(),
        CommandSpec::new("edit.advancedFind", "Advanced Find", "Home › Editing › Find", advanced_find)
            .params(r#"{"text"?: string, …options of edit.find, "in"?: "main|selection|headers|footnotes|endnotes|comments|textBoxes" (edit.findInPlaces), "highlight"?: bool, "select"?: bool (Find In: every match becomes a range of the selection)} → {count, matches, highlight, comment?, inComment?}"#)
            .pure(),
        CommandSpec::new("edit.findNext", "Find Next", "Home › Editing › Find", |s, v| find_step(s, v, Way::Next))
        .key("Mod+G / F3 / Shift+F4 / Mod+PageDown")
        .params(r#"{"text"?: string, …options of edit.find, "direction"?: "all|down|up" (Up searches back; Down and Up stop at the story's end or start), "wrap"?: bool (go on from the other end this once)} → {index, count}, or at the end {count, wrapped: false, atEnd: true}"#)
        .pure(),
        CommandSpec::new("edit.findPrevious", "Find Previous", "Home › Editing › Find", |s, v| find_step(s, v, Way::Previous))
        // Elsewhere Ctrl+Shift+G is Word Count; Ctrl+Page Up/Down browse the find results.
        .key(super::mac_or("Mod+Shift+G / Mod+PageUp", "Mod+PageUp"))
        .params(r#"{"text"?: string, "matchCase"?: bool, "wholeWord"?: bool, "regex"?: bool}"#)
        .pure(),
        CommandSpec::new("edit.replace", "Replace", "Home › Editing", replace).params(r#"{"text": string, "with": string, …options of edit.replaceAll}"#),
        // Ctrl+H, Home › Replace: the Find and Replace dialog on its Replace tab (#712). Opening
        // it changes nothing, so it is its own command and never marks the document edited.
        CommandSpec::new("edit.findReplace", "Find and Replace", "Home › Editing", |s, v| {
            let tab = match p::str(v, "tab").unwrap_or("replace") {
                t @ ("find" | "replace" | "goto") => t,
                other => return Err(CmdError::Params(format!("`tab` is find, replace or goto, not `{other}`"))),
            };
            s.push_ui_request(json!({"open": tab}));
            Ok(json!({"open": tab}))
        })
        // Word for Mac's own key is ⌃H.
        .key(super::mac_or("Mod+H / Ctrl+H", "Mod+H"))
        .params(r#"{"tab"?: "find|replace|goto" (default replace)}"#)
        .pure(),
        CommandSpec::new("edit.replaceAll", "Replace All", "Home › Editing › Replace", replace_all)
            .params(r#"{"text": string, "with": string (^p ^t ^& ^c …; \\1 with wildcards; with regex also $1 ${n} ${name} $0 $$ \\1 \\n (paragraph mark) \\t), …options of edit.find}"#),
        // Find and Replace's Format menu and No Formatting: the formatting Find looks for and Replace gives (find_format.rs).
        CommandSpec::new("edit.findFormat", "Find Format", "Home › Editing › Replace", find_format::find_format)
            .params(r#"{"which"?: "find|replace", "chr"?: CharProps, "para"?: ParaProps, "style"?: string (a style id), "clear"?: bool (empty the side first)} → the side's format {chr?, para?, style?, styleName?}; no args changes nothing → {find, replace}"#)
            .pure(),
        CommandSpec::new("edit.findObjects", "Find Objects", "Navigation › Find", find_objects::find_objects)
            .params(r#"{"kind"?: "graphic|table|equation|note|comment"} → [{kind, pos, object? (graphic), note? and id (note), id (comment), block (table)}] in document order"#)
            .pure(),
        CommandSpec::new("edit.goto", "Go To", "Home › Editing › Find", goto)
            .key("Mod+Alt+G / F5")
            .params(r#"{"page"?: n, "pageBy"?: int (pages forward, negative back, from the caret's page), "bookmark"?: string (selects its text), "paragraph"?: n}; none opens Find and Replace on its Go To tab"#)
            .pure(),
        CommandSpec::new("edit.goBack", "Go Back", "Navigation", |s, _| {
            let p = s.go_back().ok_or_else(|| CmdError::Failed("no edits to go back to yet".into()))?;
            s.sel = Selection::caret(p);
            s.goal_x = None;
            sel_result(s)
        })
        .key("Shift+F5 / Mod+Alt+Z")
        .pure(),
        CommandSpec::new("edit.formatPainter", "Format Painter", "Home › Clipboard", painter)
            .params(r#"{"sticky"?: bool}"#)
            .pure()
            .state(|s| (json!(s.painter.is_some()), Value::Null)),
        // The editing modes the ribbon and the keys show pressed: Format Painter (sticky or once), Overtype and column
        // selection, as one query and one ribbon state value (docs/plans/engine/stage2.md G2).
        CommandSpec::new("edit.modes", "Editing Modes", "Editing", |s, _| Ok(modes(s))).pure().state(|s| (Value::Null, modes(s))),
        CommandSpec::new("edit.copyFormat", "Copy Formatting", "Home › Clipboard", |s, _| {
            painter_pick(s);
            sel_result(s)
        })
        .key("Mod+Shift+C")
        .pure(),
        CommandSpec::new("edit.pasteFormat", "Paste Formatting", "Home › Clipboard", paste_format).key("Mod+Shift+V"),
    ]
    .into_iter()
    .chain(paste_options::specs())
    .chain(shrink_move::specs())
    .collect()
}

fn copy(s: &mut Session, _: &Value) -> CmdResult {
    let whole = super::table::selected_table(s);
    copy_with(s, whole.as_ref())
}

/// Copy, `whole` being the table the selection covers whole, if it does.
fn copy_with(s: &mut Session, whole: Option<&Path>) -> CmdResult {
    let (a, b) = s.sel.ordered();
    // Whole table cells selected copy as a table, even empty ones (their selection has no
    // length): the whole table, or a table of just the selected rows or cells (#1744).
    let table = match (whole, s.cell_range()) {
        (Some(tp), _) => s.doc.copy_block(a.story, tp),
        (None, Some(r)) => s.doc.copy_table_cells(r.story, &r.table, r.rows, r.cols),
        (None, None) => None,
    };
    let f = match table {
        Some(f) => f,
        None if a == b => return Ok(json!({"text": ""})),
        None => s.doc.copy_range(&a, &b),
    };
    s.clipboard_text = f.clipboard_text();
    s.clip_history.push(&f, &s.clipboard_text);
    s.clipboard = Some(f);
    Ok(copy_result(s))
}

/// What Copy and Cut return: the clipboard's text, and the copy as HTML (equations as MathML,
/// #816) for the host to put on the system clipboard too, so other programs keep the formatting;
/// and for a copy of one equation alone, its MathML (#1297).
pub(crate) fn copy_result(s: &mut Session) -> Value {
    s.clipboard_html = match &s.clipboard {
        Some(f) => ew_formats::html::export_fragment(&f.to_document()),
        None => String::new(),
    };
    let mut r = json!({"text": s.clipboard_text});
    if !s.clipboard_html.is_empty() {
        r["html"] = json!(s.clipboard_html);
    }
    // A copy of one equation alone, as MathML for the clipboard formats equation editors read
    // ("MathML" on Windows, `public.mathml.presentation` on macOS; #1297). Word looks for them
    // before anything else when it pastes; a copy with text around the equation doesn't offer
    // them, so pasting it keeps the text.
    if let Some((linear, display)) = s.clipboard.as_ref().and_then(|f| f.sole_equation()) {
        r["mathml"] = json!(ew_formats::mathml::linear_to_mathml(linear, display));
    }
    r
}

fn cut(s: &mut Session, _: &Value) -> CmdResult {
    let whole = super::table::selected_table(s);
    let r = copy_with(s, whole.as_ref())?;
    // A whole table selected: Cut removes the table, as Delete Table does (#1744). With Track
    // Changes on, the cut below marks its text deleted (a tracked cut may become a move).
    if !s.doc.settings.track_changes
        && let Some(tp) = &whole
    {
        super::table::delete_table_at(s, tp)?;
        super::controls::restore_placeholder(s)?;
        return Ok(r);
    }
    // Whole rows or some cells: their text goes, the rows and cells stay, as in Word.
    if whole.is_none()
        && let Some(range) = s.cell_range().cloned()
    {
        super::table::clear_range_cells(s, &range)?;
        super::controls::restore_placeholder(s)?;
        return Ok(r);
    }
    // A tracked cut of a paragraph or sentence may become a move when pasted.
    if !super::moves::cut_tracked(s)? {
        delete_selection(s)?;
    }
    super::controls::restore_placeholder(s)?;
    Ok(r)
}

/// The AutoText entry the Spike collects into.
const SPIKE: &str = "Spike";

/// Ctrl+F3: cut the selection to the end of the Spike. The clipboard is left alone. The result also
/// carries the piece's text and HTML, so a host that keeps its own Spike (EasyWriter's, shared by
/// every draft) stores it there.
fn spike(s: &mut Session, _: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    // Column selection collapses the selection before the command runs.
    if a == b {
        return Err(CmdError::Disabled("nothing is selected".into()));
    }
    let piece = s.doc.copy_range(&a, &b);
    if piece.blocks.is_empty() {
        return Err(CmdError::Disabled(
            "this selection can't be collected".into(),
        ));
    }
    let text = piece.clipboard_text();
    let html = ew_formats::html::export_fragment(&piece.to_document());
    delete_selection(s)?;
    super::controls::restore_placeholder(s)?;
    s.building_blocks
        .entry(SPIKE.to_string())
        .or_default()
        .append_piece(piece, s.doc.id_source());
    let mut r = sel_result(s)?;
    r["text"] = json!(text);
    r["html"] = json!(html);
    Ok(r)
}

/// Ctrl+Shift+F3: insert everything the Spike collected, in order, and empty it.
fn insert_spike(s: &mut Session, _: &Value) -> CmdResult {
    let frag = s
        .building_blocks
        .get(SPIKE)
        .cloned()
        .ok_or_else(|| CmdError::Disabled("the Spike is empty".into()))?;
    super::paste::insert(s, frag)?;
    s.building_blocks.remove(SPIKE);
    sel_result(s)
}

/// Paste keeps the source formatting: our own copy while the system clipboard still holds it,
/// else another program's HTML or RTF (#687). The system clipboard's text has none, so it pastes
/// as Keep Text Only does.
fn paste(s: &mut Session, v: &Value) -> CmdResult {
    let start = paste_options::mark(s);
    match super::paste::paste_content(s, v)? {
        super::paste::Pasted::Fragment(frag) => {
            let kinds = paste_options::Kinds::of_fragment(&frag);
            super::paste::insert(s, frag)?;
            paste_options::record(s, start, v, "keepSource", kinds);
        }
        super::paste::Pasted::Text(text) => {
            super::paste::insert_text(s, &text)?;
            paste_options::record(s, start, v, "keepSource", paste_options::Kinds::PLAIN);
        }
    }
    sel_result(s)
}

/// Merge Formatting: the pasted text takes the destination's formatting, keeping its emphasis.
fn paste_merge(s: &mut Session, v: &Value) -> CmdResult {
    let start = paste_options::mark(s);
    let (mut frag, rich) = match super::paste::paste_content(s, v)? {
        super::paste::Pasted::Fragment(frag) => (frag, true),
        super::paste::Pasted::Text(text) => (Fragment::from_text(&text), false),
    };
    super::paste::merge_formatting(s, &mut frag);
    let kinds = if rich {
        paste_options::Kinds::of_fragment(&frag)
    } else {
        paste_options::Kinds::of_plain_fragment(&frag)
    };
    super::paste::insert(s, frag)?;
    paste_options::record(s, start, v, "merge", kinds);
    sel_result(s)
}

/// Most items the Clipboard pane keeps.
pub const CLIP_MAX_ITEMS: usize = 24;
/// A copy bigger than this (estimated) is not collected (it still reaches the clipboard).
const CLIP_ITEM_BYTES: usize = 4 << 20;
/// All collected items together stay under this; the oldest go first.
const CLIP_TOTAL_BYTES: usize = 24 << 20;
/// Characters of preview per item.
const CLIP_PREVIEW_CHARS: usize = 120;

/// One item collected by Copy or Cut.
#[derive(Clone, Debug)]
pub struct ClipItem {
    pub fragment: Fragment,
    /// Its plain text.
    pub text: String,
    /// Rough memory use.
    bytes: usize,
}

impl ClipItem {
    /// One line of the item's text for a list: whitespace runs become one space, objects drop out.
    pub fn preview(&self) -> String {
        let words = self
            .text
            .split(|c: char| c.is_whitespace() || c == ew_doc::para::OBJ)
            .filter(|w| !w.is_empty());
        let mut out = String::new();
        let mut n = 0;
        for w in words {
            if !out.is_empty() {
                out.push(' ');
                n += 1;
            }
            for c in w.chars() {
                if n >= CLIP_PREVIEW_CHARS {
                    out.push('…');
                    return out;
                }
                out.push(c);
                n += 1;
            }
        }
        out
    }
}

/// Items collected by Copy and Cut during the session, newest first: the Clipboard pane
/// (Home › Clipboard). At most [`CLIP_MAX_ITEMS`]; oversized copies are skipped.
#[derive(Clone, Debug, Default)]
pub struct ClipHistory {
    items: Vec<ClipItem>,
    /// The last paste, for Paste Options (paste_options.rs): kept here, with the session's other clipboard state.
    pub(crate) last: Option<paste_options::LastPaste>,
}

impl ClipHistory {
    pub fn items(&self) -> &[ClipItem] {
        &self.items
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn push(&mut self, f: &Fragment, text: &str) {
        // Text plus per-paragraph overhead; pictures are references into the document.
        let paras = text
            .matches('\n')
            .count()
            .saturating_add(f.blocks.len())
            .saturating_add(f.parts.len())
            .saturating_add(1);
        let bytes = text
            .len()
            .saturating_mul(2)
            .saturating_add(paras.saturating_mul(256));
        if bytes > CLIP_ITEM_BYTES || f.blocks.is_empty() {
            return;
        }
        // Copying the same thing again doesn't add a second item.
        if self
            .items
            .first()
            .is_some_and(|i| i.text == text && i.fragment == *f)
        {
            return;
        }
        self.items.insert(
            0,
            ClipItem {
                fragment: f.clone(),
                text: text.to_string(),
                bytes,
            },
        );
        self.items.truncate(CLIP_MAX_ITEMS);
        while self.items.len() > 1
            && self.items.iter().map(|i| i.bytes).sum::<usize>() > CLIP_TOTAL_BYTES
        {
            self.items.pop();
        }
    }

    /// The items for agents and the pane, newest first.
    fn describe(&self) -> Value {
        Value::Array(
            self.items
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    json!({
                        "index": i,
                        "preview": it.preview(),
                        "chars": it.text.chars().count(),
                        "objects": it.text.matches(ew_doc::para::OBJ).count(),
                    })
                })
                .collect(),
        )
    }
}

fn has_clips(s: &Session) -> Option<&'static str> {
    if s.clip_history.is_empty() {
        Some("the Clipboard pane is empty")
    } else {
        None
    }
}

fn clip_index(s: &Session, v: &Value) -> Result<usize, CmdError> {
    let i = p::u64(v, "index")
        .ok_or_else(|| CmdError::Params("`index` (number, 0 = newest) is required".into()))?;
    usize::try_from(i)
        .ok()
        .filter(|i| *i < s.clip_history.len())
        .ok_or_else(|| {
            CmdError::Params(format!(
                "no clipboard item {i} (there are {})",
                s.clip_history.len()
            ))
        })
}

/// Paste a collected item through the normal paste path. The clipboard itself stays as it was.
fn paste_clip(s: &mut Session, f: Fragment) -> CmdResult {
    let saved = s.clipboard.replace(f);
    let r = paste(s, &json!({}));
    s.clipboard = saved;
    r
}

fn paste_clip_item(s: &mut Session, v: &Value) -> CmdResult {
    let i = clip_index(s, v)?;
    let f = s
        .clip_history
        .items
        .get(i)
        .map(|x| x.fragment.clone())
        .ok_or_else(|| CmdError::Params("no such clipboard item".into()))?;
    paste_clip(s, f)
}

/// Every collected item, in the order they were copied (one undo step).
fn paste_all_clips(s: &mut Session, _: &Value) -> CmdResult {
    let all: Vec<Fragment> = s
        .clip_history
        .items
        .iter()
        .rev()
        .map(|x| x.fragment.clone())
        .collect();
    let mut r = sel_result(s)?;
    for f in all {
        r = paste_clip(s, f)?;
    }
    Ok(r)
}

fn paste_text(s: &mut Session, v: &Value) -> CmdResult {
    let text = match p::str(v, "text") {
        Some(t) => t.to_string(),
        None => s
            .clipboard
            .as_ref()
            .map(Fragment::plain_text)
            .unwrap_or_default(),
    };
    if text.is_empty() {
        return Err(CmdError::Failed("the clipboard is empty".into()));
    }
    let start = paste_options::mark(s);
    super::paste_text(s, &text.replace("\r\n", "\r").replace('\n', "\r"))?;
    paste_options::record(s, start, v, "text", paste_options::Kinds::PLAIN);
    sel_result(s)
}

/// One match: its range and, when asked for, the Replace with text filled in for it.
pub(crate) struct Found {
    pub a: Pos,
    pub b: Pos,
    pub rep: Option<String>,
}

/// A stretch of searched text: `len` bytes from `hay` are paragraph `para`'s bytes from `raw`.
/// A paragraph mark is a one-byte stretch at the paragraph's end (`mark`).
struct Seg {
    hay: usize,
    para: usize,
    raw: usize,
    len: usize,
    mark: bool,
}

/// All matches of the find state in the current story. Text marked deleted by
/// Track Changes is no longer part of the document, so the search reads each
/// paragraph without it: a match lies within one stretch of live text, and word
/// boundaries and anchors see the neighbouring live text, not the deleted text.
/// Otherwise Replace would find its own deleted text again.
pub(crate) fn search(s: &Session, story: StoryRef) -> Result<Vec<(Pos, Pos)>, CmdError> {
    search_in(s, story, None)
}

/// [`search`] in the paragraphs from `span`'s first to its last only (those a view shows), or in the whole story without one.
/// A pattern that can match a paragraph mark (`^p`) searches the whole story still: its match can start or end outside the
/// span while part of it shows, and Word highlights that part.
pub(crate) fn search_in(
    s: &Session,
    story: StoryRef,
    span: Option<(&Pos, &Pos)>,
) -> Result<Vec<(Pos, Pos)>, CmdError> {
    Ok(search_full(s, story, false, span)?
        .into_iter()
        .map(|f| (f.a, f.b))
        .collect())
}

/// Whether the find state's pattern can match a paragraph mark (`^p`): [`search_in`] then reads the whole story, whatever span
/// it is given.
pub(crate) fn spans_paras(f: &crate::session::FindState) -> bool {
    find_pattern::compile(&f.query, &find_opts(f)).is_ok_and(|c| c.spans_paras)
}

fn find_opts(f: &crate::session::FindState) -> find_pattern::Opts {
    find_pattern::Opts {
        match_case: f.match_case,
        whole_word: f.whole_word,
        prefix: f.match_prefix,
        suffix: f.match_suffix,
        ignore_punct: f.ignore_punct,
        ignore_space: f.ignore_space,
        wildcards: f.wildcards,
        regex: f.regex,
        literal: f.literal,
    }
}

/// [`search`], with the Replace with text of each match when `with_rep` (special codes, `^&`,
/// wildcard groups). A pattern that can match a paragraph mark (`^p`) reads runs of sibling
/// paragraphs as one text with a mark between them; otherwise each paragraph is read alone. `span`: as [`search_in`] takes it.
pub(crate) fn search_full(
    s: &Session,
    story: StoryRef,
    with_rep: bool,
    span: Option<(&Pos, &Pos)>,
) -> Result<Vec<Found>, CmdError> {
    use regex_automata::util::syntax;
    use regex_automata::{Input, meta};
    let f = &s.find;
    let formatted = !f.format.is_empty();
    if f.query.is_empty() {
        return Ok(if formatted {
            format_only(s, story, with_rep, span)
        } else {
            Vec::new()
        });
    }
    let opts = find_opts(f);
    let c = find_pattern::compile(&f.query, &opts).map_err(CmdError::Params)?;
    let re = meta::Regex::builder()
        .syntax(syntax::Config::new().case_insensitive(c.case_insensitive))
        .configure(meta::Config::new().nfa_size_limit(Some(1 << 20)))
        .build(&c.pattern)
        .map_err(|e| CmdError::Params(format!("bad pattern: {e}")))?;
    let pieces = with_rep.then(|| {
        let index = |name: &str| {
            re.group_info()
                .to_index(regex_automata::PatternID::ZERO, name)
        };
        find_pattern::resolve_names(find_pattern::parse_replace(&f.replace, &opts), &index)
    });
    let paths = match span {
        Some((a, b)) if a.story == story && !c.spans_paras => s.doc.paths_between(a, b),
        _ => s.doc.para_paths(story),
    };
    // Paragraphs read as one text: consecutive siblings when the pattern spans paragraphs.
    let mut chunks: Vec<std::ops::Range<usize>> = Vec::new();
    for i in 0..paths.len() {
        let joins = c.spans_paras
            && i > 0
            && paths
                .get(i - 1)
                .zip(paths.get(i))
                .is_some_and(|(x, y)| x.parent() == y.parent() && x.last() + 1 == y.last());
        match chunks.last_mut() {
            Some(r) if joins => r.end = i + 1,
            _ => chunks.push(i..i + 1),
        }
    }
    let mut out = Vec::new();
    let mut caps = re.create_captures();
    for chunk in chunks {
        let mut hay = String::new();
        let mut segs: Vec<Seg> = Vec::new();
        // Where the live text breaks (tracked-deleted text, or a paragraph edge when not spanning).
        let mut cuts: Vec<usize> = Vec::new();
        let last = chunk.end.saturating_sub(1);
        for i in chunk {
            let Some(p) = paths.get(i).and_then(|path| s.doc.para(story, path)) else {
                cuts.push(hay.len());
                continue;
            };
            let mut expect = 0;
            for (r, ch) in p.run_ranges() {
                let Some(t) = p.text.get(r.clone()).filter(|_| ch.del.is_none()) else {
                    continue;
                };
                if t.is_empty() {
                    continue;
                }
                if r.start != expect {
                    cuts.push(hay.len());
                }
                match segs.last_mut() {
                    Some(sg) if !sg.mark && sg.para == i && sg.raw + sg.len == r.start => {
                        sg.len += t.len()
                    }
                    _ => segs.push(Seg {
                        hay: hay.len(),
                        para: i,
                        raw: r.start,
                        len: t.len(),
                        mark: false,
                    }),
                }
                hay.push_str(t);
                expect = r.end;
            }
            if i < last {
                if expect != p.text.len() {
                    cuts.push(hay.len());
                }
                segs.push(Seg {
                    hay: hay.len(),
                    para: i,
                    raw: p.text.len(),
                    len: 1,
                    mark: true,
                });
                hay.push(if p.section.is_some() {
                    find_pattern::SECT_MARK
                } else {
                    find_pattern::PARA_MARK
                });
            }
        }
        let pos_of = |x: usize, end: bool| -> Option<Pos> {
            let k = segs.partition_point(|sg| {
                if end {
                    sg.hay + sg.len < x
                } else {
                    sg.hay + sg.len <= x
                }
            });
            let sg = segs.get(k)?;
            if (end && sg.hay >= x) || (!end && sg.hay > x) {
                return None;
            }
            if sg.mark && x > sg.hay {
                let path = paths.get(sg.para)?;
                return Some(Pos {
                    story,
                    path: path.with_last(path.last() + 1),
                    off: 0,
                });
            }
            Some(Pos {
                story,
                path: paths.get(sg.para)?.clone(),
                off: sg.raw + (x - sg.hay),
            })
        };
        cuts.push(hay.len());
        let mut from = 0;
        for cut in cuts {
            if cut <= from {
                continue;
            }
            let mut input = Input::new(&hay).range(from..cut);
            from = cut;
            loop {
                re.search_captures(&input, &mut caps);
                let Some(m) = caps.get_match() else { break };
                // Step past an empty match so the search moves on.
                let next = if m.is_empty() {
                    hay.get(m.end()..)
                        .and_then(|t| t.chars().next())
                        .map_or(m.end() + 1, |c| m.end() + c.len_utf8())
                } else {
                    m.end()
                };
                if next > input.end() {
                    break;
                }
                input.set_start(next);
                if m.is_empty() {
                    continue;
                }
                let (Some(a), Some(b)) = (pos_of(m.start(), false), pos_of(m.end(), true)) else {
                    continue;
                };
                if formatted && !find_format::range_meets(s, &a, &b) {
                    continue;
                }
                let rep = pieces.as_ref().map(|pc| {
                    let group = |n: usize| {
                        caps.get_group(n)
                            .and_then(|g| hay.get(g.range()))
                            .map(str::to_string)
                    };
                    find_pattern::expand(
                        pc,
                        hay.get(m.range()).unwrap_or(""),
                        &group,
                        &s.clipboard_text,
                    )
                });
                out.push(Found { a, b, rep });
                if out.len() >= 100_000 {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

/// [`search_full`] with a format and no Find what text: each stretch of text with the format ([`find_format::stretches`]), with the
/// Replace with text of each when `with_rep` (`^&` is the stretch's text).
fn format_only(
    s: &Session,
    story: StoryRef,
    with_rep: bool,
    span: Option<(&Pos, &Pos)>,
) -> Vec<Found> {
    let paths = match span {
        Some((a, b)) if a.story == story => s.doc.paths_between(a, b),
        _ => s.doc.para_paths(story),
    };
    let opts = find_opts(&s.find);
    let pieces = with_rep.then(|| {
        find_pattern::resolve_names(find_pattern::parse_replace(&s.find.replace, &opts), &|_| {
            None
        })
    });
    find_format::stretches(s, story, &paths)
        .into_iter()
        .map(|(a, b)| {
            let rep = pieces.as_ref().map(|pc| {
                let found = s.doc.copy_range(&a, &b).plain_text();
                find_pattern::expand(pc, &found, &|_| None, &s.clipboard_text)
            });
            Found { a, b, rep }
        })
        .collect()
}

fn read_opts(s: &mut Session, v: &Value) -> Result<(), CmdError> {
    // A new search changes what Reading Highlight marks.
    s.find.highlights = None;
    if let Some(d) = p::str(v, "direction") {
        s.find.direction = match d {
            "all" => FindDirection::All,
            "down" => FindDirection::Down,
            "up" => FindDirection::Up,
            other => {
                return Err(CmdError::Params(format!(
                    "`direction` is all, down or up, not `{other}`"
                )));
            }
        };
    }
    if let Some(t) = p::str(v, "text") {
        s.find.query = t.to_string();
    }
    if let Some(b) = p::bool(v, "matchCase") {
        s.find.match_case = b;
    }
    if let Some(b) = p::bool(v, "wholeWord") {
        s.find.whole_word = b;
    }
    if let Some(b) = p::bool(v, "regex") {
        s.find.regex = b;
    }
    if let Some(b) = p::bool(v, "wildcards") {
        s.find.wildcards = b;
    }
    if let Some(b) = p::bool(v, "special") {
        s.find.literal = !b;
    }
    if let Some(b) = p::bool(v, "matchPrefix") {
        s.find.match_prefix = b;
    }
    if let Some(b) = p::bool(v, "matchSuffix") {
        s.find.match_suffix = b;
    }
    if let Some(b) = p::bool(v, "ignorePunct") {
        s.find.ignore_punct = b;
    }
    if let Some(b) = p::bool(v, "ignoreSpace") {
        s.find.ignore_space = b;
    }
    if let Some(t) = p::str(v, "with") {
        s.find.replace = t.to_string();
    }
    Ok(())
}

fn find(s: &mut Session, v: &Value) -> CmdResult {
    read_opts(s, v)?;
    if p::str(v, "text").is_none() {
        // Word's Ctrl+F: the Navigation pane with its search box ready to type in (#712); the
        // Find and Replace dialog is Advanced Find.
        s.view.nav_pane = true;
        s.push_ui_request(json!({"focus": "navSearch"}));
        return Ok(json!({"count": s.find.results.len()}));
    }
    let story = s.sel.focus.story;
    s.find.results = search(s, story)?;
    // Select the first match after the caret.
    let caret = s.sel.focus.clone();
    let idx = s
        .find
        .results
        .iter()
        .position(|(a, _)| *a >= caret)
        .unwrap_or(0);
    s.find.current = idx;
    if let Some((a, b)) = s.find.results.get(idx).cloned() {
        s.sel = Selection {
            anchor: a,
            focus: b,
        };
    }
    // EasyWriter: the Navigation pane's Results tab shows each match in its words (`snippets`).
    let snippets = p::bool(v, "snippets") == Some(true);
    Ok(json!({
        "count": s.find.results.len(),
        "matches": s.find.results.iter().take(200).map(|(a, b)| {
            let mut m = json!({"start": pos_json(a), "end": pos_json(b)});
            if snippets && let Some(p) = s.doc.para_at(a) {
                m["snippet"] = snippet(&p.text, a.off, if b.path == a.path { b.off } else { p.text.len() });
            }
            m
        }).collect::<Vec<_>>(),
    }))
}

/// The words around a match at bytes `a..b` of `text`: {before, term, after}, about 40 characters each side.
fn snippet(text: &str, a: usize, b: usize) -> Value {
    let clean = |t: &str| t.replace('\u{FFFC}', "").replace(['\n', '\t'], " ");
    let at = |i: usize| {
        (0..=i.min(text.len()))
            .rev()
            .find(|j| text.is_char_boundary(*j))
            .unwrap_or(0)
    };
    let (a, b) = (at(a), at(b.max(a)));
    let from = text[..a].char_indices().rev().nth(39).map_or(0, |(i, _)| i);
    let to = text[b..]
        .char_indices()
        .nth(40)
        .map_or(text.len(), |(i, _)| b + i);
    json!({"before": clean(&text[from..a]), "term": clean(&text[a..b]), "after": clean(&text[b..to])})
}

/// `edit.findCount`: the find state's matches in the caret's story, and which of them the caret is on, without moving the caret
/// or the selection (`edit.find` selects the first match). A find bar refreshing its count while the user types runs this, so
/// nothing there moves the text out from under a keystroke or an input method.
fn find_count(s: &mut Session, v: &Value) -> CmdResult {
    read_opts(s, v)?;
    let story = s.sel.focus.story;
    let found = search(s, story)?;
    let count = found.len();
    let before = found.iter().filter(|(a, _)| a < &s.sel.focus).count();
    Ok(json!({"count": count, "index": if before >= count { 0 } else { before }}))
}

/// Find in the classic dialog: every match in the body or the selection, optionally highlighted while you read.
fn advanced_find(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "text").is_none() && v.get("highlight").is_none() {
        s.push_ui_request(json!({"open": "find"}));
        return Ok(json!({"count": s.find.results.len()}));
    }
    read_opts(s, v)?;
    if let Some(h) = p::bool(v, "highlight") {
        s.find.highlight = h;
        s.find.highlights = None;
    }
    // Find In (the body, the selection's ranges or a kind of story) selects every match, as Word does (cmd/multi.rs).
    super::multi::find_in(s, v)
}

/// Which command asked for the next match: Find Next follows the Search direction, Find Previous always searches back.
#[derive(Clone, Copy)]
enum Way {
    Next,
    Previous,
}

/// `edit.findNext` and `edit.findPrevious`: the search options, then the next match the way `way` and the direction say. Down and
/// Up stop at the story's end or start, unless `wrap` asks to go on from the other end this once.
fn find_step(s: &mut Session, v: &Value, way: Way) -> CmdResult {
    read_opts(s, v)?;
    let wrap = s.find.direction == FindDirection::All || p::bool(v, "wrap") == Some(true);
    let back = matches!(way, Way::Previous) || s.find.direction == FindDirection::Up;
    step(s, if back { Dir::Back } else { Dir::Forward }, wrap)
}

/// Which way a search goes from the selection.
#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Forward,
    Back,
}

/// The answer of a search that stopped at the story's end, or its start when it went `back`, as Word's Down and Up stop: with the
/// search, in Find and Replace's own fields, so the app can ask whether to go on from the other end, as Word asks.
fn at_end(s: &Session, n: usize, back: bool) -> Value {
    let f = &s.find;
    json!({
        "count": n,
        "wrapped": false,
        "atEnd": true,
        "back": back,
        "search": {
            "text": f.query,
            "direction": f.direction,
            "matchCase": f.match_case,
            "wholeWord": f.whole_word,
            "wildcards": f.wildcards,
            "matchPrefix": f.match_prefix,
            "matchSuffix": f.match_suffix,
            "ignorePunct": f.ignore_punct,
            "ignoreSpace": f.ignore_space,
        },
    })
}

/// Selects the next match from the selection the way `dir` says. Past the last one it goes on from the story's other end when
/// `wrap`, else it leaves the selection as it is and answers [`at_end`] (format.json "directions").
fn step(s: &mut Session, dir: Dir, wrap: bool) -> CmdResult {
    let story = s.sel.focus.story;
    s.find.results = search(s, story)?;
    let n = s.find.results.len();
    if n == 0 {
        return Err(CmdError::Failed("no matches".into()));
    }
    let (start, end) = s.sel.ordered();
    let next = match dir {
        Dir::Forward => s.find.results.iter().position(|(a, _)| *a >= end),
        Dir::Back => s.find.results.iter().rposition(|(_, b)| *b <= start),
    };
    let idx = match next {
        Some(idx) => idx,
        None if wrap => match dir {
            Dir::Forward => 0,
            Dir::Back => n - 1,
        },
        None => return Ok(at_end(s, n, dir == Dir::Back)),
    };
    s.find.current = idx;
    if let Some((a, b)) = s.find.results.get(idx).cloned() {
        s.sel = Selection {
            anchor: a,
            focus: b,
        };
    }
    Ok(json!({"index": idx, "count": n}))
}

/// Replace needs something to look for: the `text` given, the last search's (Find then Replace with just a `with`), or a format
/// to find. None is a call that would silently replace nothing (a misspelt `text`).
fn need_query(s: &Session, v: &Value) -> Result<(), CmdError> {
    if p::str(v, "text").is_none() && s.find.query.is_empty() && s.find.format.is_empty() {
        return Err(CmdError::Params("`text` (string) is required".into()));
    }
    Ok(())
}

/// Whether Replace keeps the found text and only formats it: an empty Replace with and a format to give, as Word does
/// (format.json "cat-empty-bold").
fn formats_only(s: &Session, with: &str) -> bool {
    with.is_empty() && !s.find.replace_format.is_empty()
}

fn replace(s: &mut Session, v: &Value) -> CmdResult {
    need_query(s, v)?;
    read_opts(s, v)?;
    let story = s.sel.focus.story;
    let results = search_full(s, story, true, None)?;
    let (a, b) = s.sel.ordered();
    let back = s.find.direction == FindDirection::Up;
    // Replace the current match if selected, then move to the next.
    if let Some(f) = results.into_iter().find(|f| f.a == a && f.b == b) {
        let with = f.rep.unwrap_or_default();
        let end = if formats_only(s, &with) {
            b
        } else {
            super::paste_text(s, &with)?;
            s.sel.focus.clone()
        };
        find_format::apply(s, &a, &end)?;
        // The next search starts past the replaced text, before it when searching up, so a replacement that still matches
        // (a format given to the found text) is not found again.
        s.sel = Selection::caret(if back { a } else { end });
    }
    let moved = step(
        s,
        if back { Dir::Back } else { Dir::Forward },
        s.find.direction == FindDirection::All,
    );
    let mut out = json!({"remaining": search(s, story)?.len()});
    if let Ok(moved) = moved
        && moved.get("atEnd").is_some()
    {
        for key in ["atEnd", "back", "search"] {
            out[key] = moved[key].clone();
        }
    }
    Ok(out)
}

/// Every match replaced, last first so earlier positions stay valid (one undo step). A `\r` in
/// the replacement (`^p`) splits the paragraph.
fn replace_all(s: &mut Session, v: &Value) -> CmdResult {
    need_query(s, v)?;
    read_opts(s, v)?;
    let story = s.sel.focus.story;
    let results = search_full(s, story, true, None)?;
    let n = results.len();
    super::controls::check_deletions(s, story, results.iter().map(|f| (&f.a, &f.b)))?;
    for Found { a, b, rep } in results.into_iter().rev() {
        let with = rep.unwrap_or_default();
        if formats_only(s, &with) {
            find_format::apply(s, &a, &b)?;
            continue;
        }
        if s.doc.settings.track_changes {
            // Same path as a single replace, so the change is a reviewable revision.
            s.sel = Selection {
                anchor: a.clone(),
                focus: b,
            };
            super::paste_text(s, &with)?;
            let end = s.sel.focus.clone();
            find_format::apply(s, &a, &end)?;
            continue;
        }
        // Replacing a symbol gives the new text the symbol's formatting, not its own font.
        let props = s
            .doc
            .para_at(&a)
            .map(|p| p.props_of_char(a.off).clone().without_symbol())
            .unwrap_or_default();
        let mut at = s.doc.delete_range(&a, &b)?;
        let start = at.clone();
        for (k, part) in with.split(['\r', '\u{2029}']).enumerate() {
            if k > 0 {
                at = s.doc.split_paragraph(&at)?;
            }
            if !part.is_empty() {
                at = s.doc.insert_text(&at, part, &props)?;
            }
        }
        // In the same undo step as the replacement, as the command is one.
        find_format::apply(s, &start, &at)?;
    }
    s.status = format!("All done. We made {n} replacements.");
    Ok(json!({"replaced": n}))
}

fn goto(s: &mut Session, v: &Value) -> CmdResult {
    // Relative pages, Go To's "+2" / "-1": from the page the caret is on.
    let by = v.get("pageBy").and_then(Value::as_i64);
    let rel = by.map(|by| {
        let here = s
            .layout()
            .caret_on(&s.sel.focus, s.page_hint)
            .map_or(0, |c| c.page) as i64;
        (here + 1).saturating_add(by).max(1) as u64
    });
    if let Some(pg) = rel.or_else(|| p::u64(v, "page")) {
        let l = s.layout();
        let idx = (pg.max(1) as usize - 1).min(l.pages.len().saturating_sub(1));
        let target = l.pages.get(idx).and_then(|page| {
            page.items.iter().find_map(|it| match it {
                ew_doc_layout::Placed::Lines {
                    story,
                    path,
                    para,
                    l0,
                    ..
                } if *story == StoryRef::Body => para.lines.get(*l0).and_then(|ln| {
                    Some(Pos {
                        story: *story,
                        path: page.ids.doc_path(*story, path)?,
                        off: ln.start,
                    })
                }),
                _ => None,
            })
        });
        if let Some(t) = target {
            s.sel = Selection::caret(t);
            s.page_hint = idx;
        }
        s.push_ui_request(json!({"scrollTo": "caret"}));
        return sel_result(s);
    }
    if let Some(name) = p::str(v, "bookmark") {
        // Word's built-in bookmark: the top of the document.
        if name == "_top" {
            s.sel = Selection::caret(Pos::body(0, 0));
            return sel_result(s);
        }
        // As in Word, the bookmark's text is selected (a caret for an empty bookmark).
        let (from, to) = super::insert::bookmark_range(&s.doc, name)
            .ok_or_else(|| CmdError::Failed(format!("no bookmark `{name}`")))?;
        s.sel = Selection {
            anchor: from,
            focus: to,
        };
        return sel_result(s);
    }
    if let Some(n) = p::u64(v, "paragraph") {
        let paths = s.doc.para_paths(StoryRef::Body);
        if let Some(path) = paths.get((n.max(1) - 1) as usize) {
            s.sel = Selection::caret(Pos {
                story: StoryRef::Body,
                path: path.clone(),
                off: 0,
            });
        }
        return sel_result(s);
    }
    s.push_ui_request(json!({"open": "goto"}));
    sel_result(s)
}

fn painter_pick(s: &mut Session) {
    let f = s.sel.ordered().0;
    // A symbol's own font isn't formatting to paint onto text.
    let chr = s
        .doc
        .para_at(&f)
        .map(|p| p.props_of_char(f.off).clone().without_symbol())
        .unwrap_or_default();
    let para = s
        .doc
        .para_at(&f)
        .map(|p| p.props.clone())
        .unwrap_or_default();
    s.painter = Some((chr, para, false));
}

fn modes(s: &Session) -> Value {
    json!({
        "painter": s.painter.is_some(),
        "painterSticky": s.painter.as_ref().is_some_and(|p| p.2),
        "overtype": s.prefs.overtype,
        "column": s.column_mode,
    })
}

fn painter(s: &mut Session, v: &Value) -> CmdResult {
    if s.painter.is_some() {
        s.painter = None;
        return Ok(json!({"active": false}));
    }
    painter_pick(s);
    if let Some((_, _, sticky)) = s.painter.as_mut() {
        *sticky = p::bool(v, "sticky").unwrap_or(false);
    }
    Ok(json!({"active": true}))
}

/// Apply the format painter's formatting to the selection.
fn paste_format(s: &mut Session, _: &Value) -> CmdResult {
    let Some((chr, para, sticky)) = s.painter.clone() else {
        return Err(CmdError::Failed("no formatting copied".into()));
    };
    let (a, b) = s.sel.ordered();
    if a == b {
        // No selection: apply paragraph formatting (and word formatting like Word).
        let f = s.sel.focus.clone();
        if let Some(pp) = s.doc.para_at(&f) {
            let (x, y) = pp.word_at(f.off);
            s.doc.format_range(
                &Pos {
                    off: x,
                    ..f.clone()
                },
                &Pos {
                    off: y,
                    ..f.clone()
                },
                &|c| {
                    *c = CharProps {
                        mention: c.mention,
                        ..chr.cleared().overlaid(&chr)
                    }
                },
            )?;
        }
        s.doc.format_paragraphs(&a, &b, &|p| *p = para.clone())?;
    } else {
        s.doc.format_range(&a, &b, &|c| {
            *c = CharProps {
                link: c.link.clone(),
                mention: c.mention,
                ..c.cleared().overlaid(&chr)
            }
        })?;
        // A drag takes the paragraph formatting too only when it spans a paragraph mark (index-editing.md, line 96).
        if a.path != b.path {
            s.doc.format_paragraphs(&a, &b, &|p| *p = para.clone())?;
        }
    }
    if !sticky {
        s.painter = None;
    }
    sel_result(s)
}
