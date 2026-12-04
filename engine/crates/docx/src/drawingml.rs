//! DrawingML and Open Packaging pieces of this crate for the other Office formats (super-slides): the bounded package
//! reader, the XML tree and writer, and DrawingML colours, fills, outlines, presets, custom geometry and effects, read and
//! written exactly as this crate reads and writes them for Word. Nothing here is specific to WordprocessingML: the look
//! reader, the geometry writer and [`states`] read and write only DrawingML `a:` elements inside whatever shape properties
//! element they are given.

use std::collections::HashSet;

use ew_doc::fill::Fill;
use ew_doc::props::Rgb;
use ew_doc::shape::{
    DEFAULT_MITER, Geometry, Join, Lines, Network, PresetName, Shape, top_paint,
};

pub use crate::DocxError;
pub use crate::package::{
    ContentTypes, MAX_PART, MAX_TOTAL, Package, Rel, Rels, rel_is, relative, resolve, zip_entries,
};
pub use crate::read::drawing_color::{color, color_alpha};
pub use crate::read::freeform::{cust_geom as read_cust_geom, line_alpha};
pub use crate::read::preset_geom::{adjusts, drawn_by_kind, preset_freeform};
pub use crate::read::shape_style::{
    ShapePaint, ThemeFills, line_dash as read_line_dash, own_fill, preset_kind, shape_paint,
};
pub use crate::read::story::drawing::{Fallback, effect_list as read_effect_list, read_look};
pub use crate::stash::{STASH, package_hash, read_stash};
pub use crate::write::story::drawing::{
    cust_geom as write_cust_geom, effect_list as write_effect_list, line_dash as write_line_dash,
    write_fill,
};
pub use crate::xml::{El, NAMESPACES, Node, W, parse_ns};

/// A theme part (`a:theme`, ECMA-376 Part 1 §20.1.6.9) as this crate reads it.
#[derive(Clone, Debug, Default)]
pub struct Theme {
    /// The root's `name`, when not empty.
    pub name: Option<String>,
    /// `a:themeElements`; `None` when the part has none.
    pub elements: Option<ThemeElements>,
}

#[derive(Clone, Debug, Default)]
pub struct ThemeElements {
    /// `a:clrScheme`'s twelve colours in the order dk1 lt1 dk2 lt2 accent1..6 hlink folHlink, each `None` when its element
    /// is missing or holds no `a:srgbClr/@val` or `a:sysClr/@lastClr` that `Rgb::parse` reads. `None` with no `a:clrScheme`.
    pub colors: Option<[Option<Rgb>; 12]>,
    /// `a:fmtScheme`'s fill styles (`ThemeFills::read(el.child("a:fmtScheme"))`).
    pub fills: ThemeFills,
    /// `a:fontScheme`; `None` when missing.
    pub fonts: Option<FontScheme>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontScheme {
    pub major: ThemeFont,
    pub minor: ThemeFont,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeFont {
    /// `a:latin/@typeface` when not empty.
    pub latin: Option<String>,
    /// `a:ea/@typeface` and `a:cs/@typeface`, empty when missing.
    pub ea: String,
    pub cs: String,
    /// `a:font` children (`script`, `typeface`), with read_theme's current filter and caps: script at most 8 bytes,
    /// typeface not empty and under 256 bytes, at most 256 entries.
    pub scripts: Vec<(String, String)>,
}

/// Reads a theme part's root element. Moved out of `Reader::read_theme` (read/parts.rs) without a change in what it reads.
///
/// ```
/// let root = ew_docx::drawingml::parse_ns(br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#, &[]).unwrap();
/// let theme = ew_docx::drawingml::theme_of(&root);
/// assert!(theme.elements.is_none());
/// ```
pub fn theme_of(root: &El) -> Theme {
    let name = root
        .attr("name")
        .filter(|n| !n.is_empty())
        .map(str::to_string);
    let Some(el) = root.child("a:themeElements") else {
        return Theme {
            name,
            elements: None,
        };
    };
    let colors = el.child("a:clrScheme").map(|cs| {
        let names = [
            "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        let mut colors: [Option<Rgb>; 12] = [None; 12];
        for (i, n) in names.iter().enumerate() {
            let Some(c) = cs.child(&format!("a:{n}")) else {
                continue;
            };
            colors[i] = c
                .child("a:srgbClr")
                .and_then(|x| x.attr("val"))
                .and_then(Rgb::parse)
                .or_else(|| {
                    c.child("a:sysClr")
                        .and_then(|x| x.attr("lastClr"))
                        .and_then(Rgb::parse)
                });
        }
        colors
    });
    let fills = ThemeFills::read(el.child("a:fmtScheme"));
    let fonts = el.child("a:fontScheme").map(|fs| {
        let font = |n: &str| -> ThemeFont {
            let Some(f) = fs.child(n) else {
                return ThemeFont::default();
            };
            let face = |c: &str| {
                f.child(c)
                    .and_then(|e| e.attr("typeface"))
                    .unwrap_or_default()
                    .to_string()
            };
            ThemeFont {
                latin: f
                    .child("a:latin")
                    .and_then(|l| l.attr("typeface"))
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
                ea: face("a:ea"),
                cs: face("a:cs"),
                // Per-script fonts (`a:font script="Arab"`); Office's themes list about 30.
                scripts: f
                    .els()
                    .filter(|e| e.name == "a:font")
                    .filter_map(|e| Some((e.attr("script")?, e.attr("typeface")?)))
                    .filter(|(s, t)| s.len() <= 8 && !t.is_empty() && t.len() < 256)
                    .take(256)
                    .map(|(s, t)| (s.to_string(), t.to_string()))
                    .collect(),
            }
        };
        FontScheme {
            major: font("a:majorFont"),
            minor: font("a:minorFont"),
        }
    });
    Theme {
        name,
        elements: Some(ThemeElements {
            colors,
            fills,
            fonts,
        }),
    }
}

/// The geometry of a shape's properties `sppr` (`wps:spPr`) at its own size `w` × `h` points: its custom geometry when
/// that has points, else its preset by name with its adjust values (`rect` with none a rectangle, `ellipse` with none a
/// whole ellipse), else a rectangle.
pub fn read_geometry(sppr: Option<&El>, w: f32, h: f32) -> Geometry {
    let Some(sppr) = sppr else {
        return Geometry::Rect;
    };
    if let Some(g) = crate::read::freeform::cust_geom_shape(sppr, w, h) {
        return g;
    }
    sppr.child("a:prstGeom")
        .and_then(|g| {
            let name = PresetName::new(g.attr("prst")?)?;
            Some(Geometry::from_preset(name, adjusts(g)))
        })
        .unwrap_or(Geometry::Rect)
}

/// Writes the geometry of `shape` at its own size `size` (points) as DrawingML: by name where DrawingML has one for the
/// figure, else as custom geometry.
pub fn write_geometry(w: &mut W, shape: &Shape, size: [f32; 2]) {
    crate::write::story::drawing::geometry(w, shape, size[0], size[1]);
}

/// The join of line `ln` (`a:ln`) and its mitre limit: `a:round`, `a:bevel`, or `a:miter` with its `lim` (thousandths of
/// a percent of the line's width, so 800000 is 8 widths, ECMA-376 Part 1 §20.1.8.52); Round where it names none.
pub fn read_join(ln: Option<&El>) -> (Join, f32) {
    let named = ln
        .into_iter()
        .flat_map(El::els)
        .find_map(|e| match e.name.as_str() {
            "a:round" => Some((Join::Round, DEFAULT_MITER)),
            "a:bevel" => Some((Join::Bevel, DEFAULT_MITER)),
            "a:miter" => {
                let lim = e.attr("lim").and_then(crate::units::int);
                Some((
                    Join::Miter,
                    lim.map_or(DEFAULT_MITER, |v| v as f32 / 100_000.0),
                ))
            }
            _ => None,
        });
    named.unwrap_or((Join::Round, DEFAULT_MITER))
}

/// Whether reading the DrawingML this crate writes for `shape` at its own size `size` (points) and object `opacity` gives
/// the shape back. Never below opacity 1, which DrawingML has no place for. The points of its geometry may come back
/// [`NEAR`] where they were, at that size; everything else comes back equal or not at all.
pub fn states(shape: &Shape, opacity: f32, size: [f32; 2]) -> bool {
    use crate::write::story::drawing::{blip_fill, look, paint};
    if opacity < 1.0 {
        return false;
    }
    let mut w = W::default();
    let ns = crate::xml::body_ns();
    let ns: Vec<(&str, &str)> = ns.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    w.open("wps:spPr", &ns);
    look(
        &mut w,
        shape,
        1.0,
        size,
        &mut |w, fill, opacity| match fill {
            Some(Fill::Picture(p)) => blip_fill(w, "rId1", p, opacity),
            fill => paint(w, fill, opacity),
        },
    );
    w.close("wps:spPr");
    let Ok(sppr) = crate::xml::parse(&w.into_bytes()) else {
        return false;
    };
    let mut geometry = read_geometry(Some(&sppr), size[0], size[1]);
    // Ink is told by its drawing's name, which is written beside the geometry.
    if let (Geometry::Lines(back), Geometry::Lines(was)) = (&mut geometry, &shape.geometry) {
        std::sync::Arc::make_mut(back).ink = was.ink;
    }
    let picture = match (sppr.child("a:blipFill"), top_paint(&shape.fills)) {
        (Some(b), Some(Fill::Picture(p))) => {
            crate::read::story::drawing::blip_look(b, (**p).clone())
        }
        _ => None,
    };
    let fallback = crate::read::story::drawing::Fallback {
        colors: &[],
        fills: &ThemeFills::default(),
        group: None,
    };
    let back =
        crate::read::story::drawing::read_look(Some(&sppr), None, &fallback, geometry, picture);
    same(shape, &back, size)
}

/// How far apart two points of a geometry may lie at its drawn size, in points, and still be one: well past the rounding
/// of a point to whole EMUs (1/25,400 of a point either way) and well under anything that shows.
const NEAR: f32 = 1e-3;

/// Whether `back` is `shape`, the points of their geometries [`NEAR`] each other at the drawn `size`.
fn same(shape: &Shape, back: &Shape, size: [f32; 2]) -> bool {
    let Shape {
        geometry,
        fills,
        stroke,
        corners,
        effects,
    } = shape;
    *fills == back.fills
        && *stroke == back.stroke
        && *corners == back.corners
        && *effects == back.effects
        && match (geometry, &back.geometry) {
            (Geometry::Lines(a), Geometry::Lines(b)) => same_lines(a, b, size),
            (Geometry::Network(a), Geometry::Network(b)) => {
                a.source == b.source && same_network(a, b, size)
            }
            (a, b) => a == b,
        }
}

/// How a space of `own` size stretches over the drawn `size` on each axis; a side of 0 takes the drawn one.
fn stretch(own: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|i| if own[i] > 0.0 { size[i] / own[i] } else { 1.0 })
}

/// Whether `a` stretched by `ka` and `b` stretched by `kb` lie [`NEAR`] each other.
fn near(a: [f32; 2], ka: [f32; 2], b: [f32; 2], kb: [f32; 2]) -> bool {
    (0..2).all(|i| (a[i] * ka[i] - b[i] * kb[i]).abs() <= NEAR)
}

fn same_lines(a: &Lines, b: &Lines, size: [f32; 2]) -> bool {
    let (ka, kb) = (stretch(a.size, size), stretch(b.size, size));
    a.ink == b.ink
        && a.paths.len() == b.paths.len()
        && a.paths.iter().zip(&b.paths).all(|(p, q)| {
            p.closed == q.closed
                && p.pts.len() == q.pts.len()
                && p.pts.iter().zip(&q.pts).all(|(x, y)| near(*x, ka, *y, kb))
        })
}

/// Whether `a` and `b` have the same vertices, segments and regions, their points and handles [`NEAR`] each other at the
/// drawn `size`.
fn same_network(a: &Network, b: &Network, size: [f32; 2]) -> bool {
    let (ka, kb) = (stretch(a.size, size), stretch(b.size, size));
    a.rule == b.rule
        && a.regions == b.regions
        && a.vertices.len() == b.vertices.len()
        && a.segments.len() == b.segments.len()
        && a.vertices
            .iter()
            .zip(&b.vertices)
            .all(|(v, u)| v.kind == u.kind && v.corner == u.corner && near(v.at, ka, u.at, kb))
        && a.segments.iter().zip(&b.segments).all(|(s, t)| {
            (s.a, s.b, s.bare) == (t.a, t.b, t.bare)
                && near(s.ta, ka, t.ta, kb)
                && near(s.tb, ka, t.tb, kb)
        })
}

/// The `a:custGeom` element `source` holds, when it is one such element made only of the parts custom geometry has and
/// reading it at the drawn `size` gives the vertices, segments and regions of `n` there: what may be written in place of
/// `n`'s outline.
pub(crate) fn source_back(source: &str, n: &Network, size: [f32; 2]) -> Option<El> {
    let a = NAMESPACES.iter().find(|(p, _)| *p == "a")?.1;
    let root =
        crate::xml::parse(format!(r#"<a:source xmlns:a="{a}">{source}</a:source>"#).as_bytes())
            .ok()?;
    let mut kids = root.kids.into_iter().filter(|k| match k {
        Node::El(_) => true,
        Node::Text(t) => !t.trim().is_empty(),
    });
    let (Some(Node::El(geom)), None) = (kids.next(), kids.next()) else {
        return None;
    };
    if !known(&geom, "") {
        return None;
    }
    let back = crate::read::freeform::cust_geom_network(&geom, size[0], size[1])?;
    same_network(n, &back, size).then_some(geom)
}

/// The parts of custom geometry (ECMA-376 Part 1 §20.1.9.8, `CT_CustomGeometry2D`): each element, the elements it may sit
/// in (none for the root) and its attributes.
const CUST_GEOM: &[(&str, &[&str], &[&str])] = &[
    ("a:custGeom", &[], &[]),
    ("a:avLst", &["a:custGeom"], &[]),
    ("a:gdLst", &["a:custGeom"], &[]),
    ("a:gd", &["a:avLst", "a:gdLst"], &["name", "fmla"]),
    ("a:ahLst", &["a:custGeom"], &[]),
    (
        "a:ahXY",
        &["a:ahLst"],
        &["gdRefX", "minX", "maxX", "gdRefY", "minY", "maxY"],
    ),
    (
        "a:ahPolar",
        &["a:ahLst"],
        &["gdRefR", "minR", "maxR", "gdRefAng", "minAng", "maxAng"],
    ),
    ("a:pos", &["a:ahXY", "a:ahPolar", "a:cxn"], &["x", "y"]),
    ("a:cxnLst", &["a:custGeom"], &[]),
    ("a:cxn", &["a:cxnLst"], &["ang"]),
    ("a:rect", &["a:custGeom"], &["l", "t", "r", "b"]),
    ("a:pathLst", &["a:custGeom"], &[]),
    (
        "a:path",
        &["a:pathLst"],
        &["w", "h", "fill", "stroke", "extrusionOk"],
    ),
    ("a:moveTo", &["a:path"], &[]),
    ("a:lnTo", &["a:path"], &[]),
    ("a:arcTo", &["a:path"], &["wR", "hR", "stAng", "swAng"]),
    ("a:quadBezTo", &["a:path"], &[]),
    ("a:cubicBezTo", &["a:path"], &[]),
    ("a:close", &["a:path"], &[]),
    (
        "a:pt",
        &["a:moveTo", "a:lnTo", "a:quadBezTo", "a:cubicBezTo"],
        &["x", "y"],
    ),
];

/// Longest attribute value a kept `a:custGeom` may hold.
const MAX_GEOM_VALUE: usize = 256;

/// Whether `el`, inside `parent` ("" for the root), and everything in it are parts of [`CUST_GEOM`] where it allows them,
/// with its attributes and values made of the characters numbers, guide names and formulas use.
// ponytail: a value's characters are checked and not its grammar; a formula Word refuses needs the guide grammar here.
fn known(el: &El, parent: &str) -> bool {
    let Some((_, parents, attrs)) = CUST_GEOM.iter().find(|(name, ..)| *name == el.name) else {
        return false;
    };
    let plain = |v: &str| {
        v.len() <= MAX_GEOM_VALUE
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" -_.+*/?:".contains(&b))
    };
    let mut seen = HashSet::new();
    parents.is_empty() == parent.is_empty()
        && (parent.is_empty() || parents.contains(&parent))
        && el
            .attrs
            .iter()
            .all(|(k, v)| attrs.contains(&k.as_str()) && seen.insert(k) && plain(v))
        && el.kids.iter().all(|k| match k {
            Node::El(c) => known(c, &el.name),
            Node::Text(t) => t.trim().is_empty(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_theme_name_colours_fonts_and_fills() {
        let xml = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Probe"><a:themeElements>
<a:clrScheme name="P"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
<a:accent1><a:srgbClr val="4472C4"/></a:accent1></a:clrScheme>
<a:fontScheme name="P"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/>
<a:font script="Jpan" typeface="Yu Gothic"/></a:majorFont><a:minorFont><a:latin typeface="Arial"/></a:minorFont></a:fontScheme>
<a:fmtScheme name="P"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst></a:fmtScheme>
</a:themeElements></a:theme>"#;
        let theme = theme_of(&crate::xml::parse(xml).unwrap());
        assert_eq!(theme.name.as_deref(), Some("Probe"));
        let el = theme.elements.unwrap();
        let colors = el.colors.unwrap();
        assert_eq!(colors[0].map(|c| (c.0, c.1, c.2)), Some((0, 0, 0)));
        assert_eq!(colors[1].map(|c| (c.0, c.1, c.2)), Some((255, 255, 255)));
        assert_eq!(colors[4].map(|c| (c.0, c.1, c.2)), Some((0x44, 0x72, 0xc4)));
        assert_eq!(colors.iter().filter(|c| c.is_none()).count(), 9);
        let fonts = el.fonts.unwrap();
        assert_eq!(fonts.major.latin.as_deref(), Some("Arial"));
        assert_eq!(fonts.major.ea, "");
        assert_eq!(
            fonts.major.scripts,
            vec![("Jpan".to_string(), "Yu Gothic".to_string())]
        );
        assert_eq!(fonts.minor.latin.as_deref(), Some("Arial"));
        assert_eq!(fonts.minor.cs, "");
        assert_eq!(el.fills.fill.len(), 1);
        assert_eq!(el.fills.bg.len(), 0);
    }

    #[test]
    fn a_theme_without_theme_elements_has_no_name_and_no_elements() {
        let theme = theme_of(
            &crate::xml::parse(
                br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
            )
            .unwrap(),
        );
        assert_eq!(theme.name, None);
        assert!(theme.elements.is_none());
    }
}
