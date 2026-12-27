//! Find and Replace with formatting: which text meets the format Find looks
//! for, and the format Replace gives the replaced text. What Word does is in test/fixtures/word/find/format.json, from
//! scripts/word-find/probe.ps1: a match never runs past a paragraph mark, it holds the mark only when the mark meets the
//! format too, runs that differ in a property the format does not set make one match, and every character of a match meets
//! the format.

use ew_doc::para::Paragraph;
use ew_doc::props::{CharProps, Highlight, ParaProps, ThemeScope};
use ew_doc::styles::{StyleKind, StyleSheet};
use ew_doc::{Path, Pos, StoryRef};
use serde_json::{Value, json};

use crate::session::FindFormat;
use crate::{CmdError, CmdResult, Session, p};

/// `edit.findFormat`: with `which`, merges `chr`, `para` and `style` into that side's format (after emptying it for `clear`) and
/// answers the side's format; with no arguments it changes nothing and answers both sides.
pub(super) fn find_format(s: &mut Session, v: &Value) -> CmdResult {
    let Some(which) = p::str(v, "which") else {
        if v.as_object().is_some_and(|args| !args.is_empty()) {
            return Err(CmdError::Params(
                "`which` (find or replace) is required with a format".into(),
            ));
        }
        return Ok(json!({
            "find": describe(&s.doc.styles, &s.find.format),
            "replace": describe(&s.doc.styles, &s.find.replace_format),
        }));
    };
    let mut side = match which {
        "find" => s.find.format.clone(),
        "replace" => s.find.replace_format.clone(),
        other => {
            return Err(CmdError::Params(format!(
                "`which` is find or replace, not `{other}`"
            )));
        }
    };
    if p::bool(v, "clear") == Some(true) {
        side = FindFormat::default();
    }
    if let Some(chr) = v.get("chr").filter(|chr| !chr.is_null()) {
        let chr: CharProps = serde_json::from_value(chr.clone())
            .map_err(|e| CmdError::Params(format!("`chr`: {e}")))?;
        side.chr.get_or_insert_default().overlay(&chr);
    }
    if let Some(para) = v.get("para").filter(|para| !para.is_null()) {
        let para: ParaProps = serde_json::from_value(para.clone())
            .map_err(|e| CmdError::Params(format!("`para`: {e}")))?;
        side.para.get_or_insert_default().overlay(&para);
    }
    if let Some(style) = p::str(v, "style") {
        if s.doc.styles.get(style).is_none() {
            return Err(CmdError::Params(format!("there is no style `{style}`")));
        }
        side.style = Some(style.to_owned());
    }
    side.chr = side.chr.filter(|chr| !chr.is_empty());
    side.para = side.para.filter(|para| !para.is_empty());
    let answer = describe(&s.doc.styles, &side);
    if which == "find" {
        s.find.format = side;
        // Reading Highlight marks what the search finds, which changed.
        s.find.highlights = None;
    } else {
        s.find.replace_format = side;
    }
    Ok(answer)
}

/// A side's format as the dialog shows it: its parts, and the style's name beside its id.
fn describe(styles: &StyleSheet, format: &FindFormat) -> Value {
    let mut out = serde_json::to_value(format).unwrap_or_else(|_| json!({}));
    if let Some(style) = format.style.as_deref().and_then(|id| styles.get(id)) {
        out["styleName"] = json!(style.name);
    }
    out
}

/// The style of `format`, when it names one, and its kind.
fn style_of<'a>(styles: &StyleSheet, format: &'a FindFormat) -> Option<(&'a str, StyleKind)> {
    let id = format.style.as_deref()?;
    Some((
        id,
        styles.get(id).map_or(StyleKind::Paragraph, |st| st.kind),
    ))
}

/// Whether paragraph `para` meets the paragraph part of `want`: its paragraph style, and every paragraph property it sets.
fn para_meets(styles: &StyleSheet, para: &Paragraph, want: &FindFormat) -> bool {
    if let Some((id, StyleKind::Paragraph)) = style_of(styles, want)
        && para.props.style.as_deref().unwrap_or("Normal") != id
    {
        return false;
    }
    let Some(props) = want.para.as_ref() else {
        return true;
    };
    let props = ParaProps {
        style: None,
        ..props.clone()
    };
    // Setting what is wanted on the paragraph changes nothing it resolves to exactly when it already has it.
    styles.resolve_para(&para.props.clone().overlaid(&props)) == styles.resolve_para(&para.props)
}

/// Whether text with direct formatting `run` in a paragraph of style `para_style` meets the character part of `want`: its
/// character style, and every character property it sets. A highlight in a format is any colour, as Word's Find.Highlight
/// finds yellow and green alike (format.json "highlight"); none is "Not Highlight".
fn char_meets(
    styles: &StyleSheet,
    scope: ThemeScope,
    para_style: Option<&str>,
    run: &CharProps,
    want: &FindFormat,
) -> bool {
    if let Some((id, StyleKind::Character)) = style_of(styles, want)
        && run.style.as_deref() != Some(id)
    {
        return false;
    }
    let Some(props) = want.chr.as_ref() else {
        return true;
    };
    let mut props = CharProps {
        style: None,
        ..props.clone()
    };
    if let Some(wanted) = props.highlight.take() {
        let has = styles
            .char_props_in(para_style, None, run)
            .highlight
            .is_some_and(|h| h != Highlight::None);
        if has != (wanted != Highlight::None) {
            return false;
        }
    }
    props.is_empty()
        || styles.resolve_char(scope, para_style, &run.clone().overlaid(&props))
            == styles.resolve_char(scope, para_style, run)
}

/// The start of the paragraph after `path` in `story`, when there is one: where a range that holds `path`'s mark ends.
fn after_mark(s: &Session, story: StoryRef, path: &Path) -> Option<Pos> {
    let next = path.with_last(path.last() + 1);
    s.doc.para(story, &next)?;
    Some(Pos {
        story,
        path: next,
        off: 0,
    })
}

/// The matches of a search with a format and no Find what text: in each paragraph of `paths` that meets the format, each
/// longest stretch of live text that meets it, its mark included when the mark meets it too and another paragraph follows.
pub(super) fn stretches(s: &Session, story: StoryRef, paths: &[Path]) -> Vec<(Pos, Pos)> {
    let want = &s.find.format;
    let styles = &s.doc.styles;
    let scope = s.doc.settings.theme_scope();
    let mut out = Vec::new();
    for path in paths {
        let Some(para) = s.doc.para(story, path) else {
            continue;
        };
        if !para_meets(styles, para, want) {
            continue;
        }
        let para_style = para.props.style.as_deref();
        let at = |off: usize| Pos {
            story,
            path: path.clone(),
            off,
        };
        let mut open: Option<(usize, usize)> = None;
        for (range, run) in para.run_ranges() {
            if range.is_empty() {
                continue;
            }
            if run.del.is_some() || !char_meets(styles, scope, para_style, run, want) {
                if let Some((a, b)) = open.take() {
                    out.push((at(a), at(b)));
                }
                continue;
            }
            open = match open {
                Some((a, b)) if b == range.start => Some((a, range.end)),
                Some((a, b)) => {
                    out.push((at(a), at(b)));
                    Some((range.start, range.end))
                }
                None => Some((range.start, range.end)),
            };
        }
        let mark = char_meets(styles, scope, para_style, &para.mark, want)
            .then(|| after_mark(s, story, path))
            .flatten();
        let len = para.text.len();
        match (open, mark) {
            (Some((a, b)), Some(end)) if b == len => out.push((at(a), end)),
            (Some((a, b)), Some(end)) => {
                out.push((at(a), at(b)));
                out.push((at(len), end));
            }
            (Some((a, b)), None) => out.push((at(a), at(b))),
            (None, Some(end)) => out.push((at(len), end)),
            (None, None) => {}
        }
    }
    out
}

/// Whether every character from `a` to `b` (one story) meets the format the search looks for: each paragraph the range
/// reaches, the text of each, and the mark of each it runs past.
pub(super) fn range_meets(s: &Session, a: &Pos, b: &Pos) -> bool {
    let want = &s.find.format;
    let styles = &s.doc.styles;
    let scope = s.doc.settings.theme_scope();
    for path in s.doc.paths_between(a, b) {
        // A range that ends at a paragraph's start holds nothing of it.
        if path == b.path && b.off == 0 && path != a.path {
            continue;
        }
        let Some(para) = s.doc.para(a.story, &path) else {
            continue;
        };
        if !para_meets(styles, para, want) {
            return false;
        }
        let para_style = para.props.style.as_deref();
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path {
            b.off
        } else {
            para.text.len()
        };
        let text_meets = para.run_ranges().all(|(range, run)| {
            range.end <= from
                || range.start >= to
                || run.del.is_some()
                || char_meets(styles, scope, para_style, run, want)
        });
        if !text_meets
            || (path != b.path && !char_meets(styles, scope, para_style, &para.mark, want))
        {
            return false;
        }
    }
    true
}

/// Gives `a..b` (one story) the format Replace gives the replaced text: its character formatting to the text and to the mark of
/// each paragraph the range runs past, its paragraph formatting and paragraph style to each paragraph it reaches, and a
/// character style to its text.
pub(super) fn apply(s: &mut Session, a: &Pos, b: &Pos) -> Result<(), CmdError> {
    let with = s.find.replace_format.clone();
    if with.is_empty() {
        return Ok(());
    }
    let style = style_of(&s.doc.styles, &with).map(|(id, kind)| (id.to_owned(), kind));
    let mut chr = with.chr.clone().unwrap_or_default();
    if let Some((id, StyleKind::Character)) = &style {
        chr.style = Some(id.clone());
    }
    let para = with.para.clone().map(|props| ParaProps {
        style: None,
        ..props
    });
    for path in s.doc.paths_between(a, b) {
        if path == b.path && b.off == 0 && path != a.path {
            continue;
        }
        let target = s.doc.para_mut(a.story, &path)?;
        if !chr.is_empty() {
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path {
                b.off
            } else {
                target.text.len()
            };
            target.format(from, to, &|c| c.overlay(&chr))?;
            if path != b.path {
                target.mark.overlay(&chr);
            }
        }
        if let Some(props) = &para {
            target.props.overlay(props);
        }
        if let Some((id, StyleKind::Paragraph)) = &style {
            target.props.style = Some(id.clone());
        }
        target.touch();
    }
    Ok(())
}
