//! What each network edit does to the points, read back through the shape it gives. Expected values follow from each
//! edit's stated rule, worked out by hand.

use std::sync::Arc;

use kurbo::Shape as _;
use ew_doc::freeform::{FreePath, NodeKind};
use ew_doc::shape::{Geometry, Lines, Network, Region, Segment, Shape, Vertex};
use ew_shape::{Insertion, NetworkEdit, PartFill, Refusal, ShapeEdit, Side, apply, outline};

use crate::figure::shape_of;

const W: f32 = 100.0;
const H: f32 = 100.0;

fn vertex(at: [f32; 2], kind: NodeKind) -> Vertex {
    Vertex {
        at,
        kind,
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

/// The open chain (10, 50) to (40, 20) to (90, 50), its middle point of `kind`.
fn chain(kind: NodeKind) -> Network {
    Network {
        size: [W, H],
        vertices: vec![
            vertex([10.0, 50.0], NodeKind::Corner),
            vertex([40.0, 20.0], kind),
            vertex([90.0, 50.0], NodeKind::Corner),
        ],
        segments: vec![seg(0, 1), seg(1, 2)],
        ..Network::default()
    }
}

fn shape(n: Network) -> Shape {
    shape_of(Geometry::Network(Arc::new(n)))
}

/// `edit` on `n`'s shape, at the shape's own size.
fn edited(n: Network, edit: NetworkEdit) -> Result<Shape, Refusal> {
    apply(&shape(n), W, H, &ShapeEdit::Network(edit)).map(|a| a.shape)
}

fn network(s: &Shape) -> &Network {
    match &s.geometry {
        Geometry::Network(n) => n,
        other => panic!("not a network: {other:?}"),
    }
}

fn paths(s: &Shape) -> &[FreePath] {
    match &s.geometry {
        Geometry::Lines(l) => &l.paths,
        other => panic!("not lines: {other:?}"),
    }
}

fn path(pts: &[[f32; 2]], closed: bool) -> FreePath {
    FreePath {
        pts: pts.to_vec(),
        closed,
    }
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
}

#[test]
fn a_tangent_moves_the_other_at_its_vertex_as_the_vertex_kind_says() {
    let mut straight = chain(NodeKind::Straight);
    straight.segments[0].tb = [-3.0, 0.0];
    let mut corner = chain(NodeKind::Corner);
    corner.segments[0].tb = [-3.0, 0.0];
    // The tangent out of the middle point, (6, 8), is 10 long.
    let set = || NetworkEdit::Tangent {
        set: vec![(1, Side::A, [6.0, 8.0])],
    };
    let smooth = edited(chain(NodeKind::Smooth), set()).expect("segment 1 is there");
    assert_eq!(
        network(&smooth).segments[0].tb,
        [-6.0, -8.0],
        "smooth: opposite, as long"
    );
    let straight = edited(straight, set()).expect("segment 1 is there");
    assert!(
        near(network(&straight).segments[0].tb, [-1.8, -2.4]),
        "straight: opposite at its own length of 3: {:?}",
        network(&straight).segments[0].tb
    );
    let corner = edited(corner, set()).expect("segment 1 is there");
    assert_eq!(network(&corner).segments[0].tb, [-3.0, 0.0], "corner: left");
}

#[test]
fn a_kind_lines_its_tangents_up() {
    // Automatic: along the line from (10, 50) to (90, 50), a third of the way to each neighbour.
    let auto = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Kind {
            vertices: vec![1],
            kind: NodeKind::Auto,
        },
    )
    .expect("vertex 1 is there");
    let n = network(&auto);
    let (to_next, to_prev) = (50.0_f32.hypot(30.0) / 3.0, 30.0_f32.hypot(30.0) / 3.0);
    assert!(
        near(n.segments[1].ta, [to_next, 0.0]),
        "{:?}",
        n.segments[1].ta
    );
    assert!(
        near(n.segments[0].tb, [-to_prev, 0.0]),
        "{:?}",
        n.segments[0].tb
    );
    // Smooth keeps the outgoing tangent's way and length.
    let mut bent = chain(NodeKind::Corner);
    bent.segments[1].ta = [10.0, 0.0];
    bent.segments[0].tb = [0.0, 7.0];
    let smooth = edited(
        bent,
        NetworkEdit::Kind {
            vertices: vec![1],
            kind: NodeKind::Smooth,
        },
    )
    .expect("vertex 1 is there");
    let n = network(&smooth);
    assert_eq!(
        (n.segments[1].ta, n.segments[0].tb),
        ([10.0, 0.0], [-10.0, 0.0])
    );
}

#[test]
fn a_split_leaves_the_figure_as_it_was() {
    let mut curve = chain(NodeKind::Corner);
    curve.segments[0].ta = [0.0, -30.0];
    curve.segments[0].tb = [-20.0, 0.0];
    let before = outline(&shape(curve.clone()), W, H);
    let after = edited(
        curve,
        NetworkEdit::Insert(Insertion::Split { segment: 0, t: 0.3 }),
    )
    .expect("segment 0 is there");
    let n = network(&after);
    assert_eq!(n.vertices.len(), 4, "one more point");
    assert_eq!(n.vertices[3].kind, NodeKind::Smooth, "on a curve");
    for t in [0.1, 0.3, 0.5, 0.9] {
        let p =
            kurbo::ParamCurve::eval(&before.parts[0].path.segments().next().expect("a curve"), t);
        let d = ew_shape::distance(&outline(&after, W, H), [p.x as f32, p.y as f32])
            .expect("a stroked path");
        assert!(d < 1e-3, "the old curve at {t} is {d} points off");
    }
}

#[test]
fn a_split_in_a_hole_of_two_points_keeps_the_hole() {
    let lens = |a: u32, b: u32, ta: [f32; 2], tb: [f32; 2]| Segment {
        a,
        b,
        ta,
        tb,
        bare: false,
    };
    // A square, and inside it a lens of two points wound the other way: a hole under NonZero.
    let holed = Network {
        size: [W, H],
        vertices: [
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 100.0],
            [0.0, 100.0],
            [30.0, 50.0],
            [70.0, 50.0],
        ]
        .map(|at| vertex(at, NodeKind::Corner))
        .to_vec(),
        segments: vec![
            seg(0, 1),
            seg(1, 2),
            seg(2, 3),
            seg(3, 0),
            lens(4, 5, [10.0, 20.0], [-10.0, 20.0]),
            lens(5, 4, [-10.0, -20.0], [10.0, -20.0]),
        ],
        regions: vec![Region {
            loops: vec![vec![0, 1, 2, 3], vec![4, 5]],
            ..Region::default()
        }],
        ..Network::default()
    };
    let winding_at_the_hole = |s: &Shape| {
        let o = outline(s, W, H);
        let region = o
            .parts
            .iter()
            .find(|p| p.fill != PartFill::None)
            .expect("the region");
        region.path.winding(kurbo::Point::new(50.0, 50.0))
    };
    assert_eq!(
        winding_at_the_hole(&shape(holed.clone())),
        0,
        "a hole before"
    );
    for (segment, lens_loop) in [(4, vec![4, 6, 5]), (5, vec![4, 5, 6])] {
        let split = edited(
            holed.clone(),
            NetworkEdit::Insert(Insertion::Split { segment, t: 0.5 }),
        )
        .expect("the segment is there");
        assert_eq!(
            network(&split).regions[0].loops[1],
            lens_loop,
            "segment {segment}"
        );
        assert_eq!(
            winding_at_the_hole(&split),
            0,
            "still a hole after splitting segment {segment}"
        );
    }
}

#[test]
fn a_corner_edit_sets_the_points_own_radius() {
    let cornered = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Corner {
            vertices: vec![1],
            radius: Some(5.0),
        },
    )
    .expect("vertex 1 is there");
    let radii: Vec<Option<f32>> = network(&cornered)
        .vertices
        .iter()
        .map(|v| v.corner)
        .collect();
    assert_eq!(radii, [None, Some(5.0), None]);
    let taken = edited(
        network(&cornered).clone(),
        NetworkEdit::Corner {
            vertices: vec![1],
            radius: None,
        },
    )
    .expect("vertex 1 is there");
    assert_eq!(
        paths(&taken),
        [path(&[[10.0, 50.0], [40.0, 20.0], [90.0, 50.0]], false)],
        "the shape's corner again"
    );
}

#[test]
fn a_cut_opens_the_chain_into_two() {
    let cut = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Cut { at: vec![(0, 0.5)] },
    )
    .expect("segment 0 is there");
    assert_eq!(
        paths(&cut),
        [
            path(&[[10.0, 50.0], [25.0, 35.0]], false),
            path(&[[25.0, 35.0], [40.0, 20.0], [90.0, 50.0]], false),
        ]
    );
}

#[test]
fn two_cuts_on_one_segment_part_it_at_both_places() {
    // Segment 1 runs from (40, 20) to (90, 50): a quarter of the way along is (52.5, 27.5), three quarters (77.5, 42.5).
    let cut = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Cut {
            at: vec![(1, 0.75), (1, 0.25)],
        },
    )
    .expect("segment 1 is there");
    let mut got: Vec<Vec<[f32; 2]>> = paths(&cut).iter().map(|p| p.pts.clone()).collect();
    got.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]));
    let want = [
        vec![[10.0, 50.0], [40.0, 20.0], [52.5, 27.5]],
        vec![[52.5, 27.5], [77.5, 42.5]],
        vec![[77.5, 42.5], [90.0, 50.0]],
    ];
    assert!(
        got.len() == want.len()
            && got
                .iter()
                .zip(&want)
                .all(|(g, w)| g.len() == w.len() && g.iter().zip(w).all(|(a, b)| near(*a, *b))),
        "{got:?}"
    );
    assert!(paths(&cut).iter().all(|p| !p.closed), "every part open");
}

#[test]
fn a_join_runs_from_an_end_to_a_start_and_merges_points_at_one_place() {
    let closed = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Join {
            a: 0,
            b: 2,
            smooth: false,
        },
    )
    .expect("two ends");
    assert_eq!(
        paths(&closed),
        [path(&[[10.0, 50.0], [40.0, 20.0], [90.0, 50.0]], true)],
        "the end (90, 50) joined back to the start"
    );
    // Two chains meeting at (40, 20): their points there merge.
    let parted = Network {
        size: [W, H],
        vertices: vec![
            vertex([10.0, 50.0], NodeKind::Corner),
            vertex([40.0, 20.0], NodeKind::Corner),
            vertex([40.0, 20.0], NodeKind::Corner),
            vertex([90.0, 50.0], NodeKind::Corner),
        ],
        segments: vec![seg(0, 1), seg(2, 3)],
        ..Network::default()
    };
    let merged = edited(
        parted,
        NetworkEdit::Join {
            a: 1,
            b: 2,
            smooth: false,
        },
    )
    .expect("two ends");
    assert_eq!(
        paths(&merged),
        [path(&[[10.0, 50.0], [40.0, 20.0], [90.0, 50.0]], false)]
    );
    // Smooth: from the end (90, 50), which the chain reaches heading along (50, 30), to the start (10, 50), which it
    // leaves heading along (30, -30).
    let smooth = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Join {
            a: 2,
            b: 0,
            smooth: true,
        },
    )
    .expect("two ends");
    let new = network(&smooth).segments[2];
    let third = 80.0 / 3.0;
    assert_eq!((new.a, new.b), (2, 0));
    let arriving = 50.0_f32.hypot(30.0);
    assert!(
        near(new.ta, [50.0 / arriving * third, 30.0 / arriving * third]),
        "{:?}",
        new.ta
    );
    assert!(
        near(new.tb, [-third / 2f32.sqrt(), third / 2f32.sqrt()]),
        "{:?}",
        new.tb
    );
}

#[test]
fn close_joins_an_open_chain_s_end_to_its_start() {
    let closed =
        edited(chain(NodeKind::Corner), NetworkEdit::Close { vertex: 1 }).expect("an open chain");
    assert_eq!(
        paths(&closed),
        [path(&[[10.0, 50.0], [40.0, 20.0], [90.0, 50.0]], true)]
    );
    let again = apply(
        &closed,
        W,
        H,
        &ShapeEdit::Network(NetworkEdit::Close { vertex: 1 }),
    );
    assert_eq!(again, Err(Refusal::NotOnOpenPath(1)));
}

#[test]
fn a_delete_heals_across_a_point_or_breaks_the_chain_there() {
    let heal = |heal: bool| NetworkEdit::Delete {
        vertices: vec![1],
        segments: Vec::new(),
        heal,
    };
    // The figure's box shrinks to the line along y = 50, so the points are given from (10, 50).
    let healed = edited(chain(NodeKind::Corner), heal(true)).expect("vertex 1 is there");
    assert_eq!(paths(&healed), [path(&[[0.0, 0.0], [80.0, 0.0]], false)]);
    let broken = edited(chain(NodeKind::Corner), heal(false)).expect("vertex 1 is there");
    assert_eq!(
        paths(&broken),
        [path(&[[10.0, 50.0]], false), path(&[[90.0, 50.0]], false)]
    );
    let gap = edited(
        chain(NodeKind::Corner),
        NetworkEdit::Delete {
            vertices: Vec::new(),
            segments: vec![1],
            heal: false,
        },
    )
    .expect("segment 1 is there");
    // The figure's box shrinks to the first segment's, from (10, 20).
    assert_eq!(
        paths(&gap),
        [
            path(&[[0.0, 30.0], [30.0, 0.0]], false),
            path(&[[80.0, 30.0]], false)
        ]
    );
}

#[test]
fn a_pen_point_keeps_the_chain_running_one_way() {
    let pen = |from: u32| {
        NetworkEdit::Insert(Insertion::Point {
            at: [50.0, 40.0],
            from: Some(from),
        })
    };
    let before_start = edited(chain(NodeKind::Corner), pen(0)).expect("vertex 0 is there");
    assert_eq!(
        paths(&before_start),
        [path(
            &[[50.0, 40.0], [10.0, 50.0], [40.0, 20.0], [90.0, 50.0]],
            false
        )]
    );
    let after_end = edited(chain(NodeKind::Corner), pen(2)).expect("vertex 2 is there");
    assert_eq!(
        paths(&after_end),
        [path(
            &[[10.0, 50.0], [40.0, 20.0], [90.0, 50.0], [50.0, 40.0]],
            false
        )]
    );
    // A first point alone, then the next one from it.
    let first = apply(
        &shape_of(Geometry::Lines(Arc::new(Lines {
            size: [W, H],
            paths: Vec::new(),
            ink: None,
        }))),
        W,
        H,
        &ShapeEdit::Network(NetworkEdit::Insert(Insertion::Point {
            at: [20.0, 20.0],
            from: None,
        })),
    )
    .expect("a first point");
    let second = apply(
        &first.shape,
        W,
        H,
        &ShapeEdit::Network(NetworkEdit::Insert(Insertion::Point {
            at: [70.0, 20.0],
            from: Some(0),
        })),
    )
    .expect("the first point is there");
    assert_eq!(
        second.frame,
        Some(kurbo::Rect::new(20.0, 20.0, 70.0, 20.0)),
        "the first segment gives the figure a box"
    );
    assert_eq!(
        paths(&second.shape),
        [path(&[[0.0, 0.0], [50.0, 0.0]], false)]
    );
}

#[test]
fn an_edit_naming_what_is_not_there_or_cannot_be_is_refused() {
    let closed = Network {
        segments: vec![seg(0, 1), seg(1, 2), seg(2, 0)],
        ..chain(NodeKind::Corner)
    };
    for (n, edit, want) in [
        (
            chain(NodeKind::Corner),
            NetworkEdit::Move {
                to: vec![(3, [0.0, 0.0])],
            },
            Refusal::NoVertex(3),
        ),
        (
            chain(NodeKind::Corner),
            NetworkEdit::Tangent {
                set: vec![(2, Side::A, [1.0, 0.0])],
            },
            Refusal::NoSegment(2),
        ),
        (
            chain(NodeKind::Corner),
            NetworkEdit::Insert(Insertion::Split { segment: 0, t: 1.0 }),
            Refusal::OffSegment(1.0),
        ),
        (
            chain(NodeKind::Corner),
            NetworkEdit::Join {
                a: 1,
                b: 2,
                smooth: false,
            },
            Refusal::NotAnEnd(1),
        ),
        (
            chain(NodeKind::Corner),
            NetworkEdit::Join {
                a: 2,
                b: 2,
                smooth: false,
            },
            Refusal::JoinItself(2),
        ),
        (
            closed,
            NetworkEdit::Close { vertex: 0 },
            Refusal::NotOnOpenPath(0),
        ),
    ] {
        assert_eq!(edited(n, edit.clone()), Err(want), "{edit:?}");
    }
}
