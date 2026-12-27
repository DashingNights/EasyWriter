use ew_doc::ThemeScope;

use super::{
    Fill, FillRule, LineCap, LineJoin, NormalizedF32, Paint, Path, PathBuilder, Rect, Rgb,
    ShapeKind, Stroke, Surface, Transform, krilla, rgb,
};

/// Largest page side we write (200", the PDF limit).
const MAX_SIDE: f32 = 14_400.0;

/// Add the segments of a kurbo path to a krilla path.
pub(crate) fn append_path(pb: &mut PathBuilder, path: &kurbo::BezPath) {
    let f = |v: f64| v as f32;
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(p) => pb.move_to(f(p.x), f(p.y)),
            kurbo::PathEl::LineTo(p) => pb.line_to(f(p.x), f(p.y)),
            kurbo::PathEl::QuadTo(a, p) => pb.quad_to(f(a.x), f(a.y), f(p.x), f(p.y)),
            kurbo::PathEl::CurveTo(a, b, p) => {
                pb.cubic_to(f(a.x), f(a.y), f(b.x), f(b.y), f(p.x), f(p.y))
            }
            kurbo::PathEl::ClosePath => pb.close(),
        }
    }
}

pub(crate) fn clamp_side(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(3.0, MAX_SIDE)
    } else {
        612.0
    }
}

pub(crate) fn norm(v: f32) -> NormalizedF32 {
    NormalizedF32::new(if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        1.0
    })
    .unwrap_or(NormalizedF32::ONE)
}

pub(crate) fn fill(c: Rgb, alpha: f32) -> Fill {
    Fill {
        paint: rgb::Color::new(c.0, c.1, c.2).into(),
        opacity: norm(alpha),
        rule: FillRule::NonZero,
    }
}

/// A fill in paint `p`: a colour with its opacity, or a gradient whose stops carry theirs.
pub(crate) fn paint_fill(p: &Paint) -> Fill {
    let stops = |stops: &[(f32, Rgb, f32)]| -> Vec<krilla::paint::Stop> {
        stops
            .iter()
            .map(|(o, c, a)| krilla::paint::Stop {
                offset: norm(*o),
                color: rgb::Color::new(c.0, c.1, c.2).into(),
                opacity: norm(*a),
            })
            .collect()
    };
    let paint: krilla::paint::Paint = match p {
        Paint::Solid(c, a) => return fill(*c, *a),
        Paint::Linear { p0, p1, stops: st } => krilla::paint::LinearGradient {
            x1: p0.0,
            y1: p0.1,
            x2: p1.0,
            y2: p1.1,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        Paint::Radial { c, r, stops: st } => krilla::paint::RadialGradient {
            fx: c.0,
            fy: c.1,
            fr: 0.0,
            cx: c.0,
            cy: c.1,
            cr: *r,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        // krilla's surface is y down (surface.rs 46) and its sweep function takes the angle with `atan` of (y - cy,
        // x - cx) in degrees (shading_function.rs 783 to 822), so the angle turns clockwise on the page as the screen's
        // does; `Repeat` wraps the points below `start` round as the screen's sweep does.
        Paint::Sweep {
            c,
            start,
            stops: st,
        } => krilla::paint::SweepGradient {
            cx: c.0,
            cy: c.1,
            start_angle: start.to_degrees(),
            end_angle: start.to_degrees() + 360.0,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Repeat,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        // A picture or pattern is drawn through a clip by `Exporter::vector_path`; anywhere else it stands as mid grey.
        Paint::Image { .. } | Paint::Pattern { .. } => return fill(Rgb(0x80, 0x80, 0x80), 1.0),
    };
    Fill {
        paint,
        opacity: NormalizedF32::ONE,
        rule: FillRule::NonZero,
    }
}

pub(crate) fn ok(v: f32) -> bool {
    v.is_finite() && v.abs() < 1e6
}

pub(crate) fn rect_path(r: &Rect) -> Option<Path> {
    if !(ok(r.x) && ok(r.y) && ok(r.w) && ok(r.h)) || r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.push_rect(krilla::geom::Rect::from_xywh(r.x, r.y, r.w, r.h)?);
    pb.finish()
}

/// `r` grown by `g` points on every side and moved by (`dx`, `dy`).
pub(crate) fn grown(r: &Rect, g: f32, dx: f32, dy: f32) -> Rect {
    Rect {
        x: r.x - g + dx,
        y: r.y - g + dy,
        w: r.w + 2.0 * g,
        h: r.h + 2.0 * g,
    }
}

/// A shape's shadow and glow, behind it: bands of its silhouette (the same approximation of a
/// blur as the raster renderer, see [`ew_doc::effects::bands`]). `reach`: how far the shape's outline reaches outside
/// its path, which a filled silhouette grows by and an unfilled band is twice as wide as.
pub(crate) fn shape_effects(
    s: &mut Surface,
    (kind, corner): (ShapeKind, Option<u32>),
    rect: &Rect,
    fx: &ew_doc::effects::ShapeEffects,
    (filled, reach): (bool, f32),
) {
    let silhouette = |s: &mut Surface, c: Rgb, a: f32, g: f32, dx: f32, dy: f32| {
        if filled {
            if let Some(p) = shape_path(kind, &grown(rect, g + reach, dx, dy), corner) {
                s.set_stroke(None);
                s.set_fill(Some(fill(c, a)));
                s.draw_path(&p);
            }
        } else if 2.0 * (reach + g) > 0.05
            && let Some(p) = shape_path(kind, &grown(rect, 0.0, dx, dy), corner)
        {
            s.set_fill(None);
            s.set_stroke(Some(Stroke {
                paint: rgb::Color::new(c.0, c.1, c.2).into(),
                width: 2.0 * (reach + g),
                opacity: norm(a),
                line_join: LineJoin::Round,
                miter_limit: 4.0,
                ..Default::default()
            }));
            s.draw_path(&p);
        }
    };
    if let Some(sh) = fx.shadow {
        let (dx, dy) = sh.offset();
        for (g, a) in ew_doc::effects::bands(-sh.blur / 2.0, sh.blur / 2.0, sh.opacity()) {
            silhouette(s, sh.color.resolved(ThemeScope::OFFICE), a, g, dx, dy);
        }
    }
    if let Some(gl) = fx.glow {
        for (g, a) in ew_doc::effects::bands(0.0, gl.size, gl.opacity()) {
            silhouette(s, gl.color.resolved(ThemeScope::OFFICE), a, g, 0.0, 0.0);
        }
    }
    s.set_fill(None);
    s.set_stroke(None);
}

/// The figure native `kind` is drawn as in `r`, the screen's own (`ew_scene::shape_path`); `corner` is a rounded
/// rectangle's ([`ew_doc::shape::Geometry::round_rect_corner`]). `None` for a rectangle that is not usable: a line or a
/// connector may be flat, any other kind needs both sides.
pub(crate) fn shape_path(kind: ShapeKind, r: &Rect, corner: Option<u32>) -> Option<Path> {
    let flat_ok = kind.is_open() && r.w.max(r.h) > 0.0 && r.w.min(r.h) >= 0.0;
    if !(ok(r.x) && ok(r.y) && ok(r.w) && ok(r.h)) || !(flat_ok || r.w > 0.0 && r.h > 0.0) {
        return None;
    }
    let r = kurbo::Rect::new(
        f64::from(r.x),
        f64::from(r.y),
        f64::from(r.x + r.w),
        f64::from(r.y + r.h),
    );
    let mut pb = PathBuilder::new();
    append_path(&mut pb, &ew_scene::shape_path(kind, r, corner));
    pb.finish()
}

/// The scene's join as the PDF backend's.
pub(crate) fn pdf_line_join(join: ew_scene::Join) -> LineJoin {
    match join {
        ew_scene::Join::Miter => LineJoin::Miter,
        ew_scene::Join::Round => LineJoin::Round,
        ew_scene::Join::Bevel => LineJoin::Bevel,
    }
}

/// Map the document cap to the PDF backend for both shape and path outlines.
pub(crate) fn pdf_line_cap(cap: ew_doc::connector::LineCap) -> LineCap {
    match cap {
        ew_doc::connector::LineCap::Flat => LineCap::Butt,
        ew_doc::connector::LineCap::Square => LineCap::Square,
        ew_doc::connector::LineCap::Round => LineCap::Round,
    }
}
