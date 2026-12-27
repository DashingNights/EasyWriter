//! An SVG file read into the shape model: layers in points with the root viewport's top left at (0, 0), every transform
//! applied to the geometry, curves kept. What the model cannot hold as the file draws it is drawn close or left out, and
//! each kind is counted in [`SvgImport::lost`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use base64::engine::general_purpose::{GeneralPurpose, PAD_INDIFFERENT};
use base64::{Engine as _, alphabet};
use ew_doc::connector::LineCap;
use ew_doc::fill::{Fill, Fit, Gradient, GradientFlip, GradientKind, PathShape, PictureFill};
use ew_doc::line_dash::LineDash;
use ew_doc::props::Rgb;
use ew_doc::shape::{
    Blend, Corners, FillRule, Geometry, Join, Layer, Network, Segment, Shape, Stroke, Sweep,
};
use ew_doc::wordart::{GradStop, MAX_STOPS};
use ew_metafile::HAlign;
use kurbo::{Affine, BezPath, Point, Rect, Shape as _, Vec2};

use super::{
    MAX_DEPTH, MAX_NODES, MAX_USE_DEPTH, Node, Reader as Picture, Style, color, declared, geometry,
    is_svg, length, numbers, parse_xml, sheet, svg_size, transform, viewport,
};
use crate::image_size;

/// Most layers one import makes, groups and mask layers counted.
pub const MAX_IMPORT_LAYERS: usize = 10_000;
/// Least side of a shape's frame, points.
const MIN_SIDE: f32 = 0.01;
/// Points in a CSS pixel.
const PT_PER_PX: f64 = 0.75;
/// Most elements one import visits, each copy a `use` makes counted: nested uses that multiply stop there.
const MAX_VISITS: usize = 4 * MAX_NODES;
/// How near zero a transform's turn and skew terms must be for its axes to count as kept.
const AXIS_EPS: f64 = 1e-9;
/// How near, relatively, two lengths must be to count as equal, and two directions as square.
const SIMILAR_EPS: f64 = 1e-6;
/// Longest layer name taken from a text, in characters.
const MAX_TEXT_NAME: usize = 64;
/// A data URL's base64, padded or not.
const BASE64: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, PAD_INDIFFERENT);

/// An SVG file as layers of the shape model, in points, the root viewport's top left at (0, 0).
#[derive(Clone, Debug, PartialEq)]
pub struct SvgImport {
    /// The root viewport's size in points, as `svg_size` gives it.
    pub size: [f32; 2],
    /// Bottom first.
    pub layers: Vec<SvgLayer>,
    /// The pictures the layers' picture fills name, by the key each fill holds, with their bytes.
    pub media: Vec<(String, Vec<u8>)>,
    /// What was not kept as the file draws it: each kind once, with how many times, in `Lost`'s order.
    pub lost: Vec<(Lost, u32)>,
}

/// One layer of an import.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgLayer {
    pub name: String,
    /// x, y, w, h in points. A shape's own box (each side at least `MIN_SIDE`); a group's, the union of its layers';
    /// a text's, its first pen point with no size.
    pub frame: [f32; 4],
    /// The element's own `opacity`, 0 to 1.
    pub opacity: f32,
    pub blend: Blend,
    pub kind: SvgKind,
}

/// What a layer holds.
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "an import holds at most MAX_IMPORT_LAYERS layers, so the room a group or a text leaves unused is bounded"
)]
pub enum SvgKind {
    /// Its geometry is drawn at the frame's w and h.
    Shape(Shape),
    /// Bottom first. `mask` cuts the layers, as a board mask cuts the layers above it.
    Group {
        layers: Vec<SvgLayer>,
        mask: Option<SvgMasked>,
    },
    Text(SvgText),
}

/// A group's mask: its kind and its layers, in the import's points.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgMasked {
    pub kind: SvgMask,
    pub layers: Vec<SvgLayer>,
}

/// How a mask cuts: by its shapes (a clip path), by its alpha, or by its brightness times its alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgMask {
    Clip,
    Alpha,
    Luminance,
}

/// A text as one run at its first pen point.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgText {
    pub text: String,
    /// The first letter's pen point on the baseline, points.
    pub at: [f32; 2],
    pub font: String,
    /// Points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: Rgb,
    /// 0 to 1: fill-opacity.
    pub alpha: f32,
    pub align: HAlign,
    /// Degrees, clockwise.
    pub angle: f32,
}

/// A kind of thing an import or a written file could not keep as drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lost {
    Filter,
    Pattern,
    Marker,
    Gradient,
    Stroke,
    TextLayout,
    Picture,
    Embedded,
    Animation,
    Viewport,
    TooMany,
    DrawnAsPicture,
}

impl Lost {
    /// A plain noun phrase a notice can list.
    pub fn label(self) -> &'static str {
        match self {
            Lost::Filter => "filters",
            Lost::Pattern => "pattern fills",
            Lost::Marker => "line markers",
            Lost::Gradient => "gradients drawn close to the original",
            Lost::Stroke => "strokes drawn close to the original",
            Lost::TextLayout => "text placed letter by letter or on a path",
            Lost::Picture => "pictures that could not be placed as drawn",
            Lost::Embedded => "embedded web content",
            Lost::Animation => "animation",
            Lost::Viewport => "nested viewports",
            Lost::TooMany => "layers past the first 10,000",
            Lost::DrawnAsPicture => "parts drawn as pictures",
        }
    }
}

/// Why bytes give no import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgRefusal {
    /// Not an SVG file.
    NotSvg,
    /// The root names a width or height of nothing, which draws nothing.
    NoSize,
    /// No layer came out.
    Nothing,
}

/// `bytes` as layers of the shape model, or why they give none.
pub fn read_svg(bytes: &[u8]) -> Result<SvgImport, SvgRefusal> {
    if !is_svg(bytes) {
        return Err(SvgRefusal::NotSvg);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| SvgRefusal::NotSvg)?;
    let root = parse_xml(text).ok_or(SvgRefusal::NotSvg)?;
    let (w, h, view) = viewport(&root).ok_or(SvgRefusal::NoSize)?;
    let user = match root.attr("viewBox").map(numbers).as_deref() {
        Some([_, _, bw, bh]) if *bw > 0.0 && *bh > 0.0 => [*bw, *bh],
        _ => [w, h],
    };
    let mut r = Reader::new(&root, user);
    let layers = r.root(&root, Affine::scale(PT_PER_PX) * view);
    if layers.is_empty() {
        return Err(SvgRefusal::Nothing);
    }
    Ok(SvgImport {
        size: [(w * PT_PER_PX) as f32, (h * PT_PER_PX) as f32],
        layers,
        media: r.media,
        lost: r.lost.into_iter().collect(),
    })
}

const ANIMATIONS: [&str; 5] = [
    "animate",
    "animateTransform",
    "animateMotion",
    "animateColor",
    "set",
];
const SHAPES: [&str; 7] = [
    "rect", "circle", "ellipse", "line", "polyline", "polygon", "path",
];
const CONTAINERS: [&str; 5] = ["g", "a", "svg", "switch", "use"];

/// Whether the reader draws an element named `name`. Every other element is skipped with what it holds.
fn drawn(name: &str) -> bool {
    CONTAINERS.contains(&name) || SHAPES.contains(&name) || name == "text" || name == "image"
}

/// How the elements under a clip path are read: their shapes alone, filled opaque black.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Draw,
    Clip,
}

/// Where an element is read: the map from its parent's user space to points, its depth and the mode.
#[derive(Clone, Copy)]
struct At {
    ctm: Affine,
    depth: usize,
    mode: Mode,
}

impl At {
    fn deeper(self) -> At {
        At {
            depth: self.depth + 1,
            ..self
        }
    }
}

/// A fill or stroke paint as written.
#[derive(Clone, Debug, PartialEq)]
enum PaintRef {
    None,
    Color(Rgb),
    Current,
    /// An element by id, and the paint after it for when it paints nothing.
    Url(String, Option<Box<PaintRef>>),
}

/// The properties an element passes to what it holds.
#[derive(Clone)]
struct Props {
    /// What the picture reader keeps: stroke width, the fill's and stroke's opacities, the fill rule, `color`, the font,
    /// the anchor and visibility. Its paints and its opacity are not read here.
    base: Style,
    fill: PaintRef,
    stroke: PaintRef,
    cap: LineCap,
    join: Join,
    /// A join the model draws as a mitre: `arcs` or `miter-clip`.
    join_close: bool,
    miter: f32,
    /// Dash lengths in user units; `None` for a solid line.
    dash: Option<Vec<f64>>,
    dash_offset: f64,
    clip_even_odd: bool,
}

impl Default for Props {
    fn default() -> Self {
        Props {
            base: Style::default(),
            fill: PaintRef::Color(Rgb::BLACK),
            stroke: PaintRef::None,
            cap: LineCap::Flat,
            join: Join::Miter,
            join_close: false,
            miter: 4.0,
            dash: None,
            dash_offset: 0.0,
            clip_even_odd: false,
        }
    }
}

impl Props {
    fn set(&mut self, pic: &Picture, k: &str, v: &str) {
        let font = self.base.font_size;
        match k {
            "fill" => {
                if let Some(p) = paint_ref(v) {
                    self.fill = p;
                }
            }
            "stroke" => {
                if let Some(p) = paint_ref(v) {
                    self.stroke = p;
                }
            }
            "stroke-linecap" => {
                self.cap = match v.trim() {
                    "round" => LineCap::Round,
                    "square" => LineCap::Square,
                    _ => LineCap::Flat,
                }
            }
            "stroke-linejoin" => {
                (self.join, self.join_close) = match v.trim() {
                    "round" => (Join::Round, false),
                    "bevel" => (Join::Bevel, false),
                    "arcs" | "miter-clip" => (Join::Miter, true),
                    _ => (Join::Miter, false),
                }
            }
            "stroke-miterlimit" => {
                if let Some(m) = number(v) {
                    self.miter = m as f32;
                }
            }
            "stroke-dasharray" => self.dash = dash_list(v, font),
            "stroke-dashoffset" => {
                if let Some(o) = length(v, font) {
                    self.dash_offset = o;
                }
            }
            "clip-rule" => self.clip_even_odd = v.trim() == "evenodd",
            _ => pic.set(&mut self.base, k, v),
        }
    }

    fn color(&self) -> Rgb {
        rgb(self.base.color)
    }
}

/// The properties an element keeps to itself.
struct Own {
    opacity: f32,
    blend: Blend,
    clip: Option<String>,
    mask: Option<String>,
    filter: bool,
    /// `marker`, `marker-start`, `marker-mid` and `marker-end`.
    markers: [bool; 4],
    display_none: bool,
}

impl Own {
    fn of(decls: &[(String, String)]) -> Own {
        let mut o = Own {
            opacity: 1.0,
            blend: Blend::Normal,
            clip: None,
            mask: None,
            filter: false,
            markers: [false; 4],
            display_none: false,
        };
        for (k, v) in decls {
            let v = v.trim();
            match k.as_str() {
                "opacity" => o.opacity = share(v).map_or(o.opacity, |s| s as f32),
                "mix-blend-mode" => o.blend = blend(v),
                "clip-path" => o.clip = url_id(v),
                "mask" => o.mask = url_id(v),
                "filter" => o.filter = v != "none",
                "display" => o.display_none = v == "none",
                "marker" => o.markers[0] = v != "none",
                "marker-start" => o.markers[1] = v != "none",
                "marker-mid" => o.markers[2] = v != "none",
                "marker-end" => o.markers[3] = v != "none",
                _ => {}
            }
        }
        o
    }

    /// Whether the element sets nothing that its layer must carry.
    fn plain(&self) -> bool {
        self.opacity >= 1.0
            && self.blend == Blend::Normal
            && self.clip.is_none()
            && self.mask.is_none()
    }
}

/// A shape's place for its paints: its frame in points, its user-space box and the map from user space to points.
struct Geo {
    frame: [f32; 4],
    user_box: Rect,
    ctm: Affine,
}

/// A gradient stop as written: its offset 0 to 1, its colour and its opacity.
#[derive(Clone, Copy)]
struct Stop {
    at: f64,
    color: Rgb,
    opacity: f64,
}

/// What a `clip-path` or `mask` reference gives.
enum Masking {
    /// No such clip path or mask: the element is drawn as if it named none.
    Absent,
    /// One that draws nothing, so the element is not drawn.
    Empty,
    Layers(SvgMasked),
}

struct Reader<'a> {
    /// The picture reader, for its style sheet and the properties it reads.
    pic: Picture<'a>,
    ids: HashMap<&'a str, &'a Node>,
    /// The root's user space size, which a percentage in user space is a share of.
    user: [f64; 2],
    made: usize,
    visits: usize,
    lost: BTreeMap<Lost, u32>,
    media: Vec<(String, Vec<u8>)>,
}

impl<'a> Reader<'a> {
    fn new(root: &'a Node, user: [f64; 2]) -> Reader<'a> {
        let mut ids = HashMap::new();
        index(root, 0, &mut ids);
        Reader {
            pic: Picture {
                sheet: sheet(root),
                root,
                items: Vec::new(),
                uses: 0,
            },
            ids,
            user,
            made: 0,
            visits: 0,
            lost: BTreeMap::new(),
            media: Vec::new(),
        }
    }

    fn lose(&mut self, kind: Lost) {
        let n = self.lost.entry(kind).or_insert(0);
        *n = n.saturating_add(1);
    }

    /// Takes a place for one more layer, if one is left.
    fn reserve(&mut self) -> bool {
        let free = self.made < MAX_IMPORT_LAYERS;
        self.made += usize::from(free);
        free
    }

    /// Gives back the places `l` and everything in it took.
    fn release(&mut self, l: &SvgLayer) {
        self.made = self.made.saturating_sub(count(l));
    }

    fn find(&self, id: &str) -> Option<&'a Node> {
        self.ids.get(id).copied()
    }

    fn props(&self, parent: &Props, decls: &[(String, String)]) -> Props {
        let mut p = parent.clone();
        for (k, v) in decls {
            p.set(&self.pic, k, v);
        }
        p
    }

    fn count_own(&mut self, own: &Own) {
        if own.filter {
            self.lose(Lost::Filter);
        }
        if own.markers.iter().any(|m| *m) {
            self.lose(Lost::Marker);
        }
    }

    /// The root's layers: its children's, or one group of them when the root sets an opacity, a blend, a clip or a mask.
    fn root(&mut self, root: &'a Node, ctm: Affine) -> Vec<SvgLayer> {
        let decls = declared(root, &self.pic.sheet);
        let props = self.props(&Props::default(), &decls);
        let own = Own::of(&decls);
        if own.display_none {
            return Vec::new();
        }
        self.count_own(&own);
        let at = At {
            ctm,
            depth: 0,
            mode: Mode::Draw,
        };
        let layers: Vec<SvgLayer> = root
            .kids
            .iter()
            .filter_map(|k| self.element(k, &props, at.deeper()))
            .collect();
        if own.plain() || layers.is_empty() || !self.reserve() {
            return layers;
        }
        let group = SvgLayer {
            name: name_of(root),
            frame: union(&layers),
            opacity: 1.0,
            blend: Blend::Normal,
            kind: SvgKind::Group { layers, mask: None },
        };
        let font = props.base.font_size;
        self.finish(group, &own, root, font, at, true)
            .into_iter()
            .collect()
    }

    /// Element `n` under its parent's `parent`, `at.ctm` mapping the parent's user space to points.
    fn element(&mut self, n: &'a Node, parent: &Props, at: At) -> Option<SvgLayer> {
        self.visits += 1;
        let name = n.name.as_str();
        if at.depth > MAX_DEPTH || self.visits > MAX_VISITS {
            return None;
        }
        if ANIMATIONS.contains(&name) {
            self.lose(Lost::Animation);
            return None;
        }
        if name == "foreignObject" {
            self.lose(Lost::Embedded);
            return None;
        }
        if !drawn(name) {
            return None;
        }
        let decls = declared(n, &self.pic.sheet);
        let props = self.props(parent, &decls);
        let own = Own::of(&decls);
        if own.display_none || (props.base.hidden && name != "g") {
            return None;
        }
        let at = match n.attr("transform") {
            Some(t) => At {
                ctm: at.ctm * transform(t),
                ..at
            },
            None => at,
        };
        if at.mode == Mode::Draw {
            self.count_own(&own);
        }
        if !CONTAINERS.contains(&name) {
            let animations = n
                .kids
                .iter()
                .filter(|k| ANIMATIONS.contains(&k.name.as_str()));
            for _ in animations {
                self.lose(Lost::Animation);
            }
        }
        let content = match name {
            "g" | "a" | "svg" => {
                let viewport = ["viewBox", "x", "y", "width", "height"];
                if name == "svg" && viewport.iter().any(|k| n.attr(k).is_some()) {
                    self.lose(Lost::Viewport);
                }
                self.group(name_of(n), n.kids.iter(), &props, at)
            }
            "switch" => {
                let first = n.kids.iter().find(|k| {
                    drawn(&k.name)
                        && k.attr("requiredExtensions").is_none()
                        && k.attr("requiredFeatures").is_none()
                });
                self.group(name_of(n), first.into_iter(), &props, at)
            }
            "use" => return self.use_element(n, &props, &own, at),
            "text" => self.text(n, &props, at),
            "image" => self.image(n, &props, at),
            _ => self.shape(n, &props, at),
        }?;
        let grouped = name != "text" && name != "image" && !SHAPES.contains(&name);
        self.finish(content, &own, n, props.base.font_size, at, grouped)
    }

    /// A group of the layers `kids` give, named `name`; none when they give none.
    fn group(
        &mut self,
        name: String,
        kids: impl Iterator<Item = &'a Node>,
        props: &Props,
        at: At,
    ) -> Option<SvgLayer> {
        let held = self.reserve();
        let layers: Vec<SvgLayer> = kids
            .filter_map(|k| self.element(k, props, at.deeper()))
            .collect();
        if layers.is_empty() || !held {
            self.made -= usize::from(held);
            return None;
        }
        Some(SvgLayer {
            name,
            frame: union(&layers),
            opacity: 1.0,
            blend: Blend::Normal,
            kind: SvgKind::Group { layers, mask: None },
        })
    }

    /// `l`, which element `el` drew, with the element's clip, mask, opacity and blend. SVG applies the opacity and the
    /// blend after the clip and the mask, so a clip or mask on anything but the element's own group (`grouped`) wraps it
    /// in a group of its own that carries them. In a clip path only the shapes count.
    fn finish(
        &mut self,
        mut l: SvgLayer,
        own: &Own,
        el: &'a Node,
        font: f64,
        at: At,
        grouped: bool,
    ) -> Option<SvgLayer> {
        if at.mode == Mode::Clip {
            return Some(l);
        }
        let mut masks = Vec::new();
        for (id, clip) in [(&own.clip, true), (&own.mask, false)] {
            let Some(id) = id else { continue };
            let user_box = self.user_box(el, &l, at.ctm, font);
            match self.masking(id, clip, user_box, at) {
                Masking::Absent => {}
                Masking::Empty => {
                    self.release(&l);
                    return None;
                }
                Masking::Layers(m) => masks.push(m),
            }
        }
        let mut masks = masks.into_iter();
        if grouped
            && let SvgKind::Group { mask, .. } = &mut l.kind
            && mask.is_none()
        {
            *mask = masks.next();
        }
        for m in masks {
            l = self.wrap(l, Some(m))?;
        }
        l.opacity = own.opacity;
        l.blend = own.blend;
        Some(l)
    }

    /// A group holding `l` alone, named as it, cut by `mask`.
    fn wrap(&mut self, l: SvgLayer, mask: Option<SvgMasked>) -> Option<SvgLayer> {
        if !self.reserve() {
            self.lose(Lost::TooMany);
            self.release(&l);
            for m in mask.iter().flat_map(|m| &m.layers) {
                self.release(m);
            }
            return None;
        }
        Some(SvgLayer {
            name: l.name.clone(),
            frame: l.frame,
            opacity: 1.0,
            blend: Blend::Normal,
            kind: SvgKind::Group {
                layers: vec![l],
                mask,
            },
        })
    }

    /// The clip path (`clip`) or mask with `id`, for an element whose user-space box is `user_box`.
    fn masking(&mut self, id: &str, clip: bool, user_box: Rect, at: At) -> Masking {
        let (tag, units) = if clip {
            ("clipPath", "clipPathUnits")
        } else {
            ("mask", "maskContentUnits")
        };
        let Some(m) = self.find(id).filter(|m| m.name == tag) else {
            return Masking::Absent;
        };
        let mut ctm = at.ctm;
        if let Some(t) = m.attr("transform") {
            ctm *= transform(t);
        }
        if m.attr(units).map(str::trim) == Some("objectBoundingBox") {
            let b = user_box;
            if !positive(b.width()) || !positive(b.height()) {
                return Masking::Empty;
            }
            ctm *= Affine::new([b.width(), 0.0, 0.0, b.height(), b.x0, b.y0]);
        }
        let decls = declared(m, &self.pic.sheet);
        let props = self.props(&Props::default(), &decls);
        let alpha = decls
            .iter()
            .rev()
            .find(|(k, _)| k == "mask-type")
            .is_some_and(|(_, v)| v.trim() == "alpha");
        let kind = match (clip, alpha) {
            (true, _) => SvgMask::Clip,
            (false, true) => SvgMask::Alpha,
            (false, false) => SvgMask::Luminance,
        };
        let inside = At {
            ctm,
            depth: at.depth + 1,
            mode: if clip { Mode::Clip } else { Mode::Draw },
        };
        let layers: Vec<SvgLayer> = m
            .kids
            .iter()
            .filter_map(|k| self.element(k, &props, inside))
            .collect();
        if layers.is_empty() {
            Masking::Empty
        } else {
            Masking::Layers(SvgMasked { kind, layers })
        }
    }

    /// Element `el`'s box in its own user space: a shape's outline's, else its layer's frame taken back through `ctm`.
    // ponytail: a group's box is its frame taken back through its transform, exact while that keeps the axes; a turned
    // group with a clip or mask in box units would need its children's boxes in its own space.
    fn user_box(&self, el: &Node, l: &SvgLayer, ctm: Affine, font: f64) -> Rect {
        if SHAPES.contains(&el.name.as_str())
            && let Some(p) = geometry(el, font)
        {
            return p.bounding_box();
        }
        let [x, y, w, h] = l.frame.map(f64::from);
        ctm.inverse()
            .transform_rect_bbox(Rect::new(x, y, x + w, y + h))
    }

    /// A `use`: its target read under the use's transform and its `x` and `y`. A symbol gives a group of what it holds.
    fn use_element(&mut self, n: &'a Node, props: &Props, own: &Own, at: At) -> Option<SvgLayer> {
        let id = n.attr("href")?.trim().trim_start_matches('#');
        let target = self.find(id)?;
        let font = props.base.font_size;
        let off = |k: &str| n.attr(k).and_then(|v| length(v, font)).unwrap_or(0.0);
        let at = At {
            ctm: at.ctm * Affine::translate((off("x"), off("y"))),
            ..at
        };
        let own_name = n.attr("id").filter(|i| !i.trim().is_empty());
        if target.name == "symbol" {
            if target.attr("viewBox").is_some() {
                self.lose(Lost::Viewport);
            }
            let decls = declared(target, &self.pic.sheet);
            let inner = self.props(props, &decls);
            let name = own_name.map_or_else(|| name_of(target), str::to_string);
            let g = self.group(name, target.kids.iter(), &inner, at)?;
            return self.finish(g, own, n, font, at, true);
        }
        let mut l = self.element(target, props, at.deeper())?;
        if let Some(name) = own_name {
            l.name = name.to_string();
        }
        if own.plain() || at.mode == Mode::Clip {
            return Some(l);
        }
        let g = self.wrap(l, None)?;
        self.finish(g, own, n, font, at, true)
    }

    /// A layer for a drawn element, when one is left.
    fn leaf(&mut self, name: String, frame: [f32; 4], kind: SvgKind) -> Option<SvgLayer> {
        if !self.reserve() {
            self.lose(Lost::TooMany);
            return None;
        }
        Some(SvgLayer {
            name,
            frame,
            opacity: 1.0,
            blend: Blend::Normal,
            kind,
        })
    }

    /// A shape element: a rectangle or an ellipse whose axes the transform keeps as the generator, with a rectangle's
    /// corner when the scale is even; anything else as its transformed outline.
    fn shape(&mut self, n: &Node, props: &Props, at: At) -> Option<SvgLayer> {
        let font = props.base.font_size;
        let path = geometry(n, font)?;
        let [a, b, c, d, _, _] = at.ctm.as_coeffs();
        let upright = b.abs() < AXIS_EPS && c.abs() < AXIS_EPS;
        let even = (a.abs() - d.abs()).abs() < SIMILAR_EPS * a.abs().max(d.abs());
        let generator = match generator(n, font)? {
            Some((bx, g, r)) if upright && (r <= 0.0 || even) => {
                Some((at.ctm.transform_rect_bbox(bx), g, r * a.abs()))
            }
            _ => None,
        };
        let outline = generator.is_none().then(|| at.ctm * path.clone());
        let bounds = match (&outline, &generator) {
            (Some(p), _) => p.bounding_box(),
            (None, Some((bx, _, _))) => *bx,
            (None, None) => return None,
        };
        let (frame, origin) = frame_of(bounds)?;
        let geo = Geo {
            frame,
            user_box: path.bounding_box(),
            ctm: at.ctm,
        };
        let (fills, stroke, even_odd) = match at.mode {
            Mode::Clip => (
                vec![Layer::of(Fill::solid(Rgb::BLACK))],
                Stroke::default(),
                props.clip_even_odd,
            ),
            Mode::Draw => {
                let fill = self.paint_layer(&props.fill, props.base.fill_opacity, props, &geo);
                let stroke = self.stroke(props, &geo);
                (fill.into_iter().collect(), stroke, props.base.even_odd)
            }
        };
        let (geometry, radius) = match (outline, generator) {
            (Some(p), _) => {
                let local = Affine::translate(-origin.to_vec2()) * p;
                let net = network(&local, [frame[2], frame[3]], even_odd, !fills.is_empty());
                (Geometry::Network(Arc::new(net)), 0.0)
            }
            (None, Some((_, g, r))) => (g, r),
            (None, None) => return None,
        };
        let shape = Shape {
            geometry,
            fills,
            stroke,
            corners: Corners {
                radius: radius as f32,
                ..Corners::default()
            },
            ..Shape::default()
        }
        .sanitized();
        self.leaf(name_of(n), frame, SvgKind::Shape(shape))
    }

    /// The layer paint `p` gives a shape at `opacity`.
    fn paint_layer(
        &mut self,
        p: &PaintRef,
        opacity: f64,
        props: &Props,
        geo: &Geo,
    ) -> Option<Layer> {
        match p {
            PaintRef::None => None,
            PaintRef::Color(c) => Some(layer(Fill::solid(*c), opacity)),
            PaintRef::Current => Some(layer(Fill::solid(props.color()), opacity)),
            PaintRef::Url(id, fallback) => {
                match self.find(id) {
                    Some(g) if is_gradient(g) => return self.gradient(g, opacity, geo),
                    Some(p) if p.name == "pattern" => self.lose(Lost::Pattern),
                    _ => {}
                }
                self.paint_layer(fallback.as_deref()?, opacity, props, geo)
            }
        }
    }

    /// The gradients `g` takes attributes and stops from: itself, then each one its `href` names.
    fn chain(&self, g: &'a Node) -> Vec<&'a Node> {
        let mut out = vec![g];
        while out.len() <= MAX_USE_DEPTH {
            let next = out
                .last()
                .and_then(|n| n.attr("href"))
                .and_then(|h| self.find(h.trim().trim_start_matches('#')))
                .filter(|n| is_gradient(n) && !out.iter().any(|o| std::ptr::eq(*o, *n)));
            let Some(next) = next else { break };
            out.push(next);
        }
        out
    }

    /// The stops of the first gradient in `chain` that has any, each offset held to 0..1 and to the one before.
    fn stops(&self, chain: &[&Node]) -> Vec<Stop> {
        let Some(g) = chain
            .iter()
            .find(|n| n.kids.iter().any(|k| k.name == "stop"))
        else {
            return Vec::new();
        };
        let mut last = 0.0;
        let mut out = Vec::new();
        for k in g.kids.iter().filter(|k| k.name == "stop") {
            let at = k.attr("offset").and_then(share).unwrap_or(0.0).max(last);
            last = at;
            let (mut paint, mut current, mut opacity) = (String::new(), Rgb::BLACK, 1.0);
            for (key, v) in declared(k, &self.pic.sheet) {
                match key.as_str() {
                    "stop-color" => paint = v,
                    "stop-opacity" => opacity = share(&v).unwrap_or(opacity),
                    "color" => current = color(&v).map_or(current, rgb),
                    _ => {}
                }
            }
            let color = match paint.trim() {
                "currentColor" => current,
                p => color(p).map_or(Rgb::BLACK, rgb),
            };
            out.push(Stop { at, color, opacity });
        }
        out
    }

    /// Gradient `g` as a paint of the shape at `geo`, at `opacity`: exact for a linear gradient, and for a radial one
    /// centred on its focus under a transform that keeps circles round.
    fn gradient(&mut self, g: &'a Node, opacity: f64, geo: &Geo) -> Option<Layer> {
        let chain = self.chain(g);
        let attr = |k: &str| chain.iter().find_map(|n| n.attr(k));
        let stops = self.stops(&chain);
        let last = *stops.last()?;
        let solid = Some(layer(stop_solid(last), opacity));
        if stops.len() == 1 {
            return solid;
        }
        let obb = attr("gradientUnits").map(str::trim) != Some("userSpaceOnUse");
        let mut m = geo.ctm * attr("gradientTransform").map_or(Affine::IDENTITY, transform);
        if obb {
            let b = geo.user_box;
            if !positive(b.width()) || !positive(b.height()) {
                return None;
            }
            m *= Affine::new([b.width(), 0.0, 0.0, b.height(), b.x0, b.y0]);
        }
        let det = m.determinant();
        if !det.is_finite() || det.abs() <= 1e-12 {
            return None;
        }
        let [uw, uh] = self.user;
        let diagonal = ((uw * uw + uh * uh) / 2.0).sqrt();
        let coord = |k: &str, side: f64| attr(k).and_then(|v| grad_coord(v, obb, side));
        let mut close = matches!(
            attr("spreadMethod").map(str::trim),
            Some("reflect" | "repeat")
        );
        let placed = if g.name == "linearGradient" {
            let p0 = Point::new(
                coord("x1", uw).unwrap_or(0.0),
                coord("y1", uh).unwrap_or(0.0),
            );
            let x2 = coord("x2", uw).unwrap_or(if obb { 1.0 } else { uw });
            let p1 = Point::new(x2, coord("y2", uh).unwrap_or(0.0));
            linear(m, p0, p1, geo.frame)
        } else {
            let half = |side: f64| if obb { 0.5 } else { side / 2.0 };
            let (cx, cy) = (
                coord("cx", uw).unwrap_or(half(uw)),
                coord("cy", uh).unwrap_or(half(uh)),
            );
            let r = coord("r", diagonal).unwrap_or(half(diagonal));
            let (fx, fy) = (coord("fx", uw).unwrap_or(cx), coord("fy", uh).unwrap_or(cy));
            close |= (fx - cx).abs() > SIMILAR_EPS
                || (fy - cy).abs() > SIMILAR_EPS
                || coord("fr", diagonal).is_some_and(|fr| fr > 0.0)
                || !similar(m);
            radial(m * Point::new(cx, cy), r * det.abs().sqrt(), geo.frame)
        };
        let Some((kind, along)) = placed else {
            return solid;
        };
        let mut stops = cut(&stops, along);
        if stops.len() > MAX_STOPS {
            stops.truncate(MAX_STOPS);
            close = true;
        }
        if close {
            self.lose(Lost::Gradient);
        }
        let gradient = Gradient {
            stops,
            kind,
            tile: None,
            rot_with_shape: true,
            flip: GradientFlip::None,
        };
        Some(layer(Fill::Gradient(Arc::new(gradient)), opacity))
    }

    /// The stroke `props` give a shape at `geo`: none without a paint or a width.
    fn stroke(&mut self, props: &Props, geo: &Geo) -> Stroke {
        let width = props.base.stroke_width;
        if !positive(width) {
            return Stroke::default();
        }
        let Some(paint) = self.paint_layer(&props.stroke, props.base.stroke_opacity, props, geo)
        else {
            return Stroke::default();
        };
        if !similar(geo.ctm) || props.dash_offset != 0.0 || props.join_close {
            self.lose(Lost::Stroke);
        }
        Stroke {
            paints: vec![paint],
            width: width * geo.ctm.determinant().abs().sqrt(),
            join: props.join,
            miter: props.miter,
            cap: props.cap,
            dash: props
                .dash
                .as_deref()
                .map_or(LineDash::Solid, |d| dashes(d, width)),
            ..Stroke::default()
        }
    }

    /// A `text` as one run at its first pen point, in its fill's colour.
    fn text(&mut self, n: &Node, props: &Props, at: At) -> Option<SvgLayer> {
        let text = n
            .all_text()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            return None;
        }
        let (color, alpha) = match at.mode {
            Mode::Clip => (Rgb::BLACK, 1.0),
            Mode::Draw => self.text_paint(&props.fill, props)?,
        };
        let pen = |k: &str| {
            n.attr(k)
                .or_else(|| n.kids.iter().find_map(|t| t.attr(k)))
                .map(numbers)
                .and_then(|v| v.first().copied())
                .unwrap_or(0.0)
        };
        let p = at.ctm * Point::new(pen("x"), pen("y"));
        if !p.x.is_finite() || !p.y.is_finite() {
            return None;
        }
        if letter_by_letter(n) {
            self.lose(Lost::TextLayout);
        }
        let [a, b, _, _, _, _] = at.ctm.as_coeffs();
        let name = match n.attr("id").filter(|i| !i.trim().is_empty()) {
            Some(id) => id.to_string(),
            None => text.chars().take(MAX_TEXT_NAME).collect(),
        };
        let base = &props.base;
        let text = SvgText {
            text,
            at: [p.x as f32, p.y as f32],
            font: base.font.clone(),
            size: (base.font_size * at.ctm.determinant().abs().sqrt()) as f32,
            bold: base.bold,
            italic: base.italic,
            color,
            alpha: alpha as f32,
            align: base.anchor,
            angle: b.atan2(a).to_degrees() as f32,
        };
        let frame = [p.x as f32, p.y as f32, 0.0, 0.0];
        self.leaf(name, frame, SvgKind::Text(text))
    }

    /// A text's colour and alpha from its fill: a gradient's stops' mean colour, a pattern's fallback colour or black.
    fn text_paint(&mut self, p: &PaintRef, props: &Props) -> Option<(Rgb, f64)> {
        let alpha = props.base.fill_opacity;
        match p {
            PaintRef::None => None,
            PaintRef::Color(c) => Some((*c, alpha)),
            PaintRef::Current => Some((props.color(), alpha)),
            PaintRef::Url(id, fallback) => {
                let fallback = fallback.as_deref().and_then(|f| self.text_paint(f, props));
                match self.find(id) {
                    Some(g) if is_gradient(g) => {
                        let mean = mean(&self.stops(&self.chain(g)))?;
                        self.lose(Lost::Gradient);
                        Some((mean, alpha))
                    }
                    Some(p) if p.name == "pattern" => {
                        self.lose(Lost::Pattern);
                        Some(fallback.unwrap_or((Rgb::BLACK, alpha)))
                    }
                    _ => fallback,
                }
            }
        }
    }

    /// An `image` whose `href` is a picture in a data URL, as a rectangle with a picture fill.
    fn image(&mut self, n: &Node, props: &Props, at: At) -> Option<SvgLayer> {
        if at.mode == Mode::Clip {
            return None;
        }
        let Some((bytes, [nw, nh])) = n.attr("href").and_then(picture) else {
            self.lose(Lost::Picture);
            return None;
        };
        let font = props.base.font_size;
        let len = |k: &str| n.attr(k).and_then(|v| length(v, font));
        let (w, h) = match (len("width"), len("height")) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * nh / nw),
            (None, Some(h)) => (h * nw / nh, h),
            (None, None) => (nw, nh),
        };
        if !positive(w) || !positive(h) {
            return None;
        }
        let (x, y) = (len("x").unwrap_or(0.0), len("y").unwrap_or(0.0));
        let (frame, _) = frame_of(at.ctm.transform_rect_bbox(Rect::new(x, y, x + w, y + h)))?;
        let par = n
            .attr("preserveAspectRatio")
            .unwrap_or("xMidYMid meet")
            .trim();
        let fit = if par.starts_with("none") {
            Fit::Stretch
        } else if par.contains("slice") {
            Fit::Fill
        } else {
            Fit::Fit
        };
        let centred = par.starts_with("none") || par.split_whitespace().next() == Some("xMidYMid");
        let [a, b, c, d, _, _] = at.ctm.as_coeffs();
        let upright = b.abs() < AXIS_EPS && c.abs() < AXIS_EPS && a > 0.0 && d > 0.0;
        if !upright || !centred {
            self.lose(Lost::Picture);
        }
        let fill = PictureFill {
            media: self.media_key(bytes),
            fit,
            size: [(nw * PT_PER_PX) as f32, (nh * PT_PER_PX) as f32],
            ..PictureFill::default()
        };
        let shape = Shape {
            fills: vec![Layer::of(Fill::Picture(Arc::new(fill)))],
            ..Shape::default()
        }
        .sanitized();
        self.leaf(name_of(n), frame, SvgKind::Shape(shape))
    }

    /// The key of `bytes` in the import's media: the key equal bytes already have, else a new one.
    fn media_key(&mut self, bytes: Vec<u8>) -> String {
        if let Some((key, _)) = self.media.iter().find(|(_, b)| *b == bytes) {
            return key.clone();
        }
        let key = format!("svg-image-{}", self.media.len() + 1);
        self.media.push((key.clone(), bytes));
        key
    }
}

/// Every element with an id under `n`, the first of an id kept, as `find_id` finds them.
fn index<'a>(n: &'a Node, depth: usize, out: &mut HashMap<&'a str, &'a Node>) {
    if let Some(id) = n.attr("id") {
        out.entry(id).or_insert(n);
    }
    if depth > MAX_DEPTH {
        return;
    }
    for k in &n.kids {
        index(k, depth + 1, out);
    }
}

/// How many layers `l` is, with everything in it and in its mask.
fn count(l: &SvgLayer) -> usize {
    match &l.kind {
        SvgKind::Group { layers, mask } => {
            let masked = mask.iter().flat_map(|m| &m.layers);
            1 + layers.iter().chain(masked).map(count).sum::<usize>()
        }
        SvgKind::Shape(_) | SvgKind::Text(_) => 1,
    }
}

fn name_of(n: &Node) -> String {
    if let Some(id) = n.attr("id").filter(|i| !i.trim().is_empty()) {
        return id.to_string();
    }
    match n.name.as_str() {
        "rect" => "Rectangle",
        "circle" | "ellipse" => "Ellipse",
        "line" => "Line",
        "path" | "polyline" | "polygon" => "Vector",
        "image" => "Image",
        _ => "Group",
    }
    .to_string()
}

/// A rectangle's or an ellipse's box in user space with its geometry and corner radius: `Some(None)` for any other
/// shape, `None` for a circle or an ellipse with a radius of nothing, which SVG draws as nothing.
fn generator(n: &Node, font: f64) -> Option<Option<(Rect, Geometry, f64)>> {
    let len = |k: &str| n.attr(k).and_then(|v| length(v, font)).unwrap_or(0.0);
    Some(match n.name.as_str() {
        "rect" => {
            let (x, y, w, h) = (len("x"), len("y"), len("width"), len("height"));
            let r = n
                .attr("rx")
                .or_else(|| n.attr("ry"))
                .and_then(|v| length(v, font))
                .unwrap_or(0.0)
                .min(w / 2.0)
                .min(h / 2.0)
                .max(0.0);
            Some((Rect::new(x, y, x + w, y + h), Geometry::Rect, r))
        }
        "circle" | "ellipse" => {
            let (rx, ry) = if n.name == "circle" {
                (len("r"), len("r"))
            } else {
                (len("rx"), len("ry"))
            };
            if !positive(rx) || !positive(ry) {
                return None;
            }
            let (cx, cy) = (len("cx"), len("cy"));
            let b = Rect::new(cx - rx, cy - ry, cx + rx, cy + ry);
            Some((b, Geometry::Ellipse(Sweep::WHOLE), 0.0))
        }
        _ => None,
    })
}

/// The frame of `b` with each side at least [`MIN_SIDE`], and its origin; none when a number is not finite.
fn frame_of(b: Rect) -> Option<([f32; 4], Point)> {
    let frame = [
        b.x0 as f32,
        b.y0 as f32,
        (b.width() as f32).max(MIN_SIDE),
        (b.height() as f32).max(MIN_SIDE),
    ];
    frame
        .iter()
        .all(|v| v.is_finite())
        .then_some((frame, b.origin()))
}

fn union(layers: &[SvgLayer]) -> [f32; 4] {
    let mut b = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for l in layers {
        let [x, y, w, h] = l.frame;
        b = [b[0].min(x), b[1].min(y), b[2].max(x + w), b[3].max(y + h)];
    }
    [b[0], b[1], b[2] - b[0], b[3] - b[1]]
}

/// The network of `path` (one loop per subpath) in a space of `size`, its region filled by the even-odd rule or the
/// non-zero one. With `filled`, each open subpath is closed by a bare straight segment, as SVG fills an open subpath.
fn network(path: &BezPath, size: [f32; 2], even_odd: bool, filled: bool) -> Network {
    let mut net = ew_shape::region_network(std::slice::from_ref(path), size);
    for r in &mut net.regions {
        r.rule = if even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        };
    }
    if filled {
        let joined: HashSet<(u32, u32)> = net.segments.iter().map(|s| (s.a, s.b)).collect();
        let closing: Vec<Segment> = net
            .regions
            .iter()
            .flat_map(|r| &r.loops)
            .filter_map(|lp| Some((*lp.last()?, *lp.first()?)))
            .filter(|ends| !joined.contains(ends))
            .map(|(a, b)| Segment {
                a,
                b,
                bare: true,
                ..Segment::default()
            })
            .collect();
        net.segments.extend(closing);
    }
    net
}

/// Where SVG's gradient offsets land along the painter's gradient, 0 to 1.
#[derive(Clone, Copy)]
enum Along {
    /// `(o - at) / span + 0.5`.
    Linear { at: f64, span: f64 },
    /// `o * k`.
    Scale(f64),
}

impl Along {
    fn place(self, o: f64) -> f64 {
        match self {
            Along::Linear { at, span } => (o - at) / span + 0.5,
            Along::Scale(k) => o * k,
        }
    }

    fn offset(self, t: f64) -> f64 {
        match self {
            Along::Linear { at, span } => (t - 0.5) * span + at,
            Along::Scale(k) => t / k,
        }
    }
}

/// A linear gradient from `p0` to `p1` in a space `m` maps to points, as the painter lays one over `frame`: its angle and
/// where its offsets land. The gradient's value is affine in points with the gradient vector `g = M⁻ᵀ·v / |v|²`, and the
/// painter runs `half = (w·|u.x| + h·|u.y|) / 2` either way of the frame's centre along `u = g / |g|`. None when the
/// two points are one.
fn linear(m: Affine, p0: Point, p1: Point, frame: [f32; 4]) -> Option<(GradientKind, Along)> {
    let v = p1 - p0;
    let vv = v.hypot2();
    if !positive(vv) {
        return None;
    }
    let [a, b, c, d, _, _] = m.as_coeffs();
    let det = m.determinant();
    let g = Vec2::new((d * v.x - b * v.y) / det, (a * v.y - c * v.x) / det) / vv;
    let len = g.hypot();
    let u = g / len;
    let [x, y, w, h] = frame.map(f64::from);
    let centre = Point::new(x + w / 2.0, y + h / 2.0);
    let span = (w * u.x.abs() + h * u.y.abs()) * len;
    if !span.is_finite() || !positive(span) {
        return None;
    }
    let kind = GradientKind::Linear {
        angle: u.y.atan2(u.x).to_degrees().rem_euclid(360.0) as f32,
        scaled: false,
    };
    let at = g.dot(centre - m * p0);
    Some((kind, Along::Linear { at, span }))
}

/// A radial gradient round `centre` (points) of radius `r` (points), as the painter draws a path gradient over `frame`:
/// round the centre of its focus out to the frame's farthest corner. None for a radius of nothing.
fn radial(centre: Point, r: f64, frame: [f32; 4]) -> Option<(GradientKind, Along)> {
    let [fx, fy, fw, fh] = frame.map(f64::from);
    let c = centre - Vec2::new(fx, fy);
    let far = [(0.0, 0.0), (fw, 0.0), (0.0, fh), (fw, fh)]
        .iter()
        .map(|(x, y)| (c.x - x).hypot(c.y - y))
        .fold(0.0, f64::max);
    if !positive(r) || !positive(far) {
        return None;
    }
    let (l, t) = (c.x / fw * 100.0, c.y / fh * 100.0);
    let kind = GradientKind::Path {
        shape: PathShape::Circle,
        focus: [l as f32, t as f32, (100.0 - l) as f32, (100.0 - t) as f32],
    };
    Some((kind, Along::Scale(r / far)))
}

/// `stops` placed `along` the painter's gradient, cut at 0 and 1 with the colour SVG pads there.
fn cut(stops: &[Stop], along: Along) -> Vec<GradStop> {
    let place = |s: &Stop| along.place(s.at);
    let below = stops.iter().any(|s| place(s) < 0.0);
    let above = stops.iter().any(|s| place(s) > 1.0);
    let mut out: Vec<(f64, Rgb, f64)> = Vec::new();
    if below {
        let (c, o) = sample(stops, along.offset(0.0));
        out.push((0.0, c, o));
    }
    for s in stops {
        let t = place(s);
        let at_cut = (below && t == 0.0) || (above && t == 1.0);
        if (0.0..=1.0).contains(&t) && !at_cut {
            out.push((t, s.color, s.opacity));
        }
    }
    if above {
        let (c, o) = sample(stops, along.offset(1.0));
        out.push((1.0, c, o));
    }
    if out.len() < 2 {
        let (c, o) = out
            .first()
            .map_or_else(|| sample(stops, along.offset(0.0)), |s| (s.1, s.2));
        out = vec![(0.0, c, o), (1.0, c, o)];
    }
    out.into_iter()
        .map(|(t, color, o)| GradStop {
            pos: (t * 100.0) as f32,
            color: color.into(),
            transparency: ((1.0 - o) * 100.0) as f32,
        })
        .collect()
}

/// The colour and opacity SVG's gradient gives offset `o`, padded with the end stops.
fn sample(stops: &[Stop], o: f64) -> (Rgb, f64) {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return (Rgb::BLACK, 0.0);
    };
    let Some(i) = stops.iter().position(|s| s.at > o) else {
        return (last.color, last.opacity);
    };
    let Some(a) = i.checked_sub(1).and_then(|j| stops.get(j)) else {
        return (first.color, first.opacity);
    };
    let b = &stops[i];
    let f = (o - a.at) / (b.at - a.at);
    let mix = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * f).round() as u8;
    let color = Rgb(
        mix(a.color.0, b.color.0),
        mix(a.color.1, b.color.1),
        mix(a.color.2, b.color.2),
    );
    (color, a.opacity + (b.opacity - a.opacity) * f)
}

/// The mean of the stops' colours, as the picture reader fills with a gradient.
fn mean(stops: &[Stop]) -> Option<Rgb> {
    let n = u32::try_from(stops.len()).ok().filter(|n| *n > 0)?;
    let channel = |f: fn(Rgb) -> u8| {
        let sum: u32 = stops.iter().map(|s| u32::from(f(s.color))).sum();
        (sum / n) as u8
    };
    Some(Rgb(channel(|c| c.0), channel(|c| c.1), channel(|c| c.2)))
}

fn stop_solid(s: Stop) -> Fill {
    Fill::Solid {
        color: s.color.into(),
        transparency: ((1.0 - s.opacity) * 100.0) as f32,
    }
}

fn layer(paint: Fill, opacity: f64) -> Layer {
    Layer {
        opacity: opacity as f32,
        ..Layer::of(paint)
    }
}

fn is_gradient(n: &Node) -> bool {
    n.name == "linearGradient" || n.name == "radialGradient"
}

fn positive(v: f64) -> bool {
    v > 0.0
}

/// Whether `m` keeps circles round: its columns equal in length and square to each other.
fn similar(m: Affine) -> bool {
    let [a, b, c, d, _, _] = m.as_coeffs();
    let (p, q) = (a.hypot(b), c.hypot(d));
    (p - q).abs() <= SIMILAR_EPS * p.max(q) && (a * c + b * d).abs() <= SIMILAR_EPS * p * q
}

/// A gradient's coordinate: a share of the box in box units, else a length or a share of `side`.
fn grad_coord(v: &str, obb: bool, side: f64) -> Option<f64> {
    let v = v.trim();
    if let Some(p) = v.strip_suffix('%') {
        let share = number(p)? / 100.0;
        return Some(if obb { share } else { share * side });
    }
    length(v, 0.0)
}

/// `stroke-dasharray`'s lengths as pairs of dash and space in 100000ths of `width` (in the same units), an odd list
/// repeated once; solid for no lengths, all of nothing or one below zero.
fn dashes(d: &[f64], width: f64) -> LineDash {
    if d.is_empty() || d.iter().any(|v| *v < 0.0) || d.iter().all(|v| *v == 0.0) {
        return LineDash::Solid;
    }
    let list: Vec<f64> = if d.len() % 2 == 1 {
        d.iter().chain(d).copied().collect()
    } else {
        d.to_vec()
    };
    let unit = |v: f64| (v / width * 100_000.0).round() as u32;
    LineDash::Custom(
        list.as_chunks::<2>()
            .0
            .iter()
            .map(|[dash, space]| (unit(*dash), unit(*space)))
            .collect(),
    )
}

fn dash_list(v: &str, font: f64) -> Option<Vec<f64>> {
    if v.trim() == "none" {
        return None;
    }
    v.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|p| length(p, font))
        .collect()
}

/// A paint value; `None` for one that is not read, which keeps the inherited paint.
fn paint_ref(v: &str) -> Option<PaintRef> {
    let v = v.trim();
    if let Some(r) = v.strip_prefix("url(") {
        let (id, rest) = r.split_once(')').unwrap_or((r, ""));
        let id = id.trim().trim_matches(['"', '\'']).trim_start_matches('#');
        let fallback = paint_ref(rest)
            .filter(|p| !matches!(p, PaintRef::Url(..)))
            .map(Box::new);
        return Some(PaintRef::Url(id.to_string(), fallback));
    }
    match v {
        "none" | "transparent" => Some(PaintRef::None),
        "currentColor" => Some(PaintRef::Current),
        _ => color(v).map(|c| PaintRef::Color(rgb(c))),
    }
}

fn url_id(v: &str) -> Option<String> {
    let r = v.trim().strip_prefix("url(")?;
    let id = r.split_once(')').map_or(r, |(id, _)| id);
    let id = id.trim().trim_matches(['"', '\'']).trim_start_matches('#');
    Some(id.to_string())
}

fn rgb([r, g, b]: [u8; 3]) -> Rgb {
    Rgb(r, g, b)
}

fn number(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A number or a percentage as a share, 0 to 1.
fn share(v: &str) -> Option<f64> {
    let v = v.trim();
    let n = match v.strip_suffix('%') {
        Some(p) => number(p)? / 100.0,
        None => number(v)?,
    };
    Some(n.clamp(0.0, 1.0))
}

/// The model's blend for a CSS `mix-blend-mode`; Normal for any other.
fn blend(v: &str) -> Blend {
    match v {
        "multiply" => Blend::Multiply,
        "screen" => Blend::Screen,
        "overlay" => Blend::Overlay,
        "darken" => Blend::Darken,
        "lighten" => Blend::Lighten,
        "color-dodge" => Blend::ColorDodge,
        "color-burn" => Blend::ColorBurn,
        "hard-light" => Blend::HardLight,
        "soft-light" => Blend::SoftLight,
        "difference" => Blend::Difference,
        "exclusion" => Blend::Exclusion,
        "hue" => Blend::Hue,
        "saturation" => Blend::Saturation,
        "color" => Blend::Color,
        "luminosity" => Blend::Luminosity,
        _ => Blend::Normal,
    }
}

/// Every element inside `n`, depth first.
fn descendants<'n>(n: &'n Node, out: &mut Vec<&'n Node>, depth: usize) {
    for k in &n.kids {
        out.push(k);
        if depth < MAX_DEPTH {
            descendants(k, out, depth + 1);
        }
    }
}

/// Whether a text places its letters one by one or on a path: a `textPath`, a `dx`, `dy`, `rotate` or `textLength`, an
/// `x` or `y` list of more than one number, or a `tspan` with its own `x` or `y` other than the one that stands for the
/// text's pen point.
fn letter_by_letter(n: &Node) -> bool {
    let many = |e: &Node, k: &str| e.attr(k).is_some_and(|v| numbers(v).len() > 1);
    let letters = |e: &Node| {
        ["dx", "dy", "rotate", "textLength"]
            .iter()
            .any(|k| e.attr(k).is_some())
    };
    let pen = |k: &str| {
        n.attr(k)
            .is_none()
            .then(|| n.kids.iter().find(|t| t.attr(k).is_some()))
            .flatten()
    };
    let (pen_x, pen_y) = (pen("x"), pen("y"));
    let placed = |e: &Node, k: &str, pen: Option<&Node>| {
        e.attr(k).is_some() && !pen.is_some_and(|p| std::ptr::eq(p, e))
    };
    let mut inside = Vec::new();
    descendants(n, &mut inside, 0);
    many(n, "x")
        || many(n, "y")
        || letters(n)
        || inside.iter().any(|e| {
            e.name == "textPath"
                || letters(e)
                || many(e, "x")
                || many(e, "y")
                || placed(e, "x", pen_x)
                || placed(e, "y", pen_y)
        })
}

/// The bytes of a picture in a base64 `data:` URL and its own size in CSS pixels, when it is a picture the painter reads.
fn picture(href: &str) -> Option<(Vec<u8>, [f64; 2])> {
    let (meta, payload) = href.trim().strip_prefix("data:")?.split_once(',')?;
    if !meta.to_ascii_lowercase().contains(";base64") {
        return None;
    }
    let clean: String = payload
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let bytes = BASE64.decode(clean).ok()?;
    let natural = match image_size(&bytes) {
        Some((w, h)) => [f64::from(w), f64::from(h)],
        None if is_svg(&bytes) => {
            let (w, h) = svg_size(&bytes)?;
            [f64::from(w) / PT_PER_PX, f64::from(h) / PT_PER_PX]
        }
        None => return None,
    };
    Some((bytes, natural))
}
