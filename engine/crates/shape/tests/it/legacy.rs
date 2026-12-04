//! `legacy_freeform` gives what ew-docx's `preset_freeform` gave before the engine moved.

use ew_doc::freeform::Freeform;
use ew_shape::legacy_freeform;

/// One line a case: `name [adj=v,...] WxH paths=N points=M`, then each path as ` | c` (closed) or ` | o` and its points.
const GOLDEN: &str = include_str!("../golden/legacy_freeform.txt");

fn line(name: &str, adj: &str, w: f32, h: f32, f: Option<&Freeform>) -> String {
    let paths = f.map_or(0, |f| f.paths.len());
    let points: usize = f.map_or(0, |f| f.paths.iter().map(|p| p.pts.len()).sum());
    let mut out = format!("{name} [{adj}] {w}x{h} paths={paths} points={points}");
    for p in f.iter().flat_map(|f| &f.paths) {
        out.push_str(if p.closed { " | c" } else { " | o" });
        for [x, y] in &p.pts {
            out.push_str(&format!(" {x},{y}"));
        }
    }
    out
}

/// Whether two lines name the same points: to the bit on Windows, where the golden was recorded, and within 1e-6
/// points elsewhere, where the C library's sin, cos and atan2 differ in their last bits near zero.
fn same(want: &str, got: &str) -> bool {
    if cfg!(windows) || want == got {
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
fn every_preset_flattens_as_super_docx_flattened_it() {
    let mut cases = 0;
    for want in GOLDEN.lines() {
        let mut words = want.split(' ');
        let (Some(name), Some(adj), Some(size)) = (words.next(), words.next(), words.next()) else {
            panic!("a golden line: {want}");
        };
        let adj_text = adj.trim_start_matches('[').trim_end_matches(']');
        let adjust: Vec<(String, i64)> = adj_text
            .split(',')
            .filter(|a| !a.is_empty())
            .map(|a| {
                let (n, v) = a.split_once('=').expect("name=value");
                (n.to_string(), v.parse().expect("a whole adjust value"))
            })
            .collect();
        let (w, h) = size.split_once('x').expect("WxH");
        let (w, h): (f32, f32) = (w.parse().expect("a width"), h.parse().expect("a height"));
        let got = line(
            name,
            adj_text,
            w,
            h,
            legacy_freeform(name, &adjust, w, h).as_ref(),
        );
        assert!(
            same(want, &got),
            "{name} [{adj_text}] at {w} x {h} differs:\nwant {want}\ngot  {got}"
        );
        cases += 1;
    }
    assert_eq!(
        cases,
        187 * 3 + 15,
        "every preset at three sizes and the docx preset tests' cases"
    );
}

fn bounds(f: &Freeform) -> [f32; 4] {
    let pts = f.paths.iter().flat_map(|p| p.pts.iter());
    pts.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, [x, y]| {
        [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)]
    })
}

#[test]
fn presets_draw_from_their_definitions() {
    // An octagon at the default adjust (29289 of the shorter side) cuts its corners: its top edge starts that far in.
    let oct = legacy_freeform("octagon", &[], 100.0, 50.0).expect("octagon");
    let top: Vec<f32> = oct.paths[0]
        .pts
        .iter()
        .filter(|p| p[1].abs() < 0.01)
        .map(|p| p[0])
        .collect();
    assert!(
        top.iter().any(|x| (x - 50.0 * 0.29289).abs() < 0.05),
        "{top:?}"
    );
    assert!(oct.paths[0].closed, "an octagon closes");
    // The whole frame is used, and nothing leaves it.
    let b = bounds(&oct);
    assert!(
        b[0].abs() < 0.01
            && b[1].abs() < 0.01
            && (b[2] - 100.0).abs() < 0.01
            && (b[3] - 50.0).abs() < 0.01,
        "{b:?}"
    );
    // A plaque's corners are arcs cut inwards.
    let plaque = legacy_freeform("plaque", &[], 60.0, 40.0).expect("plaque");
    assert!(
        plaque.paths[0].pts.len() > 8,
        "a plaque's corners are flattened arcs"
    );
    // Adjust values come from the shape: a snipped corner of 50 % meets the middle of the top edge.
    let snip =
        legacy_freeform("snip1Rect", &[("adj".into(), 50_000)], 40.0, 40.0).expect("snip1Rect");
    assert!(
        snip.paths[0]
            .pts
            .iter()
            .any(|p| (p[0] - 20.0).abs() < 0.01 && p[1].abs() < 0.01),
        "{:?}",
        snip.paths[0].pts
    );
    // A can has its faces as separate paths.
    assert!(
        legacy_freeform("can", &[], 40.0, 60.0).is_some_and(|f| f.paths.len() >= 2),
        "a can's faces are paths of their own"
    );
    assert!(
        legacy_freeform("noSuchShape", &[], 10.0, 10.0).is_none(),
        "an unknown name has no outline"
    );
}
