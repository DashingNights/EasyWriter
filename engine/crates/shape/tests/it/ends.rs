//! An outline's open ends and the arrowhead drawn at one.

use std::sync::Arc;

use kurbo::{BezPath, PathEl};
use ew_doc::freeform::FreePath;
use ew_doc::shape::{Geometry, LineEnd, Lines, Network, Segment, Vertex};
use ew_shape::{End, head, outline};

use crate::figure::{preset, shape_of};

fn points(path: &BezPath) -> Vec<[f64; 2]> {
    path.elements()
        .iter()
        .filter_map(|e| match e {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => Some([p.x, p.y]),
            _ => None,
        })
        .collect()
}

fn assert_near(got: &[[f64; 2]], want: &[[f64; 2]], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: {got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(
            (g[0] - w[0]).abs() < 1e-4 && (g[1] - w[1]).abs() < 1e-4,
            "{what}: {got:?} against {want:?}"
        );
    }
}

fn end(ends: &[End], start: bool) -> End {
    *ends.iter().find(|e| e.start == start).expect("the end")
}

// doc-layout's arrowhead (display/objects.rs): a triangle from the tip back 3.5 widths (at least 7 points) along the
// direction, 0.45 of that length either side; the three points below are worked from that rule by hand.

#[test]
fn a_level_line_ends_in_todays_head() {
    let o = outline(&preset("line", &[]), 100.0, 0.0);
    let tip = end(&o.ends, false);
    let arrow = head(&tip, LineEnd::Arrow, 2.0).expect("an arrow");
    assert_near(
        &points(&arrow),
        &[[100.0, 0.0], [93.0, 3.15], [93.0, -3.15]],
        "7 points long, 6.3 wide",
    );
    assert!(head(&tip, LineEnd::None, 2.0).is_none(), "no head");
}

#[test]
fn an_elbow_connector_ends_level_in_todays_heads() {
    let o = outline(&preset("bentConnector3", &[]), 80.0, 40.0);
    let arrow = head(&end(&o.ends, false), LineEnd::Arrow, 3.0).expect("an arrow");
    assert_near(
        &points(&arrow),
        &[[80.0, 40.0], [69.5, 44.725], [69.5, 35.275]],
        "the end's head, 10.5 points long",
    );
    let arrow = head(&end(&o.ends, true), LineEnd::Arrow, 3.0).expect("an arrow");
    assert_near(
        &points(&arrow),
        &[[0.0, 0.0], [10.5, -4.725], [10.5, 4.725]],
        "the start's head, pointing back",
    );
}

#[test]
fn a_freeform_ends_in_todays_head_along_its_last_segment() {
    let lines = Lines {
        size: [60.0, 80.0],
        paths: vec![FreePath {
            pts: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 80.0]],
            closed: false,
        }],
        ink: None,
    };
    let o = outline(&shape_of(Geometry::Lines(Arc::new(lines))), 60.0, 80.0);
    let arrow = head(&end(&o.ends, false), LineEnd::Arrow, 4.0).expect("an arrow");
    assert_near(
        &points(&arrow),
        &[[60.0, 80.0], [53.7, 66.0], [66.3, 66.0]],
        "14 points long, down",
    );
}

#[test]
fn a_line_ends_at_its_corners_and_connectors_end_level() {
    let o = outline(&preset("line", &[]), 100.0, 50.0);
    let (a, b) = (end(&o.ends, true), end(&o.ends, false));
    assert_eq!(
        (a.tip, b.tip),
        ([0.0, 0.0], [100.0, 50.0]),
        "top left to bottom right"
    );
    let along = [2.0 / 5.0_f32.sqrt(), 1.0 / 5.0_f32.sqrt()];
    assert!(
        (b.out[0] - along[0]).abs() < 1e-6 && (b.out[1] - along[1]).abs() < 1e-6,
        "{:?}",
        b.out
    );
    assert!(
        (a.out[0] + along[0]).abs() < 1e-6 && (a.out[1] + along[1]).abs() < 1e-6,
        "{:?}",
        a.out
    );
    for name in ["bentConnector3", "curvedConnector3"] {
        let o = outline(&preset(name, &[]), 80.0, 40.0);
        assert_eq!(o.ends.len(), 2, "{name} has two ends");
        assert_eq!(end(&o.ends, true).out, [-1.0, 0.0], "{name} leaves level");
        assert_eq!(end(&o.ends, false).out, [1.0, 0.0], "{name} arrives level");
    }
    assert!(
        outline(&preset("rect", &[]), 10.0, 10.0).ends.is_empty(),
        "a closed outline has none"
    );
}

#[test]
fn a_networks_open_ends_are_its_vertices_with_one_segment() {
    let v = |x: f32, y: f32| Vertex {
        at: [x, y],
        ..Vertex::default()
    };
    let s = |a: u32, b: u32| Segment {
        a,
        b,
        ..Segment::default()
    };
    let n = Network {
        size: [20.0, 10.0],
        vertices: vec![v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0), v(10.0, 10.0)],
        segments: vec![s(0, 1), s(1, 2), s(3, 1)],
        ..Network::default()
    };
    let o = outline(&shape_of(Geometry::Network(Arc::new(n))), 40.0, 20.0);
    let mut got: Vec<([f32; 2], [f32; 2], bool)> =
        o.ends.iter().map(|e| (e.tip, e.out, e.start)).collect();
    got.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("finite"));
    assert_eq!(
        got,
        [
            ([0.0, 0.0], [-1.0, 0.0], true),
            ([20.0, 20.0], [0.0, 1.0], true),
            ([40.0, 0.0], [1.0, 0.0], false),
        ],
        "the branch point is no end; ends at the shape's own size"
    );
}
