//! Freeform shapes (DrawingML custom geometry, `a:custGeom`; legacy VML paths) and ink strokes
//! drawn with them.

use std::sync::Arc;

use ew_doc::freeform::{FreePath, Freeform, InkTool, MAX_PATHS, MAX_POINTS, NodeKind};
use ew_doc::shape::{
    FillRule, Geometry, InkMark, Lines, MAX_SOURCE_BYTES, Network, Region, Segment, Vertex,
};
use ew_shape::bezier;

use crate::units::int;
use crate::xml::El;

/// Straight pieces a Bézier curve is flattened into.
const CURVE_STEPS: usize = 8;
/// Points read from one path segment. A conformant `a:lnTo`/`a:moveTo` has one, `a:quadBezTo`
/// two and `a:cubicBezTo` three; the cap bounds the de Casteljau control polygon so a segment
/// stuffed with points can't make curve flattening quadratic in the point count.
const MAX_SEG_POINTS: usize = 8;
/// Largest path coordinate kept, in EMUs.
const MAX_EMU: f64 = 1.0e12;

/// The paths of the custom geometry in `sppr` (`wps:spPr`), mapped onto a `w` × `h` shape
/// (points): each `a:path` in its own `w` × `h` space (EMUs of the shape's size when it gives
/// none). Lines and Bézier curves (flattened) are kept; arcs are drawn straight to their end.
/// `None` when there is no `a:custGeom` or it has no points.
pub fn cust_geom(sppr: &El, w: f32, h: f32) -> Option<Freeform> {
    cust_geom_lines(sppr.child("a:custGeom")?, w, h)
}

/// How a path's own coordinates (`a:path`'s `w` × `h`, EMUs of the shape's size when it gives none) stretch onto a
/// `w` × `h` point shape, on each axis.
fn path_scale(p: &El, w: f32, h: f32) -> [f64; 2] {
    let factor = |n: &str, shape: f32| {
        let own = p
            .attr(n)
            .and_then(int)
            .filter(|v| *v > 0)
            .map_or(shape as f64 * 12_700.0, |v| v as f64);
        if own > 0.0 {
            shape as f64 / own
        } else {
            1.0 / 12_700.0
        }
    };
    [factor("w", w), factor("h", h)]
}

/// A path point's `x` and `y` (`a:pt`) in the path's own coordinates; `None` for a guide name, which is not evaluated.
fn path_point(e: &El) -> Option<[f64; 2]> {
    let c = |n: &str| {
        e.attr(n)
            .and_then(int)
            .map(|v| (v as f64).clamp(-MAX_EMU, MAX_EMU))
    };
    Some([c("x")?, c("y")?])
}

/// [`cust_geom`] of the `a:custGeom` element `geom`.
fn cust_geom_lines(geom: &El, w: f32, h: f32) -> Option<Freeform> {
    let list = geom.child("a:pathLst")?;
    let mut paths = Vec::new();
    for p in list.children("a:path").take(MAX_PATHS) {
        // Subpaths count too: stop once the shape has as many paths as it may keep.
        if paths.len() >= MAX_PATHS {
            break;
        }
        let [sx, sy] = path_scale(p, w, h);
        let scale = |[x, y]: [f64; 2]| -> [f32; 2] { [(x * sx) as f32, (y * sy) as f32] };
        // Each subpath (from an `a:moveTo`) becomes a path of its own.
        let mut cur: Vec<[f64; 2]> = Vec::new();
        let mut done: Vec<(Vec<[f64; 2]>, bool)> = Vec::new();
        let fill_none = p.attr("fill") == Some("none");
        for seg in p.els() {
            if cur.len() >= MAX_POINTS || done.len() >= MAX_PATHS {
                break;
            }
            let pts: Vec<[f64; 2]> = seg
                .children("a:pt")
                .filter_map(path_point)
                .take(MAX_SEG_POINTS)
                .collect();
            match seg.local() {
                "moveTo" => {
                    if !cur.is_empty() {
                        done.push((std::mem::take(&mut cur), false));
                    }
                    cur.extend(pts.first());
                }
                "lnTo" => cur.extend(pts.first()),
                "cubicBezTo" | "quadBezTo" => {
                    let Some(&start) = cur.last() else {
                        cur.extend(pts.last());
                        continue;
                    };
                    let ctrl: Vec<[f64; 2]> =
                        std::iter::once(start).chain(pts.iter().copied()).collect();
                    for i in 1..=CURVE_STEPS {
                        cur.push(bezier(&ctrl, i as f64 / CURVE_STEPS as f64));
                    }
                }
                "close" if !cur.is_empty() => done.push((std::mem::take(&mut cur), true)),
                _ => {}
            }
        }
        if !cur.is_empty() {
            // A path drawn back to where it started is closed, though it has no `a:close` (#743:
            // Word's cover pages), so it's filled.
            let back = cur.len() > 2 && cur.first() == cur.last();
            done.push((cur, back));
        }
        for (pts, closed) in done.into_iter().take(MAX_PATHS.saturating_sub(paths.len())) {
            paths.push(FreePath {
                pts: pts.into_iter().take(MAX_POINTS).map(scale).collect(),
                closed: closed && !fill_none,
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

/// The custom geometry in `sppr` (`wps:spPr`) on a `w` × `h` point shape in the one form a shape's points take:
/// [`Lines`], read as [`cust_geom`] reads it, while each path is straight, stroked and has at most one closed subpath;
/// otherwise a [`Network`] ([`cust_geom_network`]). `None` when there is no `a:custGeom` or it has no points.
pub(crate) fn cust_geom_shape(sppr: &El, w: f32, h: f32) -> Option<Geometry> {
    let geom = sppr.child("a:custGeom")?;
    let list = geom.child("a:pathLst")?;
    if list.children("a:path").take(MAX_PATHS).any(needs_network) {
        return cust_geom_network(geom, w, h).map(|n| Geometry::Network(Arc::new(n)));
    }
    let f = cust_geom_lines(geom, w, h)?;
    Some(Geometry::Lines(Arc::new(Lines {
        size: [f.w, f.h],
        paths: f.paths,
        ink: None,
    })))
}

/// Whether path `p` holds what [`Lines`] cannot say: a curve, an arc, its outline off, or several closed subpaths.
fn needs_network(p: &El) -> bool {
    !stroked(p)
        || p.children("a:close").nth(1).is_some()
        || p.els()
            .any(|e| matches!(e.local(), "cubicBezTo" | "quadBezTo" | "arcTo"))
}

/// Whether path `p` is outlined (`stroke`, an `xsd:boolean`, true by default).
fn stroked(p: &El) -> bool {
    !p.attr("stroke")
        .is_some_and(|v| matches!(v.trim(), "0" | "false"))
}

/// How close, in points, a subpath's end lies to its start to end on it (the preset engine's own measure).
const SAME_POINT: f64 = 1e-6;

/// The `a:custGeom` element `geom` on a `w` × `h` point shape as a network of that size, its paths in file order: each
/// point a vertex and each line, curve and arc piece a segment (a quadratic raised to a cubic, an arc as the cubics a
/// preset draws it with), a path with its outline off (`stroke="0"`) as bare segments, and the closed subpaths of one
/// filled path the loops of one region, filled even-odd as Word fills a path. A subpath drawn back to its start closes
/// there; one closed in an unfilled path stays an open chain that comes back to its start, so nothing fills it. `geom` is
/// kept as the network's `source` when it fits. A point given as a guide name is left out, as guides are not evaluated.
/// At most [`MAX_PATHS`] paths of [`MAX_POINTS`] points. `None` when it has no segment.
pub(crate) fn cust_geom_network(geom: &El, w: f32, h: f32) -> Option<Network> {
    let list = geom.child("a:pathLst")?;
    let mut b = NetworkPen {
        net: Network {
            size: [w, h],
            ..Network::default()
        },
        sub: None,
    };
    for p in list.children("a:path").take(MAX_PATHS) {
        b.path(p, w, h);
    }
    if b.net.segments.is_empty() {
        return None;
    }
    let source = geom.to_xml();
    b.net.source = (source.len() <= MAX_SOURCE_BYTES).then(|| Arc::from(source));
    Some(b.net)
}

/// The subpath being drawn: its first vertex, its start and the pen's place (points), and its segments so far.
struct Subpath {
    first: u32,
    start: [f64; 2],
    at: [f64; 2],
    segments: usize,
}

/// A network being read path by path, and the subpath being drawn. The pen's vertex is always the last one.
struct NetworkPen {
    net: Network,
    sub: Option<Subpath>,
}

/// The handle at `c` of a segment end at `end`, as an offset from it.
fn handle(c: [f64; 2], end: [f64; 2]) -> [f64; 2] {
    [c[0] - end[0], c[1] - end[1]]
}

impl NetworkPen {
    fn path(&mut self, p: &El, w: f32, h: f32) {
        let [sx, sy] = path_scale(p, w, h);
        let scale = |[x, y]: [f64; 2]| [x * sx, y * sy];
        let filled = p.attr("fill") != Some("none");
        let bare = !stroked(p);
        let mut loops: Vec<Vec<u32>> = Vec::new();
        let first = self.net.vertices.len();
        for seg in p.els() {
            if self.net.vertices.len() - first >= MAX_POINTS {
                break;
            }
            let pts: Vec<[f64; 2]> = seg
                .children("a:pt")
                .filter_map(path_point)
                .take(3)
                .map(scale)
                .collect();
            match (seg.local(), pts.as_slice()) {
                ("moveTo", [to, ..]) => {
                    self.end(false, filled, bare, &mut loops);
                    self.start(*to);
                }
                ("lnTo", [to, ..]) => {
                    if self.from(*to).is_some() {
                        self.segment([[0.0; 2]; 2], *to, bare);
                    }
                }
                ("quadBezTo", [q, to, ..]) => {
                    if let Some(from) = self.from(*to) {
                        let raise = |end: [f64; 2]| [0, 1].map(|i| (q[i] - end[i]) * 2.0 / 3.0);
                        self.segment([raise(from), raise(*to)], *to, bare);
                    }
                }
                ("cubicBezTo", [c1, c2, to, ..]) => {
                    if let Some(from) = self.from(*to) {
                        self.segment([handle(*c1, from), handle(*c2, *to)], *to, bare);
                    }
                }
                ("arcTo", _) => {
                    let num = |n: &str| seg.attr(n).and_then(int).map(|v| v as f64);
                    if let (Some(from), Some(wr), Some(hr), Some(st), Some(sw)) = (
                        self.sub.as_ref().map(|s| s.at),
                        num("wR"),
                        num("hR"),
                        num("stAng"),
                        num("swAng"),
                    ) {
                        let mut at = from;
                        for [c1, c2, to] in
                            ew_shape::arc_cubics(from, [wr, hr], [sx, sy], [st, sw])
                        {
                            self.segment([handle(c1, at), handle(c2, to)], to, bare);
                            at = to;
                        }
                    }
                }
                ("close", _) => self.end(true, filled, bare, &mut loops),
                _ => {}
            }
        }
        self.end(false, filled, bare, &mut loops);
        if filled && !loops.is_empty() {
            self.net.regions.push(Region {
                loops,
                rule: FillRule::EvenOdd,
                fills: None,
            });
        }
    }

    /// The pen's place; `None` when no subpath is begun, after beginning one at `to`: a segment before any `a:moveTo`
    /// only moves the pen to its end, as the straight reader takes it.
    fn from(&mut self, to: [f64; 2]) -> Option<[f64; 2]> {
        match &self.sub {
            Some(s) => Some(s.at),
            None => {
                self.start(to);
                None
            }
        }
    }

    fn vertex(&mut self, at: [f64; 2]) -> u32 {
        self.net.vertices.push(Vertex {
            at: [at[0] as f32, at[1] as f32],
            kind: NodeKind::Corner,
            corner: None,
        });
        // ponytail: u32 vertex ids, as the stored form has them; a file gives at most MAX_PATHS × MAX_POINTS.
        self.net.vertices.len() as u32 - 1
    }

    fn start(&mut self, at: [f64; 2]) {
        let first = self.vertex(at);
        self.sub = Some(Subpath {
            first,
            start: at,
            at,
            segments: 0,
        });
    }

    /// A segment of the subpath being drawn, from the pen to `to`, with its handles as offsets from its two ends.
    fn segment(&mut self, [ta, tb]: [[f64; 2]; 2], to: [f64; 2], bare: bool) {
        let a = self.net.vertices.len() as u32 - 1;
        let b = self.vertex(to);
        self.net.segments.push(Segment {
            a,
            b,
            ta: ta.map(|v| v as f32),
            tb: tb.map(|v| v as f32),
            bare,
        });
        if let Some(s) = &mut self.sub {
            s.at = to;
            s.segments += 1;
        }
    }

    /// Ends the subpath being drawn, closed (`a:close`) or not. A subpath that is only its start leaves nothing.
    fn end(&mut self, close: bool, filled: bool, bare: bool, loops: &mut Vec<Vec<u32>>) {
        let Some(s) = self.sub.take() else { return };
        if s.segments == 0 {
            self.net.vertices.truncate(s.first as usize);
            return;
        }
        let back =
            (s.at[0] - s.start[0]).abs() < SAME_POINT && (s.at[1] - s.start[1]).abs() < SAME_POINT;
        if !(close || (back && s.segments >= 2)) {
            return;
        }
        if !filled {
            if !back {
                let start = s.start;
                self.sub = Some(s);
                self.segment([[0.0; 2]; 2], start, bare);
                self.sub = None;
            }
            return;
        }
        if back {
            // The last segment already ends at the start: it ends on the first vertex.
            self.net.vertices.pop();
            if let Some(seg) = self.net.segments.last_mut() {
                seg.b = s.first;
            }
        } else {
            self.net.segments.push(Segment {
                a: self.net.vertices.len() as u32 - 1,
                b: s.first,
                bare,
                ..Segment::default()
            });
        }
        loops.push((s.first..self.net.vertices.len() as u32).collect());
    }
}

/// Largest VML path coordinate kept (coordinate-space units).
const MAX_VML: f64 = 1.0e12;
/// Characters of a VML `path` attribute read; the rest is ignored.
const MAX_VML_PATH: usize = 1 << 20;
/// Parameters of a VML path kept, all commands together.
const MAX_VML_PARAMS: usize = MAX_POINTS * 8;

/// A legacy VML freeform (`v:shape` with a `path`, ECMA-376 Part 4 §14.1.2.19).
pub struct VmlPath {
    pub freeform: Freeform,
    /// `nf` in the path: no fill.
    pub no_fill: bool,
    /// `ns` in the path: no outline.
    pub no_stroke: bool,
}

/// The VML path commands that are two letters long.
const VML_TWO: [&str; 11] = [
    "nf", "ns", "ae", "al", "at", "ar", "wa", "wr", "qx", "qy", "qb",
];

/// The VML `path` of a shape, mapped onto its `w` × `h` frame (points) through its `coordsize`
/// (default `1000,1000`) and `coordorigin` (default `0,0`). Commands: `m`/`t` move (absolute /
/// relative), `l`/`r` line, `c`/`v` cubic Bézier (flattened), `x` close, `e` end, `nf`/`ns` no
/// fill / no outline; arcs (`at`, `ar`, `wa`, `wr`) and quadrants (`qx`, `qy`) are drawn straight
/// to their end, `qb` straight to its last point, and ellipses (`ae`, `al`) are skipped. An empty
/// parameter is 0. `None` when the path has no points, or uses formulas (`@n`, from `v:formulas`,
/// which aren't evaluated): such a shape isn't drawn rather than drawn wrong.
pub fn vml_path(
    path: &str,
    coordsize: Option<&str>,
    coordorigin: Option<&str>,
    w: f32,
    h: f32,
) -> Option<VmlPath> {
    if path.contains('@') {
        return None;
    }
    let pair = |v: Option<&str>| -> Option<(f64, f64)> {
        let v = v?;
        let (a, b) = v.split_once(',').unwrap_or((v, ""));
        let n = |s: &str| int(s).map(|i| (i as f64).clamp(-MAX_VML, MAX_VML));
        Some((n(a)?, n(b).unwrap_or(0.0)))
    };
    let size = |v: f64| if v > 0.0 { v } else { 1000.0 };
    let (cw, ch) = pair(coordsize).map_or((1000.0, 1000.0), |(a, b)| (size(a), size(b)));
    let (ox, oy) = pair(coordorigin).unwrap_or((0.0, 0.0));
    let (sx, sy) = (w as f64 / cw, h as f64 / ch);
    let scale = |[x, y]: [f64; 2]| -> [f32; 2] { [((x - ox) * sx) as f32, ((y - oy) * sy) as f32] };

    let mut d = Draw::default();
    let (mut no_fill, mut no_stroke) = (false, false);
    for (cmd, params) in vml_commands(path) {
        if d.full() {
            break;
        }
        let pts: Vec<[f64; 2]> = params.as_chunks::<2>().0.to_vec();
        match cmd.as_str() {
            "m" | "t" => {
                for (i, &p) in pts.iter().enumerate() {
                    let p = if cmd == "t" { d.rel(p) } else { p };
                    if i == 0 {
                        d.move_to(p);
                    } else {
                        d.line_to(p);
                    }
                }
            }
            "l" | "r" | "qx" | "qy" => {
                for &p in &pts {
                    let p = if cmd == "r" { d.rel(p) } else { p };
                    d.line_to(p);
                }
            }
            "c" | "v" => {
                for c in pts.as_chunks::<3>().0 {
                    let start = d.at;
                    let ctrl: Vec<[f64; 2]> = std::iter::once(start)
                        .chain(c.iter().map(|&p| if cmd == "v" { d.rel(p) } else { p }))
                        .collect();
                    for i in 1..=CURVE_STEPS {
                        d.line_to(bezier(&ctrl, i as f64 / CURVE_STEPS as f64));
                    }
                }
            }
            "qb" => {
                if let Some(&p) = pts.last() {
                    d.line_to(p);
                }
            }
            // Bounding box, then start and end: `at`/`wa` draw a line to the start, `ar`/`wr` move there.
            "at" | "ar" | "wa" | "wr" => {
                for [_, _, s, e] in pts.as_chunks::<4>().0 {
                    if matches!(cmd.as_str(), "ar" | "wr") {
                        d.move_to(*s);
                    } else {
                        d.line_to(*s);
                    }
                    d.line_to(*e);
                }
            }
            "x" => d.end(true),
            "e" => d.end(false),
            "nf" => no_fill = true,
            "ns" => no_stroke = true,
            _ => {}
        }
    }
    d.end(false);
    let paths = d
        .done
        .into_iter()
        .map(|(pts, closed)| FreePath {
            pts: pts.into_iter().map(scale).collect(),
            closed,
        })
        .collect();
    let freeform = Freeform {
        w,
        h,
        paths,
        alpha: 1.0,
        ink: None,
        order: None,
    }
    .sanitized();
    (!freeform.paths.is_empty()).then_some(VmlPath {
        freeform,
        no_fill,
        no_stroke,
    })
}

/// The pen while a VML path is drawn: where it is, where the subpath began, the subpath being
/// drawn and those done (closed or not).
#[derive(Default)]
struct Draw {
    at: [f64; 2],
    start: [f64; 2],
    cur: Vec<[f64; 2]>,
    done: Vec<(Vec<[f64; 2]>, bool)>,
}

impl Draw {
    fn full(&self) -> bool {
        self.done.len() >= MAX_PATHS
    }

    fn rel(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            (self.at[0] + x).clamp(-MAX_VML, MAX_VML),
            (self.at[1] + y).clamp(-MAX_VML, MAX_VML),
        ]
    }

    fn move_to(&mut self, p: [f64; 2]) {
        self.end(false);
        self.at = p;
        self.start = p;
        self.cur.push(p);
    }

    fn line_to(&mut self, p: [f64; 2]) {
        if self.cur.is_empty() {
            self.cur.push(self.at);
            self.start = self.at;
        }
        if self.cur.len() < MAX_POINTS {
            self.cur.push(p);
        }
        self.at = p;
    }

    /// Finish the subpath being drawn, closed back to its start or not.
    fn end(&mut self, closed: bool) {
        if !self.cur.is_empty() && !self.full() {
            self.done.push((std::mem::take(&mut self.cur), closed));
        }
        self.cur.clear();
        if closed {
            self.at = self.start;
        }
    }
}

/// The commands of a VML path with their parameters: a command is a letter (or one of
/// [`VML_TWO`]) followed by numbers separated by commas or spaces. An empty parameter (nothing
/// before a comma) is 0, and so is a formula reference (`@n`, not expected here: see
/// [`vml_path`]); fractions are dropped. Anything else is skipped.
fn vml_commands(path: &str) -> Vec<(String, Vec<f64>)> {
    let mut out: Vec<(String, Vec<f64>)> = Vec::new();
    let mut chars = path.chars().take(MAX_VML_PATH).peekable();
    // Whether a number was read since the command or the last comma.
    let mut has_num = true;
    let mut kept = 0usize;
    let mut push = |out: &mut Vec<(String, Vec<f64>)>, v: f64| {
        if kept < MAX_VML_PARAMS
            && let Some((_, p)) = out.last_mut()
        {
            p.push(v);
            kept += 1;
        }
    };
    while let Some(c) = chars.next() {
        if c.is_ascii_alphabetic() {
            // Cap the commands too, so a path of bare letters can't build a million entries.
            if out.len() >= MAX_VML_PARAMS {
                break;
            }
            if !has_num {
                push(&mut out, 0.0);
            }
            has_num = false;
            let lower = c.to_ascii_lowercase();
            let mut cmd = lower.to_string();
            if let Some(&n) = chars.peek() {
                let two: String = [lower, n.to_ascii_lowercase()].iter().collect();
                if VML_TWO.contains(&two.as_str()) {
                    chars.next();
                    cmd = two;
                }
            }
            out.push((cmd, Vec::new()));
        } else if c == ',' {
            if !has_num {
                push(&mut out, 0.0);
            }
            has_num = false;
        } else if matches!(c, '@' | '-' | '+' | '.') || c.is_ascii_digit() {
            let mut v = c.to_digit(10).map_or(0.0, f64::from);
            let mut frac = c == '.';
            while let Some(&n) = chars.peek() {
                if n == '.' {
                    frac = true;
                } else if n.is_ascii_digit() {
                    if !frac {
                        v = (v * 10.0 + n.to_digit(10).map_or(0.0, f64::from)).min(MAX_VML);
                    }
                } else {
                    break;
                }
                chars.next();
            }
            let v = match c {
                '@' => 0.0,
                '-' => -v,
                _ => v,
            };
            has_num = true;
            push(&mut out, v);
        }
        // Whitespace and anything else only separate numbers.
    }
    if !has_num {
        push(&mut out, 0.0);
    }
    out
}

/// The pen of an ink stroke written by EasyWriter, from its drawing's name (`Ink Pen 3`,
/// `Ink Highlighter 4`).
pub fn ink_tool(name: &str) -> Option<InkTool> {
    let mut words = name.split_whitespace();
    if words.next() != Some("Ink") {
        return None;
    }
    words.next().and_then(InkTool::parse)
}

/// The pen and drawing order of an ink stroke EasyWriter or Super wrote, from its drawing's name (`wp:docPr` or a group
/// member's `wps:cNvPr`).
pub fn ink_mark(name: &str) -> Option<InkMark> {
    Some(InkMark {
        tool: ink_tool(name)?,
        order: ink_order(name),
    })
}

/// The drawing order of an ink stroke written by EasyWriter, from its drawing's name
/// (`Ink Pen 3 #12`: the twelfth stroke drawn), for Ink Replay.
pub fn ink_order(name: &str) -> Option<u32> {
    name.split_whitespace()
        .skip(3)
        .find_map(|w| w.strip_prefix('#')?.parse().ok())
}

/// The outline opacity of `ln` (`a:ln`): its colour's `a:alpha`, 0–1.
pub fn line_alpha(ln: Option<&El>) -> f32 {
    ln.and_then(|l| l.child("a:solidFill"))
        .and_then(|f| f.els().next())
        .and_then(|c| c.child("a:alpha"))
        .and_then(|a| a.attr("val"))
        .and_then(int)
        .map_or(1.0, |v| (v.clamp(0, 100_000) as f32) / 100_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sppr(seg: &str) -> crate::xml::El {
        let xml = format!(
            "<wps:spPr xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
             xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
             <a:custGeom><a:pathLst><a:path w=\"100\" h=\"100\">\
             <a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo>{seg}</a:path></a:pathLst></a:custGeom></wps:spPr>"
        );
        crate::xml::parse(xml.as_bytes()).expect("parse spPr")
    }

    #[test]
    fn a_vml_path_of_bare_letters_builds_a_bounded_command_list() {
        let path = "x".repeat(MAX_VML_PATH);
        let n = vml_commands(&path).len();
        assert!(n <= MAX_VML_PARAMS, "{n} commands");
    }

    #[test]
    fn a_bezier_segment_with_many_points_is_bounded() {
        // One cubicBezTo stuffed with 50 000 points must not make de Casteljau quadratic: the
        // control polygon is capped, so flattening stays a handful of points and returns at once.
        let pts = "<a:pt x=\"1\" y=\"1\"/>".repeat(50_000);
        let sppr = sppr(&format!("<a:cubicBezTo>{pts}</a:cubicBezTo>"));
        let f = cust_geom(&sppr, 100.0, 100.0).expect("a path");
        assert!(
            f.paths.iter().all(|p| p.pts.len() <= 1 + CURVE_STEPS),
            "{:?}",
            f.paths.iter().map(|p| p.pts.len()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_conformant_cubic_still_flattens_to_a_curve() {
        let sppr = sppr(
            "<a:cubicBezTo><a:pt x=\"0\" y=\"100\"/><a:pt x=\"100\" y=\"100\"/><a:pt x=\"100\" y=\"0\"/></a:cubicBezTo>",
        );
        let f = cust_geom(&sppr, 100.0, 100.0).expect("a path");
        assert_eq!(f.paths.len(), 1);
        assert!(f.paths[0].pts.len() >= 2 && f.paths[0].pts.len() <= 1 + CURVE_STEPS);
    }
}
