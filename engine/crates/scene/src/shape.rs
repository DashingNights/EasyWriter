//! Shapes as display items: [`draws`] is the one place a shape becomes them, for every product that draws one.

use kurbo::{Affine, BezPath, PathEl, Point, Shape as _};
use ew_doc::connector::LineCap;
use ew_doc::fill::{Fill, PatternFill, PictureFill};
use ew_doc::graphic::PathSeg;
use ew_doc::line_dash::LineDash;
use ew_doc::para::ShapeKind;
use ew_doc::props::Rgb;
use ew_doc::shape::{self as model, Geometry, Layer, LineEnd, Lines, Shape, StrokePosition};
use ew_geom::Rect;
use ew_shape::{End, Outline, PartFill};

pub use ew_shape::kind_bleed;

use crate::{Blend, Cap, Draw, FillRule, Group, Join, Paint, Pen, VectorPath};

/// A shape and where it is drawn.
pub struct ShapeDraw<'a> {
    pub shape: &'a Shape,
    /// Where it is drawn, at its drawn size: a group member's is its own box stretched by the group.
    pub rect: Rect,
    /// Review › Hide Ink: a shape of ink draws nothing.
    pub hide_ink: bool,
}

/// The connector presets, each drawn as one path of its outline.
const CONNECTORS: [&str; 9] = [
    "straightConnector1",
    "bentConnector2",
    "bentConnector3",
    "bentConnector4",
    "bentConnector5",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
];

/// How far a stroke `width` points wide reaches past its path: half its width, times the mitre limit for a mitre join.
pub fn stroke_reach(width: f32, join: Join, miter: f32) -> f32 {
    match join {
        Join::Miter => width / 2.0 * miter,
        Join::Round | Join::Bevel => width / 2.0,
    }
}

/// `d.shape`'s display items in `d.rect`, appended to `out` by the first route that can draw it. Plain: a native kind as a
/// [`Draw::Shape`], and with no shadow, glow or soft edge a connector as one [`Draw::Path`] and straight chains path by
/// path as [`Draw::Ink`] and [`Draw::Path`]. Kind path: a native kind's fill and effects as a [`Draw::Shape`] with its
/// outline's paints as vector items above. General: each part's fills and stroke paints as vector items, under the
/// shadow and glow cast from a copy of them. The heads its stroke names follow the stroke items.
pub fn draws(d: &ShapeDraw, out: &mut Vec<Draw>) {
    let ShapeDraw {
        shape,
        rect,
        hide_ink,
    } = *d;
    if hide_ink && matches!(&shape.geometry, Geometry::Lines(l) if l.ink.is_some()) {
        return;
    }
    let s = &shape.stroke;
    let fills = visible(&shape.fills);
    let paints = visible(&s.paints);
    let one_fill = fills.len() <= 1 && fills.iter().all(|l| l.blend == model::Blend::Normal);
    let fill = fills.first().and_then(|l| paint_for(&l.paint, rect));
    let one_paint = |ok: fn(&Fill) -> bool| match paints.as_slice() {
        [] => Some(None),
        [l] if l.blend == model::Blend::Normal && ok(&l.paint) => Some(Some(&l.paint)),
        _ => None,
    };
    let native = ew_shape::native_kind(shape, [rect.w, rect.h]).filter(|_| one_fill);
    if let Some(kind) = native {
        // The painter never fills a line kind.
        let kind_fill = fill.clone().filter(|_| !kind.0.is_open());
        let centred = s.position == StrokePosition::Center;
        match one_paint(|f| opaque(f) || matches!(f, Fill::Pattern(_))) {
            Some(None) => return plain_kind(shape, rect, kind, kind_fill, None, out),
            Some(paint) if centred => return plain_kind(shape, rect, kind, kind_fill, paint, out),
            _ if centred || !fills.is_empty() => {
                return kind_outline(shape, rect, kind, kind_fill, &paints, out);
            }
            _ => {}
        }
    }
    let fx = shape.effects.sanitized();
    let plain = fx.shadow.is_none() && fx.glow.is_none() && fx.soft_edge.is_none();
    match &shape.geometry {
        Geometry::Preset(p)
            if plain && CONNECTORS.contains(&p.name.as_str()) && s.join == model::Join::Round =>
        {
            if let Some(paint) = one_paint(opaque) {
                return plain_connector(shape, rect, paint.map(Fill::main_color), out);
            }
        }
        Geometry::Lines(lines)
            if plain
                && one_fill
                && s.position == StrokePosition::Center
                && s.join == model::Join::Round
                && !rounded(&shape.corners) =>
        {
            if let Some(paint) = one_paint(|f| matches!(f, Fill::Solid { .. }))
                && plain_lines(lines, shape, rect, fill, paint, out)
            {
                return;
            }
        }
        _ => {}
    }
    general(shape, rect, &fills, &paints, out);
}

/// The plain route's native kind: a [`Draw::Shape`] with its stroke, a patterned outline's vector item over it, then the
/// heads as paths.
fn plain_kind(
    shape: &Shape,
    rect: Rect,
    (kind, corner): (ShapeKind, Option<u32>),
    fill: Option<Paint>,
    paint: Option<&Fill>,
    out: &mut Vec<Draw>,
) {
    let s = &shape.stroke;
    let width = s.width as f32;
    let (color, pattern) = match paint {
        Some(Fill::Pattern(p)) => (None, Some(p)),
        Some(f) => (Some(f.main_color()), None),
        None => (None, None),
    };
    out.push(Draw::Shape {
        rect,
        kind,
        fill,
        stroke: color,
        stroke_width: width,
        dash: s.dash.pattern(width),
        cap: s.cap,
        effects: shape.effects,
        corner,
        join: join_of(s.join),
        miter: s.miter,
        outline_reach: None,
    });
    if let Some(p) = pattern {
        let width = width.clamp(0.25, 200.0);
        let pen = Pen {
            paint: pattern_paint(p, (rect.x, rect.y)),
            dash: s.dash.pattern(width),
            ..Pen::solid(Rgb::BLACK, width)
        };
        let path = kind_path_in(kind, rect, corner);
        out.push(vector(path, FillRule::NonZero, None, Some(pen)));
    }
    if let Some(paint) = paint.and_then(|f| paint_for(f, rect))
        && names_a_head(s)
    {
        let ends = outline_in(shape, rect).ends;
        out.extend(heads(s, &ends).map(|h| head_path(&h, paint.clone())));
    }
}

/// The kind path route: the kind's fill and effects with `outline_reach`, its outline's paints over the kind's path (none
/// after a soft edge on a fill, which the painter draws no outline over), then the heads.
fn kind_outline(
    shape: &Shape,
    rect: Rect,
    (kind, corner): (ShapeKind, Option<u32>),
    fill: Option<Paint>,
    paints: &[&Layer],
    out: &mut Vec<Draw>,
) {
    let s = &shape.stroke;
    let path = kind_path_in(kind, rect, corner);
    let position = position_on(&path, s.position);
    let width = line_width(s.width);
    let soft = shape.effects.soft_edge.is_some() && fill.is_some();
    out.push(Draw::Shape {
        rect,
        kind,
        fill,
        stroke: None,
        stroke_width: 0.0,
        dash: Vec::new(),
        cap: s.cap,
        effects: shape.effects,
        corner,
        join: join_of(s.join),
        miter: s.miter,
        outline_reach: Some(match position {
            StrokePosition::Center => width / 2.0,
            StrokePosition::Outside => width,
            StrokePosition::Inside => 0.0,
        }),
    });
    if !soft {
        outline_items(&path, FillRule::NonZero, position, s, paints, rect, out);
    }
    if names_a_head(s) {
        vector_heads(s, &outline_in(shape, rect).ends, paints, rect, out);
    }
}

/// The plain route's connector: one path of its outline, then its heads as paths.
fn plain_connector(shape: &Shape, rect: Rect, color: Option<Rgb>, out: &mut Vec<Draw>) {
    let s = &shape.stroke;
    let outline = outline_in(shape, rect);
    let mut path = BezPath::new();
    for part in outline.parts.iter().filter(|p| p.stroked) {
        path.extend(part.path.iter());
    }
    let width = line_width(s.width);
    out.push(Draw::Path {
        segs: segs_of(&path),
        fill: None,
        stroke: color,
        stroke_width: width,
        dash: s.dash.pattern(width),
        cap: s.cap,
    });
    if let Some(c) = color {
        out.extend(heads(s, &outline.ends).map(|h| head_path(&h, Paint::solid(c))));
    }
}

/// The plain route's straight chains, path by path: ink, or an open path in a shape with no fill, as a [`Draw::Ink`] with
/// its heads before it while its cap is round and its dash solid; any other path as a [`Draw::Path`] with its heads after
/// it while its paint is opaque. False, with nothing drawn, when a path is neither.
fn plain_lines(
    lines: &Lines,
    shape: &Shape,
    rect: Rect,
    fill: Option<Paint>,
    paint: Option<&Fill>,
    out: &mut Vec<Draw>,
) -> bool {
    let s = &shape.stroke;
    let (color, alpha) = match paint {
        Some(Fill::Solid {
            color,
            transparency,
        }) => (Some(*color), 1.0 - transparency / 100.0),
        _ => (None, 1.0),
    };
    let width = s.width as f32;
    let path_width = line_width(s.width);
    let as_ink = s.cap == LineCap::Round && s.dash == LineDash::Solid;
    let outline = ew_shape::outline(shape, rect.w, rect.h);
    let to_rect = Affine::translate((f64::from(rect.x), f64::from(rect.y)));
    let mut ends = outline.ends.iter().peekable();
    let mut items = Vec::new();
    for part in &outline.parts {
        let (pts, closed) = points(&part.path);
        // The outline's ends come part by part, a start at its first point and an end at its last.
        let mut mine = Vec::new();
        if let (false, Some(first), Some(last)) = (closed, pts.first(), pts.last()) {
            let at = |p: Point, start: bool| {
                move |e: &&End| e.start == start && e.tip == [p.x as f32, p.y as f32]
            };
            mine.extend(ends.next_if(at(*first, true)).map(|e| moved_end(e, rect)));
            mine.extend(ends.next_if(at(*last, false)).map(|e| moved_end(e, rect)));
        }
        let part_heads: Vec<Draw> = match color {
            Some(c) => heads(s, &mine)
                .map(|h| head_path(&h, Paint::solid(c)))
                .collect(),
            None => Vec::new(),
        };
        if (lines.ink.is_some() || (!closed && fill.is_none())) && as_ink {
            let Some(color) = color else { continue };
            items.extend(part_heads);
            let mut pts: Vec<(f32, f32)> = pts
                .iter()
                .map(|p| to_rect * *p)
                .map(|p| (p.x as f32, p.y as f32))
                .collect();
            if closed && let Some(first) = pts.first().copied() {
                pts.push(first);
            }
            items.push(Draw::Ink {
                pts,
                color,
                width: width.clamp(0.25, 200.0),
                alpha,
            });
        } else if alpha >= 1.0 {
            items.push(Draw::Path {
                segs: segs_of(&(to_rect * part.path.clone())),
                fill: if closed { fill.clone() } else { None },
                stroke: color,
                stroke_width: path_width,
                dash: s.dash.pattern(path_width),
                cap: s.cap,
            });
            items.extend(part_heads);
        } else {
            return false;
        }
    }
    out.append(&mut items);
    true
}

/// The general route: each part's visible fills, then its stroke paints, as vector items under the part's rule, then the
/// heads. A shadow and a glow are cast from a copy of those items in an effects-only group under them. A soft edge on a
/// fill fades the fills in one group and draws no stroke items, as on a native kind.
fn general(shape: &Shape, rect: Rect, fills: &[&Layer], paints: &[&Layer], out: &mut Vec<Draw>) {
    let s = &shape.stroke;
    let outline = outline_in(shape, rect);
    let mut parts: Vec<(Vec<Draw>, Vec<Draw>)> = Vec::with_capacity(outline.parts.len());
    for part in &outline.parts {
        let rule = rule_of(part.rule);
        let own;
        let layers = match &part.fill {
            PartFill::Shape => fills,
            PartFill::None => &[][..],
            PartFill::Own(layers) => {
                own = visible(layers);
                &own[..]
            }
        };
        let (mut filled, mut stroked) = (Vec::new(), Vec::new());
        for l in layers {
            if let Some(paint) = paint_for(&l.paint, rect) {
                blended(
                    vector(part.path.clone(), rule, Some(paint), None),
                    l.blend,
                    &mut filled,
                );
            }
        }
        if part.stroked {
            let position = position_on(&part.path, s.position);
            outline_items(&part.path, rule, position, s, paints, rect, &mut stroked);
        }
        parts.push((filled, stroked));
    }
    let mut heads = Vec::new();
    vector_heads(s, &outline.ends, paints, rect, &mut heads);
    let fx = shape.effects.sanitized();
    let cast = crate::picture::cast(&fx);
    if !cast.is_empty() {
        let copy: Vec<Draw> = parts
            .iter()
            .flat_map(|(filled, stroked)| filled.iter().chain(stroked))
            .chain(&heads)
            .cloned()
            .collect();
        if !copy.is_empty() {
            out.push(Draw::Group(
                Group {
                    effects: cast,
                    effects_only: true,
                    ..Group::of(copy)
                }
                .into(),
            ));
        }
    }
    match fx
        .soft_edge
        .filter(|_| parts.iter().any(|(filled, _)| !filled.is_empty()))
    {
        Some(radius) => out.push(Draw::Group(
            Group {
                effects: vec![crate::picture::soft_edge(radius, rect)],
                ..Group::of(parts.into_iter().flat_map(|(filled, _)| filled).collect())
            }
            .into(),
        )),
        None => {
            for (filled, stroked) in parts {
                out.extend(filled);
                out.extend(stroked);
            }
        }
    }
    out.extend(heads);
}

/// `paints` along `path`, each a vector item, the width held as a [`Draw::Path`]'s. Inside or outside the path the stroke
/// is twice as wide, clipped to the path or to what lies outside it.
fn outline_items(
    path: &BezPath,
    rule: FillRule,
    position: StrokePosition,
    s: &model::Stroke,
    paints: &[&Layer],
    rect: Rect,
    out: &mut Vec<Draw>,
) {
    let width = line_width(s.width);
    let pen_width = match position {
        StrokePosition::Center => width,
        StrokePosition::Inside | StrokePosition::Outside => 2.0 * width,
    };
    let mut items = Vec::new();
    for l in paints {
        if let Some(paint) = paint_for(&l.paint, rect) {
            let pen = Pen {
                paint,
                width: pen_width,
                join: join_of(s.join),
                cap: cap_of(s.cap),
                miter: s.miter,
                dash: s.dash.pattern(width),
                dash_offset: 0.0,
            };
            blended(
                vector(path.clone(), rule, None, Some(pen)),
                l.blend,
                &mut items,
            );
        }
    }
    let clip = match position {
        _ if items.is_empty() => return,
        StrokePosition::Center => return out.append(&mut items),
        StrokePosition::Inside => (path.clone(), rule),
        StrokePosition::Outside => {
            let reach = f64::from(stroke_reach(pen_width, join_of(s.join), s.miter));
            let mut clip = path.bounding_box().inflate(reach, reach).to_path(0.1);
            clip.extend(path.iter());
            (clip, FillRule::EvenOdd)
        }
    };
    out.push(Draw::Group(
        Group {
            clip: Some(clip),
            ..Group::of(items)
        }
        .into(),
    ));
}

/// `position` as it reads on `path`: on a path with an open subpath the stroke is centred.
fn position_on(path: &BezPath, position: StrokePosition) -> StrokePosition {
    let (mut subpaths, mut closed) = (0, 0);
    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) => subpaths += 1,
            PathEl::ClosePath => closed += 1,
            _ => {}
        }
    }
    if subpaths == closed {
        position
    } else {
        StrokePosition::Center
    }
}

/// The heads `s` names at `ends`.
fn heads<'a>(s: &'a model::Stroke, ends: &'a [End]) -> impl Iterator<Item = BezPath> + 'a {
    ends.iter().filter_map(|e| {
        let kind = if e.start { s.start } else { s.end };
        ew_shape::head(e, kind, s.width as f32)
    })
}

/// Each head `s` names at `ends`, filled with each of `paints` in turn.
fn vector_heads(
    s: &model::Stroke,
    ends: &[End],
    paints: &[&Layer],
    rect: Rect,
    out: &mut Vec<Draw>,
) {
    for head in heads(s, ends) {
        for l in paints {
            if let Some(paint) = paint_for(&l.paint, rect) {
                let item = vector(head.clone(), FillRule::NonZero, Some(paint), None);
                blended(item, l.blend, out);
            }
        }
    }
}

/// A head as the plain route draws it: a path filled with `paint` and no outline.
fn head_path(head: &BezPath, paint: Paint) -> Draw {
    Draw::Path {
        segs: segs_of(head),
        fill: Some(paint),
        stroke: None,
        stroke_width: 0.0,
        dash: Vec::new(),
        cap: LineCap::default(),
    }
}

fn names_a_head(s: &model::Stroke) -> bool {
    s.start != LineEnd::None || s.end != LineEnd::None
}

/// `shape`'s outline made at `rect`'s size and moved into it.
fn outline_in(shape: &Shape, rect: Rect) -> Outline {
    let mut outline = ew_shape::outline(shape, rect.w, rect.h);
    let to_rect = Affine::translate((f64::from(rect.x), f64::from(rect.y)));
    for part in &mut outline.parts {
        part.path.apply_affine(to_rect);
    }
    for end in &mut outline.ends {
        *end = moved_end(end, rect);
    }
    outline
}

fn moved_end(e: &End, rect: Rect) -> End {
    End {
        tip: [e.tip[0] + rect.x, e.tip[1] + rect.y],
        ..*e
    }
}

/// Native `kind`'s figure in `rect`.
fn kind_path_in(kind: ShapeKind, rect: Rect, corner: Option<u32>) -> BezPath {
    crate::shape_path(kind, crate::kurbo_rect(&rect), corner)
}

/// The points of a path of straight chains, and whether it closes.
fn points(path: &BezPath) -> (Vec<Point>, bool) {
    let mut pts = Vec::new();
    let mut closed = false;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p)
            | PathEl::LineTo(p)
            | PathEl::QuadTo(_, p)
            | PathEl::CurveTo(_, _, p) => pts.push(p),
            PathEl::ClosePath => closed = true,
        }
    }
    (pts, closed)
}

/// `path` as display path segments, a quadratic raised to a cubic.
fn segs_of(path: &BezPath) -> Vec<PathSeg> {
    let f = |v: f64| v as f32;
    let mut at = Point::ZERO;
    let mut segs = Vec::with_capacity(path.elements().len());
    for el in path.elements() {
        segs.push(match *el {
            PathEl::MoveTo(p) => PathSeg::Move(f(p.x), f(p.y)),
            PathEl::LineTo(p) => PathSeg::Line(f(p.x), f(p.y)),
            PathEl::QuadTo(q, p) => {
                let (a, b) = (at.lerp(q, 2.0 / 3.0), p.lerp(q, 2.0 / 3.0));
                PathSeg::Cubic(f(a.x), f(a.y), f(b.x), f(b.y), f(p.x), f(p.y))
            }
            PathEl::CurveTo(a, b, p) => {
                PathSeg::Cubic(f(a.x), f(a.y), f(b.x), f(b.y), f(p.x), f(p.y))
            }
            PathEl::ClosePath => PathSeg::Close,
        });
        if let Some(p) = el.end_point() {
            at = p;
        }
    }
    segs
}

fn vector(path: BezPath, rule: FillRule, fill: Option<Paint>, pen: Option<Pen>) -> Draw {
    Draw::Vector(Box::new(VectorPath {
        path,
        rule,
        fill,
        pen,
    }))
}

/// `item` appended to `out`, inside a group that mixes it by `blend` unless that is Normal.
fn blended(item: Draw, blend: model::Blend, out: &mut Vec<Draw>) {
    out.push(match blend_of(blend) {
        Blend::Normal => item,
        blend => Draw::Group(
            Group {
                blend,
                ..Group::of(vec![item])
            }
            .into(),
        ),
    });
}

fn visible(layers: &[Layer]) -> Vec<&Layer> {
    layers.iter().filter(|l| !l.hidden).collect()
}

fn opaque(f: &Fill) -> bool {
    matches!(f, Fill::Solid { transparency, .. } if *transparency <= 0.0)
}

fn rounded(c: &model::Corners) -> bool {
    c.radius > 0.0 || c.each.is_some_and(|each| each.iter().any(|r| *r > 0.0))
}

/// A stroke's width as the painter holds a path's: 0.25 to 200 points, and 0.75 when it is not a finite width above 0.
fn line_width(width: f64) -> f32 {
    let w = width as f32;
    if w.is_finite() && w > 0.0 {
        w.clamp(0.25, 200.0)
    } else {
        0.75
    }
}

fn join_of(j: model::Join) -> Join {
    match j {
        model::Join::Round => Join::Round,
        model::Join::Bevel => Join::Bevel,
        model::Join::Miter => Join::Miter,
    }
}

fn cap_of(c: LineCap) -> Cap {
    match c {
        LineCap::Flat => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    }
}

fn rule_of(r: model::FillRule) -> FillRule {
    match r {
        model::FillRule::NonZero => FillRule::NonZero,
        model::FillRule::EvenOdd => FillRule::EvenOdd,
    }
}

fn blend_of(b: model::Blend) -> Blend {
    match b {
        model::Blend::Normal => Blend::Normal,
        model::Blend::Multiply => Blend::Multiply,
        model::Blend::Screen => Blend::Screen,
        model::Blend::Overlay => Blend::Overlay,
        model::Blend::Darken => Blend::Darken,
        model::Blend::Lighten => Blend::Lighten,
        model::Blend::ColorDodge => Blend::ColorDodge,
        model::Blend::ColorBurn => Blend::ColorBurn,
        model::Blend::HardLight => Blend::HardLight,
        model::Blend::SoftLight => Blend::SoftLight,
        model::Blend::Difference => Blend::Difference,
        model::Blend::Exclusion => Blend::Exclusion,
        model::Blend::Hue => Blend::Hue,
        model::Blend::Saturation => Blend::Saturation,
        model::Blend::Color => Blend::Color,
        model::Blend::Luminosity => Blend::Luminosity,
    }
}

/// How shape fill `fill` paints the shape's frame `frame` (#1500). A linear gradient runs across
/// the frame at its angle (`scaled`: the angle of the frame squashed to a square); a path
/// gradient runs from the centre of its focus rectangle out to the farthest corner, drawn
/// circular whatever its outline (rectangular and shape-following ones are approximated).
/// `tileRect` and `flip` are kept but not drawn. `None` for no fill.
pub fn paint_for(fill: &Fill, frame: Rect) -> Option<Paint> {
    use ew_doc::fill::GradientKind;
    let g = match fill.sanitized()? {
        Fill::Solid {
            color,
            transparency,
        } => return Some(Paint::Solid(color, 1.0 - transparency / 100.0)),
        Fill::Gradient(g) => g,
        Fill::Picture(p) => return Some(picture_paint(&p, frame)),
        Fill::Pattern(p) => return Some(pattern_paint(&p, (frame.x, frame.y))),
    };
    let stops = g
        .stops
        .iter()
        .map(|s| (s.pos / 100.0, s.color, 1.0 - s.transparency / 100.0))
        .collect();
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    Some(match g.kind {
        GradientKind::Linear { angle, scaled } => {
            let (s, c) = angle.to_radians().sin_cos();
            // Scaled: the isolines of the square's gradient stretched with the frame.
            let (dx, dy) = if scaled && frame.w > 0.0 && frame.h > 0.0 {
                (c / frame.w, s / frame.h)
            } else {
                (c, s)
            };
            let len = dx.hypot(dy);
            let (dx, dy) = if len > 0.0 && len.is_finite() {
                (dx / len, dy / len)
            } else {
                (1.0, 0.0)
            };
            let half = (frame.w * dx.abs() + frame.h * dy.abs()) / 2.0;
            Paint::Linear {
                p0: (cx - dx * half, cy - dy * half),
                p1: (cx + dx * half, cy + dy * half),
                stops,
            }
        }
        GradientKind::Path {
            focus: [l, t, r, b],
            ..
        } => {
            let x0 = frame.x + frame.w * l / 100.0;
            let x1 = frame.right() - frame.w * r / 100.0;
            let y0 = frame.y + frame.h * t / 100.0;
            let y1 = frame.bottom() - frame.h * b / 100.0;
            let c = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let corners = [
                (frame.x, frame.y),
                (frame.right(), frame.y),
                (frame.x, frame.bottom()),
                (frame.right(), frame.bottom()),
            ];
            let r = corners
                .iter()
                .map(|(x, y)| (x - c.0).hypot(y - c.1))
                .fold(0.0f32, f32::max);
            Paint::Radial {
                c,
                r: r.max(0.01),
                stops,
            }
        }
    })
}

/// EasyWriter engine-gaps-shapes: a picture fill stretched over `frame`, or a texture repeated at its own size from the
/// frame's top left (stretched when its size is not known).
// ponytail: the fill's transparency is kept and saved but not drawn (Paint::Image has no opacity); fade it when a
// see-through picture fill matters.
fn picture_paint(p: &PictureFill, frame: Rect) -> Paint {
    let [w, h] = p.size;
    let tiled = p.tile && w > 0.0 && h > 0.0;
    let rect = if tiled {
        [frame.x, frame.y, w, h]
    } else {
        [frame.x, frame.y, frame.w, frame.h]
    };
    Paint::Image {
        media: p.media.clone(),
        rect,
        repeat: tiled,
    }
}

/// Points a pattern's cell spans: its 8 pixels at 96 dpi, as Word draws a preset pattern at 100%.
pub const PATTERN_CELL: f32 = 6.0;

/// EasyWriter engine-gaps-shapes: preset pattern `p` repeated from page point `at` (the shape's or page's top left): the
/// background colour over the cell, the set bits in the foreground colour.
pub fn pattern_paint(p: &PatternFill, at: (f32, f32)) -> Paint {
    let bits = ew_doc::fill::pattern_bits(&p.preset)
        .unwrap_or([0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa]);
    let px = f64::from(PATTERN_CELL) / 8.0;
    let (x0, y0) = (f64::from(at.0), f64::from(at.1));
    let cell = kurbo::Rect::new(x0, y0, x0 + 8.0 * px, y0 + 8.0 * px).to_path(0.1);
    let mut ink = BezPath::new();
    for (y, row) in bits.iter().enumerate() {
        for x in (0..8).filter(|x| row >> x & 1 == 1) {
            let (l, t) = (x0 + x as f64 * px, y0 + y as f64 * px);
            ink.extend(kurbo::Rect::new(l, t, l + px, t + px).path_elements(0.1));
        }
    }
    let shape = |path, c| vector(path, FillRule::NonZero, Some(Paint::solid(c)), None);
    let mut items = vec![shape(cell, p.bg)];
    if !ink.elements().is_empty() {
        items.push(shape(ink, p.fg));
    }
    Paint::Pattern {
        cell: [at.0, at.1, PATTERN_CELL, PATTERN_CELL],
        items,
    }
}

/// Golden lines of shapes' display lists, which the corpus tests in doc-layout, the board and the deck compare a drawing with.
#[doc(hidden)]
pub mod golden {
    use std::collections::BTreeMap;

    use ew_doc::graphic::PathSeg;
    use ew_doc::para::ShapeKind;

    use crate::{Draw, Effect};

    /// A change of drawing a corpus entry may show against its golden, named by what it does.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Change {
        /// A preset or custom geometry that is not native draws its true curves in place of 8-step polylines.
        TrueCurves,
        /// A gradient outline whose main colour is still the stroke colour draws as its gradient.
        GradientOutline,
        /// A line alpha from the file is drawn on a closed or filled outline.
        LineAlphaOnClosed,
        /// A document preset whose own size was changed draws the outline made at its new size.
        ResizedPresetRemade,
        /// A preset part marked unstroked is no longer outlined.
        UnstrokedPartBare,
        /// A patterned outline whose foreground is not the stroke colour draws as the solid colour.
        StalePatternSolid,
        /// A board path of more than 5,000 points draws to its end.
        LongBoardPathWhole,
        /// A preset moved from a page to a board and resized there draws the outline made at its new size.
        BoardResizeRemade,
        /// An open path that is no line kind draws the head at its start where its file names one.
        StartHead,
        /// A line that is neither level nor upright draws its heads on its own two ends.
        HeadsOnTheLine,
        /// A native kind whose hand-written figure differs from its preset's definition draws the definition.
        DefinitionFigure,
        /// An open path that is not ink draws its line's cap and its dash.
        OpenPathCapAndDash,
        /// A PDF strokes an outline with the join the screen strokes it with.
        PdfJoin,
        /// A preset whose one filled path holds several subpaths fills them as one area.
        PresetHoles,
        /// A preset drawn from its definition in a group stretched more one way than the other draws the outline made at its
        /// drawn size.
        GroupedPresetAtDrawnSize,
        /// A native kind with open stroked subpaths draws the heads its line names.
        KindOpenEndHeads,
        /// A preset, a custom geometry or a connector that is not drawn as a native kind draws its shadow, glow and soft
        /// edge.
        OutlineEffects,
    }

    impl Change {
        /// Every change, in the design's order.
        pub const ALL: [Change; 17] = [
            Change::TrueCurves,
            Change::GradientOutline,
            Change::LineAlphaOnClosed,
            Change::ResizedPresetRemade,
            Change::UnstrokedPartBare,
            Change::StalePatternSolid,
            Change::LongBoardPathWhole,
            Change::BoardResizeRemade,
            Change::StartHead,
            Change::HeadsOnTheLine,
            Change::DefinitionFigure,
            Change::OpenPathCapAndDash,
            Change::PdfJoin,
            Change::PresetHoles,
            Change::GroupedPresetAtDrawnSize,
            Change::KindOpenEndHeads,
            Change::OutlineEffects,
        ];
    }

    /// One case of a corpus: its name, its display items and the changes it may show.
    pub struct Entry {
        pub name: String,
        pub items: Vec<Draw>,
        pub tags: Vec<Change>,
    }

    /// The marker an ignored printing test puts before each golden line, so the lines can be taken out of cargo's output.
    pub const MARK: &str = "GOLDEN ";

    /// The golden line of `name` drawing `items`: the name, its count of shapes with effects and of heads, and the items
    /// after the normalising pass.
    pub fn line(name: &str, items: &[Draw]) -> String {
        let (effects, heads) = counts(items);
        format!(
            "{name} effects={effects} heads={heads} {}",
            normalised(items)
        )
    }

    /// The items printed with `{:?}` after one pass that leaves out what every reader draws alike: a shape's join,
    /// mitre limit and outline reach at their defaults, a group's mark when it is not effects-only and its isolation
    /// when it is `Auto`, a shadow's spread and knock-out when it has neither, a text box or a freeform kind as a
    /// rectangle, and a corner on any kind but a rounded rectangle.
    fn normalised(items: &[Draw]) -> String {
        let items: Vec<Draw> = items.iter().map(plain).collect();
        format!("{items:?}")
            .replace(", join: Round, miter: 4.0, outline_reach: None", "")
            .replace(", effects_only: false", "")
            .replace(", isolation: Auto", "")
            .replace(", spread: 0.0", "")
            .replace(", knock_out: false", "")
    }

    fn plain(d: &Draw) -> Draw {
        let mut d = d.clone();
        match &mut d {
            Draw::Shape { kind, corner, .. } => {
                if matches!(kind, ShapeKind::TextBox | ShapeKind::Freeform) {
                    *kind = ShapeKind::Rectangle;
                }
                if *kind != ShapeKind::RoundedRectangle {
                    *corner = None;
                }
            }
            Draw::Figure { draws: items, .. }
            | Draw::Turned { items, .. }
            | Draw::Rotated { items, .. }
            | Draw::Clip { items, .. } => *items = items.iter().map(plain).collect(),
            Draw::Group(g) => g.items = g.items.iter().map(plain).collect(),
            _ => {}
        }
        d
    }

    /// The shapes with effects and the heads among `items`. A shape with effects is a [`Draw::Shape`] with any, or a group
    /// that casts a shadow or a glow or fades a soft edge. A head is a closed path of three points, filled, with no outline;
    /// the heads in an effects-only group's copy are not counted.
    fn counts(items: &[Draw]) -> (usize, usize) {
        let mut out = (0, 0);
        for d in items {
            let (e, h) = match d {
                Draw::Shape { effects, .. } => (usize::from(!effects.is_empty()), 0),
                Draw::Path {
                    segs,
                    fill: Some(_),
                    stroke: None,
                    ..
                } => (
                    0,
                    usize::from(matches!(
                        segs.as_slice(),
                        [
                            PathSeg::Move(..),
                            PathSeg::Line(..),
                            PathSeg::Line(..),
                            PathSeg::Close
                        ]
                    )),
                ),
                Draw::Vector(v) if v.fill.is_some() && v.pen.is_none() => {
                    use kurbo::PathEl;
                    (
                        0,
                        usize::from(matches!(
                            v.path.elements(),
                            [
                                PathEl::MoveTo(_),
                                PathEl::LineTo(_),
                                PathEl::LineTo(_),
                                PathEl::ClosePath
                            ]
                        )),
                    )
                }
                Draw::Figure { draws: items, .. }
                | Draw::Turned { items, .. }
                | Draw::Rotated { items, .. }
                | Draw::Clip { items, .. } => counts(items),
                Draw::Group(g) => {
                    let casts = g.effects.iter().any(|e| {
                        matches!(
                            e,
                            Effect::Shadow { .. } | Effect::Glow { .. } | Effect::SoftEdge { .. }
                        )
                    });
                    let (e, h) = if g.effects_only {
                        (0, 0)
                    } else {
                        counts(&g.items)
                    };
                    (e + usize::from(casts), h)
                }
                _ => (0, 0),
            };
            out = (out.0 + e, out.1 + h);
        }
        out
    }

    /// What a comparison of a corpus with its golden found.
    #[derive(Debug, Default)]
    pub struct Report {
        /// Each failure in words.
        pub failures: Vec<String>,
        /// For each change, the tagged entries that differed from their golden.
        pub shown: BTreeMap<Change, Vec<String>>,
    }

    impl Report {
        /// The changes no entry showed.
        pub fn unshown(&self) -> Vec<Change> {
            Change::ALL
                .into_iter()
                .filter(|c| !self.shown.contains_key(c))
                .collect()
        }
    }

    /// Compares each entry with its line in `golden`. An entry with no tags must equal its line; a tagged one may differ,
    /// and is then listed under each of its tags. Every entry fails when it has fewer shapes with effects or fewer heads than
    /// its line records, and an entry with no line or a line with no entry fails.
    pub fn compare(golden: &str, entries: &[Entry]) -> Report {
        let mut want: BTreeMap<&str, &str> = BTreeMap::new();
        for l in golden.lines().filter(|l| !l.is_empty()) {
            let name = l.split(" effects=").next().unwrap_or(l);
            want.insert(name, l);
        }
        let mut report = Report::default();
        for e in entries {
            let got = line(&e.name, &e.items);
            let Some(was) = want.remove(e.name.as_str()) else {
                report.failures.push(format!("{}: no golden line", e.name));
                continue;
            };
            let (old, new) = (recorded_counts(was), recorded_counts(&got));
            if new.0 < old.0 || new.1 < old.1 {
                report.failures.push(format!(
                    "{}: effects {} and heads {} were {} and {}",
                    e.name, new.0, new.1, old.0, old.1
                ));
            }
            if same(was, &got) {
                continue;
            }
            if e.tags.is_empty() {
                report
                    .failures
                    .push(format!("{} differs\n  was {was}\n  now {got}", e.name));
            }
            for t in &e.tags {
                report.shown.entry(*t).or_default().push(e.name.clone());
            }
        }
        for name in want.keys() {
            report.failures.push(format!("{name}: no corpus entry"));
        }
        report
    }

    /// The two counts a golden line records.
    fn recorded_counts(line: &str) -> (usize, usize) {
        let count = |key: &str| {
            line.split_once(key)
                .and_then(|(_, rest)| rest.split(' ').next())
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        };
        (count(" effects="), count(" heads="))
    }

    /// Whether two lines are equal: the same text outside numbers, and each pair of numbers `a` and `b` within
    /// `1e-5 * max(1, |a|)`, because the boxes' C libraries differ in the last bits of sin and cos.
    pub fn same(a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        let (ta, tb) = (tokens(a), tokens(b));
        ta.len() == tb.len()
            && ta.iter().zip(&tb).all(|(x, y)| match (x, y) {
                (Token::Number(x), Token::Number(y)) => {
                    x == y || (x - y).abs() <= 1e-5 * x.abs().max(1.0)
                }
                (Token::Text(x), Token::Text(y)) => x == y,
                _ => false,
            })
    }

    enum Token<'a> {
        Text(&'a str),
        Number(f64),
    }

    /// `s` cut into numbers and the text between them. A number starts at a digit, or at a minus sign before one, and runs
    /// through digits, a point and an exponent.
    fn tokens(s: &str) -> Vec<Token<'_>> {
        let b = s.as_bytes();
        let mut out = Vec::new();
        let (mut i, mut text) = (0, 0);
        while i < b.len() {
            let starts = b[i].is_ascii_digit()
                || (b[i] == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit));
            if !starts {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < b.len() {
                let exponent = b[j] == b'e'
                    && b.get(j + 1)
                        .is_some_and(|c| c.is_ascii_digit() || *c == b'-');
                let sign = b[j] == b'-' && b[j - 1] == b'e';
                if b[j].is_ascii_digit() || b[j] == b'.' || exponent || sign {
                    j += 1;
                } else {
                    break;
                }
            }
            if let Ok(v) = s[i..j].parse::<f64>() {
                if text < i {
                    out.push(Token::Text(&s[text..i]));
                }
                out.push(Token::Number(v));
                text = j;
            }
            i = j;
        }
        if text < b.len() {
            out.push(Token::Text(&s[text..]));
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::same;

        #[test]
        fn lines_are_the_same_within_the_number_tolerance_and_no_further() {
            assert!(same("Line(100.0, 2.5e-7)", "Line(100.0001, 2.6e-7)"));
            assert!(!same("Line(100.0, 0.0)", "Line(100.01, 0.0)"));
            assert!(!same("Move(1.0, 2.0)", "Line(1.0, 2.0)"));
            assert!(!same("[1.0, 2.0]", "[1.0, 2.0, 3.0]"));
        }
    }
}
