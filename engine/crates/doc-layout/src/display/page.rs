use super::glyphs::{Authors, upright_east_asian};
use super::lines::{LineRender, lines};
use super::objects::{faded, graphic_draws, object_draws, picture_in, shape_draws, spun};
use super::options::{CellColor, DisplayOptions, Hidden, MarkupOptions};
use super::paint::Stroke;
use super::{
    BezPath, Border, BorderStyle, ChangeBar, Document, Draw, HashMap, InlineObject, LineEnd, Page,
    Placed, Rect, Rgb, Spin, StoryRef, TextDirection, Underline,
};
use crate::{BlockIds, CellMarkKind};

/// Colour of moved text (both ends of a tracked move).
pub const MOVE_COLOR: Rgb = Rgb(0x1a, 0x7f, 0x37);

/// Colour for revisions by author index.
pub fn revision_color(i: u32) -> Rgb {
    const C: [Rgb; 6] = [
        Rgb(0xb0, 0x1e, 0x8f),
        Rgb(0x1e, 0x6e, 0xb0),
        Rgb(0x2e, 0x8b, 0x3e),
        Rgb(0xc0, 0x5a, 0x10),
        Rgb(0x70, 0x3c, 0xb0),
        Rgb(0x0e, 0x7c, 0x86),
    ];
    C.get(i as usize % C.len()).copied().unwrap_or(C[0])
}

pub(super) fn stroke_of(u: Underline) -> Stroke {
    match u {
        Underline::Dotted => Stroke::Dotted,
        Underline::Dash | Underline::DotDash | Underline::DotDotDash => Stroke::Dashed,
        Underline::Double => Stroke::Double,
        Underline::Wave | Underline::DoubleWave => Stroke::Wave,
        _ => Stroke::Solid,
    }
}

/// Draw items for a page.
pub fn page_display(doc: &Document, page: &Page, opts: &DisplayOptions) -> Vec<Draw> {
    let mut out = Vec::new();
    let (ha, ba) = dimming(opts);
    let authors = Authors::new(doc);
    stories_display(
        doc,
        &page.ids,
        &[&page.header[..], &page.footer[..]],
        None,
        opts,
        &authors,
        ha,
        &mut out,
    );
    stories_display(
        doc,
        &page.ids,
        &[&page.items[..]],
        None,
        opts,
        &authors,
        ba,
        &mut out,
    );
    body_change_bars(doc, page, &page.items, opts, ba, &mut out);
    out
}

/// A page's draw items one placed item at a time, for a caller that draws and tags each item on
/// its own (the PDF export). What every item shares, the revision authors' colours and the cells
/// cut off at their edge, is worked out once for the page, not once for every item as calling
/// [`page_display`] with each would (#3866).
pub struct ItemDisplay<'a> {
    doc: &'a Document,
    page: &'a Page,
    authors: Authors<'a>,
    clips: Clips,
}

impl<'a> ItemDisplay<'a> {
    pub fn new(doc: &'a Document, page: &'a Page) -> Self {
        let cells: Vec<Placed> = page
            .header
            .iter()
            .chain(&page.footer)
            .chain(&page.items)
            .filter(|c| matches!(c, Placed::Cell { clip: true, .. }))
            .cloned()
            .collect();
        ItemDisplay {
            doc,
            page,
            authors: Authors::new(doc),
            clips: clipped_cells(&cells),
        }
    }

    /// The draw items of `it` alone, as [`page_display`] gives them for a page holding just it
    /// (and, for a line in a clipped cell, the cell's clip).
    pub fn draws(&self, it: &Placed, opts: &DisplayOptions) -> Vec<Draw> {
        let mut out = Vec::new();
        let items = std::slice::from_ref(it);
        let (_, ba) = dimming(opts);
        stories_display(
            self.doc,
            &self.page.ids,
            &[items],
            Some(&self.clips),
            opts,
            &self.authors,
            ba,
            &mut out,
        );
        body_change_bars(self.doc, self.page, items, opts, ba, &mut out);
        out
    }
}

/// A page's draw items as two layers, its headers and footers then its body, each at full
/// strength with the opacity to draw it at. A dimmed layer is faded as one picture, as Word dims
/// it: where its lines or fills overlap (a table's borders meeting) they don't darken each other.
pub fn page_layers(doc: &Document, page: &Page, opts: &DisplayOptions) -> [(f32, Vec<Draw>); 2] {
    let (ha, ba) = dimming(opts);
    let (mut hf, mut body) = (Vec::new(), Vec::new());
    let authors = Authors::new(doc);
    stories_display(
        doc,
        &page.ids,
        &[&page.header[..], &page.footer[..]],
        None,
        opts,
        &authors,
        1.0,
        &mut hf,
    );
    // Show Document Text off (a header or footer being edited): the body is left out.
    if opts.show_document_text {
        stories_display(
            doc,
            &page.ids,
            &[&page.items[..]],
            None,
            opts,
            &authors,
            1.0,
            &mut body,
        );
        body_change_bars(doc, page, &page.items, opts, 1.0, &mut body);
    }
    [(ha, hf), (ba, body)]
}

/// The opacity of the headers/footers and of the body.
fn dimming(opts: &DisplayOptions) -> (f32, f32) {
    let a = |dim: bool| if dim { 0.45 } else { 1.0 };
    (a(opts.dim_header), a(opts.dim_body))
}

fn body_change_bars(
    doc: &Document,
    page: &Page,
    items: &[Placed],
    opts: &DisplayOptions,
    alpha: f32,
    out: &mut Vec<Draw>,
) {
    if opts.markup
        && (opts.revisions.insertions_deletions || opts.revisions.formatting)
        && opts.revisions.changed_lines != ChangeBar::None
    {
        change_bars(doc, page, items, &opts.revisions, alpha, out);
    } else if opts.simple_markup
        && (opts.revisions.insertions_deletions || opts.revisions.formatting)
    {
        // Simple Markup: Word's red bar on the outside, whatever Track Changes Options set for the bars.
        let m = MarkupOptions {
            changed_lines: ChangeBar::Outside,
            changed_lines_color: Some(SIMPLE_BAR),
            ..opts.revisions.clone()
        };
        change_bars(doc, page, items, &m, alpha, out);
    }
}

/// Draw items for the placed items of `stories`, faded by `a`, whose body blocks `ids` names.
/// `shared` gives the page's clipped cells when the caller worked them out already.
#[allow(clippy::too_many_arguments)]
fn stories_display(
    doc: &Document,
    ids: &BlockIds,
    stories: &[&[Placed]],
    shared: Option<&Clips>,
    opts: &DisplayOptions,
    authors: &Authors,
    a: f32,
    out: &mut Vec<Draw>,
) {
    let hidden = opts.hide_object.as_ref().map(|p| Hidden::new(doc, ids, p));
    for items in stories {
        let boxes = text_boxes(doc, ids, items);
        let own;
        let clips = match shared {
            Some(c) => c,
            None => {
                own = clipped_cells(items);
                &own
            }
        };
        let mut done: Vec<u32> = Vec::new();
        let mut faded_boxes: Vec<u32> = Vec::new();
        let box_text = |id: u32, done: &mut Vec<u32>, out: &mut Vec<Draw>| {
            let lines: Vec<&Placed> = items
                .iter()
                .filter(|i| matches!(i, Placed::Lines { story: StoryRef::Part(s), .. } if *s == id))
                .collect();
            match boxes
                .iter()
                .find(|b| b.id == id)
                .and_then(|b| Some((b.rect, b.warp.as_ref()?)))
            {
                Some((rect, warp)) => {
                    if !done.contains(&id) {
                        done.push(id);
                        warped_text(
                            WarpedText {
                                doc,
                                ids,
                                lines: &lines,
                                rect,
                                warp,
                                opts,
                                authors,
                                alpha: a,
                            },
                            out,
                        );
                    }
                }
                None => {
                    for it in lines {
                        clipped_item(doc, ids, it, clips, opts, authors, a, out);
                    }
                }
            }
        };
        // Floating objects stacked across the page by their order, as Word does (see `floats::stacked`).
        let order = crate::floats::stacked(items);
        let seq: Box<dyn Iterator<Item = &Placed>> = match &order {
            Some(o) => Box::new(o.iter().map(|&i| &items[i])),
            None => Box::new(items.iter()),
        };
        for it in seq {
            // The object being dragged is drawn by its preview instead: leave it out here.
            if hidden.as_ref().is_some_and(|h| h.hides(it)) {
                continue;
            }
            if let Placed::Lines {
                story: StoryRef::Part(id),
                ..
            } = it
                && faded_boxes.contains(id)
            {
                continue;
            }
            match it {
                // A shape below opacity 1 draws its text box's lines in its group.
                Placed::Shape {
                    rect,
                    shape,
                    spin,
                    opacity,
                    text_box: Some(id),
                    ..
                } if *opacity < 1.0 => {
                    let mut inner = Vec::new();
                    shape_item(*rect, shape, *spin, opts, opts.page_spin, &mut inner);
                    if !faded_boxes.contains(id) {
                        faded_boxes.push(*id);
                        box_text(*id, &mut done, &mut inner);
                    }
                    faded(*opacity, inner, out);
                }
                // The lines of a faded box whose shape is drawn later, or in its paragraph (an inline box), fade alone.
                Placed::Lines {
                    story: StoryRef::Part(id),
                    ..
                } if let Some(b) = boxes.iter().find(|b| b.id == *id && b.opacity < 1.0) => {
                    faded_boxes.push(*id);
                    let mut inner = Vec::new();
                    box_text(*id, &mut done, &mut inner);
                    faded(b.opacity, inner, out);
                }
                // A warped text box's lines are drawn together, bent, where its first one is.
                Placed::Lines {
                    story: StoryRef::Part(id),
                    ..
                } if boxes.iter().any(|b| b.id == *id && b.warp.is_some()) => {
                    box_text(*id, &mut done, out)
                }
                _ => clipped_item(doc, ids, it, clips, opts, authors, a, out),
            }
        }
    }
}

/// `it` drawn, a line inside a cell that cuts off its content clipped to that cell.
#[expect(
    clippy::too_many_arguments,
    reason = "the drawing context `item` takes, and the page's clipped cells"
)]
fn clipped_item(
    doc: &Document,
    ids: &BlockIds,
    it: &Placed,
    clips: &Clips,
    opts: &DisplayOptions,
    authors: &Authors,
    a: f32,
    out: &mut Vec<Draw>,
) {
    if let Placed::Lines { story, path, .. } = it
        && let Some(rect) = cell_clip(clips, *story, &path.0)
    {
        let mut inner = Vec::new();
        item(doc, ids, it, opts, authors, a, &mut inner);
        out.push(Draw::Clip {
            rect,
            items: inner,
            path: Vec::new(),
        });
        return;
    }
    item(doc, ids, it, opts, authors, a, out)
}

/// One object drawn alone, as its page draws it: the picture, shape or group `o` in `rect` (its
/// unturned frame) and the text of the text box story `text_box` on `page`. A dragged object's
/// preview, which mustn't show what was behind it (#1010).
pub fn object_display(
    doc: &Document,
    page: &Page,
    o: &InlineObject,
    rect: Rect,
    text_box: Option<u32>,
    opts: &DisplayOptions,
) -> Vec<Draw> {
    let mut drawn = Vec::new();
    // A dragged object's preview shows no change marks.
    object_draws(o, rect, Spin::default(), 1.0, opts, None, &mut drawn);
    if let Some(id) = text_box {
        box_preview(doc, page, id, opts, &mut drawn);
    }
    let mut out = Vec::new();
    faded(o.opacity(), drawn, &mut out);
    out
}

/// The text of text box story `id` on `page`, for a dragged object's preview.
fn box_preview(doc: &Document, page: &Page, id: u32, opts: &DisplayOptions, out: &mut Vec<Draw>) {
    let authors = Authors::new(doc);
    for items in [&page.items, &page.header, &page.footer] {
        let lines: Vec<&Placed> = items
            .iter()
            .filter(|i| matches!(i, Placed::Lines { story: StoryRef::Part(s), .. } if *s == id))
            .collect();
        let ids = &page.ids;
        match text_boxes(doc, ids, items)
            .into_iter()
            .find(|b| b.id == id)
            .and_then(|b| Some((b.rect, b.warp?)))
        {
            Some((rect, warp)) if !lines.is_empty() => warped_text(
                WarpedText {
                    doc,
                    ids,
                    lines: &lines,
                    rect,
                    warp: &warp,
                    opts,
                    authors: &authors,
                    alpha: 1.0,
                },
                out,
            ),
            _ => lines
                .into_iter()
                .for_each(|it| item(doc, ids, it, opts, &authors, 1.0, out)),
        }
    }
}

/// The cells among `items` whose content is cut off at their edge (see [`Placed::Cell`]'s
/// `clip`), by story and the path of their content (table, row, cell): their area, and the
/// order they come in (the first of two that hold a line clips it).
type Clips = HashMap<StoryRef, HashMap<Vec<u32>, (usize, Rect)>>;

fn clipped_cells(items: &[Placed]) -> Clips {
    let mut clips = Clips::new();
    let cells = items.iter().filter_map(|it| match it {
        Placed::Cell {
            rect,
            table,
            row,
            cell,
            story,
            clip: true,
            ..
        } => {
            let mut prefix = table.0.clone();
            prefix.extend([u32::try_from(*row).ok()?, u32::try_from(*cell).ok()?]);
            Some((*story, prefix, *rect))
        }
        _ => None,
    });
    for (i, (story, prefix, rect)) in cells.enumerate() {
        crate::work::steps(1);
        clips
            .entry(story)
            .or_default()
            .entry(prefix)
            .or_insert((i, rect));
    }
    clips
}

/// The area to clip a line at `path` of `story` to: its cell's, when that cell is clipped. Only
/// the cells holding the line are looked up, not every clipped cell on the page.
fn cell_clip(clips: &Clips, story: StoryRef, path: &[u32]) -> Option<Rect> {
    let cells = clips.get(&story)?;
    (0..=path.len())
        .filter_map(|n| {
            crate::work::steps(1);
            cells.get(path.get(..n)?)
        })
        .min_by_key(|(i, _)| *i)
        .map(|(_, r)| *r)
}

/// A text box on the page whose text is not drawn plainly in place: bent by its warp, or faded by its shape's opacity.
struct BoxLook {
    id: u32,
    rect: Rect,
    warp: Option<ew_doc::wordart::TextWarp>,
    opacity: f32,
}

/// The text boxes among `items` that are warped or below opacity 1.
fn text_boxes(doc: &Document, ids: &BlockIds, items: &[Placed]) -> Vec<BoxLook> {
    items
        .iter()
        .filter_map(|it| {
            let Placed::Object {
                rect,
                story,
                path,
                off,
                text_box: Some(id),
                ..
            } = it
            else {
                return None;
            };
            match doc
                .para(*story, &ids.doc_path(*story, path)?)?
                .object_at(*off)?
            {
                InlineObject::Shape { extra, opacity, .. } => {
                    let warp = extra.warp.clone().filter(|w| !w.is_plain());
                    (warp.is_some() || *opacity < 1.0).then_some(BoxLook {
                        id: *id,
                        rect: *rect,
                        warp,
                        opacity: *opacity,
                    })
                }
                _ => None,
            }
        })
        .collect()
}

/// The text of a warped text box at `rect`: its lines' letters as outlines bent by `warp`, the
/// box's text stretched over the frame inside its margins (as WordArt is). Underlines, marks and
/// other decorations are left out; a warp that is drawn flat leaves the text as it is.
struct WarpedText<'doc, 'opts, 'lines, 'placed, 'authors, 'author_doc> {
    doc: &'doc Document,
    ids: &'doc BlockIds,
    lines: &'lines [&'placed Placed],
    rect: Rect,
    warp: &'lines ew_doc::wordart::TextWarp,
    opts: &'opts DisplayOptions,
    authors: &'authors Authors<'author_doc>,
    alpha: f32,
}

fn warped_text(input: WarpedText<'_, '_, '_, '_, '_, '_>, out: &mut Vec<Draw>) {
    let WarpedText {
        doc,
        ids,
        lines,
        rect,
        warp,
        opts,
        authors,
        alpha,
    } = input;
    let mut raw = Vec::new();
    for it in lines {
        item(doc, ids, it, opts, authors, alpha, &mut raw);
    }
    // The letters: runs with effects as they are, plain runs from their glyphs.
    let mut arts: Vec<(BezPath, Box<ew_doc::wordart::TextEffects>, Rgb, f32)> = Vec::new();
    let mut hidden = Vec::new();
    for d in &raw {
        match d {
            Draw::Art {
                path,
                fx,
                color,
                alpha,
                ..
            } => arts.push((path.clone(), fx.clone(), *color, *alpha)),
            Draw::Glyphs {
                face,
                size,
                glyphs,
                color,
                alpha,
                synth_italic,
                ..
            } => {
                if *alpha > 0.0 {
                    arts.push((
                        crate::wordart::glyph_path(face, *size, glyphs, *synth_italic),
                        Box::default(),
                        *color,
                        *alpha,
                    ));
                }
                let mut g = d.clone();
                if let Draw::Glyphs { alpha, .. } = &mut g {
                    *alpha = 0.0;
                }
                hidden.push(g);
            }
            _ => {}
        }
    }
    let src = arts
        .iter()
        .filter_map(|(p, ..)| crate::wordart::path_box(p))
        .reduce(|a, b| a.union(b));
    let inset = Rect::new(
        rect.x + 7.2,
        rect.y + 3.6,
        (rect.w - 14.4).max(1.0),
        (rect.h - 7.2).max(1.0),
    );
    let fitted = src.and_then(|b| {
        crate::wordart::Warp::new(warp, inset, (b.height() / b.width().max(1e-3)) as f32)
            .map(|w| (b, w))
    });
    let Some((src, w)) = fitted else {
        out.extend(raw);
        return;
    };
    for (path, fx, color, alpha) in arts {
        // No text background: the bent letters leave their highlight behind.
        out.push(Draw::Art {
            path: crate::wordart::warp_path(&path, src, &w),
            fx,
            color,
            alpha,
            text_bg: None,
        });
    }
    out.extend(hidden);
}

/// The automatic colour of the bars beside changed lines.
pub const CHANGE_BAR: Rgb = Rgb(0x50, 0x50, 0x50);
/// Simple Markup's bar (EasyWriter, stage2.md G43): Word's red.
pub const SIMPLE_BAR: Rgb = Rgb(0xe0, 0x1b, 0x22);

/// Bars in the margin beside body lines with tracked insertions or deletions, or (when shown)
/// tracked formatting changes of their text, paragraph or paragraph mark.
fn change_bars(
    doc: &Document,
    page: &Page,
    items: &[Placed],
    m: &MarkupOptions,
    alpha: f32,
    out: &mut Vec<Draw>,
) {
    // Outside: the left margin, or the outer one of a right-hand page with mirrored margins.
    let right = match m.changed_lines {
        ChangeBar::Right => true,
        ChangeBar::Outside => doc.settings.mirror_margins && page.number % 2 == 1,
        _ => false,
    };
    let bx = if right {
        page.body.right() + 9.0
    } else {
        page.body.x - 9.0
    };
    let color = m.changed_lines_color.unwrap_or(CHANGE_BAR);
    for it in items {
        let Placed::Lines {
            story,
            path,
            para: pl,
            l0,
            l1,
            y,
            turn,
            ..
        } = it
        else {
            continue;
        };
        if turn.is_turned() {
            continue;
        }
        let Some(first) = pl.lines.get(*l0) else {
            continue;
        };
        let (text, fmt) = (m.insertions_deletions, m.formatting);
        let para = page
            .ids
            .doc_path(*story, path)
            .and_then(|path| doc.para(*story, &path));
        let mark_rev = para.is_some_and(|p| {
            (text && (p.mark.ins.is_some() || p.mark.del.is_some()))
                || (fmt && p.mark.fmt_change.is_some())
        });
        // A paragraph whose own formatting changed is marked on every line.
        let para_fmt = fmt && para.is_some_and(|p| p.props.fmt_change.is_some());
        for li in *l0..*l1 {
            let Some(line) = pl.lines.get(li) else {
                continue;
            };
            let changed = para_fmt
                || (line.c0..line.c1)
                    .filter_map(|k| {
                        pl.clusters
                            .get(k)
                            .and_then(|c| pl.styles.get(c.style as usize))
                    })
                    .any(|st| {
                        (text && (st.rc.ins.is_some() || st.rc.del.is_some()))
                            || (fmt && st.rc.fmt.is_some())
                    })
                || (mark_rev && line.end == LineEnd::Para);
            if changed {
                let top = y + (line.top - first.top);
                out.push(Draw::Line {
                    x0: bx,
                    y0: top,
                    x1: bx,
                    y1: top + line.height,
                    width: 0.75,
                    color,
                    stroke: Stroke::Solid,
                    alpha,
                    text_bg: None,
                });
            }
        }
    }
}

fn border_stroke(s: BorderStyle) -> Stroke {
    match s {
        BorderStyle::Dotted => Stroke::BorderDotted,
        BorderStyle::Dashed | BorderStyle::DashSmallGap => Stroke::BorderDashed,
        BorderStyle::DotDash | BorderStyle::DotDotDash | BorderStyle::DashDotStroked => {
            Stroke::BorderDotDash
        }
        // EasyWriter: a page art border's stand-in, squares of its width a width apart.
        BorderStyle::Art(_) => Stroke::BorderDotted,
        BorderStyle::Double => Stroke::Double,
        BorderStyle::Triple => Stroke::Triple,
        BorderStyle::Wave | BorderStyle::DoubleWave => Stroke::Wave,
        // EasyWriter: Word's compound styles as the nearest plain one (the lines are equal here, not thin and thick).
        BorderStyle::ThinThickSmallGap
        | BorderStyle::ThickThinSmallGap
        | BorderStyle::ThinThickMediumGap
        | BorderStyle::ThickThinMediumGap
        | BorderStyle::ThinThickLargeGap
        | BorderStyle::ThickThinLargeGap => Stroke::Double,
        BorderStyle::ThinThickThinSmallGap
        | BorderStyle::ThinThickThinMediumGap
        | BorderStyle::ThinThickThinLargeGap => Stroke::Triple,
        _ => Stroke::Solid,
    }
}

/// EasyWriter: the dash patterns, in widths, of the styles Word dashes in ways no `Stroke` does (Word's PDF of the
/// fixture, page 67, at 1.5 pt: dashSmallGap 4 on and 1 off, dotDotDash 3, 1, 1, 1, 1, 1).
fn word_dashes(s: BorderStyle) -> Option<&'static [f32]> {
    match s {
        BorderStyle::DashSmallGap => Some(&[4.0, 1.0]),
        BorderStyle::DotDotDash => Some(&[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
        _ => None,
    }
}

/// A border line from `(x0, y0)` to `(x1, y1)` (paragraph rules and character borders), as one stroke or (EasyWriter:
/// `word_dashes`) as its dashes, each a solid line.
fn rules(x0: f32, y0: f32, x1: f32, y1: f32, b: &Border, alpha: f32, out: &mut Vec<Draw>) {
    if super::art::art_edge((x0, y0, x1, y1), b, alpha, out) {
        return;
    }
    let one = rule(x0, y0, x1, y1, b, alpha);
    let (Some(pattern), Draw::Line { width, .. }) = (word_dashes(b.style), &one) else {
        out.push(one);
        return;
    };
    let (len, w) = ((x1 - x0).hypot(y1 - y0), *width);
    let period: f32 = pattern.iter().sum::<f32>() * w;
    // ponytail: a dash every period along the line, at most 4000 of them; a longer one stays one stroke.
    if !(len > 0.0 && period > 0.0 && len / period < 4000.0) {
        out.push(one);
        return;
    }
    let (ux, uy) = ((x1 - x0) / len, (y1 - y0) / len);
    let mut at = 0.0;
    'line: loop {
        for (i, k) in pattern.iter().enumerate() {
            let end = (at + k * w).min(len);
            if i % 2 == 0 && end > at {
                let mut dash = one.clone();
                if let Draw::Line {
                    x0: a0,
                    y0: b0,
                    x1: a1,
                    y1: b1,
                    stroke,
                    ..
                } = &mut dash
                {
                    (*a0, *b0, *a1, *b1, *stroke) = (
                        x0 + ux * at,
                        y0 + uy * at,
                        x0 + ux * end,
                        y0 + uy * end,
                        Stroke::Solid,
                    );
                }
                out.push(dash);
            }
            at = end;
            if at >= len {
                break 'line;
            }
        }
    }
}

fn rule(x0: f32, y0: f32, x1: f32, y1: f32, b: &Border, alpha: f32) -> Draw {
    let width = match b.style {
        BorderStyle::Thick => b.width.max(1.5),
        // EasyWriter: Word draws dashDotStroked 3 pt across whatever its width (its room).
        BorderStyle::DashDotStroked => 3.0,
        _ => b.width.max(0.25),
    };
    // EasyWriter: an automatic art border's stand-in is grey, since the pictures it stands for have their own colours.
    let auto = if b.style.is_art() {
        Rgb(0x80, 0x80, 0x80)
    } else {
        Rgb::BLACK
    };
    Draw::Line {
        x0,
        y0,
        x1,
        y1,
        width,
        color: b.color.unwrap_or(auto),
        stroke: border_stroke(b.style),
        alpha,
        text_bg: None,
    }
}

/// Closed box around one line segment of a character-border group, widened by `space`.
// Note: border drawn outside text advance, reserve width in line breaking if overlap shows.
pub(super) fn char_box(
    b: &Border,
    x0: f32,
    x1: f32,
    top: f32,
    bottom: f32,
    alpha: f32,
    out: &mut Vec<Draw>,
) {
    let (l, r) = (x0 - b.space, x1 + b.space);
    rules(l, top, r, top, b, alpha, out);
    rules(l, bottom, r, bottom, b, alpha, out);
    rules(l, top, l, bottom, b, alpha, out);
    rules(r, top, r, bottom, b, alpha, out);
}

fn item(
    doc: &Document,
    ids: &BlockIds,
    it: &Placed,
    opts: &DisplayOptions,
    authors: &Authors,
    alpha: f32,
    out: &mut Vec<Draw>,
) {
    item_in((doc, ids), it, opts, authors, alpha, opts.page_spin, out)
}

/// A placed shape drawn at `rect`, turned by `spin` inside the turn `outer`, without its own opacity.
fn shape_item(
    rect: Rect,
    shape: &ew_doc::shape::Shape,
    spin: Spin,
    opts: &DisplayOptions,
    outer: Spin,
    out: &mut Vec<Draw>,
) {
    let mut items = Vec::new();
    shape_draws(rect, shape, spin.within(outer), opts, &mut items);
    spun(spin, rect, items, out)
}

/// The fill of a tracked cell change: its colour in Track Changes Options while the markup shows insertions and deletions and
/// the change's reviewer. By author takes the author's colour at a quarter strength. A split has no change of its own in a
/// document, so the split colour draws nothing.
fn cell_mark_color(
    doc: &Document,
    opts: &DisplayOptions,
    authors: &Authors,
    kind: CellMarkKind,
    rev: u32,
) -> Option<Rgb> {
    let m = &opts.revisions;
    if !(opts.markup && m.insertions_deletions && m.shows(doc, rev)) {
        return None;
    }
    let pick = match kind {
        CellMarkKind::Inserted => m.inserted_cell_color,
        CellMarkKind::Deleted => m.deleted_cell_color,
        CellMarkKind::Merged => m.merged_cell_color,
    };
    match pick {
        CellColor::ByAuthor => {
            let c = authors.color(rev);
            let quarter = |v: u8| 255 - (255 - v) / 4;
            Some(Rgb(quarter(c.0), quarter(c.1), quarter(c.2)))
        }
        named => named.rgb(),
    }
}

/// [`item`] drawn inside the turn `outer` (the page's own, and a turned Drawing Canvas's for its
/// members): a shape's effects follow all the turns it is drawn inside.
fn item_in(
    (doc, ids): (&Document, &BlockIds),
    it: &Placed,
    opts: &DisplayOptions,
    authors: &Authors,
    alpha: f32,
    outer: Spin,
    out: &mut Vec<Draw>,
) {
    match it {
        Placed::Fill { rect, color } => out.push(Draw::Fill {
            rect: *rect,
            color: *color,
            alpha,
            text_bg: false,
        }),
        Placed::CellMark { rect, kind, rev } => {
            if let Some(color) = cell_mark_color(doc, opts, authors, *kind, *rev) {
                out.push(Draw::Fill {
                    rect: *rect,
                    color,
                    alpha,
                    text_bg: false,
                });
            }
        }
        Placed::Rule {
            x0,
            y0,
            x1,
            y1,
            border,
        } => rules(*x0, *y0, *x1, *y1, border, alpha, out),
        Placed::Image {
            rect,
            media,
            crop,
            spin,
            shape,
            story,
            path,
            off,
        } => {
            // EasyWriter: blank where a negative crop widens the source (see `uncropped`).
            let (shown, crop) = super::objects::uncropped(*rect, *crop);
            let img = Draw::Image {
                rect: shown,
                media: media.clone(),
                crop,
                alpha,
                alt: String::new(),
                decorative: false,
            };
            let img = super::objects::cropped_to_shape(shape.as_deref(), *rect, img);
            // EasyWriter engine-gaps-pictures: its outline and effects, read from the picture itself (a group's members have
            // none). A change to them changes the anchor's paragraph, so the page is drawn again. The item names its block by
            // its id (engine-layout-ids).
            let at = ids.doc_path(*story, path);
            let para = at.and_then(|path| doc.para(*story, &path));
            let float = para.and_then(|p| p.object_at(*off)).and_then(|o| match o {
                InlineObject::Image {
                    media: m, float, ..
                } if m == media => Some(float),
                _ => None,
            });
            let img = match float {
                // A floating smart canvas with draws paints them in place of its fallback.
                Some(f) => {
                    // A changed smart canvas's marks, in the ink of its anchor's insertion.
                    let ins = para.and_then(|p| p.props_of_char(*off).ins);
                    let ink = super::objects::box_ink(doc, ins, opts, authors);
                    super::objects::box_group(f, *rect, opts, ink).unwrap_or_else(|| {
                        let f = picture_in(f, spin.within(outer));
                        vec![ew_scene::picture_look(img, *rect, shape.as_deref(), &f)]
                    })
                }
                None => vec![img],
            };
            spun(*spin, *rect, img, out)
        }
        Placed::Shape {
            rect,
            shape,
            spin,
            opacity,
            ..
        } => {
            let mut drawn = Vec::new();
            shape_item(*rect, shape, *spin, opts, outer, &mut drawn);
            faded(*opacity, drawn, out)
        }
        Placed::Graphic {
            rect,
            graphic,
            spin,
            ..
        } => spun(*spin, *rect, graphic_draws(doc, graphic, *rect, alpha), out),
        Placed::Clip { rect, spin, items } => {
            let mut inner = Vec::new();
            for it in items {
                item_in(
                    (doc, ids),
                    it,
                    opts,
                    authors,
                    alpha,
                    spin.within(outer),
                    &mut inner,
                );
            }
            spun(
                *spin,
                *rect,
                vec![Draw::Clip {
                    rect: *rect,
                    items: inner,
                    path: Vec::new(),
                }],
                out,
            )
        }
        Placed::Cell { .. } | Placed::Object { .. } => {}
        Placed::Lines {
            story,
            path,
            para,
            l0,
            l1,
            x,
            y,
            turn,
        } if turn.is_turned() => {
            let mut items = Vec::new();
            // The paragraph's path in the document (a page no longer in step with the body has none: drawn without it).
            let path = &ids.doc_path(*story, path).unwrap_or_default();
            lines(
                LineRender {
                    doc,
                    story: *story,
                    path,
                    pl: para,
                    range: *l0..*l1,
                    origin: (0.0, 0.0),
                    opts,
                    authors,
                    alpha,
                    down: *turn == TextDirection::Down,
                },
                &mut items,
            );
            // Link areas are axis-aligned page rectangles: turned text gets none.
            for d in &mut items {
                if let Draw::Glyphs { link, .. } = d {
                    *link = None;
                }
            }
            if *turn == TextDirection::Down {
                items = upright_east_asian(items, false);
            }
            out.push(Draw::Turned {
                x: *x,
                y: *y,
                turn: *turn,
                items,
            });
        }
        Placed::Lines {
            story,
            path,
            para,
            l0,
            l1,
            x,
            y,
            turn,
        } => {
            let path = &ids.doc_path(*story, path).unwrap_or_default();
            let asian = *turn == TextDirection::Asian270;
            let render = LineRender {
                doc,
                story: *story,
                path,
                pl: para,
                range: *l0..*l1,
                origin: (*x, *y),
                opts,
                authors,
                alpha,
                down: asian,
            };
            if asian {
                let mut items = Vec::new();
                lines(render, &mut items);
                out.extend(upright_east_asian(items, true));
            } else {
                lines(render, out);
            }
        }
    }
}

#[cfg(test)]
mod tests_clips {
    use super::*;
    use ew_doc::Path as DocPath;

    /// A cell whose area is told apart by `x`.
    fn cell(
        story: StoryRef,
        table: Vec<u32>,
        row: usize,
        cell: usize,
        clip: bool,
        x: f32,
    ) -> Placed {
        Placed::Cell {
            rect: Rect::new(x, 0.0, 1.0, 1.0),
            covered: false,
            table: DocPath(table),
            row,
            cell,
            story,
            clip,
        }
    }

    /// Which cell (by its `x`) clips a line at `path` of `story`.
    fn found(clips: &Clips, story: StoryRef, path: &[u32]) -> Option<f32> {
        cell_clip(clips, story, path).map(|r| r.x)
    }

    /// A line in a cell cut off at its edge is drawn with that cell's clip, found by path in an
    /// index built once per page: every line used to look through every clipped cell on the page,
    /// so a page of exact-height rows cost lines x cells.
    #[test]
    fn a_line_finds_its_clipped_cell_by_path() {
        let mut page = Page {
            items: vec![
                cell(StoryRef::Body, vec![0], 0, 1, false, 1.0),
                cell(StoryRef::Body, vec![2], 1, 0, true, 2.0),
            ],
            ..Default::default()
        };
        // A nested clipped cell inside the second one; the outer one comes first in the page.
        page.items
            .push(cell(StoryRef::Body, vec![2, 1, 0, 3], 0, 0, true, 3.0));
        page.footer
            .push(cell(StoryRef::Part(7), vec![0], 0, 0, true, 4.0));
        // The page's cells in header, footer, items order, as the PDF export and layout see them.
        let all: Vec<Placed> = page
            .header
            .iter()
            .chain(&page.footer)
            .chain(&page.items)
            .cloned()
            .collect();
        let clips = clipped_cells(&all);
        assert_eq!(found(&clips, StoryRef::Body, &[2, 1, 0, 0]), Some(2.0));
        assert_eq!(
            found(&clips, StoryRef::Body, &[2, 1, 0, 3, 0, 0, 1]),
            Some(2.0),
            "the first cell in page order wins, as in layout"
        );
        assert_eq!(
            found(&clips, StoryRef::Body, &[0, 0, 1, 0]),
            None,
            "that cell isn't clipped"
        );
        assert_eq!(
            found(&clips, StoryRef::Body, &[2, 0, 0, 0]),
            None,
            "another row"
        );
        assert_eq!(found(&clips, StoryRef::Part(7), &[0, 0, 0, 2]), Some(4.0));
        assert_eq!(
            found(&clips, StoryRef::Body, &[0, 0, 0, 2]),
            None,
            "another story"
        );
    }

    /// Thousands of clipped cells and as many lines: a lookup each, not a pass over the cells each.
    #[test]
    fn looking_up_many_clipped_cells_takes_linear_time() {
        let make = |n: usize| {
            (0..n)
                .map(|r| cell(StoryRef::Body, vec![0], r, 0, true, r as f32))
                .collect::<Vec<_>>()
        };
        crate::tests::linear::assert_linear_steps("clip lookups", 1000, make, |cells| {
            let clips = clipped_cells(cells);
            let hits = (0..cells.len() as u32)
                .filter(|r| cell_clip(&clips, StoryRef::Body, &[0, *r, 0, 0]).is_some())
                .count();
            assert_eq!(hits, cells.len());
        });
    }
}
