//! One shape model for every editor (docs/plans/shapes/design.md): what documents, decks, boards and smart canvases store
//! for a drawn shape. A [`Shape`] holds its geometry (a named preset, a generator with its parameters, straight chains, or
//! a vector network), a list of fills, a stroke with a list of paints, corners and effects. Where the shape sits and what
//! text it holds stay with each product. Nothing here does curve maths: outlines are ew-shape's.
//!
//! A `Shape` sits inside three stored forms and three wire forms, so a change to its fields, variants or serde names bumps
//! all six: the document's `SCHEMA_VERSION` (doc/src/schema.rs) and its wire `VERSION` (collab/src/doc/mod.rs), the deck's
//! form `VERSION` (slides/src/form.rs) and wire `VERSION` (collab/src/deck/mod.rs), and the board's form `VERSION`
//! (board/src/store/form.rs) and wire `VERSION` (collab/src/board.rs). The test `the_stored_form_of_a_shape_is_pinned`
//! fails on such a change.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::de::value::MapAccessDeserializer;
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::connector::{LineCap, MAX_CORNER};
use crate::effects::ShapeEffects;
use crate::fill::Fill;
use crate::freeform::{FreePath, InkTool, NodeKind};
use crate::line_dash::LineDash;
use crate::para::ShapeKind;
use crate::tagged::{reread, variant};

mod legacy;
#[cfg(test)]
mod object_tests;
mod preset;
mod sanitize;
#[cfg(test)]
mod tests;

pub use legacy::{Legacy, LegacyExtra};
pub use preset::{PresetName, PresetNameError, preset_kind, preset_of};
pub use sanitize::{LineOrder, line_order};

/// Most paths a [`Lines`] keeps.
pub const MAX_LINE_PATHS: usize = 256;
/// Most points one path of a [`Lines`] keeps: the longest path a board command stores, 159,993 points, fits.
pub const MAX_LINE_POINTS: usize = 160_000;
/// Most points a [`Lines`] keeps over all its paths.
pub const MAX_ALL_POINTS: usize = 1_280_000;
/// Most vertices a [`Network`] keeps.
pub const MAX_VERTICES: usize = 1_280_000;
/// Most segments a [`Network`] keeps.
pub const MAX_SEGMENTS: usize = 1_280_000;
/// Most regions a [`Network`] keeps.
pub const MAX_REGIONS: usize = 4_096;
/// Longest [`Network::source`] kept, in bytes: a longer one is dropped.
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;
/// Most fills a shape (or a region) keeps, and most stroke paints.
pub const MAX_LAYERS: usize = 32;
/// Largest coordinate or measure kept, either way from zero.
pub const MAX_COORD: f32 = 1.0e6;
/// Fewest sides of a [`Geometry::Polygon`] and points of a [`Geometry::Star`].
pub const MIN_COUNT: u8 = 3;
/// Most sides of a [`Geometry::Polygon`] and points of a [`Geometry::Star`].
pub const MAX_COUNT: u8 = 60;
/// `star5`'s inner radius as a share of its outer one: a [`Geometry::Star`]'s when it is made new.
pub const STAR5_INNER: f32 = 0.38196;

/// A drawn shape, at its own size (the object's `w` and `h`, which each product keeps).
///
/// Read through [`Shape::sanitized`], so no shape read from bytes is out of its limits.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Shape {
    pub geometry: Geometry,
    /// Bottom first. Empty: no fill.
    pub fills: Vec<Layer>,
    pub stroke: Stroke,
    pub corners: Corners,
    /// Word's and PowerPoint's set, one of each (ew_doc::effects).
    pub effects: ShapeEffects,
}

/// What a shape is drawn from. Written with its tag first: `Serialize` is derived, and `Deserialize` is written by hand
/// over `crate::tagged::read`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Geometry {
    /// A DrawingML preset by name with the adjust values its file gave.
    Preset(Preset),
    /// A rectangle. It and the generators after it are Super's own: their outline is made at the shape's own size on
    /// every read.
    #[default]
    Rect,
    /// An ellipse, or an arc of one.
    Ellipse(Sweep),
    /// A regular polygon of [`MIN_COUNT`] to [`MAX_COUNT`] sides, its points on the ellipse inscribed in the own size and
    /// the first at the top.
    Polygon { sides: u8 },
    /// A regular star of [`MIN_COUNT`] to [`MAX_COUNT`] points, its inner radius 0 to 1 of the outer ([`STAR5_INNER`] for
    /// `star5`'s), its outer points on the ellipse inscribed in the own size and the first at the top.
    Star { points: u8, inner: f32 },
    /// Straight chains: ink, a drawn polygon, a file's custom geometry of lines only. 8 bytes a point, as `Freeform`.
    Lines(Arc<Lines>),
    /// The shape's own points where [`Lines`] cannot say them: curves, branches, areas, a point's own corner.
    Network(Arc<Network>),
}

/// A preset's name and adjust values (`a:prstGeom/@prst` and its `a:avLst`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub name: PresetName,
    /// Each guide's name and value, as the file gave them.
    #[serde(default)]
    pub adjust: Vec<(String, i64)>,
}

/// An ellipse's arc, in degrees: from `start` clockwise through `sweep`, with an inner radius 0 to 1 of the outer. A
/// sweep of 360 with no inner radius is a whole ellipse ([`Sweep::WHOLE`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sweep {
    pub start: f32,
    pub sweep: f32,
    pub inner: f32,
}

impl Sweep {
    /// A whole ellipse.
    pub const WHOLE: Sweep = Sweep {
        start: 0.0,
        sweep: 360.0,
        inner: 0.0,
    };
}

/// Straight chains of points. Each closed path is one area, filled alone with the shape's fills; an open path is not
/// filled.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Lines {
    /// The space the points are in, stretched over the shape's own size (`Freeform`'s `w` and `h`).
    pub size: [f32; 2],
    pub paths: Vec<FreePath>,
    /// Set when the chains are ink.
    pub ink: Option<InkMark>,
}

impl Lines {
    /// The paths mapped onto a frame at (`x`, `y`) of size `w` × `h` (page points). A zero side of `size` takes the
    /// frame's own.
    pub fn placed(&self, x: f32, y: f32, w: f32, h: f32) -> Vec<(Vec<[f32; 2]>, bool)> {
        crate::freeform::placed(self.size, &self.paths, [x, y, w, h])
    }

    /// Distance from (`px`, `py`) to the nearest path placed on a frame at (`x`, `y`) of size `w` × `h` (page points);
    /// `None` when it has no points.
    pub fn distance(&self, [x, y, w, h]: [f32; 4], px: f32, py: f32) -> Option<f32> {
        crate::freeform::distance(self.size, &self.paths, [x, y, w, h], [px, py])
    }
}

/// What makes [`Lines`] ink: the pen it was drawn with and its place in the drawing order (Draw › Ink Replay), `None` for
/// ink from a file that records none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InkMark {
    pub tool: InkTool,
    pub order: Option<u32>,
}

/// A vector network: points joined by segments, and the areas they bound.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Network {
    /// The space the points are in, stretched over the shape's own size.
    pub size: [f32; 2],
    pub vertices: Vec<Vertex>,
    pub segments: Vec<Segment>,
    /// The filled areas. Empty: every closed chain is one area filled by `rule`.
    pub regions: Vec<Region>,
    pub rule: FillRule,
    /// The file's own `a:custGeom` element. Written back only while reading it gives this network.
    pub source: Option<Arc<str>>,
}

/// A point of a network: where it is, how its handles move, and its own corner radius in points, which wins over the
/// shape's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Vertex {
    pub at: [f32; 2],
    pub kind: NodeKind,
    pub corner: Option<f32>,
}

/// A segment from vertex `a` to vertex `b` (indices into [`Network::vertices`]). Its tangents are taken from their vertex,
/// and a zero tangent is straight. `bare`: drawn with no outline (a file's path with its stroke off).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Segment {
    pub a: u32,
    pub b: u32,
    pub ta: [f32; 2],
    pub tb: [f32; 2],
    pub bare: bool,
}

/// One filled area of a network. Each loop lists its vertices once, in order, and closes back to its first; the loops
/// fill together under `rule`, so an inner loop can cut a hole. `fills: None` takes the shape's fills.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Region {
    pub loops: Vec<Vec<u32>>,
    pub rule: FillRule,
    pub fills: Option<Vec<Layer>>,
}

/// Which points an outline of several loops fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// One paint of a fill or of a stroke, and how it mixes with what lies under it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub paint: Fill,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default)]
    pub hidden: bool,
    /// 0 to 1, multiplying whatever alpha the paint has.
    #[serde(
        default = "crate::fill::one",
        skip_serializing_if = "crate::fill::is_one"
    )]
    pub opacity: f32,
    #[serde(
        default,
        skip_serializing_if = "Bind::is_empty",
        deserialize_with = "Bind::lenient"
    )]
    pub bind: Bind,
}

impl Layer {
    /// `paint` drawn plainly.
    pub fn of(paint: Fill) -> Layer {
        Layer {
            paint,
            blend: Blend::Normal,
            hidden: false,
            opacity: 1.0,
            bind: Bind::default(),
        }
    }
}

/// A layer's bindings: each slot name (`style`, `color`) maps to the id of the record that slot is bound to. A document
/// and a deck hold no records and draw the layer's own paint whatever this holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Bind(BTreeMap<String, String>);

impl Bind {
    /// No slot is bound.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The record id bound to `slot`.
    pub fn get(&self, slot: &str) -> Option<&str> {
        self.0.get(slot).map(String::as_str)
    }

    /// Reads any value: an object gives its entries whose value is a string, and anything else reads as empty, so a
    /// binding never fails the list its layer is in.
    pub fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Bind, D::Error> {
        let Value::Object(slots) = Value::deserialize(d)? else {
            return Ok(Bind::default());
        };
        Ok(Bind(
            slots
                .into_iter()
                .filter_map(|(slot, id)| match id {
                    Value::String(id) => Some((slot, id)),
                    _ => None,
                })
                .collect(),
        ))
    }
}

/// How a paint mixes with what lies under it: the scene's 16 modes (ew_scene::Blend, the PDF and CSS blend modes),
/// declared again so ew-doc stays free of the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

/// A shape's outline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stroke {
    /// Bottom first; they share everything below. Empty: no outline.
    pub paints: Vec<Layer>,
    /// Points; an f64 so every EMU width comes back exactly.
    pub width: f64,
    pub position: StrokePosition,
    pub join: Join,
    /// The longest mitre, in stroke widths, before a [`Join::Miter`] corner is bevelled.
    pub miter: f32,
    pub cap: LineCap,
    pub dash: LineDash,
    /// The heads at an outline's open ends. A closed outline has none.
    pub start: LineEnd,
    pub end: LineEnd,
}

/// The mitre limit a stroke has when nothing set one: kurbo's (`kurbo::Stroke::new`, 0.13.1), which the screen strokes a
/// shape with today.
pub const DEFAULT_MITER: f32 = 4.0;

impl Default for Stroke {
    fn default() -> Self {
        Stroke {
            paints: Vec::new(),
            width: 0.0,
            position: StrokePosition::Center,
            join: Join::Round,
            miter: DEFAULT_MITER,
            cap: LineCap::Flat,
            dash: LineDash::Solid,
            start: LineEnd::None,
            end: LineEnd::None,
        }
    }
}

/// Where a stroke lies against its path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StrokePosition {
    #[default]
    Center,
    Inside,
    Outside,
}

/// How a stroke turns a corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Join {
    #[default]
    Round,
    Bevel,
    Miter,
}

/// What an open end of an outline carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnd {
    #[default]
    None,
    /// Today's filled triangle (`a:headEnd` and `a:tailEnd`).
    Arrow,
}

/// The rounding of a shape's corners, in points of its own space. `each` (top left, top right, bottom right, bottom left)
/// is kept on a [`Geometry::Rect`] only; `smoothing` 0 to 1 is the continuous-curvature share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Corners {
    pub radius: f32,
    pub each: Option<[f32; 4]>,
    pub smoothing: f32,
}

/// The fields a shape's reader takes before [`Shape::sanitized`].
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Stored {
    geometry: Geometry,
    fills: Vec<Layer>,
    stroke: Stroke,
    corners: Corners,
    effects: ShapeEffects,
}

impl<'de> Deserialize<'de> for Shape {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Shape, D::Error> {
        let Stored {
            geometry,
            fills,
            stroke,
            corners,
            effects,
        } = Stored::deserialize(d)?;
        Ok(Shape {
            geometry,
            fills,
            stroke,
            corners,
            effects,
        }
        .sanitized())
    }
}

/// The variants' `type` values, in the order an unknown one is reported.
const GEOMETRY_TYPES: &[&str] = &[
    "preset", "rect", "ellipse", "polygon", "star", "lines", "network",
];

/// Read like [`Block`](crate::Block) (engine-size-3): `type` first, then the variant's fields straight from the rest of the
/// map.
impl<'de> Deserialize<'de> for Geometry {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Geometry, D::Error> {
        crate::tagged::read(d, GeometryVisitor)
    }
}

struct GeometryVisitor;

impl<'de> Visitor<'de> for GeometryVisitor {
    type Value = Geometry;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a shape's geometry")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Geometry, M::Error> {
        let first = map
            .next_key::<String>()?
            .ok_or_else(|| de::Error::missing_field("type"))?;
        if first != "type" {
            return reread(first, map, "type");
        }
        let ty = map.next_value::<String>()?;
        match ty.as_str() {
            "preset" => Preset::deserialize(MapAccessDeserializer::new(map)).map(Geometry::Preset),
            "rect" => Ok(variant!(map, Geometry::Rect)),
            "ellipse" => Sweep::deserialize(MapAccessDeserializer::new(map)).map(Geometry::Ellipse),
            "polygon" => PolygonRead::deserialize(MapAccessDeserializer::new(map))
                .map(|p| Geometry::Polygon { sides: p.sides.0 }),
            "star" => {
                StarRead::deserialize(MapAccessDeserializer::new(map)).map(|s| Geometry::Star {
                    points: s.points.0,
                    inner: s.inner,
                })
            }
            "lines" => Lines::deserialize(MapAccessDeserializer::new(map))
                .map(|lines| Geometry::Lines(Arc::new(lines))),
            "network" => Network::deserialize(MapAccessDeserializer::new(map))
                .map(|network| Geometry::Network(Arc::new(network))),
            other => Err(de::Error::unknown_variant(other, GEOMETRY_TYPES)),
        }
    }
}

#[derive(Deserialize)]
struct PolygonRead {
    sides: Count,
}

#[derive(Deserialize)]
struct StarRead {
    points: Count,
    inner: f32,
}

/// A polygon's sides or a star's points, read from any number: rounded and held to [`MIN_COUNT`] to [`MAX_COUNT`].
struct Count(u8);

impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Count, D::Error> {
        let v = f64::deserialize(d)?;
        Ok(Count(
            v.round().clamp(f64::from(MIN_COUNT), f64::from(MAX_COUNT)) as u8,
        ))
    }
}

impl Geometry {
    /// The nearest of the kinds the painter draws natively: a preset's by [`preset_kind`]'s table, and for a generator or
    /// points the kind that stands for it.
    pub fn kind(&self) -> ShapeKind {
        match self {
            Geometry::Preset(p) => preset_kind(p.name.as_str()),
            Geometry::Rect => ShapeKind::Rectangle,
            Geometry::Ellipse(_) => ShapeKind::Ellipse,
            Geometry::Polygon { sides: 3 } => ShapeKind::Triangle,
            Geometry::Polygon { sides: 4 } => ShapeKind::Diamond,
            // The table's default, as `hexagon` gives.
            Geometry::Polygon { .. } => ShapeKind::Rectangle,
            Geometry::Star { .. } => ShapeKind::Star,
            Geometry::Lines(_) | Geometry::Network(_) => ShapeKind::Freeform,
        }
    }

    /// A `roundRect` preset's corner, its one `adj` held to 0 to [`MAX_CORNER`]: the corner a rounded rectangle's wrap
    /// polygon is made with. None for any other geometry, and for a `roundRect` with no adjust value (the default corner).
    pub fn round_rect_corner(&self) -> Option<u32> {
        match self {
            Geometry::Preset(Preset { name, adjust }) if name.as_str() == "roundRect" => {
                match adjust.as_slice() {
                    [(guide, v)] if guide == "adj" => {
                        u32::try_from((*v).clamp(0, i64::from(MAX_CORNER))).ok()
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

impl Stroke {
    /// The outline's width in points while one of its paints shows, else 0: the line a text box's text keeps clear of.
    pub fn shown_width(&self) -> f32 {
        if self.paints.iter().any(|l| !l.hidden) {
            self.width as f32
        } else {
            0.0
        }
    }
}

impl Shape {
    /// Every media key the shape names: a picture paint in `fills`, in `stroke.paints`, and in a network's region fills.
    /// Hidden layers count: their pictures are kept for when they show again.
    pub fn media(&self) -> impl Iterator<Item = &str> {
        let regions: &[Region] = match &self.geometry {
            Geometry::Network(n) => &n.regions,
            _ => &[],
        };
        let in_regions = regions.iter().flat_map(|r| r.fills.iter().flatten());
        self.fills
            .iter()
            .chain(&self.stroke.paints)
            .chain(in_regions)
            .filter_map(|layer| match &layer.paint {
                Fill::Picture(p) => Some(p.media.as_str()),
                Fill::Solid { .. } | Fill::Gradient(_) | Fill::Pattern(_) => None,
            })
    }

    /// The keys [`Shape::media`] gives, each renamed by `f`. A network is copied only when one of its regions names a
    /// picture.
    pub fn media_mut(&mut self, f: &mut dyn FnMut(&mut String)) {
        for layer in self.fills.iter_mut().chain(&mut self.stroke.paints) {
            rename(layer, f);
        }
        if let Geometry::Network(n) = &mut self.geometry
            && n.regions
                .iter()
                .flat_map(|r| r.fills.iter().flatten())
                .any(|layer| matches!(layer.paint, Fill::Picture(_)))
        {
            for r in &mut Arc::make_mut(n).regions {
                for layer in r.fills.iter_mut().flatten() {
                    rename(layer, f);
                }
            }
        }
    }

    /// Replaces every theme colour of its fills, stroke paints, regions and effects by what it is under `scope`;
    /// whether any was found.
    pub fn fix_theme(&mut self, scope: crate::props::ThemeScope) -> bool {
        let mut changed = self.effects.fix(scope);
        for layer in self.fills.iter_mut().chain(&mut self.stroke.paints) {
            changed |= layer.paint.fix(scope);
        }
        if let Geometry::Network(n) = &mut self.geometry {
            for r in &mut Arc::make_mut(n).regions {
                for layer in r.fills.iter_mut().flatten() {
                    changed |= layer.paint.fix(scope);
                }
            }
        }
        changed
    }

    /// The shape with no layer bound: itself when no layer of its fills, its stroke's paints or a network region's fills
    /// holds a slot, else a copy with every [`Bind`] empty.
    pub fn unbound(&self) -> Cow<'_, Shape> {
        let regions: &[Region] = match &self.geometry {
            Geometry::Network(n) => &n.regions,
            _ => &[],
        };
        let in_regions = regions.iter().flat_map(|r| r.fills.iter().flatten());
        let mut layers = self
            .fills
            .iter()
            .chain(&self.stroke.paints)
            .chain(in_regions);
        if layers.all(|layer| layer.bind.is_empty()) {
            return Cow::Borrowed(self);
        }
        let mut shape = self.clone();
        for layer in shape.fills.iter_mut().chain(&mut shape.stroke.paints) {
            layer.bind = Bind::default();
        }
        if let Geometry::Network(n) = &mut shape.geometry {
            for r in &mut Arc::make_mut(n).regions {
                for layer in r.fills.iter_mut().flatten() {
                    layer.bind = Bind::default();
                }
            }
        }
        Cow::Owned(shape)
    }
}

/// The topmost layer of `layers` that is not hidden: the lists are bottom first.
pub fn top_layer(layers: &[Layer]) -> Option<&Layer> {
    layers.iter().rev().find(|l| !l.hidden)
}

/// The paint of [`top_layer`].
pub fn top_paint(layers: &[Layer]) -> Option<&Fill> {
    top_layer(layers).map(|l| &l.paint)
}

/// Renames the picture `layer` paints with, if it paints with one.
fn rename(layer: &mut Layer, f: &mut dyn FnMut(&mut String)) {
    if let Fill::Picture(p) = &mut layer.paint {
        f(&mut Arc::make_mut(p).media);
    }
}
