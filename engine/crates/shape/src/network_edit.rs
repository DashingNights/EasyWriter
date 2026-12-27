//! What the vector edit tools do to a network: each edit in the shape's own space, keeping every chain running one way.

use std::collections::BTreeMap;

use ew_doc::freeform::NodeKind;
use ew_doc::shape::{Network, Segment, Vertex};
use kurbo::{CubicBez, ParamCurve, Point, Vec2};
use serde::{Deserialize, Serialize};

use crate::edit::Refusal;

/// One end of a segment: `A` where it starts, `B` where it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    A,
    B,
}

/// An edit of a network's points. Vertices and segments are named by their index; coordinates and tangents are points of
/// the shape's own space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkEdit {
    /// Each vertex to its new place, its tangents moving with it.
    Move {
        to: Vec<(u32, [f32; 2])>,
    },
    /// A segment's tangent at its `a` or `b` end; zero is straight. At a vertex with exactly two segment ends, a smooth
    /// vertex turns the other tangent opposite at the same length and a straight one opposite at its own length.
    Tangent {
        set: Vec<(u32, Side, [f32; 2])>,
    },
    /// The vertices' kind. A smooth or straight vertex with two segment ends lines its tangents up along the outgoing
    /// one; with both zero, and always for an automatic one, each lies along the line through the two neighbours, a third
    /// of the way to its own.
    Kind {
        vertices: Vec<u32>,
        kind: NodeKind,
    },
    /// The vertices' own corner radius in points; `None` takes the shape's.
    Corner {
        vertices: Vec<u32>,
        radius: Option<f32>,
    },
    Insert(Insertion),
    /// New vertices and segments. A segment's `a` and `b` name a vertex of the network or, from the network's vertex
    /// count on, one of `vertices`. It makes no region.
    Add {
        vertices: Vec<Vertex>,
        segments: Vec<Segment>,
    },
    /// The segments go, and the vertices with every segment touching them. With `heal`, a vertex with one segment ending
    /// at it and one starting from it becomes one segment from the first's start to the second's end.
    Delete {
        vertices: Vec<u32>,
        segments: Vec<u32>,
        heal: bool,
    },
    /// Each segment split at its `t` (0 to 1, ends excluded), the halves parting at two new vertices.
    Cut {
        at: Vec<(u32, f32)>,
    },
    /// A new segment between two vertices with at most one segment each, from the chain's end to its start; two vertices
    /// at one place merge instead. `smooth` gives it tangents continuing each end's way, a third of the gap long.
    Join {
        a: u32,
        b: u32,
        smooth: bool,
    },
    /// The open chain through `vertex` closed by a straight segment from its end to its start.
    Close {
        vertex: u32,
    },
}

/// A new vertex.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Insertion {
    /// On `segment` at `t` (0 to 1, ends excluded), splitting it with no change to the figure: the new vertex is the last,
    /// smooth on a curve and a corner on a straight segment, and the region loops through the segment pass through it.
    Split { segment: u32, t: f32 },
    /// At `at`. With `from`, a straight segment joins them, from the new vertex when `from` starts a chain and to it
    /// otherwise.
    Point { at: [f32; 2], from: Option<u32> },
}

/// Each vertex's segment ends.
type Ends = Vec<Vec<(usize, Side)>>;

/// Where one edit put the parts it was given, in the numbering it was given.
#[derive(Debug, Default)]
pub(crate) struct Moved {
    /// The vertex count and the segment count before the edit; a part at or past them after it is new.
    pub(crate) before: [u32; 2],
    /// Each old vertex's new index, `None` when it went; empty when every index is kept.
    pub(crate) vertices: Vec<Option<u32>>,
    /// As `vertices`, for the segments.
    pub(crate) segments: Vec<Option<u32>>,
    /// Each old segment end whose handle is now at another segment end, or gone. A target below `before[1]` is an old
    /// index; one at or past it is new. An end not listed is at its segment's new index on the same side.
    pub(crate) ends: Vec<((u32, Side), Option<(u32, Side)>)>,
}

/// Runs `edit` on `n`, then drops each region loop that two vertices no segment joins have broken and each region left
/// with none, as `sanitized` does. Refused, `n` is unchanged.
pub(crate) fn run(n: &mut Network, edit: &NetworkEdit) -> Result<Moved, Refusal> {
    let mut moved = Moved {
        before: [n.vertices.len() as u32, n.segments.len() as u32],
        ..Moved::default()
    };
    match edit {
        NetworkEdit::Move { to } => {
            vertices(n, to.iter().map(|(v, _)| *v))?;
            for &(v, p) in to {
                n.vertices[v as usize].at = p;
            }
        }
        NetworkEdit::Tangent { set } => {
            segments(n, set.iter().map(|(s, ..)| *s))?;
            let ends = ends(n);
            for &(s, side, t) in set {
                tangent(n, &ends, (s as usize, side), vec(t));
            }
        }
        NetworkEdit::Kind {
            vertices: list,
            kind,
        } => {
            vertices(n, list.iter().copied())?;
            let ends = ends(n);
            for &v in list {
                n.vertices[v as usize].kind = *kind;
                line_up(n, &ends, v);
            }
        }
        NetworkEdit::Corner {
            vertices: list,
            radius,
        } => {
            vertices(n, list.iter().copied())?;
            for &v in list {
                n.vertices[v as usize].corner = *radius;
            }
        }
        NetworkEdit::Insert(Insertion::Split { segment, t }) => {
            segments(n, [*segment])?;
            let t = within(*t)?;
            let s = n.segments[*segment as usize];
            let mid = split(n, *segment as usize, t);
            n.vertices[mid as usize].kind = if straight(&s) {
                NodeKind::Corner
            } else {
                NodeKind::Smooth
            };
            thread(n, s.a, s.b, mid);
            let second = n.segments.len() as u32 - 1;
            moved
                .ends
                .push(((*segment, Side::B), Some((second, Side::B))));
        }
        NetworkEdit::Insert(Insertion::Point { at, from }) => {
            vertices(n, *from)?;
            let new = n.vertices.len() as u32;
            let joined = from.map(|f| match ends(n)[f as usize].as_slice() {
                [(_, Side::A)] => (new, f),
                _ => (f, new),
            });
            n.vertices.push(corner(*at));
            if let Some((a, b)) = joined {
                n.segments.push(between(a, b));
            }
        }
        NetworkEdit::Add {
            vertices: added,
            segments: joined,
        } => {
            let count = n.vertices.len() + added.len();
            let mut ends = joined.iter().flat_map(|s| [s.a, s.b]);
            if let Some(v) = ends.find(|v| *v as usize >= count) {
                return Err(Refusal::NoVertex(v));
            }
            n.vertices.extend_from_slice(added);
            n.segments.extend_from_slice(joined);
        }
        NetworkEdit::Delete {
            vertices: list,
            segments: cut,
            heal,
        } => {
            vertices(n, list.iter().copied())?;
            segments(n, cut.iter().copied())?;
            delete(n, list, cut, *heal, &mut moved);
        }
        NetworkEdit::Cut { at } => {
            segments(n, at.iter().map(|(s, _)| *s))?;
            let mut by_segment: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
            for &(s, t) in at {
                by_segment.entry(s as usize).or_default().push(within(t)?);
            }
            for (s, mut ts) in by_segment {
                ts.sort_by(f64::total_cmp);
                ts.dedup();
                let last = cut(n, s, &ts);
                moved
                    .ends
                    .push(((s as u32, Side::B), Some((last, Side::B))));
            }
        }
        NetworkEdit::Join { a, b, smooth } => join(n, *a, *b, *smooth, &mut moved)?,
        NetworkEdit::Close { vertex } => close(n, *vertex)?,
    }
    n.drop_broken_loops();
    Ok(moved)
}

fn vertices(n: &Network, list: impl IntoIterator<Item = u32>) -> Result<(), Refusal> {
    match list.into_iter().find(|v| *v as usize >= n.vertices.len()) {
        Some(v) => Err(Refusal::NoVertex(v)),
        None => Ok(()),
    }
}

fn segments(n: &Network, list: impl IntoIterator<Item = u32>) -> Result<(), Refusal> {
    match list.into_iter().find(|s| *s as usize >= n.segments.len()) {
        Some(s) => Err(Refusal::NoSegment(s)),
        None => Ok(()),
    }
}

/// `t` when it lies strictly between a segment's ends.
fn within(t: f32) -> Result<f64, Refusal> {
    if t > 0.0 && t < 1.0 {
        Ok(f64::from(t))
    } else {
        Err(Refusal::OffSegment(t))
    }
}

fn ends(n: &Network) -> Ends {
    let mut ends = vec![Vec::new(); n.vertices.len()];
    for (i, s) in n.segments.iter().enumerate() {
        ends[s.a as usize].push((i, Side::A));
        ends[s.b as usize].push((i, Side::B));
    }
    ends
}

fn vec([x, y]: [f32; 2]) -> Vec2 {
    Vec2::new(f64::from(x), f64::from(y))
}

fn to_f32(v: Vec2) -> [f32; 2] {
    [v.x as f32, v.y as f32]
}

fn at(n: &Network, v: u32) -> Point {
    vec(n.vertices[v as usize].at).to_point()
}

fn corner(at: [f32; 2]) -> Vertex {
    Vertex {
        at,
        kind: NodeKind::Corner,
        corner: None,
    }
}

/// A straight segment from `a` to `b`.
fn between(a: u32, b: u32) -> Segment {
    Segment {
        a,
        b,
        ..Segment::default()
    }
}

fn straight(s: &Segment) -> bool {
    s.ta == [0.0; 2] && s.tb == [0.0; 2]
}

fn tangent_of(n: &Network, (s, side): (usize, Side)) -> Vec2 {
    let s = &n.segments[s];
    vec(match side {
        Side::A => s.ta,
        Side::B => s.tb,
    })
}

fn set_tangent(n: &mut Network, (s, side): (usize, Side), t: Vec2) {
    let s = &mut n.segments[s];
    match side {
        Side::A => s.ta = to_f32(t),
        Side::B => s.tb = to_f32(t),
    }
}

fn vertex_of(n: &Network, (s, side): (usize, Side)) -> u32 {
    let s = &n.segments[s];
    match side {
        Side::A => s.a,
        Side::B => s.b,
    }
}

/// The vertex at the other end of an end's segment.
fn across(n: &Network, (s, side): (usize, Side)) -> u32 {
    let s = &n.segments[s];
    match side {
        Side::A => s.b,
        Side::B => s.a,
    }
}

/// Sets one tangent, and at a vertex with two segment ends moves the other as the vertex's kind says.
fn tangent(n: &mut Network, ends: &Ends, end: (usize, Side), t: Vec2) {
    set_tangent(n, end, t);
    let v = vertex_of(n, end);
    let [x, y] = ends[v as usize].as_slice() else {
        return;
    };
    let other = if *x == end { *y } else { *x };
    let moved = match n.vertices[v as usize].kind {
        NodeKind::Smooth => -t,
        NodeKind::Straight if t.hypot() > 0.0 => -t.normalize() * tangent_of(n, other).hypot(),
        NodeKind::Straight | NodeKind::Corner | NodeKind::Auto => return,
    };
    set_tangent(n, other, moved);
}

/// Lines up the tangents at `v` as its kind says, when it has two segment ends.
fn line_up(n: &mut Network, ends: &Ends, v: u32) {
    let [x, y] = ends[v as usize].as_slice() else {
        return;
    };
    // The outgoing end is the one the vertex starts, the first when it starts both or neither.
    let (out, into) = if y.1 == Side::A && x.1 == Side::B {
        (*y, *x)
    } else {
        (*x, *y)
    };
    let (t_out, t_in) = (tangent_of(n, out), tangent_of(n, into));
    let zero = t_out == Vec2::ZERO && t_in == Vec2::ZERO;
    let (t_out, t_in) = match n.vertices[v as usize].kind {
        NodeKind::Corner => return,
        NodeKind::Auto => along_neighbours(n, v, out, into),
        NodeKind::Smooth | NodeKind::Straight if zero => along_neighbours(n, v, out, into),
        NodeKind::Smooth if t_out == Vec2::ZERO => (-t_in, t_in),
        NodeKind::Smooth => (t_out, -t_out),
        NodeKind::Straight if t_out == Vec2::ZERO => return,
        NodeKind::Straight => (t_out, -t_out.normalize() * t_in.hypot()),
    };
    set_tangent(n, out, t_out);
    set_tangent(n, into, t_in);
}

/// The two tangents at `v` along the line through its neighbours, each a third of the way to its own; zero when the
/// neighbours are at one place.
fn along_neighbours(n: &Network, v: u32, out: (usize, Side), into: (usize, Side)) -> (Vec2, Vec2) {
    let here = at(n, v);
    let (next, prev) = (at(n, across(n, out)), at(n, across(n, into)));
    let line = next - prev;
    if line.hypot() == 0.0 {
        return (Vec2::ZERO, Vec2::ZERO);
    }
    let u = line.normalize();
    (
        u * (next - here).hypot() / 3.0,
        -u * (prev - here).hypot() / 3.0,
    )
}

/// Splits segment `s` at `t` by de Casteljau: the first half keeps its index and the second is the last segment, with a
/// new last vertex, a corner, between them. Returns that vertex.
fn split(n: &mut Network, s: usize, t: f64) -> u32 {
    let seg = n.segments[s];
    let mid = n.vertices.len() as u32;
    let (first, second) = if straight(&seg) {
        let p = at(n, seg.a).lerp(at(n, seg.b), t);
        n.vertices.push(corner(to_f32(p.to_vec2())));
        (Segment { b: mid, ..seg }, Segment { a: mid, ..seg })
    } else {
        let (a, b) = (at(n, seg.a), at(n, seg.b));
        let c = CubicBez::new(a, a + vec(seg.ta), b + vec(seg.tb), b);
        let (h1, h2) = (c.subsegment(0.0..t), c.subsegment(t..1.0));
        n.vertices.push(corner(to_f32(h1.p3.to_vec2())));
        (
            Segment {
                b: mid,
                ta: to_f32(h1.p1 - h1.p0),
                tb: to_f32(h1.p2 - h1.p3),
                ..seg
            },
            Segment {
                a: mid,
                ta: to_f32(h2.p1 - h2.p0),
                tb: to_f32(h2.p2 - h2.p3),
                ..seg
            },
        )
    };
    n.segments[s] = first;
    n.segments.push(second);
    mid
}

/// Puts `mid` in each loop at the step the outline walks segment `a` to `b` by, which is the loop's `(a, b)` pair when it
/// has one and its `(b, a)` pair otherwise.
fn thread(n: &mut Network, a: u32, b: u32, mid: u32) {
    for l in n.regions.iter_mut().flat_map(|r| &mut r.loops) {
        let len = l.len();
        let step = |pair| (0..len).find(|&i| (l[i], l[(i + 1) % len]) == pair);
        if let Some(i) = step((a, b)).or_else(|| step((b, a))) {
            l.insert(i + 1, mid);
        }
    }
}

/// Cuts segment `s` at each of `ts`, in order, the halves parting at two new vertices. Returns the last piece.
fn cut(n: &mut Network, s: usize, ts: &[f64]) -> u32 {
    let (mut rest, mut done) = (s, 0.0);
    for &t in ts {
        let mid = split(n, rest, (t - done) / (1.0 - done));
        let twin = n.vertices.len() as u32;
        n.vertices.push(n.vertices[mid as usize]);
        rest = n.segments.len() - 1;
        n.segments[rest].a = twin;
        done = t;
    }
    rest as u32
}

/// Folds into `ends` a heal that gives `into` the far end of `out`: the handle at `into`'s `b` and the one at `out`'s `a`
/// go, and the one at `out`'s `b` moves to `into`'s.
fn healed(ends: &mut Vec<((u32, Side), Option<(u32, Side)>)>, into: u32, out: u32) {
    let step = |at: (u32, Side)| match at {
        (s, Side::B) if s == into => None,
        (s, Side::A) if s == out => None,
        (s, Side::B) if s == out => Some((into, Side::B)),
        other => Some(other),
    };
    for (_, to) in ends.iter_mut() {
        *to = to.and_then(step);
    }
    for from in [(into, Side::B), (out, Side::A), (out, Side::B)] {
        if !ends.iter().any(|(listed, _)| *listed == from) {
            ends.push((from, step(from)));
        }
    }
}

fn delete(n: &mut Network, list: &[u32], cut: &[u32], heal: bool, moved: &mut Moved) {
    let mut gone_s = vec![false; n.segments.len()];
    for &s in cut {
        gone_s[s as usize] = true;
    }
    let mut gone_v = vec![false; n.vertices.len()];
    let mut ends = ends(n);
    for list in &mut ends {
        list.retain(|(s, _)| !gone_s[*s]);
    }
    for &v in list {
        gone_v[v as usize] = true;
        if !heal {
            continue;
        }
        let (into, out) = match ends[v as usize].as_slice() {
            [(i, Side::B), (o, Side::A)] | [(o, Side::A), (i, Side::B)] if i != o => (*i, *o),
            _ => continue,
        };
        let o = n.segments[out];
        let s = &mut n.segments[into];
        (s.b, s.tb) = (o.b, o.tb);
        gone_s[out] = true;
        healed(&mut moved.ends, into as u32, out as u32);
        for e in &mut ends[o.b as usize] {
            if *e == (out, Side::B) {
                *e = (into, Side::B);
            }
        }
        ends[v as usize].clear();
    }
    (moved.vertices, moved.segments) = remove(n, &gone_v, &gone_s);
}

/// Each index's new index when the parts `kept` lets through are numbered again in order, `None` for one that goes.
fn numbered(kept: impl IntoIterator<Item = bool>) -> Vec<Option<u32>> {
    let mut next = 0u32;
    kept.into_iter()
        .map(|k| {
            k.then(|| {
                next += 1;
                next - 1
            })
        })
        .collect()
}

/// Drops the marked segments, and the marked vertices with every segment touching them and their loop entries, and
/// numbers the rest again. Returns each old vertex's and each old segment's new index.
fn remove(
    n: &mut Network,
    gone_v: &[bool],
    gone_s: &[bool],
) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let index = numbered(gone_v.iter().map(|gone| !gone));
    let renumbered = |v: &mut u32| match index[*v as usize] {
        Some(i) => {
            *v = i;
            true
        }
        None => false,
    };
    let mut kept_s = Vec::with_capacity(gone_s.len());
    let mut i = 0;
    n.segments.retain_mut(|s| {
        i += 1;
        let kept = !gone_s[i - 1] && renumbered(&mut s.a) && renumbered(&mut s.b);
        kept_s.push(kept);
        kept
    });
    let mut k = 0;
    n.vertices.retain(|_| {
        k += 1;
        !gone_v[k - 1]
    });
    for l in n.regions.iter_mut().flat_map(|r| &mut r.loops) {
        l.retain_mut(renumbered);
    }
    (index, numbered(kept_s))
}

/// The run of segments from vertex `v` along segment `s` through vertices with two segment ends, and the vertex it stops
/// at: one with another count, or `v` again.
fn walk(n: &Network, ends: &Ends, v: u32, s: usize) -> (Vec<usize>, u32) {
    let (mut here, mut s) = (v, s);
    let mut run = Vec::new();
    loop {
        run.push(s);
        let seg = &n.segments[s];
        let next = if seg.a == here { seg.b } else { seg.a };
        if next == v {
            return (run, next);
        }
        match ends[next as usize].as_slice() {
            [x, y] if x.0 != y.0 => {
                s = if x.0 == s { y.0 } else { x.0 };
                here = next;
            }
            _ => return (run, next),
        }
    }
}

/// Whether `v` starts its one segment (`Some(A)`), ends it (`Some(B)`), or has none (`None`); refused with more.
fn role(ends: &Ends, v: u32) -> Result<Option<Side>, Refusal> {
    match ends[v as usize].as_slice() {
        [] => Ok(None),
        [(_, side)] => Ok(Some(*side)),
        _ => Err(Refusal::NotAnEnd(v)),
    }
}

/// Turns round the chain from `v`, which has one segment: each segment's ends swap, and their tangents with them. Each
/// turned segment's handles swap sides in `moved`.
fn turn(n: &mut Network, ends: &Ends, v: u32, moved: &mut Moved) {
    let (run, _) = walk(n, ends, v, ends[v as usize][0].0);
    for i in run {
        let s = &mut n.segments[i];
        (s.a, s.b, s.ta, s.tb) = (s.b, s.a, s.tb, s.ta);
        let i = i as u32;
        moved.ends.push(((i, Side::A), Some((i, Side::B))));
        moved.ends.push(((i, Side::B), Some((i, Side::A))));
    }
}

/// The way a path travels at `v`'s one segment, a unit vector; `None` at a vertex with none, or no length.
fn travel(n: &Network, ends: &Ends, v: u32) -> Option<Vec2> {
    let [end] = ends[v as usize].as_slice() else {
        return None;
    };
    let t = tangent_of(n, *end);
    let way = match (end.1, t == Vec2::ZERO) {
        (Side::A, false) => t,
        (Side::B, false) => -t,
        (Side::A, true) => at(n, across(n, *end)) - at(n, v),
        (Side::B, true) => at(n, v) - at(n, across(n, *end)),
    };
    (way.hypot() > 0.0).then(|| way.normalize())
}

fn join(n: &mut Network, a: u32, b: u32, smooth: bool, moved: &mut Moved) -> Result<(), Refusal> {
    vertices(n, [a, b])?;
    if a == b {
        return Err(Refusal::JoinItself(a));
    }
    let unturned = ends(n);
    match (role(&unturned, a)?, role(&unturned, b)?) {
        (Some(Side::B), Some(Side::B)) => turn(n, &unturned, b, moved),
        (Some(Side::A), Some(Side::A)) => turn(n, &unturned, a, moved),
        _ => {}
    }
    let ends = ends(n);
    let (from, to) = match (role(&ends, a)?, role(&ends, b)?) {
        (Some(Side::A), _) | (_, Some(Side::B)) => (b, a),
        _ => (a, b),
    };
    if at(n, a) == at(n, b) {
        let gone: Vec<bool> = (0..n.vertices.len() as u32).map(|v| v == b).collect();
        for s in &mut n.segments {
            for v in [&mut s.a, &mut s.b] {
                if *v == b {
                    *v = a;
                }
            }
        }
        let (mut index, _) = remove(n, &gone, &vec![false; n.segments.len()]);
        index[b as usize] = index[a as usize];
        moved.vertices = index;
        return Ok(());
    }
    let reach = (at(n, to) - at(n, from)).hypot() / 3.0;
    let (ta, tb) = if smooth {
        (
            travel(n, &ends, from).map_or(Vec2::ZERO, |d| d * reach),
            travel(n, &ends, to).map_or(Vec2::ZERO, |d| -d * reach),
        )
    } else {
        (Vec2::ZERO, Vec2::ZERO)
    };
    n.segments.push(Segment {
        ta: to_f32(ta),
        tb: to_f32(tb),
        ..between(from, to)
    });
    Ok(())
}

fn close(n: &mut Network, v: u32) -> Result<(), Refusal> {
    vertices(n, [v])?;
    let ends = ends(n);
    let open = Err(Refusal::NotOnOpenPath(v));
    let tips = match ends[v as usize].as_slice() {
        [only] => [v, walk(n, &ends, v, only.0).1],
        [x, y] => {
            let (one, two) = (walk(n, &ends, v, x.0).1, walk(n, &ends, v, y.0).1);
            if one == v {
                return open;
            }
            [one, two]
        }
        _ => return open,
    };
    let (Ok(Some(p)), Ok(Some(_))) = (role(&ends, tips[0]), role(&ends, tips[1])) else {
        return open;
    };
    let (from, to) = match p {
        Side::A => (tips[1], tips[0]),
        Side::B => (tips[0], tips[1]),
    };
    n.segments.push(between(from, to));
    Ok(())
}
