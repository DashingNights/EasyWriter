//! The one pool of edits: every edit on every geometry, the colour rule, the lift, the frame and where it is placed, the
//! roles, and the JSON a command sends. Expected values follow from each edit's stated rule, worked out by hand.

use std::sync::Arc;

use ew_doc::connector::LineCap;
use ew_doc::effects::ShapeEffects;
use ew_doc::fill::{Fill, PatternFill};
use ew_doc::freeform::{FreePath, InkTool, NodeKind};
use ew_doc::line_dash::LineDash;
use ew_doc::props::Rgb;
use ew_doc::shape::{
    Corners, Geometry, InkMark, Join, Layer, LineEnd, Lines, Network, Region, Segment, Shape,
    Stroke, StrokePosition, Sweep, Vertex,
};
use ew_shape::{
    Applied, CornersPatch, Insertion, NetworkEdit, PartFill, Placement, Refusal, Role, ShapeEdit,
    Side, StrokePatch, apply, fits, lift, outline, placed,
};
use kurbo::{Affine, Point, Rect};

use crate::figure::{preset, shape_of};

const RED: Rgb = Rgb(255, 0, 0);
const BLUE: Rgb = Rgb(0, 0, 255);

fn solid(color: Rgb, transparency: f32) -> Layer {
    Layer::of(Fill::Solid {
        color: color.into(),
        transparency,
    })
}

fn pattern() -> Layer {
    Layer::of(Fill::Pattern(PatternFill {
        preset: "pct50".to_string(),
        fg: RED.into(),
        bg: BLUE.into(),
    }))
}

fn lines(paths: Vec<FreePath>, ink: Option<InkMark>) -> Geometry {
    Geometry::Lines(Arc::new(Lines {
        size: [100.0, 80.0],
        paths,
        ink,
    }))
}

fn path(pts: &[[f32; 2]], closed: bool) -> FreePath {
    FreePath {
        pts: pts.to_vec(),
        closed,
    }
}

fn ink() -> Geometry {
    lines(
        vec![path(&[[0.0, 0.0], [40.0, 30.0], [90.0, 70.0]], false)],
        Some(InkMark {
            tool: InkTool::Highlighter,
            order: Some(3),
        }),
    )
}

fn corner(at: [f32; 2]) -> Vertex {
    Vertex {
        at,
        kind: NodeKind::Corner,
        corner: None,
    }
}

/// An open curve from (0, 0) to (100, 80), bowed above the line between them.
fn curve() -> Network {
    Network {
        size: [100.0, 80.0],
        vertices: vec![corner([0.0, 0.0]), corner([100.0, 80.0])],
        segments: vec![Segment {
            a: 0,
            b: 1,
            ta: [40.0, 0.0],
            tb: [-40.0, 0.0],
            bare: false,
        }],
        ..Network::default()
    }
}

/// Every kind of geometry, named.
fn geometries() -> Vec<(&'static str, Geometry)> {
    vec![
        ("a preset", preset("star5", &[]).geometry),
        ("a rectangle", Geometry::Rect),
        ("a whole ellipse", Geometry::Ellipse(Sweep::WHOLE)),
        (
            "a part ellipse",
            Geometry::Ellipse(Sweep {
                start: 0.0,
                sweep: 270.0,
                inner: 0.5,
            }),
        ),
        ("a polygon", Geometry::Polygon { sides: 6 }),
        (
            "a star",
            Geometry::Star {
                points: 5,
                inner: 0.4,
            },
        ),
        (
            "straight chains",
            lines(
                vec![path(&[[0.0, 0.0], [100.0, 0.0], [50.0, 80.0]], true)],
                None,
            ),
        ),
        ("ink", ink()),
        ("a network", Geometry::Network(Arc::new(curve()))),
    ]
}

/// One edit of each kind, for a shape with one fill and one stroke paint, and two that name what is not there.
fn edits() -> Vec<ShapeEdit> {
    vec![
        ShapeEdit::Geometry(Geometry::Polygon { sides: 5 }),
        ShapeEdit::Adjust {
            guide: "adj".to_string(),
            value: 30_000,
        },
        ShapeEdit::Adjust {
            guide: "adj9".to_string(),
            value: 1,
        },
        ShapeEdit::Corners(CornersPatch {
            radius: Some(4.0),
            each: None,
            smoothing: Some(0.5),
        }),
        ShapeEdit::Corners(CornersPatch {
            each: Some([1.0, 2.0, 3.0, 4.0]),
            ..CornersPatch::default()
        }),
        ShapeEdit::SetFills(vec![solid(BLUE, 0.0), pattern()]),
        ShapeEdit::Fill {
            at: 1,
            layer: Some(pattern()),
        },
        ShapeEdit::Fill { at: 0, layer: None },
        ShapeEdit::Fill {
            at: 2,
            layer: Some(pattern()),
        },
        ShapeEdit::MoveFill { from: 0, to: 0 },
        ShapeEdit::FillColour {
            color: Some(BLUE.into()),
            transparency: None,
        },
        ShapeEdit::SetStrokePaints(Vec::new()),
        ShapeEdit::StrokePaint {
            at: 0,
            layer: Some(pattern()),
        },
        ShapeEdit::MoveStrokePaint { from: 0, to: 1 },
        ShapeEdit::StrokeColour {
            color: None,
            transparency: None,
        },
        ShapeEdit::StrokeStyle(StrokePatch {
            width: Some(3.0),
            join: Some(Join::Miter),
            dash: Some(LineDash::Dash),
            end: Some(LineEnd::Arrow),
            ..StrokePatch::default()
        }),
        ShapeEdit::Effects(ShapeEffects {
            soft_edge: Some(2.0),
            ..ShapeEffects::default()
        }),
        ShapeEdit::Network(NetworkEdit::Move {
            to: vec![(0, [1.0, 1.0])],
        }),
        ShapeEdit::Network(NetworkEdit::Move {
            to: vec![(9_999, [1.0, 1.0])],
        }),
    ]
}

/// The refusal each edit's rule names for `edit` on `g`, or none.
fn refusal(g: &Geometry, edit: &ShapeEdit) -> Option<Refusal> {
    match edit {
        ShapeEdit::Adjust { guide, .. } => match g {
            Geometry::Preset(_) if guide == "adj" => None,
            Geometry::Preset(_) => Some(Refusal::NoGuide(guide.clone())),
            _ => Some(Refusal::NotAPreset),
        },
        ShapeEdit::Corners(CornersPatch { each: Some(_), .. }) => {
            (*g != Geometry::Rect).then_some(Refusal::EachOnRectOnly)
        }
        ShapeEdit::Fill { at: 2, .. } => Some(Refusal::NoFill(2)),
        ShapeEdit::MoveStrokePaint { to: 1, .. } => Some(Refusal::NoStrokePaint(1)),
        ShapeEdit::Network(NetworkEdit::Move { to }) if to[0].0 == 9_999 => {
            Some(Refusal::NoVertex(9_999))
        }
        _ => None,
    }
}

#[test]
fn every_edit_on_every_geometry_gives_a_sanitized_shape_or_its_refusal() {
    for (name, g) in geometries() {
        let mut shape = shape_of(g.clone());
        shape.fills = vec![solid(RED, 30.0)];
        shape.stroke.paints = vec![solid(BLUE, 0.0)];
        shape.stroke.width = 2.0;
        for edit in edits() {
            match (apply(&shape, 100.0, 80.0, &edit), refusal(&g, &edit)) {
                (Ok(a), None) => {
                    assert_eq!(
                        a.shape.clone().sanitized(),
                        a.shape,
                        "{edit:?} on {name} is sanitized"
                    );
                }
                (Err(got), Some(want)) => assert_eq!(got, want, "{edit:?} on {name}"),
                (got, want) => panic!("{edit:?} on {name}: {got:?}, the rules say {want:?}"),
            }
        }
    }
}

fn recoloured(fills: Vec<Layer>, transparency: Option<f32>) -> Vec<Layer> {
    let shape = Shape {
        fills,
        ..Shape::default()
    };
    let edit = ShapeEdit::FillColour {
        color: Some(BLUE.into()),
        transparency,
    };
    apply(&shape, 10.0, 10.0, &edit)
        .expect("a colour fits any shape")
        .shape
        .fills
}

#[test]
fn a_colour_keeps_a_replaced_solid_s_transparency_gives_0_over_another_paint_and_takes_a_given_one()
{
    assert_eq!(
        recoloured(vec![solid(RED, 30.0)], None),
        [solid(BLUE, 30.0)]
    );
    assert_eq!(recoloured(vec![pattern()], None), [solid(BLUE, 0.0)]);
    assert_eq!(
        recoloured(vec![solid(RED, 30.0)], Some(50.0)),
        [solid(BLUE, 50.0)]
    );
    let hidden = Layer {
        hidden: true,
        ..solid(RED, 80.0)
    };
    assert_eq!(
        recoloured(vec![pattern(), solid(RED, 30.0), hidden], None),
        [solid(BLUE, 30.0)],
        "the topmost visible fill"
    );
    let cleared = ShapeEdit::FillColour {
        color: None,
        transparency: Some(20.0),
    };
    let shape = Shape {
        fills: vec![solid(RED, 30.0)],
        ..Shape::default()
    };
    let none = apply(&shape, 10.0, 10.0, &cleared).expect("no colour fits");
    assert_eq!(none.shape.fills, [], "no colour, no fill");
    // A highlighter stroke recoloured stays half transparent.
    let highlighter = Shape {
        geometry: ink(),
        stroke: ew_doc::shape::Stroke {
            paints: vec![solid(RED, 50.0)],
            ..Default::default()
        },
        ..Shape::default()
    };
    let edit = ShapeEdit::StrokeColour {
        color: Some(BLUE.into()),
        transparency: None,
    };
    let a = apply(&highlighter, 100.0, 80.0, &edit).expect("a colour fits ink");
    assert_eq!(a.shape.stroke.paints, [solid(BLUE, 50.0)]);
}

#[test]
fn adjust_replaces_a_value_that_is_there_and_adds_one_that_is_missing() {
    let arrow = preset("rightArrow", &[("adj1", 10_000)]);
    let adjusted = |guide: &str, value| {
        let edit = ShapeEdit::Adjust {
            guide: guide.to_string(),
            value,
        };
        match apply(&arrow, 100.0, 50.0, &edit)
            .expect("a guide of rightArrow")
            .shape
            .geometry
        {
            Geometry::Preset(p) => p.adjust,
            other => panic!("an adjust keeps the preset: {other:?}"),
        }
    };
    assert_eq!(adjusted("adj1", 30_000), [("adj1".to_string(), 30_000)]);
    assert_eq!(
        adjusted("adj2", 40_000),
        [("adj1".to_string(), 10_000), ("adj2".to_string(), 40_000)]
    );
}

/// The rules of one layer list's edits on [A, B, C]: `put`, `shift` and `set` make the edits and `read` reads the list.
fn check_layer_edits(
    put: fn(usize, Option<Layer>) -> ShapeEdit,
    shift: fn(usize, usize) -> ShapeEdit,
    set: fn(Vec<Layer>) -> ShapeEdit,
    read: fn(&Shape) -> Vec<Layer>,
) {
    let [a, b, c, d] = [
        solid(RED, 0.0),
        solid(BLUE, 0.0),
        pattern(),
        solid(RED, 50.0),
    ];
    let mut shape = shape_of(Geometry::Rect);
    shape.fills = vec![a.clone(), b.clone(), c.clone()];
    shape.stroke.paints = shape.fills.clone();
    let after = |edit: ShapeEdit| {
        let edited = apply(&shape, 100.0, 50.0, &edit).unwrap_or_else(|r| panic!("{edit:?}: {r}"));
        read(&edited.shape)
    };
    assert_eq!(
        after(put(1, Some(d.clone()))),
        [a.clone(), d.clone(), c.clone()],
        "replaced"
    );
    assert_eq!(after(put(1, None)), [a.clone(), c.clone()], "removed");
    assert_eq!(
        after(put(3, Some(d.clone()))),
        [a.clone(), b.clone(), c.clone(), d.clone()],
        "added on top"
    );
    assert_eq!(
        after(shift(0, 2)),
        [b.clone(), c.clone(), a.clone()],
        "moved up"
    );
    assert_eq!(after(shift(2, 0)), [c, a, b], "moved down");
    assert_eq!(after(set(vec![d.clone()])), [d], "set");
}

#[test]
fn a_layer_edit_replaces_removes_adds_moves_and_sets_its_list() {
    check_layer_edits(
        |at, layer| ShapeEdit::Fill { at, layer },
        |from, to| ShapeEdit::MoveFill { from, to },
        ShapeEdit::SetFills,
        |s| s.fills.clone(),
    );
    check_layer_edits(
        |at, layer| ShapeEdit::StrokePaint { at, layer },
        |from, to| ShapeEdit::MoveStrokePaint { from, to },
        ShapeEdit::SetStrokePaints,
        |s| s.stroke.paints.clone(),
    );
}

#[test]
fn a_stroke_style_sets_each_field_it_names_and_leaves_the_rest() {
    let mut shape = shape_of(Geometry::Rect);
    shape.stroke.paints = vec![solid(BLUE, 0.0)];
    let before = shape.stroke.clone();
    let every = StrokePatch {
        width: Some(3.0),
        position: Some(StrokePosition::Outside),
        join: Some(Join::Bevel),
        miter: Some(2.5),
        cap: Some(LineCap::Square),
        dash: Some(LineDash::Dot),
        start: Some(LineEnd::Arrow),
        end: Some(LineEnd::Arrow),
    };
    let styled = |patch: StrokePatch| {
        apply(&shape, 100.0, 50.0, &ShapeEdit::StrokeStyle(patch))
            .expect("a style fits a shape")
            .shape
            .stroke
    };
    assert_eq!(
        styled(every),
        Stroke {
            paints: before.paints.clone(),
            width: 3.0,
            position: StrokePosition::Outside,
            join: Join::Bevel,
            miter: 2.5,
            cap: LineCap::Square,
            dash: LineDash::Dot,
            start: LineEnd::Arrow,
            end: LineEnd::Arrow,
        }
    );
    let width = StrokePatch {
        width: Some(3.0),
        ..StrokePatch::default()
    };
    assert_eq!(
        styled(width),
        Stroke {
            width: 3.0,
            ..before
        }
    );
}

#[test]
fn effects_replace_the_effects() {
    let mut shape = shape_of(Geometry::Rect);
    shape.effects.soft_edge = Some(5.0);
    let soft = ShapeEffects {
        soft_edge: Some(2.0),
        ..ShapeEffects::default()
    };
    let a = apply(&shape, 100.0, 50.0, &ShapeEdit::Effects(soft)).expect("effects fit");
    assert_eq!(a.shape.effects, soft);
    let cleared = apply(
        &shape,
        100.0,
        50.0,
        &ShapeEdit::Effects(ShapeEffects::default()),
    )
    .expect("effects fit");
    assert_eq!(cleared.shape.effects, ShapeEffects::default());
}

#[test]
fn a_radius_clears_a_rectangle_s_four_and_each_sets_them() {
    let mut rect = shape_of(Geometry::Rect);
    rect.corners = Corners {
        radius: 2.0,
        each: Some([1.0, 2.0, 3.0, 4.0]),
        smoothing: 0.3,
    };
    let cornered = |patch: CornersPatch| {
        apply(&rect, 100.0, 50.0, &ShapeEdit::Corners(patch))
            .expect("corners fit a rectangle")
            .shape
            .corners
    };
    assert_eq!(
        cornered(CornersPatch {
            radius: Some(6.0),
            ..CornersPatch::default()
        }),
        Corners {
            radius: 6.0,
            each: None,
            smoothing: 0.3,
        }
    );
    assert_eq!(
        cornered(CornersPatch {
            each: Some([5.0, 6.0, 7.0, 8.0]),
            ..CornersPatch::default()
        }),
        Corners {
            radius: 2.0,
            each: Some([5.0, 6.0, 7.0, 8.0]),
            smoothing: 0.3,
        }
    );
}

fn nudge() -> ShapeEdit {
    ShapeEdit::Network(NetworkEdit::Move {
        to: vec![(0, [1.0, 1.0])],
    })
}

#[test]
fn the_first_point_edit_lifts_a_preset_a_generator_and_ink_and_not_points() {
    for (name, g, lifts) in [
        ("a preset", preset("star5", &[]).geometry, true),
        ("a generator", Geometry::Polygon { sides: 5 }, true),
        ("an ellipse", Geometry::Ellipse(Sweep::WHOLE), true),
        ("ink", ink(), true),
        (
            "straight chains",
            lines(
                vec![path(&[[0.0, 0.0], [100.0, 0.0], [50.0, 80.0]], true)],
                None,
            ),
            false,
        ),
        ("a network", Geometry::Network(Arc::new(curve())), false),
    ] {
        let a = apply(&shape_of(g), 100.0, 80.0, &nudge()).expect("vertex 0 is there");
        assert_eq!(a.lifted, lifts, "{name}");
    }
}

#[test]
fn lifted_ink_has_no_mark_and_strokes_with_round_caps_and_joins() {
    let mut shape = shape_of(ink());
    shape.stroke.cap = LineCap::Flat;
    shape.stroke.join = Join::Miter;
    let a = apply(&shape, 100.0, 80.0, &nudge()).expect("vertex 0 is there");
    let Geometry::Lines(l) = &a.shape.geometry else {
        panic!("straight points stay lines: {:?}", a.shape.geometry);
    };
    assert_eq!(l.ink, None, "no ink mark");
    assert_eq!(
        (a.shape.stroke.cap, a.shape.stroke.join),
        (LineCap::Round, Join::Round)
    );
}

#[test]
fn a_moved_corner_of_a_lifted_rectangle_is_lines_and_a_tangent_makes_a_network() {
    let rect = shape_of(Geometry::Rect);
    let moved = ShapeEdit::Network(NetworkEdit::Move {
        to: vec![(2, [90.0, 40.0])],
    });
    let a = apply(&rect, 100.0, 50.0, &moved).expect("vertex 2 is there");
    assert_eq!(a.frame, None, "the box did not change");
    assert_eq!(
        a.shape.geometry,
        Geometry::Lines(Arc::new(Lines {
            size: [100.0, 50.0],
            paths: vec![path(
                &[[0.0, 0.0], [100.0, 0.0], [90.0, 40.0], [0.0, 50.0]],
                true
            )],
            ink: None,
        }))
    );
    let bent = ShapeEdit::Network(NetworkEdit::Tangent {
        set: vec![(0, Side::A, [10.0, 0.0])],
    });
    let a = apply(&rect, 100.0, 50.0, &bent).expect("segment 0 is there");
    assert!(
        matches!(a.shape.geometry, Geometry::Network(_)),
        "{:?}",
        a.shape.geometry
    );
}

#[test]
fn a_lifted_donut_is_one_region_of_two_loops() {
    let donut = preset("donut", &[]);
    let first = lift(&donut, 40.0, 40.0).vertices[0].at;
    let same = ShapeEdit::Network(NetworkEdit::Move {
        to: vec![(0, first)],
    });
    let a = apply(&donut, 40.0, 40.0, &same).expect("vertex 0 is there");
    assert!(a.lifted);
    let Geometry::Network(n) = &a.shape.geometry else {
        panic!("a donut's curves keep a network");
    };
    assert_eq!(n.regions.len(), 1, "one region");
    assert_eq!(n.regions[0].loops.len(), 2, "the rim and the hole");
}

/// The open ends `a`'s shape draws at its own size `size`.
fn ends_of(a: &Applied, size: [f32; 2]) -> Vec<([f32; 2], bool)> {
    outline(&a.shape, size[0], size[1])
        .ends
        .iter()
        .map(|e| ([e.tip[0].round(), e.tip[1].round()], e.start))
        .collect()
}

#[test]
fn a_lifted_arrow_s_end_is_still_its_end_after_an_insert_a_healing_delete_and_a_join() {
    let size = [100.0, 80.0];
    let mut arrow = preset("line", &[]);
    arrow.stroke.end = LineEnd::Arrow;
    let end = ([100.0, 80.0], false);
    let step = |shape: &Shape, edit: NetworkEdit| {
        let a = apply(shape, size[0], size[1], &ShapeEdit::Network(edit)).expect("a point edit");
        assert_eq!(a.frame, None, "every edit stays inside the box");
        a
    };
    let split = step(
        &arrow,
        NetworkEdit::Insert(Insertion::Split { segment: 0, t: 0.5 }),
    );
    assert!(split.lifted);
    assert!(ends_of(&split, size).contains(&end), "after the insert");
    let mid = lift(&split.shape, size[0], size[1])
        .vertices
        .iter()
        .position(|v| v.at == [50.0, 40.0])
        .expect("the inserted point, halfway along") as u32;
    let healed = step(
        &split.shape,
        NetworkEdit::Delete {
            vertices: vec![mid],
            segments: Vec::new(),
            heal: true,
        },
    );
    assert_eq!(
        ends_of(&healed, size),
        [([0.0, 0.0], true), end],
        "after the delete"
    );
    // Another chain from (60, 10) to (20, 10), whose start then joins the arrow's start: that chain turns round.
    let other = step(
        &healed.shape,
        NetworkEdit::Insert(Insertion::Point {
            at: [60.0, 10.0],
            from: None,
        }),
    );
    let other = step(
        &other.shape,
        NetworkEdit::Insert(Insertion::Point {
            at: [20.0, 10.0],
            from: Some(2),
        }),
    );
    let joined = step(
        &other.shape,
        NetworkEdit::Join {
            a: 2,
            b: 0,
            smooth: false,
        },
    );
    assert_eq!(
        ends_of(&joined, size),
        [([20.0, 10.0], true), end],
        "after the join the chain runs from (20, 10) to the arrow's end"
    );
}

#[test]
fn a_smoothing_only_corner_edit_on_a_round_rect_gives_a_rect_with_its_adj_s_radius() {
    let rounded = preset("roundRect", &[("adj", 20_000)]);
    let edit = ShapeEdit::Corners(CornersPatch {
        smoothing: Some(0.6),
        ..CornersPatch::default()
    });
    let a = apply(&rounded, 100.0, 50.0, &edit).expect("corners fit a roundRect");
    assert_eq!(a.shape.geometry, Geometry::Rect);
    // adj is in 100000ths of the shorter side: 20000 of 50 points is 10.
    assert_eq!(
        a.shape.corners,
        Corners {
            radius: 10.0,
            each: None,
            smoothing: 0.6,
        }
    );
}

#[test]
fn every_geometry_edit_clears_a_network_s_source() {
    let sourced = Network {
        source: Some(Arc::from("<a:custGeom/>")),
        ..curve()
    };
    let shape = shape_of(Geometry::Network(Arc::new(sourced.clone())));
    for edit in [
        ShapeEdit::Geometry(Geometry::Network(Arc::new(sourced))),
        nudge(),
    ] {
        let a = apply(&shape, 100.0, 80.0, &edit).expect("a geometry edit");
        let Geometry::Network(n) = &a.shape.geometry else {
            panic!("a curve keeps a network");
        };
        assert_eq!(n.source, None, "{edit:?}");
    }
}

#[test]
fn a_point_moved_outside_the_box_gives_the_new_frame_and_rebases_the_points() {
    let moved = ShapeEdit::Network(NetworkEdit::Move {
        to: vec![(0, [-20.0, -10.0])],
    });
    let a = apply(&shape_of(Geometry::Rect), 100.0, 50.0, &moved).expect("vertex 0 is there");
    assert_eq!(a.frame, Some(Rect::new(-20.0, -10.0, 100.0, 50.0)));
    assert_eq!(
        a.shape.geometry,
        Geometry::Lines(Arc::new(Lines {
            size: [120.0, 60.0],
            paths: vec![path(
                &[[0.0, 0.0], [120.0, 10.0], [120.0, 60.0], [20.0, 60.0]],
                true
            )],
            ink: None,
        }))
    );
}

#[test]
fn a_stored_network_is_edited_at_the_shape_s_own_size() {
    // Stored at 10 x 8, drawn at 100 x 80: the own-space point (50, 40) is the box's centre.
    let small = Network {
        size: [10.0, 8.0],
        vertices: vec![corner([0.0, 0.0]), corner([10.0, 8.0])],
        ..curve()
    };
    let small = Network {
        segments: vec![Segment {
            ta: [4.0, 0.0],
            tb: [-4.0, 0.0],
            ..curve().segments[0]
        }],
        ..small
    };
    let edit = ShapeEdit::Network(NetworkEdit::Insert(Insertion::Point {
        at: [50.0, 40.0],
        from: None,
    }));
    let a = apply(
        &shape_of(Geometry::Network(Arc::new(small))),
        100.0,
        80.0,
        &edit,
    )
    .expect("a new point");
    let Geometry::Network(n) = &a.shape.geometry else {
        panic!("a curve keeps a network");
    };
    assert_eq!(n.size, [100.0, 80.0]);
    assert_eq!(n.vertices[1].at, [100.0, 80.0], "the stored point, scaled");
    assert_eq!(n.vertices[2].at, [50.0, 40.0], "the new point, as given");
}

/// Where `placement` puts the own-space point `at`: flipped and then turned about the frame's centre, as a board stamp
/// is, then moved to the frame's place.
fn world(placement: Placement, at: Point) -> Point {
    let c = Point::new(placement.w / 2.0, placement.h / 2.0);
    let flip = |on: bool| if on { -1.0 } else { 1.0 };
    let flips = Affine::translate(c.to_vec2())
        * Affine::scale_non_uniform(flip(placement.flip_x), flip(placement.flip_y))
        * Affine::translate(-c.to_vec2());
    let turned = Affine::rotate_about(placement.rot.to_radians(), c) * flips * at;
    Point::new(placement.x + turned.x, placement.y + turned.y)
}

#[test]
fn placed_keeps_every_point_the_edit_did_not_move_where_it_was() {
    let pts = [[0.0, 0.0], [60.0, 20.0], [100.0, 60.0]];
    let shape = shape_of(Geometry::Lines(Arc::new(Lines {
        size: [100.0, 60.0],
        paths: vec![path(&pts, false)],
        ink: None,
    })));
    let place = Placement {
        x: 200.0,
        y: 100.0,
        w: 100.0,
        h: 60.0,
        rot: 90.0,
        flip_x: true,
        flip_y: false,
    };
    // The end point dragged 50 points past the box, and the first point dragged up and to the left of it.
    for (v, to) in [(2, [150.0, 60.0]), (0, [-50.0, -30.0])] {
        let edit = ShapeEdit::Network(NetworkEdit::Move { to: vec![(v, to)] });
        let a = apply(&shape, 100.0, 60.0, &edit).expect("the vertex is there");
        let frame = a.frame.expect("the box grew");
        let after = placed(place, frame);
        assert_eq!((after.w, after.h), (frame.width(), frame.height()));
        for (i, p) in pts.iter().enumerate().filter(|(i, _)| *i != v as usize) {
            let old = Point::new(f64::from(p[0]), f64::from(p[1]));
            let was = world(place, old);
            let is = world(after, old - frame.origin().to_vec2());
            assert!(
                (was - is).hypot() < 1e-4,
                "point {i} after moving point {v}: {was:?} became {is:?}"
            );
        }
    }
}

#[test]
fn each_role_takes_what_its_holder_can_draw() {
    let style = |patch: StrokePatch| ShapeEdit::StrokeStyle(patch);
    // Each edit, and whether a routed line and a picture's outline take it.
    let table = [
        (ShapeEdit::Geometry(Geometry::Rect), false, false),
        (
            ShapeEdit::Adjust {
                guide: "adj".to_string(),
                value: 1,
            },
            false,
            false,
        ),
        (ShapeEdit::Corners(CornersPatch::default()), false, false),
        (ShapeEdit::SetFills(Vec::new()), false, false),
        (ShapeEdit::Fill { at: 0, layer: None }, false, false),
        (ShapeEdit::MoveFill { from: 0, to: 0 }, false, false),
        (
            ShapeEdit::FillColour {
                color: Some(RED.into()),
                transparency: None,
            },
            false,
            false,
        ),
        (ShapeEdit::Effects(ShapeEffects::default()), false, false),
        (nudge(), false, false),
        (ShapeEdit::SetStrokePaints(Vec::new()), true, false),
        (ShapeEdit::StrokePaint { at: 0, layer: None }, true, false),
        (ShapeEdit::MoveStrokePaint { from: 0, to: 0 }, true, false),
        (
            ShapeEdit::StrokeColour {
                color: Some(RED.into()),
                transparency: None,
            },
            true,
            true,
        ),
        (
            ShapeEdit::StrokeColour {
                color: Some(RED.into()),
                transparency: Some(40.0),
            },
            true,
            false,
        ),
        (
            style(StrokePatch {
                width: Some(2.0),
                dash: Some(LineDash::Dash),
                ..StrokePatch::default()
            }),
            true,
            true,
        ),
        (
            style(StrokePatch {
                join: Some(Join::Bevel),
                cap: Some(LineCap::Round),
                miter: Some(2.0),
                ..StrokePatch::default()
            }),
            true,
            false,
        ),
        (
            style(StrokePatch {
                position: Some(StrokePosition::Inside),
                ..StrokePatch::default()
            }),
            false,
            false,
        ),
        (
            style(StrokePatch {
                end: Some(LineEnd::Arrow),
                ..StrokePatch::default()
            }),
            false,
            false,
        ),
    ];
    for (edit, routed, picture) in table {
        assert_eq!(fits(Role::Shape, &edit), Ok(()), "a shape takes {edit:?}");
        let want = |takes: bool, no: Refusal| if takes { Ok(()) } else { Err(no) };
        assert_eq!(
            fits(Role::Routed, &edit),
            want(routed, Refusal::Routed),
            "a routed line and {edit:?}"
        );
        assert_eq!(
            fits(Role::PictureFrame, &edit),
            want(picture, Refusal::PictureFrame),
            "a picture's outline and {edit:?}"
        );
    }
}

#[test]
fn an_edit_reads_from_the_json_a_command_sends() {
    for (json, want) in [
        (
            r#"{"fillColour":{"color":[255,0,0],"transparency":null}}"#,
            ShapeEdit::FillColour {
                color: Some(RED.into()),
                transparency: None,
            },
        ),
        (
            r#"{"strokeStyle":{"width":2}}"#,
            ShapeEdit::StrokeStyle(StrokePatch {
                width: Some(2.0),
                ..StrokePatch::default()
            }),
        ),
        (
            r#"{"network":{"insert":{"split":{"segment":2,"t":0.5}}}}"#,
            ShapeEdit::Network(NetworkEdit::Insert(Insertion::Split { segment: 2, t: 0.5 })),
        ),
        (
            r#"{"network":{"tangent":{"set":[[0,"b",[1.5,0]]]}}}"#,
            ShapeEdit::Network(NetworkEdit::Tangent {
                set: vec![(0, Side::B, [1.5, 0.0])],
            }),
        ),
        (
            r#"{"geometry":{"type":"star","points":6,"inner":0.5}}"#,
            ShapeEdit::Geometry(Geometry::Star {
                points: 6,
                inner: 0.5,
            }),
        ),
    ] {
        let edit: ShapeEdit =
            serde_json::from_str(json).unwrap_or_else(|e| panic!("{json} reads: {e}"));
        assert_eq!(edit, want, "{json}");
    }
}

#[test]
fn a_refusal_says_what_was_wrong_in_plain_words() {
    let said = [
        Refusal::NotAPreset,
        Refusal::NoGuide("adj".to_string()),
        Refusal::EachOnRectOnly,
        Refusal::NoFill(2),
        Refusal::NoStrokePaint(1),
        Refusal::NoVertex(7),
        Refusal::NoSegment(7),
        Refusal::OffSegment(1.5),
        Refusal::NotAnEnd(3),
        Refusal::JoinItself(3),
        Refusal::NotOnOpenPath(3),
        Refusal::OutOfReach,
        Refusal::Routed,
        Refusal::PictureFrame,
    ]
    .map(|r| r.to_string());
    for text in said {
        assert!(
            text.ends_with('.') && !text.contains('\u{2014}') && !text.contains(':'),
            "{text}"
        );
    }
}

#[test]
fn regions_follow_the_points_through_an_edit() {
    // A curved triangle filled by its one explicit region.
    let triangle = Network {
        size: [100.0, 80.0],
        vertices: vec![
            corner([0.0, 80.0]),
            corner([50.0, 0.0]),
            corner([100.0, 80.0]),
        ],
        segments: vec![
            Segment {
                a: 0,
                b: 1,
                ta: [0.0, -20.0],
                tb: [-20.0, 0.0],
                bare: false,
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
        ],
        regions: vec![Region {
            loops: vec![vec![0, 1, 2]],
            ..Region::default()
        }],
        ..Network::default()
    };
    let shape = shape_of(Geometry::Network(Arc::new(triangle)));
    let split = ShapeEdit::Network(NetworkEdit::Insert(Insertion::Split { segment: 0, t: 0.5 }));
    let a = apply(&shape, 100.0, 80.0, &split).expect("segment 0 is there");
    let Geometry::Network(n) = &a.shape.geometry else {
        panic!("a curve keeps a network");
    };
    assert_eq!(
        n.regions[0].loops,
        [vec![0, 3, 1, 2]],
        "the loop passes through the new point"
    );
    assert_eq!(n.vertices[3].kind, NodeKind::Smooth, "a point on a curve");
    let cut = ShapeEdit::Network(NetworkEdit::Cut { at: vec![(1, 0.5)] });
    let a = apply(&shape, 100.0, 80.0, &cut).expect("segment 1 is there");
    let Geometry::Network(n) = &a.shape.geometry else {
        panic!("a curve keeps a network");
    };
    assert_eq!(n.regions, [], "the cut opened the loop, so its region went");
    assert_eq!(
        outline(&a.shape, 100.0, 80.0).ends.len(),
        2,
        "the chain is open at the cut"
    );
}

#[test]
fn a_point_edit_past_the_shape_s_reach_is_refused() {
    let rect = shape_of(Geometry::Rect);
    // A point and a tangent far past it, from the JSON a command sends.
    for json in [
        r#"{"network":{"move":{"to":[[2,[1e30,50]]]}}}"#,
        r#"{"network":{"tangent":{"set":[[0,"a",[0,-1e30]]]}}}"#,
    ] {
        let edit: ShapeEdit = serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"));
        assert_eq!(
            apply(&rect, 100.0, 50.0, &edit),
            Err(Refusal::OutOfReach),
            "{json}"
        );
    }
    // Two points each within reach, but a box wider than a shape can be.
    let apart = ShapeEdit::Network(NetworkEdit::Move {
        to: vec![(0, [-900_000.0, 0.0]), (2, [900_000.0, 50.0])],
    });
    assert_eq!(apply(&rect, 100.0, 50.0, &apart), Err(Refusal::OutOfReach));
}

#[test]
fn a_point_edit_and_a_raw_write_fill_the_same_points_the_same_way() {
    // A filled triangle with one curved side, and regions that fill nothing: one loop that is empty and one whose two
    // vertices no segment joins.
    let curved = Segment {
        a: 0,
        b: 1,
        ta: [0.0, -20.0],
        ..Segment::default()
    };
    let triangle = |loops: Vec<Vec<u32>>| Network {
        size: [100.0, 100.0],
        vertices: vec![
            corner([0.0, 100.0]),
            corner([50.0, 0.0]),
            corner([100.0, 100.0]),
            corner([0.0, 0.0]),
        ],
        segments: vec![
            curved,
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
        ],
        regions: vec![Region {
            loops,
            ..Region::default()
        }],
        ..Network::default()
    };
    let filled = |s: &Shape| {
        outline(s, 100.0, 100.0)
            .parts
            .iter()
            .filter(|p| p.fill != PartFill::None && p.path.segments().next().is_some())
            .count()
    };
    for loops in [vec![Vec::new()], vec![vec![0, 3]]] {
        let mut written = shape_of(Geometry::Network(Arc::new(triangle(loops.clone()))));
        written.fills = vec![solid(RED, 0.0)];
        let written = written.sanitized();
        let same = ShapeEdit::Network(NetworkEdit::Move {
            to: vec![(0, [0.0, 100.0])],
        });
        let edited = apply(&written, 100.0, 100.0, &same).expect("vertex 0 is there");
        assert_eq!(
            edited.shape, written,
            "{loops:?}: a point moved where it was"
        );
        assert_eq!(filled(&written), 1, "{loops:?}: the closed chain fills");
    }
}
