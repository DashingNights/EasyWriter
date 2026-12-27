//! A shape's limits, and the one-form rule: a network that [`Lines`] can say becomes `Lines`, so the same points are always
//! stored the same way whatever made them (design, "Rules that give each shape one form").

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{
    Bind, Corners, DEFAULT_MITER, FillRule, Geometry, Layer, Lines, MAX_ALL_POINTS, MAX_COORD,
    MAX_COUNT, MAX_LAYERS, MAX_LINE_PATHS, MAX_LINE_POINTS, MAX_REGIONS, MAX_SEGMENTS,
    MAX_SOURCE_BYTES, MAX_VERTICES, MIN_COUNT, Network, Preset, PresetName, Region, STAR5_INNER,
    Segment, Shape, Stroke, Sweep,
};
use crate::freeform::{FreePath, NodeKind};
use crate::line_dash::{LineDash, MAX_DASH_STOPS};
use crate::wordart::clamp;

/// Most adjust values a preset keeps: what the docx reader keeps.
const MAX_ADJUSTS: usize = 16;

impl Shape {
    /// The same shape within its limits, safe to draw whatever file, command or agent it came from: lists past their
    /// limit cut at it, a point with a non-finite coordinate dropped and the rest held within [`MAX_COORD`], counts and
    /// shares in range, each paint through `Fill::sanitized` (a layer it refuses is dropped) and its bindings to the slots
    /// that fit, the effects through
    /// `ShapeEffects::sanitized`, per-corner radii on a `Rect` only, and a network that `Lines` can say as `Lines`.
    /// Sanitizing twice gives what sanitizing once gave.
    #[must_use]
    pub fn sanitized(self) -> Shape {
        let geometry = self.geometry.sanitized();
        let rect = matches!(geometry, Geometry::Rect);
        Shape {
            geometry,
            fills: layers(self.fills),
            stroke: self.stroke.sanitized(),
            corners: self.corners.sanitized(rect),
            effects: self.effects.sanitized(),
        }
    }
}

/// At most [`MAX_LAYERS`] layers, each paint through `Fill::sanitized`, each opacity held to 0 to 1 (1 when not finite)
/// and each binding through `Bind::sanitized`.
fn layers(list: Vec<Layer>) -> Vec<Layer> {
    list.into_iter()
        .filter_map(|layer| {
            Some(Layer {
                paint: layer.paint.sanitized()?,
                opacity: clamp(layer.opacity, 0.0, 1.0, 1.0),
                bind: layer.bind.sanitized(),
                ..layer
            })
        })
        .take(MAX_LAYERS)
        .collect()
}

/// Most slots a [`Bind`] keeps.
const MAX_SLOTS: usize = 8;
/// Longest slot name a [`Bind`] keeps, in characters.
const MAX_SLOT_NAME: usize = 16;
/// Longest record id a [`Bind`] keeps, in characters.
const MAX_RECORD_ID: usize = 64;

impl Bind {
    /// The first [`MAX_SLOTS`] slots in name order whose name is 1 to [`MAX_SLOT_NAME`] of `a`-`z`, `0`-`9` and `.`, and
    /// whose id is 1 to [`MAX_RECORD_ID`] of `0`-`9` and `a`-`z`.
    fn sanitized(self) -> Bind {
        let name = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.';
        let id = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        Bind(
            self.0
                .into_iter()
                .filter(|(slot, record)| {
                    fits(slot, MAX_SLOT_NAME, name) && fits(record, MAX_RECORD_ID, id)
                })
                .take(MAX_SLOTS)
                .collect(),
        )
    }
}

/// `s` is 1 to `most` bytes, each one `allowed` takes.
fn fits(s: &str, most: usize, allowed: impl Fn(u8) -> bool) -> bool {
    (1..=most).contains(&s.len()) && s.bytes().all(allowed)
}

/// A coordinate or signed measure: finite (0 if not) and within [`MAX_COORD`] of zero.
fn measure(v: f32) -> f32 {
    clamp(v, -MAX_COORD, MAX_COORD, 0.0)
}

/// A length: finite (0 if not), 0 to [`MAX_COORD`].
fn length(v: f32) -> f32 {
    clamp(v, 0.0, MAX_COORD, 0.0)
}

fn is_finite(p: [f32; 2]) -> bool {
    p.iter().all(|c| c.is_finite())
}

impl Geometry {
    fn sanitized(self) -> Geometry {
        match self {
            Geometry::Preset(p) => Geometry::Preset(preset(p)),
            Geometry::Rect => Geometry::Rect,
            Geometry::Ellipse(s) => Geometry::Ellipse(Sweep {
                start: measure(s.start),
                sweep: measure(s.sweep),
                inner: clamp(s.inner, 0.0, 1.0, 0.0),
            }),
            Geometry::Polygon { sides } => Geometry::Polygon {
                sides: sides.clamp(MIN_COUNT, MAX_COUNT),
            },
            Geometry::Star { points, inner } => Geometry::Star {
                points: points.clamp(MIN_COUNT, MAX_COUNT),
                inner: clamp(inner, 0.0, 1.0, STAR5_INNER),
            },
            Geometry::Lines(l) => Geometry::Lines(Arc::new(lines(Arc::unwrap_or_clone(l)))),
            Geometry::Network(n) => {
                let n = network(Arc::unwrap_or_clone(n));
                match as_lines(&n) {
                    Some(l) => Geometry::Lines(Arc::new(l)),
                    None => Geometry::Network(Arc::new(n)),
                }
            }
        }
    }
}

/// At most [`MAX_ADJUSTS`] adjust values, each named as a preset is named, the first of a name kept, and each held to
/// the 32-bit range Office writes.
fn preset(mut p: Preset) -> Preset {
    let mut seen = HashSet::new();
    p.adjust
        .retain(|(name, _)| PresetName::new(name).is_some() && seen.insert(name.clone()));
    p.adjust.truncate(MAX_ADJUSTS);
    for (_, v) in &mut p.adjust {
        *v = (*v).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    }
    p
}

fn lines(mut l: Lines) -> Lines {
    l.size = l.size.map(length);
    l.paths.truncate(MAX_LINE_PATHS);
    let mut left = MAX_ALL_POINTS;
    let mut kept = l.paths.len();
    for (i, path) in l.paths.iter_mut().enumerate() {
        path.pts.retain(|p| is_finite(*p));
        path.pts.truncate(MAX_LINE_POINTS);
        for p in &mut path.pts {
            *p = p.map(measure);
        }
        if path.pts.len() > left {
            // The points past the limit over all paths go, and with them every later path.
            path.pts.truncate(left);
            kept = i + 1;
            break;
        }
        left -= path.pts.len();
    }
    l.paths.truncate(kept);
    l
}

fn network(mut n: Network) -> Network {
    n.size = n.size.map(length);
    n.vertices.truncate(MAX_VERTICES);
    n.segments.truncate(MAX_SEGMENTS);
    n.regions.truncate(MAX_REGIONS);
    if n.source
        .as_ref()
        .is_some_and(|s| s.len() > MAX_SOURCE_BYTES)
    {
        n.source = None;
    }
    // A segment or loop that names a missing vertex goes whole.
    let count = n.vertices.len();
    let named = |v: u32| (v as usize) < count;
    n.segments.retain(|s| named(s.a) && named(s.b));
    for r in &mut n.regions {
        r.loops.retain(|l| l.iter().all(|v| named(*v)));
    }
    if n.vertices.iter().any(|v| !is_finite(v.at)) {
        drop_unplaced(&mut n);
    }
    for v in &mut n.vertices {
        v.at = v.at.map(measure);
        v.corner = v.corner.filter(|c| c.is_finite()).map(length);
    }
    for s in &mut n.segments {
        s.ta = s.ta.map(measure);
        s.tb = s.tb.map(measure);
    }
    n.drop_broken_loops();
    let mut left = MAX_SEGMENTS;
    let kept = n
        .regions
        .iter()
        .take_while(|r| {
            let entries: usize = r.loops.iter().map(Vec::len).sum();
            let fits = entries <= left;
            left = left.saturating_sub(entries);
            fits
        })
        .count();
    n.regions.truncate(kept);
    for r in &mut n.regions {
        r.fills = r.fills.take().map(layers);
    }
    n
}

impl Network {
    /// Drops each region loop that is empty, names a vertex twice or has two neighbours (the last and the first among
    /// them) that no segment joins either way round, and each region left with no loop.
    pub fn drop_broken_loops(&mut self) {
        let joined: HashSet<(u32, u32)> = self
            .segments
            .iter()
            .flat_map(|s| [(s.a, s.b), (s.b, s.a)])
            .collect();
        for r in &mut self.regions {
            r.loops.retain(|l| {
                let mut named = HashSet::new();
                !l.is_empty()
                    && l.iter().all(|v| named.insert(*v))
                    && (0..l.len()).all(|i| joined.contains(&(l[i], l[(i + 1) % l.len()])))
            });
        }
        self.regions.retain(|r| !r.loops.is_empty());
    }
}

/// Drops each vertex with a non-finite coordinate, with the segments and the loop entries that name it, and renumbers
/// the rest.
fn drop_unplaced(n: &mut Network) {
    let mut index = Vec::with_capacity(n.vertices.len());
    let mut next = 0;
    for v in &n.vertices {
        index.push(is_finite(v.at).then_some(next));
        if is_finite(v.at) {
            next += 1;
        }
    }
    let moved = |v: u32| index[v as usize];
    n.vertices.retain(|v| is_finite(v.at));
    n.segments.retain_mut(|s| match (moved(s.a), moved(s.b)) {
        (Some(a), Some(b)) => {
            (s.a, s.b) = (a, b);
            true
        }
        _ => false,
    });
    for l in n.regions.iter_mut().flat_map(|r| &mut r.loops) {
        l.retain_mut(|v| match moved(*v) {
            Some(i) => {
                *v = i;
                true
            }
            None => false,
        });
    }
}

impl Stroke {
    fn sanitized(self) -> Stroke {
        Stroke {
            paints: layers(self.paints),
            width: if self.width.is_finite() {
                self.width.clamp(0.0, f64::from(MAX_COORD))
            } else {
                0.0
            },
            // A mitre is never shorter than the stroke is wide, so a limit under 1 bevels every corner as 1 does.
            miter: clamp(self.miter, 1.0, MAX_COORD, DEFAULT_MITER),
            dash: match self.dash {
                LineDash::Custom(mut pairs) => {
                    pairs.truncate(MAX_DASH_STOPS);
                    LineDash::Custom(pairs)
                }
                dash => dash,
            },
            ..self
        }
    }
}

impl Corners {
    fn sanitized(self, rect: bool) -> Corners {
        Corners {
            radius: length(self.radius),
            each: self.each.filter(|_| rect).map(|e| e.map(length)),
            smoothing: clamp(self.smoothing, 0.0, 1.0, 0.0),
        }
    }
}

/// One chain of a network: its vertices in order, the segments between them (segment `k` runs from vertex `k` to the next,
/// the last of a closed chain back to the first), and whether it closes.
pub(super) struct Chain {
    pub(super) vertices: Vec<u32>,
    pub(super) segments: Vec<u32>,
    pub(super) closed: bool,
}

/// The network as chains, when no vertex starts two segments or ends two (and every segment names a vertex it has). Each
/// chain is walked from `a` to `b`: an open one from its vertex no segment ends at, a closed one from its lowest vertex.
/// The chains come in the order of their lowest vertex, and a vertex no segment touches is a chain of its own.
pub(super) fn chains(n: &Network) -> Option<Vec<Chain>> {
    let count = n.vertices.len();
    let mut out: Vec<Option<u32>> = vec![None; count];
    let mut into: Vec<Option<u32>> = vec![None; count];
    for (i, s) in (0u32..).zip(&n.segments) {
        let (a, b) = (s.a as usize, s.b as usize);
        if a >= count || b >= count || out[a].replace(i).is_some() || into[b].replace(i).is_some() {
            return None;
        }
    }
    let mut placed = vec![false; count];
    let mut chains = Vec::new();
    for v in 0..count {
        if placed[v] {
            continue;
        }
        // Every vertex of this chain is unplaced, so `v` is its lowest.
        let start = start_of(v, &into, &n.segments);
        let mut chain = Chain {
            vertices: vec![start as u32],
            segments: Vec::new(),
            closed: false,
        };
        placed[start] = true;
        let mut at = start;
        while let Some(s) = out[at] {
            chain.segments.push(s);
            let next = n.segments[s as usize].b as usize;
            if next == start {
                chain.closed = true;
                break;
            }
            chain.vertices.push(next as u32);
            placed[next] = true;
            at = next;
        }
        chains.push(chain);
    }
    Some(chains)
}

/// Where the chain through `v` starts: the vertex no segment ends at, or `v` itself on a closed chain. With one segment
/// at most into each vertex and one out of it, walking back either ends or comes round to `v`.
fn start_of(v: usize, into: &[Option<u32>], segments: &[Segment]) -> usize {
    let mut at = v;
    while let Some(s) = into[at] {
        let prev = segments[s as usize].a as usize;
        if prev == v {
            return v;
        }
        at = prev;
    }
    at
}

/// The network's chains when `Lines` can say it: every segment straight and not bare, every vertex a plain corner with
/// no corner of its own and at most two segments, chains that each run one way, regions that say no more than the
/// default, the rule NonZero, no source, and no more paths and points than `Lines` keeps.
fn sayable(n: &Network) -> Option<Vec<Chain>> {
    let plain = n.rule == FillRule::NonZero
        && n.source.is_none()
        && n.vertices
            .iter()
            .all(|v| v.kind == NodeKind::Corner && v.corner.is_none())
        && n.segments
            .iter()
            .all(|s| s.ta == [0.0; 2] && s.tb == [0.0; 2] && !s.bare);
    if !plain {
        return None;
    }
    let chains = chains(n)?;
    let fits = chains.len() <= MAX_LINE_PATHS
        && chains.iter().all(|c| c.vertices.len() <= MAX_LINE_POINTS);
    (fits && default_regions(&n.regions, &chains)).then_some(chains)
}

/// The network as [`Lines`] when `Lines` can say it ([`sayable`]): one path per chain, in chain order.
pub(super) fn as_lines(n: &Network) -> Option<Lines> {
    let chains = sayable(n)?;
    let paths = chains
        .iter()
        .map(|c| FreePath {
            pts: c
                .vertices
                .iter()
                .map(|v| n.vertices[*v as usize].at)
                .collect(),
            closed: c.closed,
        })
        .collect();
    Some(Lines {
        size: n.size,
        paths,
        ink: None,
    })
}

/// Where a network's parts are once it is stored as [`Lines`] and lifted again: the lift's index of each part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineOrder {
    /// Each network vertex's index in the lift. A closed chain's last vertex at its first vertex's place has none of
    /// its own and takes the first's.
    pub vertices: Vec<u32>,
    /// Each network segment's index in the lift, `None` where the lift has no such segment.
    pub segments: Vec<Option<u32>>,
}

/// The numbering the lift of the stored form gives `n`'s parts when `Shape::sanitized` stores `n` as [`Lines`], and
/// `None` exactly when it keeps a network. The indexes are `n`'s while sanitizing drops none of its vertices or
/// segments. The lift numbers each path of two or more points in path order, then each one-point path after them.
pub fn line_order(n: &Network) -> Option<LineOrder> {
    let n = network(n.clone());
    let chains = sayable(&n)?;
    let mut order = LineOrder {
        vertices: vec![0; n.vertices.len()],
        segments: vec![None; n.segments.len()],
    };
    let (mut vertex, mut segment) = (0u32, 0u32);
    for c in chains.iter().filter(|c| c.vertices.len() > 1) {
        let (first, last) = (c.vertices[0], c.vertices[c.vertices.len() - 1]);
        // The lift adds no closing segment when the path already ends where it starts.
        let folded = c.closed && n.vertices[last as usize].at == n.vertices[first as usize].at;
        let fold = usize::from(folded);
        for &v in &c.vertices[..c.vertices.len() - fold] {
            order.vertices[v as usize] = vertex;
            vertex += 1;
        }
        if folded {
            order.vertices[last as usize] = order.vertices[first as usize];
        }
        for &s in &c.segments[..c.segments.len() - fold] {
            order.segments[s as usize] = Some(segment);
            segment += 1;
        }
    }
    for c in chains.iter().filter(|c| c.vertices.len() == 1) {
        order.vertices[c.vertices[0] as usize] = vertex;
        vertex += 1;
    }
    Some(order)
}

/// Whether `regions` say what an empty list says: each closed chain one area of one loop, filled by NonZero with the
/// shape's fills, and every closed chain filled.
fn default_regions(regions: &[Region], chains: &[Chain]) -> bool {
    if regions.is_empty() {
        return true;
    }
    // A closed chain starts at its lowest vertex (`chains`), so a loop finds its chain by its own lowest.
    let closed: HashMap<u32, &Chain> = chains
        .iter()
        .filter(|c| c.closed)
        .map(|c| (c.vertices[0], c))
        .collect();
    if regions.len() != closed.len() {
        return false;
    }
    let mut seen = HashSet::new();
    regions.iter().all(|r| {
        let [only] = r.loops.as_slice() else {
            return false;
        };
        let Some(lowest) = only.iter().min() else {
            return false;
        };
        r.rule == FillRule::NonZero
            && r.fills.is_none()
            && closed
                .get(lowest)
                .is_some_and(|c| same_loop(&c.vertices, only))
            && seen.insert(*lowest)
    })
}

/// Whether `l` goes round the vertices of `cycle` (which starts at its lowest), from any of them and either way: one loop
/// fills the same area both ways round.
fn same_loop(cycle: &[u32], l: &[u32]) -> bool {
    let n = cycle.len();
    let Some(at) = l.iter().position(|v| *v == cycle[0]) else {
        return false;
    };
    l.len() == n
        && ((0..n).all(|k| l[(at + k) % n] == cycle[k])
            || (0..n).all(|k| l[(at + n - k) % n] == cycle[k]))
}
