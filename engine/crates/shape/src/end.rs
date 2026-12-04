//! An outline's open ends and the head a stroke draws at one.

use kurbo::{BezPath, CubicBez, ParamCurve, PathSeg, Point, Vec2};
use ew_doc::shape::{LineEnd, Network};

use crate::outline::{End, Part, Step, step_points};
use crate::subpath::{end_dir, start_dir, subpaths};

/// The narrowest and widest stroke a head is sized for, in points, and the width it takes for one that is not finite or
/// not above 0.
const MIN_WIDTH: f32 = 0.25;
const MAX_WIDTH: f32 = 200.0;
const FALLBACK_WIDTH: f32 = 0.75;
/// A head's length in stroke widths, its shortest length in points, and its width as a share of its length.
const HEAD_WIDTHS: f32 = 3.5;
const MIN_HEAD: f32 = 7.0;
const HEAD_SPREAD: f32 = 0.9;

fn end_at(tip: Point, out: Vec2, start: bool) -> Option<End> {
    let out = out.normalize();
    out.is_finite().then_some(End {
        tip: [tip.x as f32, tip.y as f32],
        out: [out.x as f32, out.y as f32],
        start,
    })
}

/// The first point of every open subpath of a stroked part as a start, and its last as an end, each pointing off the path.
pub(crate) fn path_ends(parts: &[Part]) -> Vec<End> {
    let mut ends = Vec::new();
    for part in parts.iter().filter(|p| p.stroked) {
        for sub in subpaths(&part.path).into_iter().filter(|s| !s.closed) {
            let first = sub
                .segs
                .iter()
                .find_map(|s| start_dir(s).map(|d| (s.start(), d)));
            let last = sub
                .segs
                .iter()
                .rev()
                .find_map(|s| end_dir(s).map(|d| (s.end(), d)));
            ends.extend(first.and_then(|(tip, d)| end_at(tip, -d, true)));
            ends.extend(last.and_then(|(tip, d)| end_at(tip, d, false)));
        }
    }
    ends
}

/// Each vertex of `n` that has exactly one segment: a start when it is that segment's `a`, an end when it is its `b`.
pub(crate) fn network_ends(n: &Network) -> Vec<End> {
    let mut count = vec![0_u32; n.vertices.len()];
    for s in &n.segments {
        for v in [s.a, s.b] {
            if let Some(c) = count.get_mut(v as usize) {
                *c += 1;
            }
        }
    }
    let mut ends = Vec::new();
    for (i, s) in n.segments.iter().enumerate() {
        let [p0, p1, p2, p3] = step_points(
            n,
            Step {
                segment: i,
                forward: true,
            },
        );
        let seg = PathSeg::Cubic(CubicBez::new(p0, p1, p2, p3));
        if count.get(s.a as usize) == Some(&1) {
            ends.extend(start_dir(&seg).and_then(|d| end_at(seg.start(), -d, true)));
        }
        if count.get(s.b as usize) == Some(&1) {
            ends.extend(end_dir(&seg).and_then(|d| end_at(seg.end(), d, false)));
        }
    }
    ends
}

/// The head `kind` draws at `end` on a stroke `width` points wide: for [`LineEnd::Arrow`] a filled triangle with its tip
/// on the end, pointing along `out`, 3.5 widths long and at least 7 points, and 0.9 of its length wide, the width held to
/// 0.25 to 200 points (0.75 when it is not finite or not above 0). `None` for [`LineEnd::None`].
pub fn head(end: &End, kind: LineEnd, width: f32) -> Option<BezPath> {
    match kind {
        LineEnd::None => None,
        LineEnd::Arrow => {
            let width = if width.is_finite() && width > 0.0 {
                width.clamp(MIN_WIDTH, MAX_WIDTH)
            } else {
                FALLBACK_WIDTH
            };
            let len = (width * HEAD_WIDTHS).max(MIN_HEAD);
            let ([x, y], [dx, dy]) = (end.tip, end.out);
            let (bx, by) = (x - dx * len, y - dy * len);
            let half = len * HEAD_SPREAD / 2.0;
            let (nx, ny) = (-dy * half, dx * half);
            let point = |x: f32, y: f32| Point::new(f64::from(x), f64::from(y));
            let mut path = BezPath::new();
            path.move_to(point(x, y));
            path.line_to(point(bx + nx, by + ny));
            path.line_to(point(bx - nx, by - ny));
            path.close_path();
            Some(path)
        }
    }
}
