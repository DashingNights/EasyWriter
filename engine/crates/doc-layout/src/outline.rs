//! Outline view (View › Outline): the body as an outline of its headings. No pages: the text runs
//! on one long sheet like Draft. Each paragraph is indented by its outline level and has a symbol
//! in front of it: a circled plus for a heading with something under it, a circled minus for a
//! heading with nothing under it, a small dot for body text. Collapsed headings hide what is under
//! them and are marked with a wavy line; Show Level hides everything deeper than a level; Show
//! First Line Only shows body paragraphs' first lines; without text formatting every paragraph is
//! drawn in the Normal style. Paragraph indents and alignment aren't shown.
//!
//! What's collapsed is view state (not saved in the document): the caller passes it in
//! [`OutlineView`] by body block index.

use std::collections::BTreeSet;
use std::sync::Arc;

use ew_doc::props::{Align, Border, BorderStyle, CharProps, Rgb};
use ew_doc::shape::{Geometry, Layer, Shape, Sweep};
use ew_doc::{Block, Document, Paragraph, StoryRef};
use ew_geom::Rect;

use crate::{DocLayout, Page, ParaLayout, Placed};

/// The outline level of body text (headings are 1–9).
pub const BODY: u8 = 10;
/// How far each outline level is indented, points.
pub const LEVEL_INDENT: f32 = 21.6;
/// The gutter in front of each paragraph that holds its symbol, points.
pub const SYMBOL_W: f32 = 16.0;

const SYMBOL_GREY: Rgb = Rgb(0x6e, 0x6e, 0x6e);

/// What the outline shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct OutlineView {
    /// Collapsed headings (body block indices).
    pub collapsed: BTreeSet<usize>,
    /// Show Level: 1–9 shows headings down to that level (no body text); anything else shows all.
    pub show_level: u8,
    /// Show First Line Only: body paragraphs show their first line.
    pub first_line_only: bool,
    /// Show Text Formatting off: every paragraph is drawn in the Normal style.
    pub plain: bool,
    /// EasyWriter (stage2.md G19): in the page views, where `collapsed` holds the headings the reader collapsed, the
    /// headings collapsed by default the reader expanded. Outline view ignores it.
    pub expanded: BTreeSet<usize>,
}

impl OutlineView {
    /// The deepest level shown (body text is [`BODY`]).
    pub fn deepest(&self) -> u8 {
        if (1..=9).contains(&self.show_level) {
            self.show_level
        } else {
            BODY
        }
    }
}

/// The outline level of a paragraph: 1–9 for headings (its style's or its own outline level),
/// [`BODY`] for body text.
pub fn para_level(doc: &Document, p: &Paragraph) -> u8 {
    doc.styles
        .resolve_para(&p.props)
        .outline_level
        .filter(|l| *l < 9)
        .map(|l| l + 1)
        .unwrap_or(BODY)
}

/// The outline level of every body block (tables are body text).
pub fn levels(doc: &Document) -> Vec<u8> {
    doc.body
        .iter()
        .map(|b| match &**b {
            Block::Para(p) => para_level(doc, p),
            Block::Table(_) | Block::Container(_) => BODY,
        })
        .collect()
}

/// The end (exclusive) of what is under block `i`: the blocks after a heading up to the next
/// heading of its level or higher. Body text has nothing under it (`i + 1`).
pub fn subtree_end(levels: &[u8], i: usize) -> usize {
    let Some(&l) = levels.get(i) else { return i };
    if l >= BODY {
        return i.saturating_add(1);
    }
    levels
        .iter()
        .enumerate()
        .skip(i.saturating_add(1))
        .find(|(_, x)| **x <= l)
        .map(|(j, _)| j)
        .unwrap_or(levels.len())
}

/// Whether heading `i` has anything under it.
pub fn has_children(levels: &[u8], i: usize) -> bool {
    subtree_end(levels, i) > i.saturating_add(1)
}

/// Which blocks the outline hides: deeper than Show Level, or under a collapsed heading.
pub fn hidden(levels: &[u8], view: &OutlineView) -> Vec<bool> {
    let deepest = view.deepest();
    // While inside a collapsed heading: its level (blocks deeper than it are hidden).
    let mut under: Option<u8> = None;
    levels
        .iter()
        .enumerate()
        .map(|(i, &l)| {
            if let Some(h) = under {
                if l > h {
                    return true;
                }
                under = None;
            }
            if l > deepest {
                return true;
            }
            if l < BODY && view.collapsed.contains(&i) {
                under = Some(l);
            }
            false
        })
        .collect()
}

/// EasyWriter: the body blocks a page view leaves out under folded headings: those collapsed by default (`w15:collapsed`)
/// that the reader has not expanded ([`crate::LayoutOptions::expanded`] and, in the page views, [`OutlineView::expanded`]),
/// and those the reader collapsed ([`OutlineView::collapsed`] in [`crate::LayoutOptions::outline`], stage2.md G19). What is
/// under each goes, up to the next heading of its level or higher, as Word's PDF leaves it out (probed: a collapsed Heading 2
/// hides the Heading 3 under it and its body, and a Normal paragraph at outline level 3 hides the body up to the next
/// Heading 3). Empty when nothing folds. A block that ends a section stays, so the sections keep their pages.
/// Runs on every layout, so it reads each block's own flag and resolves outline levels only after a folded heading.
pub(crate) fn folded(doc: &Document, opts: &crate::LayoutOptions) -> Vec<bool> {
    if opts.view == crate::ViewMode::Outline {
        return Vec::new();
    }
    let Some(expanded) = opts.expanded.as_ref() else {
        return Vec::new();
    };
    let reader = opts.outline.as_ref();
    let by_style = collapsed_styles(doc);
    let folds = |i: usize, p: &Paragraph| {
        reader.is_some_and(|r| r.collapsed.contains(&i))
            || (!expanded.contains(&i)
                && !reader.is_some_and(|r| r.expanded.contains(&i))
                && collapsed_by_default(p, &by_style))
    };
    let level = |b: &Block| match b {
        Block::Para(p) => para_level(doc, p),
        Block::Table(_) | Block::Container(_) => BODY,
    };
    let mut hidden: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < doc.body.len() {
        let Block::Para(p) = &*doc.body[i] else {
            i += 1;
            continue;
        };
        let l = if folds(i, p) {
            para_level(doc, p)
        } else {
            BODY
        };
        let mut j = i + 1;
        while l < BODY && j < doc.body.len() && level(&doc.body[j]) > l {
            if hidden.is_empty() {
                hidden = vec![false; doc.body.len()];
            }
            hidden[j] = !matches!(&*doc.body[j], Block::Para(q) if q.section.is_some());
            j += 1;
        }
        i = j;
    }
    hidden
}

/// The styles whose chain sets Collapsed by default on (Word's Collapsed by default can be set in a style).
pub fn collapsed_styles(doc: &Document) -> std::collections::HashSet<&str> {
    let styles = &doc.styles;
    if !styles.styles.iter().any(|s| s.para.collapsed.is_some()) {
        return Default::default();
    }
    styles
        .styles
        .iter()
        .filter(|s| {
            styles
                .chain(&s.id)
                .iter()
                .rev()
                .find_map(|x| x.para.collapsed)
                == Some(true)
        })
        .map(|s| s.id.as_str())
        .collect()
}

/// Whether `p` is collapsed by default: its own setting, else its style's (`by_style`, [`collapsed_styles`]).
pub fn collapsed_by_default(p: &Paragraph, by_style: &std::collections::HashSet<&str>) -> bool {
    p.props.collapsed.unwrap_or_else(|| {
        p.props
            .style
            .as_deref()
            .is_some_and(|id| by_style.contains(id))
    })
}

/// Whether body paragraph `p` of `doc` is collapsed by default (one paragraph; [`folded`] reads them all at once).
pub fn para_collapsed_by_default(doc: &Document, p: &Paragraph) -> bool {
    collapsed_by_default(p, &collapsed_styles(doc))
}

/// How far block `i` is indented: a heading by its level, body text one level deeper than the
/// heading it follows.
pub fn indent(levels: &[u8], i: usize) -> f32 {
    let Some(&l) = levels.get(i) else { return 0.0 };
    let depth = if l < BODY {
        l.saturating_sub(1)
    } else {
        levels
            .get(..i)
            .unwrap_or(&[])
            .iter()
            .rev()
            .find(|x| **x < BODY)
            .copied()
            .unwrap_or(0)
    };
    f32::from(depth) * LEVEL_INDENT
}

/// Character formatting kept without text formatting: what the text is (hidden, tracked, a
/// link, its language and direction), not how it looks.
fn plain_chars(c: &CharProps) -> CharProps {
    CharProps {
        hidden: c.hidden,
        lang: c.lang.clone(),
        no_proof: c.no_proof,
        rtl: c.rtl,
        cs: c.cs,
        lang_bidi: c.lang_bidi.clone(),
        lang_ea: c.lang_ea.clone(),
        link: c.link.clone(),
        ins: c.ins,
        del: c.del,
        ..Default::default()
    }
}

/// The paragraph as the outline draws it: no indents, start-aligned, and in the Normal style
/// without text formatting (`plain`).
pub(crate) fn outline_para(doc: &Document, p: &Paragraph, plain: bool) -> Paragraph {
    let mut q = p.clone();
    q.props.indent_left = Some(0.0);
    q.props.indent_right = Some(0.0);
    q.props.indent_first = Some(0.0);
    q.props.align = Some(Align::Left);
    q.props.page_break_before = Some(false);
    q.props.drop_cap = None;
    if plain {
        let rp = doc.styles.resolve_para(&p.props);
        q.props.style = None;
        q.props.numbering = p.props.numbering.or(rp.numbering);
        q.props.outline_level = None;
        q.props.shading = None;
        q.props.borders = None;
        for r in &mut q.runs {
            r.props = plain_chars(&r.props);
        }
        q.mark = plain_chars(&q.mark);
    }
    q
}

/// The symbol in front of a paragraph whose first line `pl` starts at (`x`, `y`) (the text's left
/// edge): a circled plus or minus for a heading, a dot for body text; and a wavy line under a
/// collapsed heading's first line.
pub(crate) fn symbol_items(
    pl: &Arc<ParaLayout>,
    x: f32,
    y: f32,
    level: u8,
    children: bool,
    collapsed: bool,
) -> Vec<Placed> {
    let Some(first) = pl.lines.first() else {
        return Vec::new();
    };
    let asc = (first.baseline - first.top).max(4.0);
    let cy = y + asc * 0.62;
    let cx = x - SYMBOL_W + 6.0;
    let mut out = Vec::new();
    let disc = |r: f32| Placed::Shape {
        rect: Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
        shape: Arc::new(Shape {
            geometry: Geometry::Ellipse(Sweep::WHOLE),
            fills: vec![Layer::of(ew_doc::fill::Fill::solid(SYMBOL_GREY))],
            ..Shape::default()
        }),
        opacity: 1.0,
        text_box: None,
        spin: Default::default(),
        // A heading's symbol, not an object of its own: never left out of a page.
        object: None,
        alt: String::new(),
    };
    let white = Border {
        style: BorderStyle::Single,
        width: 1.1,
        color: Some(Rgb(0xff, 0xff, 0xff)),
        space: 0.0,
    };
    if level >= BODY {
        out.push(disc(2.0));
        return out;
    }
    let r = 4.6;
    out.push(disc(r));
    out.push(Placed::Rule {
        x0: cx - 2.6,
        y0: cy,
        x1: cx + 2.6,
        y1: cy,
        border: white,
    });
    if children {
        out.push(Placed::Rule {
            x0: cx,
            y0: cy - 2.6,
            x1: cx,
            y1: cy + 2.6,
            border: white,
        });
    }
    if collapsed {
        let w = first.xs.last().copied().unwrap_or(0.0).max(12.0);
        let by = y + (first.baseline - first.top) + 3.0;
        out.push(Placed::Rule {
            x0: x,
            y0: by,
            x1: x + w,
            y1: by,
            border: Border {
                style: BorderStyle::Wave,
                width: 0.75,
                color: Some(SYMBOL_GREY),
                space: 0.0,
            },
        });
    }
    out
}

impl DocLayout {
    /// The outline symbol at page point (`x`, `y`), as the body block it belongs to (Outline view:
    /// clicking a symbol selects the heading and what is under it).
    pub fn outline_symbol_at(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        let page: &Page = self.pages.get(page)?;
        page.items.iter().find_map(|it| {
            let Placed::Lines {
                story: StoryRef::Body,
                path,
                para,
                l0: 0,
                x: lx,
                y: ly,
                ..
            } = it
            else {
                return None;
            };
            let [block] = path.0.as_slice() else {
                return None;
            };
            let first = para.lines.first()?;
            let r = Rect::new(lx - SYMBOL_W, *ly, SYMBOL_W, first.height.max(8.0));
            (x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)
                .then(|| page.ids.block(*block))
                .flatten()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_level_and_collapse_hide_what_is_under_a_heading() {
        // H1, body, H2, body, H1, body
        let levels = [1, BODY, 2, BODY, 1, BODY];
        let all = OutlineView::default();
        assert_eq!(hidden(&levels, &all), vec![false; 6]);
        let one = OutlineView {
            show_level: 1,
            ..Default::default()
        };
        assert_eq!(
            hidden(&levels, &one),
            vec![false, true, true, true, false, true]
        );
        let two = OutlineView {
            show_level: 2,
            ..Default::default()
        };
        assert_eq!(
            hidden(&levels, &two),
            vec![false, true, false, true, false, true]
        );
        // Collapsing the first heading hides its whole subtree, not the next Heading 1.
        let c = OutlineView {
            collapsed: [0].into_iter().collect(),
            ..Default::default()
        };
        assert_eq!(
            hidden(&levels, &c),
            vec![false, true, true, true, false, false]
        );
        // Collapsing body text does nothing.
        let b = OutlineView {
            collapsed: [1].into_iter().collect(),
            ..Default::default()
        };
        assert_eq!(hidden(&levels, &b), vec![false; 6]);
        assert!(has_children(&levels, 0) && has_children(&levels, 2) && !has_children(&levels, 1));
        assert_eq!(subtree_end(&levels, 0), 4);
        assert_eq!(subtree_end(&levels, 99), 99);
        assert_eq!(indent(&levels, 3), 2.0 * LEVEL_INDENT);
        assert_eq!(indent(&levels, 0), 0.0);
    }
}
