//! An outline's points within a tolerance, its exact box, and how far a point lies from its stroked paths.

use kurbo::{ParamCurveNearest, PathEl, Point, Rect, Shape as _};

use crate::outline::Outline;

/// How exactly, in points, [`distance`] finds the nearest point of a curve.
pub(crate) const NEAREST_ACCURACY: f64 = 1e-3;

/// Every subpath of every part, in paint order, as points no further than `tolerance` from the curves, and whether it
/// closes.
pub fn flatten(o: &Outline, tolerance: f32) -> Vec<(Vec<[f32; 2]>, bool)> {
    let mut out: Vec<(Vec<[f32; 2]>, bool)> = Vec::new();
    let at = |p: Point| [p.x as f32, p.y as f32];
    for part in &o.parts {
        kurbo::flatten(part.path.iter(), f64::from(tolerance), |el| match el {
            PathEl::MoveTo(p) => out.push((vec![at(p)], false)),
            PathEl::LineTo(p) => {
                if let Some((pts, _)) = out.last_mut() {
                    pts.push(at(p));
                }
            }
            PathEl::ClosePath => {
                if let Some((pts, closed)) = out.last_mut() {
                    *closed = true;
                    if let Some(&first) = pts.first() {
                        out.push((vec![first], false));
                    }
                }
            }
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        });
    }
    out.retain(|(pts, _)| pts.len() > 1);
    out
}

/// The smallest box holding every part's curves (not their control points); a zero box for an empty outline.
pub fn bounds(o: &Outline) -> Rect {
    o.parts
        .iter()
        .filter(|p| p.path.segments().next().is_some())
        .map(|p| p.path.bounding_box())
        .reduce(|a, b| a.union(b))
        .unwrap_or(Rect::ZERO)
}

/// How far `p` lies from the nearest stroked path of `o`; `None` when it has none.
pub fn distance(o: &Outline, p: [f32; 2]) -> Option<f32> {
    let p = Point::new(f64::from(p[0]), f64::from(p[1]));
    o.parts
        .iter()
        .filter(|part| part.stroked)
        .flat_map(|part| part.path.segments())
        .map(|seg| seg.nearest(p, NEAREST_ACCURACY).distance_sq)
        .reduce(f64::min)
        .map(|d| d.sqrt() as f32)
}
