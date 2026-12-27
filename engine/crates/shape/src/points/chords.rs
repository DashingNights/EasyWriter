use ew_doc::shape::Network;
use kurbo::{PathEl, Point, Rect};

use super::curve::{control_box, controls, straight};
use super::picked::Picked;

/// One straight piece of a network's outline, on its segment `segment`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chord {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub segment: u32,
}

/// Appends to `out`, in segment order and from `a` towards `b`, the straight pieces of every segment not in
/// `skip.segments` that meet `view`, a box of own space: a straight segment as one piece, a curve flattened to within
/// `tolerance`, an own-space length. A box meets `view` when it overlaps it, edges included. Bare segments are
/// included, and `out` is never cleared.
pub fn chords(net: &Network, view: Rect, tolerance: f32, skip: &Picked, out: &mut Vec<Chord>) {
    let meets = |b: Rect| b.x0 <= view.x1 && b.x1 >= view.x0 && b.y0 <= view.y1 && b.y1 >= view.y0;
    let at = |p: Point| [p.x as f32, p.y as f32];
    for (i, s) in (0u32..).zip(&net.segments) {
        let c = controls(net, s);
        if skip.segments.contains(&i) || !meets(control_box(&c)) {
            continue;
        }
        if straight(s) {
            out.push(Chord {
                from: at(c[0]),
                to: at(c[3]),
                segment: i,
            });
            continue;
        }
        let mut last = c[0];
        let curve = [PathEl::MoveTo(c[0]), PathEl::CurveTo(c[1], c[2], c[3])];
        kurbo::flatten(curve, f64::from(tolerance), |el| {
            if let PathEl::LineTo(p) = el {
                if meets(Rect::from_points(last, p)) {
                    out.push(Chord {
                        from: at(last),
                        to: at(p),
                        segment: i,
                    });
                }
                last = p;
            }
        });
    }
}
