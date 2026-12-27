use std::borrow::Cow;

use ew_chart::{ChartTheme, Codes};
use ew_doc::chart::Chart;
use ew_doc::effects::Shadow;
use ew_doc::para::PictureFloat;
use ew_scene::{Effect, Group};
use kurbo::{Affine, Size};

use super::options::{BoxMarkKind, DisplayOptions};
use super::paint::{Paint, paint_for};
use super::{
    Document, Draw, Graphic, GraphicItem, GraphicKind, InlineObject, PathSeg, Rect, Rgb, ShapeKind,
    Spin, Stroke, TextAlign,
};

/// A Super chart's draws in `rect` (page coordinates): one group at the rectangle's corner with `alpha` as its opacity, laid out
/// at the rectangle's size in paper's light theme with its labels in their number formats ([`Codes`]). A chart whose table does
/// not fit, which only a hand-made record or op can hold, is drawn from a sanitized copy. graphic_draws and object_draws call
/// it.
pub(super) fn chart_draws(chart: &Chart, rect: Rect, alpha: f32) -> Vec<Draw> {
    let sanitized;
    let chart = if chart.fits_table() {
        chart
    } else {
        let mut copy = chart.clone();
        copy.sanitize();
        sanitized = copy;
        &sanitized
    };
    let size = Size::new(f64::from(rect.w), f64::from(rect.h));
    let list = ew_chart::draw_with(chart, size, &ChartTheme::LIGHT, &Codes);
    let items: Vec<Draw> = list
        .layers()
        .iter()
        .flat_map(|layer| layer.items.iter().cloned())
        .collect();
    vec![Draw::Group(
        Group {
            transform: Affine::translate((f64::from(rect.x), f64::from(rect.y))),
            opacity: alpha,
            ..Group::of(items)
        }
        .into(),
    )]
}

/// The draws of a chart or diagram inside `rect` (page coordinates): a Super chart from its model, anything else from its items.
/// The items were built for the size `g.w` × `g.h` (0: `rect`'s own size), so they are scaled to `rect`; strokes and text by
/// the mean of the two scales.
pub(super) fn graphic_draws(doc: &Document, g: &Graphic, rect: Rect, alpha: f32) -> Vec<Draw> {
    if let Some(chart) = g.chart.as_deref() {
        return chart_draws(chart, rect, alpha);
    }
    let (sx, sy) = (scale_of(rect.w, g.w), scale_of(rect.h, g.h));
    let k = (sx + sy) / 2.0;
    let inside =
        |r: &[f32; 4]| Rect::new(rect.x + r[0] * sx, rect.y + r[1] * sy, r[2] * sx, r[3] * sy);
    let mut out = Vec::with_capacity(g.items.len());
    for it in &g.items {
        match it {
            GraphicItem::Shape {
                rect: r,
                kind,
                fill,
                stroke,
                stroke_width,
            } => out.push(Draw::Shape {
                rect: inside(r),
                kind: *kind,
                fill: fill.map(Paint::solid),
                stroke: *stroke,
                stroke_width: stroke_width * k,
                effects: Default::default(),
                corner: None,
                dash: Vec::new(),
                cap: Default::default(),
                join: ew_scene::Join::Round,
                miter: 4.0,
                outline_reach: None,
            }),
            GraphicItem::Path {
                segs,
                fill,
                stroke,
                stroke_width,
            } => {
                let segs = page_segs(segs, |x, y| (rect.x + x * sx, rect.y + y * sy));
                out.push(Draw::Path {
                    segs,
                    fill: fill.map(Paint::solid),
                    stroke: *stroke,
                    stroke_width: stroke_width * k,
                    dash: Vec::new(),
                    cap: Default::default(),
                })
            }
            GraphicItem::Text { rect: r, .. } => {
                out.extend(text_glyphs(doc, inside(r), it, alpha, k))
            }
            GraphicItem::Image {
                rect: r,
                media,
                crop,
                recolor,
            } => {
                let (shown, crop) = uncropped(inside(r), *crop);
                let img = Draw::Image {
                    rect: shown,
                    media: media.clone(),
                    crop,
                    alpha,
                    alt: String::new(),
                    decorative: false,
                };
                out.push(match recolor {
                    Some(c) => Draw::Group(
                        Group {
                            effects: vec![Effect::Adjust(ew_doc::adjust::Live {
                                recolor: Some(*c),
                                ..ew_doc::adjust::Live::default()
                            })],
                            ..Group::of(vec![img])
                        }
                        .into(),
                    ),
                    None => img,
                });
            }
        }
    }
    out
}

/// Scale from the size `built` points a graphic's items were made for to `len` points; 1 when
/// the built size is unknown (0).
fn scale_of(len: f32, built: f32) -> f32 {
    if built.is_finite() && built > 0.0 && len.is_finite() {
        (len / built).max(0.0)
    } else {
        1.0
    }
}

/// Path segments mapped to page coordinates by `map`, cleaned for the rasterizer and PDF: a segment
/// with a non-finite number is dropped, and so is anything before a move (or after a broken one).
fn page_segs(segs: &[PathSeg], map: impl Fn(f32, f32) -> (f32, f32)) -> Vec<PathSeg> {
    let fin = |p: (f32, f32)| p.0.is_finite() && p.1.is_finite();
    let mut out = Vec::with_capacity(segs.len());
    let mut open = false;
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => {
                let p = map(x, y);
                open = fin(p);
                if open {
                    out.push(PathSeg::Move(p.0, p.1));
                }
            }
            PathSeg::Line(x, y) => {
                let p = map(x, y);
                if open && fin(p) {
                    out.push(PathSeg::Line(p.0, p.1));
                }
            }
            PathSeg::Cubic(a, b, c, d, e, f) => {
                let (p1, p2, p3) = (map(a, b), map(c, d), map(e, f));
                if open && fin(p1) && fin(p2) && fin(p3) {
                    out.push(PathSeg::Cubic(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1));
                }
            }
            PathSeg::Close => {
                if open {
                    out.push(PathSeg::Close);
                }
                open = false;
            }
        }
    }
    out
}

/// The draws of `shape` at `rect`, the rectangle it is drawn in, its effects turned by `spin` (all the turns it is drawn
/// inside; see [`effects_in`]). An ink stroke is left out under Review › Hide Ink. A board's native fragment draws its shape
/// through this too.
pub fn shape_draws(
    rect: Rect,
    shape: &ew_doc::shape::Shape,
    spin: Spin,
    opts: &DisplayOptions,
    out: &mut Vec<Draw>,
) {
    let effects = effects_in(shape.effects, spin);
    let turned;
    let shape = if effects == shape.effects {
        shape
    } else {
        turned = ew_doc::shape::Shape {
            effects,
            ..shape.clone()
        };
        &turned
    };
    ew_scene::shape::draws(
        &ew_scene::shape::ShapeDraw {
            shape,
            rect,
            hide_ink: opts.hide_ink,
        },
        out,
    );
}

/// `items` as one group at `opacity`, the opacity of the object they draw, when it is below 1: so a shape's fill, outline,
/// effects and text fade as one.
pub(super) fn faded(opacity: f32, items: Vec<Draw>, out: &mut Vec<Draw>) {
    if opacity < 1.0 {
        out.push(Draw::Group(
            Group {
                opacity,
                ..Group::of(items)
            }
            .into(),
        ));
    } else {
        out.extend(items);
    }
}

/// One line of a `GraphicItem::Text` in `r`, shaped in its font (the document's body font when
/// unset) and aligned horizontally, centred vertically, at its size times `k`. `None` when there is
/// nothing to draw, or the item's rectangle or size isn't a finite number (a degenerate scale:
/// `r` itself is always finite, as [`Rect::new`] makes it).
fn text_glyphs(doc: &Document, r: Rect, it: &GraphicItem, alpha: f32, k: f32) -> Option<Draw> {
    let GraphicItem::Text {
        rect,
        text,
        size,
        color,
        bold,
        align,
        font,
    } = it
    else {
        return None;
    };
    let size = *size * k;
    if !rect.iter().chain([&size]).all(|v| v.is_finite()) {
        return None;
    }
    let family = font
        .as_deref()
        .filter(|f| !f.is_empty())
        .unwrap_or(&doc.settings.minor_font);
    let size = size.clamp(1.0, 400.0);
    let resolved = ew_fonts::word::resolve(family, *bold, false);
    let face = resolved.face.get();
    let shaped = ew_fonts::shape(face, text, &[], |c| c);
    if shaped.is_empty() {
        return None;
    }
    let k = size / face.upem.max(1.0) as f32;
    let width: f32 = shaped.iter().map(|g| g.x_advance as f32 * k).sum();
    let (ascent, descent) = ew_fonts::word::line_metrics(face);
    let baseline = r.y + r.h / 2.0 + (ascent - descent) as f32 * k / 2.0;
    let mut pen = match align {
        TextAlign::Left => r.x,
        TextAlign::Center => r.x + (r.w - width) / 2.0,
        TextAlign::Right => r.x + r.w - width,
    };
    let mut glyphs = Vec::with_capacity(shaped.len());
    for g in &shaped {
        glyphs.push((
            g.gid,
            pen + g.x_offset as f32 * k,
            baseline - g.y_offset as f32 * k,
        ));
        pen += g.x_advance as f32 * k;
    }
    Some(Draw::Glyphs {
        face: resolved.face,
        size,
        glyphs,
        color: *color,
        alpha,
        synth_bold: resolved.synth_bold,
        synth_italic: false,
        text: text.clone(),
        link: None,
        ranges: Vec::new(),
        text_bg: None,
        x_scale: 1.0,
    })
}

/// The colours a pair's canvas marks draw in: its added and changed items' outlines and its removed
/// items' outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BoxInk {
    pub line: Rgb,
    pub strike: Rgb,
}

/// How wide an added or changed item's outline is, in page points: EasyWriter's 2 px.
const MARK_LINE: f32 = 1.5;
/// How far outside its item an outline's inner edge sits, in page points: EasyWriter's 1 px offset.
const MARK_GAP: f32 = 0.75;
/// How wide a removed item's dashed outline is, in page points.
const GHOST_LINE: f32 = 0.75;
/// How opaque a removed item's ghost is.
const GHOST_OPACITY: f32 = 0.35;

/// The ink of the marks of a box whose run is inserted by revision `ins`: None unless the markup shows insertions and deletions
/// and that author's changes. An assistant's suggestion on screen draws in the suggestion look; any other change, and every
/// change in print, PDF and picture exports, in the insertion's markup colour.
pub(super) fn box_ink(
    doc: &Document,
    ins: Option<u32>,
    opts: &DisplayOptions,
    authors: &super::glyphs::Authors,
) -> Option<BoxInk> {
    let r = ins?;
    let m = &opts.revisions;
    if !opts.markup || !m.insertions_deletions || !m.shows(doc, r) {
        return None;
    }
    if opts.suggestions && authors.suggests(r) {
        return Some(BoxInk {
            line: super::SUGGEST_LINE,
            strike: super::SUGGEST_STRIKE,
        });
    }
    let color = m.insert_color.unwrap_or_else(|| authors.color(r));
    Some(BoxInk {
        line: color,
        strike: color,
    })
}

/// The finished draws of the box on `float` ([`DisplayOptions::boxes`]) as one group, its frame scaled onto `rect` and
/// clipped to it; with `ink`, the marks of a changed canvas's items after it, also clipped to `rect`.
/// None for a drawing that is no box or a box with no draws, which paints its fallback picture.
pub(super) fn box_group(
    float: &ew_doc::para::Float,
    rect: Rect,
    opts: &DisplayOptions,
    ink: Option<BoxInk>,
) -> Option<Vec<Draw>> {
    float.r#box.as_ref()?;
    let placed = opts.boxes.get(float.id.0)?;
    let (sx, sy) = (scale_of(rect.w, placed.w), scale_of(rect.h, placed.h));
    let frame = kurbo::Rect::new(0.0, 0.0, f64::from(placed.w), f64::from(placed.h));
    let onto = |items: Vec<Draw>, opacity: f32| {
        Draw::Group(
            ew_scene::Group {
                transform: kurbo::Affine::translate((f64::from(rect.x), f64::from(rect.y)))
                    * kurbo::Affine::scale_non_uniform(f64::from(sx), f64::from(sy)),
                clip: Some((
                    kurbo::Shape::to_path(&frame, 0.1),
                    ew_scene::FillRule::NonZero,
                )),
                opacity,
                ..ew_scene::Group::of(items)
            }
            .into(),
        )
    };
    let mut out = vec![onto(placed.draws.clone(), 1.0)];
    let Some(ink) = ink.filter(|_| !placed.marks.is_empty()) else {
        return Some(out);
    };
    let mut marks = Vec::new();
    for m in &placed.marks {
        // The item's box on the page; line widths stay page points, whatever the canvas's scale.
        let on_page = Rect::new(
            rect.x + m.rect.x * sx,
            rect.y + m.rect.y * sy,
            m.rect.w * sx,
            m.rect.h * sy,
        );
        let (color, width, stroke, out_by) = match m.kind {
            BoxMarkKind::Added => (
                ink.line,
                MARK_LINE,
                Stroke::Solid,
                MARK_GAP + MARK_LINE / 2.0,
            ),
            BoxMarkKind::Changed => (
                ink.line,
                MARK_LINE,
                Stroke::Dashed,
                MARK_GAP + MARK_LINE / 2.0,
            ),
            BoxMarkKind::Removed => {
                marks.push(onto(m.ghost.clone(), GHOST_OPACITY));
                (ink.strike, GHOST_LINE, Stroke::Dashed, 0.0)
            }
        };
        outline(on_page, out_by, (color, width, stroke), &mut marks);
    }
    out.push(Draw::Clip {
        rect,
        items: marks,
        path: Vec::new(),
    });
    Some(out)
}

/// Four lines round `r` whose centres run `out_by` outside it.
fn outline(r: Rect, out_by: f32, (color, width, stroke): (Rgb, f32, Stroke), out: &mut Vec<Draw>) {
    let (x0, y0) = (r.x - out_by, r.y - out_by);
    let (x1, y1) = (r.x + r.w + out_by, r.y + r.h + out_by);
    for (a, b) in [
        ((x0, y0), (x1, y0)),
        ((x1, y0), (x1, y1)),
        ((x1, y1), (x0, y1)),
        ((x0, y1), (x0, y0)),
    ] {
        out.push(Draw::Line {
            x0: a.0,
            y0: a.1,
            x1: b.0,
            y1: b.1,
            width,
            color,
            stroke,
            alpha: 1.0,
            text_bg: None,
        });
    }
}

/// `items` turned by `spin` about the centre of `rect` (as they are, unturned).
pub(super) fn spun(spin: Spin, rect: Rect, items: Vec<Draw>, out: &mut Vec<Draw>) {
    if spin.is_identity() {
        out.extend(items);
    } else {
        out.push(Draw::Rotated {
            cx: rect.x + rect.w / 2.0,
            cy: rect.y + rect.h / 2.0,
            spin,
            items,
        });
    }
}

/// EasyWriter: where a picture is drawn in its frame `rect`, and its crop, when a crop is negative. A negative crop
/// widens the source past the picture's edge, and Word leaves that part of the frame blank instead of stretching the
/// picture over it (the Word fixture's Crop left -25 % and -100 %).
pub(crate) fn uncropped(rect: Rect, [l, t, r, b]: [f32; 4]) -> (Rect, [f32; 4]) {
    let span = |lo: f32, hi: f32, len: f32| {
        let whole = 1.0 - lo - hi;
        if whole <= 1e-6 || !whole.is_finite() {
            return (0.0, len);
        }
        let start = len * (-lo).max(0.0) / whole;
        (
            start,
            (len * (1.0 - (-hi).max(0.0) / whole) - start).max(0.0),
        )
    };
    let (x, w) = span(l, r, rect.w);
    let (y, h) = span(t, b, rect.h);
    (
        Rect::new(rect.x + x, rect.y + y, w, h),
        [l, t, r, b].map(|v| v.max(0.0)),
    )
}

/// EasyWriter: picture `img` in its frame `rect`, clipped to the shape it is cropped to, if any.
pub(crate) fn cropped_to_shape(
    shape: Option<&ew_doc::para::CropShape>,
    rect: Rect,
    img: Draw,
) -> Draw {
    let Some(s) = shape else { return img };
    let mut path = Vec::new();
    for (pts, _) in s.outline.placed(rect.x, rect.y, rect.w, rect.h) {
        for (i, [x, y]) in pts.iter().enumerate() {
            path.push(if i == 0 {
                PathSeg::Move(*x, *y)
            } else {
                PathSeg::Line(*x, *y)
            });
        }
        path.push(PathSeg::Close);
    }
    if path.is_empty() {
        return img;
    }
    Draw::Clip {
        rect,
        items: vec![img],
        path,
    }
}

/// A picture, shape, group or Super chart drawn in `rect` (its unturned frame), turned by its own spin about
/// the rect's centre; a group's members are turned inside it. `outer` is the spin it is already
/// drawn inside (its group's). `ink` is the ink of a changed smart canvas's marks ([`box_ink`]). Nothing for anything else.
/// A shape's own opacity is left to the caller, which fades it with what else it draws ([`faded`]).
pub(super) fn object_draws(
    o: &InlineObject,
    rect: Rect,
    outer: Spin,
    alpha: f32,
    opts: &DisplayOptions,
    ink: Option<BoxInk>,
    out: &mut Vec<Draw>,
) {
    let own = o.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
    // A smart canvas with draws paints them in place of its fallback, turned as one with its marks (bd-box.md).
    if let Some(canvas) = o
        .frame()
        .and_then(|(_, _, f)| box_group(f, rect, opts, ink))
    {
        return spun(own, rect, canvas, out);
    }
    match o {
        // EasyWriter engine-fidelity-4: a picture linked only to a file has no data the engine can read. Word reads the file;
        // where it cannot (probe linked-15), it keeps the picture's size and draws a white box with a black outline (0.72 pt
        // for a VML picture, 0.14 pt for a DrawingML one), a broken-picture icon and a line of small print, which this leaves out.
        InlineObject::Image { media, .. } if media.is_empty() => {
            let frame = Draw::Shape {
                rect,
                kind: ew_doc::para::ShapeKind::Rectangle,
                fill: Some(super::Paint::Solid(
                    ew_doc::props::Rgb(0xff, 0xff, 0xff),
                    alpha,
                )),
                stroke: Some(ew_doc::props::Rgb(0, 0, 0)),
                stroke_width: 0.72,
                effects: Default::default(),
                corner: None,
                dash: Vec::new(),
                cap: Default::default(),
                join: ew_scene::Join::Round,
                miter: 4.0,
                outline_reach: None,
            };
            spun(own, rect, vec![frame], out)
        }
        InlineObject::Image {
            media,
            crop,
            alt,
            float,
            ..
        } => {
            let decorative = o.is_decorative();
            let (shown, crop) = uncropped(rect, *crop);
            let img = Draw::Image {
                rect: shown,
                media: media.to_string(),
                crop,
                alpha,
                alt: alt.clone(),
                decorative,
            };
            let img = cropped_to_shape(float.crop_shape.as_deref(), rect, img);
            // EasyWriter engine-gaps-pictures: its outline and effects (the scene crate draws them).
            let float = picture_in(float, own.within(outer));
            let img = ew_scene::picture_look(img, rect, float.crop_shape.as_deref(), &float);
            spun(own, rect, vec![img], out)
        }
        InlineObject::Shape { shape, .. } => {
            let mut items = Vec::new();
            shape_draws(rect, shape, own.within(outer), opts, &mut items);
            match crate::shape_figure_alt(o) {
                // A described shape is one figure with its description (tagged PDF).
                Some(alt) => {
                    let mut draws = Vec::new();
                    spun(own, rect, items, &mut draws);
                    out.push(Draw::Figure {
                        alt: alt.to_string(),
                        kind: None,
                        draws,
                    })
                }
                None => spun(own, rect, items, out),
            }
        }
        InlineObject::Group { .. } => {
            let mut members = Vec::new();
            for ([x, y, w, h], c) in o.group_rects(rect.x, rect.y, rect.w, rect.h) {
                if c.frame().is_some_and(|(_, _, f)| f.hidden) {
                    continue;
                }
                let mut member = Vec::new();
                object_draws(
                    c,
                    Rect::new(x, y, w, h),
                    own.within(outer),
                    alpha,
                    opts,
                    None,
                    &mut member,
                );
                faded(c.opacity(), member, &mut members);
            }
            match o.canvas_style() {
                // A Drawing Canvas: its background and outline, then its members clipped to its
                // frame, all inside its turn.
                Some(c) => spun(
                    own,
                    rect,
                    vec![
                        canvas_background(rect, c),
                        Draw::Clip {
                            rect,
                            items: members,
                            path: Vec::new(),
                        },
                    ],
                    out,
                ),
                None => spun(own, rect, members, out),
            }
        }
        // Native ink in a group (kept opaque): drawn as drawing-level ink is, from its pictures.
        InlineObject::Graphic { graphic, .. } if graphic.kind == GraphicKind::Ink => {
            let (sx, sy) = (scale_of(rect.w, graphic.w), scale_of(rect.h, graphic.h));
            let items = graphic
                .items
                .iter()
                .filter_map(|it| match it {
                    GraphicItem::Image { rect: r, media, .. } => Some(Draw::Image {
                        rect: Rect::new(
                            rect.x + r[0] * sx,
                            rect.y + r[1] * sy,
                            r[2] * sx,
                            r[3] * sy,
                        ),
                        media: media.clone(),
                        crop: [0.0; 4],
                        alpha,
                        alt: String::new(),
                        decorative: false,
                    }),
                    _ => None,
                })
                .collect();
            spun(own, rect, items, out)
        }
        InlineObject::Graphic { graphic, .. } => {
            if let Some(chart) = graphic.chart.as_deref() {
                spun(own, rect, chart_draws(chart, rect, alpha), out)
            }
        }
        _ => {}
    }
}

/// A shape's `effects` as drawn turned by `spin` (all the turns it is drawn inside): glows and
/// soft edges turn with the shape, and so does a shadow's offset when it rotates with the shape
/// (`rotWithShape`); one that doesn't keeps its direction on the page, so its angle is turned back.
pub(crate) fn effects_in(
    effects: ew_doc::effects::ShapeEffects,
    spin: Spin,
) -> ew_doc::effects::ShapeEffects {
    let mut e = effects;
    if let Some(s) = e.shadow.as_mut().filter(|s| !s.rot_with_shape) {
        on_page(s, spin);
    }
    e
}

/// Picture `float` as drawn turned by `spin` (all the turns it is drawn inside): its shadow keeps its direction on the page,
/// whatever its `rotWithShape`.
pub(super) fn picture_in(float: &PictureFloat, spin: Spin) -> Cow<'_, PictureFloat> {
    if float.fx.shadow.is_none() || spin.is_identity() {
        return Cow::Borrowed(float);
    }
    let mut turned = float.clone();
    if let Some(s) = turned.fx.shadow.as_mut() {
        on_page(s, spin);
    }
    Cow::Owned(turned)
}

/// Shadow `s` with its angle turned back by `spin`, so that drawn turned by `spin` it keeps its direction on the page.
fn on_page(s: &mut Shadow, spin: Spin) {
    if spin.is_identity() {
        return;
    }
    let a = s.angle.to_radians();
    let (dx, dy) = spin.unapply(0.0, 0.0, a.cos(), a.sin());
    s.angle = ew_geom::normalize_degrees(dy.atan2(dx).to_degrees());
}

/// Where inline object `obj` is drawn, given its cluster's box (`adv` × `obj_h` standing on the
/// baseline at `cx`): inside the room kept for its effects.
/// A rotated one's unrotated frame, centred in that room.
pub(crate) fn inline_rect(
    obj: Option<&InlineObject>,
    cx: f32,
    base: f32,
    adv: f32,
    obj_h: f32,
) -> Rect {
    let frame = obj.and_then(InlineObject::frame);
    let [l, t, r, b] = frame.map_or([0.0; 4], |(_, _, float)| float.effect_extent());
    let room = Rect::new(
        cx + l,
        base - obj_h + t,
        (adv - l - r).max(0.0),
        (obj_h - t - b).max(0.0),
    );
    let Some((w, h, float)) = frame.filter(|(_, _, f)| f.rot != 0.0) else {
        return room;
    };
    // The room is the rotated bounds of the frame: undo the rotation.
    let (w, h) = (
        ew_geom::finite(w).clamp(1.0, 4000.0),
        ew_geom::finite(h).clamp(1.0, 4000.0),
    );
    let (bw, _) = float.spin().extent(w, h);
    let k = if bw > 0.0 { room.w / bw } else { 1.0 };
    let (fw, fh) = (w * k, h * k);
    Rect::new(
        room.x + (room.w - fw) / 2.0,
        room.y + (room.h - fh) / 2.0,
        fw,
        fh,
    )
}

/// A Drawing Canvas's background and outline over its frame `rect`.
fn canvas_background(rect: Rect, c: &ew_doc::para::CanvasStyle) -> Draw {
    Draw::Shape {
        rect,
        kind: ShapeKind::Rectangle,
        fill: c.fill.as_ref().and_then(|f| paint_for(f, rect)),
        stroke: c.stroke,
        stroke_width: c.stroke_width,
        effects: Default::default(),
        corner: None,
        dash: Vec::new(),
        cap: Default::default(),
        join: ew_scene::Join::Round,
        miter: 4.0,
        outline_reach: None,
    }
}

#[cfg(test)]
mod uncropped_tests {
    use super::{Affine, Chart, Draw, Group, chart_draws, uncropped};
    use ew_doc::chart::{Grouping, Kind};
    use ew_geom::Rect;

    /// One group translated to the rectangle's corner, `alpha` its opacity, holding the chart's draws.
    #[test]
    fn a_super_chart_is_one_group_at_its_rectangles_corner() {
        let chart = Chart::sample(Kind::Column(Grouping::Standard));
        let draws = chart_draws(&chart, Rect::new(10.0, 20.0, 200.0, 150.0), 0.5);
        let groups: Vec<&Group> = draws
            .iter()
            .filter_map(|d| match d {
                Draw::Group(g) => Some(&**g),
                _ => None,
            })
            .collect();
        assert_eq!((draws.len(), groups.len()), (1, 1), "{draws:?}");
        let group = groups[0];
        assert!(!group.items.is_empty(), "the chart's draws");
        assert_eq!(group.transform, Affine::translate((10.0, 20.0)));
        assert_eq!(group.opacity, 0.5);
    }

    /// An object drawn alone (a drag's preview, a chart pictured for an export) draws a Super chart; a Word chart's graphic,
    /// drawn from the document's items on its page, draws nothing there.
    #[test]
    fn an_object_drawn_alone_draws_a_super_chart() {
        use ew_doc::graphic::Graphic;
        use ew_doc::para::InlineObject;
        use std::sync::Arc;
        let object = |graphic: Graphic| InlineObject::Graphic {
            w: 200.0,
            h: 150.0,
            alt: String::new(),
            float: Default::default(),
            graphic: Arc::new(graphic),
        };
        let draw = |o: &InlineObject| {
            crate::display::object_display(
                &ew_doc::Document::new(),
                &crate::Page::default(),
                o,
                Rect::new(0.0, 0.0, 200.0, 150.0),
                None,
                &Default::default(),
            )
        };
        let chart = object(Graphic::of_chart(Chart::sample(Kind::Column(
            Grouping::Standard,
        ))));
        assert!(!draw(&chart).is_empty(), "the chart is drawn");
        assert!(draw(&object(Graphic::default())).is_empty());
    }

    /// A crop of -25 % on the left leaves a fifth of the frame blank there (the source is 1.25 wide); -100 % half.
    #[test]
    fn negative_crops_leave_the_frame_blank_beside_the_picture() {
        let (r, c) = uncropped(Rect::new(0.0, 0.0, 100.0, 50.0), [-0.25, 0.0, 0.0, 0.0]);
        assert!(
            (r.x - 20.0).abs() < 1e-4 && (r.w - 80.0).abs() < 1e-4 && r.h == 50.0,
            "{r:?}"
        );
        assert_eq!(c, [0.0; 4]);
        let (r, _) = uncropped(Rect::new(10.0, 0.0, 100.0, 50.0), [-1.0, 0.0, 0.0, 0.0]);
        assert!(
            (r.x - 60.0).abs() < 1e-4 && (r.w - 50.0).abs() < 1e-4,
            "{r:?}"
        );
        // Positive crops are left to the picture's own crop.
        let (r, c) = uncropped(Rect::new(0.0, 0.0, 100.0, 50.0), [0.1, 0.0, 0.2, 0.0]);
        assert_eq!(
            (r, c),
            (Rect::new(0.0, 0.0, 100.0, 50.0), [0.1, 0.0, 0.2, 0.0])
        );
    }
}
