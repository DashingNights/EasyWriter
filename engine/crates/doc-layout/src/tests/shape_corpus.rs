//! Every shape a document stores, drawn and held to the display list recorded before `ew_scene::shape::draws` took over
//! the drawing. An entry's tags are the drawing changes it may show (docs/plans/shapes/design.md, "Drawing (ew-scene)").
//! Record the golden on a Linux box with `print_the_shape_corpus` (ignored, `--nocapture`), the lines after
//! `ew_scene::shape::golden::MARK`. After the corpus, each drawing change on a shape of its own.

use ew_doc::props::ThemeScope;
use std::sync::Arc;

use ew_doc::Document;
use ew_doc::connector::LineCap;
use ew_doc::effects::{Glow, Shadow, ShapeEffects};
use ew_doc::fill::{Fill, Gradient, GradientKind, PatternFill};
use ew_doc::freeform::{EditNode, EditPath, FreePath, Freeform, InkTool, NodeKind};
use ew_doc::line_dash::LineDash;
use ew_doc::para::{Float, GroupChild, InlineObject, ShapeKind};
use ew_doc::props::Rgb;
use ew_doc::shape::{Legacy, LegacyExtra};
use ew_doc::wordart::GradStop;
use ew_geom::Rect;
use ew_scene::shape::golden::{self, Entry};

use crate::display::{DisplayOptions, Draw, object_display, page_display};
use crate::{LayoutCache, LayoutOptions, Page, layout};

const GOLDEN: &str = include_str!("../../tests/golden/shape_corpus.txt");

/// ew-shape's figure sizes: square, wide and tall.
const SIZES: [(f32, f32); 3] = [(100.0, 100.0), (300.0, 80.0), (60.0, 240.0)];
const AT: (f32, f32) = (72.0, 90.0);
const FILL: Rgb = Rgb(0x44, 0x72, 0xc4);
const LINE: Rgb = Rgb(0x1f, 0x38, 0x64);

const KINDS: [ShapeKind; 19] = [
    ShapeKind::Rectangle,
    ShapeKind::RoundedRectangle,
    ShapeKind::Ellipse,
    ShapeKind::FlowchartOr,
    ShapeKind::Triangle,
    ShapeKind::RightTriangle,
    ShapeKind::Diamond,
    ShapeKind::Line,
    ShapeKind::Arrow,
    ShapeKind::ArrowLeft,
    ShapeKind::ArrowUp,
    ShapeKind::ArrowDown,
    ShapeKind::Star,
    ShapeKind::Heart,
    ShapeKind::TextBox,
    ShapeKind::Freeform,
    ShapeKind::StraightConnector,
    ShapeKind::ElbowConnector,
    ShapeKind::CurvedConnector,
];

/// The presets a document draws from their definitions (`drawn_by_kind` is false with no adjust values).
const PRESETS: &[&str] = &[
    "accentBorderCallout1",
    "accentBorderCallout2",
    "accentBorderCallout3",
    "accentCallout1",
    "accentCallout2",
    "accentCallout3",
    "actionButtonBackPrevious",
    "actionButtonBeginning",
    "actionButtonBlank",
    "actionButtonDocument",
    "actionButtonEnd",
    "actionButtonForwardNext",
    "actionButtonHelp",
    "actionButtonHome",
    "actionButtonInformation",
    "actionButtonMovie",
    "actionButtonReturn",
    "actionButtonSound",
    "arc",
    "bentArrow",
    "bentUpArrow",
    "bevel",
    "blockArc",
    "borderCallout1",
    "borderCallout2",
    "borderCallout3",
    "bracePair",
    "bracketPair",
    "callout1",
    "callout2",
    "callout3",
    "can",
    "chartPlus",
    "chartStar",
    "chartX",
    "chevron",
    "chord",
    "circularArrow",
    "cloud",
    "cloudCallout",
    "corner",
    "cornerTabs",
    "cube",
    "curvedDownArrow",
    "curvedLeftArrow",
    "curvedRightArrow",
    "curvedUpArrow",
    "decagon",
    "diagStripe",
    "dodecagon",
    "donut",
    "doubleWave",
    "downArrowCallout",
    "ellipseRibbon",
    "ellipseRibbon2",
    "flowChartAlternateProcess",
    "flowChartCollate",
    "flowChartConnector",
    "flowChartDecision",
    "flowChartDelay",
    "flowChartDisplay",
    "flowChartDocument",
    "flowChartExtract",
    "flowChartInputOutput",
    "flowChartInternalStorage",
    "flowChartMagneticDisk",
    "flowChartMagneticDrum",
    "flowChartMagneticTape",
    "flowChartManualInput",
    "flowChartManualOperation",
    "flowChartMerge",
    "flowChartMultidocument",
    "flowChartOfflineStorage",
    "flowChartOffpageConnector",
    "flowChartOnlineStorage",
    "flowChartPredefinedProcess",
    "flowChartPreparation",
    "flowChartProcess",
    "flowChartPunchedCard",
    "flowChartPunchedTape",
    "flowChartSort",
    "flowChartSummingJunction",
    "flowChartTerminator",
    "foldedCorner",
    "frame",
    "funnel",
    "gear6",
    "gear9",
    "halfFrame",
    "heptagon",
    "hexagon",
    "homePlate",
    "horizontalScroll",
    "irregularSeal1",
    "irregularSeal2",
    "leftArrowCallout",
    "leftBrace",
    "leftBracket",
    "leftCircularArrow",
    "leftRightArrow",
    "leftRightArrowCallout",
    "leftRightCircularArrow",
    "leftRightRibbon",
    "leftRightUpArrow",
    "leftUpArrow",
    "lightningBolt",
    "mathDivide",
    "mathEqual",
    "mathMinus",
    "mathMultiply",
    "mathNotEqual",
    "mathPlus",
    "moon",
    "nonIsoscelesTrapezoid",
    "noSmoking",
    "notchedRightArrow",
    "octagon",
    "parallelogram",
    "pentagon",
    "pie",
    "pieWedge",
    "plaque",
    "plaqueTabs",
    "plus",
    "quadArrow",
    "quadArrowCallout",
    "ribbon",
    "ribbon2",
    "rightArrowCallout",
    "rightBrace",
    "rightBracket",
    "round1Rect",
    "round2DiagRect",
    "round2SameRect",
    "smileyFace",
    "snip1Rect",
    "snip2DiagRect",
    "snip2SameRect",
    "snipRoundRect",
    "squareTabs",
    "star10",
    "star12",
    "star16",
    "star24",
    "star32",
    "star4",
    "star6",
    "star7",
    "star8",
    "stripedRightArrow",
    "sun",
    "swooshArrow",
    "teardrop",
    "trapezoid",
    "upArrowCallout",
    "upDownArrow",
    "upDownArrowCallout",
    "uturnArrow",
    "verticalScroll",
    "wave",
    "wedgeEllipseCallout",
    "wedgeRectCallout",
    "wedgeRoundRectCallout",
];

/// A shape's old fields, as a document object holds them.
#[derive(Clone)]
struct Look {
    kind: ShapeKind,
    w: f32,
    h: f32,
    fill: Option<Fill>,
    stroke: Option<Rgb>,
    stroke_width: f32,
    freeform: Option<Freeform>,
    effects: ShapeEffects,
    extra: LegacyExtra,
}

impl Look {
    fn new(kind: ShapeKind, (w, h): (f32, f32)) -> Look {
        Look {
            kind,
            w,
            h,
            fill: Some(Fill::solid(FILL)),
            stroke: Some(LINE),
            stroke_width: 2.0,
            freeform: None,
            effects: ShapeEffects::default(),
            extra: LegacyExtra::default(),
        }
    }

    fn object(&self) -> InlineObject {
        Legacy {
            kind: self.kind,
            fill: self.fill.clone(),
            stroke: self.stroke,
            stroke_width: self.stroke_width,
            freeform: self.freeform.clone(),
            effects: self.effects,
            extra: self.extra.clone(),
            ..Default::default()
        }
        .into_object(self.w, self.h, Float::default(), None)
    }
}

/// `o` drawn alone at the corpus's place, at its own size.
fn drawn(o: &InlineObject) -> Vec<Draw> {
    let (w, h) = match o {
        InlineObject::Shape { w, h, .. } | InlineObject::Group { w, h, .. } => (*w, *h),
        _ => (0.0, 0.0),
    };
    object_display(
        &Document::new(),
        &Page::default(),
        o,
        Rect::new(AT.0, AT.1, w, h),
        None,
        &DisplayOptions::default(),
    )
}

fn entry(name: String, look: &Look) -> Entry {
    Entry {
        name,
        items: drawn(&look.object()),
        tags: Vec::new(),
    }
}

fn shadow() -> ShapeEffects {
    ShapeEffects {
        shadow: Some(Shadow::default()),
        ..ShapeEffects::default()
    }
}

fn gradient(stops: &[Rgb]) -> Fill {
    let last = stops.len().saturating_sub(1).max(1) as f32;
    Fill::Gradient(Arc::new(Gradient {
        stops: stops
            .iter()
            .enumerate()
            .map(|(i, c)| GradStop {
                pos: 100.0 * i as f32 / last,
                color: (*c).into(),
                transparency: 0.0,
            })
            .collect(),
        kind: GradientKind::Linear {
            angle: 0.0,
            scaled: false,
        },
        tile: None,
        rot_with_shape: false,
        flip: Default::default(),
    }))
}

/// Each kind at each size, filled and outlined, unfilled, unoutlined, dashed, with both heads, and with each effect.
fn kinds(out: &mut Vec<Entry>) {
    for kind in KINDS {
        for size in SIZES {
            let base = Look::new(kind, size);
            let name = |v: &str| format!("kind {kind:?} {}x{} {v}", size.0, size.1);
            let mut dashed = base.clone();
            dashed.extra.dash = LineDash::Dash;
            let mut heads = Look {
                fill: None,
                ..base.clone()
            };
            (heads.extra.arrow_start, heads.extra.arrow_end) = (true, true);
            let glow = ShapeEffects {
                glow: Some(Glow {
                    color: (Rgb(0xff, 0xc0, 0x00)).into(),
                    size: 6.0,
                    transparency: 40.0,
                }),
                ..ShapeEffects::default()
            };
            let soft = ShapeEffects {
                soft_edge: Some(5.0),
                ..ShapeEffects::default()
            };
            let with_effects = |effects: ShapeEffects| Look {
                effects,
                ..base.clone()
            };
            let variants: Vec<(&str, Look)> = vec![
                ("filled outlined", base.clone()),
                (
                    "outlined",
                    Look {
                        fill: None,
                        ..base.clone()
                    },
                ),
                (
                    "filled",
                    Look {
                        stroke: None,
                        ..base.clone()
                    },
                ),
                ("dashed", dashed),
                ("heads", heads),
                ("shadow", with_effects(shadow())),
                ("glow", with_effects(glow)),
                ("soft edge", with_effects(soft)),
            ];
            for (v, look) in variants {
                out.push(entry(name(v), &look));
            }
        }
    }
    for size in SIZES {
        let mut corner = Look::new(ShapeKind::RoundedRectangle, size);
        corner.extra.corner = Some(5_000);
        out.push(entry(
            format!("kind RoundedRectangle {}x{} own corner", size.0, size.1),
            &corner,
        ));
        for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse] {
            let fill = Look {
                fill: Some(gradient(&[FILL, Rgb(0xff, 0xff, 0xff)])),
                ..Look::new(kind, size)
            };
            out.push(entry(
                format!("kind {kind:?} {}x{} gradient fill", size.0, size.1),
                &fill,
            ));
        }
    }
}

/// A preset as the docx reader stores it: its nearest kind, its name in `extra.preset` and its outline made at `size`.
fn preset(name: &str, adjust: &[(String, i64)], made: (f32, f32), size: (f32, f32)) -> Look {
    let mut look = Look::new(ew_doc::shape::preset_kind(name), size);
    look.freeform = ew_docx::drawingml::preset_freeform(name, adjust, made.0, made.1);
    look.extra.preset = Some((name.to_string(), adjust.to_vec()));
    look
}

/// Each preset drawn from its definition at each size, filled and outlined.
fn presets(out: &mut Vec<Entry>) {
    for name in PRESETS {
        for size in SIZES {
            let look = preset(name, &[], size, size);
            out.push(entry(format!("preset {name} {}x{}", size.0, size.1), &look));
        }
    }
}

/// A zigzag of five points across a 100 by 100 freeform, closed or open.
fn zigzag(closed: bool) -> Freeform {
    Freeform {
        w: 100.0,
        h: 100.0,
        paths: vec![FreePath {
            pts: vec![
                [0.0, 100.0],
                [25.0, 0.0],
                [50.0, 80.0],
                [75.0, 10.0],
                [100.0, 60.0],
            ],
            closed,
        }],
        ..Freeform::default()
    }
}

/// Freeforms open, closed, filled and ink, with and without heads, dashes and a line's alpha.
fn freeforms(out: &mut Vec<Entry>) {
    let free = |closed: bool, filled: bool| Look {
        freeform: Some(zigzag(closed)),
        fill: filled.then(|| Fill::solid(FILL)),
        ..Look::new(ShapeKind::Freeform, (100.0, 100.0))
    };
    let ink = |tool: InkTool, alpha: f32| {
        let mut f = zigzag(false);
        (f.ink, f.alpha) = (Some(tool), alpha);
        let mut look = Look {
            freeform: Some(f),
            fill: None,
            ..Look::new(ShapeKind::Freeform, (100.0, 100.0))
        };
        look.extra.cap = LineCap::Round;
        look
    };
    let with = |mut look: Look, edit: &dyn Fn(&mut Look)| {
        edit(&mut look);
        look
    };
    let cases: Vec<(&str, Look)> = vec![
        ("open", free(false, false)),
        (
            "open end head",
            with(free(false, false), &|l| l.extra.arrow_end = true),
        ),
        (
            "open both heads",
            with(free(false, false), &|l| {
                (l.extra.arrow_start, l.extra.arrow_end) = (true, true)
            }),
        ),
        (
            "open dashed",
            with(free(false, false), &|l| l.extra.dash = LineDash::Dash),
        ),
        (
            "open round",
            with(free(false, false), &|l| l.extra.cap = LineCap::Round),
        ),
        ("open in a filled shape", free(false, true)),
        ("closed", free(true, false)),
        ("closed filled", free(true, true)),
        (
            "closed filled dashed",
            with(free(true, true), &|l| l.extra.dash = LineDash::Dash),
        ),
        (
            "closed filled line alpha",
            with(free(true, true), &|l| {
                if let Some(f) = &mut l.freeform {
                    f.alpha = 0.5;
                }
            }),
        ),
        (
            "two closed filled",
            with(free(true, true), &|l| {
                if let Some(f) = &mut l.freeform {
                    let mut second = f.paths[0].clone();
                    for p in &mut second.pts {
                        p[1] = 100.0 - p[1];
                    }
                    f.paths.push(second);
                }
            }),
        ),
        ("ink pen", ink(InkTool::Pen, 1.0)),
        ("ink highlighter", ink(InkTool::Highlighter, 0.5)),
        (
            "ink dashed",
            with(ink(InkTool::Pen, 1.0), &|l| l.extra.dash = LineDash::Dash),
        ),
        (
            "ink end head",
            with(ink(InkTool::Pen, 1.0), &|l| l.extra.arrow_end = true),
        ),
        (
            "ink both heads",
            with(ink(InkTool::Pen, 1.0), &|l| {
                (l.extra.arrow_start, l.extra.arrow_end) = (true, true)
            }),
        ),
        ("edited with a curve", curved()),
    ];
    for (name, look) in cases {
        out.push(entry(format!("freeform {name}"), &look));
    }
}

/// A closed freeform whose Edit Points paths hold a curve and still flatten to its points: a network.
fn curved() -> Look {
    let node = |at: [f32; 2], c_out: Option<[f32; 2]>, c_in: Option<[f32; 2]>| EditNode {
        at,
        c_in,
        c_out,
        kind: NodeKind::Smooth,
    };
    let edit = EditPath {
        closed: true,
        nodes: vec![
            node([0.0, 100.0], Some([0.0, 30.0]), None),
            node([100.0, 0.0], None, Some([70.0, 0.0])),
            node([100.0, 100.0], None, None),
        ],
    };
    let mut look = Look::new(ShapeKind::Freeform, (100.0, 100.0));
    look.freeform = Some(Freeform {
        w: 100.0,
        h: 100.0,
        paths: vec![edit.flatten()],
        ..Freeform::default()
    });
    look.extra.edit_paths = vec![edit];
    look
}

/// The design's named fixtures, and the cases of the changes no other entry shows.
fn fixtures(out: &mut Vec<Entry>) {
    let mut graded = Look::new(ShapeKind::Rectangle, (200.0, 100.0));
    let line = gradient(&[LINE, LINE, Rgb(0xff, 0, 0)]);
    graded.stroke = Some(line.main_color().resolved(ThemeScope::OFFICE));
    graded.extra.outline_fill = Some(line.clone());
    graded.effects = shadow();
    out.push(entry("rect gradient line outer shadow".into(), &graded));
    let mut graded_line = Look::new(ShapeKind::Line, (200.0, 100.0));
    graded_line.stroke = Some(line.main_color().resolved(ThemeScope::OFFICE));
    graded_line.extra.outline_fill = Some(line);
    (graded_line.extra.arrow_start, graded_line.extra.arrow_end) = (true, true);
    out.push(entry("line gradient line both heads".into(), &graded_line));
    let pattern = |fg: Rgb| {
        let mut look = Look::new(ShapeKind::Rectangle, (200.0, 100.0));
        look.extra.outline_fill = Some(Fill::Pattern(PatternFill {
            preset: "pct50".into(),
            fg: fg.into(),
            bg: (Rgb(0xff, 0xff, 0xff)).into(),
        }));
        look.stroke_width = 6.0;
        look
    };
    out.push(entry("rect patterned line".into(), &pattern(LINE)));
    out.push(entry(
        "rect patterned line stale".into(),
        &pattern(Rgb(0xff, 0, 0)),
    ));
    let mut octagon = preset("octagon", &[], (200.0, 200.0), (200.0, 200.0));
    if let Some(f) = &mut octagon.freeform {
        f.alpha = 0.5;
    }
    out.push(entry("preset octagon line alpha".into(), &octagon));
    let adjust = vec![("adj1".to_string(), 50_000), ("adj2".to_string(), 50_000)];
    out.push(entry(
        "preset rightArrow resized".into(),
        &preset("rightArrow", &adjust, (100.0, 100.0), (300.0, 80.0)),
    ));
    for ends in [(false, true), (true, true)] {
        let mut arc = preset("arc", &[], (200.0, 200.0), (200.0, 200.0));
        arc.fill = None;
        (arc.extra.arrow_start, arc.extra.arrow_end) = ends;
        out.push(entry(
            format!("preset arc heads {}", if ends.0 { "both" } else { "tail" }),
            &arc,
        ));
    }
    let member = preset("snip1Rect", &[], (100.0, 100.0), (100.0, 100.0));
    let group = InlineObject::Group {
        w: 200.0,
        h: 100.0,
        float: Float::default(),
        ch_w: 100.0,
        ch_h: 100.0,
        children: vec![GroupChild {
            x: 0.0,
            y: 0.0,
            obj: member.object(),
        }],
        canvas: None,
    };
    out.push(Entry {
        name: "inline group snip1Rect stretched twice as wide".into(),
        items: drawn(&group),
        tags: Vec::new(),
    });
    out.push(Entry {
        name: "docx floating group snip1Rect stretched twice as wide".into(),
        items: docx_draws(&anchored(GROUP)),
        tags: Vec::new(),
    });
    out.push(Entry {
        name: "docx bentConnector3 gradient line heads".into(),
        items: docx_draws(&anchored(ELBOW)),
        tags: Vec::new(),
    });
}

/// A group 200 by 100 pt over a child space of 100 by 100 holding one snip1Rect that fills it.
const GROUP: &str = r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="1270000" cy="1270000"/></a:xfrm></wpg:grpSpPr><wps:wsp><wps:cNvPr id="2" name="Snip 2"/><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="snip1Rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="1F3864"/></a:solidFill></a:ln></wps:spPr><wps:bodyPr/></wps:wsp></wpg:wgp></a:graphicData>"#;

/// An elbow connector 200 by 100 pt with a 2 pt gradient line, its first stop the line colour, and a head at each end.
const ELBOW: &str = r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvCnPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="bentConnector3"><a:avLst/></a:prstGeom><a:ln w="25400"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="1F3864"/></a:gs><a:gs pos="50000"><a:srgbClr val="1F3864"/></a:gs><a:gs pos="100000"><a:srgbClr val="FF0000"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill><a:headEnd type="triangle"/><a:tailEnd type="triangle"/></a:ln></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData>"#;

/// A Flat OPC document whose one paragraph anchors `graphic` an inch from the page's top left, in front of the text.
fn anchored(graphic: &str) -> String {
    flat_opc(&anchor(graphic, (200.0, 100.0), 1))
}

/// A paragraph anchoring `graphic`, `w` by `h` points, an inch from its page's top left, in front of the text, as drawing
/// `id`.
fn anchor(graphic: &str, (w, h): (f32, f32), id: usize) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="{id}" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>914400</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>914400</wp:posOffset></wp:positionV><wp:extent cx="{}" cy="{}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/><wp:docPr id="{id}" name="Drawing {id}"/><wp:cNvGraphicFramePr/><a:graphic>{graphic}</a:graphic></wp:anchor></w:drawing></w:r></w:p>"#,
        emu(w),
        emu(h),
    )
}

/// A Flat OPC document of the paragraphs `body`.
fn flat_opc(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage">
<pkg:part pkg:name="/_rels/.rels" pkg:contentType="application/vnd.openxmlformats-package.relationships+xml"><pkg:xmlData><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships></pkg:xmlData></pkg:part>
<pkg:part pkg:name="/word/document.xml" pkg:contentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"><pkg:xmlData><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><w:body>{body}</w:body></w:document></pkg:xmlData></pkg:part>
</pkg:package>"#
    )
}

fn emu(pt: f32) -> i64 {
    (f64::from(pt) * 12_700.0).round() as i64
}

/// A shape's `wps:wsp`: preset `prst` at `at` and `w` by `h` points in its parent's space, filled or not, with a solid
/// `line` points wide ending in `ends` (`a:headEnd` and `a:tailEnd`), and `effect` as its one effect.
fn wsp(
    prst: &str,
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    filled: bool,
    (line, ends): (f32, &str),
    effect: &str,
) -> String {
    let fill = if filled {
        r#"<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>"#
    } else {
        "<a:noFill/>"
    };
    let nv = if prst.contains("Connector") {
        "<wps:cNvCnPr/>"
    } else {
        "<wps:cNvSpPr/>"
    };
    format!(
        r#"<wps:wsp>{nv}<wps:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom>{fill}<a:ln w="{}"><a:solidFill><a:srgbClr val="1F3864"/></a:solidFill>{ends}</a:ln><a:effectLst>{effect}</a:effectLst></wps:spPr><wps:bodyPr/></wps:wsp>"#,
        emu(x),
        emu(y),
        emu(w),
        emu(h),
        emu(line),
    )
}

/// `shapes` as one shape's graphic data, or as a group `w` by `h` points over a child space `cw` by `ch`.
fn graphic(shapes: &[String], group: Option<((f32, f32), (f32, f32))>) -> String {
    match group {
        None => format!(
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">{}</a:graphicData>"#,
            shapes.concat()
        ),
        Some(((w, h), (cw, ch))) => format!(
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{}" cy="{}"/><a:chOff x="0" y="0"/><a:chExt cx="{}" cy="{}"/></a:xfrm></wpg:grpSpPr>{}</wpg:wgp></a:graphicData>"#,
            emu(w),
            emu(h),
            emu(cw),
            emu(ch),
            shapes.concat()
        ),
    }
}

/// Word's "Offset: Bottom Right" shadow as Word writes it: 4 pt blur, 3 pt at 45°, black at 40 %.
const WORD_SHADOW: &str = r#"<a:outerShdw blurRad="50800" dist="38100" dir="2700000" algn="tl" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw>"#;

/// An opaque red shadow with no blur, 20 pt to the right, clear of the shape so that what casts it can be read.
const RED_SHADOW: &str = r#"<a:outerShdw dist="254000" dir="0" algn="tl" rotWithShape="0"><a:srgbClr val="FF0000"/></a:outerShdw>"#;

/// A 6 pt glow in gold at 60 %.
const GLOW: &str =
    r#"<a:glow rad="76200"><a:srgbClr val="FFC000"><a:alpha val="60000"/></a:srgbClr></a:glow>"#;

/// A 5 pt soft edge.
const SOFT_EDGE: &str = r#"<a:softEdge rad="63500"/>"#;

const BOTH_HEADS: &str = r#"<a:headEnd type="triangle"/><a:tailEnd type="triangle"/>"#;

/// The shapes of Word's probe of Office effects on outlines that are not a native kind's path: each name, its graphic data
/// and its size in points.
fn effects_probe() -> Vec<(&'static str, String, (f32, f32))> {
    let one = |prst: &str, size, filled, line, effect| {
        graphic(&[wsp(prst, (0.0, 0.0), size, filled, line, effect)], None)
    };
    let hexagon = |effect| one("hexagon", (200.0, 100.0), true, (2.0, ""), effect);
    let elbow = |effect| {
        one(
            "bentConnector3",
            (200.0, 100.0),
            false,
            (4.0, BOTH_HEADS),
            effect,
        )
    };
    let tail = r#"<a:tailEnd type="triangle"/>"#;
    let members = [
        wsp(
            "roundRect",
            (0.0, 0.0),
            (100.0, 100.0),
            true,
            (2.0, ""),
            RED_SHADOW,
        ),
        wsp(
            "rightArrow",
            (100.0, 0.0),
            (100.0, 100.0),
            true,
            (2.0, ""),
            RED_SHADOW,
        ),
    ];
    vec![
        ("hexagon shadow", hexagon(WORD_SHADOW), (200.0, 100.0)),
        ("hexagon red shadow", hexagon(RED_SHADOW), (200.0, 100.0)),
        ("hexagon glow", hexagon(GLOW), (200.0, 100.0)),
        ("hexagon soft edge", hexagon(SOFT_EDGE), (200.0, 100.0)),
        (
            "arc tail red shadow",
            one("arc", (200.0, 200.0), false, (4.0, tail), RED_SHADOW),
            (200.0, 200.0),
        ),
        (
            "bentConnector3 heads red shadow",
            elbow(RED_SHADOW),
            (200.0, 100.0),
        ),
        ("bentConnector3 heads glow", elbow(GLOW), (200.0, 100.0)),
        (
            "bentConnector3 heads soft edge",
            elbow(SOFT_EDGE),
            (200.0, 100.0),
        ),
        (
            "group roundRect rightArrow red shadow",
            graphic(&members, Some(((400.0, 100.0), (200.0, 100.0)))),
            (400.0, 100.0),
        ),
    ]
}

/// The first page's draws of the Flat OPC document `xml`.
fn docx_draws(xml: &str) -> Vec<Draw> {
    let doc = ew_docx::read_xml(xml.as_bytes()).expect("the fixture reads");
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    page_display(&doc, &laid.pages[0], &DisplayOptions::default())
}

fn corpus() -> Vec<Entry> {
    let mut out = Vec::new();
    kinds(&mut out);
    presets(&mut out);
    freeforms(&mut out);
    fixtures(&mut out);
    out
}

#[test]
#[ignore = "records the golden"]
fn print_the_shape_corpus() {
    for e in corpus() {
        println!("{}{}", golden::MARK, golden::line(&e.name, &e.items));
    }
}

/// Word's probe of Office effects (scripts/word-ref/shapes.py, `effects-write` and `effects-read`): the document as one
/// `PROBE` line of Flat OPC, then for each shape on its own page its golden line and each native kind's figure, flattened,
/// as a `FIGURE` line of points.
///   cargo test -p ew-doc-layout --lib print_the_effects_probe -- --ignored --nocapture
#[test]
#[ignore = "prints the Word probe"]
fn print_the_effects_probe() {
    let probe = effects_probe();
    let paragraphs: Vec<String> = probe
        .iter()
        .enumerate()
        .map(|(i, (_, graphic, size))| anchor(graphic, *size, i + 1))
        .collect();
    let xml = flat_opc(&paragraphs.join(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#));
    println!("PROBE {}", xml.replace('\n', ""));
    let doc = ew_docx::read_xml(xml.as_bytes()).expect("the probe reads");
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(laid.pages.len(), probe.len(), "a page a shape");
    for ((name, ..), page) in probe.iter().zip(&laid.pages) {
        let items = page_display(&doc, page, &DisplayOptions::default());
        println!("{}{}", golden::MARK, golden::line(name, &items));
        for (kind, rect, corner) in kinds_in(&items) {
            let mut pts = Vec::new();
            kurbo::flatten(
                ew_scene::shape_path(kind, rect, corner).iter(),
                0.01,
                |el| {
                    if let Some(p) = el.end_point() {
                        pts.push(format!("{:.3},{:.3}", p.x, p.y));
                    }
                },
            );
            println!("FIGURE {name} {}", pts.join(" "));
        }
    }
}

/// The native kinds among `items`, nested ones included, with their rectangles and corners.
fn kinds_in(items: &[Draw]) -> Vec<(ShapeKind, kurbo::Rect, Option<u32>)> {
    let mut out = Vec::new();
    for d in items {
        match d {
            Draw::Shape {
                kind, rect, corner, ..
            } => out.push((
                *kind,
                kurbo::Rect::new(
                    f64::from(rect.x),
                    f64::from(rect.y),
                    f64::from(rect.right()),
                    f64::from(rect.bottom()),
                ),
                *corner,
            )),
            Draw::Group(g) => out.extend(kinds_in(&g.items)),
            Draw::Rotated { items, .. }
            | Draw::Clip { items, .. }
            | Draw::Figure { draws: items, .. } => out.extend(kinds_in(items)),
            _ => {}
        }
    }
    out
}

#[test]
fn every_shape_draws_as_recorded_or_by_a_named_change() {
    let report = golden::compare(GOLDEN, &corpus());
    for (change, names) in &report.shown {
        println!("{change:?}: {} entries: {}", names.len(), names.join("; "));
    }
    println!("shown by no entry: {:?}", report.unshown());
    assert!(report.failures.is_empty(), "{}", report.failures.join("\n"));
}

// ---- each drawing change shown on its own shape ----

/// The heads among `items`: closed paths of three points, filled, with no outline, as (tip, unit direction from the
/// middle of the base to the tip, paint).
fn heads_of(items: &[Draw]) -> Vec<((f32, f32), (f32, f32), ew_scene::Paint)> {
    use ew_doc::graphic::PathSeg;
    let head = |[t, a, b]: [(f32, f32); 3], paint: &ew_scene::Paint| {
        let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let len = (t.0 - mx).hypot(t.1 - my);
        (t, ((t.0 - mx) / len, (t.1 - my) / len), paint.clone())
    };
    let mut out = Vec::new();
    for d in items {
        match d {
            Draw::Path {
                segs,
                fill: Some(paint),
                stroke: None,
                ..
            } => {
                if let [
                    PathSeg::Move(x0, y0),
                    PathSeg::Line(x1, y1),
                    PathSeg::Line(x2, y2),
                    PathSeg::Close,
                ] = segs.as_slice()
                {
                    out.push(head([(*x0, *y0), (*x1, *y1), (*x2, *y2)], paint));
                }
            }
            Draw::Vector(v) if v.pen.is_none() => {
                use kurbo::PathEl;
                let p = |q: kurbo::Point| (q.x as f32, q.y as f32);
                if let (
                    Some(paint),
                    [
                        PathEl::MoveTo(a),
                        PathEl::LineTo(b),
                        PathEl::LineTo(c),
                        PathEl::ClosePath,
                    ],
                ) = (&v.fill, v.path.elements())
                {
                    out.push(head([p(*a), p(*b), p(*c)], paint));
                }
            }
            Draw::Group(g) => out.extend(heads_of(&g.items)),
            _ => {}
        }
    }
    out
}

/// Every point the paths among `items` pass through: their ends and their curves' end points.
fn path_points(items: &[Draw]) -> Vec<(f32, f32)> {
    use ew_doc::graphic::PathSeg;
    let mut out = Vec::new();
    for d in items {
        match d {
            Draw::Path { segs, .. } => out.extend(segs.iter().filter_map(|s| match *s {
                PathSeg::Move(x, y) | PathSeg::Line(x, y) | PathSeg::Cubic(_, _, _, _, x, y) => {
                    Some((x, y))
                }
                PathSeg::Close => None,
            })),
            Draw::Vector(v) => out.extend(
                v.path
                    .elements()
                    .iter()
                    .filter_map(|el| el.end_point())
                    .map(|p| (p.x as f32, p.y as f32)),
            ),
            Draw::Group(g) => out.extend(path_points(&g.items)),
            Draw::Rotated { items, .. }
            | Draw::Clip { items, .. }
            | Draw::Figure { draws: items, .. } => out.extend(path_points(items)),
            _ => {}
        }
    }
    out
}

fn near(a: (f32, f32), b: (f32, f32), tol: f32) -> bool {
    (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol
}

/// A preset whose one filled path holds an inner subpath shows the hole it cuts: a donut, a frame and a no-smoking sign
/// leave a point 40 pt right of their centre unpainted, inside the hole and off the sign's bar.
#[test]
fn a_donut_a_frame_and_a_no_smoking_sign_show_their_holes() {
    for name in ["donut", "frame", "noSmoking"] {
        let items = drawn(&preset(name, &[], (200.0, 200.0), (200.0, 200.0)).object());
        let img = ew_scene::render_items(
            &items,
            &ew_scene::NoMedia,
            Rect::new(0.0, 0.0, 400.0, 400.0),
            1.0,
            &ew_scene::PaintOptions::default(),
        );
        let (cx, cy) = (AT.0 + 100.0, AT.1 + 100.0);
        assert!(
            img.pixel(cx as u32 + 95, cy as u32)[3] > 200,
            "{name}: its ring is painted"
        );
        assert_eq!(
            img.pixel(cx as u32 + 40, cy as u32)[3],
            0,
            "{name}: its hole shows"
        );
    }
}

/// An elbow and a curved connector draw their heads where they did: on their frame's top left and bottom right corners,
/// each pointing level, out of the path.
#[test]
fn an_elbow_and_a_curved_connector_draw_their_heads_at_the_corners_pointing_level() {
    for kind in [ShapeKind::ElbowConnector, ShapeKind::CurvedConnector] {
        let mut look = Look {
            fill: None,
            ..Look::new(kind, (200.0, 100.0))
        };
        (look.extra.arrow_start, look.extra.arrow_end) = (true, true);
        let heads = heads_of(&drawn(&look.object()));
        assert_eq!(heads.len(), 2, "{kind:?}: {heads:?}");
        let ((tip0, dir0, _), (tip1, dir1, _)) = (&heads[0], &heads[1]);
        assert!(
            near(*tip0, AT, 1e-3) && near(*dir0, (-1.0, 0.0), 1e-3),
            "{kind:?} start: {heads:?}"
        );
        assert!(
            near(*tip1, (AT.0 + 200.0, AT.1 + 100.0), 1e-3) && near(*dir1, (1.0, 0.0), 1e-3),
            "{kind:?} end: {heads:?}"
        );
    }
}

/// A .docx elbow connector whose line is a gradient with its first stop the line colour draws the gradient along the
/// elbow, and its heads in the gradient, pointing level.
#[test]
fn a_docx_elbow_with_a_gradient_line_draws_the_gradient_along_the_elbow_with_level_heads() {
    let items = docx_draws(&anchored(ELBOW));
    let pens: Vec<&ew_scene::VectorPath> = items
        .iter()
        .filter_map(|d| match d {
            Draw::Vector(v) if v.pen.is_some() => Some(&**v),
            _ => None,
        })
        .collect();
    assert_eq!(pens.len(), 1, "one outline: {items:?}");
    assert!(
        matches!(
            pens[0].pen.as_ref().map(|p| &p.paint),
            Some(ew_scene::Paint::Linear { .. })
        ),
        "the outline is the gradient: {pens:?}"
    );
    let elbow = [(72.0, 72.0), (172.0, 72.0), (172.0, 172.0), (272.0, 172.0)];
    let pts = path_points(&items);
    assert!(
        elbow.iter().all(|e| pts.iter().any(|p| near(*p, *e, 1e-3))),
        "{pts:?}"
    );
    let heads = heads_of(&items);
    assert_eq!(heads.len(), 2, "{heads:?}");
    for ((tip, dir, paint), (want_tip, want_dir)) in heads
        .iter()
        .zip([((72.0, 72.0), (-1.0, 0.0)), ((272.0, 172.0), (1.0, 0.0))])
    {
        assert!(
            near(*tip, want_tip, 1e-3) && near(*dir, want_dir, 1e-3),
            "{heads:?}"
        );
        assert!(matches!(paint, ew_scene::Paint::Linear { .. }), "{paint:?}");
    }
}

/// A line from corner to corner draws its heads on its own two ends, the top left and the bottom right of its frame.
#[test]
fn a_line_arrow_draws_both_heads_on_the_line() {
    let mut look = Look::new(ShapeKind::Line, (300.0, 80.0));
    (look.extra.arrow_start, look.extra.arrow_end) = (true, true);
    let heads = heads_of(&drawn(&look.object()));
    let tips: Vec<(f32, f32)> = heads.iter().map(|h| h.0).collect();
    assert_eq!(tips.len(), 2, "{heads:?}");
    assert!(near(tips[0], AT, 1e-3), "{tips:?}");
    assert!(near(tips[1], (AT.0 + 300.0, AT.1 + 80.0), 1e-3), "{tips:?}");
}

/// An open custom geometry with a dash and a 6 pt line draws the dash and flat ends; an ink stroke keeps round ends.
#[test]
fn an_open_path_draws_its_dash_and_flat_ends_and_ink_keeps_round_ends() {
    let mut open = Look {
        freeform: Some(zigzag(false)),
        fill: None,
        stroke_width: 6.0,
        ..Look::new(ShapeKind::Freeform, (100.0, 100.0))
    };
    open.extra.dash = LineDash::Dash;
    let items = drawn(&open.object());
    assert!(
        matches!(
            items.as_slice(),
            [Draw::Path { cap: LineCap::Flat, dash, stroke_width, .. }]
                if *dash == LineDash::Dash.pattern(6.0) && *stroke_width == 6.0
        ),
        "{items:?}"
    );
    let mut ink = zigzag(false);
    ink.ink = Some(InkTool::Pen);
    let ink = Look {
        freeform: Some(ink),
        fill: None,
        ..open
    };
    let items = drawn(&ink.object());
    assert!(matches!(items.as_slice(), [Draw::Ink { .. }]), "{items:?}");
}

/// An arc preset draws the head at its end, and with both ends named draws both.
#[test]
fn an_arc_with_a_tail_end_draws_it_and_with_both_ends_draws_both() {
    for (ends, want) in [((false, true), 1), ((true, true), 2)] {
        let mut arc = preset("arc", &[], (200.0, 200.0), (200.0, 200.0));
        arc.fill = None;
        (arc.extra.arrow_start, arc.extra.arrow_end) = ends;
        let heads = heads_of(&drawn(&arc.object()));
        assert_eq!(heads.len(), want, "{ends:?}: {heads:?}");
    }
}

/// A line whose outline is a gradient draws both heads in the gradient, and a press on a head, off the line's stroke,
/// hits the line's items.
#[test]
fn a_gradient_line_draws_both_heads_in_the_gradient_and_a_press_on_one_hits_it() {
    let mut look = Look::new(ShapeKind::Line, (200.0, 100.0));
    let line = gradient(&[LINE, LINE, Rgb(0xff, 0, 0)]);
    look.stroke = Some(line.main_color().resolved(ThemeScope::OFFICE));
    look.extra.outline_fill = Some(line);
    (look.extra.arrow_start, look.extra.arrow_end) = (true, true);
    let items = drawn(&look.object());
    let heads = heads_of(&items);
    assert_eq!(heads.len(), 2, "{items:?}");
    assert!(
        heads
            .iter()
            .all(|h| matches!(h.2, ew_scene::Paint::Linear { .. })),
        "{heads:?}"
    );
    // 6 pt back from the end tip along the line and 2 pt across: inside the 7 pt head, which is 2.7 pt wide each way
    // there, and 2 pt off the line, whose 2 pt stroke reaches 1 pt.
    let ((tx, ty), (dx, dy), _) = heads[1];
    let (x, y) = (tx - 6.0 * dx - 2.0 * dy, ty - 6.0 * dy + 2.0 * dx);
    let list = ew_scene::DisplayList::new(400.0, 300.0, None, vec![ew_scene::Layer::of(items)]);
    assert!(
        list.hit(x, y, 0.0).is_some(),
        "a press at ({x}, {y}) on the head"
    );
}

/// A rectangle whose outline colour is 50 % transparent draws it translucent: the fill as a shape that knows how far its
/// outline reaches, and the outline above it at half opacity.
#[test]
fn a_rect_with_a_half_transparent_outline_draws_it_translucent() {
    let mut look = Look::new(ShapeKind::Rectangle, (200.0, 100.0));
    look.extra.outline_fill = Some(Fill::Solid {
        color: LINE.into(),
        transparency: 50.0,
    });
    let items = drawn(&look.object());
    assert!(
        matches!(
            items.as_slice(),
            [
                Draw::Shape { stroke: None, outline_reach: Some(r), .. },
                Draw::Vector(v),
            ] if *r == 1.0 && v.pen.as_ref().is_some_and(|p| p.paint == ew_scene::Paint::Solid(LINE, 0.5))
        ),
        "{items:?}"
    );
}

/// A snip1Rect filling a 100 by 100 child space in a .docx group 200 by 100 pt draws its outline made at its drawn size:
/// its snip cuts 16.67 pt off the top edge and the right edge, as Word draws it, where today's cut 33.33 pt off the top.
#[test]
fn a_docx_grouped_snip_rect_draws_its_outline_made_at_its_drawn_size() {
    let pts = path_points(&docx_draws(&anchored(GROUP)));
    for want in [(255.333, 72.0), (272.0, 88.667)] {
        assert!(
            pts.iter().any(|p| near(*p, want, 0.1)),
            "{want:?} in {pts:?}"
        );
    }
    assert!(
        !pts.iter().any(|p| near(*p, (238.667, 72.0), 0.1)),
        "{pts:?}"
    );
}

/// A roundRect and a rightArrow, each filling a 100 by 100 child space in a .docx group 200 by 100 pt with an outer shadow,
/// are each a native kind in the stretched rectangle that keeps its shadow, so their figure is made at the drawn size: the
/// corner 16.667 % of the shorter side and the head half the shorter side long (ECMA-376 Part 1's
/// presetShapeDefinitions.xml: roundRect's adj 16667 and rightArrow's adj2 50000), as Word works a group member's guides
/// out at its drawn extent. Made at the child size and stretched, the corner would run 33.333 pt along the top and the
/// head 100 pt.
#[test]
fn a_docx_grouped_round_rect_and_right_arrow_keep_their_shadow_and_drawn_size_figure() {
    let drawn = kurbo::Rect::new(72.0, 72.0, 272.0, 172.0);
    for (prst, want_kind, (on, off)) in [
        (
            "roundRect",
            ShapeKind::RoundedRectangle,
            ((88.667, 72.0), (105.333, 72.0)),
        ),
        (
            "rightArrow",
            ShapeKind::Arrow,
            ((222.0, 72.0), (172.0, 72.0)),
        ),
    ] {
        let member = wsp(
            prst,
            (0.0, 0.0),
            (100.0, 100.0),
            true,
            (2.0, ""),
            WORD_SHADOW,
        );
        let group = graphic(&[member], Some(((200.0, 100.0), (100.0, 100.0))));
        let items = docx_draws(&anchored(&group));
        let shadowed: Vec<_> = items
            .iter()
            .filter_map(|d| match d {
                Draw::Shape {
                    kind,
                    rect,
                    corner,
                    effects,
                    ..
                } if effects.shadow.is_some() => Some((*kind, *rect, *corner)),
                _ => None,
            })
            .collect();
        assert_eq!(
            shadowed,
            [(want_kind, Rect::new(72.0, 72.0, 200.0, 100.0), None)],
            "{prst}: {items:?}"
        );
        let pts: Vec<(f32, f32)> = ew_scene::shape_path(want_kind, drawn, None)
            .elements()
            .iter()
            .filter_map(|el| el.end_point())
            .map(|p| (p.x as f32, p.y as f32))
            .collect();
        assert!(
            pts.iter().any(|p| near(*p, on, 0.1)),
            "{prst}: {on:?} in {pts:?}"
        );
        assert!(!pts.iter().any(|p| near(*p, off, 0.1)), "{prst}: {pts:?}");
    }
}

/// The red shadow 20 pt right, turning and mirroring with its shape (`rotWithShape="1"`).
const RED_TURNING_SHADOW: &str = r#"<a:outerShdw dist="254000" dir="0" algn="tl" rotWithShape="1"><a:srgbClr val="FF0000"/></a:outerShdw>"#;

/// How far the red ink of `items` reaches past the blue ink (a shape's fill and line) to the left, right, top and bottom, in
/// pixels, painted at 1 px a point as the screen paints them.
fn red_lead(items: Vec<Draw>) -> [i64; 4] {
    let list = ew_scene::DisplayList::new(400.0, 300.0, None, vec![ew_scene::Layer::of(items)]);
    let img = ew_scene::render_list_area(
        &list,
        &ew_scene::NoMedia,
        Rect::new(0.0, 0.0, 400.0, 300.0),
        1.0,
        &ew_scene::PaintOptions::default(),
    );
    let bounds = |want: &dyn Fn([u8; 4]) -> bool| {
        let mut b: Option<[i64; 4]> = None;
        for y in 0..img.height {
            for x in 0..img.width {
                if want(img.pixel(x, y)) {
                    let (x, y) = (i64::from(x), i64::from(y));
                    let [x0, x1, y0, y1] = b.unwrap_or([x, x, y, y]);
                    b = Some([x0.min(x), x1.max(x), y0.min(y), y1.max(y)]);
                }
            }
        }
        b
    };
    let [x0, x1, y0, y1] =
        bounds(&|p| p[3] > 200 && p[0] < 100 && p[2] > 80).expect("the shape is drawn");
    let [rx0, rx1, ry0, ry1] =
        bounds(&|p| p[3] > 200 && p[0] > 200 && p[1] < 80 && p[2] < 80).expect("the shadow shows");
    [
        (x0 - rx0).max(0),
        (rx1 - x1).max(0),
        (y0 - ry0).max(0),
        (ry1 - y1).max(0),
    ]
}

/// A shadow 20 pt right that keeps its direction on the page (`rotWithShape="0"`) lies right of its shape however the shape
/// is turned or flipped, as the native rectangle casts it; a hexagon and an elbow connector, drawn from their outline under an
/// effects-only group, cast it so too, and their shadow that turns with them (`rotWithShape="1"`, ECMA-376 §20.1.8.49) is
/// mirrored by a flip and turned down by a quarter turn clockwise. A picture's shadow keeps its direction on the page, drawn
/// alone and floating on a page.
#[test]
fn a_turned_or_flipped_shape_casts_its_shadow_the_way_the_native_rectangle_does() {
    use ew_doc::line_dash::Outline;
    use ew_doc::para::{Anchor, Picture, Wrap};
    const RIGHT: [i64; 4] = [0, 20, 0, 0];
    const LEFT: [i64; 4] = [20, 0, 0, 0];
    const DOWN: [i64; 4] = [0, 0, 0, 20];
    let mut wrong = Vec::new();
    let mut check = |name: String, lead: [i64; 4], want: [i64; 4]| {
        if lead
            .iter()
            .zip(want)
            .any(|(got, want)| (got - want).abs() > 2)
        {
            wrong.push(format!("{name}: lead {lead:?}, want {want:?}"));
        }
    };
    let frames = [
        ("", RIGHT, RIGHT),
        (r#" flipH="1""#, RIGHT, LEFT),
        (r#" rot="5400000""#, RIGHT, DOWN),
    ];
    let cases = [
        ("rect", RED_SHADOW, false),
        ("hexagon", RED_SHADOW, false),
        ("hexagon", RED_TURNING_SHADOW, true),
        ("bentConnector3", RED_SHADOW, false),
        ("bentConnector3", RED_TURNING_SHADOW, true),
    ];
    for (prst, shadow, turns) in cases {
        for (attr, on_page, turning) in frames {
            let want = if turns { turning } else { on_page };
            let shape = wsp(
                prst,
                (0.0, 0.0),
                (200.0, 100.0),
                !prst.contains("Connector"),
                (4.0, ""),
                shadow,
            )
            .replacen("<a:xfrm>", &format!("<a:xfrm{attr}>"), 1);
            let items = docx_draws(&anchored(&graphic(&[shape], None)));
            check(format!("{prst}{attr} turns {turns}"), red_lead(items), want);
        }
    }
    for (name, rot, flip_h) in [
        ("unturned", 0.0, false),
        ("flipH", 0.0, true),
        ("rot 90", 90.0, false),
    ] {
        for rot_with_shape in [false, true] {
            let picture = Picture {
                media: "picture".into(),
                w: 200.0,
                h: 100.0,
                float: Float {
                    wrap: Wrap::InFrontOfText,
                    h_rel: Anchor::Page,
                    v_rel: Anchor::Page,
                    x: 72.0,
                    y: 72.0,
                    rot,
                    flip_h,
                    outline: Some(Outline {
                        color: LINE,
                        width: 4.0,
                        ..Outline::default()
                    }),
                    fx: ShapeEffects {
                        shadow: Some(Shadow {
                            color: (Rgb(0xff, 0, 0)).into(),
                            transparency: 0.0,
                            blur: 0.0,
                            distance: 20.0,
                            angle: 0.0,
                            rot_with_shape,
                        }),
                        ..ShapeEffects::default()
                    },
                    ..Float::default()
                },
                ..Picture::default()
            }
            .build();
            let alone = object_display(
                &Document::new(),
                &Page::default(),
                &picture,
                Rect::new(72.0, 72.0, 200.0, 100.0),
                None,
                &DisplayOptions::default(),
            );
            check(
                format!("picture {name} turns {rot_with_shape} alone"),
                red_lead(alone),
                RIGHT,
            );
            let mut p = ew_doc::Paragraph::new();
            p.insert_object(0, picture, &Default::default())
                .expect("the picture goes in");
            let mut doc = Document::new();
            doc.body = vec![ew_doc::para_block(p)];
            let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
            let on_page = page_display(&doc, &laid.pages[0], &DisplayOptions::default());
            check(
                format!("picture {name} turns {rot_with_shape} on a page"),
                red_lead(on_page),
                RIGHT,
            );
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The time of one display build of a page holding 2,000 ink strokes of 5,000 points each, printed as a number.
///   cargo test -p ew-doc-layout --lib ink_page_display_time -- --ignored --nocapture
#[test]
#[ignore = "prints a time"]
fn ink_page_display_time() {
    use ew_doc::para::{Anchor, Wrap};
    let mut p = ew_doc::Paragraph::new();
    for i in 0..2_000 {
        let pts: Vec<[f32; 2]> = (0..5_000)
            .map(|j| [j as f32 * 0.1, 50.0 + ((i + j) % 20) as f32])
            .collect();
        let ink = Legacy {
            kind: ShapeKind::Freeform,
            stroke: Some(LINE),
            stroke_width: 2.0,
            freeform: Some(Freeform::ink(InkTool::Pen, 500.0, 100.0, pts)),
            ..Default::default()
        }
        .into_object(
            500.0,
            100.0,
            Float {
                wrap: Wrap::InFrontOfText,
                h_rel: Anchor::Page,
                v_rel: Anchor::Page,
                x: 50.0,
                y: 50.0 + (i % 6) as f32 * 100.0,
                ..Float::default()
            },
            None,
        );
        p.insert_object(0, ink, &Default::default())
            .expect("the stroke goes in");
    }
    let mut doc = Document::new();
    doc.body = vec![ew_doc::para_block(p)];
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let start = std::time::Instant::now();
    let items = page_display(&doc, &laid.pages[0], &DisplayOptions::default());
    let ms = start.elapsed().as_secs_f64() * 1e3;
    let strokes = items
        .iter()
        .filter(|d| matches!(d, Draw::Ink { .. }))
        .count();
    println!("INK PAGE: {strokes} strokes drawn in {ms:.1} ms");
}
