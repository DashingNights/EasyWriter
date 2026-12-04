//! The painter's native kinds: the figure each is drawn as, how far it passes its rectangle, which geometries are drawn
//! as one, and the table between the presets and the generators that are the same figure.

use kurbo::{Affine, BezPath, Rect};
use ew_doc::connector::MAX_CORNER;
use ew_doc::para::ShapeKind;
use ew_doc::shape::{self, Corners, Geometry, Preset, PresetName, Shape, Sweep};

use crate::outline::preset_parts;

/// A star preset's `adj` is its inner radius in 50000ths of the outer.
const STAR_ADJ_UNIT: f32 = 50_000.0;

/// The presets drawn as their kind when they carry no adjust values and no corner rounding.
const KIND_PRESETS: &[&str] = &[
    "flowChartOr",
    "triangle",
    "rtTriangle",
    "diamond",
    "line",
    "rightArrow",
    "leftArrow",
    "upArrow",
    "downArrow",
    "star5",
    "heart",
];

/// The figure native `kind` is drawn as in `rect`: its preset's outline at its default adjust values (`roundRect` at
/// `corner` as its `adj`), the parts joined in paint order into one path.
pub fn kind_path(kind: ShapeKind, rect: Rect, corner: Option<u32>) -> BezPath {
    let adj: Vec<(String, i64)> = match (kind, corner) {
        (ShapeKind::RoundedRectangle, Some(c)) => vec![("adj".to_string(), i64::from(c))],
        _ => Vec::new(),
    };
    let to_rect = Affine::translate(rect.origin().to_vec2());
    let mut path = BezPath::new();
    for part in preset_parts(
        shape::preset_of(kind),
        &adj,
        rect.width() as f32,
        rect.height() as f32,
    ) {
        path.extend(to_rect * part.path);
    }
    path
}

/// How far native `kind`'s figure passes its rectangle on each side, as a share of the width and of the height.
pub fn kind_bleed(kind: ShapeKind) -> [f32; 2] {
    match kind {
        ShapeKind::Heart => [0.0037, 0.0],
        _ => [0.0, 0.0],
    }
}

/// The kind `shape` is drawn as, with the corner a rounded rectangle carries; `None` when it is drawn from its outline.
/// `size` is the shape's drawn size.
pub fn native_kind(shape: &Shape, size: [f32; 2]) -> Option<(ShapeKind, Option<u32>)> {
    let plain = !rounds(&shape.corners);
    Some(match &shape.geometry {
        Geometry::Rect => match one_radius(&shape.corners) {
            Some(r) if r <= 0.0 => (ShapeKind::Rectangle, None),
            Some(r) if shape.corners.smoothing == 0.0 => {
                let side = size[0].min(size[1]);
                let c = (r / side * 100_000.0).round().clamp(0.0, MAX_CORNER as f32) as u32;
                (ShapeKind::RoundedRectangle, Some(c))
            }
            _ => return None,
        },
        Geometry::Preset(p) if p.name.as_str() == "roundRect" => match p.adjust.as_slice() {
            [] => (ShapeKind::RoundedRectangle, None),
            [(name, v)] if name == "adj" => {
                let c = (*v).clamp(0, i64::from(MAX_CORNER)) as u32;
                (ShapeKind::RoundedRectangle, Some(c))
            }
            _ => return None,
        },
        Geometry::Ellipse(s) if is_whole(*s) => (ShapeKind::Ellipse, None),
        Geometry::Preset(p) if plain && p.adjust.is_empty() => (kind_of(p.name.as_str())?, None),
        Geometry::Polygon { .. } | Geometry::Star { .. } if plain => {
            match as_preset(&shape.geometry)? {
                Preset { name, adjust } if adjust.is_empty() => (kind_of(name.as_str())?, None),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// The kind of one of [`KIND_PRESETS`].
fn kind_of(name: &str) -> Option<ShapeKind> {
    KIND_PRESETS
        .contains(&name)
        .then(|| shape::preset_kind(name))
}

/// Whether `c` rounds any corner.
fn rounds(c: &Corners) -> bool {
    c.radius > 0.0 || c.each.is_some_and(|each| each.iter().any(|r| *r > 0.0))
}

/// The radius every corner of a rectangle takes, when they all take one.
fn one_radius(c: &Corners) -> Option<f32> {
    match c.each {
        None => Some(c.radius),
        Some(each) if each.iter().all(|r| *r == each[0]) => Some(each[0]),
        Some(_) => None,
    }
}

fn is_whole(s: Sweep) -> bool {
    s.sweep.abs() >= 360.0 && s.inner <= 0.0
}

/// A row of the table between the presets and the generators that are the same figure.
struct Row {
    preset: &'static str,
    generator: Generator,
}

#[derive(Clone, Copy)]
enum Generator {
    Polygon(u8),
    /// A star of this many points, and its preset's default `adj`.
    Star(u8, i64),
}

const fn polygon(preset: &'static str, sides: u8) -> Row {
    Row {
        preset,
        generator: Generator::Polygon(sides),
    }
}

const fn star(preset: &'static str, points: u8, adj: i64) -> Row {
    Row {
        preset,
        generator: Generator::Star(points, adj),
    }
}

/// Every preset that is a generator's figure at three sizes, square, wide and tall, as the table test finds; the star
/// presets' default `adj` as their definitions give it. A preset stretches to its box and a generator's points lie on the
/// ellipse inscribed in it, so only counts whose points reach all four sides, multiples of four, have a row.
const ROWS: &[Row] = &[
    polygon("diamond", 4),
    star("star4", 4, 12_500),
    star("star8", 8, 37_500),
    star("star12", 12, 37_500),
    star("star16", 16, 37_500),
    star("star24", 24, 37_500),
    star("star32", 32, 37_500),
];

/// A star preset's inner radius at `adj`, held to 0 to 50000 as the definitions pin it.
fn inner_of(adj: i64) -> f32 {
    adj.clamp(0, STAR_ADJ_UNIT as i64) as f32 / STAR_ADJ_UNIT
}

/// The generator geometry `g` is the same figure as: a preset of the table with no adjust values, or a star preset with
/// its `adj` alone, which gives the inner radius.
pub fn as_generator(g: &Geometry) -> Option<Geometry> {
    let Geometry::Preset(p) = g else { return None };
    let row = ROWS.iter().find(|r| r.preset == p.name.as_str())?;
    match (row.generator, p.adjust.as_slice()) {
        (Generator::Polygon(sides), []) => Some(Geometry::Polygon { sides }),
        (Generator::Star(points, adj), []) => Some(Geometry::Star {
            points,
            inner: inner_of(adj),
        }),
        (Generator::Star(points, _), [(name, adj)]) if name == "adj" => Some(Geometry::Star {
            points,
            inner: inner_of(*adj),
        }),
        _ => None,
    }
}

/// The preset generator `g` is the same figure as: a polygon or star of the table, a star at another inner radius than
/// its preset's default with that radius as its `adj`.
pub fn as_preset(g: &Geometry) -> Option<Preset> {
    let (row, adjust) = match *g {
        Geometry::Polygon { sides } => {
            let row = ROWS
                .iter()
                .find(|r| matches!(r.generator, Generator::Polygon(s) if s == sides))?;
            (row, Vec::new())
        }
        Geometry::Star { points, inner } => {
            let (row, default) = ROWS.iter().find_map(|r| match r.generator {
                Generator::Star(p, default) if p == points => Some((r, default)),
                _ => None,
            })?;
            let adjust = if inner == inner_of(default) {
                Vec::new()
            } else {
                let adj = (inner * STAR_ADJ_UNIT).round() as i64;
                vec![("adj".to_string(), adj)]
            };
            (row, adjust)
        }
        _ => return None,
    };
    Some(Preset {
        name: PresetName::new(row.preset)?,
        adjust,
    })
}
