//! Super's own generators: the regular polygon and star inscribed in the own-size box, and the ellipse with its sweep.

use std::f64::consts::{FRAC_PI_2, PI};

use kurbo::{Affine, Arc, BezPath, Point, Vec2};
use ew_doc::shape::{FillRule, Sweep};

use crate::outline::{Part, PartFill, preset_parts};

/// How far, in points, an arc's cubics may lie from the true ellipse.
const ARC_TOLERANCE: f64 = 1e-4;
/// A sweep of this many degrees either way is a whole ellipse.
const WHOLE_TURN: f32 = 360.0;

/// `path` filled with the shape's fills and stroked.
pub(crate) fn filled(path: BezPath) -> Part {
    Part {
        path,
        rule: FillRule::NonZero,
        fill: PartFill::Shape,
        stroked: true,
    }
}

/// The regular polygon of `sides` with its points on the ellipse inscribed in the `w` × `h` box, the first at the top
/// centre and the rest evenly round the circle that ellipse is stretched from. The box keeps its size whatever the
/// count, so a figure that does not reach a side leaves room there: a triangle's bottom edge is at three quarters of the
/// height.
pub(crate) fn polygon(sides: u8, w: f32, h: f32) -> BezPath {
    let corners: Vec<Point> = (0..sides)
        .map(|k| on_circle(f64::from(k) / f64::from(sides), 1.0))
        .collect();
    inscribed(&corners, w, h)
}

/// The regular star of `points`, its outer points placed as [`polygon`]'s and its inner points half a step round on
/// that ellipse scaled by `inner` about the centre.
pub(crate) fn star(points: u8, inner: f32, w: f32, h: f32) -> BezPath {
    let steps = 2 * u32::from(points);
    let corners: Vec<Point> = (0..steps)
        .map(|k| {
            let radius = if k % 2 == 0 { 1.0 } else { f64::from(inner) };
            on_circle(f64::from(k) / f64::from(steps), radius)
        })
        .collect();
    inscribed(&corners, w, h)
}

/// The point `turn` of a turn clockwise on screen from the top of a circle of `radius` about the origin.
fn on_circle(turn: f64, radius: f64) -> Point {
    let a = 2.0 * PI * turn - FRAC_PI_2;
    Point::new(radius * a.cos(), radius * a.sin())
}

/// The closed polygon through `corners`, points of the unit circle about the origin stretched over the `w` × `h` box.
fn inscribed(corners: &[Point], w: f32, h: f32) -> BezPath {
    let (rx, ry) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    let mut path = BezPath::new();
    for (i, p) in corners.iter().enumerate() {
        let at = Point::new(rx * (1.0 + p.x), ry * (1.0 + p.y));
        if i == 0 {
            path.move_to(at);
        } else {
            path.line_to(at);
        }
    }
    path.close_path();
    path
}

/// The ellipse inscribed in the `w` × `h` box, or its arc: angles in degrees from the right-hand end of the horizontal
/// axis, clockwise on screen, measured on the circle the ellipse is stretched from. A sweep of 360 or more either way is
/// whole. With `inner` 0 a part sweep is a wedge through the centre; with `inner` above 0 it is a ring, whole or part, its
/// inner edge the ellipse scaled by `inner` about the centre.
pub(crate) fn ellipse(s: Sweep, w: f32, h: f32) -> Vec<Part> {
    let whole = s.sweep.abs() >= WHOLE_TURN;
    let inner = f64::from(s.inner);
    if whole && inner <= 0.0 {
        return preset_parts("ellipse", &[], w, h);
    }
    let c = Point::new(f64::from(w) / 2.0, f64::from(h) / 2.0);
    let r = Vec2::new(c.x, c.y);
    let mut path = BezPath::new();
    if whole {
        let outer = preset_parts("ellipse", &[], w, h)
            .into_iter()
            .next()
            .map(|p| p.path)
            .unwrap_or_default();
        let to_inner =
            Affine::translate(c.to_vec2()) * Affine::scale(inner) * Affine::translate(-c.to_vec2());
        let hole = (to_inner * outer.clone()).reverse_subpaths();
        path.extend(outer);
        path.extend(hole);
    } else {
        let (a0, sweep) = (
            f64::from(s.start).to_radians(),
            f64::from(s.sweep).to_radians(),
        );
        let at =
            |radius: f64, a: f64| c + Vec2::new(r.x * radius * a.cos(), r.y * radius * a.sin());
        if inner <= 0.0 {
            path.move_to(c);
            path.line_to(at(1.0, a0));
        } else {
            path.move_to(at(1.0, a0));
        }
        path.extend(Arc::new(c, r, a0, sweep, 0.0).append_iter(ARC_TOLERANCE));
        if inner > 0.0 {
            path.line_to(at(inner, a0 + sweep));
            path.extend(Arc::new(c, r * inner, a0 + sweep, -sweep, 0.0).append_iter(ARC_TOLERANCE));
        }
        path.close_path();
    }
    vec![filled(path)]
}
