//! What the editing rules do for a level paragraph, one whose style is in `Settings.level_styles` (a slide's text): its style is
//! its outline level and its numbering is its bullet. A document lists no level styles, so nothing here runs in one.

use ew_doc::edit::Fragment;
use ew_doc::numbering::{Level as ListLevel, ListKind, levels_for};
use ew_doc::props::NumRef;
use ew_doc::section::NumFormat;
use ew_doc::{Document, Paragraph, Pos};
use serde_json::Value;

use super::paste::each_para;
use crate::{CmdError, Session, p};

/// Which way a level step moves a paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LevelStep {
    Deeper,
    Shallower,
}

/// Whether `p` is a level paragraph of `doc`.
pub(crate) fn is_level(doc: &Document, p: &Paragraph) -> bool {
    doc.settings.level_of(p.props.style.as_deref()).is_some()
}

/// Moves each selected level paragraph one level style along, held at the first and the last; one numbered directly to a list
/// takes that level of its list, held to the levels the list has. False when no selected paragraph is a level paragraph, and
/// then nothing changed.
pub(crate) fn step(s: &mut Session, way: LevelStep) -> Result<bool, CmdError> {
    let story = s.sel.ordered().0.story;
    let Some(last) = s.doc.settings.level_styles.len().checked_sub(1) else {
        return Ok(false);
    };
    let mut moves = Vec::new();
    for path in crate::cmd::selected_paths(s) {
        let Some(p) = s.doc.para(story, &path) else {
            continue;
        };
        let Some(k) = s.doc.settings.level_of(p.props.style.as_deref()) else {
            continue;
        };
        let to = match way {
            LevelStep::Deeper => (k + 1).min(last),
            LevelStep::Shallower => k.saturating_sub(1),
        };
        let numbering = p.props.numbering.filter(|n| n.num != 0).map(|n| {
            let levels = s
                .doc
                .numbering
                .abstract_of(n.num)
                .map_or(1, |a| a.levels.len());
            NumRef {
                num: n.num,
                level: u8::try_from(to.min(levels.saturating_sub(1))).unwrap_or(n.level),
            }
        });
        moves.push((path, s.doc.settings.level_styles[to].clone(), numbering));
    }
    if moves.is_empty() {
        return Ok(false);
    }
    for (path, style, numbering) in moves {
        let p = s.doc.para_mut(story, &path)?;
        p.props.style = Some(style);
        if numbering.is_some() {
            p.props.numbering = numbering;
        }
        p.touch();
    }
    Ok(true)
}

/// Whether level paragraph `p` shows a label: it holds text and its numbering, its own or its style's, names a list level that
/// draws something.
pub(crate) fn shows_label(doc: &Document, p: &Paragraph) -> bool {
    !p.text.is_empty()
        && p.props
            .numbering
            .or_else(|| doc.styles.resolve_para(&p.props).numbering)
            .is_some_and(|n| n.num != 0 && doc.numbering.shows_label(n.num, n.level))
}

/// Set Numbering Value (`start`) or Restart at 1 (None) at `f` when it is in a level paragraph: a new instance of the list its
/// numbering names, its own or its level style's, numbers it and each paragraph after it while that one goes on counting from
/// the one before it (`Document::continues_number`, read before anything is written). False when `f` is in no level
/// paragraph, and then nothing changed.
pub(crate) fn restart(s: &mut Session, f: &Pos, start: Option<u32>) -> Result<bool, CmdError> {
    let Some(p) = s.doc.para_at(f).filter(|p| is_level(&s.doc, p)) else {
        return Ok(false);
    };
    let n = p
        .props
        .numbering
        .or_else(|| s.doc.styles.resolve_para(&p.props).numbering)
        .filter(|n| n.num != 0)
        .ok_or_else(|| CmdError::Failed("not in a numbered list".into()))?;
    let paths: Vec<ew_doc::Path> = s
        .doc
        .para_paths(f.story)
        .into_iter()
        .filter(|q| *q >= f.path)
        .collect();
    let mut run = vec![f.path.clone()];
    for pair in paths.windows(2) {
        let goes_on = match (s.doc.para(f.story, &pair[0]), s.doc.para(f.story, &pair[1])) {
            (Some(a), Some(b)) => s.doc.continues_number(a, b),
            _ => false,
        };
        if !goes_on {
            break;
        }
        run.push(pair[1].clone());
    }
    let new = s
        .doc
        .numbering_mut()
        .restart(n.num)
        .ok_or_else(|| CmdError::Failed("bad list".into()))?;
    if let Some(start) = start
        && let Some(num) = s.doc.numbering_mut().nums.iter_mut().find(|x| x.id == new)
    {
        num.start_overrides = vec![(n.level, start)];
    }
    for path in run {
        let p = s.doc.para_mut(f.story, &path)?;
        p.props.numbering = Some(NumRef {
            num: new,
            level: n.level,
        });
        p.touch();
    }
    Ok(true)
}

/// Where Set Numbering Value acts among level paragraphs: the first selected one that shows a number. None when no selected
/// paragraph is a level paragraph that shows one.
pub(crate) fn first_numbered(s: &Session) -> Option<Pos> {
    let story = s.sel.ordered().0.story;
    crate::cmd::selected_paths(s)
        .into_iter()
        .find(|path| {
            s.doc
                .para(story, path)
                .is_some_and(|para| is_level(&s.doc, para) && s.doc.numbered(para).is_some())
        })
        .map(|path| Pos {
            story,
            path,
            off: 0,
        })
}

/// The mark a list button puts on a paragraph: Bullets' or Numbering's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Bullet,
    Number,
}

impl Mark {
    /// The mark a list level of `format` shows; None for a level that shows nothing.
    fn of(format: NumFormat) -> Option<Mark> {
        match format {
            NumFormat::None => None,
            NumFormat::Bullet => Some(Mark::Bullet),
            _ => Some(Mark::Number),
        }
    }

    /// The hanging indent, in points, PowerPoint gives 18 pt text whose level shows no mark when this mark goes on it: 285,750 EMU
    /// for a bullet and 342,900 for a number (test/fixtures/slides/list-buttons.pptx).
    // ponytail: PowerPoint sizes it from the mark's width at the text's size; these are its values at 18 pt.
    fn hang(self) -> f32 {
        match self {
            Mark::Bullet => 22.5,
            Mark::Number => 27.0,
        }
    }
}

/// A list level's look: its format, its level text (the bullet, or `%1` for the number), and the bullet's font, None to keep the
/// font the paragraph's list has.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    format: NumFormat,
    text: String,
    font: Option<String>,
}

impl Look {
    /// What Bullets and Numbering give a paragraph whose level shows no mark of theirs, as PowerPoint gives it: U+2022 in the
    /// text's font, or `arabicPeriod` (test/fixtures/slides/list-buttons.pptx).
    fn of(mark: Mark) -> Look {
        let (format, text) = match mark {
            Mark::Bullet => (NumFormat::Bullet, "\u{2022}"),
            Mark::Number => (NumFormat::Decimal, "%1."),
        };
        Look {
            format,
            text: text.to_owned(),
            font: None,
        }
    }

    /// The look of the first level of the document's list `kind` (`para.bullets`' and `para.numbering`'s `kind`); "bullet" is
    /// Bullets' own.
    fn of_kind(kind: &str) -> Option<Look> {
        let first = match ListKind::parse(kind)? {
            ListKind::Bullet => return Some(Look::of(Mark::Bullet)),
            ListKind::BulletChar(c) => {
                return Some(Look {
                    format: NumFormat::Bullet,
                    text: c.to_string(),
                    font: None,
                });
            }
            kind => levels_for(kind).into_iter().next()?,
        };
        Some(Look {
            format: first.format,
            text: first.text,
            font: None,
        })
    }

    /// A library pick's level, in `list.define`'s form (`format`, `text`, `font`).
    fn parse(v: &Value) -> Option<Look> {
        Some(Look {
            format: NumFormat::from_ooxml(v.get("format")?.as_str()?),
            text: v.get("text")?.as_str()?.to_owned(),
            font: p::str(v, "font").map(str::to_owned),
        })
    }
}

/// What a list button makes a level paragraph show at its level.
#[derive(Clone, Debug, PartialEq)]
enum Shows {
    Nothing,
    /// The mark its level style's list shows.
    Level,
    Look(Look),
}

/// The entry of its level list a level paragraph's style names, and the list entry it shows: its own numbering, else that one.
/// None for a paragraph that is not a level paragraph.
fn lists_of(doc: &Document, para: &Paragraph) -> Option<(NumRef, NumRef)> {
    if !is_level(doc, para) {
        return None;
    }
    let level = doc
        .styles
        .get(para.props.style.as_deref()?)?
        .para
        .numbering
        .filter(|n| n.num != 0)?;
    Some((level, para.props.numbering.unwrap_or(level)))
}

/// The mark list entry `n` shows; None for no list or a level that shows nothing.
fn mark_at(doc: &Document, n: NumRef) -> Option<Mark> {
    if n.num == 0 {
        return None;
    }
    doc.numbering
        .level(n.num, n.level)
        .and_then(|l| Mark::of(l.format))
}

/// Bullets or Numbering (`mark`) on the selected level paragraphs, as PowerPoint's buttons act: off when every one shows that
/// mark or `off` is true, else on for each one that does not show it (`on` true keeps it on); a library pick (`level`, in
/// `list.define`'s form), or a `kind` whose look is not the button's own, puts its look on every one. A paragraph whose level
/// shows the mark goes back to its level's, and one whose level shows no mark takes PowerPoint's, hung by `Mark::hang`; off
/// writes marL and indent 0, as PowerPoint's toggle does (test/fixtures/slides/list-buttons.pptx). A paragraph's new list is made
/// from the one it shows, so a paragraph outside the selection keeps its list and what an own bullet adds to its level (a font, a
/// colour, a size) stays. False when no selected paragraph is a level paragraph, and then nothing changed.
pub(crate) fn list(s: &mut Session, v: &Value, mark: Mark) -> Result<bool, CmdError> {
    let story = s.sel.ordered().0.story;
    let mut found = Vec::new();
    for path in crate::cmd::selected_paths(s) {
        if let Some((level, shown)) = s
            .doc
            .para(story, &path)
            .and_then(|para| lists_of(&s.doc, para))
        {
            found.push((path, level, shown));
        }
    }
    if found.is_empty() {
        return Ok(false);
    }
    let look = v.get("level").and_then(Look::parse).or_else(|| {
        p::str(v, "kind")
            .and_then(Look::of_kind)
            .filter(|look| *look != Look::of(mark))
    });
    let off = p::bool(v, "off") == Some(true)
        || (look.is_none()
            && p::bool(v, "on") != Some(true)
            && found
                .iter()
                .all(|(_, _, shown)| mark_at(&s.doc, *shown) == Some(mark)));
    let mut made: Vec<(u32, Shows, u32)> = Vec::new();
    for (path, level, shown) in found {
        let level_mark = mark_at(&s.doc, level);
        let shows = match &look {
            _ if off => Shows::Nothing,
            Some(look) => Shows::Look(look.clone()),
            None if mark_at(&s.doc, shown) == Some(mark) => continue,
            None if level_mark == Some(mark) => Shows::Level,
            None => Shows::Look(Look::of(mark)),
        };
        let indents = match &shows {
            Shows::Nothing => Some((0.0, 0.0)),
            Shows::Look(look) if level_mark.is_none() => {
                Mark::of(look.format).map(|m| (m.hang(), -m.hang()))
            }
            Shows::Level | Shows::Look(_) => None,
        };
        let numbering = relisted(&mut s.doc, &mut made, level, shown, shows)?;
        let para = s.doc.para_mut(story, &path)?;
        para.props.numbering = numbering;
        para.props.indent_left = indents.map(|(left, _)| left);
        para.props.indent_first = indents.map(|(_, first)| first);
        para.props.indent_left_chars = None;
        para.props.indent_first_chars = None;
        para.touch();
    }
    Ok(true)
}

/// The numbering that shows `shows` at the level of a paragraph on entry `level` of its level list that shows entry `shown`: none
/// when that is what its level shows, else a new list whose levels are `shown`'s list's with each level's look changed. `made`
/// holds the lists made so far, one for each list and outcome.
fn relisted(
    doc: &mut Document,
    made: &mut Vec<(u32, Shows, u32)>,
    level: NumRef,
    shown: NumRef,
    shows: Shows,
) -> Result<Option<NumRef>, CmdError> {
    let from = if shown.num == 0 { level.num } else { shown.num };
    let at = |num: u32| NumRef {
        num,
        level: level.level,
    };
    if let Some((_, _, num)) = made.iter().find(|(f, sh, _)| *f == from && *sh == shows) {
        return Ok(Some(at(*num)));
    }
    let levels: Vec<ListLevel> = (0..9u8)
        .map(|i| {
            let mut l = doc.numbering.level(from, i).cloned().unwrap_or_default();
            match &shows {
                Shows::Nothing => {
                    l.format = NumFormat::None;
                    l.text.clear();
                }
                Shows::Level => {
                    if let Some(own) = doc.numbering.level(level.num, i) {
                        l.format = own.format;
                        l.text.clone_from(&own.text);
                        l.start = own.start;
                    }
                }
                Shows::Look(look) => {
                    l.format = look.format;
                    l.text = match look.format {
                        NumFormat::Bullet => look.text.clone(),
                        _ => look.text.replace("%1", &format!("%{}", i + 1)),
                    };
                    l.start = 1;
                    if look.font.is_some() {
                        l.chr.font = look.font.clone().map(Into::into);
                    }
                }
            }
            l
        })
        .collect();
    if levels.get(usize::from(level.level)) == doc.numbering.level(level.num, level.level) {
        return Ok(None);
    }
    let num = doc.numbering_mut().try_add_levels(None, levels)?;
    made.push((from, shows, num));
    Ok(Some(at(num)))
}

/// In a document with level styles, every pasted paragraph ends with a level style: its own when that is one, else the style
/// of the paragraph at `at` when that is one, else the first.
pub(crate) fn paste_levels(s: &Session, at: &Pos, frag: &mut Fragment) {
    let levels = &s.doc.settings.level_styles;
    let Some(first) = levels.first() else {
        return;
    };
    let here = s
        .doc
        .para_at(at)
        .and_then(|p| p.props.style.clone())
        .filter(|st| levels.contains(st))
        .unwrap_or_else(|| first.clone());
    for b in &mut frag.blocks {
        each_para(b, 0, &mut |p| {
            if !p.props.style.as_ref().is_some_and(|st| levels.contains(st)) {
                p.props.style = Some(here.clone());
                p.touch();
            }
        });
    }
}
