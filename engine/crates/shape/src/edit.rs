//! The one pool of shape edits: every product's look commands, its right panel and the vector edit mode change a shape
//! through [`apply`], which keeps the one-form rule.

use std::cmp::Ordering;
use std::sync::Arc;
use std::{fmt, slice};

use ew_doc::connector::LineCap;
use ew_doc::effects::ShapeEffects;
use ew_doc::fill::Fill;
use ew_doc::line_dash::LineDash;
use ew_doc::props::{Color, ThemeScope};
use ew_doc::shape::{Geometry, Join, Layer, LineEnd, MAX_COORD, Network, Shape, StrokePosition};
use kurbo::{Affine, Rect, Vec2};
use serde::{Deserialize, Serialize};

use crate::network_edit::{self, Moved, NetworkEdit};
use crate::outline::{Outline, network_parts};
use crate::{bounds, corner_radius, lift, preset};

/// How far, in points, an edge of the points' figure may move before the frame follows it.
const FRAME_MOVES: f64 = 0.001;

/// A change to a shape. It is the JSON argument of each product's shape edit command and is never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShapeEdit {
    /// The geometry, whole.
    Geometry(Geometry),
    /// A preset's adjust value, added when the shape gives none.
    Adjust {
        guide: String,
        value: i64,
    },
    Corners(CornersPatch),
    SetFills(Vec<Layer>),
    /// The fill at `at` replaced, or removed with `None`; at the list's end, a fill added on top.
    Fill {
        at: usize,
        layer: Option<Layer>,
    },
    MoveFill {
        from: usize,
        to: usize,
    },
    /// The fills as one solid colour, or none with `None`. With no transparency given, it keeps the transparency of the
    /// topmost visible fill when that is a solid colour, and is opaque otherwise.
    FillColour {
        color: Option<Color>,
        transparency: Option<f32>,
    },
    SetStrokePaints(Vec<Layer>),
    /// As [`ShapeEdit::Fill`], for the stroke's paints.
    StrokePaint {
        at: usize,
        layer: Option<Layer>,
    },
    MoveStrokePaint {
        from: usize,
        to: usize,
    },
    /// As [`ShapeEdit::FillColour`], for the stroke's paints.
    StrokeColour {
        color: Option<Color>,
        transparency: Option<f32>,
    },
    StrokeStyle(StrokePatch),
    Effects(ShapeEffects),
    /// An edit of the shape's points. A shape that is not its points yet becomes them first.
    Network(NetworkEdit),
}

impl ShapeEdit {
    /// The same edit with every colour it carries resolved under `scope`.
    pub fn fixed(&self, scope: ThemeScope) -> ShapeEdit {
        let mut edit = self.clone();
        let fix_layers = |list: &mut Vec<Layer>| {
            for l in list {
                l.paint.fix(scope);
            }
        };
        match &mut edit {
            ShapeEdit::SetFills(list) | ShapeEdit::SetStrokePaints(list) => fix_layers(list),
            ShapeEdit::Fill { layer, .. } | ShapeEdit::StrokePaint { layer, .. } => {
                if let Some(l) = layer {
                    l.paint.fix(scope);
                }
            }
            ShapeEdit::FillColour { color, .. } | ShapeEdit::StrokeColour { color, .. } => {
                if let Some(c) = color {
                    c.fix(scope);
                }
            }
            ShapeEdit::Effects(e) => {
                e.fix(scope);
            }
            ShapeEdit::Geometry(Geometry::Network(n)) => {
                for r in &mut Arc::make_mut(n).regions {
                    r.fills.iter_mut().for_each(fix_layers);
                }
            }
            ShapeEdit::Geometry(_)
            | ShapeEdit::Adjust { .. }
            | ShapeEdit::Corners(_)
            | ShapeEdit::MoveFill { .. }
            | ShapeEdit::MoveStrokePaint { .. }
            | ShapeEdit::StrokeStyle(_)
            | ShapeEdit::Network(_) => {}
        }
        edit
    }
}

/// The corner fields an edit sets; `None` leaves one as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CornersPatch {
    /// Every corner, clearing a rectangle's four.
    pub radius: Option<f32>,
    /// A rectangle's four, top left first and round clockwise.
    pub each: Option<[f32; 4]>,
    pub smoothing: Option<f32>,
}

/// The stroke fields an edit sets; `None` leaves one as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StrokePatch {
    pub width: Option<f64>,
    pub position: Option<StrokePosition>,
    pub join: Option<Join>,
    pub miter: Option<f32>,
    pub cap: Option<LineCap>,
    pub dash: Option<LineDash>,
    pub start: Option<LineEnd>,
    pub end: Option<LineEnd>,
}

/// What [`apply`] gives.
///
/// When `frame` is set, the product moves and sizes the shape's frame to it through [`placed`], so that every own-space
/// point the edit did not move keeps its place in the world under the frame's turn and flips.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    /// Sanitized.
    pub shape: Shape,
    /// The new box of the points' figure in the old own space, when a point edit moved it; the shape's points are given
    /// from its corner, and its size is the new own size.
    pub frame: Option<Rect>,
    /// A preset, a generator or ink became its points in this edit.
    pub lifted: bool,
}

/// Why an edit cannot be made on the shape it was given.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    NotAPreset,
    NoGuide(String),
    EachOnRectOnly,
    NoFill(usize),
    NoStrokePaint(usize),
    NoVertex(u32),
    NoSegment(u32),
    OffSegment(f32),
    NotAnEnd(u32),
    JoinItself(u32),
    NotOnOpenPath(u32),
    /// A point, a tangent or the points' box would pass [`MAX_COORD`].
    OutOfReach,
    /// The network would pass [`MAX_VERTICES`](ew_doc::shape::MAX_VERTICES) or
    /// [`MAX_SEGMENTS`](ew_doc::shape::MAX_SEGMENTS), which `sanitized` would cut.
    TooMany,
    /// The holder takes only its line's paint and part of its style.
    Routed,
    /// The holder takes only one opaque colour, a width and a dash.
    PictureFrame,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotAPreset => f.write_str("Only a preset shape has adjust handles."),
            Refusal::NoGuide(g) => write!(f, "This shape has no adjust handle named {g}."),
            Refusal::EachOnRectOnly => {
                f.write_str("Only a rectangle can take a different radius at each corner.")
            }
            Refusal::NoFill(i) => write!(f, "This shape has no fill {i}."),
            Refusal::NoStrokePaint(i) => write!(f, "This shape's outline has no paint {i}."),
            Refusal::NoVertex(v) => write!(f, "This path has no point {v}."),
            Refusal::NoSegment(s) => write!(f, "This path has no segment {s}."),
            Refusal::OffSegment(t) => write!(
                f,
                "A place on a segment lies between its ends, and {t} does not."
            ),
            Refusal::NotAnEnd(v) => {
                write!(f, "Point {v} is not the end of a path, so it cannot be joined.")
            }
            Refusal::JoinItself(v) => write!(f, "Point {v} cannot be joined to itself."),
            Refusal::NotOnOpenPath(v) => {
                write!(f, "Point {v} is on no open path, so there is nothing to close.")
            }
            Refusal::OutOfReach => {
                f.write_str("Points or handles would lie farther out than a shape allows.")
            }
            Refusal::TooMany => {
                f.write_str("The path would have more points or segments than a shape keeps.")
            }
            Refusal::Routed => f.write_str(
                "This line follows its route, so only its paint, width, dash, cap and join can change.",
            ),
            Refusal::PictureFrame => f.write_str(
                "A picture's outline takes only one opaque colour, a width and a dash.",
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// Changes `shape`, whose own size is `w` × `h` points, by `edit`, or says why it cannot.
///
/// A network, or straight chains that are not ink, take a point edit as points and keep the form the one-form rule gives.
/// A preset, a generator or ink becomes its points first (`lifted`); lifted ink loses its mark and strokes with round
/// caps and joins. Every geometry edit clears a network's `source`.
pub fn apply(shape: &Shape, w: f32, h: f32, edit: &ShapeEdit) -> Result<Applied, Refusal> {
    let mut out = shape.clone();
    let (mut frame, mut lifted) = (None, false);
    match edit {
        ShapeEdit::Geometry(g) => {
            out.geometry = g.clone();
            if let Geometry::Network(n) = &mut out.geometry {
                Arc::make_mut(n).source = None;
            }
        }
        ShapeEdit::Adjust { guide, value } => adjust(&mut out.geometry, guide, *value)?,
        ShapeEdit::Corners(patch) => corners(&mut out, w, h, *patch)?,
        ShapeEdit::SetFills(list) => out.fills.clone_from(list),
        ShapeEdit::Fill { at, layer } => put(&mut out.fills, *at, layer, Refusal::NoFill)?,
        ShapeEdit::MoveFill { from, to } => shift(&mut out.fills, *from, *to, Refusal::NoFill)?,
        ShapeEdit::FillColour {
            color,
            transparency,
        } => out.fills = coloured(&out.fills, *color, *transparency),
        ShapeEdit::SetStrokePaints(list) => out.stroke.paints.clone_from(list),
        ShapeEdit::StrokePaint { at, layer } => {
            put(&mut out.stroke.paints, *at, layer, Refusal::NoStrokePaint)?;
        }
        ShapeEdit::MoveStrokePaint { from, to } => {
            shift(&mut out.stroke.paints, *from, *to, Refusal::NoStrokePaint)?;
        }
        ShapeEdit::StrokeColour {
            color,
            transparency,
        } => out.stroke.paints = coloured(&out.stroke.paints, *color, *transparency),
        ShapeEdit::StrokeStyle(StrokePatch {
            width,
            position,
            join,
            miter,
            cap,
            dash,
            start,
            end,
        }) => {
            let s = &mut out.stroke;
            s.width = width.unwrap_or(s.width);
            s.position = position.unwrap_or(s.position);
            s.join = join.unwrap_or(s.join);
            s.miter = miter.unwrap_or(s.miter);
            s.cap = cap.unwrap_or(s.cap);
            if let Some(dash) = dash {
                s.dash = dash.clone();
            }
            s.start = start.unwrap_or(s.start);
            s.end = end.unwrap_or(s.end);
        }
        ShapeEdit::Effects(e) => out.effects = *e,
        ShapeEdit::Network(edit) => {
            (frame, lifted) = points(&mut out, w, h, slice::from_ref(edit), &mut Vec::new())?;
        }
    }
    Ok(Applied {
        shape: out.sanitized(),
        frame,
        lifted,
    })
}

fn adjust(g: &mut Geometry, guide: &str, value: i64) -> Result<(), Refusal> {
    let Geometry::Preset(p) = g else {
        return Err(Refusal::NotAPreset);
    };
    if !preset::definition(p.name.as_str()).is_some_and(|d| d.adjusts(guide)) {
        return Err(Refusal::NoGuide(guide.to_string()));
    }
    match p.adjust.iter_mut().find(|(name, _)| name == guide) {
        Some((_, v)) => *v = value,
        None => p.adjust.push((guide.to_string(), value)),
    }
    Ok(())
}

/// A `roundRect`'s radius is its `adj`, so it becomes a `Rect` with the radius that gives before the patch.
fn corners(shape: &mut Shape, w: f32, h: f32, patch: CornersPatch) -> Result<(), Refusal> {
    if matches!(&shape.geometry, Geometry::Preset(p) if p.name.as_str() == "roundRect") {
        shape.corners.radius = corner_radius(shape, w, h);
        shape.corners.each = None;
        shape.geometry = Geometry::Rect;
    }
    let CornersPatch {
        radius,
        each,
        smoothing,
    } = patch;
    if let Some(r) = radius {
        shape.corners.radius = r;
        shape.corners.each = None;
    }
    if let Some(each) = each {
        if shape.geometry != Geometry::Rect {
            return Err(Refusal::EachOnRectOnly);
        }
        shape.corners.each = Some(each);
    }
    shape.corners.smoothing = smoothing.unwrap_or(shape.corners.smoothing);
    Ok(())
}

/// Replaces or removes the layer at `at`, or adds one at the list's end.
fn put(
    list: &mut Vec<Layer>,
    at: usize,
    layer: &Option<Layer>,
    missing: fn(usize) -> Refusal,
) -> Result<(), Refusal> {
    match (at.cmp(&list.len()), layer) {
        (Ordering::Less, Some(l)) => list[at] = l.clone(),
        (Ordering::Less, None) => {
            list.remove(at);
        }
        (Ordering::Equal, Some(l)) => list.push(l.clone()),
        _ => return Err(missing(at)),
    }
    Ok(())
}

fn shift(
    list: &mut Vec<Layer>,
    from: usize,
    to: usize,
    missing: fn(usize) -> Refusal,
) -> Result<(), Refusal> {
    if let Some(i) = [from, to].into_iter().find(|i| *i >= list.len()) {
        return Err(missing(i));
    }
    let layer = list.remove(from);
    list.insert(to, layer);
    Ok(())
}

/// One solid colour in place of `list`, or nothing.
fn coloured(list: &[Layer], color: Option<Color>, transparency: Option<f32>) -> Vec<Layer> {
    let Some(color) = color else {
        return Vec::new();
    };
    let kept = match list.iter().rev().find(|l| !l.hidden).map(|l| &l.paint) {
        Some(Fill::Solid { transparency, .. }) => *transparency,
        _ => 0.0,
    };
    vec![Layer::of(Fill::Solid {
        color,
        transparency: transparency.unwrap_or(kept),
    })]
}

/// Runs point edits on `shape`'s points in order, in the space of one lift, lifting it first when it is not its points
/// yet, and fits the frame once after the last. Pushes onto `moved` where each edit put the parts it was given. Returns
/// the frame the points' figure moved to and whether it lifted.
pub(crate) fn points(
    shape: &mut Shape,
    w: f32,
    h: f32,
    edits: &[NetworkEdit],
    moved: &mut Vec<Moved>,
) -> Result<(Option<Rect>, bool), Refusal> {
    let (lifted, ink) = match &shape.geometry {
        Geometry::Network(_) => (false, false),
        Geometry::Lines(l) => (l.ink.is_some(), l.ink.is_some()),
        Geometry::Preset(_)
        | Geometry::Rect
        | Geometry::Ellipse(_)
        | Geometry::Polygon { .. }
        | Geometry::Star { .. } => (true, false),
    };
    let mut n = lift(shape, w, h);
    n.source = None;
    let before = figure(&n);
    for edit in edits {
        moved.push(network_edit::run(&mut n, edit)?);
    }
    within_reach(&n)?;
    let frame = figure(&n).filter(|after| before.is_none_or(|b| !same_box(b, *after)));
    if let Some(f) = frame {
        let origin = f.origin().to_vec2();
        for v in &mut n.vertices {
            v.at = [
                (f64::from(v.at[0]) - origin.x) as f32,
                (f64::from(v.at[1]) - origin.y) as f32,
            ];
        }
        n.size = [f.width() as f32, f.height() as f32];
        within_reach(&n)?;
    }
    shape.geometry = Geometry::Network(Arc::new(n));
    if ink {
        shape.stroke.cap = LineCap::Round;
        shape.stroke.join = Join::Round;
    }
    Ok((frame, lifted))
}

/// Refuses a network that `sanitized` would have to pull within [`MAX_COORD`], so the frame keeps the points it measured.
fn within_reach(n: &Network) -> Result<(), Refusal> {
    let reach = |c: &f32| c.abs() <= MAX_COORD;
    let held = n.size.iter().all(reach)
        && n.vertices.iter().all(|v| v.at.iter().all(reach))
        && n.segments
            .iter()
            .all(|s| s.ta.iter().chain(&s.tb).all(reach));
    if held {
        Ok(())
    } else {
        Err(Refusal::OutOfReach)
    }
}

/// The box of the network's figure before corner rounding; `None` when it draws nothing.
fn figure(n: &Network) -> Option<Rect> {
    let o = Outline {
        parts: network_parts(n),
        ends: Vec::new(),
    };
    o.parts
        .iter()
        .any(|p| p.path.segments().next().is_some())
        .then(|| bounds(&o))
}

fn same_box(a: Rect, b: Rect) -> bool {
    [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1]
        .iter()
        .all(|d| d.abs() <= FRAME_MOVES)
}

/// Where a shape's frame sits: its top left corner and size in the world, its turn in degrees clockwise and its flips,
/// all about the frame's centre, the flips first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rot: f64,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Placement {
    /// Where the own-space point `own` lies in the world.
    pub fn to_world(&self, own: [f32; 2]) -> [f64; 2] {
        let c = Vec2::new(self.w, self.h) / 2.0;
        let p = Vec2::new(f64::from(own[0]), f64::from(own[1]));
        let q = Vec2::new(self.x, self.y) + c + (self.turn() * (p - c).to_point()).to_vec2();
        [q.x, q.y]
    }

    /// The own-space point that lies at `world`.
    pub fn to_own(&self, world: [f64; 2]) -> [f32; 2] {
        let c = Vec2::new(self.w, self.h) / 2.0;
        let q = Vec2::new(world[0], world[1]) - Vec2::new(self.x, self.y) - c;
        let p = c + (self.turn().inverse() * q.to_point()).to_vec2();
        [p.x as f32, p.y as f32]
    }

    /// The flips, then the turn, about the origin.
    fn turn(&self) -> Affine {
        let sign = |flip: bool| if flip { -1.0 } else { 1.0 };
        Affine::rotate(self.rot.to_radians())
            * Affine::scale_non_uniform(sign(self.flip_x), sign(self.flip_y))
    }
}

/// The placement of `frame`, a box in `before`'s own space, that keeps every own-space point at its world place: a point
/// `p` placed by `before` is where `p` less `frame`'s corner is placed by the result.
pub fn placed(before: Placement, frame: Rect) -> Placement {
    let turn = before.turn();
    let (old, new) = (
        Vec2::new(before.w, before.h) / 2.0,
        Vec2::new(frame.width(), frame.height()) / 2.0,
    );
    let shift = old - new + (turn * (frame.origin().to_vec2() + new - old).to_point()).to_vec2();
    Placement {
        x: before.x + shift.x,
        y: before.y + shift.y,
        w: frame.width(),
        h: frame.height(),
        ..before
    }
}
