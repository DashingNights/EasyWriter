//! Any geometry as its own points: the outline before corner rounding as a vector network.

use ew_doc::freeform::NodeKind;
use ew_doc::shape::{FillRule, Geometry, Network, Region, Segment, Shape, Vertex};
use kurbo::{BezPath, ParamCurve, PathSeg, Point, Vec2};

use crate::outline::{PartFill, parts, rescaled, stretch};
use crate::subpath::subpaths;

/// How close to in line, as a share of the handles' lengths, two handles must be to make a smooth or straight point, and
/// how close in length to make it smooth.
const IN_LINE: f64 = 1e-9;

/// `shape`'s outline before corner rounding at its own size `w` × `h` as a network of that size: one vertex per point,
/// one segment per curve running the way the outline runs (a closed subpath's closing point the vertex it started at),
/// one region per filled part with one loop per subpath, the segments of an unstroked part bare, and an unfilled part's
/// segments in no region. A one-point path of [`Lines`](ew_doc::shape::Lines), which draws nothing, is a vertex of
/// its own after the rest. A network is rescaled to `w` × `h`.
pub fn lift(shape: &Shape, w: f32, h: f32) -> Network {
    if let Geometry::Network(n) = &shape.geometry {
        return rescaled(n, w, h);
    }
    let mut net = Network {
        size: [w, h],
        ..Network::default()
    };
    // The handle into each vertex and out of it, for its kind.
    let mut handles: Vec<(Vec2, Vec2)> = Vec::new();
    for part in parts(&shape.geometry, w, h) {
        let loops = push_loops(&mut net, &mut handles, &part.path, !part.stroked);
        let fills = match part.fill {
            PartFill::Shape => Some(None),
            PartFill::Own(layers) => Some(Some(layers)),
            PartFill::None => None,
        };
        if let Some(fills) = fills {
            net.regions.push(Region {
                loops,
                rule: part.rule,
                fills,
            });
        }
    }
    if let Geometry::Lines(l) = &shape.geometry {
        let [sx, sy] = stretch(l.size, w, h);
        for p in l.paths.iter().filter(|p| p.pts.len() == 1) {
            let [x, y] = p.pts[0];
            add_vertex(
                &mut net,
                &mut handles,
                Point::new(f64::from(x) * sx, f64::from(y) * sy),
            );
        }
    }
    set_kinds(&mut net, handles);
    net.rule = FillRule::NonZero;
    net
}

/// One region filled even-odd from closed contours in a space of `size`: one loop per contour,
/// every segment stroked, vertex kinds as `lift` gives them.
pub fn region_network(contours: &[BezPath], size: [f32; 2]) -> Network {
    let mut net = Network {
        size,
        ..Network::default()
    };
    let mut handles = Vec::new();
    let mut loops = Vec::new();
    for contour in contours {
        loops.extend(push_loops(
            &mut net,
            &mut handles,
            contour,
            /* bare */ false,
        ));
    }
    set_kinds(&mut net, handles);
    if !loops.is_empty() {
        net.regions.push(Region {
            loops,
            rule: FillRule::EvenOdd,
            fills: None,
        });
    }
    net
}

/// `path`'s subpaths added to `net`, one vertex per point and one segment per curve, each vertex's two handles recorded
/// in `handles`: one loop of vertices per subpath.
fn push_loops(
    net: &mut Network,
    handles: &mut Vec<(Vec2, Vec2)>,
    path: &BezPath,
    bare: bool,
) -> Vec<Vec<u32>> {
    let mut loops = Vec::new();
    for sub in subpaths(path) {
        let first = net.vertices.len() as u32;
        let mut lp = vec![first];
        add_vertex(net, handles, sub.segs[0].start());
        let last = sub.segs.len() - 1;
        for (i, seg) in sub.segs.iter().enumerate() {
            let a = *lp.last().unwrap_or(&first);
            let b = if sub.closed && i == last {
                first
            } else {
                add_vertex(net, handles, seg.end())
            };
            let (ta, tb) = tangents(seg);
            net.segments.push(Segment {
                a,
                b,
                ta: to_f32(ta),
                tb: to_f32(tb),
                bare,
            });
            handles[a as usize].1 = ta;
            handles[b as usize].0 = tb;
            if b != first {
                lp.push(b);
            }
        }
        loops.push(lp);
    }
    loops
}

fn set_kinds(net: &mut Network, handles: Vec<(Vec2, Vec2)>) {
    for (v, (into, out)) in net.vertices.iter_mut().zip(handles) {
        v.kind = kind(into, out);
    }
}

fn add_vertex(net: &mut Network, handles: &mut Vec<(Vec2, Vec2)>, at: Point) -> u32 {
    net.vertices.push(Vertex {
        at: [at.x as f32, at.y as f32],
        kind: NodeKind::Corner,
        corner: None,
    });
    handles.push((Vec2::ZERO, Vec2::ZERO));
    net.vertices.len() as u32 - 1
}

/// A segment's handles from its two ends, zero for a straight segment.
fn tangents(seg: &PathSeg) -> (Vec2, Vec2) {
    match seg {
        PathSeg::Line(_) => (Vec2::ZERO, Vec2::ZERO),
        PathSeg::Quad(q) => {
            let c = q.raise();
            (c.p1 - c.p0, c.p2 - c.p3)
        }
        PathSeg::Cubic(c) => (c.p1 - c.p0, c.p2 - c.p3),
    }
}

fn to_f32(v: Vec2) -> [f32; 2] {
    [v.x as f32, v.y as f32]
}

/// A point whose two handles are in line and opposite is smooth when they are as long as each other and straight when
/// not; any other point is a corner.
fn kind(into: Vec2, out: Vec2) -> NodeKind {
    let (a, b) = (into.hypot(), out.hypot());
    if a == 0.0 || b == 0.0 {
        return NodeKind::Corner;
    }
    let in_line = into.cross(out).abs() <= IN_LINE * a * b && into.dot(out) < 0.0;
    match (in_line, (a - b).abs() <= IN_LINE * a.max(b)) {
        (false, _) => NodeKind::Corner,
        (true, true) => NodeKind::Smooth,
        (true, false) => NodeKind::Straight,
    }
}
