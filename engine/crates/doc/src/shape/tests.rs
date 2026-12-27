//! The shape model (docs/plans/shapes/design.md): the expected values are the design's table and
//! the brief's limits, written out here.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::{
    Bind, Blend, Corners, FillRule, Geometry, InkMark, Join, Layer, Legacy, LegacyExtra, LineEnd,
    Lines, MAX_LAYERS, MAX_LINE_PATHS, MAX_LINE_POINTS, MAX_REGIONS, MAX_SOURCE_BYTES,
    MAX_VERTICES, Network, Preset, PresetName, Region, STAR5_INNER, Segment, Shape, Stroke,
    StrokePosition, Sweep, Vertex,
};
use crate::adjust::PaintAdjust;
use crate::connector::LineCap;
use crate::effects::ShapeEffects;
use crate::fill::{Fill, Fit, Gradient, GradientFlip, GradientKind, PatternFill, PictureFill};
use crate::freeform::{EditNode, EditPath, FreePath, Freeform, InkTool, NodeKind};
use crate::line_dash::LineDash;
use crate::para::ShapeKind;
use crate::props::{Color, ColorMods, Rgb, ThemeColor, ThemeSlot};
use crate::wordart::GradStop;

const RED: Rgb = Rgb(255, 0, 0);
const BLUE: Rgb = Rgb(0, 0, 255);

fn legacy(kind: ShapeKind) -> Legacy {
    Legacy {
        kind,
        fill: None,
        stroke: None,
        stroke_width: 0.0,
        freeform: None,
        effects: ShapeEffects::default(),
        extra: LegacyExtra::default(),
    }
}

fn read(x: &Legacy) -> (Shape, bool) {
    Shape::from_legacy(
        x.kind,
        x.fill.as_ref(),
        x.stroke.map(Color::Rgb),
        x.stroke_width,
        x.freeform.as_ref(),
        x.effects,
        &x.extra,
    )
}

fn preset(name: &str, adjust: &[(&str, i64)]) -> Geometry {
    Geometry::Preset(Preset {
        name: PresetName::new(name).expect("a preset name"),
        adjust: adjust.iter().map(|(g, v)| (g.to_string(), *v)).collect(),
    })
}

fn lines(paths: Vec<FreePath>) -> Geometry {
    Geometry::Lines(Arc::new(Lines {
        size: [100.0, 100.0],
        paths,
        ink: None,
    }))
}

fn path(pts: &[[f32; 2]], closed: bool) -> FreePath {
    FreePath {
        pts: pts.to_vec(),
        closed,
    }
}

fn freeform(paths: Vec<FreePath>) -> Freeform {
    Freeform {
        w: 100.0,
        h: 100.0,
        paths,
        ..Freeform::default()
    }
}

fn node(at: [f32; 2], c_in: Option<[f32; 2]>, c_out: Option<[f32; 2]>) -> EditNode {
    EditNode {
        at,
        c_in,
        c_out,
        kind: NodeKind::Corner,
    }
}

/// An open path with one curve, its handles 10 points out from each end, and its freeform as Edit Points stores it.
fn curved() -> (Freeform, Vec<EditPath>) {
    let edits = vec![EditPath {
        closed: false,
        nodes: vec![
            node([0.0, 0.0], None, Some([10.0, 0.0])),
            node([20.0, 20.0], Some([20.0, 10.0]), None),
        ],
    }];
    (
        freeform(edits.iter().map(EditPath::flatten).collect()),
        edits,
    )
}

/// A closed triangle with curved sides, every node with both handles.
fn curved_closed() -> (Freeform, Vec<EditPath>) {
    let edits = vec![EditPath {
        closed: true,
        nodes: vec![
            node([10.0, 0.0], Some([5.0, 0.0]), Some([15.0, 0.0])),
            node([20.0, 20.0], Some([20.0, 15.0]), Some([18.0, 22.0])),
            node([0.0, 20.0], Some([2.0, 22.0]), Some([0.0, 15.0])),
        ],
    }];
    (
        freeform(edits.iter().map(EditPath::flatten).collect()),
        edits,
    )
}

/// A triangle Edit Points left straight: the same points `Lines` holds.
fn straight_polygon() -> (Freeform, Vec<EditPath>) {
    let edits = vec![EditPath {
        closed: true,
        nodes: vec![
            node([50.0, 0.0], None, None),
            node([100.0, 100.0], None, None),
            node([0.0, 100.0], None, None),
        ],
    }];
    (
        freeform(edits.iter().map(EditPath::flatten).collect()),
        edits,
    )
}

fn gradient(colors: [Rgb; 3]) -> Fill {
    let stops = colors
        .iter()
        .zip([0.0, 50.0, 100.0])
        .map(|(c, pos)| GradStop {
            pos,
            color: crate::props::Color::Rgb(*c),
            transparency: 0.0,
        })
        .collect();
    Fill::Gradient(Arc::new(Gradient {
        stops,
        kind: GradientKind::Linear {
            angle: 90.0,
            scaled: false,
        },
        tile: None,
        rot_with_shape: true,
        flip: GradientFlip::None,
    }))
}

fn picture(media: &str) -> Fill {
    Fill::Picture(Arc::new(PictureFill {
        media: media.into(),
        ..PictureFill::default()
    }))
}

fn solid(color: Rgb, transparency: f32) -> Fill {
    Fill::Solid {
        color: crate::props::Color::Rgb(color),
        transparency,
    }
}

// ---- from_legacy ----

#[test]
fn every_kind_reads_as_the_design_table_says() {
    let star5 = preset("star5", &[]);
    let rows = [
        (ShapeKind::Rectangle, Geometry::Rect, false),
        (ShapeKind::TextBox, Geometry::Rect, true),
        (ShapeKind::RoundedRectangle, preset("roundRect", &[]), false),
        (ShapeKind::Ellipse, Geometry::Ellipse(Sweep::WHOLE), false),
        (ShapeKind::FlowchartOr, preset("flowChartOr", &[]), false),
        (ShapeKind::Triangle, preset("triangle", &[]), false),
        (ShapeKind::RightTriangle, preset("rtTriangle", &[]), false),
        (ShapeKind::Diamond, preset("diamond", &[]), false),
        (ShapeKind::Line, preset("line", &[]), false),
        (ShapeKind::Arrow, preset("rightArrow", &[]), false),
        (ShapeKind::ArrowLeft, preset("leftArrow", &[]), false),
        (ShapeKind::ArrowUp, preset("upArrow", &[]), false),
        (ShapeKind::ArrowDown, preset("downArrow", &[]), false),
        (ShapeKind::Star, star5, false),
        (ShapeKind::Heart, preset("heart", &[]), false),
        (
            ShapeKind::StraightConnector,
            preset("straightConnector1", &[]),
            false,
        ),
        (
            ShapeKind::ElbowConnector,
            preset("bentConnector3", &[]),
            false,
        ),
        (
            ShapeKind::CurvedConnector,
            preset("curvedConnector3", &[]),
            false,
        ),
        // A freeform with no paths draws its frame.
        (ShapeKind::Freeform, Geometry::Rect, false),
    ];
    for (kind, geometry, text_box) in rows {
        let (shape, flag) = read(&legacy(kind));
        assert_eq!(shape.geometry, geometry, "{kind:?}");
        assert_eq!(flag, text_box, "{kind:?}");
        assert_eq!(shape.fills, [], "{kind:?} has no fill");
        assert_eq!(shape.stroke.paints, [], "{kind:?} has no outline");
    }
}

#[test]
fn a_rounded_rectangle_takes_its_corner_as_adj() {
    let mut x = legacy(ShapeKind::RoundedRectangle);
    x.extra.corner = Some(25_000);
    assert_eq!(read(&x).0.geometry, preset("roundRect", &[("adj", 25_000)]));
}

#[test]
fn a_stored_preset_is_kept_by_name_and_its_outline_dropped() {
    let mut x = legacy(ShapeKind::Ellipse);
    x.extra.preset = Some(("cloud".into(), vec![("adj".into(), 7)]));
    x.freeform = Some(freeform(vec![path(&[[0.0, 0.0], [5.0, 5.0]], true)]));
    assert_eq!(read(&x).0.geometry, preset("cloud", &[("adj", 7)]));
    // A file's rect and ellipse with no adjust values are the generators.
    x.extra.preset = Some(("rect".into(), Vec::new()));
    assert_eq!(read(&x).0.geometry, Geometry::Rect);
    x.extra.preset = Some(("ellipse".into(), Vec::new()));
    assert_eq!(read(&x).0.geometry, Geometry::Ellipse(Sweep::WHOLE));
}

#[test]
fn the_fill_the_stroke_and_the_extras_come_along() {
    let mut x = legacy(ShapeKind::Line);
    x.fill = Some(solid(BLUE, 10.0));
    x.stroke = Some(RED);
    x.stroke_width = 2.25;
    x.extra.dash = LineDash::DashDot;
    x.extra.cap = LineCap::Square;
    x.extra.arrow_start = true;
    x.effects.soft_edge = Some(5.0);
    let (shape, _) = read(&x);
    assert_eq!(shape.fills, [Layer::of(solid(BLUE, 10.0))]);
    assert_eq!(
        shape.stroke,
        Stroke {
            paints: vec![Layer::of(solid(RED, 0.0))],
            width: 2.25,
            position: StrokePosition::Center,
            join: Join::Round,
            miter: 4.0,
            cap: LineCap::Square,
            dash: LineDash::DashDot,
            start: LineEnd::Arrow,
            end: LineEnd::None,
        }
    );
    assert_eq!(shape.effects.soft_edge, Some(5.0));
    assert_eq!(shape.corners, Corners::default());
    x.extra.arrow_start = false;
    x.extra.arrow_end = true;
    let (shape, _) = read(&x);
    assert_eq!(
        (shape.stroke.start, shape.stroke.end),
        (LineEnd::None, LineEnd::Arrow)
    );
}

#[test]
fn an_outline_gradient_is_the_paint_only_while_its_main_colour_is_the_stroke() {
    // The middle stop is the main colour.
    let grad = gradient([BLUE, RED, BLUE]);
    let mut x = legacy(ShapeKind::Rectangle);
    x.stroke = Some(RED);
    x.extra.outline_fill = Some(grad.clone());
    assert_eq!(read(&x).0.stroke.paints, [Layer::of(grad)]);
    // The outline's colour changed since: the stale gradient goes.
    x.stroke = Some(BLUE);
    assert_eq!(read(&x).0.stroke.paints, [Layer::of(solid(BLUE, 0.0))]);
}

#[test]
fn a_highlighter_stroke_reads_half_transparent_with_round_ends() {
    let mut x = legacy(ShapeKind::Freeform);
    let pts = vec![[0.0, 0.0], [10.0, 5.0], [20.0, 0.0]];
    x.freeform = Some(Freeform::ink(InkTool::Highlighter, 20.0, 5.0, pts.clone()));
    x.stroke = Some(Rgb(255, 255, 0));
    x.stroke_width = 12.0;
    x.extra.cap = LineCap::Flat;
    // Ink keeps no outline paint of its own, even one whose colour matches.
    x.extra.outline_fill = Some(gradient([BLUE, Rgb(255, 255, 0), BLUE]));
    let (shape, _) = read(&x);
    assert_eq!(
        shape.stroke.paints,
        [Layer::of(solid(Rgb(255, 255, 0), 50.0))]
    );
    assert_eq!(shape.stroke.cap, LineCap::Round);
    assert_eq!(
        shape.geometry,
        Geometry::Lines(Arc::new(Lines {
            size: [20.0, 5.0],
            paths: vec![path(&pts, false)],
            ink: Some(InkMark {
                tool: InkTool::Highlighter,
                order: None,
            }),
        }))
    );
}

#[test]
fn a_dashed_ink_stroke_reads_solid_as_it_draws() {
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(Freeform::ink(
        InkTool::Pen,
        20.0,
        5.0,
        vec![[0.0, 0.0], [20.0, 5.0]],
    ));
    x.stroke = Some(RED);
    x.extra.dash = LineDash::Dash;
    assert_eq!(read(&x).0.stroke.dash, LineDash::Solid);
    x.freeform = Some(freeform(vec![path(&[[0.0, 0.0], [20.0, 5.0]], false)]));
    assert_eq!(
        read(&x).0.stroke.dash,
        LineDash::Dash,
        "a freeform that is not ink keeps its dash"
    );
}

#[test]
fn a_freeform_of_two_closed_paths_stays_lines() {
    let outer = path(
        &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
        true,
    );
    let inner = path(
        &[[25.0, 25.0], [75.0, 25.0], [75.0, 75.0], [25.0, 75.0]],
        true,
    );
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(freeform(vec![outer.clone(), inner.clone()]));
    x.fill = Some(solid(BLUE, 0.0));
    assert_eq!(read(&x).0.geometry, lines(vec![outer, inner]));
}

#[test]
fn a_path_of_159_993_points_is_kept_whole() {
    // The longest path a board command stores: 20,000 points of the curve tool at 8 a segment, less the joins.
    let pts: Vec<[f32; 2]> = (0..159_993)
        .map(|i| [(i % 1000) as f32, (i / 1000) as f32])
        .collect();
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(freeform(vec![path(&pts, false)]));
    let (shape, _) = read(&x);
    let Geometry::Lines(l) = &shape.geometry else {
        panic!("a freeform reads as Lines");
    };
    assert_eq!(l.paths[0].pts.len(), 159_993);
    assert_eq!(l.paths[0].pts, pts);
}

#[test]
fn edit_paths_that_hold_a_curve_and_still_flatten_read_as_a_network() {
    let (f, edits) = curved();
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(f);
    x.extra.edit_paths = edits;
    let want = Network {
        size: [100.0, 100.0],
        vertices: vec![
            Vertex {
                at: [0.0, 0.0],
                kind: NodeKind::Corner,
                corner: None,
            },
            Vertex {
                at: [20.0, 20.0],
                kind: NodeKind::Corner,
                corner: None,
            },
        ],
        segments: vec![Segment {
            a: 0,
            b: 1,
            ta: [10.0, 0.0],
            tb: [0.0, -10.0],
            bare: false,
        }],
        ..Network::default()
    };
    assert_eq!(read(&x).0.geometry, Geometry::Network(Arc::new(want)));
}

#[test]
fn a_smooth_point_on_straight_sides_reads_as_a_network() {
    let (f, mut edits) = straight_polygon();
    edits[0].nodes[1].kind = NodeKind::Smooth;
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(f);
    x.extra.edit_paths = edits;
    let (shape, _) = read(&x);
    let Geometry::Network(n) = &shape.geometry else {
        panic!("a smooth point is no plain corner");
    };
    assert_eq!(n.vertices[1].kind, NodeKind::Smooth);
    assert_eq!(n.segments.len(), 3, "the closed triangle's three sides");
}

#[test]
fn stale_or_straight_edit_paths_read_as_the_freeform_s_lines() {
    let (mut f, edits) = curved();
    f.paths[0].pts[3][0] += 0.5;
    let stale = f.paths.clone();
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(f);
    x.extra.edit_paths = edits;
    assert_eq!(read(&x).0.geometry, lines(stale));
    // A polygon Edit Points left straight is what Lines says: the freeform's own points.
    let (f, edits) = straight_polygon();
    let pts = f.paths.clone();
    x.freeform = Some(f);
    x.extra.edit_paths = edits;
    assert_eq!(read(&x).0.geometry, lines(pts));
}

#[test]
fn a_freeform_s_alpha_is_its_solid_paint_s_transparency() {
    let mut x = legacy(ShapeKind::Freeform);
    x.freeform = Some(Freeform {
        alpha: 0.85,
        ..freeform(vec![path(&[[0.0, 0.0], [9.0, 9.0]], false)])
    });
    x.stroke = Some(RED);
    assert_eq!(read(&x).0.stroke.paints, [Layer::of(solid(RED, 15.0))]);
    // A gradient paint takes none and draws opaque.
    let grad = gradient([BLUE, RED, BLUE]);
    x.extra.outline_fill = Some(grad.clone());
    assert_eq!(read(&x).0.stroke.paints, [Layer::of(grad)]);
}

// ---- the round trips ----

/// Old fields whose shape keeps everything they say.
fn whole_rows() -> Vec<(Legacy, bool)> {
    let mut rows = Vec::new();
    let mut rect = legacy(ShapeKind::Rectangle);
    rect.fill = Some(gradient([RED, BLUE, RED]));
    rect.stroke = Some(BLUE);
    rect.stroke_width = 0.75;
    rect.effects.soft_edge = Some(4.0);
    rows.push((rect, false));
    let mut text = legacy(ShapeKind::TextBox);
    text.fill = Some(solid(Rgb::WHITE, 0.0));
    rows.push((text, true));
    let mut round = legacy(ShapeKind::RoundedRectangle);
    round.extra.corner = Some(30_000);
    round.stroke = Some(RED);
    // A transparent outline colour with no freeform to hold it rides as the outline's own paint.
    round.extra.outline_fill = Some(solid(RED, 30.0));
    rows.push((round, false));
    rows.push((legacy(ShapeKind::RoundedRectangle), false));
    rows.push((legacy(ShapeKind::Ellipse), false));
    for kind in [
        ShapeKind::FlowchartOr,
        ShapeKind::Triangle,
        ShapeKind::RightTriangle,
        ShapeKind::Diamond,
        ShapeKind::Arrow,
        ShapeKind::ArrowLeft,
        ShapeKind::ArrowUp,
        ShapeKind::ArrowDown,
        ShapeKind::Star,
        ShapeKind::Heart,
    ] {
        let mut x = legacy(kind);
        x.fill = Some(solid(BLUE, 0.0));
        rows.push((x, false));
    }
    for kind in [
        ShapeKind::Line,
        ShapeKind::StraightConnector,
        ShapeKind::ElbowConnector,
        ShapeKind::CurvedConnector,
    ] {
        let mut x = legacy(kind);
        x.stroke = Some(RED);
        x.stroke_width = 1.5;
        x.extra.dash = LineDash::Dash;
        x.extra.cap = LineCap::Round;
        x.extra.arrow_start = true;
        x.extra.arrow_end = true;
        rows.push((x, false));
    }
    let mut outlined = legacy(ShapeKind::Diamond);
    outlined.stroke = Some(RED);
    outlined.extra.outline_fill = Some(gradient([BLUE, RED, BLUE]));
    rows.push((outlined, false));
    // A preset drawn from its definition, as a board stores it (no outline of its own).
    let mut cloud = legacy(ShapeKind::Ellipse);
    cloud.extra.preset = Some(("cloud".into(), vec![("adj".into(), 7)]));
    rows.push((cloud.clone(), false));
    let mut boxed = cloud;
    boxed.kind = ShapeKind::TextBox;
    rows.push((boxed, true));
    // A text box drawn as an ellipse reads as the ellipse itself and keeps its text-box flag.
    let mut round_box = legacy(ShapeKind::TextBox);
    round_box.extra.preset = Some(("ellipse".into(), Vec::new()));
    rows.push((round_box, true));
    let mut drawn = legacy(ShapeKind::Freeform);
    drawn.freeform = Some(Freeform {
        alpha: 0.5,
        ..freeform(vec![path(&[[0.0, 0.0], [50.0, 100.0], [100.0, 0.0]], true)])
    });
    drawn.stroke = Some(BLUE);
    drawn.fill = Some(solid(RED, 0.0));
    rows.push((drawn, false));
    for (tool, alpha) in [
        (InkTool::Pen, 1.0),
        (InkTool::Pencil, 0.85),
        (InkTool::Highlighter, 0.5),
    ] {
        let mut ink = legacy(ShapeKind::Freeform);
        ink.freeform = Some(Freeform {
            alpha,
            ink: Some(tool),
            order: Some(3),
            ..freeform(vec![path(&[[0.0, 0.0], [4.0, 1.0], [8.0, 0.0]], false)])
        });
        ink.stroke = Some(tool.default_color());
        ink.stroke_width = tool.default_width();
        // A board pen stroke stores its round cap.
        ink.extra.cap = LineCap::Round;
        rows.push((ink, false));
    }
    for (f, edits) in [curved(), curved_closed()] {
        let mut x = legacy(ShapeKind::Freeform);
        x.freeform = Some(f);
        x.extra.edit_paths = edits;
        x.stroke = Some(RED);
        rows.push((x, false));
    }
    rows
}

/// Old fields that lose something on the way in: a stored outline, a stale paint or edit, a flat ink cap, an ink dash.
fn lossy_rows() -> Vec<(Legacy, bool)> {
    let mut rows = Vec::new();
    let mut preset_outline = legacy(ShapeKind::Ellipse);
    preset_outline.extra.preset = Some(("cloud".into(), Vec::new()));
    preset_outline.freeform = Some(Freeform {
        alpha: 0.4,
        ..freeform(vec![path(&[[0.0, 0.0], [5.0, 5.0], [0.0, 5.0]], true)])
    });
    preset_outline.stroke = Some(RED);
    rows.push((preset_outline, false));
    let mut changed = legacy(ShapeKind::Rectangle);
    changed.stroke = Some(BLUE);
    changed.extra.outline_fill = Some(gradient([BLUE, RED, BLUE]));
    rows.push((changed, false));
    let mut highlighter = legacy(ShapeKind::Freeform);
    highlighter.freeform = Some(Freeform::ink(
        InkTool::Highlighter,
        20.0,
        5.0,
        vec![[0.0, 0.0], [20.0, 5.0]],
    ));
    highlighter.stroke = Some(Rgb(255, 255, 0));
    rows.push((highlighter.clone(), false));
    let mut dashed_ink = highlighter;
    dashed_ink.extra.dash = LineDash::Dash;
    rows.push((dashed_ink, false));
    let (f, edits) = straight_polygon();
    let mut polygon = legacy(ShapeKind::Freeform);
    polygon.freeform = Some(f);
    polygon.extra.edit_paths = edits;
    polygon.stroke = Some(RED);
    rows.push((polygon, false));
    let (mut f, edits) = curved();
    f.paths[0].pts[3][0] += 0.5;
    let mut stale = legacy(ShapeKind::Freeform);
    stale.freeform = Some(f);
    stale.extra.edit_paths = edits;
    rows.push((stale, false));
    let mut odd_alpha = legacy(ShapeKind::Freeform);
    odd_alpha.freeform = Some(Freeform {
        alpha: 0.123_456_7,
        ..freeform(vec![path(&[[0.0, 0.0], [1.0, 1.0]], false)])
    });
    odd_alpha.stroke = Some(RED);
    rows.push((odd_alpha, false));
    let mut big_corner = legacy(ShapeKind::Rectangle);
    big_corner.extra.corner = Some(20_000);
    rows.push((big_corner, false));
    rows
}

// ---- sanitized ----

/// A shape past every limit, with every kind of bad number.
fn hostile() -> Shape {
    let mut fills: Vec<Layer> = (0..40).map(|_| Layer::of(solid(RED, 250.0))).collect();
    fills.insert(0, Layer::of(picture("")));
    Shape {
        geometry: Geometry::Network(Arc::new(Network {
            size: [f32::INFINITY, -5.0],
            vertices: vec![
                Vertex {
                    at: [0.0, 0.0],
                    kind: NodeKind::Smooth,
                    corner: Some(f32::NAN),
                },
                Vertex {
                    at: [f32::NAN, 0.0],
                    kind: NodeKind::Corner,
                    corner: None,
                },
                Vertex {
                    at: [3.0e6, -2.0e6],
                    kind: NodeKind::Corner,
                    corner: Some(-1.0),
                },
                Vertex {
                    at: [5.0, 5.0],
                    kind: NodeKind::Corner,
                    corner: None,
                },
            ],
            segments: vec![
                Segment {
                    a: 0,
                    b: 1,
                    ..Segment::default()
                },
                Segment {
                    a: 0,
                    b: 2,
                    ta: [f32::NAN, 7.0e6],
                    ..Segment::default()
                },
                Segment {
                    a: 2,
                    b: 9,
                    ..Segment::default()
                },
                Segment {
                    a: 2,
                    b: 3,
                    ..Segment::default()
                },
                Segment {
                    a: 3,
                    b: 0,
                    ..Segment::default()
                },
            ],
            regions: vec![Region {
                loops: vec![vec![0, 1, 2, 3], vec![0, 9]],
                rule: FillRule::EvenOdd,
                fills: Some(vec![Layer::of(picture(""))]),
            }],
            rule: FillRule::NonZero,
            source: Some(Arc::from("x".repeat(MAX_SOURCE_BYTES + 1))),
        })),
        fills,
        stroke: Stroke {
            paints: vec![Layer::of(gradient([RED, RED, RED]))],
            width: f64::NAN,
            miter: 0.0,
            ..Stroke::default()
        },
        corners: Corners {
            radius: -3.0,
            each: Some([1.0, 2.0, 3.0, 4.0]),
            smoothing: 3.0,
        },
        effects: ShapeEffects {
            soft_edge: Some(f32::INFINITY),
            ..ShapeEffects::default()
        },
    }
}

#[test]
fn sanitized_holds_a_shape_to_its_limits() {
    let s = hostile().sanitized();
    let Geometry::Network(n) = &s.geometry else {
        panic!("a smooth point keeps the network");
    };
    assert_eq!(n.size, [0.0, 0.0]);
    // The NaN vertex goes with its segment and its loop entry; the loop naming a missing vertex goes whole.
    assert_eq!(
        n.vertices,
        [
            Vertex {
                at: [0.0, 0.0],
                kind: NodeKind::Smooth,
                corner: None,
            },
            Vertex {
                at: [1.0e6, -1.0e6],
                kind: NodeKind::Corner,
                corner: Some(0.0),
            },
            Vertex {
                at: [5.0, 5.0],
                kind: NodeKind::Corner,
                corner: None,
            },
        ]
    );
    assert_eq!(
        n.segments,
        [
            Segment {
                a: 0,
                b: 1,
                ta: [0.0, 1.0e6],
                ..Segment::default()
            },
            Segment {
                a: 1,
                b: 2,
                ..Segment::default()
            },
            Segment {
                a: 2,
                b: 0,
                ..Segment::default()
            },
        ]
    );
    assert_eq!(n.regions[0].loops, [vec![0, 1, 2]]);
    assert_eq!(
        n.regions[0].fills,
        Some(Vec::new()),
        "a picture with no key is refused"
    );
    assert_eq!(n.source, None);
    assert_eq!(s.fills.len(), MAX_LAYERS);
    assert_eq!(s.fills[0], Layer::of(solid(RED, 100.0)));
    assert_eq!(s.stroke.paints, [Layer::of(gradient([RED, RED, RED]))]);
    assert_eq!((s.stroke.width, s.stroke.miter), (0.0, 1.0));
    assert_eq!(
        s.corners,
        Corners {
            radius: 0.0,
            each: None,
            smoothing: 1.0,
        }
    );
    assert_eq!(s.effects, ShapeEffects::default());
}

#[test]
fn sanitized_holds_counts_and_shares_in_range() {
    let cases = [
        (
            Geometry::Polygon { sides: 1 },
            Geometry::Polygon { sides: 3 },
        ),
        (
            Geometry::Polygon { sides: 200 },
            Geometry::Polygon { sides: 60 },
        ),
        (
            Geometry::Star {
                points: 0,
                inner: 2.0,
            },
            Geometry::Star {
                points: 3,
                inner: 1.0,
            },
        ),
        (
            Geometry::Star {
                points: 61,
                inner: f32::NAN,
            },
            Geometry::Star {
                points: 60,
                inner: STAR5_INNER,
            },
        ),
        (
            Geometry::Ellipse(Sweep {
                start: f32::NAN,
                sweep: 2.0e6,
                inner: -1.0,
            }),
            Geometry::Ellipse(Sweep {
                start: 0.0,
                sweep: 1.0e6,
                inner: 0.0,
            }),
        ),
    ];
    for (geometry, want) in cases {
        let s = Shape {
            geometry,
            ..Shape::default()
        };
        assert_eq!(s.sanitized().geometry, want);
    }
    // Per-corner radii stay on a Rect.
    let each = Corners {
        each: Some([1.0, 2.0, 3.0, 4.0]),
        ..Corners::default()
    };
    let rect = Shape {
        corners: each,
        ..Shape::default()
    };
    assert_eq!(rect.sanitized().corners, each);
}

#[test]
fn sanitized_cuts_lines_at_their_limits() {
    let long = path(&vec![[1.0, 2.0]; MAX_LINE_POINTS + 10], false);
    let mut paths = vec![long; 9];
    paths.extend((0..MAX_LINE_PATHS).map(|_| path(&[[0.0, 0.0]], false)));
    let s = Shape {
        geometry: lines(paths),
        ..Shape::default()
    }
    .sanitized();
    let Geometry::Lines(l) = &s.geometry else {
        panic!("lines stay lines");
    };
    // Eight whole paths are 1,280,000 points, so the ninth keeps none and every later path goes.
    assert_eq!(l.paths.len(), 9);
    assert!(
        l.paths[..8].iter().all(|p| p.pts.len() == MAX_LINE_POINTS),
        "each path cut to 160,000"
    );
    assert_eq!(l.paths[8].pts.len(), 0);
    let many = Shape {
        geometry: lines(vec![path(&[[f32::NAN, 0.0], [2.0e6, 1.0]], true); 300]),
        ..Shape::default()
    }
    .sanitized();
    let Geometry::Lines(l) = &many.geometry else {
        panic!("lines stay lines");
    };
    assert_eq!(l.paths.len(), MAX_LINE_PATHS);
    assert_eq!(l.paths[0], path(&[[1.0e6, 1.0]], true));
}

#[test]
fn sanitized_cuts_a_network_at_its_limits() {
    let mut vertices = vec![Vertex::default(); MAX_VERTICES + 1];
    vertices[0].kind = NodeKind::Smooth;
    let network = Network {
        vertices,
        segments: vec![seg(0, 1), seg(0, MAX_VERTICES as u32)],
        regions: vec![
            Region {
                loops: vec![vec![0, 1]],
                ..Region::default()
            };
            MAX_REGIONS + 1
        ],
        ..Network::default()
    };
    let s = Shape {
        geometry: Geometry::Network(Arc::new(network)),
        ..Shape::default()
    }
    .sanitized();
    let Geometry::Network(n) = &s.geometry else {
        panic!("a smooth point keeps the network");
    };
    assert_eq!(n.vertices.len(), MAX_VERTICES);
    assert_eq!(
        n.segments,
        [seg(0, 1)],
        "the segment that names the vertex the limit cut goes"
    );
    assert_eq!(n.regions.len(), MAX_REGIONS);
}

#[test]
fn sanitized_is_idempotent() {
    let mut shapes = vec![hostile(), Shape::default()];
    shapes.extend(
        whole_rows()
            .iter()
            .chain(&lossy_rows())
            .map(|(x, _)| read(x).0),
    );
    shapes.push(Shape {
        geometry: lines(vec![path(&[[f32::NAN, 1.0], [3.0e6, 2.0]], false); 300]),
        ..Shape::default()
    });
    shapes.extend([many_adjusts(), broken_loops(), long_dash()]);
    for shape in shapes {
        let once = shape.sanitized();
        assert_eq!(once.clone().sanitized(), once);
    }
}

// ---- the one-form rule ----

fn corner(at: [f32; 2]) -> Vertex {
    Vertex {
        at,
        kind: NodeKind::Corner,
        corner: None,
    }
}

fn seg(a: u32, b: u32) -> Segment {
    Segment {
        a,
        b,
        ..Segment::default()
    }
}

/// An open chain listed out of order (2 to 0 to 1), a closed triangle walked 3, 5, 4, and a lone vertex.
fn straight_network() -> Network {
    Network {
        size: [100.0, 100.0],
        vertices: (0..7)
            .map(|i| corner([i as f32, 10.0 * i as f32]))
            .collect(),
        segments: vec![seg(0, 1), seg(4, 3), seg(2, 0), seg(3, 5), seg(5, 4)],
        ..Network::default()
    }
}

fn sanitized_geometry(n: Network) -> Geometry {
    Shape {
        geometry: Geometry::Network(Arc::new(n)),
        ..Shape::default()
    }
    .sanitized()
    .geometry
}

#[test]
fn a_network_of_straight_chains_sanitizes_to_lines_with_its_direction_kept() {
    let at = |i: u32| [i as f32, 10.0 * i as f32];
    let want = lines(vec![
        path(&[at(2), at(0), at(1)], false),
        path(&[at(3), at(5), at(4)], true),
        path(&[at(6)], false),
    ]);
    assert_eq!(sanitized_geometry(straight_network()), want);
    // The default regions said out loud, one loop the other way round: still what Lines says.
    let mut said = straight_network();
    said.regions = vec![Region {
        loops: vec![vec![4, 5, 3]],
        ..Region::default()
    }];
    assert_eq!(sanitized_geometry(said), want);
}

#[test]
fn a_network_lines_cannot_say_stays_a_network() {
    let mut curve = straight_network();
    curve.segments[0].ta = [5.0, 0.0];
    let mut branch = straight_network();
    branch.segments.push(seg(1, 6));
    branch.segments.push(seg(1, 3));
    let mut bare = straight_network();
    bare.segments[3].bare = true;
    let mut own_corner = straight_network();
    own_corner.vertices[4].corner = Some(3.0);
    let mut smooth = straight_network();
    smooth.vertices[0].kind = NodeKind::Smooth;
    // Two closed chains, one of them listed as a region: the other is left unfilled.
    let mut unfilled = straight_network();
    unfilled
        .vertices
        .extend([corner([50.0, 0.0]), corner([60.0, 0.0])]);
    unfilled.segments.extend([seg(7, 8), seg(8, 7)]);
    unfilled.regions = vec![Region {
        loops: vec![vec![3, 5, 4]],
        ..Region::default()
    }];
    let mut holed = straight_network();
    holed.vertices.extend([
        corner([50.0, 0.0]),
        corner([60.0, 0.0]),
        corner([55.0, 5.0]),
    ]);
    holed.segments.extend([seg(7, 8), seg(8, 9), seg(9, 7)]);
    holed.regions = vec![Region {
        loops: vec![vec![3, 5, 4], vec![7, 8, 9]],
        ..Region::default()
    }];
    let mut opposed = straight_network();
    opposed.segments[2] = seg(0, 2);
    let mut even_odd = straight_network();
    even_odd.rule = FillRule::EvenOdd;
    let mut sourced = straight_network();
    sourced.source = Some(Arc::from("<a:custGeom/>"));
    for (case, n) in [
        ("a curve", curve),
        ("a branch", branch),
        ("a bare segment", bare),
        ("a vertex corner", own_corner),
        ("a smooth point", smooth),
        ("an unfilled closed chain", unfilled),
        ("a region of two loops", holed),
        ("a chain running both ways", opposed),
        ("the even-odd rule", even_odd),
        ("a source", sourced),
    ] {
        let want = Geometry::Network(Arc::new(n.clone()));
        assert_eq!(sanitized_geometry(n), want, "{case}");
    }
}

// ---- pictures ----

#[test]
fn media_finds_a_picture_in_a_fill_a_stroke_paint_and_a_region() {
    let network = Network {
        regions: vec![Region {
            loops: Vec::new(),
            rule: FillRule::NonZero,
            fills: Some(vec![
                Layer::of(solid(RED, 0.0)),
                Layer::of(picture("c.png")),
            ]),
        }],
        vertices: vec![Vertex {
            kind: NodeKind::Smooth,
            ..Vertex::default()
        }],
        ..Network::default()
    };
    let mut shape = Shape {
        geometry: Geometry::Network(Arc::new(network)),
        fills: vec![Layer::of(picture("a.png")), Layer::of(solid(BLUE, 0.0))],
        stroke: Stroke {
            paints: vec![Layer::of(picture("b.png"))],
            ..Stroke::default()
        },
        ..Shape::default()
    };
    assert_eq!(
        shape.media().collect::<Vec<_>>(),
        ["a.png", "b.png", "c.png"]
    );
    shape.media_mut(&mut |key: &mut String| key.insert_str(0, "new-"));
    assert_eq!(
        shape.media().collect::<Vec<_>>(),
        ["new-a.png", "new-b.png", "new-c.png"]
    );
}

#[test]
fn renaming_leaves_a_network_with_no_region_picture_shared() {
    let network = Arc::new(Network {
        vertices: vec![Vertex {
            kind: NodeKind::Smooth,
            ..Vertex::default()
        }],
        ..Network::default()
    });
    let mut shape = Shape {
        geometry: Geometry::Network(Arc::clone(&network)),
        fills: vec![Layer::of(picture("a.png"))],
        ..Shape::default()
    };
    shape.media_mut(&mut |key: &mut String| key.push('2'));
    assert_eq!(shape.media().collect::<Vec<_>>(), ["a.png2"]);
    let Geometry::Network(n) = &shape.geometry else {
        panic!("still a network");
    };
    assert!(
        Arc::ptr_eq(n, &network),
        "no copy of a network with nothing to rename"
    );
}

// ---- kinds, names and the stored form ----

#[test]
fn a_geometry_s_kind_is_the_nearest_native_one() {
    let rows = [
        (preset("hexagon", &[]), ShapeKind::Rectangle),
        (preset("star7", &[]), ShapeKind::Star),
        (
            preset("wedgeRoundRectCallout", &[]),
            ShapeKind::RoundedRectangle,
        ),
        (Geometry::Rect, ShapeKind::Rectangle),
        (Geometry::Ellipse(Sweep::WHOLE), ShapeKind::Ellipse),
        (Geometry::Polygon { sides: 3 }, ShapeKind::Triangle),
        (Geometry::Polygon { sides: 4 }, ShapeKind::Diamond),
        (Geometry::Polygon { sides: 6 }, ShapeKind::Rectangle),
        (
            Geometry::Star {
                points: 5,
                inner: STAR5_INNER,
            },
            ShapeKind::Star,
        ),
        (lines(Vec::new()), ShapeKind::Freeform),
        (
            Geometry::Network(Arc::new(Network::default())),
            ShapeKind::Freeform,
        ),
    ];
    for (geometry, kind) in rows {
        assert_eq!(geometry.kind(), kind, "{geometry:?}");
    }
}

#[test]
fn a_preset_name_is_one_to_forty_letters_and_digits() {
    assert!(PresetName::new("").is_none());
    assert!(PresetName::new("round Rect").is_none());
    assert!(PresetName::new(&"a".repeat(41)).is_none());
    assert_eq!(PresetName::rect().as_str(), "rect");
    let err = serde_json::from_str::<PresetName>(r#""not a preset""#)
        .expect_err("a space is no letter or digit")
        .to_string();
    assert!(
        err.contains("`not a preset` is not a preset shape name (1 to 40 letters and digits)"),
        "{err}"
    );
}

#[test]
fn a_geometry_reads_with_its_tag_anywhere() {
    let shape: Shape = serde_json::from_str(r#"{"geometry":{"sides":5,"type":"polygon"}}"#)
        .expect("the tag after the fields");
    assert_eq!(shape.geometry, Geometry::Polygon { sides: 5 });
    let err = serde_json::from_str::<Shape>(r#"{"geometry":{"type":"blob"}}"#)
        .expect_err("no such geometry")
        .to_string();
    assert!(err.contains("unknown variant `blob`"), "{err}");
}

#[test]
fn every_shape_round_trips_through_its_stored_form() {
    let mut shapes: Vec<Shape> = whole_rows()
        .iter()
        .chain(&lossy_rows())
        .map(|(x, _)| read(x).0)
        .collect();
    shapes.extend(
        [
            Geometry::Polygon { sides: 7 },
            Geometry::Star {
                points: 12,
                inner: 0.5,
            },
            Geometry::Ellipse(Sweep {
                start: 30.0,
                sweep: 270.0,
                inner: 0.25,
            }),
        ]
        .map(|geometry| Shape {
            geometry,
            corners: Corners {
                radius: 3.0,
                each: None,
                smoothing: 0.6,
            },
            ..Shape::default()
        }),
    );
    shapes.push(pinned());
    shapes.push(hostile().sanitized());
    for shape in shapes {
        let json = serde_json::to_string(&shape).expect("a shape writes");
        assert!(json.starts_with(r#"{"geometry":{"type":"#), "{json}");
        assert_eq!(
            serde_json::from_str::<Shape>(&json).ok(),
            Some(shape),
            "{json}"
        );
    }
}

/// One shape that names every field of the model with no `..`.
fn pinned() -> Shape {
    let pattern = Fill::Pattern(PatternFill {
        preset: "pct50".into(),
        fg: crate::props::Color::Rgb(Rgb(0, 0, 0)),
        bg: crate::props::Color::Rgb(Rgb(255, 255, 255)),
    });
    let picture = Fill::Picture(Arc::new(PictureFill {
        media: "p.png".into(),
        tile: true,
        transparency: 25.0,
        rot_with_shape: false,
        size: [8.0, 6.0],
        fit: Fit::Fill,
        scale: 2.0,
        adjust: PaintAdjust {
            contrast: 0.5,
            ..PaintAdjust::default()
        },
    }));
    let stops = vec![
        GradStop {
            pos: 0.0,
            color: crate::props::Color::Rgb(Rgb(0, 0, 0)),
            transparency: 0.0,
        },
        GradStop {
            pos: 100.0,
            color: crate::props::Color::Rgb(Rgb(255, 255, 255)),
            transparency: 0.0,
        },
    ];
    let gradient = |kind: GradientKind| {
        Fill::Gradient(Arc::new(Gradient {
            stops: stops.clone(),
            kind,
            tile: None,
            rot_with_shape: true,
            flip: GradientFlip::None,
        }))
    };
    Shape {
        geometry: Geometry::Network(Arc::new(Network {
            size: [100.0, 50.0],
            vertices: vec![
                Vertex {
                    at: [0.0, 0.0],
                    kind: NodeKind::Corner,
                    corner: Some(2.0),
                },
                Vertex {
                    at: [100.0, 0.0],
                    kind: NodeKind::Smooth,
                    corner: None,
                },
                Vertex {
                    at: [50.0, 50.0],
                    kind: NodeKind::Straight,
                    corner: None,
                },
            ],
            segments: vec![
                Segment {
                    a: 0,
                    b: 1,
                    ta: [10.0, 0.0],
                    tb: [-10.0, 0.0],
                    bare: false,
                },
                Segment {
                    a: 1,
                    b: 2,
                    ta: [0.0, 0.0],
                    tb: [0.0, 0.0],
                    bare: true,
                },
                Segment {
                    a: 2,
                    b: 0,
                    ta: [0.0, 0.0],
                    tb: [0.0, 0.0],
                    bare: false,
                },
            ],
            regions: vec![Region {
                loops: vec![vec![0, 1, 2]],
                rule: FillRule::EvenOdd,
                fills: Some(vec![Layer {
                    paint: pattern,
                    blend: Blend::Multiply,
                    hidden: true,
                    opacity: 1.0,
                    bind: Bind::default(),
                }]),
            }],
            rule: FillRule::NonZero,
            source: Some(Arc::from("<a:custGeom/>")),
        })),
        fills: vec![
            Layer {
                paint: Fill::Solid {
                    color: crate::props::Color::Rgb(Rgb(1, 2, 3)),
                    transparency: 0.0,
                },
                blend: Blend::Normal,
                hidden: false,
                opacity: 1.0,
                bind: Bind::default(),
            },
            Layer {
                paint: picture,
                blend: Blend::Screen,
                hidden: false,
                opacity: 1.0,
                bind: Bind(BTreeMap::from([
                    ("style".to_owned(), "s1".to_owned()),
                    ("stop.0".to_owned(), "v2".to_owned()),
                ])),
            },
        ],
        stroke: Stroke {
            paints: vec![
                Layer {
                    paint: Fill::Solid {
                        color: crate::props::Color::Rgb(Rgb(255, 0, 0)),
                        transparency: 50.0,
                    },
                    blend: Blend::Normal,
                    hidden: false,
                    opacity: 0.5,
                    bind: Bind::default(),
                },
                Layer {
                    paint: gradient(GradientKind::Linear {
                        angle: 90.0,
                        scaled: false,
                    }),
                    blend: Blend::Normal,
                    hidden: false,
                    opacity: 1.0,
                    bind: Bind::default(),
                },
                Layer {
                    paint: gradient(GradientKind::Angular {
                        angle: 30.0,
                        focus: [0.0; 4],
                    }),
                    blend: Blend::Normal,
                    hidden: false,
                    opacity: 1.0,
                    bind: Bind::default(),
                },
                Layer {
                    paint: gradient(GradientKind::Diamond {
                        focus: [10.0, 20.0, 30.0, 40.0],
                    }),
                    blend: Blend::Normal,
                    hidden: false,
                    opacity: 1.0,
                    bind: Bind::default(),
                },
            ],
            width: 1.5,
            position: StrokePosition::Inside,
            join: Join::Miter,
            miter: 4.0,
            cap: LineCap::Round,
            dash: LineDash::Dash,
            start: LineEnd::Arrow,
            end: LineEnd::None,
        },
        corners: Corners {
            radius: 4.0,
            each: None,
            smoothing: 0.6,
        },
        effects: ShapeEffects {
            shadow: None,
            glow: None,
            soft_edge: Some(3.0),
            inner_shadow: None,
            reflection: None,
            bevel: None,
            rotation: None,
        },
    }
}

/// The guard on the model (design, "Types"). A `Shape` sits inside three stored forms and three wire forms, and a board
/// register's value is the serde form of the field it holds, so a change to the model's fields, variants or serde names
/// bumps all six: `SCHEMA_VERSION` (doc/src/schema.rs), `VERSION` in collab/src/doc/mod.rs, `VERSION` in
/// slides/src/form.rs, `VERSION` in collab/src/deck/mod.rs, `VERSION` in board/src/store/form.rs and `VERSION` in
/// collab/src/board.rs. A new field stops this compiling (the literals name every field), a new variant stops the matches
/// below compiling, and a rename fails the comparison.
#[test]
fn the_stored_form_of_a_shape_is_pinned() {
    let shape = pinned();
    let want = concat!(
        r#"{"geometry":{"type":"network","size":[100.0,50.0],"#,
        r#""vertices":[{"at":[0.0,0.0],"kind":"corner","corner":2.0},{"at":[100.0,0.0],"kind":"smooth","corner":null},"#,
        r#"{"at":[50.0,50.0],"kind":"straight","corner":null}],"#,
        r#""segments":[{"a":0,"b":1,"ta":[10.0,0.0],"tb":[-10.0,0.0],"bare":false},"#,
        r#"{"a":1,"b":2,"ta":[0.0,0.0],"tb":[0.0,0.0],"bare":true},"#,
        r#"{"a":2,"b":0,"ta":[0.0,0.0],"tb":[0.0,0.0],"bare":false}],"#,
        r#""regions":[{"loops":[[0,1,2]],"rule":"evenOdd","fills":[{"paint":{"type":"pattern","preset":"pct50","#,
        r#""fg":[0,0,0],"bg":[255,255,255]},"blend":"multiply","hidden":true}]}],"#,
        r#""rule":"nonZero","source":"<a:custGeom/>"},"#,
        r#""fills":[{"paint":[1,2,3],"blend":"normal","hidden":false},"#,
        r#"{"paint":{"type":"picture","media":"p.png","tile":true,"transparency":25.0,"rotWithShape":false,"size":[8.0,6.0],"#,
        r#""fit":{"mode":"fill"},"scale":2.0,"adjust":{"contrast":0.5}},"#,
        r#""blend":"screen","hidden":false,"bind":{"stop.0":"v2","style":"s1"}}],"#,
        r#""stroke":{"paints":[{"paint":{"type":"solid","color":[255,0,0],"transparency":50.0},"blend":"normal","hidden":false,"#,
        r#""opacity":0.5},"#,
        r#"{"paint":{"type":"gradient","stops":[{"pos":0.0,"color":[0,0,0],"transparency":0.0},"#,
        r#"{"pos":100.0,"color":[255,255,255],"transparency":0.0}],"kind":{"type":"linear","angle":90.0,"scaled":false},"#,
        r#""rotWithShape":true},"blend":"normal","hidden":false},"#,
        r#"{"paint":{"type":"gradient","stops":[{"pos":0.0,"color":[0,0,0],"transparency":0.0},"#,
        r#"{"pos":100.0,"color":[255,255,255],"transparency":0.0}],"kind":{"type":"angular","angle":30.0,"focus":[0.0,0.0,0.0,0.0]},"#,
        r#""rotWithShape":true},"blend":"normal","hidden":false},"#,
        r#"{"paint":{"type":"gradient","stops":[{"pos":0.0,"color":[0,0,0],"transparency":0.0},"#,
        r#"{"pos":100.0,"color":[255,255,255],"transparency":0.0}],"kind":{"type":"diamond","focus":[10.0,20.0,30.0,40.0]},"#,
        r#""rotWithShape":true},"blend":"normal","hidden":false}],"#,
        r#""width":1.5,"position":"inside","join":"miter","miter":4.0,"cap":"round","dash":"dash","start":"arrow","end":"none"},"#,
        r#""corners":{"radius":4.0,"each":null,"smoothing":0.6},"effects":{"softEdge":3.0}}"#,
    );
    assert_eq!(serde_json::to_string(&shape).expect("a shape writes"), want);
    assert_eq!(
        serde_json::from_str::<Shape>(want).expect("it reads back"),
        shape
    );

    // Every variant of the model's enums by its stored name, each matched with no wildcard arm.
    let geometry = |g: &Geometry| match g {
        Geometry::Preset(_) => r#"{"type":"preset","name":"heart","adjust":[["adj",3]]}"#,
        Geometry::Rect => r#"{"type":"rect"}"#,
        Geometry::Ellipse(_) => r#"{"type":"ellipse","start":0.0,"sweep":360.0,"inner":0.0}"#,
        Geometry::Polygon { .. } => r#"{"type":"polygon","sides":6}"#,
        Geometry::Star { .. } => r#"{"type":"star","points":5,"inner":0.5}"#,
        Geometry::Lines(_) => {
            r#"{"type":"lines","size":[2.0,3.0],"paths":[{"pts":[[1.0,2.0]],"closed":true}],"ink":{"tool":"pencil","order":7}}"#
        }
        Geometry::Network(_) => {
            r#"{"type":"network","size":[0.0,0.0],"vertices":[],"segments":[],"regions":[],"rule":"evenOdd","source":null}"#
        }
    };
    let geometries = [
        preset("heart", &[("adj", 3)]),
        Geometry::Rect,
        Geometry::Ellipse(Sweep::WHOLE),
        Geometry::Polygon { sides: 6 },
        Geometry::Star {
            points: 5,
            inner: 0.5,
        },
        Geometry::Lines(Arc::new(Lines {
            size: [2.0, 3.0],
            paths: vec![path(&[[1.0, 2.0]], true)],
            ink: Some(InkMark {
                tool: InkTool::Pencil,
                order: Some(7),
            }),
        })),
        Geometry::Network(Arc::new(Network {
            rule: FillRule::EvenOdd,
            ..Network::default()
        })),
    ];
    for g in geometries {
        assert_eq!(
            serde_json::to_string(&g).expect("a geometry writes"),
            geometry(&g)
        );
    }
    let names = |json: Vec<String>| json.join(" ");
    let blend = |b: Blend| match b {
        Blend::Normal
        | Blend::Multiply
        | Blend::Screen
        | Blend::Overlay
        | Blend::Darken
        | Blend::Lighten
        | Blend::ColorDodge
        | Blend::ColorBurn
        | Blend::HardLight
        | Blend::SoftLight
        | Blend::Difference
        | Blend::Exclusion
        | Blend::Hue
        | Blend::Saturation
        | Blend::Color
        | Blend::Luminosity => serde_json::to_string(&b).expect("a blend writes"),
    };
    let blends = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Screen,
        Blend::Overlay,
        Blend::Darken,
        Blend::Lighten,
        Blend::ColorDodge,
        Blend::ColorBurn,
        Blend::HardLight,
        Blend::SoftLight,
        Blend::Difference,
        Blend::Exclusion,
        Blend::Hue,
        Blend::Saturation,
        Blend::Color,
        Blend::Luminosity,
    ];
    assert_eq!(
        names(blends.map(blend).to_vec()),
        concat!(
            r#""normal" "multiply" "screen" "overlay" "darken" "lighten" "colorDodge" "colorBurn" "hardLight" "#,
            r#""softLight" "difference" "exclusion" "hue" "saturation" "color" "luminosity""#,
        )
    );
    let kind = |k: GradientKind| match k {
        GradientKind::Linear { .. }
        | GradientKind::Path { .. }
        | GradientKind::Angular { .. }
        | GradientKind::Diamond { .. } => serde_json::to_string(&k).expect("a kind writes"),
    };
    let kinds = [
        GradientKind::Linear {
            angle: 0.0,
            scaled: true,
        },
        GradientKind::Path {
            shape: crate::fill::PathShape::Circle,
            focus: [0.0; 4],
        },
        GradientKind::Angular {
            angle: 0.0,
            focus: [0.0; 4],
        },
        GradientKind::Diamond { focus: [0.0; 4] },
    ];
    assert_eq!(
        names(kinds.map(kind).to_vec()),
        concat!(
            r#"{"type":"linear","angle":0.0,"scaled":true} {"type":"path","shape":"circle","focus":[0.0,0.0,0.0,0.0]} "#,
            r#"{"type":"angular","angle":0.0,"focus":[0.0,0.0,0.0,0.0]} {"type":"diamond","focus":[0.0,0.0,0.0,0.0]}"#,
        )
    );
    let fit = |f: Fit| match f {
        Fit::Stretch | Fit::Fill | Fit::Fit | Fit::Crop { .. } => {
            serde_json::to_string(&f).expect("a fit writes")
        }
    };
    let fits = [
        Fit::Stretch,
        Fit::Fill,
        Fit::Fit,
        Fit::Crop {
            rect: [1.0, 2.0, 3.0, 4.0],
        },
    ];
    assert_eq!(
        names(fits.map(fit).to_vec()),
        r#"{"mode":"stretch"} {"mode":"fill"} {"mode":"fit"} {"mode":"crop","rect":[1.0,2.0,3.0,4.0]}"#
    );
    let rule = |r: FillRule| match r {
        FillRule::NonZero | FillRule::EvenOdd => serde_json::to_string(&r).expect("a rule writes"),
    };
    let position = |p: StrokePosition| match p {
        StrokePosition::Center | StrokePosition::Inside | StrokePosition::Outside => {
            serde_json::to_string(&p).expect("a position writes")
        }
    };
    let join = |j: Join| match j {
        Join::Round | Join::Bevel | Join::Miter => {
            serde_json::to_string(&j).expect("a join writes")
        }
    };
    let end = |e: LineEnd| match e {
        LineEnd::None | LineEnd::Arrow => serde_json::to_string(&e).expect("an end writes"),
    };
    let mut written = vec![
        rule(FillRule::NonZero),
        rule(FillRule::EvenOdd),
        position(StrokePosition::Center),
        position(StrokePosition::Inside),
        position(StrokePosition::Outside),
        join(Join::Round),
        join(Join::Bevel),
        join(Join::Miter),
    ];
    written.extend([end(LineEnd::None), end(LineEnd::Arrow)]);
    assert_eq!(
        names(written),
        r#""nonZero" "evenOdd" "center" "inside" "outside" "round" "bevel" "miter" "none" "arrow""#
    );
    // The defaults the brief sets: Round with a mitre limit of 4; every other one the type's zero.
    assert_eq!(
        (Join::default(), Stroke::default().miter),
        (Join::Round, 4.0)
    );
    assert_eq!(
        serde_json::to_string(&Shape::default()).expect("a shape writes"),
        concat!(
            r#"{"geometry":{"type":"rect"},"fills":[],"stroke":{"paints":[],"width":0.0,"position":"center","#,
            r#""join":"round","miter":4.0,"cap":"flat","dash":"solid","start":"none","end":"none"},"#,
            r#""corners":{"radius":0.0,"each":null,"smoothing":0.0},"effects":{}}"#,
        )
    );
    let color = |c: Color| match c {
        Color::Rgb(_) | Color::Theme(_) => serde_json::to_string(&c).expect("a colour writes"),
    };
    let colors = [
        Color::Rgb(Rgb(1, 2, 3)),
        Color::Theme(ThemeColor {
            slot: ThemeSlot::Accent1,
            mods: ColorMods::default(),
        }),
    ];
    assert_eq!(
        names(colors.map(color).to_vec()),
        r#"[1,2,3] {"slot":"accent1"}"#
    );
}

// ---- bindings ----

fn slots(pairs: &[(&str, &str)]) -> Bind {
    Bind(
        pairs
            .iter()
            .map(|(slot, id)| (slot.to_string(), id.to_string()))
            .collect(),
    )
}

/// Every paint layer of `shape`: its fills, its stroke's paints and a network region's fills.
fn every_layer(shape: &mut Shape) -> Vec<&mut Layer> {
    let mut all: Vec<&mut Layer> = shape
        .fills
        .iter_mut()
        .chain(&mut shape.stroke.paints)
        .collect();
    if let Geometry::Network(n) = &mut shape.geometry {
        for r in &mut Arc::make_mut(n).regions {
            all.extend(r.fills.iter_mut().flatten());
        }
    }
    all
}

/// [`pinned`] with no layer bound: two fills, four stroke paints and one region fill.
fn pinned_unbound() -> Shape {
    let mut shape = pinned();
    let layers = every_layer(&mut shape);
    assert_eq!(layers.len(), 7, "pinned holds seven layers");
    for layer in layers {
        layer.bind = Bind::default();
    }
    shape
}

#[test]
fn a_binding_of_any_value_reads_as_a_layer_and_never_fails_its_list() {
    let shape: Shape = serde_json::from_str(concat!(
        r#"{"fills":[{"paint":[1,2,3],"bind":5},{"paint":[1,2,3],"bind":null},{"paint":[1,2,3],"bind":[1]},"#,
        r#"{"paint":[1,2,3],"bind":"x"},{"paint":[1,2,3],"bind":{"color":"a1","x":7}}]}"#,
    ))
    .expect("the shape reads");
    let binds: Vec<&Bind> = shape.fills.iter().map(|l| &l.bind).collect();
    let none = Bind::default();
    assert_eq!(
        binds,
        [&none, &none, &none, &none, &slots(&[("color", "a1")])]
    );
}

#[test]
fn a_slot_no_build_knows_survives_a_read_and_a_write() {
    let json = r#"{"paint":[1,2,3],"blend":"normal","hidden":false,"bind":{"stop.0":"v2"}}"#;
    let shape: Shape =
        serde_json::from_str(&format!(r#"{{"fills":[{json}]}}"#)).expect("the shape reads");
    assert_eq!(shape.fills[0].bind.get("stop.0"), Some("v2"));
    assert_eq!(
        serde_json::to_string(&shape.fills[0]).expect("a layer writes"),
        json
    );
}

#[test]
fn a_layers_opacity_is_written_below_one_and_reads_as_one_when_absent() {
    let half = r#"{"paint":[1,2,3],"blend":"normal","hidden":false,"opacity":0.5}"#;
    let layer: Layer = serde_json::from_str(half).expect("a layer reads");
    assert_eq!(layer.opacity, 0.5);
    assert_eq!(serde_json::to_string(&layer).expect("a layer writes"), half);
    let old: Layer = serde_json::from_str(r#"{"paint":[1,2,3]}"#).expect("an old layer reads");
    assert_eq!(old, Layer::of(solid(Rgb(1, 2, 3), 0.0)));
    assert_eq!(old.opacity, 1.0);
}

#[test]
fn sanitized_holds_a_layers_opacity_from_0_to_1() {
    for (opacity, held) in [(2.0, 1.0), (f32::NAN, 1.0), (-1.0, 0.0), (0.25, 0.25)] {
        let shape = Shape {
            fills: vec![Layer {
                opacity,
                ..Layer::of(solid(RED, 0.0))
            }],
            stroke: Stroke {
                paints: vec![Layer {
                    opacity,
                    ..Layer::of(solid(BLUE, 0.0))
                }],
                ..Stroke::default()
            },
            ..Shape::default()
        }
        .sanitized();
        assert_eq!(
            (shape.fills[0].opacity, shape.stroke.paints[0].opacity),
            (held, held),
            "{opacity}"
        );
    }
}

#[test]
fn a_layer_with_no_slot_writes_what_it_wrote_before() {
    let layer = Layer::of(Fill::Solid {
        color: crate::props::Color::Rgb(Rgb(1, 2, 3)),
        transparency: 0.0,
    });
    assert_eq!(
        serde_json::to_string(&layer).expect("a layer writes"),
        r#"{"paint":[1,2,3],"blend":"normal","hidden":false}"#
    );
}

#[test]
fn sanitized_keeps_the_first_eight_slots_that_fit_on_every_layer() {
    let mut pairs: Vec<(String, String)> = (0..10)
        .map(|i| (format!("a{i}"), format!("r{i}")))
        .collect();
    for bad_name in ["", "Color", "a_b", "abcdefghijklmnopq"] {
        pairs.push((bad_name.to_owned(), "r1".to_owned()));
    }
    for (slot, bad_id) in [
        ("a0x", String::new()),
        ("a1x", "AB12".to_owned()),
        ("a2x", "r".repeat(65)),
    ] {
        pairs.push((slot.to_owned(), bad_id));
    }
    let mut shape = pinned_unbound();
    for layer in every_layer(&mut shape) {
        layer.bind = Bind(pairs.iter().cloned().collect());
    }
    let mut once = shape.sanitized();
    let want = Bind((0..8).map(|i| (format!("a{i}"), format!("r{i}"))).collect());
    let layers = every_layer(&mut once);
    assert_eq!(layers.len(), 7, "every layer is kept");
    for layer in layers {
        assert_eq!(layer.bind, want);
    }
    assert_eq!(once.clone().sanitized(), once, "sanitizing twice");

    let longest = slots(&[("abcdefghijklmnop", &"z9".repeat(32)), ("stop.0", "v2")]);
    let mut shape = pinned_unbound();
    for layer in every_layer(&mut shape) {
        layer.bind = longest.clone();
    }
    let mut kept = shape.sanitized();
    for layer in every_layer(&mut kept) {
        assert_eq!(
            layer.bind, longest,
            "a 16 letter name and a 64 letter id fit"
        );
    }
}

#[test]
fn unbound_borrows_a_shape_with_no_slot_and_clears_every_slot_of_one_with_them() {
    let plain = pinned_unbound();
    assert!(matches!(plain.unbound(), Cow::Borrowed(_)));
    for i in 0..7 {
        let mut one = plain.clone();
        every_layer(&mut one)[i].bind = slots(&[("color", "c1"), ("style", "s1")]);
        let unbound = one.unbound();
        assert!(matches!(unbound, Cow::Owned(_)), "layer {i} is bound");
        assert_eq!(*unbound, plain, "layer {i} comes back unbound");
    }
}

// ---- the limits a raw write reaches ----

/// `shape` written as it is and read back, so the read holds it to its limits.
fn reread(shape: &Shape) -> Shape {
    let json = serde_json::to_string(shape).expect("a shape writes");
    serde_json::from_str(&json).expect("a shape reads")
}

#[test]
fn a_count_of_any_number_reads_rounded_and_held_to_its_range() {
    for (json, want) in [
        (
            r#"{"type":"polygon","sides":300}"#,
            Geometry::Polygon { sides: 60 },
        ),
        (
            r#"{"type":"polygon","sides":4.6}"#,
            Geometry::Polygon { sides: 5 },
        ),
        (
            r#"{"type":"polygon","sides":-2}"#,
            Geometry::Polygon { sides: 3 },
        ),
        (
            r#"{"type":"star","points":1e9,"inner":0.5}"#,
            Geometry::Star {
                points: 60,
                inner: 0.5,
            },
        ),
    ] {
        let shape: Shape = serde_json::from_str(&format!(r#"{{"geometry":{json}}}"#))
            .unwrap_or_else(|e| panic!("{json} reads: {e}"));
        assert_eq!(shape.geometry, want, "{json}");
    }
}

/// A preset with 25 adjust values: a bad name, a repeated name, and two values past the 32-bit range among them.
fn many_adjusts() -> Shape {
    let mut adjust = vec![
        ("adj".to_string(), 5),
        ("bad name".to_string(), 1),
        ("adj".to_string(), 7),
        ("big".to_string(), 1 << 40),
        ("small".to_string(), -(1 << 40)),
    ];
    adjust.extend((1..=20).map(|i| (format!("adj{i}"), i)));
    Shape {
        geometry: Geometry::Preset(Preset {
            name: PresetName::new("star5").expect("a preset name"),
            adjust,
        }),
        ..Shape::default()
    }
}

#[test]
fn adjust_values_read_within_what_office_writes() {
    let mut want = vec![
        ("adj".to_string(), 5),
        ("big".to_string(), i64::from(i32::MAX)),
        ("small".to_string(), i64::from(i32::MIN)),
    ];
    want.extend((1..=13).map(|i| (format!("adj{i}"), i)));
    let Geometry::Preset(p) = reread(&many_adjusts()).geometry else {
        panic!("a preset stays a preset");
    };
    assert_eq!(p.adjust, want);
}

/// A triangle with a region of three loops, two of them no loop, and a region walking the triangle the other way.
fn broken_loops() -> Shape {
    let mut vertices: Vec<Vertex> = [[0.0, 0.0], [10.0, 0.0], [5.0, 8.0], [20.0, 20.0]]
        .map(corner)
        .to_vec();
    // A smooth point keeps the network a network.
    vertices[0].kind = NodeKind::Smooth;
    Shape {
        geometry: Geometry::Network(Arc::new(Network {
            size: [20.0, 20.0],
            vertices,
            segments: vec![seg(0, 1), seg(1, 2), seg(2, 0)],
            regions: vec![
                Region {
                    loops: vec![vec![0, 1, 2], vec![0, 1, 1, 2], vec![0, 3]],
                    ..Region::default()
                },
                Region {
                    loops: vec![vec![2, 1, 0]],
                    ..Region::default()
                },
            ],
            ..Network::default()
        })),
        ..Shape::default()
    }
}

#[test]
fn a_region_loop_that_is_no_loop_is_dropped() {
    let Geometry::Network(n) = reread(&broken_loops()).geometry else {
        panic!("a smooth point keeps the network");
    };
    let loops: Vec<&Vec<Vec<u32>>> = n.regions.iter().map(|r| &r.loops).collect();
    assert_eq!(
        loops,
        [&vec![vec![0, 1, 2]], &vec![vec![2, 1, 0]]],
        "the loop naming vertex 1 twice and the one with no segment from 3 to 0 go; one walked the other way stays"
    );
}

fn long_dash() -> Shape {
    Shape {
        stroke: Stroke {
            dash: LineDash::Custom(vec![(100_000, 50_000); 65]),
            ..Stroke::default()
        },
        ..Shape::default()
    }
}

#[test]
fn a_custom_dash_reads_at_most_64_pairs() {
    assert_eq!(
        reread(&long_dash()).stroke.dash,
        LineDash::Custom(vec![(100_000, 50_000); 64])
    );
}

/// The network's one closed chain, as its edit paths flatten it.
fn legacy_path(network: Network) -> FreePath {
    let shape = Shape {
        geometry: Geometry::Network(Arc::new(network)),
        ..Shape::default()
    }
    .sanitized();
    let Geometry::Network(n) = &shape.geometry else {
        panic!("curves keep a network");
    };
    let paths: Vec<FreePath> = n.edit_paths().iter().map(EditPath::flatten).collect();
    let [only] = paths.as_slice() else {
        panic!("one chain, one path: {paths:?}");
    };
    only.clone()
}

fn passes(path: &FreePath, p: [f32; 2]) -> bool {
    path.pts
        .iter()
        .any(|q| (q[0] - p[0]).abs() < 1e-4 && (q[1] - p[1]).abs() < 1e-4)
}

#[test]
fn a_closed_chain_of_one_or_two_vertices_goes_back_closed_along_every_segment() {
    let curve = |a: u32, b: u32, ta: [f32; 2], tb: [f32; 2]| Segment {
        a,
        b,
        ta,
        tb,
        bare: false,
    };
    // Two curves, out above and back below: their midpoints (p0 + 3 p1 + 3 p2 + p3) / 8 are (10, -7.5) and (10, 7.5).
    let lens = legacy_path(Network {
        size: [20.0, 20.0],
        vertices: vec![corner([0.0, 0.0]), corner([20.0, 0.0])],
        segments: vec![
            curve(0, 1, [5.0, -10.0], [-5.0, -10.0]),
            curve(1, 0, [-5.0, 10.0], [5.0, 10.0]),
        ],
        ..Network::default()
    });
    assert!(lens.closed, "the lens closes: {lens:?}");
    assert!(
        passes(&lens, [10.0, -7.5]),
        "along the first curve: {lens:?}"
    );
    assert!(
        passes(&lens, [10.0, 7.5]),
        "along the second curve: {lens:?}"
    );
    // One segment from a vertex back to itself: its midpoint is (0, -22.5).
    let teardrop = legacy_path(Network {
        size: [40.0, 40.0],
        vertices: vec![corner([0.0, 0.0])],
        segments: vec![curve(0, 0, [30.0, -30.0], [-30.0, -30.0])],
        ..Network::default()
    });
    assert!(teardrop.closed, "the loop closes: {teardrop:?}");
    assert!(
        passes(&teardrop, [0.0, -22.5]),
        "along the loop: {teardrop:?}"
    );
}

#[test]
fn a_network_with_a_branch_goes_back_with_each_segment_once_and_a_lone_vertex_alone() {
    let at = [
        [50.0, 50.0],
        [0.0, 50.0],
        [100.0, 50.0],
        [50.0, 100.0],
        [90.0, 0.0],
    ];
    let shape = Shape {
        geometry: Geometry::Network(Arc::new(Network {
            size: [100.0, 100.0],
            vertices: at.map(corner).to_vec(),
            segments: vec![seg(1, 0), seg(0, 2), seg(0, 3)],
            ..Network::default()
        })),
        ..Shape::default()
    }
    .sanitized();
    let Geometry::Network(n) = &shape.geometry else {
        panic!("a branch keeps a network");
    };
    let edits = n.edit_paths();
    let mut sides: Vec<([f32; 2], [f32; 2])> = edits
        .iter()
        .flat_map(|e| e.nodes.windows(2).map(|w| (w[0].at, w[1].at)))
        .collect();
    sides.sort_by(|a, b| a.partial_cmp(b).expect("finite points"));
    let mut want = vec![(at[1], at[0]), (at[0], at[2]), (at[0], at[3])];
    want.sort_by(|a, b| a.partial_cmp(b).expect("finite points"));
    assert_eq!(sides, want, "each segment once, the way it runs");
    let alone: Vec<&EditPath> = edits.iter().filter(|e| e.nodes.len() == 1).collect();
    assert_eq!(alone.len(), 1, "{edits:?}");
    assert_eq!(
        alone[0].nodes[0].at, at[4],
        "the lone vertex is its own path"
    );
}

#[test]
fn a_tangent_comes_back_exactly_and_a_zero_one_gives_no_handle() {
    // 18.2 + 64 rounds to 82.199997 in f32, which is 63.999996 from 18.2; the f32 above it is exactly 64 away.
    let shape = Shape {
        geometry: Geometry::Network(Arc::new(Network {
            size: [100.0, 100.0],
            vertices: vec![corner([18.2, 0.0]), corner([100.0, 50.0])],
            segments: vec![Segment {
                a: 0,
                b: 1,
                ta: [64.0, 0.0],
                tb: [0.0, 0.0],
                bare: false,
            }],
            ..Network::default()
        })),
        ..Shape::default()
    }
    .sanitized();
    let Geometry::Network(n) = &shape.geometry else {
        panic!("a curve keeps a network");
    };
    let edits = n.edit_paths();
    let nodes = &edits[0].nodes;
    let handle = nodes[0].c_out.expect("a curve's handle");
    assert_eq!(
        handle[0] - 18.2,
        64.0,
        "the handle is exactly the tangent away"
    );
    assert_eq!(nodes[1].c_in, None, "a zero tangent is no handle");
    let back = Network::from_edit_paths(n.size, &edits);
    assert_eq!(back.segments, n.segments, "the tangent comes back exactly");
}
