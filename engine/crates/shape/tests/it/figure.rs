//! How far apart two figures lie, for the tests that hold one figure to another.

use kurbo::{BezPath, Line, ParamCurveNearest, PathEl, Point};
use ew_doc::shape::{Geometry, Shape};

/// The painter's flattening tolerance, in points: two figures closer than this draw alike.
pub const TOLERANCE: f64 = 0.1;
/// The sizes every figure is held at: square, wide and tall.
pub const SIZES: [(f32, f32); 3] = [(100.0, 100.0), (300.0, 80.0), (60.0, 240.0)];

/// `path` as polylines no further than 0.001 points from its curves.
fn polylines(path: &BezPath) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(path.iter(), 0.001, |el| match el {
        PathEl::MoveTo(p) => out.push(vec![p]),
        PathEl::LineTo(p) => {
            if let Some(line) = out.last_mut() {
                line.push(p);
            }
        }
        PathEl::ClosePath => {
            if let Some(line) = out.last_mut()
                && let Some(&first) = line.first()
            {
                line.push(first);
            }
        }
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    out
}

/// The furthest any point of `a` lies from `b`.
fn reach(a: &[Vec<Point>], b: &[Vec<Point>]) -> f64 {
    let mut worst = 0.0_f64;
    for p in a.iter().flatten() {
        let mut best = f64::INFINITY;
        for line in b {
            if let [only] = line.as_slice() {
                best = best.min(p.distance(*only));
            }
            for w in line.windows(2) {
                best = best.min(Line::new(w[0], w[1]).nearest(*p, 1e-9).distance_sq.sqrt());
            }
        }
        worst = worst.max(best);
    }
    worst
}

/// The furthest either figure lies from the other.
pub fn apart(a: &BezPath, b: &BezPath) -> f64 {
    let (a, b) = (polylines(a), polylines(b));
    reach(&a, &b).max(reach(&b, &a))
}

/// Every part of `shape`'s outline at `w` × `h`, joined into one path.
pub fn outline_path(shape: &Shape, w: f32, h: f32) -> BezPath {
    let mut path = BezPath::new();
    for part in ew_shape::outline(shape, w, h).parts {
        path.extend(part.path);
    }
    path
}

/// A shape of geometry `g` and nothing else.
pub fn shape_of(g: Geometry) -> Shape {
    Shape {
        geometry: g,
        ..Shape::default()
    }
}

/// A shape of preset `name` with `adjust`.
pub fn preset(name: &str, adjust: &[(&str, i64)]) -> Shape {
    shape_of(Geometry::Preset(ew_doc::shape::Preset {
        name: ew_doc::shape::PresetName::new(name).expect("a preset name"),
        adjust: adjust.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
    }))
}
