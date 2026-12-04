//! Corner rounding over an outline's joins between two straight segments, and the corner radius a panel shows.
//!
//! A corner of radius R and smoothing s at a join that turns through Δ is Figma's continuous-curvature corner, as Daniel
//! Furse derives it in "Desperately seeking squircles" (Figma blog, 2018) and Figma's renderer draws it: the plain
//! rounding's circle of radius R, touching both sides at q = R tan(Δ/2) from the join, keeps the middle Δ(1 - s) of its
//! arc, and each end's Δs/2 becomes a cubic that leaves the side tangentially at (1 + s)q from the join. At s = 0 that is
//! the plain circular corner.

use std::collections::HashMap;
use std::f64::consts::PI;

use kurbo::{Arc, BezPath, ParamCurve, PathSeg, Point, Vec2};
use ew_doc::connector::MAX_CORNER;
use ew_doc::shape::{Geometry, Network, Shape};

use crate::outline::Part;
use crate::subpath::{Subpath, subpaths};

/// How far, in points, a corner's arc may lie from the true circle.
const ARC_TOLERANCE: f64 = 1e-4;
/// Turns closer than this to straight on or to straight back, in radians, are no corner.
const MIN_TURN: f64 = 1e-6;
/// `roundRect`'s default `adj`, in 100000ths of the shorter side.
const ROUND_RECT_ADJ: i64 = 16_667;

/// Where a join's radius comes from.
enum Radii {
    /// One radius for every join.
    All(f64),
    /// A rectangle's four, top left first and round clockwise, in its path's order.
    Each([f64; 4]),
    /// A network's: the shape's, but where a vertex at that point has its own.
    Own {
        all: f64,
        at: HashMap<[u64; 2], f64>,
    },
}

/// A point as a key, by its coordinates' bits.
fn key(p: Point) -> [u64; 2] {
    [p.x.to_bits(), p.y.to_bits()]
}

impl Radii {
    fn at(&self, index: usize, at: Point) -> f64 {
        match self {
            Radii::All(r) => *r,
            Radii::Each(each) => each.get(index).copied().unwrap_or(0.0),
            Radii::Own { all, at: own } => own.get(&key(at)).copied().unwrap_or(*all),
        }
    }

    fn none(&self) -> bool {
        match self {
            Radii::All(r) => *r <= 0.0,
            Radii::Each(each) => each.iter().all(|r| *r <= 0.0),
            Radii::Own { all, at } => *all <= 0.0 && at.is_empty(),
        }
    }
}

/// `parts` with every join between two straight segments rounded by `shape`'s corners; `network` is the shape's network
/// at the parts' size, whose vertices' own radii win.
pub(crate) fn rounded(parts: Vec<Part>, shape: &Shape, network: Option<&Network>) -> Vec<Part> {
    let c = &shape.corners;
    let radii = match (network, &shape.geometry, c.each) {
        (Some(n), _, _) => Radii::Own {
            all: f64::from(c.radius),
            at: n
                .vertices
                .iter()
                .filter_map(|v| {
                    let at = Point::new(f64::from(v.at[0]), f64::from(v.at[1]));
                    Some((key(at), f64::from(v.corner?)))
                })
                .collect(),
        },
        (None, Geometry::Rect, Some(each)) => Radii::Each(each.map(f64::from)),
        _ => Radii::All(f64::from(c.radius)),
    };
    if radii.none() {
        return parts;
    }
    let smoothing = f64::from(c.smoothing);
    parts
        .into_iter()
        .map(|part| {
            let mut path = BezPath::new();
            for sub in subpaths(&part.path) {
                round_subpath(&mut path, &sub, &radii, smoothing);
            }
            Part { path, ..part }
        })
        .collect()
}

/// A rounded join: where it is, the unit directions in and out, how far it turns (Δ, 0 to π) and to which side (the sign of
/// the cross product of the two directions), and its radius and smoothing once fitted to its sides.
struct Corner {
    at: Point,
    into: Vec2,
    out: Vec2,
    turn: f64,
    side: f64,
    radius: f64,
    smoothing: f64,
}

impl Corner {
    /// How far along each side the plain circular corner reaches.
    fn reach(&self) -> f64 {
        self.radius * (self.turn / 2.0).tan()
    }

    /// How far along each side the smoothed corner reaches.
    fn span(&self) -> f64 {
        (1.0 + self.smoothing) * self.reach()
    }

    /// The corner from its start on the incoming side to its end on the outgoing one, appended to `path`, whose current
    /// point is its start.
    fn append(&self, path: &mut BezPath) {
        let (r, s, q) = (self.radius, self.smoothing, self.reach());
        let normal = Vec2::new(-self.into.y, self.into.x) * self.side;
        let centre = self.at - self.into * q + normal * r;
        let from = (self.at - self.into * q - centre).atan2();
        let beta = self.turn * s / 2.0;
        let arc_start = from + self.side * beta;
        let sweep = self.side * self.turn * (1.0 - s);
        let on_circle = |a: f64| centre + Vec2::new(r * a.cos(), r * a.sin());
        let (p, legs) = (self.span(), s * q + r * (beta / 2.0).tan());
        if s > 0.0 {
            let p0 = self.at - self.into * p;
            path.curve_to(
                p0 + self.into * (legs * 2.0 / 3.0),
                p0 + self.into * legs,
                on_circle(arc_start),
            );
        }
        path.extend(Arc::new(centre, (r, r), arc_start, sweep, 0.0).append_iter(ARC_TOLERANCE));
        if s > 0.0 {
            let p3 = self.at + self.out * p;
            path.curve_to(p3 - self.out * legs, p3 - self.out * (legs * 2.0 / 3.0), p3);
        }
    }
}

/// The join between `a` and `b` as a corner of `radius` and `smoothing`, when both are straight, neither is a point, and
/// they turn.
fn corner(a: &PathSeg, b: &PathSeg, radius: f64, smoothing: f64) -> Option<Corner> {
    let (PathSeg::Line(a), PathSeg::Line(b)) = (a, b) else {
        return None;
    };
    let (into, out) = ((a.p1 - a.p0).normalize(), (b.p1 - b.p0).normalize());
    if radius <= 0.0 || !into.is_finite() || !out.is_finite() {
        return None;
    }
    let turn = into.dot(out).clamp(-1.0, 1.0).acos();
    if !(MIN_TURN..PI - MIN_TURN).contains(&turn) {
        return None;
    }
    Some(Corner {
        at: a.p1,
        into,
        out,
        turn,
        side: into.cross(out).signum(),
        radius,
        smoothing,
    })
}

/// `sub` with its corners rounded, appended to `path`.
fn round_subpath(path: &mut BezPath, sub: &Subpath, radii: &Radii, smoothing: f64) {
    let n = sub.segs.len();
    // corners[i] is the join where segment i starts.
    let mut corners: Vec<Option<Corner>> = (0..n)
        .map(|i| {
            let before = if i > 0 {
                Some(i - 1)
            } else if sub.closed {
                Some(n - 1)
            } else {
                None
            };
            let seg = &sub.segs[i];
            before.and_then(|j| corner(&sub.segs[j], seg, radii.at(i, seg.start()), smoothing))
        })
        .collect();
    fit(&mut corners, sub);
    let start_of = |i: usize, corners: &[Option<Corner>]| match &corners[i] {
        Some(c) => c.at + c.out * c.span(),
        None => sub.segs[i].start(),
    };
    path.move_to(start_of(0, &corners));
    for (i, seg) in sub.segs.iter().enumerate() {
        let next = (i + 1) % n;
        let ends_in_corner = corners[next].as_ref();
        match (seg, ends_in_corner) {
            (PathSeg::Line(_), Some(c)) => path.line_to(c.at - c.into * c.span()),
            (PathSeg::Line(l), None) => path.line_to(l.p1),
            (PathSeg::Quad(q), _) => path.quad_to(q.p1, q.p2),
            (PathSeg::Cubic(c), _) => path.curve_to(c.p1, c.p2, c.p3),
        }
        if let Some(c) = ends_in_corner {
            c.append(path);
        }
    }
    if sub.closed {
        path.close_path();
    }
}

/// Fits each corner to its sides: where the corners on a straight side reach past its length, their radii scale down to
/// fit, each corner taking the smaller factor of its two sides; then where the smoothed corners on a side still overlap,
/// both lose the same share of their smoothing, the overlap over the length their smoothing adds, so they just meet, each
/// corner taking the larger cut of its two sides. The radius is not cut a second time.
fn fit(corners: &mut [Option<Corner>], sub: &Subpath) {
    let n = sub.segs.len();
    let sides: Vec<Option<f64>> = sub
        .segs
        .iter()
        .map(|s| match s {
            PathSeg::Line(l) => Some(l.length()),
            _ => None,
        })
        .collect();
    // Side i runs from corner i to corner i + 1.
    let ends = |i: usize| [i, (i + 1) % n];
    let sum = |corners: &[Option<Corner>], i: usize, f: fn(&Corner) -> f64| -> f64 {
        ends(i)
            .iter()
            .filter_map(|&j| corners[j].as_ref())
            .map(f)
            .sum()
    };
    let factor: Vec<f64> = (0..n)
        .map(|i| match sides[i] {
            Some(len) if sum(corners, i, Corner::reach) > len => {
                len / sum(corners, i, Corner::reach)
            }
            _ => 1.0,
        })
        .collect();
    for (i, c) in corners.iter_mut().enumerate() {
        if let Some(c) = c {
            c.radius *= factor[i].min(factor[(i + n - 1) % n]);
        }
    }
    // The radii fit now, so `keep` leaves 0 to 1 only by rounding.
    let mut keep = vec![1.0_f64; n];
    for (i, side) in sides.iter().enumerate() {
        let Some(len) = side else { continue };
        let excess = sum(corners, i, Corner::span) - len;
        let smoothed = sum(corners, i, |c| c.smoothing * c.reach());
        if excess <= 0.0 || smoothed <= 0.0 {
            continue;
        }
        for j in ends(i) {
            keep[j] = keep[j].min((1.0 - excess / smoothed).max(0.0));
        }
    }
    for (c, keep) in corners.iter_mut().zip(keep) {
        if let Some(c) = c {
            c.smoothing *= keep;
        }
    }
}

/// The corner radius a panel shows for `shape` at `w` × `h` points: `corners.radius`, or for a `roundRect` preset the
/// radius its `adj` gives (16667 by default, held to 0 to 50000, in 100000ths of the shorter side).
pub fn corner_radius(shape: &Shape, w: f32, h: f32) -> f32 {
    match &shape.geometry {
        Geometry::Preset(p) if p.name.as_str() == "roundRect" => {
            let adj = p
                .adjust
                .iter()
                .find(|(name, _)| name == "adj")
                .map_or(ROUND_RECT_ADJ, |(_, v)| *v)
                .clamp(0, i64::from(MAX_CORNER));
            w.min(h).max(0.0) * adj as f32 / 100_000.0
        }
        _ => shape.corners.radius,
    }
}
