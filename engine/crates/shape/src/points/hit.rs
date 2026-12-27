use std::collections::BTreeSet;

use ew_doc::shape::Network;
use kurbo::{CubicBez, Line, ParamCurveNearest, Point};

use super::curve::{control_box, controls, point, straight, vec};
use super::picked::Picked;
use crate::measure::NEAREST_ACCURACY;
use crate::network_edit::Side;

/// What a press at a place of a network's own space lands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointHit {
    Vertex(u32),
    /// The handle at one end of a segment.
    Handle {
        segment: u32,
        side: Side,
    },
    /// A segment, at the parameter `t` of its nearest point: on a straight segment the share of the way from `a` to `b`.
    Segment {
        segment: u32,
        t: f32,
    },
    Nothing,
}

/// The work one [`hit_measured`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitWork {
    /// Box tests: one for each vertex, each shown handle end and each segment's control box.
    pub boxes: usize,
    /// Curves evaluated for their nearest point.
    pub curves: usize,
}

/// [`hit_measured`] without the count.
pub fn hit(net: &Network, at: [f32; 2], px: f32, shown: &Picked) -> PointHit {
    hit_measured(net, at, px, shown).0
}

/// What `at` hits in `net`, where `px` is half a target's side in own-space units, and the work it took.
///
/// A vertex and a handle end are hit in the square of side `2 * px` centred on them, and a segment within `px` of its
/// nearest point. A vertex wins over a handle and a handle over a segment. Among vertices one in `shown.vertices` wins,
/// then the nearest, then the lower index; among handles the nearest, then the lower segment, then `A`; among segments
/// the nearest, then the lower index. The handles shown are both ends of every segment at a vertex of
/// `shown.vertices`, both ends of every segment of `shown.segments`, and `shown.handle`, each with a tangent that is
/// not zero; an index past the network is ignored. A curve is evaluated only for a segment whose control box, grown by
/// `px`, holds `at`.
pub fn hit_measured(net: &Network, at: [f32; 2], px: f32, shown: &Picked) -> (PointHit, HitWork) {
    let p = point(at);
    let r = f64::from(px);
    let mut work = HitWork::default();
    let in_square = |q: Point| (p.x - q.x).abs() <= r && (p.y - q.y).abs() <= r;

    // Each shown end as its segment and whether it is the `B` end, since `Side` has no order.
    let mut ends: BTreeSet<(u32, bool)> = BTreeSet::new();
    let mut segment: Option<(f64, u32, f64)> = None;
    for (i, s) in (0u32..).zip(&net.segments) {
        if shown.segments.contains(&i)
            || shown.vertices.contains(&s.a)
            || shown.vertices.contains(&s.b)
        {
            ends.extend([(i, false), (i, true)]);
        }
        let c = controls(net, s);
        let b = control_box(&c);
        work.boxes += 1;
        if !(b.x0 - r <= p.x && p.x <= b.x1 + r && b.y0 - r <= p.y && p.y <= b.y1 + r) {
            continue;
        }
        work.curves += 1;
        let near = if straight(s) {
            Line::new(c[0], c[3]).nearest(p, NEAREST_ACCURACY)
        } else {
            CubicBez::new(c[0], c[1], c[2], c[3]).nearest(p, NEAREST_ACCURACY)
        };
        if near.distance_sq <= r * r && segment.is_none_or(|(d, ..)| near.distance_sq < d) {
            segment = Some((near.distance_sq, i, near.t));
        }
    }
    if let Some((s, side)) = shown.handle
        && (s as usize) < net.segments.len()
    {
        ends.insert((s, side == Side::B));
    }

    let mut handle: Option<(f64, u32, Side)> = None;
    for (s, is_b) in ends {
        let seg = &net.segments[s as usize];
        let (v, t) = if is_b {
            (seg.b, seg.tb)
        } else {
            (seg.a, seg.ta)
        };
        if t == [0.0, 0.0] {
            continue;
        }
        let q = point(net.vertices[v as usize].at) + vec(t);
        work.boxes += 1;
        let d = (q - p).hypot2();
        if in_square(q) && handle.is_none_or(|(best, ..)| d < best) {
            handle = Some((d, s, if is_b { Side::B } else { Side::A }));
        }
    }

    let mut vertex: Option<((bool, f64), u32)> = None;
    for (i, v) in (0u32..).zip(&net.vertices) {
        let q = point(v.at);
        work.boxes += 1;
        if !in_square(q) {
            continue;
        }
        let key = (!shown.vertices.contains(&i), (q - p).hypot2());
        if vertex.is_none_or(|(best, _)| key < best) {
            vertex = Some((key, i));
        }
    }

    let found = match (vertex, handle, segment) {
        (Some((_, v)), ..) => PointHit::Vertex(v),
        (None, Some((_, segment, side)), _) => PointHit::Handle { segment, side },
        (None, None, Some((_, segment, t))) => PointHit::Segment {
            segment,
            t: t as f32,
        },
        (None, None, None) => PointHit::Nothing,
    };
    (found, work)
}
