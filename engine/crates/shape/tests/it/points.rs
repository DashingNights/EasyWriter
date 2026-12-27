//! The engine half of point editing: a batch of network edits and where it puts each part, the fingerprint, the hit
//! test, the picks, the outline's pieces, the paths and the placement's maps. Expected values follow from each rule
//! as the brief states it, worked out by hand.

use std::collections::HashSet;
use std::slice;
use std::sync::Arc;

use ew_doc::fill::Fill;
use ew_doc::freeform::{FreePath, NodeKind};
use ew_doc::props::Rgb;
use ew_doc::shape::{
    FillRule, Geometry, Layer, LineOrder, Lines, MAX_VERTICES, Network, Region, Segment, Shape,
    Vertex, line_order,
};
use ew_shape::points::{
    Chord, HitWork, Picked, PointHit, Tracked, apply_all, chords, fingerprint, hit, hit_measured,
    inside, paths,
};
use ew_shape::{Insertion, NetworkEdit, Placement, Refusal, ShapeEdit, Side, apply, lift, placed};
use kurbo::{CubicBez, ParamCurveNearest, Point, Rect};

use crate::figure::{preset, shape_of};

fn vertex(at: [f32; 2], kind: NodeKind) -> Vertex {
    Vertex {
        at,
        kind,
        corner: None,
    }
}

fn corner(at: [f32; 2]) -> Vertex {
    vertex(at, NodeKind::Corner)
}

fn seg(a: u32, b: u32) -> Segment {
    Segment {
        a,
        b,
        ..Segment::default()
    }
}

fn curved(a: u32, b: u32, ta: [f32; 2], tb: [f32; 2]) -> Segment {
    Segment {
        a,
        b,
        ta,
        tb,
        bare: false,
    }
}

fn network(size: [f32; 2], vertices: Vec<Vertex>, segments: Vec<Segment>) -> Network {
    Network {
        size,
        vertices,
        segments,
        ..Network::default()
    }
}

fn net_shape(n: Network) -> Shape {
    shape_of(Geometry::Network(Arc::new(n)))
}

fn lines_shape(size: [f32; 2], paths: &[(&[[f32; 2]], bool)]) -> Shape {
    shape_of(Geometry::Lines(Arc::new(Lines {
        size,
        paths: paths
            .iter()
            .map(|(pts, closed)| FreePath {
                pts: pts.to_vec(),
                closed: *closed,
            })
            .collect(),
        ink: None,
    })))
}

fn picked(vertices: &[u32], segments: &[u32], handle: Option<(u32, Side)>) -> Picked {
    Picked {
        vertices: vertices.iter().copied().collect(),
        segments: segments.iter().copied().collect(),
        handle,
    }
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
}

fn track(shape: &Shape, w: f32, h: f32, edits: &[NetworkEdit], keep: &Picked) -> Tracked {
    apply_all(shape, w, h, edits, keep).expect("the batch applies")
}

/// The lift of the result at its new size, the numbering `kept` and `made` are in.
fn lifted(t: &Tracked, w: f32, h: f32) -> Network {
    let [nw, nh] = t
        .applied
        .frame
        .map_or([w, h], |f| [f.width() as f32, f.height() as f32]);
    lift(&t.applied.shape, nw, nh)
}

/// Where a point the edits put at `p` in the lift's space is once the frame has moved.
fn rebased(t: &Tracked, p: [f32; 2]) -> [f32; 2] {
    t.applied
        .frame
        .map_or(p, |f| [p[0] - f.x0 as f32, p[1] - f.y0 as f32])
}

fn tangent(n: &Network, (s, side): (u32, Side)) -> [f32; 2] {
    let s = &n.segments[s as usize];
    match side {
        Side::A => s.ta,
        Side::B => s.tb,
    }
}

fn paths_of(s: &Shape) -> Vec<(Vec<[f32; 2]>, bool)> {
    match &s.geometry {
        Geometry::Lines(l) => l.paths.iter().map(|p| (p.pts.clone(), p.closed)).collect(),
        other => panic!("not lines: {other:?}"),
    }
}

#[test]
fn one_edit_through_apply_all_gives_what_apply_gives() {
    let chains: [(&[[f32; 2]], bool); 2] = [
        (&[[10.0, 10.0], [50.0, 10.0], [60.0, 60.0]], false),
        (&[[60.0, 60.0], [90.0, 90.0]], false),
    ];
    let curve = network(
        [100.0, 100.0],
        vec![
            corner([10.0, 10.0]),
            corner([50.0, 10.0]),
            corner([60.0, 60.0]),
            corner([60.0, 60.0]),
            corner([90.0, 90.0]),
        ],
        vec![
            curved(0, 1, [10.0, -10.0], [0.0, 0.0]),
            seg(1, 2),
            seg(3, 4),
        ],
    );
    let geometries = [
        net_shape(curve),
        lines_shape([100.0, 100.0], &chains),
        preset("rect", &[]),
    ];
    let edits = [
        NetworkEdit::Move {
            to: vec![(1, [55.0, 15.0])],
        },
        NetworkEdit::Tangent {
            set: vec![(1, Side::A, [5.0, 5.0])],
        },
        NetworkEdit::Kind {
            vertices: vec![1],
            kind: NodeKind::Smooth,
        },
        NetworkEdit::Corner {
            vertices: vec![1],
            radius: Some(4.0),
        },
        NetworkEdit::Insert(Insertion::Split { segment: 1, t: 0.5 }),
        NetworkEdit::Insert(Insertion::Point {
            at: [95.0, 5.0],
            from: Some(4),
        }),
        NetworkEdit::Delete {
            vertices: vec![1],
            segments: vec![],
            heal: true,
        },
        NetworkEdit::Delete {
            vertices: vec![1],
            segments: vec![],
            heal: false,
        },
        NetworkEdit::Cut {
            at: vec![(1, 0.25), (1, 0.75)],
        },
        NetworkEdit::Join {
            a: 0,
            b: 4,
            smooth: true,
        },
        NetworkEdit::Join {
            a: 2,
            b: 3,
            smooth: false,
        },
        NetworkEdit::Close { vertex: 0 },
        NetworkEdit::Add {
            vertices: vec![corner([5.0, 95.0])],
            segments: vec![seg(0, 5)],
        },
    ];
    for (g, shape) in geometries.iter().enumerate() {
        let mut applied = 0;
        for edit in &edits {
            let one = apply_all(
                shape,
                100.0,
                100.0,
                slice::from_ref(edit),
                &Picked::default(),
            )
            .map(|t| t.applied);
            let base = apply(shape, 100.0, 100.0, &ShapeEdit::Network(edit.clone()));
            assert_eq!(one, base, "{edit:?} on geometry {g}");
            applied += usize::from(base.is_ok());
        }
        // The chains take every edit. The rectangle, a closed loop of four points, refuses the five that need an open
        // end or a point it lacks.
        let want = if g < 2 { edits.len() } else { 8 };
        assert_eq!(applied, want, "edits applied on geometry {g}");
    }
}

#[test]
fn a_batch_runs_in_the_lift_s_space_and_fits_the_frame_once() {
    let shape = lines_shape(
        [10.0, 10.0],
        &[(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false)],
    );
    let edits = [
        NetworkEdit::Insert(Insertion::Point {
            at: [20.0, 10.0],
            from: Some(2),
        }),
        NetworkEdit::Tangent {
            set: vec![(2, Side::A, [3.0, 0.0])],
        },
    ];
    let t = track(&shape, 10.0, 10.0, &edits, &picked(&[2], &[], None));
    let want = network(
        [20.0, 10.0],
        vec![
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([10.0, 10.0]),
            corner([20.0, 10.0]),
        ],
        vec![seg(0, 1), seg(1, 2), curved(2, 3, [3.0, 0.0], [0.0, 0.0])],
    );
    assert_eq!(
        t.applied.shape.geometry,
        Geometry::Network(Arc::new(want.clone()))
    );
    assert_eq!(t.applied.frame, Some(Rect::new(0.0, 0.0, 20.0, 10.0)));
    assert_eq!(t.kept, picked(&[2], &[], None));
    assert_eq!(t.made, picked(&[3], &[2], None));
    assert_eq!(t.after, fingerprint(&want, [20.0, 10.0]));
}

/// The open curve (0, 0) to (30, 0), bowed down.
fn bow() -> Network {
    network(
        [30.0, 30.0],
        vec![corner([0.0, 0.0]), corner([30.0, 0.0])],
        vec![curved(0, 1, [10.0, 10.0], [-10.0, 10.0])],
    )
}

#[test]
fn a_split_makes_the_second_half_and_moves_the_far_handle_onto_it() {
    let keep = picked(&[0, 1], &[0], Some((0, Side::B)));
    let edit = NetworkEdit::Insert(Insertion::Split { segment: 0, t: 0.5 });
    let t = track(&net_shape(bow()), 30.0, 30.0, &[edit], &keep);
    assert_eq!(t.kept, picked(&[0, 1], &[0], Some((1, Side::B))));
    assert_eq!(t.made, picked(&[2], &[1], None));
    let n = lifted(&t, 30.0, 30.0);
    assert_eq!((n.segments[1].a, n.segments[1].b), (2, 1));
    assert!(
        near(n.vertices[1].at, rebased(&t, [30.0, 0.0])),
        "vertex 1 stays"
    );
    // The second half of the bow from t = 0.5 ends with half the old tangent at b.
    let at_b = tangent(&n, (1, Side::B));
    assert!(near(at_b, [-5.0, 5.0]), "the kept handle is {at_b:?}");
}

#[test]
fn a_cut_at_two_places_makes_two_pairs_and_the_last_piece_takes_the_far_handle() {
    let edit = NetworkEdit::Cut {
        at: vec![(0, 0.25), (0, 0.5)],
    };
    let t = track(
        &net_shape(bow()),
        30.0,
        30.0,
        &[edit],
        &picked(&[], &[], Some((0, Side::B))),
    );
    assert_eq!(t.made, picked(&[2, 3, 4, 5], &[1, 2], None));
    assert_eq!(t.kept, picked(&[], &[], Some((2, Side::B))));
    let n = lifted(&t, 30.0, 30.0);
    let ends: Vec<(u32, u32)> = n.segments.iter().map(|s| (s.a, s.b)).collect();
    assert_eq!(ends, [(0, 2), (3, 4), (5, 1)]);
    let at_b = tangent(&n, (2, Side::B));
    assert!(near(at_b, [-5.0, 5.0]), "the kept handle is {at_b:?}");
}

/// The chain 0 to 1 to 2 to 3 along the x axis, each segment curved with its own tangents.
fn four() -> Network {
    network(
        [30.0, 30.0],
        vec![
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([20.0, 0.0]),
            corner([30.0, 0.0]),
        ],
        vec![
            curved(0, 1, [1.0, 0.0], [0.0, 1.0]),
            curved(1, 2, [2.0, 0.0], [0.0, 2.0]),
            curved(2, 3, [3.0, 0.0], [0.0, 3.0]),
        ],
    )
}

#[test]
fn a_healing_delete_folds_the_next_segment_into_the_one_before() {
    let heal = NetworkEdit::Delete {
        vertices: vec![1],
        segments: vec![],
        heal: true,
    };
    for (handle, want, value) in [
        ((0, Side::A), Some((0, Side::A)), [1.0, 0.0]),
        ((1, Side::B), Some((0, Side::B)), [0.0, 2.0]),
        ((0, Side::B), None, [0.0, 0.0]),
        ((1, Side::A), None, [0.0, 0.0]),
    ] {
        let keep = picked(&[0, 2, 3], &[0, 1, 2], Some(handle));
        let t = track(
            &net_shape(four()),
            30.0,
            30.0,
            slice::from_ref(&heal),
            &keep,
        );
        assert_eq!(
            t.kept,
            picked(&[0, 1, 2], &[0, 1], want),
            "keeping {handle:?}"
        );
        assert_eq!(t.made, Picked::default());
        let n = lifted(&t, 30.0, 30.0);
        assert_eq!((n.segments[0].a, n.segments[0].b), (0, 1));
        assert!(
            near(n.vertices[1].at, rebased(&t, [20.0, 0.0])),
            "old 2 is 1"
        );
        if let Some(end) = want {
            assert_eq!(tangent(&n, end), value, "the handle kept from {handle:?}");
        }
    }
}

#[test]
fn a_delete_without_heal_breaks_the_chain_and_numbers_the_rest_again() {
    let edit = NetworkEdit::Delete {
        vertices: vec![1],
        segments: vec![],
        heal: false,
    };
    let keep = picked(&[0, 2, 3], &[0, 1, 2], Some((2, Side::A)));
    let t = track(&net_shape(four()), 30.0, 30.0, &[edit], &keep);
    // Segments 0 and 1 touch vertex 1 and go, so the survivor, old segment 2, is numbered 0.
    assert_eq!(t.kept, picked(&[0, 1, 2], &[0], Some((0, Side::A))));
    assert_eq!(t.made, Picked::default());
    let n = lifted(&t, 30.0, 30.0);
    assert_eq!(n.segments.len(), 1);
    assert_eq!((n.segments[0].a, n.segments[0].b), (1, 2));
    assert_eq!(tangent(&n, (0, Side::A)), [3.0, 0.0]);
    assert!(
        near(n.vertices[0].at, rebased(&t, [0.0, 0.0])),
        "vertex 0 is alone"
    );
}

#[test]
fn a_join_of_two_ends_at_one_place_merges_the_second_into_the_first() {
    let n = network(
        [30.0, 30.0],
        vec![
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([10.0, 0.0]),
            corner([20.0, 10.0]),
        ],
        vec![curved(0, 1, [1.0, 1.0], [0.0, 0.0]), seg(2, 3)],
    );
    let edit = NetworkEdit::Join {
        a: 1,
        b: 2,
        smooth: false,
    };
    let t = track(
        &net_shape(n),
        30.0,
        30.0,
        &[edit],
        &picked(&[1, 2, 3], &[0, 1], None),
    );
    assert_eq!(t.kept, picked(&[1, 2], &[0, 1], None));
    assert_eq!(t.made, Picked::default());
    let n = lifted(&t, 30.0, 30.0);
    assert_eq!((n.segments[1].a, n.segments[1].b), (1, 2));
}

// Only the merged end is picked: it must land on the end it merged into, not drop out of the selection.
#[test]
fn a_picked_end_that_a_join_merges_stays_picked_as_the_end_it_merged_into() {
    let n = network(
        [30.0, 30.0],
        vec![
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([10.0, 0.0]),
            corner([20.0, 10.0]),
        ],
        vec![curved(0, 1, [1.0, 1.0], [0.0, 0.0]), seg(2, 3)],
    );
    let edit = NetworkEdit::Join {
        a: 1,
        b: 2,
        smooth: false,
    };
    let t = track(&net_shape(n), 30.0, 30.0, &[edit], &picked(&[2], &[], None));
    assert_eq!(t.kept, picked(&[1], &[], None));
}

#[test]
fn a_join_of_two_ends_turns_one_chain_and_its_handles_go_with_it() {
    let n = network(
        [30.0, 30.0],
        vec![
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([20.0, 10.0]),
            corner([30.0, 10.0]),
        ],
        vec![
            curved(0, 1, [1.0, 1.0], [0.0, 0.0]),
            curved(3, 2, [1.0, 1.0], [2.0, 2.0]),
        ],
    );
    let edit = NetworkEdit::Join {
        a: 1,
        b: 2,
        smooth: true,
    };
    let t = track(
        &net_shape(n),
        30.0,
        30.0,
        &[edit],
        &picked(&[], &[], Some((1, Side::A))),
    );
    assert_eq!(t.kept, picked(&[], &[], Some((1, Side::B))));
    assert_eq!(t.made, picked(&[], &[2], None));
    let n = lifted(&t, 30.0, 30.0);
    assert_eq!((n.segments[1].a, n.segments[1].b), (2, 3));
    assert_eq!(tangent(&n, (1, Side::B)), [1.0, 1.0]);
    assert_eq!((n.segments[2].a, n.segments[2].b), (1, 2));
}

#[test]
fn a_corner_that_sanitizing_drops_still_numbers_the_result_as_lines() {
    // An own corner of infinity is no corner once sanitized, so the result is stored as one path through the new point.
    let path = lines_shape(
        [10.0, 10.0],
        &[(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false)],
    );
    let edits = [
        NetworkEdit::Corner {
            vertices: vec![1],
            radius: Some(f32::INFINITY),
        },
        NetworkEdit::Insert(Insertion::Split { segment: 0, t: 0.5 }),
    ];
    let t = track(&path, 10.0, 10.0, &edits, &picked(&[1], &[], None));
    assert_eq!(
        paths_of(&t.applied.shape),
        [(
            vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 10.0]],
            false
        )]
    );
    assert_eq!(t.made, picked(&[1], &[1], None));
    assert_eq!(t.kept, picked(&[2], &[], None));
}

#[test]
fn a_result_stored_as_lines_is_numbered_as_its_lift_numbers_it() {
    let line = lines_shape([10.0, 10.0], &[(&[[0.0, 0.0], [10.0, 0.0]], false)]);
    let cut = NetworkEdit::Cut { at: vec![(0, 0.5)] };
    let t = track(&line, 10.0, 10.0, &[cut], &picked(&[1], &[], None));
    assert_eq!(
        paths_of(&t.applied.shape),
        [
            (vec![[0.0, 0.0], [5.0, 0.0]], false),
            (vec![[5.0, 0.0], [10.0, 0.0]], false)
        ],
        "a cut line is two paths, the second starting at the twin"
    );
    assert_eq!(t.made, picked(&[1, 2], &[1], None));
    assert_eq!(t.kept, picked(&[3], &[], None));

    let triangle = lines_shape(
        [10.0, 10.0],
        &[(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], true)],
    );
    let split = NetworkEdit::Insert(Insertion::Split { segment: 0, t: 0.5 });
    let t = track(&triangle, 10.0, 10.0, &[split], &picked(&[1, 2], &[], None));
    assert_eq!(
        paths_of(&t.applied.shape),
        [(
            vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 10.0]],
            true
        )],
        "a point on the triangle's first side sits second in the path"
    );
    assert_eq!(t.made, picked(&[1], &[1], None));
    assert_eq!(t.kept, picked(&[2, 3], &[], None));

    let onto = NetworkEdit::Move {
        to: vec![(2, [0.0, 0.0])],
    };
    let t = track(&triangle, 10.0, 10.0, &[onto], &picked(&[2], &[1, 2], None));
    assert_eq!(t.applied.frame, Some(Rect::new(0.0, 0.0, 10.0, 0.0)));
    assert_eq!(
        paths_of(&t.applied.shape),
        [(vec![[0.0, 0.0], [10.0, 0.0], [0.0, 0.0]], true)]
    );
    assert_eq!(t.kept, picked(&[0], &[1], None));
    assert_eq!(
        lifted(&t, 10.0, 10.0).vertices.len(),
        2,
        "the last point, on the first, has no vertex of its own in the lift"
    );
}

#[test]
fn the_fingerprint_follows_every_part_numbering_depends_on_and_no_fill() {
    let mut base = network(
        [30.0, 30.0],
        vec![
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([10.0, 10.0]),
        ],
        vec![seg(0, 1), curved(1, 2, [1.0, 0.0], [0.0, 1.0]), seg(2, 0)],
    );
    base.regions = vec![Region {
        loops: vec![vec![0, 1, 2]],
        rule: FillRule::NonZero,
        fills: None,
    }];
    let size = [30.0, 30.0];
    let f = fingerprint(&base, size);

    let mut moved = base.clone();
    moved.vertices[1].at = [10.0, 1.0];
    assert_ne!(fingerprint(&moved, size), f, "a vertex moved");
    let mut turned = base.clone();
    turned.segments[1].ta = [2.0, 0.0];
    assert_ne!(fingerprint(&turned, size), f, "a tangent changed");
    let mut fewer = base.clone();
    fewer.segments.pop();
    assert_ne!(fingerprint(&fewer, size), f, "a segment went");
    assert_ne!(fingerprint(&base, [30.0, 31.0]), f, "the size changed");
    let mut painted = base.clone();
    painted.regions[0].fills = Some(vec![Layer::of(Fill::Solid {
        color: (Rgb(255, 0, 0)).into(),
        transparency: 0.0,
    })]);
    assert_eq!(fingerprint(&painted, size), f, "a fill changes no index");

    let rect = preset("rect", &[]);
    assert_eq!(
        fingerprint(&lift(&rect, 100.0, 80.0), [100.0, 80.0]),
        fingerprint(&lift(&rect, 100.0, 80.0), [100.0, 80.0]),
        "two lifts of one shape"
    );

    let mut seen = HashSet::new();
    for i in 0..10_000u16 {
        let mut n = base.clone();
        n.vertices[1].at = [f32::from(i % 100) * 0.25, f32::from(i / 100) * 0.25];
        seen.insert(fingerprint(&n, size));
    }
    assert_eq!(seen.len(), 10_000, "10,000 places of one point");

    let edit = NetworkEdit::Move {
        to: vec![(1, [40.0, 2.0])],
    };
    let t = track(&net_shape(base), 30.0, 30.0, &[edit], &Picked::default());
    let n = lifted(&t, 30.0, 30.0);
    assert_eq!(t.after, fingerprint(&n, n.size));
}

#[test]
fn add_appends_its_parts_and_refuses_an_end_past_them() {
    let chain = network(
        [100.0, 100.0],
        vec![
            corner([0.0, 0.0]),
            corner([50.0, 0.0]),
            vertex([90.0, 40.0], NodeKind::Smooth),
        ],
        vec![seg(0, 1), seg(1, 2)],
    );
    let shape = net_shape(chain);
    let add = NetworkEdit::Add {
        vertices: vec![corner([90.0, 90.0])],
        segments: vec![seg(2, 3)],
    };
    let t = track(&shape, 100.0, 100.0, &[add], &Picked::default());
    assert_eq!(t.made, picked(&[3], &[2], None));
    let n = lifted(&t, 100.0, 100.0);
    assert_eq!(n.segments[2], seg(2, 3));
    assert!(
        near(n.vertices[3].at, rebased(&t, [90.0, 90.0])),
        "the new vertex"
    );

    let past = NetworkEdit::Add {
        vertices: vec![corner([1.0, 1.0])],
        segments: vec![seg(1, 9), seg(8, 0)],
    };
    assert_eq!(
        apply_all(&shape, 100.0, 100.0, &[past], &Picked::default()),
        Err(Refusal::NoVertex(9))
    );

    let empty = NetworkEdit::Add {
        vertices: vec![],
        segments: vec![],
    };
    let keep = picked(&[1], &[1], None);
    let t = track(&shape, 100.0, 100.0, &[empty], &keep);
    assert_eq!(t.applied.shape, shape.clone().sanitized());
    assert_eq!(t.applied.frame, None);
    assert_eq!((t.kept, t.made), (keep, Picked::default()));

    let refused_late = [
        NetworkEdit::Move {
            to: vec![(0, [5.0, 5.0])],
        },
        NetworkEdit::Delete {
            vertices: vec![9],
            segments: vec![],
            heal: false,
        },
    ];
    assert_eq!(
        apply_all(&shape, 100.0, 100.0, &refused_late, &Picked::default()),
        Err(Refusal::NoVertex(9))
    );
}

#[test]
fn a_batch_past_the_vertex_limit_is_refused_and_apply_still_cuts_it() {
    let full = network(
        [100.0, 100.0],
        vec![corner([1.0, 1.0]); MAX_VERTICES],
        vec![],
    );
    let shape = net_shape(full);
    let add = NetworkEdit::Add {
        vertices: vec![corner([2.0, 2.0])],
        segments: vec![],
    };
    assert_eq!(
        apply_all(
            &shape,
            100.0,
            100.0,
            slice::from_ref(&add),
            &Picked::default()
        )
        .err(),
        Some(Refusal::TooMany)
    );
    let cut = apply(&shape, 100.0, 100.0, &ShapeEdit::Network(add)).expect("apply cuts");
    match &cut.shape.geometry {
        Geometry::Network(n) => assert_eq!(n.vertices.len(), MAX_VERTICES),
        other => panic!("not a network: {other:?}"),
    }
}

#[test]
fn a_hit_takes_a_vertex_over_a_handle_over_a_segment() {
    let n = network(
        [100.0, 100.0],
        vec![corner([0.0, 0.0]), corner([10.0, 0.0])],
        vec![curved(0, 1, [1.0, 0.0], [0.0, 0.0])],
    );
    let shown = picked(&[0], &[], None);
    assert_eq!(hit(&n, [0.5, 0.0], 2.0, &shown), PointHit::Vertex(0));
    assert_eq!(
        hit(&n, [1.0, 0.0], 0.5, &shown),
        PointHit::Handle {
            segment: 0,
            side: Side::A
        }
    );
    assert!(
        matches!(
            hit(&n, [1.0, 0.0], 0.5, &Picked::default()),
            PointHit::Segment { segment: 0, .. }
        ),
        "an unshown handle is not hit, and the segment under it is"
    );

    let twins = network(
        [100.0, 100.0],
        vec![
            corner([0.0, 0.0]),
            corner([50.0, 50.0]),
            corner([50.0, 50.0]),
        ],
        vec![],
    );
    assert_eq!(
        hit(&twins, [50.0, 50.0], 1.0, &Picked::default()),
        PointHit::Vertex(1)
    );
    assert_eq!(
        hit(&twins, [50.0, 50.0], 1.0, &picked(&[2], &[], None)),
        PointHit::Vertex(2)
    );

    let line = network(
        [100.0, 100.0],
        vec![corner([0.0, 0.0]), corner([10.0, 0.0])],
        vec![seg(0, 1)],
    );
    assert_eq!(
        hit(&line, [2.5, 0.5], 1.0, &Picked::default()),
        PointHit::Segment {
            segment: 0,
            t: 0.25
        }
    );
    assert_eq!(
        hit(&line, [5.0, 3.0], 1.0, &Picked::default()),
        PointHit::Nothing
    );
}

#[test]
fn a_hit_evaluates_only_the_segment_whose_grown_box_holds_the_pointer() {
    let mut vertices = Vec::new();
    let mut segments = Vec::new();
    for k in 0..1_000u16 {
        let x = f32::from(k) * 10.0;
        vertices.extend([corner([x, 0.0]), corner([x + 5.0, 0.0])]);
        segments.push(seg(2 * u32::from(k), 2 * u32::from(k) + 1));
    }
    segments[500] = curved(1_000, 1_001, [1.0, 1.0], [1.0, 1.0]);
    let n = network([10_000.0, 100.0], vertices, segments);
    let (found, work) = hit_measured(&n, [3.0, 0.5], 1.0, &Picked::default());
    assert_eq!(found, PointHit::Segment { segment: 0, t: 0.6 });
    assert_eq!(
        work,
        HitWork {
            boxes: 3_000,
            curves: 1
        }
    );
    // Segment 500's two handle ends, reached three ways, are counted once each.
    let shown = picked(&[1_000], &[500], Some((500, Side::A)));
    let (_, work) = hit_measured(&n, [3.0, 0.5], 1.0, &shown);
    assert_eq!(
        work,
        HitWork {
            boxes: 3_002,
            curves: 1
        }
    );
}

#[test]
fn chords_skip_what_skip_names_follow_a_curve_and_leave_out_what_is_out_of_view() {
    let n = network(
        [100.0, 100.0],
        vec![
            corner([0.0, 0.0]),
            corner([40.0, 0.0]),
            corner([40.0, 40.0]),
        ],
        vec![seg(0, 1), curved(1, 2, [20.0, 0.0], [20.0, 0.0])],
    );
    let all = Rect::new(-10.0, -10.0, 110.0, 110.0);
    let mut out = Vec::new();
    chords(&n, all, 0.1, &picked(&[], &[1], None), &mut out);
    assert_eq!(
        out,
        [Chord {
            from: [0.0, 0.0],
            to: [40.0, 0.0],
            segment: 0
        }]
    );

    out.clear();
    chords(&n, all, 0.1, &picked(&[], &[0], None), &mut out);
    assert!(out.len() > 1, "a curve is more than one piece");
    assert!(out.iter().all(|c| c.segment == 1), "only the curve");
    assert_eq!(
        (out[0].from, out[out.len() - 1].to),
        ([40.0, 0.0], [40.0, 40.0])
    );
    let curve = CubicBez::new((40.0, 0.0), (60.0, 0.0), (60.0, 40.0), (40.0, 40.0));
    for (i, c) in out.iter().enumerate() {
        if let Some(next) = out.get(i + 1) {
            assert_eq!(c.to, next.from, "piece {i} meets the next");
        }
        let mid = Point::new(
            f64::from(c.from[0] + c.to[0]) / 2.0,
            f64::from(c.from[1] + c.to[1]) / 2.0,
        );
        let off = curve.nearest(mid, 1e-9).distance_sq.sqrt();
        assert!(off <= 0.1 + 1e-3, "piece {i} lies {off} from the curve");
    }

    let mut kept = vec![out[0]];
    chords(
        &n,
        Rect::new(100.0, 100.0, 200.0, 200.0),
        0.1,
        &Picked::default(),
        &mut kept,
    );
    assert_eq!(
        kept,
        [out[0]],
        "nothing in view is added and nothing is cleared"
    );
}

#[test]
fn line_order_numbers_a_network_as_the_lift_of_its_lines_does() {
    // A lone vertex first, a closed triangle, and an open chain whose segment runs from the higher index.
    let n = network(
        [100.0, 100.0],
        vec![
            corner([50.0, 50.0]),
            corner([0.0, 0.0]),
            corner([10.0, 0.0]),
            corner([10.0, 10.0]),
            corner([20.0, 20.0]),
            corner([30.0, 30.0]),
        ],
        vec![seg(5, 4), seg(2, 3), seg(3, 1), seg(1, 2)],
    );
    let order = line_order(&n).expect("lines can say it");
    assert_eq!(
        order,
        LineOrder {
            vertices: vec![5, 0, 1, 2, 4, 3],
            segments: vec![Some(3), Some(1), Some(2), Some(0)],
        }
    );
    let stored = net_shape(n.clone()).sanitized();
    let back = lift(&stored, 100.0, 100.0);
    for (v, vertex) in n.vertices.iter().enumerate() {
        assert_eq!(
            back.vertices[order.vertices[v] as usize].at, vertex.at,
            "vertex {v}"
        );
    }
    for (s, segment) in n.segments.iter().enumerate() {
        let to = order.segments[s].expect("every segment is in the lift");
        let lifted = back.segments[to as usize];
        let ends = (lifted.a, lifted.b);
        let mapped = (
            order.vertices[segment.a as usize],
            order.vertices[segment.b as usize],
        );
        assert_eq!(ends, mapped, "segment {s}");
    }

    let broken = network(
        [100.0, 100.0],
        vec![corner([0.0, 0.0]), corner([20.0, 0.0]), corner([30.0, 0.0])],
        vec![seg(1, 2)],
    );
    assert_eq!(
        line_order(&broken),
        Some(LineOrder {
            vertices: vec![2, 0, 1],
            segments: vec![Some(0)],
        })
    );

    let folded = network(
        [100.0, 100.0],
        vec![corner([0.0, 0.0]), corner([10.0, 0.0]), corner([0.0, 0.0])],
        vec![seg(0, 1), seg(1, 2), seg(2, 0)],
    );
    assert_eq!(
        line_order(&folded),
        Some(LineOrder {
            vertices: vec![0, 1, 0],
            segments: vec![Some(0), Some(1), None],
        })
    );

    let mut bent = broken;
    bent.segments[0].ta = [1.0, 1.0];
    assert_eq!(line_order(&bent), None);
}

#[test]
fn paths_inside_and_the_placement_maps() {
    let n = network(
        [100.0, 100.0],
        (0..9u8).map(|i| corner([f32::from(i), 0.0])).collect(),
        vec![
            seg(1, 2),
            seg(2, 3),
            seg(3, 1),
            seg(0, 5),
            seg(6, 7),
            seg(7, 8),
            seg(8, 6),
        ],
    );
    assert_eq!(
        paths(&n),
        [
            picked(&[0, 5], &[3], None),
            picked(&[1, 2, 3], &[0, 1, 2], None),
            picked(&[4], &[], None),
            picked(&[6, 7, 8], &[4, 5, 6], None),
        ]
    );

    let n = network(
        [100.0, 100.0],
        vec![
            corner([5.0, 5.0]),
            corner([15.0, 5.0]),
            corner([2.0, 2.0]),
            corner([12.0, 12.0]),
        ],
        vec![seg(0, 2), seg(0, 1), seg(2, 3)],
    );
    let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    assert_eq!(inside(&n, &square), picked(&[0, 2], &[0], None));
    assert_eq!(inside(&n, &[[0.0, 0.0], [10.0, 10.0]]), Picked::default());

    let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
    let turned = Placement {
        x: 100.0,
        y: 50.0,
        w: 20.0,
        h: 10.0,
        rot: 90.0,
        flip_x: false,
        flip_y: false,
    };
    // Turned a quarter clockwise about its centre, the top left corner is the turned box's top right.
    assert!(close(turned.to_world([0.0, 0.0]), [115.0, 45.0]), "turned");
    let flipped = Placement {
        rot: 0.0,
        flip_x: true,
        ..turned
    };
    assert!(
        close(flipped.to_world([0.0, 0.0]), [120.0, 50.0]),
        "flipped"
    );

    let both = Placement {
        rot: 30.0,
        flip_x: true,
        flip_y: true,
        ..turned
    };
    let frame = Rect::new(-5.0, 2.0, 25.0, 12.0);
    let after = placed(both, frame);
    for p in [[0.0, 0.0], [20.0, 10.0], [7.0, -3.0]] {
        assert!(
            near(both.to_own(both.to_world(p)), p),
            "{p:?} there and back"
        );
        let moved = [p[0] - frame.x0 as f32, p[1] - frame.y0 as f32];
        assert!(
            close(after.to_world(moved), both.to_world(p)),
            "{p:?} keeps its place"
        );
    }
}

#[test]
fn indexes_past_the_lift_are_dropped_from_keep() {
    let t = track(
        &net_shape(bow()),
        30.0,
        30.0,
        &[NetworkEdit::Move {
            to: vec![(1, [30.0, 1.0])],
        }],
        &picked(&[1, 7], &[0, 3], Some((4, Side::A))),
    );
    assert_eq!(t.kept, picked(&[1], &[0], None));
    assert_eq!(t.made, Picked::default());
}
