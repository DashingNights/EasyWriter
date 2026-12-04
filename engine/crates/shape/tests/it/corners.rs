//! Corner rounding: the circular corner, Figma's smoothed corner, and how both fit a side too short for them.

use std::sync::Arc;

use kurbo::{PathEl, Point};
use ew_doc::shape::{Corners, Geometry, Network, Segment, Shape, Vertex};
use ew_shape::{bounds, corner_radius, distance, flatten, outline};

use crate::figure::{preset, shape_of};

fn rect(radius: f32, smoothing: f32) -> Shape {
    Shape {
        corners: Corners {
            radius,
            smoothing,
            each: None,
        },
        ..shape_of(Geometry::Rect)
    }
}

/// Every point the outline passes through at a segment's end.
fn on_curve(s: &Shape, w: f32, h: f32) -> Vec<Point> {
    let mut out = Vec::new();
    for part in outline(s, w, h).parts {
        for el in part.path.elements() {
            match *el {
                PathEl::MoveTo(p)
                | PathEl::LineTo(p)
                | PathEl::QuadTo(_, p)
                | PathEl::CurveTo(_, _, p) => out.push(p),
                PathEl::ClosePath => {}
            }
        }
    }
    out
}

#[test]
fn a_radius_too_large_for_a_side_ends_at_half_of_it() {
    let s = rect(40.0, 0.0);
    let o = outline(&s, 100.0, 50.0);
    let mut seen = 0;
    for (pts, _) in flatten(&o, 0.001) {
        for [x, y] in pts.into_iter().filter(|p| p[0] < 25.0) {
            let r = (f64::from(x) - 25.0).hypot(f64::from(y) - 25.0);
            assert!(
                (r - 25.0).abs() < 0.01,
                "({x}, {y}) is {r} from the end's centre"
            );
            seen += 1;
        }
    }
    assert!(seen > 4, "the left end is a half circle of radius 25");
}

#[test]
fn smoothing_too_long_for_a_side_is_cut_until_the_corners_meet() {
    // Spans of 40 x 1.6 on each end of a 100-point side overlap by 28: each corner gives up 14, so its smoothing drops
    // by 14 / 40 to 0.25 and the corners meet at the side's middle.
    let pts = on_curve(&rect(40.0, 0.6), 100.0, 100.0);
    let top: Vec<f64> = pts
        .iter()
        .filter(|p| p.y.abs() < 1e-9)
        .map(|p| p.x)
        .collect();
    assert!(
        !top.is_empty() && top.iter().all(|x| (x - 50.0).abs() < 1e-9),
        "{top:?}"
    );
    // The radius is kept: the arc's middle is where a 40-point circle puts it.
    let mid = 40.0 - 40.0 / 2.0_f32.sqrt();
    let o = outline(&rect(40.0, 0.6), 100.0, 100.0);
    let d = distance(&o, [mid, mid]).expect("a stroked outline");
    assert!(d < 1e-3, "the arc's middle lies {d} from the outline");
}

#[test]
fn uneven_smoothed_corners_on_a_short_side_stay_inside_the_box() {
    let s = Shape {
        corners: Corners {
            radius: 0.0,
            each: Some([1.0, 9.0, 0.0, 0.0]),
            smoothing: 1.0,
        },
        ..shape_of(Geometry::Rect)
    };
    let b = bounds(&outline(&s, 10.0, 100.0));
    assert!(
        b.x0 >= -1e-9 && b.y0 >= -1e-9 && b.x1 <= 10.0 + 1e-9 && b.y1 <= 100.0 + 1e-9,
        "{b:?} passes the 10 x 100 box"
    );
}

#[test]
fn each_radius_rounds_its_own_corner_top_left_first_and_clockwise() {
    let corners = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
    for i in 0..4 {
        let mut each = [0.0; 4];
        each[i] = 10.0;
        let s = Shape {
            corners: Corners {
                radius: 0.0,
                each: Some(each),
                smoothing: 0.0,
            },
            ..shape_of(Geometry::Rect)
        };
        let o = outline(&s, 100.0, 100.0);
        for (j, p) in corners.iter().enumerate() {
            let gap = distance(&o, *p).expect("a stroked outline");
            assert_eq!(
                gap > 1.0,
                i == j,
                "each[{i}] = 10: corner {j} lies {gap} from the outline"
            );
        }
    }
}

#[test]
fn a_preset_with_a_point_drawn_twice_still_rounds_there() {
    // With its bottom snips at their default 0, snip2SameRect's definition draws a line of no length at each bottom
    // corner.
    let mut s = preset("snip2SameRect", &[]);
    s.corners.radius = 5.0;
    let o = outline(&s, 100.0, 100.0);
    for p in [[0.0, 100.0], [100.0, 100.0]] {
        let gap = distance(&o, p).expect("a stroked outline");
        assert!(
            gap > 1.0,
            "the bottom corner {p:?} lies {gap} from the outline"
        );
    }
}

#[test]
fn a_smoothed_corner_is_the_published_construction() {
    // "Desperately seeking squircles" for a square corner of radius R and smoothing s: the corner starts p = (1 + s) R
    // from it; the arc spans 90 (1 - s) degrees; with the article's a, b, c and d, the first curve runs from p before the
    // corner through (a, 0) and (a + b, 0) to (a + b + c, d), measured from its start.
    let (r, s) = (20.0_f64, f64::from(0.6_f32));
    let p = (1.0 + s) * r;
    let arc = 90.0 * (1.0 - s);
    let arc_section = (arc / 2.0).to_radians().sin() * r * 2.0_f64.sqrt();
    let alpha = (90.0 - arc) / 2.0;
    let p3_to_p4 = r * (alpha / 2.0).to_radians().tan();
    let beta = 45.0 * s;
    let c = p3_to_p4 * beta.to_radians().cos();
    let d = c * beta.to_radians().tan();
    let b = (p - arc_section - c - d) / 3.0;
    let a = 2.0 * b;
    let x0 = 200.0 - p;
    let want = [
        Point::new(x0 + a, 0.0),
        Point::new(x0 + a + b, 0.0),
        Point::new(x0 + a + b + c, d),
    ];
    let o = outline(&rect(20.0, 0.6), 200.0, 200.0);
    let found = o.parts[0].path.elements().iter().any(|el| match *el {
        PathEl::CurveTo(p1, p2, p3) => [p1, p2, p3]
            .iter()
            .zip(&want)
            .all(|(g, w)| g.distance(*w) < 1e-9),
        _ => false,
    });
    assert!(found, "no curve {want:?} in {:?}", o.parts[0].path);
}

#[test]
fn every_straight_join_rounds_and_a_vertex_radius_wins() {
    let mut s = preset("triangle", &[]);
    s.corners.radius = 5.0;
    let o = outline(&s, 100.0, 100.0);
    let apex = distance(&o, [50.0, 0.0]).expect("a stroked outline");
    assert!(apex > 1.0, "the apex is rounded off: {apex}");
    let v = |x: f32, y: f32, corner: Option<f32>| Vertex {
        at: [x, y],
        corner,
        ..Vertex::default()
    };
    let seg = |a: u32, b: u32| Segment {
        a,
        b,
        ..Segment::default()
    };
    let n = Network {
        size: [10.0, 10.0],
        vertices: vec![
            v(0.0, 0.0, Some(2.0)),
            v(10.0, 0.0, None),
            v(10.0, 10.0, None),
            v(0.0, 10.0, None),
        ],
        segments: vec![seg(0, 1), seg(1, 2), seg(2, 3), seg(3, 0)],
        ..Network::default()
    };
    let o = outline(&shape_of(Geometry::Network(Arc::new(n))), 10.0, 10.0);
    let gap = |p: [f32; 2]| distance(&o, p).expect("a stroked outline");
    assert!(
        gap([0.0, 0.0]) > 0.5,
        "the vertex with its own radius is rounded"
    );
    assert!(
        gap([10.0, 0.0]) < 1e-6 && gap([10.0, 10.0]) < 1e-6,
        "the others keep their points"
    );
}

#[test]
fn corner_radius_reads_a_round_rects_adj() {
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(
        near(
            corner_radius(&preset("roundRect", &[]), 100.0, 50.0),
            8.3335
        ),
        "16667 of 50 points"
    );
    assert!(
        near(
            corner_radius(&preset("roundRect", &[("adj", 60_000)]), 100.0, 50.0),
            25.0
        ),
        "held to half the shorter side"
    );
    assert!(
        near(corner_radius(&rect(7.0, 0.0), 100.0, 50.0), 7.0),
        "a rectangle's own radius"
    );
}
