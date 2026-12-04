//! An `arcTo` in a path with its own size, read in that path's space and stretched to the shape.

use std::f64::consts::{FRAC_PI_2, PI};

use kurbo::{Arc, BezPath, PathSeg, Shape as _, Vec2};
use ew_shape::outline;

use crate::figure::{TOLERANCE, apart, outline_path, preset};

#[test]
fn a_cloud_on_a_wide_box_spans_its_box_as_word_draws_it() {
    // Word's PDF of a cloud on a 193.6 by 116.2 pt box spans 193.9 by 116.3 pt and closes.
    let (w, h) = (193.6, 116.2);
    let o = outline(&preset("cloud", &[]), w, h);
    let body = &o.parts[0].path;
    let b = body.bounding_box();
    let slack = 0.5;
    assert!(
        b.x0.abs() < slack
            && b.y0.abs() < slack
            && (b.x1 - f64::from(w)).abs() < slack
            && (b.y1 - f64::from(h)).abs() < slack,
        "the cloud spans {b:?}"
    );
    // The cloud is arcs only, so a straight segment is the gap its close spans.
    let gap = body
        .segments()
        .filter_map(|s| match s {
            PathSeg::Line(l) => Some(l.length()),
            _ => None,
        })
        .fold(0.0, f64::max);
    assert!(gap < slack, "the cloud closes over {gap} pt");
}

#[test]
fn a_terminator_on_a_wide_box_has_half_ellipse_ends() {
    let (w, h) = (200.0_f64, 50.0_f64);
    let r = Vec2::new(w * 3475.0 / 21600.0, h / 2.0);
    let mut want = BezPath::new();
    want.move_to((r.x, 0.0));
    want.line_to((w - r.x, 0.0));
    let right = Arc::new((w - r.x, r.y), r, -FRAC_PI_2, PI, 0.0);
    want.extend(right.append_iter(0.01));
    want.line_to((r.x, h));
    let left = Arc::new((r.x, r.y), r, FRAC_PI_2, PI, 0.0);
    want.extend(left.append_iter(0.01));
    want.close_path();
    let got = outline_path(&preset("flowChartTerminator", &[]), w as f32, h as f32);
    let d = apart(&got, &want);
    assert!(d < TOLERANCE, "the terminator lies {d} pt from its figure");
}
