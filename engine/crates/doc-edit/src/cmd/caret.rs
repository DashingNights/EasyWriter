//! Caret movement and selection.

use std::ops::Range;

use ew_doc::{Pos, StoryRef};
use ew_doc_layout::DocLayout;
use serde_json::Value;

use super::{parse_pos, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

const EXTEND: &str = r#"{"extend"?: bool}"#;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("caret.left", "Left", "Navigation", |s, v| lr(s, v, true)).key("Left").params(EXTEND).pure(),
        CommandSpec::new("caret.right", "Right", "Navigation", |s, v| lr(s, v, false)).key("Right").params(EXTEND).pure(),
        CommandSpec::new("caret.up", "Up", "Navigation", |s, v| vert(s, v, -1)).key("Up").params(EXTEND).pure(),
        CommandSpec::new("caret.down", "Down", "Navigation", |s, v| vert(s, v, 1)).key("Down").params(EXTEND).pure(),
        // In a right-to-left paragraph the word to the left is the next one. On macOS ⌘←/⌘→ go
        // to the line's start and end, as in Word for Mac and every Mac text field (#954).
        CommandSpec::new("caret.wordLeft", "Word Left", "Navigation", |s, v| mv(s, v, if rtl_para(s) { word_right } else { word_left }))
            .key(super::mac_or("Alt+Left", "Mod+Left / Alt+Left"))
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.wordRight", "Word Right", "Navigation", |s, v| mv(s, v, if rtl_para(s) { word_left } else { word_right }))
            .key(super::mac_or("Alt+Right", "Mod+Right / Alt+Right"))
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.home", "Line Start", "Navigation", |s, v| line(s, v, true))
            .key(super::mac_or("Home / Mod+Left", "Home"))
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.end", "Line End", "Navigation", |s, v| line(s, v, false))
            .key(super::mac_or("End / Mod+Right", "End"))
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.paraUp", "Paragraph Up", "Navigation", |s, v| mv(s, v, para_up)).key("Mod+Up / Alt+Up").params(EXTEND).pure(),
        CommandSpec::new("caret.paraDown", "Paragraph Down", "Navigation", |s, v| mv(s, v, para_down))
            .key("Mod+Down / Alt+Down")
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.docStart", "Document Start", "Navigation", |s, v| mv(s, v, |s, _| s.doc.start_of(s.sel.focus.story)))
            .key("Mod+Home")
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.docEnd", "Document End", "Navigation", |s, v| mv(s, v, |s, _| s.doc.end_of(s.sel.focus.story)))
            .key("Mod+End")
            .params(EXTEND)
            .pure(),
        CommandSpec::new("caret.pageUp", "Page Up", "Navigation", |s, v| page(s, v, -1)).key("PageUp").params(EXTEND).pure(),
        CommandSpec::new("caret.pageDown", "Page Down", "Navigation", |s, v| page(s, v, 1)).key("PageDown").params(EXTEND).pure(),
        CommandSpec::new("caret.set", "Set Caret", "Navigation", set)
            .params(r#"{"pos": Pos, "extend"?: bool} | {"page": n, "x": pt, "y": pt, "top"?: pt, "bottom"?: pt, "extend"?: bool} (with top and bottom, a line that band cuts gives way to the next whole line in)"#)
            .pure(),
        CommandSpec::new("caret.nextStory", "Next Text Area", "Navigation", next_story)
            .params(r#"{"back"?: bool}"#)
            .pure(),
        CommandSpec::new("select.all", "Select All", "Home › Editing › Select", select_all).key("Mod+A").pure(),
        CommandSpec::new("select.range", "Select Range", "Navigation", select_range).params(r#"{"anchor": Pos, "focus": Pos}"#).pure(),
        CommandSpec::new("select.word", "Select Word", "Navigation", select_word).pure(),
        CommandSpec::new("select.sentence", "Select Sentence", "Navigation", select_sentence).pure(),
        CommandSpec::new("select.paragraph", "Select Paragraph", "Navigation", select_paragraph).pure(),
        CommandSpec::new("select.dragUnit", "Extend Selection by Units", "Navigation", drag_unit)
            .params(r#"{"unit": "word|sentence|line|paragraph|document", "start": Pos, "end": Pos, "pos": Pos, "fromWord"?: bool (a plain drag from `start` under "automatically select entire word": by characters in the word it began in, by whole words once it leaves it)}"#)
            .pure(),
        CommandSpec::new("select.line", "Select Line", "Navigation", select_line).params(r#"{"pos"?: Pos}"#).pure(),
        CommandSpec::new("select.text", "Select Text", "Navigation", select_text).params(r#"{"text": string, "occurrence"?: n}"#).pure(),
        CommandSpec::new("select.collapse", "Collapse Selection", "Navigation", |s, v| {
            let to_end = p::bool(v, "end").unwrap_or(false);
            let (a, b) = s.sel.ordered();
            s.sel = Selection::caret(if to_end { b } else { a });
            sel_result(s)
        })
        .key("Escape")
        .pure(),
    ]
}

fn extend(v: &Value) -> bool {
    p::bool(v, "extend").unwrap_or(false)
}

fn apply(s: &mut Session, to: Pos, ext: bool) {
    if ext {
        s.sel.focus = to;
    } else {
        s.sel = Selection::caret(to);
    }
    s.pending = None;
}

fn mv(s: &mut Session, v: &Value, f: fn(&mut Session, &Pos) -> Pos) -> CmdResult {
    let ext = extend(v);
    s.goal_x = None;
    let from = s.sel.focus.clone();
    let to = f(s, &from);
    apply(s, to, ext);
    sel_result(s)
}

/// Does the caret's paragraph read right to left?
fn rtl_para(s: &Session) -> bool {
    s.doc
        .para_at(&s.sel.focus)
        .is_some_and(|p| s.doc.styles.resolve_para(&p.props).bidi)
}

/// Is the caret's paragraph bidirectional (right to left, or with right-to-left text)? Arrow keys
/// move visually there.
fn bidi_para(s: &Session) -> bool {
    s.doc
        .para_at(&s.sel.focus)
        .is_some_and(|p| ew_doc::bidi::has_rtl(&p.text) || s.doc.styles.resolve_para(&p.props).bidi)
}

/// Left/Right: with a selection and no Shift, collapse to its edge.
fn lr(s: &mut Session, v: &Value, is_left: bool) -> CmdResult {
    if !extend(v) && !s.sel.is_collapsed() {
        let (a, b) = s.sel.ordered();
        // The left edge of a selection in right-to-left text is its logical end.
        let to_start = is_left != rtl_para(s);
        s.sel = Selection::caret(if to_start { a } else { b });
        s.goal_x = None;
        return sel_result(s);
    }
    if bidi_para(s) {
        return visual_lr(s, v, is_left);
    }
    mv(s, v, if is_left { left } else { right })
}

/// Left/Right in bidirectional text: one caret position to the left or right on the screen.
/// Past the line's visual end the caret goes to the neighbouring line in reading order (the
/// previous line when moving toward the paragraph's start edge).
fn visual_lr(s: &mut Session, v: &Value, is_left: bool) -> CmdResult {
    let ext = extend(v);
    s.goal_x = None;
    let from = s.sel.focus.clone();
    let l = s.layout();
    let to = match l.visual_step(&from, is_left, s.page_hint) {
        Some(ew_doc_layout::VisualStep::Moved(p)) => p,
        Some(ew_doc_layout::VisualStep::Edge {
            start,
            stop,
            last_line,
            rtl,
        }) => {
            let at = |off| Pos {
                off,
                ..from.clone()
            };
            if is_left != rtl {
                match s.doc.para_at(&from) {
                    Some(para) if start > 0 => at(para.prev_boundary(start)),
                    _ => left(s, &at(0)),
                }
            } else if !last_line {
                at(stop)
            } else {
                let len = s.doc.para_at(&from).map_or(stop, |p| p.len());
                right(s, &at(len))
            }
        }
        None if is_left => left(s, &from),
        None => right(s, &from),
    };
    apply(s, to, ext);
    sel_result(s)
}

/// The paragraph after `p`'s (before it when `back`) that the view shows, stepping over table rows it leaves out.
fn shown_para(s: &Session, p: &Pos, back: bool) -> Option<ew_doc::Path> {
    let all = s.doc.para_paths(p.story);
    let i = all.binary_search(&p.path).ok()?;
    let shown = |q: &&ew_doc::Path| !s.in_hidden_row(p.story, q);
    let (before, from) = all.split_at(i);
    if back {
        before.iter().rev().find(shown).cloned()
    } else {
        from.iter().skip(1).find(shown).cloned()
    }
}

fn left(s: &mut Session, p: &Pos) -> Pos {
    if let Some(para) = s.doc.para_at(p)
        && p.off > 0
    {
        return Pos {
            off: para.prev_boundary(p.off),
            ..p.clone()
        };
    }
    match shown_para(s, p, true) {
        Some(q) => {
            let off = s.doc.para(p.story, &q).map(|x| x.len()).unwrap_or(0);
            Pos {
                story: p.story,
                path: q,
                off,
            }
        }
        None => p.clone(),
    }
}

fn right(s: &mut Session, p: &Pos) -> Pos {
    if let Some(para) = s.doc.para_at(p)
        && p.off < para.len()
    {
        return Pos {
            off: para.next_boundary(p.off),
            ..p.clone()
        };
    }
    match shown_para(s, p, false) {
        Some(q) => Pos {
            story: p.story,
            path: q,
            off: 0,
        },
        None => p.clone(),
    }
}

fn word_left(s: &mut Session, p: &Pos) -> Pos {
    match s.doc.para_at(p) {
        Some(para) if p.off > 0 => Pos {
            off: para.word_start(p.off),
            ..p.clone()
        },
        _ => left(s, p),
    }
}

fn word_right(s: &mut Session, p: &Pos) -> Pos {
    match s.doc.para_at(p) {
        Some(para) if p.off < para.len() => Pos {
            off: para.word_end(p.off),
            ..p.clone()
        },
        _ => right(s, p),
    }
}

fn para_up(s: &mut Session, p: &Pos) -> Pos {
    if p.off > 0 {
        return Pos {
            off: 0,
            ..p.clone()
        };
    }
    match shown_para(s, p, true) {
        Some(q) => Pos {
            story: p.story,
            path: q,
            off: 0,
        },
        None => p.clone(),
    }
}

fn para_down(s: &mut Session, p: &Pos) -> Pos {
    match shown_para(s, p, false) {
        Some(q) => Pos {
            story: p.story,
            path: q,
            off: 0,
        },
        None => {
            let off = s.doc.para_at(p).map(|x| x.len()).unwrap_or(0);
            Pos { off, ..p.clone() }
        }
    }
}

fn vert(s: &mut Session, v: &Value, dir: i32) -> CmdResult {
    let ext = extend(v);
    let l = s.layout();
    let from = s.sel.focus.clone();
    let to = match l.vertical(&from, s.goal_x, dir, s.page_hint) {
        Some((p, gx)) => {
            s.goal_x = Some(gx);
            p
        }
        None => {
            // Top/bottom of the story: go to its start/end.
            if dir < 0 {
                s.doc.start_of(from.story)
            } else {
                s.doc.end_of(from.story)
            }
        }
    };
    if let Some(c) = l.caret_on(&to, s.page_hint) {
        s.page_hint = c.page;
    }
    let gx = s.goal_x;
    apply(s, to, ext);
    s.goal_x = gx;
    sel_result(s)
}

fn line(s: &mut Session, v: &Value, home: bool) -> CmdResult {
    let ext = extend(v);
    let l = s.layout();
    let from = s.sel.focus.clone();
    let to = match l.line_bounds(&from, s.page_hint) {
        Some((a, b)) => {
            if home {
                a
            } else {
                b
            }
        }
        None => from,
    };
    s.goal_x = None;
    apply(s, to, ext);
    sel_result(s)
}

fn page(s: &mut Session, v: &Value, dir: i32) -> CmdResult {
    let ext = extend(v);
    let l = s.layout();
    let from = s.sel.focus.clone();
    let Some(c) = l.caret_on(&from, s.page_hint) else {
        return sel_result(s);
    };
    let np = if dir < 0 {
        c.page.saturating_sub(1)
    } else {
        (c.page + 1).min(l.pages.len().saturating_sub(1))
    };
    let to = l.hit(np, c.x, c.top + 1.0, from.story).unwrap_or(from);
    s.page_hint = np;
    apply(s, to, ext);
    sel_result(s)
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let ext = extend(v);
    let to = if let Some(pv) = v.get("pos") {
        parse_pos(pv).ok_or_else(|| CmdError::Params("bad `pos`".into()))?
    } else if let (Some(pg), Some(x), Some(y)) = (p::u64(v, "page"), p::f32(v, "x"), p::f32(v, "y"))
    {
        let story = super::story_param(s, v);
        let l = s.layout();
        let page = pg as usize;
        s.page_hint = page;
        let hit = l
            .hit(page, x, y, story)
            .ok_or_else(|| CmdError::Params("no text on that page".into()))?;
        match (p::f32(v, "top"), p::f32(v, "bottom")) {
            (Some(top), Some(bottom)) => whole_line(&l, hit, page, x, top..bottom),
            _ => hit,
        }
    } else {
        return Err(CmdError::Params("`pos` or `page`/`x`/`y` required".into()));
    };
    let to = s.doc.clamp(&to);
    s.goal_x = None;
    apply(s, to, ext);
    sel_result(s)
}

/// `pos` on page `page`, or when the band `seen` (page points from the top) cuts its line, the line next in at goal x `x`: the
/// one below when the band's top cuts it, the one above when its bottom does. A band shorter than a line keeps `pos`.
fn whole_line(l: &DocLayout, pos: Pos, page: usize, x: f32, seen: Range<f32>) -> Pos {
    let Some(c) = l.caret_on(&pos, page).filter(|c| c.page == page) else {
        return pos;
    };
    let dir = if c.top < seen.start {
        1
    } else if c.top + c.height > seen.end {
        -1
    } else {
        return pos;
    };
    match l.vertical(&pos, Some(x), dir, page) {
        Some((next, _)) => next,
        None => pos,
    }
}

/// Word's Next Object and Previous Object (Alt+Down, Alt+Up): the caret to the start of the next text area on the pages, or with
/// `back` the previous one, wrapping round. From a story that is none of them (a header, a note) it goes to the first or the last.
fn next_story(s: &mut Session, v: &Value) -> CmdResult {
    let back = p::bool(v, "back").unwrap_or(false);
    let areas = text_areas(s);
    let to = match areas.iter().position(|story| *story == s.sel.focus.story) {
        Some(at) if areas.len() > 1 => {
            let step = if back { areas.len() - 1 } else { 1 };
            Some(areas[(at + step) % areas.len()])
        }
        Some(_) => None,
        None if back => areas.last().copied(),
        None => areas.first().copied(),
    }
    .ok_or_else(|| CmdError::Disabled("There is no other text area.".into()))?;
    let start = s.doc.start_of(to);
    s.goal_x = None;
    apply(s, start, false);
    sel_result(s)
}

/// The body and the text boxes laid out in the pages' text, each once, in the order of its first line: by page, then from the
/// top, then from the left. A text box in a header or a footer is drawn with it, outside the page's items, so it is none.
fn text_areas(s: &mut Session) -> Vec<StoryRef> {
    let l = s.layout();
    let mut firsts: Vec<(usize, f32, f32, StoryRef)> = Vec::new();
    for (page, items) in l.pages.iter().map(|p| &p.items).enumerate() {
        for item in items {
            let ew_doc_layout::Placed::Lines { story, x, y, .. } = item else {
                continue;
            };
            let area = match story {
                StoryRef::Body => true,
                StoryRef::Part(id) => s
                    .doc
                    .parts
                    .get(id)
                    .is_some_and(|part| part.kind == ew_doc::PartKind::TextBox),
            };
            if area && !firsts.iter().any(|first| first.3 == *story) {
                firsts.push((page, *y, *x, *story));
            }
        }
    }
    firsts.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
    });
    firsts.into_iter().map(|first| first.3).collect()
}

fn select_all(s: &mut Session, v: &Value) -> CmdResult {
    if s.selects_whole_story() {
        s.column = None;
        s.column_mode = false;
        return sel_result(s);
    }
    if !p::bool(v, "whole").unwrap_or(false)
        && let Some(r) = super::table::grow_select_all(s)
    {
        return r;
    }
    let st = s.sel.focus.story;
    s.sel = Selection {
        anchor: s.doc.start_of(st),
        focus: s.doc.end_of(st),
    };
    s.column = None;
    s.column_mode = false;
    sel_result(s)
}

fn select_range(s: &mut Session, v: &Value) -> CmdResult {
    let a = v
        .get("anchor")
        .and_then(parse_pos)
        .ok_or_else(|| CmdError::Params("bad `anchor`".into()))?;
    let b = v
        .get("focus")
        .and_then(parse_pos)
        .ok_or_else(|| CmdError::Params("bad `focus`".into()))?;
    s.sel = Selection {
        anchor: s.doc.clamp(&a),
        focus: s.doc.clamp(&b),
    };
    sel_result(s)
}

/// A unit a selection grows by: what a double-click (word), Ctrl/⌘+click (sentence) or
/// triple-click (paragraph) selects, and what dragging after it extends by. A click in the
/// selection bar (the left margin) selects a line; triple-click there the whole document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Word,
    Sentence,
    Line,
    Paragraph,
    Document,
}

impl Unit {
    pub fn parse(s: &str) -> Option<Unit> {
        match s {
            "word" => Some(Unit::Word),
            "sentence" => Some(Unit::Sentence),
            "line" => Some(Unit::Line),
            "paragraph" => Some(Unit::Paragraph),
            "document" => Some(Unit::Document),
            _ => None,
        }
    }
}

/// The word, sentence, line, paragraph or story around `at`, as (start, end). A paragraph
/// includes its mark (it ends at the start of the next paragraph in the same container, when
/// there is one), and so does its last line.
pub fn unit_range(s: &mut Session, at: &Pos, unit: Unit) -> (Pos, Pos) {
    let Some(p) = s.doc.para_at(at) else {
        return (at.clone(), at.clone());
    };
    let len = p.len();
    let mark_end = |s: &Session| match s.doc.next_para(at.story, &at.path) {
        Some(q) if q.parent() == at.path.parent() => Pos {
            story: at.story,
            path: q,
            off: 0,
        },
        _ => Pos {
            off: len,
            ..at.clone()
        },
    };
    let (a, b) = match unit {
        Unit::Word => p.word_at(at.off),
        Unit::Sentence => p.sentence_at(at.off),
        Unit::Paragraph => {
            return (
                Pos {
                    off: 0,
                    ..at.clone()
                },
                mark_end(s),
            );
        }
        Unit::Document => return (s.doc.start_of(at.story), s.doc.end_of(at.story)),
        Unit::Line => {
            let hint = s.page_hint;
            return match s.layout().line_span(at, hint) {
                Some((a, _, true)) => (a, mark_end(s)),
                Some((a, b, false)) => (a, b),
                None => (at.clone(), at.clone()),
            };
        }
    };
    (
        Pos {
            off: a,
            ..at.clone()
        },
        Pos {
            off: b,
            ..at.clone()
        },
    )
}

fn select_unit(s: &mut Session, unit: Unit) -> CmdResult {
    let f = s.sel.focus.clone();
    if s.doc.para_at(&f).is_some() {
        let (a, b) = unit_range(s, &f, unit);
        s.sel = Selection {
            anchor: a,
            focus: b,
        };
    }
    sel_result(s)
}

fn select_word(s: &mut Session, _: &Value) -> CmdResult {
    select_unit(s, Unit::Word)
}

fn select_sentence(s: &mut Session, _: &Value) -> CmdResult {
    select_unit(s, Unit::Sentence)
}

/// A triple-click (`cell: true`) on the last paragraph of a table cell selects the cell (Word
/// takes its end mark too, which shades it), so its borders then move on their own
/// (`table.resizeDrag`). Without `cell` (the ribbon's Select Paragraph) only the paragraph is selected.
fn select_paragraph(s: &mut Session, v: &Value) -> CmdResult {
    let r = select_unit(s, Unit::Paragraph);
    if v.get("cell").and_then(Value::as_bool) != Some(true) {
        return r;
    }
    let (a, b) = (s.sel.anchor.clone(), s.sel.focus.clone());
    let n = a.path.0.len();
    if a.story == b.story
        && a.path.0.len() == b.path.0.len()
        && let Some(tp) = a.path.0.get(..n.saturating_sub(3))
        && !tp.is_empty()
        && a.path.0.get(..n.saturating_sub(1)) == b.path.0.get(..n.saturating_sub(1))
        && let (Some(&row), Some(&cell)) = (
            a.path.0.get(n.saturating_sub(3)),
            a.path.0.get(n.saturating_sub(2)),
        )
    {
        let tp = ew_doc::Path(tp.to_vec());
        let (row, cell) = (row as usize, cell as usize);
        let last = s
            .doc
            .table(a.story, &tp)
            .and_then(|t| t.rows.get(row)?.cells.get(cell))
            .map(|c| c.blocks.len().saturating_sub(1));
        let only = last.is_some_and(|l| a.path.0.last().is_some_and(|&i| i as usize == l));
        let grid = s
            .doc
            .table(a.story, &tp)
            .map(|t| super::table::grid_cols(t, row, cell));
        if let (true, Some(cols)) = (only, grid) {
            return super::table::select_range(s, a.story, &tp, (row, row), cols);
        }
    }
    r
}

/// A click in the selection bar (#856): the whole line at `pos` (default: the caret's), its
/// trailing spaces and, on a paragraph's last line, the paragraph mark.
fn select_line(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(pos) = v.get("pos").and_then(parse_pos) {
        s.sel = Selection::caret(s.doc.clamp(&pos));
    }
    select_unit(s, Unit::Line)
}

/// Drag after a double-click (words), triple-click (paragraphs) or Ctrl/⌘+click (sentences):
/// the selection keeps the unit first selected (`start`..`end`) and grows by whole units to
/// the one under `pos`. Dragging forward anchors at the unit's start; dragging back before it
/// anchors at its end, as in Word.
fn drag_unit(s: &mut Session, v: &Value) -> CmdResult {
    let unit = p::str(v, "unit").and_then(Unit::parse).ok_or_else(|| {
        CmdError::Params("`unit` must be word, sentence, line, paragraph or document".into())
    })?;
    let get = |k: &str| {
        v.get(k)
            .and_then(parse_pos)
            .ok_or_else(|| CmdError::Params(format!("bad `{k}`")))
    };
    let (at, start, end) = (
        s.doc.clamp(&get("pos")?),
        s.doc.clamp(&get("start")?),
        s.doc.clamp(&get("end")?),
    );
    let (mut start, mut end) = if start <= end {
        (start, end)
    } else {
        (end, start)
    };
    // Only within one story (the pointer over another story keeps the selection).
    if at.story != start.story || end.story != start.story {
        return sel_result(s);
    }
    let (us, ue) = unit_range(s, &at, unit);
    // Word's "When selecting, automatically select entire word" (Options > Advanced): a drag goes by characters while it stays
    // in the word it began in, and once it leaves that word takes it whole, and every word it reaches.
    let (mut plain, press) = (false, start.clone());
    if p::bool(v, "fromWord") == Some(true) {
        let (ws, we) = unit_range(s, &start, Unit::Word);
        plain = at >= ws && at <= we;
        (start, end) = (ws, we);
    }
    s.sel = if plain {
        Selection {
            anchor: press,
            focus: at,
        }
    } else if unit == Unit::Document {
        Selection {
            anchor: us,
            focus: ue,
        }
    } else if at >= start {
        Selection {
            focus: ue.max(end.clone()),
            anchor: start,
        }
    } else {
        Selection {
            focus: us.min(start),
            anchor: end,
        }
    };
    s.goal_x = None;
    s.pending = None;
    sel_result(s)
}

/// Select the n-th occurrence of `text` in the body (agents: "select the word X").
fn select_text(s: &mut Session, v: &Value) -> CmdResult {
    let needle = p::req_str(v, "text")?;
    let n = p::u64(v, "occurrence").unwrap_or(1).max(1) as usize;
    if needle.is_empty() {
        return Err(CmdError::Params("`text` is empty".into()));
    }
    let mut count = 0;
    let story = super::story_param(s, v);
    for path in s.doc.para_paths(story) {
        let Some(p) = s.doc.para(story, &path) else {
            continue;
        };
        for (i, _) in p.text.match_indices(needle) {
            count += 1;
            if count == n {
                s.sel = Selection {
                    anchor: Pos {
                        story,
                        path: path.clone(),
                        off: i,
                    },
                    focus: Pos {
                        story,
                        path: path.clone(),
                        off: i + needle.len(),
                    },
                };
                return sel_result(s);
            }
        }
    }
    let _ = StoryRef::Body;
    Err(CmdError::Failed(format!("`{needle}` not found")))
}

/// Commands that were registered with the tools' (cmd/tools/specs.rs) and belong to this file's area: the Stage 2.0
/// scaffold moved them (docs/plans/engine/stage2.md) so each file has one owner. cmd.rs registers them where they were.
pub fn more_specs() -> Vec<CommandSpec> {
    use serde_json::json;

    vec![
        CommandSpec::new(
            "select.similar",
            "Select Text with Similar Formatting",
            "Home › Editing › Select",
            select_similar,
        )
        .pure(),
        CommandSpec::new(
            "select.extend",
            "Extend Selection",
            "Editing › Selection",
            |s, _| {
                // F8 grows the selection: word → sentence → paragraph → document.
                let (a, b) = s.sel.ordered();
                let para_len = s.doc.para_at(&a).map(|x| x.len()).unwrap_or(0);
                let id = if a == b {
                    "select.word"
                } else if a.path == b.path && (a.off > 0 || b.off < para_len) {
                    if s.doc.para_at(&a).map(|x| x.sentence_at(a.off)) == Some((a.off, b.off)) {
                        "select.paragraph"
                    } else {
                        "select.sentence"
                    }
                } else {
                    "select.all"
                };
                let params = if id == "select.all" {
                    json!({"whole": true})
                } else {
                    json!({})
                };
                s.run(id, &params)
            },
        )
        .key("F8")
        .pure(),
    ]
}

/// Select Text with Similar Formatting: every stretch of the story in the formatting at the selection's start, each a range of
/// a multiple selection (cmd/multi.rs), as in Word. A stretch is the runs in that formatting next to each other in a paragraph.
fn select_similar(s: &mut Session, _: &Value) -> CmdResult {
    let f = s.sel.ordered().0;
    let target = s
        .doc
        .para_at(&f)
        .map(|p| p.props_of_char(f.off).clone())
        .unwrap_or_default();
    let mut found: Vec<Selection> = Vec::new();
    let mut count = 0;
    for path in s.doc.para_paths(f.story) {
        let Some(p) = s.doc.para(f.story, &path) else {
            continue;
        };
        let at = |off| Pos {
            story: f.story,
            path: path.clone(),
            off,
        };
        for (r, _) in p
            .run_ranges()
            .filter(|(r, c)| **c == target && !r.is_empty())
        {
            count += 1;
            match found.last_mut() {
                Some(last) if last.focus == at(r.start) => last.focus = at(r.end),
                _ => found.push(Selection {
                    anchor: at(r.start),
                    focus: at(r.end),
                }),
            }
        }
    }
    let ranges = found.len();
    if ranges > 0 {
        super::multi::set(s, found);
    }
    Ok(serde_json::json!({"runs": count, "ranges": ranges}))
}

#[cfg(test)]
mod tests {
    use ew_doc::{Document, Pos, StoryRef};
    use serde_json::{Value, json};

    use crate::{CmdError, Session};

    /// A text box with `text` at the start of body paragraph `block`; its story's id.
    fn text_box(s: &mut Session, block: usize, text: &str) -> u32 {
        s.run("caret.set", &json!({"pos": {"block": block, "off": 0}}))
            .expect("the caret goes into the paragraph");
        let made = s
            .run("insert.textBox", &json!({"text": text}))
            .expect("a text box");
        made["story"]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .expect("the text box's story")
    }

    fn step(s: &mut Session, args: Value) -> Pos {
        s.run("caret.nextStory", &args)
            .expect("a text area to go to");
        assert!(s.sel.is_collapsed(), "a caret, not a selection");
        s.sel.focus.clone()
    }

    #[test]
    fn next_story_steps_through_the_body_and_its_text_boxes_in_page_order_and_wraps() {
        let mut s = Session::new(Document::from_text("One.\nTwo.\nThree."));
        let first = text_box(&mut s, 1, "first");
        let second = text_box(&mut s, 2, "second");
        s.run("caret.set", &json!({"pos": {"block": 0, "off": 2}}))
            .expect("the caret in the body");
        assert_eq!(step(&mut s, json!({})), box_start(first));
        assert_eq!(step(&mut s, json!({})), box_start(second));
        assert_eq!(
            step(&mut s, json!({})),
            Pos::body(0, 0),
            "back round to the body's start"
        );
        assert_eq!(step(&mut s, json!({"back": true})), box_start(second));
        assert_eq!(step(&mut s, json!({"back": true})), box_start(first));
        assert_eq!(step(&mut s, json!({"back": true})), Pos::body(0, 0));
    }

    /// The start of text box `id`'s story: its first paragraph, offset 0.
    fn box_start(id: u32) -> Pos {
        Pos::new(StoryRef::Part(id), ew_doc::Path::top(0), 0)
    }

    #[test]
    fn a_line_the_band_cuts_gives_way_to_the_next_whole_line_in() {
        let mut s = Session::new(Document::from_text("One.\nTwo.\nThree."));
        let l = s.layout();
        let two = l
            .caret_on(&Pos::body(1, 0), 0)
            .expect("line two is laid out");
        let at = |s: &mut Session, y: f32, band: Option<(f32, f32)>| {
            let mut args = json!({"page": 0, "x": two.x, "y": y});
            if let Some((top, bottom)) = band {
                args["top"] = json!(top);
                args["bottom"] = json!(bottom);
            }
            s.run("caret.set", &args).expect("a point on the page");
            s.sel.focus.path.last()
        };
        let inside = two.top + two.height / 2.0;
        assert_eq!(
            at(&mut s, inside, None),
            1,
            "no band: the line under the point"
        );
        assert_eq!(
            at(&mut s, inside, Some((inside - 1.0, 1000.0))),
            2,
            "the band's top cuts line two: the line below"
        );
        assert_eq!(
            at(&mut s, inside, Some((0.0, inside + 1.0))),
            0,
            "the band's bottom cuts line two: the line above"
        );
        assert_eq!(
            at(
                &mut s,
                inside,
                Some((two.top - 1.0, two.top + two.height + 1.0))
            ),
            1,
            "line two whole in the band"
        );
    }

    #[test]
    fn with_no_text_box_the_caret_stays_and_the_command_says_why() {
        let mut s = Session::new(Document::from_text("Only the body."));
        s.run("caret.set", &json!({"pos": {"block": 0, "off": 5}}))
            .expect("the caret in the body");
        for args in [json!({}), json!({"back": true})] {
            assert_eq!(
                s.run("caret.nextStory", &args),
                Err(CmdError::Disabled("There is no other text area.".into()))
            );
            assert_eq!(s.sel.focus, Pos::body(0, 5), "the caret stays");
        }
    }
}
