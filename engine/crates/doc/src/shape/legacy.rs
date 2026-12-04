//! The one reader of the old forms, which documents, decks and boards store today (a document object's `kind`, `fill`,
//! `stroke`, `stroke_width`, `freeform`, `effects` and `extra`), and its inverse for the board's transfer until
//! shape-board.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::sanitize::{Chain, as_lines, chains};
use super::{
    Corners, Geometry, InkMark, Layer, LineEnd, Lines, Network, Preset, PresetName, Segment, Shape,
    Stroke, Sweep, Vertex, preset_kind, preset_of, top_paint,
};
use crate::connector::{ConnEnd, LineCap, ShapeExtra};
use crate::effects::ShapeEffects;
use crate::fill::Fill;
use crate::freeform::{EditNode, EditPath, FreePath, Freeform};
use crate::line_dash::LineDash;
use crate::para::{Float, InlineObject, ShapeKind};
use crate::props::Rgb;
use crate::wordart::{TextWarp, clamp};

/// The old forms' fields, in [`Shape::from_legacy`]'s order. `to_legacy` fills only the look keys of `extra`: the ends,
/// the corner, the dash, the cap, the outline's paint, the preset and the edit paths.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Legacy {
    pub kind: ShapeKind,
    pub fill: Option<Fill>,
    pub stroke: Option<Rgb>,
    pub stroke_width: f32,
    pub freeform: Option<Freeform>,
    pub effects: ShapeEffects,
    pub extra: LegacyExtra,
}

impl Legacy {
    /// The document shape object these fields describe at `w` × `h`, as the stored form's reader builds it from an old
    /// record: opaque, its look in its shape and the rest of `extra` beside it.
    pub fn into_object(self, w: f32, h: f32, float: Float, story: Option<u32>) -> InlineObject {
        let (shape, text_box) = Shape::from_legacy(
            self.kind,
            self.fill.as_ref(),
            self.stroke,
            self.stroke_width,
            self.freeform.as_ref(),
            self.effects,
            &self.extra,
        );
        InlineObject::Shape {
            w,
            h,
            float,
            opacity: 1.0,
            story,
            shape: Arc::new(shape),
            extra: ShapeExtra {
                text_box,
                ..self.extra.into_kept()
            },
        }
    }
}

/// Every key a document shape's `extra` has held, under its stored name: [`ShapeExtra`]'s, and the look keys the old
/// forms kept there, which [`Shape::from_legacy`] reads into the shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LegacyExtra {
    #[serde(skip_serializing_if = "is_zero")]
    pub id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warp: Option<TextWarp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<ConnEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<ConnEnd>,
    #[serde(skip_serializing_if = "is_false")]
    pub arrow_start: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub arrow_end: bool,
    /// A rounded rectangle's corner (`roundRect`'s `adj`), in 100000ths of the shorter side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner: Option<u32>,
    #[serde(skip_serializing_if = "LineDash::is_solid")]
    pub dash: LineDash,
    #[serde(skip_serializing_if = "LineCap::is_flat")]
    pub cap: LineCap,
    /// The outline's paint where it is no solid colour; the outline drew in its main colour (`stroke`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_fill: Option<Fill>,
    /// A DrawingML preset's name and adjust values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<(String, Vec<(String, i64)>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub body_attrs: Vec<(String, String)>,
    /// A freeform's paths as Edit Points left them, one for each of the freeform's paths.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::freeform::read_edit_paths"
    )]
    pub edit_paths: Vec<EditPath>,
    #[serde(skip_serializing_if = "is_false")]
    pub text_box: bool,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl LegacyExtra {
    /// The keys that are no part of the look, which a document shape keeps beside it.
    pub fn into_kept(self) -> ShapeExtra {
        ShapeExtra {
            id: self.id,
            warp: self.warp,
            start: self.start,
            end: self.end,
            body_attrs: self.body_attrs,
            text_box: self.text_box,
        }
    }

    /// These look keys with the keys of `kept` that the old forms had beside them.
    pub fn with_kept(self, kept: ShapeExtra) -> LegacyExtra {
        LegacyExtra {
            id: kept.id,
            warp: kept.warp,
            start: kept.start,
            end: kept.end,
            body_attrs: kept.body_attrs,
            ..self
        }
    }
}

/// How far a freeform's points and its edit paths' flattened points may lie apart and still be the same path: doc-edit's
/// Edit Points check (cmd/objects/tools.rs, `edit_paths`).
const STILL_FLATTENS: f32 = 0.01;

impl Shape {
    /// The shape the old fields describe, and whether it is a text box. `kind` is always given: a caller whose store may
    /// hold none passes the kind its product draws with then. The table is the design's ("Types", `from_legacy`):
    ///
    /// - `extra.preset` gives that preset, and its stored outline is dropped; a `rect` or `ellipse` with no adjust values
    ///   reads as `Rect` or a whole `Ellipse`, as a file's does.
    /// - A rectangle or a text box is `Rect`; a rounded rectangle `roundRect` with `extra.corner` as its `adj`; an ellipse
    ///   a whole `Ellipse`; every other kind the preset the docx writer writes for it, with no adjust values.
    /// - A freeform is `Lines` with its paths as stored, or a `Network` where its edit paths still flatten to those paths
    ///   and hold what `Lines` cannot say (a curve, a smooth point); with no freeform it is `Rect` (it draws its frame).
    ///   Ink is always `Lines`.
    /// - `fill` is one layer. `stroke` is one stroke paint: `extra.outline_fill` while the shape is not ink and that
    ///   paint's main colour is `stroke` (the docx writer's rule), else the solid colour, transparent as the freeform's
    ///   `alpha` makes it. Width, dash, cap and ends come along; ink's cap is Round and its dash solid.
    ///
    /// Then [`Shape::sanitized`].
    pub fn from_legacy(
        kind: ShapeKind,
        fill: Option<&Fill>,
        stroke: Option<Rgb>,
        stroke_width: f32,
        freeform: Option<&Freeform>,
        effects: ShapeEffects,
        extra: &LegacyExtra,
    ) -> (Shape, bool) {
        let geometry = geometry_of(kind, freeform, extra);
        let ink = matches!(&geometry, Geometry::Lines(l) if l.ink.is_some());
        let stroke = Stroke {
            paints: stroke
                .map(|color| Layer::of(stroke_paint(color, ink, freeform, extra)))
                .into_iter()
                .collect(),
            width: f64::from(stroke_width),
            // Ink is drawn solid with round ends, whatever `extra.cap` and `extra.dash` say.
            cap: if ink { LineCap::Round } else { extra.cap },
            dash: if ink {
                LineDash::Solid
            } else {
                extra.dash.clone()
            },
            start: end_of(extra.arrow_start),
            end: end_of(extra.arrow_end),
            ..Stroke::default()
        };
        let shape = Shape {
            geometry,
            fills: fill.cloned().map(Layer::of).into_iter().collect(),
            stroke,
            corners: Corners::default(),
            effects,
        };
        (shape.sanitized(), kind == ShapeKind::TextBox)
    }

    /// The old fields for this shape, `text_box` saying whether it holds a text box's story: [`Shape::from_legacy`]'s
    /// inverse for the board's transfer between shape-doc and shape-board, which deletes it. `from_legacy` of what this
    /// gives is this shape for every shape `from_legacy` gives. What the old fields cannot say is left out: hidden layers,
    /// every paint under the topmost, blends, corners, an ellipse's arc, a generator's count, and a network's regions,
    /// bare segments, vertex corners and rule; a network with branches goes back as paths along its segments.
    pub fn to_legacy(&self, text_box: bool) -> Legacy {
        let mut extra = LegacyExtra::default();
        let (kind, mut freeform) = self.legacy_geometry(text_box, &mut extra);
        let ink = freeform.as_ref().is_some_and(Freeform::is_ink);
        let stroke = match top_paint(&self.stroke.paints) {
            None => None,
            Some(Fill::Solid {
                color,
                transparency,
            }) => {
                // A freeform's alpha where it reads back to the same transparency (and on ink, which keeps no outline
                // paint), else the outline's own solid paint.
                let alpha = alpha_of(*transparency);
                match &mut freeform {
                    _ if *transparency == 0.0 => {}
                    Some(f) if ink || transparency_of(alpha) == *transparency => f.alpha = alpha,
                    _ => {
                        extra.outline_fill = Some(Fill::Solid {
                            color: *color,
                            transparency: *transparency,
                        })
                    }
                }
                Some(*color)
            }
            Some(paint) => {
                extra.outline_fill = Some(paint.clone());
                Some(paint.main_color())
            }
        };
        extra.dash = self.stroke.dash.clone();
        extra.cap = self.stroke.cap;
        extra.arrow_start = self.stroke.start == LineEnd::Arrow;
        extra.arrow_end = self.stroke.end == LineEnd::Arrow;
        Legacy {
            kind,
            fill: top_paint(&self.fills).cloned(),
            stroke,
            stroke_width: self.stroke.width as f32,
            freeform,
            effects: self.effects,
            extra,
        }
    }

    /// The kind and freeform for the geometry, with the preset, corner or edit paths it puts in `extra`.
    fn legacy_geometry(
        &self,
        text_box: bool,
        extra: &mut LegacyExtra,
    ) -> (ShapeKind, Option<Freeform>) {
        match &self.geometry {
            Geometry::Rect if text_box => (ShapeKind::TextBox, None),
            // `from_legacy` reads a text box's `ellipse` preset as the ellipse itself, so it goes back as that preset.
            Geometry::Ellipse(s) if text_box && *s == Sweep::WHOLE => {
                extra.preset = Some(("ellipse".into(), Vec::new()));
                (ShapeKind::TextBox, None)
            }
            Geometry::Preset(p) => (legacy_preset(p, text_box, extra), None),
            Geometry::Lines(l) => {
                let freeform = Freeform {
                    w: l.size[0],
                    h: l.size[1],
                    paths: l.paths.clone(),
                    alpha: 1.0,
                    ink: l.ink.map(|i| i.tool),
                    order: l.ink.and_then(|i| i.order),
                };
                (ShapeKind::Freeform, Some(freeform))
            }
            Geometry::Network(n) => {
                let edits = edit_paths(n);
                let freeform = Freeform {
                    w: n.size[0],
                    h: n.size[1],
                    paths: edits.iter().map(EditPath::flatten).collect(),
                    ..Freeform::default()
                };
                extra.edit_paths = edits;
                (ShapeKind::Freeform, Some(freeform))
            }
            Geometry::Rect
            | Geometry::Ellipse(_)
            | Geometry::Polygon { .. }
            | Geometry::Star { .. } => (self.geometry.kind(), None),
        }
    }
}

/// A preset's kind, with its corner or the preset itself put in `extra`. A kind's own preset with no adjust values, and
/// `roundRect` with one `adj`, go back as the kind alone, as `from_legacy` reads them; a text box keeps its kind and
/// names its preset.
fn legacy_preset(p: &Preset, text_box: bool, extra: &mut LegacyExtra) -> ShapeKind {
    let name = p.name.as_str();
    let kind = preset_kind(name);
    let corner = match p.adjust.as_slice() {
        [] => Some(None),
        [(guide, v)] if kind == ShapeKind::RoundedRectangle && guide == "adj" => {
            u32::try_from(*v).ok().map(Some)
        }
        _ => None,
    };
    if !text_box
        && preset_of(kind) == name
        && let Some(corner) = corner
    {
        extra.corner = corner;
        return kind;
    }
    extra.preset = Some((name.to_string(), p.adjust.clone()));
    if text_box { ShapeKind::TextBox } else { kind }
}

/// The geometry rows of `from_legacy`'s table.
fn geometry_of(kind: ShapeKind, freeform: Option<&Freeform>, extra: &LegacyExtra) -> Geometry {
    if let Some((name, adjust)) = &extra.preset
        && let Some(name) = PresetName::new(name)
    {
        return Geometry::from_preset(name, adjust.clone());
    }
    match kind {
        ShapeKind::Rectangle | ShapeKind::TextBox => Geometry::Rect,
        ShapeKind::RoundedRectangle => Geometry::Preset(Preset {
            name: PresetName::named(preset_of(kind)),
            adjust: extra
                .corner
                .map(|c| ("adj".to_string(), i64::from(c)))
                .into_iter()
                .collect(),
        }),
        ShapeKind::Ellipse => Geometry::Ellipse(Sweep::WHOLE),
        ShapeKind::Freeform => match freeform {
            Some(f) => points_of(f, &extra.edit_paths),
            None => Geometry::Rect,
        },
        ShapeKind::FlowchartOr
        | ShapeKind::Triangle
        | ShapeKind::RightTriangle
        | ShapeKind::Diamond
        | ShapeKind::Line
        | ShapeKind::Arrow
        | ShapeKind::ArrowLeft
        | ShapeKind::ArrowUp
        | ShapeKind::ArrowDown
        | ShapeKind::Star
        | ShapeKind::Heart
        | ShapeKind::StraightConnector
        | ShapeKind::ElbowConnector
        | ShapeKind::CurvedConnector => Geometry::Preset(Preset {
            name: PresetName::named(preset_of(kind)),
            adjust: Vec::new(),
        }),
    }
}

impl Geometry {
    /// A file's preset by the one-form rule: `rect` and `ellipse` with no adjust values are the generators, any other
    /// name a preset with its adjust values.
    pub fn from_preset(name: PresetName, adjust: Vec<(String, i64)>) -> Geometry {
        match (name.as_str(), adjust.is_empty()) {
            ("rect", true) => Geometry::Rect,
            ("ellipse", true) => Geometry::Ellipse(Sweep::WHOLE),
            _ => Geometry::Preset(Preset { name, adjust }),
        }
    }
}

/// A freeform's geometry: `Lines` with its paths as stored, unless its edit paths still flatten to them and give a
/// network `Lines` cannot say.
fn points_of(f: &Freeform, edits: &[EditPath]) -> Geometry {
    let size = [f.w, f.h];
    if f.ink.is_none() && !edits.is_empty() && still_flattens(edits, &f.paths) {
        let network = edit_network(size, edits);
        if as_lines(&network).is_none() {
            return Geometry::Network(Arc::new(network));
        }
    }
    Geometry::Lines(Arc::new(Lines {
        size,
        paths: f.paths.clone(),
        ink: f.ink.map(|tool| InkMark {
            tool,
            order: f.order,
        }),
    }))
}

/// Whether each edit path flattens to its freeform path, point by point within [`STILL_FLATTENS`].
fn still_flattens(edits: &[EditPath], paths: &[FreePath]) -> bool {
    let near = |a: &[f32; 2], b: &[f32; 2]| {
        (a[0] - b[0]).abs() < STILL_FLATTENS && (a[1] - b[1]).abs() < STILL_FLATTENS
    };
    edits.len() == paths.len()
        && edits.iter().zip(paths).all(|(e, p)| {
            let drawn = e.flatten();
            drawn.closed == p.closed
                && drawn.pts.len() == p.pts.len()
                && drawn.pts.iter().zip(&p.pts).all(|(a, b)| near(a, b))
        })
}

impl Network {
    /// Edit Points' paths as a network in a space of `size`: their nodes as vertices and their sides as segments, path by
    /// path, each running the way its path runs, with a handle's offset from its node as the tangent.
    pub fn from_edit_paths(size: [f32; 2], edits: &[EditPath]) -> Network {
        edit_network(size, edits)
    }

    /// The network as Edit Points' paths: one a chain, or for a network with branches one along each run of segments.
    pub fn edit_paths(&self) -> Vec<EditPath> {
        edit_paths(self)
    }
}

/// The edit paths as a network: their nodes as vertices and their sides as segments, path by path, each running the way
/// its path runs, with a handle's offset from its node as the tangent.
fn edit_network(size: [f32; 2], edits: &[EditPath]) -> Network {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut segments = Vec::new();
    for e in edits {
        // ponytail: u32 vertex ids, as the stored form has them; an edit path holds at most a few million nodes.
        let base = vertices.len() as u32;
        let n = e.nodes.len();
        vertices.extend(e.nodes.iter().map(|node| Vertex {
            at: node.at,
            kind: node.kind,
            corner: None,
        }));
        // As `EditPath::flatten` draws it: a closed path of three nodes or more closes back to its first.
        let sides = if e.closed && n > 2 {
            n
        } else {
            n.saturating_sub(1)
        };
        for (i, from) in e.nodes.iter().enumerate().take(sides) {
            let j = (i + 1) % n;
            let to = &e.nodes[j];
            segments.push(Segment {
                a: base + i as u32,
                b: base + j as u32,
                ta: tangent(from.at, from.c_out),
                tb: tangent(to.at, to.c_in),
                bare: false,
            });
        }
    }
    Network {
        size,
        vertices,
        segments,
        ..Network::default()
    }
}

/// A handle as a tangent from its node; none is straight.
fn tangent(at: [f32; 2], handle: Option<[f32; 2]>) -> [f32; 2] {
    handle.map_or([0.0; 2], |h| [h[0] - at[0], h[1] - at[1]])
}

/// The handle at `at + t`, none for a straight side. Where rounding the sum moves it, the f32 beside it is taken, so that
/// [`tangent`] gives `t` back exactly.
fn handle(at: [f32; 2], t: [f32; 2]) -> Option<[f32; 2]> {
    if t == [0.0; 2] {
        return None;
    }
    Some([0, 1].map(|i| {
        let h = at[i] + t[i];
        [h, h.next_up(), h.next_down()]
            .into_iter()
            .find(|h| h - at[i] == t[i])
            .unwrap_or(h)
    }))
}

/// A network as edit paths, one a chain (see [`chains`]), or for a network with branches one along each run of unused
/// segments.
fn edit_paths(n: &Network) -> Vec<EditPath> {
    let walked = chains(n).unwrap_or_else(|| runs(n));
    walked
        .iter()
        .map(|c| {
            let mut nodes: Vec<EditNode> = c
                .vertices
                .iter()
                .map(|v| {
                    let v = &n.vertices[*v as usize];
                    EditNode {
                        at: v.at,
                        c_in: None,
                        c_out: None,
                        kind: v.kind,
                    }
                })
                .collect();
            let count = nodes.len();
            // `EditPath::flatten` closes only a path of three nodes or more, so a shorter closed chain ends on copies
            // of its first vertex, the first copy taking the closing segment.
            if c.closed && count < 3 {
                let first = nodes[0];
                nodes.resize(3, first);
            }
            for (i, s) in c.segments.iter().enumerate() {
                let s = &n.segments[*s as usize];
                let j = if i + 1 == count && nodes.len() > count {
                    count
                } else {
                    (i + 1) % count
                };
                nodes[i].c_out = handle(nodes[i].at, s.ta);
                nodes[j].c_in = handle(nodes[j].at, s.tb);
            }
            EditPath {
                closed: c.closed,
                nodes,
            }
        })
        .collect()
}

/// A network with branches as runs: from each unused segment, in order, along the first unused segment out of each vertex
/// reached, until none is left or the run is back at its start. A vertex no segment touches is a run of its own, and a
/// segment that names a missing vertex is left out.
fn runs(n: &Network) -> Vec<Chain> {
    let count = n.vertices.len();
    let valid = |s: &Segment| (s.a as usize) < count && (s.b as usize) < count;
    let mut outs: Vec<Vec<u32>> = vec![Vec::new(); count];
    let mut touched = vec![false; count];
    for (i, s) in (0u32..).zip(&n.segments) {
        if valid(s) {
            outs[s.a as usize].push(i);
            touched[s.a as usize] = true;
            touched[s.b as usize] = true;
        }
    }
    let mut used = vec![false; n.segments.len()];
    // How far into each vertex's `outs` every segment is used, so each list is read once.
    let mut cursor = vec![0; count];
    let mut runs = Vec::new();
    for (first, s) in (0u32..).zip(&n.segments) {
        if used[first as usize] || !valid(s) {
            continue;
        }
        let mut run = Chain {
            vertices: vec![s.a],
            segments: Vec::new(),
            closed: false,
        };
        let mut seg = first;
        loop {
            used[seg as usize] = true;
            run.segments.push(seg);
            let b = n.segments[seg as usize].b;
            if b == s.a {
                run.closed = true;
                break;
            }
            run.vertices.push(b);
            let leaving = &outs[b as usize];
            let at = &mut cursor[b as usize];
            while *at < leaving.len() && used[leaving[*at] as usize] {
                *at += 1;
            }
            match leaving.get(*at) {
                Some(next) => seg = *next,
                None => break,
            }
        }
        runs.push(run);
    }
    for (v, touched) in (0u32..).zip(touched) {
        if !touched {
            runs.push(Chain {
                vertices: vec![v],
                segments: Vec::new(),
                closed: false,
            });
        }
    }
    runs
}

/// The paint of the old fields' one stroke colour.
fn stroke_paint(color: Rgb, ink: bool, freeform: Option<&Freeform>, extra: &LegacyExtra) -> Fill {
    match &extra.outline_fill {
        Some(paint) if !ink && paint.main_color() == color => paint.clone(),
        _ => Fill::Solid {
            color,
            transparency: transparency_of(freeform.map_or(1.0, |f| f.alpha)),
        },
    }
}

fn end_of(arrow: bool) -> LineEnd {
    if arrow { LineEnd::Arrow } else { LineEnd::None }
}

/// A freeform's opacity, 0 to 1, as a transparency in percent. Kept to thousandths of a percent, DrawingML's step for
/// `a:alpha`, so that [`alpha_of`] reads back to the same transparency.
fn transparency_of(alpha: f32) -> f32 {
    let alpha = clamp(alpha, 0.0, 1.0, 1.0);
    (((1.0 - f64::from(alpha)) * 100_000.0).round() / 1_000.0) as f32
}

/// A transparency in percent as a freeform's opacity.
fn alpha_of(transparency: f32) -> f32 {
    (1.0 - f64::from(transparency) / 100.0) as f32
}
