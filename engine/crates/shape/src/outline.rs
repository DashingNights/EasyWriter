//! A shape's outline at its own size: its parts in paint order and the open ends of its stroked parts.

use std::collections::HashMap;

use kurbo::{BezPath, Point};
use ew_doc::shape::{FillRule, Geometry, Layer, Lines, Network, Region, Shape};

use crate::{corner, end, generator, preset};

/// A shape's curves at its own size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// In paint order.
    pub parts: Vec<Part>,
    /// The open ends of the stroked parts.
    pub ends: Vec<End>,
}

/// One filled area and its outline. Its path may hold several subpaths, which fill together under `rule`.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub path: BezPath,
    pub rule: FillRule,
    pub fill: PartFill,
    pub stroked: bool,
}

/// What a part is filled with.
#[derive(Clone, Debug, PartialEq)]
pub enum PartFill {
    /// The shape's fills.
    Shape,
    None,
    /// A network region's own fills.
    Own(Vec<Layer>),
}

/// An open end of an outline: where it is, the unit direction pointing off the path, and which end of the stroke it
/// takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub tip: [f32; 2],
    pub out: [f32; 2],
    pub start: bool,
}

/// `shape` at its own size `w` × `h` points: curves kept, corners rounded.
pub fn outline(shape: &Shape, w: f32, h: f32) -> Outline {
    let network = match &shape.geometry {
        Geometry::Network(n) => Some(rescaled(n, w, h)),
        _ => None,
    };
    let (parts, ends) = match &network {
        Some(n) => (network_parts(n), end::network_ends(n)),
        None => {
            let parts = parts(&shape.geometry, w, h);
            let ends = end::path_ends(&parts);
            (parts, ends)
        }
    };
    Outline {
        parts: corner::rounded(parts, shape, network.as_ref()),
        ends,
    }
}

/// The parts of `geometry` at `w` × `h` points before corner rounding.
pub(crate) fn parts(geometry: &Geometry, w: f32, h: f32) -> Vec<Part> {
    match geometry {
        Geometry::Preset(p) => preset_parts(p.name.as_str(), &p.adjust, w, h),
        Geometry::Rect => preset_parts("rect", &[], w, h),
        Geometry::Ellipse(sweep) => generator::ellipse(*sweep, w, h),
        Geometry::Polygon { sides } => vec![generator::filled(generator::polygon(*sides, w, h))],
        Geometry::Star { points, inner } => {
            vec![generator::filled(generator::star(*points, *inner, w, h))]
        }
        Geometry::Lines(lines) => lines_parts(lines, w, h),
        Geometry::Network(n) => network_parts(&rescaled(n, w, h)),
    }
}

/// One part per path of preset `name`'s definition, or of `rect`'s for a name the definitions do not hold.
pub(crate) fn preset_parts(name: &str, adj: &[(String, i64)], w: f32, h: f32) -> Vec<Part> {
    let Some(def) = preset::definition(name).or_else(|| preset::definition("rect")) else {
        return Vec::new();
    };
    preset::paths(def, adj, w, h)
        .into_iter()
        .map(|p| Part {
            path: p.path,
            rule: p.def.rule,
            fill: if p.def.filled {
                PartFill::Shape
            } else {
                PartFill::None
            },
            stroked: p.def.stroked,
        })
        .collect()
}

/// How a space of `size` stretches over `w` × `h` on each axis: an axis of `size` that is 0 maps with factor 1.
pub(crate) fn stretch(size: [f32; 2], w: f32, h: f32) -> [f64; 2] {
    let factor = |side: f32, to: f32| {
        if side > 0.0 {
            f64::from(to) / f64::from(side)
        } else {
            1.0
        }
    };
    [factor(size[0], w), factor(size[1], h)]
}

fn point([x, y]: [f32; 2]) -> Point {
    Point::new(f64::from(x), f64::from(y))
}

/// Each path one part, filled with the shape's fills when closed and with none when open, every one stroked.
fn lines_parts(lines: &Lines, w: f32, h: f32) -> Vec<Part> {
    let [sx, sy] = stretch(lines.size, w, h);
    lines
        .paths
        .iter()
        .filter(|p| !p.pts.is_empty())
        .map(|p| {
            let mut path = BezPath::new();
            for (i, [x, y]) in p.pts.iter().enumerate() {
                let at = Point::new(f64::from(*x) * sx, f64::from(*y) * sy);
                if i == 0 {
                    path.move_to(at);
                } else {
                    path.line_to(at);
                }
            }
            if p.closed {
                path.close_path();
            }
            Part {
                path,
                rule: FillRule::NonZero,
                fill: if p.closed {
                    PartFill::Shape
                } else {
                    PartFill::None
                },
                stroked: true,
            }
        })
        .collect()
}

/// `n` with its points and tangents stretched from its `size` to `w` × `h`, and its `size` set to it.
pub(crate) fn rescaled(n: &Network, w: f32, h: f32) -> Network {
    let [sx, sy] = stretch(n.size, w, h);
    let scale = |[x, y]: [f32; 2]| [(f64::from(x) * sx) as f32, (f64::from(y) * sy) as f32];
    let mut out = n.clone();
    out.size = [w, h];
    for v in &mut out.vertices {
        v.at = scale(v.at);
    }
    for s in &mut out.segments {
        (s.ta, s.tb) = (scale(s.ta), scale(s.tb));
    }
    out
}

/// One segment of a network walked one way.
#[derive(Clone, Copy)]
pub(crate) struct Step {
    pub(crate) segment: usize,
    pub(crate) forward: bool,
}

/// A run of segments through vertices that have two, walked one way; closed when it ends where it began.
struct Chain {
    steps: Vec<Step>,
    closed: bool,
}

/// The chains the segments `keep` lets through make: each from a vertex that does not have two of them to the next such
/// vertex, then each loop of vertices that all have two.
fn chains(n: &Network, keep: impl Fn(usize) -> bool) -> Vec<Chain> {
    let vertices = n.vertices.len();
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); vertices];
    for (i, s) in n.segments.iter().enumerate() {
        let (a, b) = (s.a as usize, s.b as usize);
        if keep(i) && a < vertices && b < vertices {
            at[a].push(i);
            at[b].push(i);
        }
    }
    let mut used = vec![false; n.segments.len()];
    let mut out = Vec::new();
    let walk = |from: usize, first: usize, used: &mut Vec<bool>| {
        let mut steps = Vec::new();
        let (mut v, mut s) = (from, first);
        loop {
            used[s] = true;
            let seg = &n.segments[s];
            let forward = seg.a as usize == v;
            steps.push(Step {
                segment: s,
                forward,
            });
            v = if forward { seg.b } else { seg.a } as usize;
            if v == from || at[v].len() != 2 {
                break;
            }
            match at[v].iter().find(|&&next| !used[next]) {
                Some(&next) => s = next,
                None => break,
            }
        }
        Chain {
            steps,
            closed: v == from,
        }
    };
    for ends_only in [true, false] {
        for (v, list) in at.iter().enumerate() {
            if ends_only && list.len() == 2 {
                continue;
            }
            for &s in list {
                if !used[s] {
                    out.push(walk(v, s, &mut used));
                }
            }
        }
    }
    out
}

/// The segment from `step`'s start to its end as a cubic's control points (a straight segment's handles on its ends).
pub(crate) fn step_points(n: &Network, step: Step) -> [Point; 4] {
    let s = &n.segments[step.segment];
    let at = |i: u32| point(n.vertices.get(i as usize).map_or([0.0, 0.0], |v| v.at));
    let (a, b) = (at(s.a), at(s.b));
    let (ca, cb) = (a + point(s.ta).to_vec2(), b + point(s.tb).to_vec2());
    if step.forward {
        [a, ca, cb, b]
    } else {
        [b, cb, ca, a]
    }
}

/// Appends `step` to `path`, a straight segment as a line.
fn push_step(path: &mut BezPath, n: &Network, step: Step) {
    let s = &n.segments[step.segment];
    let [_, c1, c2, end] = step_points(n, step);
    if s.ta == [0.0, 0.0] && s.tb == [0.0, 0.0] {
        path.line_to(end);
    } else {
        path.curve_to(c1, c2, end);
    }
}

/// Appends `steps` to `path` as one subpath.
fn push_chain(path: &mut BezPath, n: &Network, steps: &[Step], closed: bool) {
    let Some(&first) = steps.first() else { return };
    path.move_to(step_points(n, first)[0]);
    for &step in steps {
        push_step(path, n, step);
    }
    if closed {
        path.close_path();
    }
}

/// The steps that walk `region`'s loop: each pair of neighbours in the loop by the segment between them, either way.
fn loop_steps(by_ends: &HashMap<(u32, u32), usize>, lp: &[u32]) -> Vec<Step> {
    let mut steps = Vec::new();
    for (i, &a) in lp.iter().enumerate() {
        let b = lp[(i + 1) % lp.len()];
        if let Some(&segment) = by_ends.get(&(a, b)) {
            steps.push(Step {
                segment,
                forward: true,
            });
        } else if let Some(&segment) = by_ends.get(&(b, a)) {
            steps.push(Step {
                segment,
                forward: false,
            });
        }
    }
    steps
}

/// Each region (or, with none, each closed chain) one filled, unstroked part; then one unfilled part stroking every
/// segment that is not bare, each once.
pub(crate) fn network_parts(n: &Network) -> Vec<Part> {
    let mut parts = Vec::new();
    if n.regions.is_empty() {
        for c in chains(n, |_| true).into_iter().filter(|c| c.closed) {
            let mut path = BezPath::new();
            push_chain(&mut path, n, &c.steps, true);
            parts.push(area(path, n.rule, None));
        }
    } else {
        let by_ends: HashMap<(u32, u32), usize> = n
            .segments
            .iter()
            .enumerate()
            .map(|(i, s)| ((s.a, s.b), i))
            .collect();
        for Region { loops, rule, fills } in &n.regions {
            let mut path = BezPath::new();
            for lp in loops.iter().filter(|lp| !lp.is_empty()) {
                push_chain(&mut path, n, &loop_steps(&by_ends, lp), true);
            }
            parts.push(area(path, *rule, fills.clone()));
        }
    }
    let mut path = BezPath::new();
    for c in chains(n, |i| !n.segments[i].bare) {
        push_chain(&mut path, n, &c.steps, c.closed);
    }
    parts.push(Part {
        path,
        rule: n.rule,
        fill: PartFill::None,
        stroked: true,
    });
    parts
}

fn area(path: BezPath, rule: FillRule, fills: Option<Vec<Layer>>) -> Part {
    Part {
        path,
        rule,
        fill: fills.map_or(PartFill::Shape, PartFill::Own),
        stroked: false,
    }
}
