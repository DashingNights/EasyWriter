//! The generators and the presets they are the same figure as, a preset's parts, and the ellipse's sweep.

use kurbo::{PathEl, Point, Rect, Shape as _};
use ew_doc::shape::{Geometry, STAR5_INNER, Sweep};
use ew_shape::{PartFill, as_generator, as_preset, bounds, outline};

use crate::figure::{SIZES, TOLERANCE, apart, outline_path, preset, shape_of};

/// The polygon presets and the side counts they are named for.
const POLYGONS: [(&str, u8); 8] = [
    ("triangle", 3),
    ("diamond", 4),
    ("pentagon", 5),
    ("hexagon", 6),
    ("heptagon", 7),
    ("octagon", 8),
    ("decagon", 10),
    ("dodecagon", 12),
];

/// The star presets, their point counts, and their default `adj` (the inner radius in 50000ths of the outer), as the
/// vendored definitions give them.
const STARS: [(&str, u8, i64); 10] = [
    ("star4", 4, 12_500),
    ("star5", 5, 19_098),
    ("star6", 6, 28_868),
    ("star7", 7, 34_601),
    ("star8", 8, 37_500),
    ("star10", 10, 42_533),
    ("star12", 12, 37_500),
    ("star16", 16, 37_500),
    ("star24", 24, 37_500),
    ("star32", 32, 37_500),
];

fn worst_gap(a: &Geometry, b: &Geometry) -> f64 {
    SIZES
        .iter()
        .map(|&(w, h)| {
            apart(
                &outline_path(&shape_of(a.clone()), w, h),
                &outline_path(&shape_of(b.clone()), w, h),
            )
        })
        .fold(0.0, f64::max)
}

#[test]
fn a_polygon_and_a_star_sit_on_the_ellipse_inscribed_in_their_box() {
    // Figma's triangle keeps its box as points are added and leaves room below: its points are the top centre and 120
    // degrees round each way, so its base is at three quarters of the height and half of cos 30 degrees either side.
    let half_base = 3f64.sqrt() / 4.0;
    for (w, h) in SIZES {
        let (w64, h64) = (f64::from(w), f64::from(h));
        let b = bounds(&outline(&shape_of(Geometry::Polygon { sides: 3 }), w, h));
        let want = Rect::new(
            (0.5 - half_base) * w64,
            0.0,
            (0.5 + half_base) * w64,
            0.75 * h64,
        );
        assert!(within(b, want, 1e-4), "a triangle at {w} x {h}: {b:?}");
        let box_ = Rect::new(0.0, 0.0, w64, h64);
        for count in 3..=60 {
            for g in [
                Geometry::Polygon { sides: count },
                Geometry::Star {
                    points: count,
                    inner: STAR5_INNER,
                },
            ] {
                let b = bounds(&outline(&shape_of(g.clone()), w, h));
                assert!(
                    b.y0.abs() < 1e-9 && within(b.union(box_), box_, 1e-9),
                    "{g:?} at {w} x {h} starts at the top and stays in its box: {b:?}"
                );
            }
        }
    }
    let gap = worst_gap(
        &Geometry::Polygon { sides: 4 },
        &preset("diamond", &[]).geometry,
    );
    assert!(gap < 1e-3, "four sides reach every side, as diamond: {gap}");
}

#[test]
fn the_preset_and_generator_table_holds_every_preset_that_is_a_generator() {
    let candidates = POLYGONS
        .iter()
        .map(|&(name, sides)| (name, Geometry::Polygon { sides }))
        .chain(STARS.iter().map(|&(name, points, adj)| {
            (
                name,
                Geometry::Star {
                    points,
                    inner: adj as f32 / 50_000.0,
                },
            )
        }));
    let mut wrong: Vec<String> = Vec::new();
    for (name, generator) in candidates {
        let p = preset(name, &[]).geometry;
        let gap = worst_gap(&p, &generator);
        println!("{name}: {gap:.5} points from {generator:?}");
        match as_generator(&p) {
            Some(g) => {
                let gap = worst_gap(&p, &g);
                let Geometry::Preset(back) = &p else {
                    unreachable!()
                };
                if gap > TOLERANCE || as_preset(&g).as_ref() != Some(back) {
                    wrong.push(format!(
                        "{name}'s row lies {gap} points from it or does not go back"
                    ));
                }
            }
            None if gap <= TOLERANCE => wrong.push(format!(
                "{name} is the figure of {generator:?} but has no row"
            )),
            None => {}
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let rows: Vec<&(&str, u8, i64)> = STARS
        .iter()
        .filter(|(name, ..)| as_generator(&preset(name, &[]).geometry).is_some())
        .collect();
    assert!(!rows.is_empty(), "some star presets are generators");
    for &&(name, points, _) in &rows {
        let star = preset(name, &[("adj", 30_000)]).geometry;
        let g = as_generator(&star).expect("a star at another adj");
        assert_eq!(
            g,
            Geometry::Star { points, inner: 0.6 },
            "{name} at adj 30000"
        );
        assert!(
            worst_gap(&star, &g) <= TOLERANCE,
            "{name} at adj 30000 is its row's star"
        );
        let Geometry::Preset(back) = &star else {
            unreachable!()
        };
        assert_eq!(
            as_preset(&g).as_ref(),
            Some(back),
            "{name}'s inner radius goes back as its adj"
        );
    }
    assert_eq!(
        as_generator(&preset("triangle", &[("adj", 30_000)]).geometry),
        None,
        "a triangle with its apex moved has no generator"
    );
}

fn subpaths(path: &kurbo::BezPath) -> usize {
    path.elements()
        .iter()
        .filter(|e| matches!(e, PathEl::MoveTo(_)))
        .count()
}

#[test]
fn a_donut_is_one_part_of_two_subpaths() {
    let o = outline(&preset("donut", &[]), 100.0, 100.0);
    assert_eq!(o.parts.len(), 1, "one definition path");
    assert_eq!(subpaths(&o.parts[0].path), 2, "the rim and the hole");
    assert_eq!(
        o.parts[0].path.winding(Point::new(50.0, 50.0)),
        0,
        "the hole is not filled"
    );
    assert_ne!(
        o.parts[0].path.winding(Point::new(5.0, 50.0)),
        0,
        "the rim is"
    );
}

fn within(a: Rect, b: Rect, tolerance: f64) -> bool {
    [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1]
        .iter()
        .all(|d| d.abs() < tolerance)
}

fn near(a: Rect, b: Rect) -> bool {
    within(a, b, 1e-6)
}

fn sweep(start: f32, sweep: f32, inner: f32) -> Geometry {
    Geometry::Ellipse(Sweep {
        start,
        sweep,
        inner,
    })
}

#[test]
fn an_ellipse_sweeps_clockwise_from_the_right() {
    let quarter = outline(&shape_of(sweep(0.0, 90.0, 0.0)), 100.0, 100.0);
    let b = bounds(&quarter);
    assert!(
        near(b, Rect::new(50.0, 50.0, 100.0, 100.0)),
        "right to bottom: {b:?}"
    );
    let back = outline(&shape_of(sweep(0.0, -90.0, 0.0)), 100.0, 100.0);
    let b = bounds(&back);
    assert!(
        near(b, Rect::new(50.0, 0.0, 100.0, 50.0)),
        "right to top: {b:?}"
    );
    let ring = outline(&shape_of(sweep(0.0, 360.0, 0.5)), 100.0, 100.0);
    assert_eq!(subpaths(&ring.parts[0].path), 2, "a whole ring's two edges");
    assert_eq!(
        ring.parts[0].path.winding(Point::new(50.0, 50.0)),
        0,
        "the ring's hole"
    );
    assert_ne!(
        ring.parts[0].path.winding(Point::new(10.0, 50.0)),
        0,
        "the ring"
    );
    let segment = outline(&shape_of(sweep(0.0, 90.0, 0.5)), 100.0, 100.0);
    assert_eq!(
        segment.parts[0].path.winding(Point::new(55.0, 55.0)),
        0,
        "inside the ring segment's hole"
    );
    assert_ne!(
        segment.parts[0].path.winding(Point::new(80.0, 80.0)),
        0,
        "on the ring segment"
    );
    assert!(
        matches!(segment.parts[0].fill, PartFill::Shape),
        "filled with the shape's fills"
    );
}
