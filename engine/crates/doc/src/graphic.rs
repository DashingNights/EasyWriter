//! Charts, SmartArt diagrams and native ink. A Super chart ([`Graphic::chart`]) is drawn by layout from its model; a SmartArt
//! diagram EasyWriter can edit keeps its model ([`crate::smart_art::SmartArtSpec`]) beside the items it is drawn with; the rest,
//! a Word chart among them, are kept as neutral items ready to draw and shown, not edited.

use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::para::ShapeKind;
use crate::props::Rgb;
use crate::tagged::{reread, variant};

/// A chart, SmartArt diagram or native ink preview: a Super chart's model, or items ready to draw (with, for a SmartArt graphic
/// EasyWriter can edit, its model).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "crate::chart::stored::StoredGraphic")]
pub struct Graphic {
    pub kind: GraphicKind,
    /// What to draw, in points from the object's top-left corner.
    #[serde(default)]
    pub items: Vec<GraphicItem>,
    /// The size (points) the items were built for. Drawn scaled to the object's rectangle when
    /// that differs (layout shrinks oversized inline objects); 0 means the rectangle's own size.
    #[serde(default)]
    pub w: f32,
    #[serde(default)]
    pub h: f32,
    /// Where the graphic was read from, so saving writes the original drawing itself back (not
    /// only these items). `None` for graphics made some other way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<std::sync::Arc<Embedded>>,
    /// A SmartArt graphic EasyWriter can edit (one it made, or one read back exactly as it wrote
    /// it): saving writes the diagram parts from it, and the items are drawn from it. See
    /// [`crate::smart_art`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_art: Option<std::sync::Arc<crate::smart_art::SmartArtSpec>>,
    /// A Super chart, with its own table: layout draws it from the model, and a .docx export writes it as a picture. A graphic
    /// with one holds no items and no source. See [`crate::chart`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<std::sync::Arc<crate::chart::Chart>>,
}

/// What chart a graphic is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChartOf<'a> {
    /// A Super chart, which the chart commands edit.
    Super(&'a crate::chart::Chart),
    /// A chart read from a file, kept as it was read, with where it was read from.
    Word(Option<&'a Embedded>),
    /// Not a chart: a diagram or ink.
    No,
}

impl Graphic {
    /// A Super chart's graphic.
    #[must_use]
    pub fn of_chart(chart: crate::chart::Chart) -> Graphic {
        Graphic::of_shared(std::sync::Arc::new(chart), 0.0, 0.0)
    }

    /// A Super chart's graphic that shares the model `chart`, at `w` by `h` points.
    #[must_use]
    pub fn of_shared(chart: std::sync::Arc<crate::chart::Chart>, w: f32, h: f32) -> Graphic {
        Graphic {
            kind: GraphicKind::Chart,
            items: Vec::new(),
            w,
            h,
            source: None,
            smart_art: None,
            chart: Some(chart),
        }
    }

    /// What chart the graphic is.
    #[must_use]
    pub fn chart_of(&self) -> ChartOf<'_> {
        match (&self.chart, self.kind) {
            (Some(chart), _) => ChartOf::Super(chart),
            (None, GraphicKind::Chart) => ChartOf::Word(self.source.as_deref()),
            (None, _) => ChartOf::No,
        }
    }
}

/// What an object read from a file needs to be written back as it was: its own markup in the
/// source format and the package parts that markup refers to. Never edited; EasyWriter only moves
/// and resizes the object around it. The parts themselves (bytes, content type and their own
/// relationships) are kept in [`crate::Document::passthrough`] under their part names.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Embedded {
    /// The object's markup as a standalone XML element with its namespace declarations (DOCX:
    /// the `a:graphic` of a chart, SmartArt diagram or native ink, an ink `mc:AlternateContent`,
    /// the `w:object` of an OLE object, or the `w:pict` of a signature line).
    pub xml: String,
    /// The relationships it uses, by the ids in `xml` (or in its parts, for a SmartArt drawing).
    pub refs: Vec<EmbeddedRef>,
}

/// One relationship an [`Embedded`] object uses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EmbeddedRef {
    /// The relationship id the markup uses.
    pub id: String,
    /// Relationship type (a URI).
    pub kind: String,
    /// The part name (a `Document::passthrough` key), the URL of an external target, or a place in the document as the file
    /// wrote it (`#Intro`), which is not external.
    pub target: String,
    pub external: bool,
}

impl EmbeddedRef {
    /// A relationship to a place in the document, not to a part: no part name starts with `#`.
    #[must_use]
    pub fn is_place(&self) -> bool {
        !self.external && self.target.starts_with('#')
    }

    /// A relationship to a part, kept in [`crate::Document::passthrough`] under its name.
    #[must_use]
    pub fn is_part(&self) -> bool {
        !self.external && !self.is_place()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphicKind {
    #[default]
    Chart,
    Diagram,
    /// Word's native InkML, kept opaque; displayed as its fallback picture when available.
    Ink,
}

impl GraphicKind {
    /// What the graphic is, in words: the alt text of one that has none of its own.
    pub fn noun(self) -> &'static str {
        match self {
            GraphicKind::Chart => "chart",
            GraphicKind::Diagram => "diagram",
            GraphicKind::Ink => "ink",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GraphicItem {
    /// A preset shape filling `rect` ([x, y, w, h]).
    Shape {
        rect: [f32; 4],
        kind: ShapeKind,
        fill: Option<Rgb>,
        stroke: Option<Rgb>,
        #[serde(default)]
        stroke_width: f32,
    },
    /// A path: polygons, pie slices, line series.
    Path {
        segs: Vec<PathSeg>,
        fill: Option<Rgb>,
        stroke: Option<Rgb>,
        #[serde(default)]
        stroke_width: f32,
    },
    /// One line of text in `rect`, aligned horizontally by `align`, centred vertically.
    Text {
        rect: [f32; 4],
        text: String,
        size: f32,
        color: Rgb,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        font: Option<String>,
    },
    /// A picture (`Document::media` key) stretched into `rect`. `crop`: the fractions of the picture cut off each side, [left,
    /// top, right, bottom], as an inline picture's crop; `recolor`: drawn in two tones or grey.
    Image {
        rect: [f32; 4],
        media: String,
        #[serde(default, skip_serializing_if = "no_crop")]
        crop: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recolor: Option<crate::adjust::Recolor>,
    },
}

fn no_crop(c: &[f32; 4]) -> bool {
    c.iter().all(|v| *v == 0.0)
}

/// The variants' `type` values, in the order an unknown one is reported.
const TYPES: &[&str] = &["shape", "path", "text", "image"];

/// Read like [`Block`](crate::Block) (engine-size-3): `type` first, then the variant's fields straight from the rest of the map.
impl<'de> Deserialize<'de> for GraphicItem {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        crate::tagged::read(d, ItemVisitor)
    }
}

struct ItemVisitor;

impl<'de> Visitor<'de> for ItemVisitor {
    type Value = GraphicItem;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a graphic item")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<GraphicItem, M::Error> {
        let first = map
            .next_key::<String>()?
            .ok_or_else(|| de::Error::missing_field("type"))?;
        if first != "type" {
            return reread(first, map, "type");
        }
        let ty = map.next_value::<String>()?;
        match ty.as_str() {
            "shape" => Ok(variant!(map, GraphicItem::Shape {
                "rect": rect,
                "kind": kind,
                "fill": fill,
                "stroke": stroke,
                "stroke_width": stroke_width = 0.0,
            })),
            "path" => Ok(variant!(map, GraphicItem::Path {
                "segs": segs,
                "fill": fill,
                "stroke": stroke,
                "stroke_width": stroke_width = 0.0,
            })),
            "text" => Ok(variant!(map, GraphicItem::Text {
                "rect": rect,
                "text": text,
                "size": size,
                "color": color,
                "bold": bold = false,
                "align": align = TextAlign::default(),
                "font": font,
            })),
            "image" => Ok(variant!(map, GraphicItem::Image {
                "rect": rect,
                "media": media,
                "crop": crop = [0.0; 4],
                "recolor": recolor,
            })),
            other => Err(de::Error::unknown_variant(other, TYPES)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PathSeg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Chart, Grouping, Kind};

    #[test]
    fn a_graphic_says_what_chart_it_is() {
        let chart = Chart::sample(Kind::Column(Grouping::Standard));
        let made = Graphic::of_chart(chart.clone());
        assert_eq!(made.chart_of(), ChartOf::Super(&chart));
        assert!(made.items.is_empty() && made.w == 0.0 && made.source.is_none());

        let source = Embedded {
            xml: "<a:graphic/>".to_string(),
            refs: Vec::new(),
        };
        let word = Graphic {
            source: Some(std::sync::Arc::new(source.clone())),
            ..Graphic::default()
        };
        assert_eq!(word.chart_of(), ChartOf::Word(Some(&source)));
        assert_eq!(Graphic::default().chart_of(), ChartOf::Word(None));

        for kind in [GraphicKind::Ink, GraphicKind::Diagram] {
            let other = Graphic {
                kind,
                ..Graphic::default()
            };
            assert_eq!(other.chart_of(), ChartOf::No, "{kind:?}");
        }
    }

    #[test]
    fn a_shared_charts_graphic_holds_the_model_it_was_given_and_the_size() {
        let chart = std::sync::Arc::new(Chart::sample(Kind::Pie));
        let shared = Graphic::of_shared(chart.clone(), 480.0, 270.0);
        assert!(
            shared
                .chart
                .as_ref()
                .is_some_and(|c| std::sync::Arc::ptr_eq(c, &chart)),
            "the model is shared"
        );
        assert_eq!((shared.w, shared.h), (480.0, 270.0));
        let made = Graphic::of_chart(Chart::sample(Kind::Pie));
        assert_eq!((made.w, made.h), (0.0, 0.0));
    }

    #[test]
    fn a_picture_item_without_crop_or_recolour_saves_as_before() {
        let plain = GraphicItem::Image {
            rect: [1.0, 2.0, 3.0, 4.0],
            media: "a.png".into(),
            crop: [0.0; 4],
            recolor: None,
        };
        let text = serde_json::to_string(&plain).expect("an item saves");
        assert_eq!(
            text, r#"{"type":"image","rect":[1.0,2.0,3.0,4.0],"media":"a.png"}"#,
            "only type, rect and media are written"
        );
        assert_eq!(
            serde_json::from_str::<GraphicItem>(&text).expect("it reads"),
            plain,
            "and it reads back the same"
        );
        let cropped = GraphicItem::Image {
            rect: [0.0, 0.0, 100.0, 100.0],
            media: "a.png".into(),
            crop: [0.25, 0.0, 0.25, 0.0],
            recolor: Some(crate::adjust::Recolor::Duotone(
                Rgb(0x10, 0x20, 0x30),
                Rgb(0xe0, 0xe8, 0xf0),
            )),
        };
        let text = serde_json::to_string(&cropped).expect("an item saves");
        assert_eq!(
            serde_json::from_str::<GraphicItem>(&text).expect("it reads"),
            cropped,
            "a crop and a duotone read back: {text}"
        );
    }
}
