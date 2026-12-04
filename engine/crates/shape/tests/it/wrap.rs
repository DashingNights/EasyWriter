//! The wrap polygons of ew-doc (`wrap::shape_outline`) held to the figure each kind is drawn as.

use kurbo::{ParamCurveNearest, Point, Rect};
use ew_doc::para::ShapeKind;
use ew_doc::wrap::shape_outline;
use ew_shape::kind_path;

use crate::figure::{SIZES, TOLERANCE};

/// One line a case, recorded on a Linux box: `kind WxH corner | x,y ...` in unit coordinates.
const GOLDEN: &str = include_str!("../golden/wrap_outline.txt");

/// The kinds whose figure is their definition's already, so their polygons stay as they are.
const KEPT: [(ShapeKind, Option<u32>); 6] = [
    (ShapeKind::Ellipse, None),
    (ShapeKind::FlowchartOr, None),
    (ShapeKind::Triangle, None),
    (ShapeKind::RightTriangle, None),
    (ShapeKind::Diamond, None),
    (ShapeKind::RoundedRectangle, Some(5_000)),
];

fn kept_lines() -> Vec<String> {
    let mut out = Vec::new();
    for (kind, corner) in KEPT {
        for (w, h) in SIZES {
            let pts = shape_outline(kind, w, h, corner).expect("a polygon");
            let mut line = format!("{kind:?} {w}x{h} {corner:?} |");
            for (x, y) in pts {
                line.push_str(&format!(" {x},{y}"));
            }
            out.push(line);
        }
    }
    out
}

/// Whether two lines name the same points: to the bit on Linux, where the golden was recorded, and within 1e-6 elsewhere,
/// where the C library's sin and cos differ in their last bits.
fn same(want: &str, got: &str) -> bool {
    if cfg!(target_os = "linux") || want == got {
        return want == got;
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (want.split(' ').collect(), got.split(' ').collect());
    a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| {
            x == y || {
                let n =
                    |s: &str| -> Vec<f32> { s.split(',').filter_map(|v| v.parse().ok()).collect() };
                let (p, q) = (n(x), n(y));
                p.len() == 2 && q.len() == 2 && p.iter().zip(&q).all(|(u, v)| (u - v).abs() <= 1e-6)
            }
        })
}

#[test]
#[ignore = "records the golden"]
fn print_the_kept_polygons() {
    for line in kept_lines() {
        println!("GOLDEN {line}");
    }
}

#[test]
fn the_polygons_of_kinds_whose_figure_stays_are_kept() {
    let want: Vec<&str> = GOLDEN.lines().filter(|l| !l.is_empty()).collect();
    let got = kept_lines();
    assert_eq!(want.len(), got.len(), "one golden line a case");
    for (w, g) in want.iter().zip(&got) {
        assert!(same(w, g), "\nwas {w}\nnow {g}");
    }
}

/// Every kind `shape_outline` gives a polygon for, at each size: no vertex of the polygon lies further than the painter's
/// tolerance from the figure the kind is drawn as. Measured at the vertices, because an ellipse's chords sag further than
/// that between them.
#[test]
fn every_wrap_polygon_lies_on_the_figure_its_kind_is_drawn_as() {
    let kinds = [
        (ShapeKind::Ellipse, None),
        (ShapeKind::FlowchartOr, None),
        (ShapeKind::RoundedRectangle, None),
        (ShapeKind::RoundedRectangle, Some(5_000)),
        (ShapeKind::Triangle, None),
        (ShapeKind::RightTriangle, None),
        (ShapeKind::Diamond, None),
        (ShapeKind::Arrow, None),
        (ShapeKind::ArrowLeft, None),
        (ShapeKind::ArrowUp, None),
        (ShapeKind::ArrowDown, None),
        (ShapeKind::Star, None),
        (ShapeKind::Heart, None),
    ];
    let mut far = Vec::new();
    for (kind, corner) in kinds {
        for (w, h) in SIZES {
            let figure = kind_path(
                kind,
                Rect::new(0.0, 0.0, f64::from(w), f64::from(h)),
                corner,
            );
            for (u, v) in shape_outline(kind, w, h, corner).expect("a polygon") {
                let p = Point::new(f64::from(u * w), f64::from(v * h));
                let d = figure
                    .segments()
                    .map(|s| s.nearest(p, 1e-9).distance_sq)
                    .fold(f64::INFINITY, f64::min)
                    .sqrt();
                if d > TOLERANCE {
                    far.push(format!(
                        "{kind:?} {w}x{h} {corner:?}: ({:.2}, {:.2}) is {d:.3} pt off",
                        p.x, p.y
                    ));
                }
            }
        }
    }
    assert!(
        far.is_empty(),
        "{}",
        far.join(
            "
"
        )
    );
}
