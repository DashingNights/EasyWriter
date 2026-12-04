//! The native kinds: each kind's figure against today's `scene::shape_path`, how far each passes its rectangle, and which
//! geometries are drawn as a kind.

use kurbo::{BezPath, Rect, Shape as _};
use ew_doc::para::ShapeKind;
use ew_doc::shape::{Corners, Geometry, STAR5_INNER, Shape, Sweep};
use ew_shape::{bounds, kind_bleed, kind_path, native_kind, outline};

use crate::figure::{SIZES, TOLERANCE, apart, preset, shape_of};

/// `scene::shape_path` before the move: `Kind WxH corner svg` a line, in a rectangle at (10, 20).
const GOLDEN: &str = include_str!("../golden/shape_path.txt");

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

fn at(w: f32, h: f32) -> Rect {
    Rect::new(10.0, 20.0, 10.0 + f64::from(w), 20.0 + f64::from(h))
}

#[test]
fn each_kind_is_its_preset_and_differs_from_today_only_where_the_definition_does() {
    let mut differ: Vec<String> = Vec::new();
    for line in GOLDEN.lines() {
        let mut words = line.splitn(4, ' ');
        let (Some(name), Some(size), Some(corner), Some(svg)) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            panic!("a golden line: {line}");
        };
        let kind = *KINDS
            .iter()
            .find(|k| format!("{k:?}") == name)
            .expect("a kind's name");
        let corner: Option<u32> = corner
            .strip_prefix("Some(")
            .map(|c| c.trim_end_matches(')').parse().expect("a corner"));
        let (w, h) = size.split_once('x').expect("WxH");
        let (w, h): (f32, f32) = (w.parse().expect("a width"), h.parse().expect("a height"));
        let today = BezPath::from_svg(svg).expect("an SVG path");
        let gap = apart(&today, &kind_path(kind, at(w, h), corner));
        println!("{name} {corner:?} at {w} x {h}: {gap:.4} points apart");
        let label = format!("{name} {corner:?}");
        if gap > TOLERANCE && !differ.contains(&label) {
            differ.push(label);
        }
    }
    assert_eq!(
        differ,
        [
            "RoundedRectangle None",
            "Arrow None",
            "ArrowLeft None",
            "ArrowUp None",
            "ArrowDown None",
            "Star None",
            "Heart None",
            "ElbowConnector None",
            "CurvedConnector None",
        ],
        "the kinds whose figure today is not their definition's"
    );
}

#[test]
fn every_kind_stays_inside_its_rectangle_grown_by_its_bleed() {
    for kind in KINDS {
        for (w, h) in SIZES {
            let rect = at(w, h);
            let b = kind_path(kind, rect, None).bounding_box();
            let [bx, by] = kind_bleed(kind);
            let (gx, gy) = (f64::from(bx * w) + 1e-6, f64::from(by * h) + 1e-6);
            assert!(
                b.x0 >= rect.x0 - gx
                    && b.x1 <= rect.x1 + gx
                    && b.y0 >= rect.y0 - gy
                    && b.y1 <= rect.y1 + gy,
                "{kind:?} at {w} x {h}: {b:?} passes {rect:?} by more than {gx}, {gy}"
            );
        }
    }
    for (w, h) in SIZES {
        let rect = at(w, h);
        let b = kind_path(ShapeKind::Heart, rect, None).bounding_box();
        let [bleed, _] = kind_bleed(ShapeKind::Heart);
        for past in [rect.x0 - b.x0, b.x1 - rect.x1] {
            let share = past / f64::from(w);
            assert!(
                (share - f64::from(bleed)).abs() <= 0.001,
                "the heart at {w} x {h} passes its side by {share} of its width"
            );
        }
    }
}

#[test]
fn bounds_is_the_box_of_the_curves_not_of_their_control_points() {
    // The heart's lobes pass its sides by its bleed, and their control points lie far further out.
    let [bleed, _] = kind_bleed(ShapeKind::Heart);
    for (w, h) in SIZES {
        let b = bounds(&outline(&preset("heart", &[]), w, h));
        for past in [-b.x0, b.x1 - f64::from(w)] {
            let share = past / f64::from(w);
            assert!(
                (share - f64::from(bleed)).abs() <= 0.001,
                "the heart's box at {w} x {h} passes its side by {share} of its width: {b:?}"
            );
        }
    }
}

fn with_corners(mut s: Shape, corners: Corners) -> Shape {
    s.corners = corners;
    s
}

fn radius(r: f32) -> Corners {
    Corners {
        radius: r,
        ..Corners::default()
    }
}

#[test]
fn native_kind_is_its_table() {
    let size = [100.0, 50.0];
    let native = |s: &Shape| native_kind(s, size);
    assert_eq!(
        native(&shape_of(Geometry::Rect)),
        Some((ShapeKind::Rectangle, None)),
        "a rectangle"
    );
    assert_eq!(
        native(&with_corners(shape_of(Geometry::Rect), radius(10.0))),
        Some((ShapeKind::RoundedRectangle, Some(20_000))),
        "10 points of a 50-point shorter side"
    );
    let smoothed = Corners {
        smoothing: 0.6,
        ..radius(10.0)
    };
    assert_eq!(
        native(&with_corners(shape_of(Geometry::Rect), smoothed)),
        None,
        "a smoothed corner"
    );
    assert_eq!(
        native(&preset("roundRect", &[])),
        Some((ShapeKind::RoundedRectangle, None)),
        "roundRect at its own adj"
    );
    assert_eq!(
        native(&preset("roundRect", &[("adj", 30_000)])),
        Some((ShapeKind::RoundedRectangle, Some(30_000))),
        "roundRect's adj as its corner"
    );
    assert_eq!(
        native(&shape_of(Geometry::Ellipse(Sweep::WHOLE))),
        Some((ShapeKind::Ellipse, None)),
        "a whole ellipse"
    );
    let quarter = Sweep {
        sweep: 90.0,
        ..Sweep::WHOLE
    };
    assert_eq!(
        native(&shape_of(Geometry::Ellipse(quarter))),
        None,
        "an arc"
    );
    for (name, kind) in [
        ("flowChartOr", ShapeKind::FlowchartOr),
        ("triangle", ShapeKind::Triangle),
        ("rtTriangle", ShapeKind::RightTriangle),
        ("diamond", ShapeKind::Diamond),
        ("line", ShapeKind::Line),
        ("rightArrow", ShapeKind::Arrow),
        ("leftArrow", ShapeKind::ArrowLeft),
        ("upArrow", ShapeKind::ArrowUp),
        ("downArrow", ShapeKind::ArrowDown),
        ("star5", ShapeKind::Star),
        ("heart", ShapeKind::Heart),
    ] {
        assert_eq!(native(&preset(name, &[])), Some((kind, None)), "{name}");
        assert_eq!(
            native(&with_corners(preset(name, &[]), radius(2.0))),
            None,
            "{name} with a corner radius"
        );
    }
    assert_eq!(
        native(&shape_of(Geometry::Polygon { sides: 4 })),
        Some((ShapeKind::Diamond, None)),
        "four sides are a diamond"
    );
    for g in [
        Geometry::Polygon { sides: 3 },
        Geometry::Polygon { sides: 6 },
        Geometry::Star {
            points: 5,
            inner: STAR5_INNER,
        },
    ] {
        assert_eq!(
            native(&shape_of(g.clone())),
            None,
            "{g:?} leaves room in its box, which no kind does"
        );
    }
    for name in ["straightConnector1", "bentConnector3", "curvedConnector3"] {
        assert_eq!(
            native(&preset(name, &[])),
            None,
            "{name} is drawn as a path"
        );
    }
    assert_eq!(
        native(&preset("triangle", &[("adj", 30_000)])),
        None,
        "a preset with adjust values"
    );
    assert_eq!(
        native(&preset("octagon", &[])),
        None,
        "a preset no kind draws"
    );
}
