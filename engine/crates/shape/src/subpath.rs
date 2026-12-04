//! A path as subpaths of segments, the form the corner, end and lift code walks.

use kurbo::{BezPath, ParamCurve, PathEl, PathSeg, Point, Vec2};

/// One subpath: its segments in order, and whether it closes. A closed subpath's last segment ends at its first point:
/// a closing segment is added when the path did not return there itself.
pub(crate) struct Subpath {
    pub(crate) segs: Vec<PathSeg>,
    pub(crate) closed: bool,
}

/// The subpaths of `path` that have a segment.
pub(crate) fn subpaths(path: &BezPath) -> Vec<Subpath> {
    let mut out = Vec::new();
    let mut segs: Vec<PathSeg> = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    let mut finish = |segs: &mut Vec<PathSeg>, closed: bool| {
        if !segs.is_empty() {
            out.push(Subpath {
                segs: std::mem::take(segs),
                closed,
            });
        }
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                finish(&mut segs, false);
                (start, last) = (p, p);
            }
            PathEl::LineTo(p) => segs.push(PathSeg::Line(kurbo::Line::new(last, p))),
            PathEl::QuadTo(a, b) => segs.push(PathSeg::Quad(kurbo::QuadBez::new(last, a, b))),
            PathEl::CurveTo(a, b, c) => {
                segs.push(PathSeg::Cubic(kurbo::CubicBez::new(last, a, b, c)));
            }
            PathEl::ClosePath => {
                if last != start {
                    segs.push(PathSeg::Line(kurbo::Line::new(last, start)));
                }
                finish(&mut segs, true);
                last = start;
                continue;
            }
        }
        if let Some(seg) = segs.last() {
            last = seg.end();
        }
    }
    finish(&mut segs, false);
    out
}

/// The direction a segment leaves its start in: toward its first control point that is not on the start.
pub(crate) fn start_dir(seg: &PathSeg) -> Option<Vec2> {
    let p0 = seg.start();
    let ctrl: &[Point] = match seg {
        PathSeg::Line(l) => &[l.p1],
        PathSeg::Quad(q) => &[q.p1, q.p2],
        PathSeg::Cubic(c) => &[c.p1, c.p2, c.p3],
    };
    ctrl.iter().map(|p| *p - p0).find(|d| d.hypot2() > 0.0)
}

/// The direction a segment arrives at its end in: from its last control point that is not on the end.
pub(crate) fn end_dir(seg: &PathSeg) -> Option<Vec2> {
    let p3 = seg.end();
    let ctrl: &[Point] = match seg {
        PathSeg::Line(l) => &[l.p0],
        PathSeg::Quad(q) => &[q.p1, q.p0],
        PathSeg::Cubic(c) => &[c.p2, c.p1, c.p0],
    };
    ctrl.iter().map(|p| p3 - *p).find(|d| d.hypot2() > 0.0)
}
