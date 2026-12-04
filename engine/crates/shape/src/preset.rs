//! The DrawingML preset engine: the 187 definitions of src/vendor/ooxml-presets (Apache POI's copy of the file of
//! ECMA-376 Part 1 §20.1.10.56, Apache-2.0) as build.rs compiled them, the guide evaluator (§20.1.9.11), and each
//! definition path walked as curves or, for [`legacy_freeform`], flattened to points.
//!
//! Guides are evaluated in EMU, and a point is divided by [`EMU`] only at the end.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use kurbo::{BezPath, PathEl, Point, QuadBez};
use ew_doc::freeform::{FreePath, Freeform, MAX_PATHS, MAX_POINTS};
use ew_doc::shape::FillRule;

/// EMU in a point.
const EMU: f64 = 12_700.0;
/// Straight pieces [`legacy_freeform`] flattens a Bézier curve into.
const CURVE_STEPS: usize = 8;
/// The parameter step [`legacy_freeform`] flattens an arc by (1/32 turn), and the most pieces an arc takes.
const ARC_STEP: f64 = PI / 16.0;
const MAX_ARC_PIECES: f64 = 64.0;
/// How close, in points, two points are to be one: an arc's end and its subpath's start, or a command's points and the
/// current point.
const SAME_POINT: f64 = 1e-6;
/// A quarter turn's rounding slack, so an arc of a quarter turn is one cubic.
const SAME_TURN: f64 = 1e-9;
/// Guides evaluated per list (the largest preset has about 60).
const MAX_GUIDES: usize = 256;

/// One preset definition: its adjust guides (`avLst`), its other guides (`gdLst`) and its paths, in file order.
pub(crate) struct Definition {
    pub(crate) name: &'static str,
    av: &'static [Guide],
    gd: &'static [Guide],
    pub(crate) paths: &'static [PathDef],
}

struct Guide {
    name: &'static str,
    fmla: &'static str,
}

/// One `a:path`: its own coordinate space (`None` takes the shape's), whether it is filled (`fill` is not `none`) and
/// stroked (`stroke` is not `false`), its fill rule and its commands.
pub(crate) struct PathDef {
    w: Option<i64>,
    h: Option<i64>,
    pub(crate) filled: bool,
    pub(crate) stroked: bool,
    pub(crate) rule: FillRule,
    cmds: &'static [Cmd],
}

/// A point as two guide names or numbers.
struct Pt {
    x: &'static str,
    y: &'static str,
}

enum Cmd {
    MoveTo(Pt),
    LineTo(Pt),
    Cubic([Pt; 3]),
    Quad([Pt; 2]),
    /// Radii and angles (60000ths of a degree, as seen) as guide names or numbers.
    Arc {
        wr: &'static str,
        hr: &'static str,
        st: &'static str,
        sw: &'static str,
    },
    Close,
}

include!(concat!(env!("OUT_DIR"), "/presets.rs"));

impl Definition {
    /// Whether the definition's adjust guides (`avLst`) name `guide`.
    pub(crate) fn adjusts(&self, guide: &str) -> bool {
        self.av.iter().any(|g| g.name == guide)
    }
}

/// The definition named `name`.
pub(crate) fn definition(name: &str) -> Option<&'static Definition> {
    let i = DEFINITIONS.binary_search_by(|d| d.name.cmp(name)).ok()?;
    DEFINITIONS.get(i)
}

/// One definition path as curves, in points.
pub(crate) struct PresetPath {
    pub(crate) path: BezPath,
    pub(crate) def: &'static PathDef,
}

/// The paths of `def` with the adjust values `adj` on a `w` × `h` point shape, as curves: `lnTo` a line, `cubicBezTo` a
/// cubic, `quadBezTo` a quadratic raised to a cubic and `arcTo` cubics that end where [`legacy_freeform`] ends the arc. A
/// command that leaves the current point where it is, every point of it there, is left out.
pub(crate) fn paths(
    def: &'static Definition,
    adj: &[(String, i64)],
    w: f32,
    h: f32,
) -> Vec<PresetPath> {
    let (sw, sh) = emu_size(w, h);
    let g = Guides::of(def, adj, sw, sh);
    def.paths
        .iter()
        .map(|p| {
            let (kx, ky) = p.scale(sw, sh);
            let at = |pt: &Pt| [g.value(pt.x) * kx, g.value(pt.y) * ky];
            let mut path = BezPath::new();
            let mut cur = [0.0, 0.0];
            let mut first = [0.0, 0.0];
            let mut closed = false;
            for cmd in p.cmds {
                if closed && !matches!(cmd, Cmd::MoveTo(_)) {
                    path.move_to(points(first));
                }
                closed = false;
                let (mark, before) = (path.elements().len(), cur);
                match cmd {
                    Cmd::MoveTo(pt) => {
                        cur = at(pt);
                        first = cur;
                        path.move_to(points(cur));
                    }
                    Cmd::LineTo(pt) => {
                        cur = at(pt);
                        path.line_to(points(cur));
                    }
                    Cmd::Cubic([a, b, c]) => {
                        cur = at(c);
                        path.curve_to(points(at(a)), points(at(b)), points(cur));
                    }
                    Cmd::Quad([a, b]) => {
                        let q = QuadBez::new(points(cur), points(at(a)), points(at(b)));
                        let c = q.raise();
                        path.curve_to(c.p1, c.p2, c.p3);
                        cur = at(b);
                    }
                    Cmd::Arc { wr, hr, st, sw } => {
                        let span = ArcSpan::new(
                            cur,
                            (g.value(wr), g.value(hr)),
                            (kx, ky),
                            (g.value(st), g.value(sw)),
                        );
                        cur = span.cubics(&mut path);
                    }
                    Cmd::Close => {
                        land_on(&mut path, points(first));
                        path.close_path();
                        cur = first;
                        closed = true;
                    }
                }
                if path.elements()[mark..]
                    .iter()
                    .all(|el| stays_at(el, points(before)))
                {
                    path.truncate(mark);
                    cur = before;
                }
            }
            PresetPath { path, def: p }
        })
        .collect()
}

/// Moves the end of `path`'s last segment onto `first` when it lies within [`SAME_POINT`] of it, so a subpath that comes
/// back to its start by an arc closes on that very point.
fn land_on(path: &mut BezPath, first: Point) {
    if let Some(PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p)) =
        path.elements_mut().last_mut()
        && p.distance(first) < SAME_POINT
    {
        *p = first;
    }
}

/// Whether `el` draws nothing from `at`: a line or curve whose every point lies within [`SAME_POINT`] of it.
fn stays_at(el: &PathEl, at: Point) -> bool {
    let near = |p: &Point| p.distance(at) < SAME_POINT;
    match el {
        PathEl::LineTo(p) => near(p),
        PathEl::QuadTo(a, b) => near(a) && near(b),
        PathEl::CurveTo(a, b, c) => near(a) && near(b) && near(c),
        PathEl::MoveTo(_) | PathEl::ClosePath => false,
    }
}

/// Preset `prst` with adjust values `adj` on a `w` × `h` point shape, flattened to 8 straight pieces a curve and an arc
/// in steps of 1/32 turn (64 at most), with a new path at each `moveTo` and after each `close`, a `fill="none"` path
/// open, and the result through [`Freeform::sanitized`]. `None` for a name the definitions do not hold.
pub fn legacy_freeform(prst: &str, adj: &[(String, i64)], w: f32, h: f32) -> Option<Freeform> {
    let def = definition(prst)?;
    let (sw, sh) = emu_size(w, h);
    let g = Guides::of(def, adj, sw, sh);
    let mut paths: Vec<FreePath> = Vec::new();
    for p in def.paths {
        let (kx, ky) = p.scale(sw, sh);
        let at = |pt: &Pt| [g.value(pt.x) * kx, g.value(pt.y) * ky];
        let mut cur: Vec<[f64; 2]> = Vec::new();
        let mut done: Vec<(Vec<[f64; 2]>, bool)> = Vec::new();
        for cmd in p.cmds {
            if cur.len() >= MAX_POINTS {
                break;
            }
            match cmd {
                Cmd::MoveTo(pt) => {
                    if cur.len() > 1 {
                        done.push((std::mem::take(&mut cur), false));
                    }
                    cur.clear();
                    cur.push(at(pt));
                }
                Cmd::LineTo(pt) => cur.push(at(pt)),
                Cmd::Cubic(pts) => flatten_bezier(&mut cur, pts.iter().map(at)),
                Cmd::Quad(pts) => flatten_bezier(&mut cur, pts.iter().map(at)),
                Cmd::Arc { wr, hr, st, sw } => {
                    let start = cur.last().copied().unwrap_or([0.0, 0.0]);
                    let span = ArcSpan::new(
                        start,
                        (g.value(wr), g.value(hr)),
                        (kx, ky),
                        (g.value(st), g.value(sw)),
                    );
                    cur.extend((1..=span.n).map(|i| span.at(i)));
                }
                Cmd::Close => {
                    if cur.len() > 1 {
                        let first = cur[0];
                        done.push((std::mem::take(&mut cur), true));
                        cur.push(first);
                    }
                }
            }
        }
        if cur.len() > 1 {
            done.push((cur, false));
        }
        for (pts, closed) in done {
            if paths.len() >= MAX_PATHS {
                break;
            }
            let scale = |[x, y]: [f64; 2]| [(x / EMU) as f32, (y / EMU) as f32];
            paths.push(FreePath {
                pts: pts.into_iter().take(MAX_POINTS).map(scale).collect(),
                closed: closed && p.filled,
            });
        }
    }
    let f = Freeform {
        w,
        h,
        paths,
        alpha: 1.0,
        ink: None,
        order: None,
    }
    .sanitized();
    (!f.paths.is_empty()).then_some(f)
}

/// A curve from the last point of `cur` through `ctrl`, flattened into [`CURVE_STEPS`] points.
fn flatten_bezier(cur: &mut Vec<[f64; 2]>, ctrl: impl Iterator<Item = [f64; 2]>) {
    let start = cur.last().copied().unwrap_or([0.0, 0.0]);
    let c: Vec<[f64; 2]> = std::iter::once(start).chain(ctrl).collect();
    cur.extend((1..=CURVE_STEPS).map(|i| bezier(&c, i as f64 / CURVE_STEPS as f64)));
}

/// The point at `t` on the Bézier curve with control points `c` (de Casteljau).
pub fn bezier(c: &[[f64; 2]], t: f64) -> [f64; 2] {
    let mut p: Vec<[f64; 2]> = c.to_vec();
    while p.len() > 1 {
        p = p
            .windows(2)
            .filter_map(|w| match w {
                [a, b] => Some([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]),
                _ => None,
            })
            .collect();
    }
    p.first().copied().unwrap_or([0.0, 0.0])
}

/// A shape's size in EMU, a negative side read as 0.
fn emu_size(w: f32, h: f32) -> (f64, f64) {
    (f64::from(w.max(0.0)) * EMU, f64::from(h.max(0.0)) * EMU)
}

/// An EMU point in points.
fn points([x, y]: [f64; 2]) -> Point {
    Point::new(x / EMU, y / EMU)
}

impl PathDef {
    /// How far a point of this path stretches on each axis to the shape's `sw` × `sh`.
    fn scale(&self, sw: f64, sh: f64) -> (f64, f64) {
        let pw = self.w.map_or(sw, |v| v as f64);
        let ph = self.h.map_or(sh, |v| v as f64);
        (
            if pw > 0.0 { sw / pw } else { 1.0 },
            if ph > 0.0 { sh / ph } else { 1.0 },
        )
    }
}

/// An `arcTo` from the current point: the ellipse's centre and radii, its parameter from `t1` to `t2`, and the number of
/// straight pieces [`legacy_freeform`] cuts it into.
struct ArcSpan {
    c: [f64; 2],
    r: (f64, f64),
    t1: f64,
    t2: f64,
    n: usize,
}

impl ArcSpan {
    /// The arc from `start` on the ellipse with radii `r` in the path's own space, from angle `st` sweeping `sw`
    /// (60000ths of a degree, the angles as seen in the path's own space, as DrawingML gives them), stretched by `k`.
    fn new(
        start: [f64; 2],
        (wr, hr): (f64, f64),
        (kx, ky): (f64, f64),
        (st, sw): (f64, f64),
    ) -> ArcSpan {
        let rad = |a: f64| (a / 60_000.0).to_radians();
        // The ellipse's own parameter at a seen angle.
        let param = |a: f64| (wr * a.sin()).atan2(hr * a.cos());
        let (rx, ry) = (wr * kx, hr * ky);
        let (a1, sweep) = (rad(st), rad(sw).clamp(-TAU, TAU));
        let t1 = param(a1);
        let mut t2 = param(a1 + sweep);
        if sweep.abs() >= TAU - 1e-9 {
            t2 = t1 + sweep;
        } else {
            while sweep > 0.0 && t2 < t1 {
                t2 += TAU;
            }
            while sweep < 0.0 && t2 > t1 {
                t2 -= TAU;
            }
        }
        let c = [start[0] - rx * t1.cos(), start[1] - ry * t1.sin()];
        let n = ((t2 - t1).abs() / ARC_STEP)
            .ceil()
            .clamp(1.0, MAX_ARC_PIECES) as usize;
        ArcSpan {
            c,
            r: (rx, ry),
            t1,
            t2,
            n,
        }
    }

    /// The end of the `i`th of the `n` straight pieces.
    fn at(&self, i: usize) -> [f64; 2] {
        let t = self.t1 + (self.t2 - self.t1) * i as f64 / self.n as f64;
        self.on(t)
    }

    fn on(&self, t: f64) -> [f64; 2] {
        [
            self.c[0] + self.r.0 * t.cos(),
            self.c[1] + self.r.1 * t.sin(),
        ]
    }

    /// The arc appended to `path` as cubics of at most a quarter turn each, ending at [`ArcSpan::at`]`(n)`, which it
    /// returns. An arc of no span is a line to that end.
    fn cubics(&self, path: &mut BezPath) -> [f64; 2] {
        let end = self.at(self.n);
        let pieces = self.pieces();
        if pieces.is_empty() {
            path.line_to(points(end));
        }
        for [a, b, c] in pieces {
            path.curve_to(points(a), points(b), points(c));
        }
        end
    }

    /// The arc as cubics of at most a quarter turn each, each its two handles and its end, in the units of the arc's
    /// start; the last ends at [`ArcSpan::at`]`(n)`. None for an arc of no span.
    fn pieces(&self) -> Vec<[[f64; 2]; 3]> {
        let span = self.t2 - self.t1;
        if span == 0.0 {
            return Vec::new();
        }
        let end = self.at(self.n);
        let count = (span.abs() / FRAC_PI_2 - SAME_TURN).ceil().max(1.0) as usize;
        let (rx, ry) = self.r;
        let tangent = |t: f64| [-rx * t.sin(), ry * t.cos()];
        let mut out = Vec::with_capacity(count);
        let mut a = self.t1;
        for j in 1..=count {
            let b = self.t1 + span * j as f64 / count as f64;
            let k = 4.0 / 3.0 * ((b - a) / 4.0).tan();
            let (p0, d0, d3) = (self.on(a), tangent(a), tangent(b));
            let p3 = if j == count { end } else { self.on(b) };
            out.push([
                [p0[0] + k * d0[0], p0[1] + k * d0[1]],
                [p3[0] - k * d3[0], p3[1] - k * d3[1]],
                p3,
            ]);
            a = b;
        }
        out
    }
}

/// An `arcTo` (ECMA-376 Part 1 §20.1.9.3) from `start` as the cubics a preset path draws it with, each its two handles
/// and its end, in `start`'s units: the ellipse's radii and the arc's start and sweep angles (60000ths of a degree, as
/// seen) in a path's own space, which `stretch` maps into `start`'s on each axis. None for an arc of no sweep.
pub fn arc_cubics(
    start: [f64; 2],
    radii: [f64; 2],
    stretch: [f64; 2],
    angles: [f64; 2],
) -> Vec<[[f64; 2]; 3]> {
    ArcSpan::new(
        start,
        (radii[0], radii[1]),
        (stretch[0], stretch[1]),
        (angles[0], angles[1]),
    )
    .pieces()
}

/// Whether `name` is one of the preset shapes (ECMA-376 Part 1 §20.1.10.56, `ST_ShapeType`).
pub fn is_preset(name: &str) -> bool {
    definition(name).is_some()
}

/// Shape guide values (§20.1.9.11): the built-in ones of a `w` × `h` EMU shape and those set so far.
struct Guides {
    w: f64,
    h: f64,
    set: HashMap<&'static str, f64>,
}

impl Guides {
    /// The guides of `def` on a `w` × `h` EMU shape: each adjust guide the shape's own value of that name (the first of
    /// a name) or its formula, then the other guides.
    fn of(def: &Definition, adj: &[(String, i64)], w: f64, h: f64) -> Guides {
        let mut g = Guides {
            w,
            h,
            set: HashMap::new(),
        };
        for gd in def.av.iter().take(MAX_GUIDES) {
            let own = adj
                .iter()
                .find(|(n, _)| n == gd.name)
                .map(|(_, v)| *v as f64);
            let v = own.unwrap_or_else(|| g.formula(gd.fmla));
            g.set(gd.name, v);
        }
        for gd in def.gd.iter().take(MAX_GUIDES) {
            let v = g.formula(gd.fmla);
            g.set(gd.name, v);
        }
        g
    }

    /// Sets a guide, a value that is not finite as 0.
    fn set(&mut self, name: &'static str, v: f64) {
        if self.set.len() < MAX_GUIDES * 2 {
            self.set.insert(name, if v.is_finite() { v } else { 0.0 });
        }
    }

    /// A guide, a built-in name or a number.
    fn value(&self, s: &str) -> f64 {
        if let Some(v) = self.set.get(s) {
            return *v;
        }
        let (w, h) = (self.w, self.h);
        let (ss, ls) = (w.min(h), w.max(h));
        let by = |prefix: &str, whole: f64| {
            s.strip_prefix(prefix)
                .and_then(|n| n.parse::<f64>().ok())
                .filter(|n| *n > 0.0)
                .map(|n| whole / n)
        };
        match s {
            "w" | "r" => w,
            "h" | "b" => h,
            "l" | "t" => 0.0,
            "hc" => w / 2.0,
            "vc" => h / 2.0,
            "ss" => ss,
            "ls" => ls,
            "cd2" => 10_800_000.0,
            "cd4" => 5_400_000.0,
            "cd8" => 2_700_000.0,
            "3cd4" => 16_200_000.0,
            "3cd8" => 8_100_000.0,
            "5cd8" => 13_500_000.0,
            "7cd8" => 18_900_000.0,
            _ => by("ssd", ss)
                .or_else(|| by("wd", w))
                .or_else(|| by("hd", h))
                .or_else(|| s.trim().parse().ok())
                .unwrap_or(0.0),
        }
    }

    fn formula(&self, f: &str) -> f64 {
        let mut it = f.split_whitespace();
        let op = it.next().unwrap_or("");
        let a: Vec<f64> = it.map(|x| self.value(x)).collect();
        let x = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let ang = |v: f64| (v / 60_000.0).to_radians();
        let deg = |r: f64| r.to_degrees() * 60_000.0;
        match op {
            "*/" => {
                if x(2) == 0.0 {
                    0.0
                } else {
                    x(0) * x(1) / x(2)
                }
            }
            "+-" => x(0) + x(1) - x(2),
            "+/" => {
                if x(2) == 0.0 {
                    0.0
                } else {
                    (x(0) + x(1)) / x(2)
                }
            }
            "?:" => {
                if x(0) > 0.0 {
                    x(1)
                } else {
                    x(2)
                }
            }
            "abs" => x(0).abs(),
            "at2" => deg(x(1).atan2(x(0))),
            "cat2" => x(0) * x(2).atan2(x(1)).cos(),
            "cos" => x(0) * ang(x(1)).cos(),
            "max" => x(0).max(x(1)),
            "min" => x(0).min(x(1)),
            "mod" => (x(0) * x(0) + x(1) * x(1) + x(2) * x(2)).sqrt(),
            "pin" => x(1).clamp(x(0).min(x(2)), x(2).max(x(0))),
            "sat2" => x(0) * x(2).atan2(x(1)).sin(),
            "sin" => x(0) * ang(x(1)).sin(),
            "sqrt" => x(0).max(0.0).sqrt(),
            "tan" => x(0) * ang(x(1)).tan(),
            "val" => x(0),
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_every_definition_of_the_file() {
        assert_eq!(
            DEFINITIONS.len(),
            187,
            "the vendored file defines 187 presets"
        );
        assert!(
            definition("heart").is_some() && definition("noSuchShape").is_none(),
            "found by name"
        );
    }
}
