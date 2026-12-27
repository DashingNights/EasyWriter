//! The lift of a geometry to a network.

use ew_doc::freeform::NodeKind;
use ew_doc::shape::{FillRule, Geometry, Segment, Sweep};
use ew_shape::kurbo::{BezPath, Rect, Shape};
use ew_shape::{lift, region_network};

use crate::figure::{preset, shape_of};

#[test]
fn a_rectangle_lifts_to_four_corners_in_one_loop() {
    let n = lift(&shape_of(Geometry::Rect), 30.0, 20.0);
    let at: Vec<[f32; 2]> = n.vertices.iter().map(|v| v.at).collect();
    assert_eq!(
        at,
        [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]],
        "one vertex per point"
    );
    let ends: Vec<(u32, u32)> = n.segments.iter().map(|s| (s.a, s.b)).collect();
    assert_eq!(
        ends,
        [(0, 1), (1, 2), (2, 3), (3, 0)],
        "closing on the first vertex"
    );
    assert!(
        n.vertices.iter().all(|v| v.kind == NodeKind::Corner),
        "straight sides meet at corners"
    );
    assert_eq!(n.regions.len(), 1, "one filled part");
    assert_eq!(n.regions[0].loops, [vec![0, 1, 2, 3]], "one loop");
    assert!(n.regions[0].fills.is_none(), "the shape's fills");
    assert_eq!(n.size, [30.0, 20.0], "at the own size");
}

#[test]
fn a_line_of_no_length_in_a_definition_is_no_segment() {
    // At a square size upDownArrow's two heads meet, and its definition draws the shaft's sides with no length.
    let n = lift(&preset("upDownArrow", &[]), 100.0, 100.0);
    let at = |v: u32| n.vertices[v as usize].at;
    let zero: Vec<&Segment> = n
        .segments
        .iter()
        .filter(|s| at(s.a) == at(s.b) && s.ta == [0.0; 2] && s.tb == [0.0; 2])
        .collect();
    assert!(zero.is_empty(), "segments of no length: {zero:?}");
}

#[test]
fn an_ellipse_lifts_to_smooth_points_and_a_donut_to_two_loops() {
    let n = lift(&shape_of(Geometry::Ellipse(Sweep::WHOLE)), 40.0, 20.0);
    assert!(
        n.vertices.iter().all(|v| v.kind == NodeKind::Smooth),
        "{:?}",
        n.vertices
    );
    let donut = lift(&preset("donut", &[]), 40.0, 40.0);
    assert_eq!(donut.regions.len(), 1, "one region");
    assert_eq!(donut.regions[0].loops.len(), 2, "the rim and the hole");
    // An arc's definition fills its wedge unstroked and strokes its curve unfilled.
    let arc = lift(&preset("arc", &[]), 40.0, 40.0);
    assert_eq!(arc.regions.len(), 1, "the wedge");
    let in_region: Vec<u32> = arc.regions[0].loops.iter().flatten().copied().collect();
    let (bare, drawn): (Vec<&Segment>, Vec<&Segment>) = arc.segments.iter().partition(|s| s.bare);
    assert!(
        !bare.is_empty() && bare.iter().all(|s| in_region.contains(&s.a)),
        "the wedge's segments are bare"
    );
    assert!(
        !drawn.is_empty()
            && drawn
                .iter()
                .all(|s| !in_region.contains(&s.a) && !in_region.contains(&s.b)),
        "the curve is in no region"
    );
}

#[test]
fn region_network_makes_one_even_odd_region_of_stroked_loops() {
    let (x, y, r) = (50.0, 50.0, 20.0);
    let k = 0.552_284_749_830_793_4 * r;
    let mut circle = BezPath::new();
    circle.move_to((x, y - r));
    circle.curve_to((x + k, y - r), (x + r, y - k), (x + r, y));
    circle.curve_to((x + r, y + k), (x + k, y + r), (x, y + r));
    circle.curve_to((x - k, y + r), (x - r, y + k), (x - r, y));
    circle.curve_to((x - r, y - k), (x - k, y - r), (x, y - r));
    circle.close_path();
    let square = Rect::new(0.0, 0.0, 100.0, 100.0).to_path(1e-9);
    let n = region_network(&[square, circle], [100.0, 100.0]);
    assert_eq!(n.size, [100.0, 100.0], "the given size");
    assert_eq!(n.vertices.len(), 8, "one vertex per point");
    assert_eq!(n.segments.len(), 8, "one segment per curve");
    assert!(n.segments.iter().all(|s| !s.bare), "every segment stroked");
    assert_eq!(n.regions.len(), 1, "one region");
    assert_eq!(
        n.regions[0].loops,
        [vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
        "one loop per contour"
    );
    assert_eq!(n.regions[0].rule, FillRule::EvenOdd, "filled even-odd");
    assert!(n.regions[0].fills.is_none(), "the shape's fills");
    let kinds: Vec<NodeKind> = n.vertices.iter().map(|v| v.kind).collect();
    assert_eq!(
        kinds,
        [[NodeKind::Corner; 4], [NodeKind::Smooth; 4]].concat(),
        "the square's corners and the circle's smooth points"
    );
    assert!(
        n.segments[..4]
            .iter()
            .all(|s| s.ta == [0.0; 2] && s.tb == [0.0; 2]),
        "the square's sides are straight"
    );
}
