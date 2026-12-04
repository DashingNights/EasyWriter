//! Outline view and the Outlining tab: outline levels (Heading 1–9 or body text), promote and
//! demote, moving paragraphs with what is under them, expand and collapse, Show Level, Show First
//! Line Only, Show Text Formatting. What's collapsed and shown is view state ([`OutlineState`]),
//! never saved in the document; level changes and moves are ordinary undoable edits.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ew_doc::{Block, Document, Pos, StoryRef};
use ew_doc_layout::ViewMode;
use ew_doc_layout::outline::{self as ol, BODY, OutlineView};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// What Outline view shows (part of [`crate::ViewState`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OutlineState {
    /// Collapsed headings: body block index and a hash of the heading's text, so they are found
    /// again after edits move them (see [`after_command`]).
    pub collapsed: Vec<(usize, u64)>,
    /// Show Level: 1–9, or 0 for all levels.
    pub show_level: u8,
    /// Show First Line Only (body text).
    pub first_line_only: bool,
    /// Show Text Formatting turned off.
    pub hide_formatting: bool,
    /// EasyWriter (stage2.md G19): headings the reader folded or opened in the page views, by the heading paragraph's stable
    /// id: true collapsed, false expanded (one collapsed by default). Never saved; Collapsed by default is the saved form.
    pub folds: std::collections::BTreeMap<u32, bool>,
}

impl OutlineState {
    /// What the layout needs.
    pub fn view(&self) -> OutlineView {
        OutlineView {
            collapsed: self.collapsed.iter().map(|(i, _)| *i).collect(),
            show_level: self.show_level,
            first_line_only: self.first_line_only,
            plain: self.hide_formatting,
            expanded: BTreeSet::new(),
        }
    }

    /// The page views' folds as the layout takes them ([`OutlineView::collapsed`] and [`OutlineView::expanded`] by body
    /// block index), or `None` while the reader has folded or opened nothing. Walks the body only then.
    pub fn fold_view(&self, doc: &Document) -> Option<OutlineView> {
        if self.folds.is_empty() {
            return None;
        }
        let mut v = OutlineView::default();
        for (i, b) in doc.body.iter().enumerate() {
            if let Block::Para(p) = &**b
                && let Some(&c) = self.folds.get(&p.id.0)
            {
                if c {
                    v.collapsed.insert(i)
                } else {
                    v.expanded.insert(i)
                };
            }
        }
        Some(v)
    }
}

fn in_outline(s: &Session) -> Option<&'static str> {
    (s.view.mode != ViewMode::Outline).then_some("only in Outline view")
}

/// Runs another command as part of this one: it adds no undo checkpoint of its own, so one
/// outline command is one undo step.
fn run_joined(s: &mut Session, id: &str) -> CmdResult {
    s.join_next_undo();
    s.run(id, &json!({}))
}

const LEVEL: &str = r#"{"level": 1-9 | "body"}"#;
const BLOCK: &str = r#"{"block"?: body paragraph index (default: the selection)}"#;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("outline.promoteToHeading1", "Promote to Heading 1", "Outlining › Outline Tools", |s, _| set_levels(s, Some(1))),
        CommandSpec::new("outline.promote", "Promote", "Outlining › Outline Tools", |s, _| run_joined(s, "para.promote")),
        CommandSpec::new("outline.demote", "Demote", "Outlining › Outline Tools", |s, _| run_joined(s, "para.demote")),
        CommandSpec::new("outline.demoteToBody", "Demote to Body Text", "Outlining › Outline Tools", |s, _| set_levels(s, None)),
        CommandSpec::new("outline.level", "Outline Level", "Outlining › Outline Tools", |s, v| {
            let level = match v.get("level") {
                Some(Value::String(b)) if b.eq_ignore_ascii_case("body") => None,
                Some(x) => match x.as_u64() {
                    Some(n @ 1..=9) => Some(n as u8),
                    _ => return Err(CmdError::Params(format!("`level` must be 1–9 or \"body\": {LEVEL}"))),
                },
                None => return Err(CmdError::Params(format!("`level` is required: {LEVEL}"))),
            };
            set_levels(s, level)
        })
        .params(LEVEL)
        // The caret paragraph's level, 1-9, or 10 for body text; null outside the body text.
        .state(|s| (Value::Null, caret_level(s).map_or(Value::Null, |l| json!(l)))),
        CommandSpec::new("outline.moveUp", "Move Up", "Outlining › Outline Tools", |s, _| run_joined(s, "para.moveUp")),
        CommandSpec::new("outline.moveDown", "Move Down", "Outlining › Outline Tools", |s, _| run_joined(s, "para.moveDown")),
        CommandSpec::new("outline.expand", "Expand", "Outlining › Outline Tools", |s, v| expand(s, v, false))
            .key("Alt+Shift+=")
            .params(BLOCK)
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.collapse", "Collapse", "Outlining › Outline Tools", |s, v| collapse(s, v, false))
            .key("Alt+Shift+-")
            .params(BLOCK)
            .when(in_outline)
            .pure(),
        // Double-clicking a heading's symbol: all of it collapsed, or all of it expanded.
        CommandSpec::new("outline.toggle", "Expand or Collapse Heading", "Outlining › Outline Tools", |s, v| {
            let collapsed = targets(s, v).first().is_some_and(|h| s.view.outline.collapsed.iter().any(|(i, _)| i == h));
            if collapsed { expand(s, v, true) } else { collapse(s, v, true) }
        })
        .params(BLOCK)
        .when(in_outline)
        .pure(),
        // Clicking a symbol: the paragraph and everything under it.
        CommandSpec::new("outline.selectSubtree", "Select Heading and Content", "Outlining › Outline Tools", select_subtree)
            .params(BLOCK)
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel", "Show Level", "Outlining › Outline Tools", |s, v| {
            let level = match v.get("level") {
                Some(Value::String(a)) if a.eq_ignore_ascii_case("all") => 0,
                Some(x) => match x.as_u64() {
                    Some(n @ 1..=9) => n as u8,
                    _ => return Err(CmdError::Params(r#"`level` must be 1–9 or "all""#.into())),
                },
                None => return Err(CmdError::Params(r#"`level` is required: 1–9 or "all""#.into())),
            };
            show_level(s, level)
        })
        .params(r#"{"level": 1-9 | "all"}"#)
        .state(|s| (Value::Null, json!(s.view.outline.show_level)))
        .when(in_outline)
        .pure(),
        CommandSpec::new("outline.showLevel1", "Show Level 1", "Outlining › Outline Tools", |s, _| show_level(s, 1))
            .key("Alt+Shift+1")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel2", "Show Level 2", "Outlining › Outline Tools", |s, _| show_level(s, 2))
            .key("Alt+Shift+2")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel3", "Show Level 3", "Outlining › Outline Tools", |s, _| show_level(s, 3))
            .key("Alt+Shift+3")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel4", "Show Level 4", "Outlining › Outline Tools", |s, _| show_level(s, 4))
            .key("Alt+Shift+4")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel5", "Show Level 5", "Outlining › Outline Tools", |s, _| show_level(s, 5))
            .key("Alt+Shift+5")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel6", "Show Level 6", "Outlining › Outline Tools", |s, _| show_level(s, 6))
            .key("Alt+Shift+6")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel7", "Show Level 7", "Outlining › Outline Tools", |s, _| show_level(s, 7))
            .key("Alt+Shift+7")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel8", "Show Level 8", "Outlining › Outline Tools", |s, _| show_level(s, 8))
            .key("Alt+Shift+8")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showLevel9", "Show Level 9", "Outlining › Outline Tools", |s, _| show_level(s, 9))
            .key("Alt+Shift+9")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.showAll", "Show All Levels", "Outlining › Outline Tools", |s, _| show_level(s, 0))
            .key("Alt+Shift+A")
            .when(in_outline)
            .pure(),
        CommandSpec::new("outline.firstLineOnly", "Show First Line Only", "Outlining › Outline Tools", |s, v| {
            s.view.outline.first_line_only = p::bool(v, "value").unwrap_or(!s.view.outline.first_line_only);
            Ok(json!({"value": s.view.outline.first_line_only}))
        })
        .key(super::non_mac("Alt+Shift+L"))
        .params(r#"{"value"?: bool}"#)
        .state(|s| (json!(s.view.outline.first_line_only), Value::Null))
        .when(in_outline)
        .pure(),
        CommandSpec::new("outline.showFormatting", "Show Text Formatting", "Outlining › Outline Tools", |s, v| {
            let on = p::bool(v, "value").unwrap_or(s.view.outline.hide_formatting);
            s.view.outline.hide_formatting = !on;
            Ok(json!({"value": on}))
        })
        .params(r#"{"value"?: bool}"#)
        .state(|s| (json!(!s.view.outline.hide_formatting), Value::Null))
        .when(in_outline)
        .pure(),
        CommandSpec::new("outline.close", "Close Outline View", "Outlining › Close", |s, _| s.run("view.printLayout", &json!({})))
            .when(in_outline)
            .pure(),
        // Home › Paragraph › Line and Page Breaks › Collapsed by default (w15:collapsed) on the selected paragraphs: Word opens
        // the heading collapsed. The layout folds nothing yet (stage2.md G19); the property is kept and saved.
        CommandSpec::new("outline.collapsedByDefault", "Collapsed by Default", "Home › Paragraph", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!caret_collapsed(s));
            s.join_next_undo();
            s.run("para.set", &json!({"props": {"collapsed": on}}))
        })
        .params(r#"{"value"?: bool (omit to toggle)}"#)
        .state(|s| (json!(caret_collapsed(s)), Value::Null)),
        CommandSpec::new("outline.state", "Outline State", "Outlining", |s, _| {
            let levels = ol::levels(&s.doc);
            let hidden = ol::hidden(&levels, &s.view.outline.view());
            let shown: Vec<usize> = hidden.iter().enumerate().filter(|(_, h)| !**h).map(|(i, _)| i).collect();
            Ok(json!({
                "levels": levels,
                "shown": shown,
                "collapsed": s.view.outline.view().collapsed,
                "showLevel": s.view.outline.show_level,
                "firstLineOnly": s.view.outline.first_line_only,
                "showFormatting": !s.view.outline.hide_formatting,
            }))
        })
        .pure(),
        // EasyWriter (stage2.md G19): collapsible headings in the page views. View state, as in Word: the triangle beside a
        // heading, the right-click menu's Expand or Collapse Heading and the Navigation pane fold what is under a heading.
        CommandSpec::new("heading.collapse", "Expand or Collapse Heading", "Navigation", heading_collapse)
            .params(r#"{"op"?: "toggle|collapse|expand|collapseAll|expandAll" (default toggle), "block"?: body paragraph index, "id"?: the heading paragraph's stable id (default: the heading at or above the caret)} → {"folded": [stable ids of the folded headings]}"#)
            .pure(),
        // The body's headings for the Navigation pane and the triangles, in document order.
        CommandSpec::new("nav.headings", "Headings", "Navigation", nav_headings)
            .params(r#"{"folded"?: bool (only the folded headings, cheaply)} → [{"id": stable id, "block": index, "level": 1-9, "text", "pos", "folded": bool (what is under it is hidden), "byDefault": bool (collapsed by default), "children": bool}]"#)
            .state(|s| (Value::Null, headings(s)))
            .pure(),
    ]
}

/// Whether the caret's paragraph is collapsed by default.
fn caret_collapsed(s: &Session) -> bool {
    s.doc
        .para_at(&s.sel.focus)
        .is_some_and(|p| p.props.collapsed == Some(true))
}

/// The outline level of the paragraph that holds the caret (1-9, or [`BODY`]), when it is in the body text.
fn caret_level(s: &Session) -> Option<u8> {
    let f = &s.sel.focus;
    (f.story == StoryRef::Body)
        .then(|| s.doc.para_at(f).map(|p| ol::para_level(&s.doc, p)))
        .flatten()
}

/// The top-level body blocks the selection touches (none outside the body text or in a table).
fn selected_blocks(s: &Session) -> Option<(usize, usize)> {
    let (a, b) = s.sel.ordered();
    if a.story != StoryRef::Body || b.story != StoryRef::Body {
        return None;
    }
    let i0 = *a.path.0.first()? as usize;
    let mut i1 = *b.path.0.first()? as usize;
    // A selection ending at the very start of a paragraph doesn't touch it.
    if i1 > i0 && b.off == 0 && b.path.0.len() == 1 {
        i1 -= 1;
    }
    Some((i0, i1))
}

/// The headings a command acts on: `block` when given, else the selected headings, else the
/// heading the caret is under.
fn targets(s: &Session, v: &Value) -> Vec<usize> {
    let levels = ol::levels(&s.doc);
    let heading = |i: usize| levels.get(i).is_some_and(|l| *l < BODY);
    if let Some(b) = v.get("block").and_then(Value::as_u64) {
        let b = usize::try_from(b).unwrap_or(usize::MAX);
        return if heading(b) { vec![b] } else { Vec::new() };
    }
    let Some((i0, i1)) = selected_blocks(s) else {
        return Vec::new();
    };
    let sel: Vec<usize> = (i0..=i1.min(levels.len().saturating_sub(1)))
        .filter(|i| heading(*i))
        .collect();
    if !sel.is_empty() {
        return sel;
    }
    (0..=i0.min(levels.len().saturating_sub(1)))
        .rev()
        .find(|i| heading(*i))
        .into_iter()
        .collect()
}

fn text_hash(doc: &Document, i: usize) -> Option<u64> {
    let Some(Block::Para(p)) = doc.body.get(i).map(|b| &**b) else {
        return None;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.text.hash(&mut h);
    Some(h.finish())
}

fn set_collapsed(s: &mut Session, set: &BTreeSet<usize>) {
    s.view.outline.collapsed = set
        .iter()
        .filter_map(|i| text_hash(&s.doc, *i).map(|h| (*i, h)))
        .collect();
}

/// Show Level turned into collapsed headings, so single headings can then be expanded or
/// collapsed: the headings at the shown level with something under them are collapsed and every
/// level is shown.
fn settle_show_level(s: &mut Session) -> BTreeSet<usize> {
    let mut set = s.view.outline.view().collapsed;
    let n = s.view.outline.show_level;
    if (1..=9).contains(&n) {
        let levels = ol::levels(&s.doc);
        let hidden = ol::hidden(&levels, &s.view.outline.view());
        for (i, l) in levels.iter().enumerate() {
            if *l < BODY
                && *l <= n
                && !hidden.get(i).copied().unwrap_or(true)
                && ol::has_children(&levels, i)
            {
                // A heading whose next shown paragraph is deeper keeps that open.
                let deeper_shown = (i + 1..ol::subtree_end(&levels, i))
                    .any(|j| !hidden.get(j).copied().unwrap_or(true));
                if !deeper_shown {
                    set.insert(i);
                }
            }
        }
        s.view.outline.show_level = 0;
    }
    set
}

/// Expand: a collapsed heading opens (what was collapsed under it stays so); an open one shows
/// the shallowest collapsed level under it. `all`: the heading and everything under it opens.
fn expand(s: &mut Session, v: &Value, all: bool) -> CmdResult {
    let targets = targets(s, v);
    let mut set = settle_show_level(s);
    let levels = ol::levels(&s.doc);
    for h in targets {
        let end = ol::subtree_end(&levels, h);
        if all {
            set.retain(|i| *i < h || *i >= end);
            continue;
        }
        if set.remove(&h) {
            continue;
        }
        let hidden = ol::hidden(
            &levels,
            &OutlineView {
                collapsed: set.clone(),
                ..Default::default()
            },
        );
        let open: Vec<usize> = (h + 1..end)
            .filter(|j| set.contains(j) && !hidden.get(*j).copied().unwrap_or(true))
            .collect();
        if let Some(top) = open.iter().filter_map(|j| levels.get(*j)).min().copied() {
            for j in open {
                if levels.get(j) == Some(&top) {
                    set.remove(&j);
                }
            }
        }
    }
    set_collapsed(s, &set);
    sel_result(s)
}

/// Collapse: the deepest open level under a heading closes first; a heading with nothing open
/// under it closes itself. `all`: the heading closes at once.
fn collapse(s: &mut Session, v: &Value, all: bool) -> CmdResult {
    let targets = targets(s, v);
    let mut set = settle_show_level(s);
    let levels = ol::levels(&s.doc);
    for h in targets {
        if !ol::has_children(&levels, h) || set.contains(&h) {
            continue;
        }
        if all {
            set.insert(h);
            continue;
        }
        let hidden = ol::hidden(
            &levels,
            &OutlineView {
                collapsed: set.clone(),
                ..Default::default()
            },
        );
        let open: Vec<usize> = (h + 1..ol::subtree_end(&levels, h))
            .filter(|j| {
                levels.get(*j).is_some_and(|l| *l < BODY)
                    && ol::has_children(&levels, *j)
                    && !set.contains(j)
                    && !hidden.get(*j).copied().unwrap_or(true)
            })
            .collect();
        match open.iter().filter_map(|j| levels.get(*j)).max().copied() {
            Some(deepest) => {
                for j in open {
                    if levels.get(j) == Some(&deepest) {
                        set.insert(j);
                    }
                }
            }
            None => {
                set.insert(h);
            }
        }
    }
    set_collapsed(s, &set);
    sel_result(s)
}

fn show_level(s: &mut Session, level: u8) -> CmdResult {
    s.view.outline.show_level = level;
    s.view.outline.collapsed.clear();
    Ok(json!({"showLevel": level}))
}

/// The end of block `i` as a selection end: the end of its text, or for a table the start of what
/// follows it.
fn block_end(doc: &Document, i: usize) -> Pos {
    match doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => Pos::body(i, p.text.len()),
        _ => doc.clamp(&Pos::body(i.saturating_add(1), 0)),
    }
}

fn select_subtree(s: &mut Session, v: &Value) -> CmdResult {
    let levels = ol::levels(&s.doc);
    let start = match v.get("block").and_then(Value::as_u64) {
        Some(b) => usize::try_from(b).unwrap_or(usize::MAX),
        None => selected_blocks(s)
            .map(|(i, _)| i)
            .ok_or_else(|| CmdError::Failed("put the caret in the body text".into()))?,
    };
    if start >= levels.len() {
        return Err(CmdError::Params(
            "`block` is past the end of the document".into(),
        ));
    }
    let end = ol::subtree_end(&levels, start).max(start + 1);
    let anchor = s.doc.clamp(&Pos::body(start, 0));
    let focus = block_end(&s.doc, end - 1);
    s.sel = Selection { anchor, focus };
    s.goal_x = None;
    sel_result(s)
}

/// Apply Heading `level` (or body text, `None`) to the selected paragraphs.
fn set_levels(s: &mut Session, level: Option<u8>) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let paths = s.doc.paths_between(&a, &b);
    if paths.is_empty() {
        return Err(CmdError::Failed(
            "select paragraphs to change their level".into(),
        ));
    }
    for path in paths {
        super::para::set_heading(s, a.story, &path, level)?;
    }
    sel_result(s)
}

/// The headings hidden under collapsed headings in the selection, with their levels: promoting
/// or demoting a collapsed heading carries them along (Outline view only).
pub(crate) fn hidden_subheadings(s: &Session) -> Vec<(usize, u8)> {
    if s.view.mode != ViewMode::Outline || s.view.outline.collapsed.is_empty() {
        return Vec::new();
    }
    let Some((i0, i1)) = selected_blocks(s) else {
        return Vec::new();
    };
    let levels = ol::levels(&s.doc);
    let hidden = ol::hidden(&levels, &s.view.outline.view());
    let mut out = Vec::new();
    for &(h, _) in &s.view.outline.collapsed {
        if h < i0 || h > i1 {
            continue;
        }
        for j in h + 1..ol::subtree_end(&levels, h) {
            if let Some(&l) = levels.get(j).filter(|l| **l < BODY)
                && hidden.get(j).copied().unwrap_or(false)
                && !out.iter().any(|(k, _)| *k == j)
            {
                out.push((j, l));
            }
        }
    }
    out
}

/// Move Up / Move Down in Outline view: the selected paragraphs and what is hidden under them
/// pass the next shown paragraph and what is hidden under it. `None` when the selection isn't in
/// top-level body paragraphs (the ordinary move then applies).
pub(crate) fn move_shown(s: &mut Session, up: bool) -> Option<CmdResult> {
    if s.view.mode != ViewMode::Outline {
        return None;
    }
    let (a, b) = s.sel.ordered();
    if a.story != StoryRef::Body
        || b.story != StoryRef::Body
        || a.path.0.len() != 1
        || b.path.0.len() != 1
    {
        return None;
    }
    let (i0, i1) = selected_blocks(s)?;
    let levels = ol::levels(&s.doc);
    let hidden = ol::hidden(&levels, &s.view.outline.view());
    let is_hidden = |i: usize| hidden.get(i).copied().unwrap_or(false);
    let mut r1 = i1;
    while is_hidden(r1 + 1) {
        r1 += 1;
    }
    let len = s.doc.body.len();
    let (lo, hi, shift): (usize, usize, isize) = if up {
        let Some(v) = (0..i0).rev().find(|j| !is_hidden(*j)) else {
            return Some(Err(CmdError::Failed("already at the top".into())));
        };
        (v, r1, -((i0 - v) as isize))
    } else {
        let w = r1 + 1;
        if w >= len {
            return Some(Err(CmdError::Failed("already at the bottom".into())));
        }
        let mut e = w;
        while is_hidden(e + 1) {
            e += 1;
        }
        (i0, e, (e - r1) as isize)
    };
    let blocks = match s.doc.container_mut(StoryRef::Body, &a.path) {
        Ok(b) => b,
        Err(e) => return Some(Err(e.into())),
    };
    let Some(slice) = blocks.get_mut(lo..=hi) else {
        return Some(Err(CmdError::Failed("bad range".into())));
    };
    if slice
        .iter()
        .any(|b| b.as_para().is_some_and(|p| p.section.is_some()))
    {
        return Some(Err(CmdError::Failed(
            "paragraphs don't move across a section break".into(),
        )));
    }
    if up {
        slice.rotate_left(i0 - lo);
    } else {
        slice.rotate_right(hi - r1);
    }
    // The selection moves with the paragraphs; an end just past them stays just past them.
    let new_r1 = r1.saturating_add_signed(shift);
    let map = |p: &Pos| -> Pos {
        let i = p.path.last();
        if (i0..=r1).contains(&i) {
            Pos {
                path: p.path.with_last(i.saturating_add_signed(shift)),
                ..p.clone()
            }
        } else if new_r1 + 1 < len {
            Pos::body(new_r1 + 1, 0)
        } else {
            block_end(&s.doc, new_r1)
        }
    };
    let (anchor, focus) = (map(&s.sel.anchor), map(&s.sel.focus));
    s.sel = Selection {
        anchor: s.doc.clamp(&anchor),
        focus: s.doc.clamp(&focus),
    };
    s.goal_x = None;
    Some(sel_result(s))
}

/// Keeps collapsed headings collapsed after an edit: each one moves to the nearest heading with the
/// same text that is still free.
fn remap_collapsed_headings(s: &mut Session) {
    let hashes: Vec<Option<u64>> = (0..s.doc.body.len())
        .map(|i| text_hash(&s.doc, i))
        .collect();
    let levels = ol::levels(&s.doc);
    // The headings not yet taken, by text hash.
    let mut by_hash: HashMap<u64, BTreeSet<usize>> = HashMap::new();
    for (j, h) in hashes.iter().enumerate() {
        if let Some(h) = h
            && levels.get(j).is_some_and(|l| *l < BODY)
        {
            by_hash.entry(*h).or_default().insert(j);
        }
    }
    let mut used = BTreeSet::new();
    let mut out = Vec::new();
    for (i, h) in std::mem::take(&mut s.view.outline.collapsed) {
        let free = |j: usize, used: &BTreeSet<usize>| {
            levels.get(j).is_some_and(|l| *l < BODY) && !used.contains(&j)
        };
        let same = |j: usize| hashes.get(j).copied().flatten() == Some(h);
        let found = if free(i, &used) && same(i) {
            Some(i)
        } else {
            // The nearest free heading with the same text (the earlier one on a tie).
            let nearest = by_hash.get(&h).and_then(|set| {
                let below = set.range(..=i).next_back().copied();
                let above = set.range(i..).next().copied();
                match (below, above) {
                    (Some(b), Some(a)) => Some(if a.abs_diff(i) < b.abs_diff(i) { a } else { b }),
                    (b, a) => b.or(a),
                }
            });
            nearest.or_else(|| free(i, &used).then_some(i))
        };
        if let Some(j) = found {
            used.insert(j);
            if let Some(set) = hashes
                .get(j)
                .copied()
                .flatten()
                .and_then(|hj| by_hash.get_mut(&hj))
            {
                set.remove(&j);
            }
            out.push((j, hashes.get(j).copied().flatten().unwrap_or(h)));
        }
    }
    out.sort_unstable();
    s.view.outline.collapsed = out;
}

/// After every command: collapsed headings are found again where edits moved them (by their
/// text; one whose text changed in place stays collapsed), and in Outline view a caret the
/// outline doesn't show (in collapsed text, or past a body paragraph's first line) moves on to
/// the nearest place it does, in the direction it was going.
/// `changed` says whether the document changed (its revision moved); if not, nothing moved.
pub(crate) fn after_command(s: &mut Session, before: &Selection, changed: bool) {
    if changed && !s.view.outline.collapsed.is_empty() {
        remap_collapsed_headings(s);
    }
    // A move into text a folded heading hides (Find, Go To, a Navigation pane result) opens the headings over it, as Word does.
    if !changed
        && s.sel.focus != before.focus
        && s.view.mode != ViewMode::Outline
        && s.sel.focus.story == StoryRef::Body
    {
        reveal_folded(s);
    }
    if s.view.mode != ViewMode::Outline
        || !s.sel.is_collapsed()
        || s.sel.focus.story != StoryRef::Body
    {
        return;
    }
    if s.layout().caret(&s.sel.focus).is_some() {
        return;
    }
    let Some(&block) = s.sel.focus.path.0.first() else {
        return;
    };
    let block = block as usize;
    let levels = ol::levels(&s.doc);
    let hidden = ol::hidden(&levels, &s.view.outline.view());
    let layout = s.layout();
    let shown_para = |j: usize| {
        !hidden.get(j).copied().unwrap_or(true)
            && matches!(s.doc.body.get(j).map(|b| &**b), Some(Block::Para(_)))
    };
    let forward = before.focus <= s.sel.focus;
    let next = (block + 1..levels.len())
        .find(|j| shown_para(*j))
        .map(|j| Pos::body(j, 0));
    let prev = || {
        if shown_para(block) {
            return Some(Pos::body(block, 0));
        }
        // The end of the paragraph before, if it shows (not past a first line).
        let j = (0..block).rev().find(|j| shown_para(*j))?;
        let end = block_end(&s.doc, j);
        Some(if layout.caret(&end).is_some() {
            end
        } else {
            Pos::body(j, 0)
        })
    };
    let target = if forward {
        next.or_else(prev)
    } else {
        prev().or(next)
    };
    if let Some(t) = target {
        let t = s.doc.clamp(&t);
        s.sel = Selection::caret(t);
    }
}

// ---------- collapsible headings in the page views (stage2.md G19) ----------

/// The heading at body index `i`: its paragraph's stable id and whether it is collapsed by default.
fn heading_at(doc: &Document, i: usize) -> Option<(u32, bool)> {
    let Some(Block::Para(p)) = doc.body.get(i).map(|b| &**b) else {
        return None;
    };
    Some((p.id.0, ol::para_collapsed_by_default(doc, p)))
}

/// Whether heading `i` is folded now: the reader collapsed it, or it is collapsed by default and they did not open it.
fn folded_now(s: &Session, i: usize) -> bool {
    heading_at(&s.doc, i).is_some_and(|(id, d)| s.view.outline.folds.get(&id).copied().unwrap_or(d))
}

/// Folds (`on`) or opens heading `i`; a heading set as its default says is no longer recorded.
fn set_fold(s: &mut Session, i: usize, on: bool) {
    let Some((id, d)) = heading_at(&s.doc, i) else {
        return;
    };
    if on == d {
        s.view.outline.folds.remove(&id);
    } else {
        s.view.outline.folds.insert(id, on);
    }
}

fn heading_collapse(s: &mut Session, v: &Value) -> CmdResult {
    // The folds name headings by stable id, so a paragraph made since the last layout gets its id first.
    s.note_ids();
    let op = p::str(v, "op").unwrap_or("toggle");
    let levels = ol::levels(&s.doc);
    let heading = |i: usize| levels.get(i).is_some_and(|l| *l < BODY);
    let heads: Vec<usize> = match op {
        "collapseAll" | "expandAll" => (0..levels.len())
            .filter(|i| heading(*i) && ol::has_children(&levels, *i))
            .collect(),
        "toggle" | "collapse" | "expand" => {
            let by_id = p::u64(v, "id").map(|id| {
                s.doc
                    .body
                    .iter()
                    .position(|b| matches!(&**b, Block::Para(p) if u64::from(p.id.0) == id))
            });
            match by_id {
                Some(found) => found.filter(|i| heading(*i)).into_iter().collect(),
                None => targets(s, v).into_iter().take(1).collect(),
            }
        }
        other => {
            return Err(CmdError::Params(format!(
                "unknown `op` {other:?}: toggle, collapse, expand, collapseAll or expandAll"
            )));
        }
    };
    if heads.is_empty() && !op.ends_with("All") {
        return Err(CmdError::Disabled("no heading here".into()));
    }
    for &h in &heads {
        let on = match op {
            "collapse" | "collapseAll" => true,
            "expand" | "expandAll" => false,
            _ => !folded_now(s, h),
        };
        set_fold(s, h, on);
    }
    // A caret the fold hides goes to the end of the heading that hides it.
    if let Some(&b) = s
        .sel
        .focus
        .path
        .0
        .first()
        .filter(|_| s.sel.focus.story == StoryRef::Body)
    {
        let b = b as usize;
        if let Some(h) = heads
            .iter()
            .copied()
            .filter(|h| folded_now(s, *h) && *h < b && b < ol::subtree_end(&levels, *h))
            .min()
        {
            s.sel = Selection::caret(block_end(&s.doc, h));
        }
    }
    let folded: Vec<u32> = (0..levels.len())
        .filter(|i| heading(*i) && folded_now(s, *i))
        .filter_map(|i| heading_at(&s.doc, i).map(|h| h.0))
        .collect();
    Ok(json!({"folded": folded}))
}

fn nav_headings(s: &mut Session, v: &Value) -> CmdResult {
    s.note_ids();
    if p::bool(v, "folded") == Some(true) {
        return Ok(folded_headings(s));
    }
    Ok(headings(s))
}

/// Every heading of the body, in document order, as `nav.headings` lists them. Its state is the same list; a state reads the
/// session without `&mut`, so it leaves out the `note_ids` the command runs first (the host runs it after every command that
/// changed the document).
fn headings(s: &Session) -> Value {
    let levels = ol::levels(&s.doc);
    let mut out = Vec::new();
    for (i, l) in levels.iter().enumerate() {
        if *l >= BODY {
            continue;
        }
        let Some(Block::Para(p)) = s.doc.body.get(i).map(|b| &**b) else {
            continue;
        };
        let text: String = p
            .plain_text()
            .chars()
            .filter(|c| *c != '\u{FFFC}')
            .take(255)
            .collect();
        out.push(json!({
            "id": p.id.0, "block": i, "level": l, "text": text.trim(), "pos": super::pos_json(&Pos::body(i, 0)),
            "folded": folded_now(s, i), "byDefault": ol::para_collapsed_by_default(&s.doc, p), "children": ol::has_children(&levels, i),
        }));
    }
    Value::Array(out)
}

/// `nav.headings {folded: true}`: only the folded headings, for the triangles after each edit. It reads each block's own flag and
/// resolves the outline level of the few that may fold, so it stays cheap on a long document.
fn folded_headings(s: &Session) -> Value {
    let by_style = ol::collapsed_styles(&s.doc);
    let mut out = Vec::new();
    for (i, b) in s.doc.body.iter().enumerate() {
        let Block::Para(p) = &**b else { continue };
        let by_default = ol::collapsed_by_default(p, &by_style);
        if !s
            .view
            .outline
            .folds
            .get(&p.id.0)
            .copied()
            .unwrap_or(by_default)
        {
            continue;
        }
        let level = ol::para_level(&s.doc, p);
        if level < BODY {
            out.push(json!({"id": p.id.0, "block": i, "level": level, "pos": super::pos_json(&Pos::body(i, 0)), "folded": true, "byDefault": by_default}));
        }
    }
    Value::Array(out)
}

/// Opens the folded headings over the caret's block, when one hides it. Cheap while nothing folds; else it walks back through
/// the blocks before the caret's to the headings over it, as the layout folds them (doc-layout's outline::folded), and never
/// lays out: a session that skips layout (an assistant's quiet one) moves its caret between edits, and a layout here laid the
/// whole document out each time (engine-session-release: the open draft's key waited 8.7 s at p95 on the Word fixture).
fn reveal_folded(s: &mut Session) {
    let may_fold = s.view.outline.folds.values().any(|c| *c) || {
        let by_style = ol::collapsed_styles(&s.doc);
        s.doc
            .body
            .iter()
            .any(|b| matches!(&**b, Block::Para(p) if ol::collapsed_by_default(p, &by_style)))
    };
    let Some(&b) = s.sel.focus.path.0.first() else {
        return;
    };
    // The paragraph that ends a section shows under a fold, so its section keeps its pages (outline::folded).
    if !may_fold
        || matches!(s.doc.body.get(b as usize).map(|x| &**x), Some(Block::Para(p)) if p.section.is_some())
    {
        return;
    }
    let level = |s: &Session, j: usize| match s.doc.body.get(j).map(|x| &**x) {
        Some(Block::Para(p)) => ol::para_level(&s.doc, p),
        _ => BODY,
    };
    let mut cur = level(s, b as usize);
    for j in (0..b as usize).rev() {
        let l = level(s, j);
        if l < cur {
            if folded_now(s, j) {
                set_fold(s, j, false);
            }
            cur = l;
            if cur <= 1 {
                break;
            }
        }
    }
}
