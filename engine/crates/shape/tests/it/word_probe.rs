//! The Word probe's shapes and Super's outline of each, for scripts/word-ref/shapes.py: it writes each shape into a .docx
//! from this list, has Word draw it to a PDF, and compares Word's paths with the outline printed here.
//!   cargo test -p ew-shape --test it word_probe:: -- --ignored --nocapture

use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl};
use ew_doc::freeform::FreePath;
use ew_doc::shape::{Geometry, Lines};
use ew_shape::{legacy_freeform, outline};

use crate::figure::{preset, shape_of};

/// Where every probe shape sits on its own page, from the page's top left, in points.
const AT: (f64, f64) = (72.0, 72.0);

/// The 25 presets with a filled path of several subpaths.
const HOLES: [&str; 25] = [
    "actionButtonBackPrevious",
    "actionButtonBeginning",
    "actionButtonDocument",
    "actionButtonEnd",
    "actionButtonForwardNext",
    "actionButtonHelp",
    "actionButtonHome",
    "actionButtonInformation",
    "actionButtonMovie",
    "actionButtonReturn",
    "actionButtonSound",
    "donut",
    "flowChartMultidocument",
    "frame",
    "funnel",
    "horizontalScroll",
    "mathDivide",
    "mathEqual",
    "noSmoking",
    "ribbon",
    "ribbon2",
    "smileyFace",
    "stripedRightArrow",
    "sun",
    "verticalScroll",
];

/// The open zigzag of the custom geometry probe, in its 200 by 100 point own space.
const ZIGZAG: [[f32; 2]; 5] = [
    [0.0, 100.0],
    [50.0, 0.0],
    [100.0, 100.0],
    [150.0, 0.0],
    [200.0, 100.0],
];

/// One probe shape: how the .docx writes it and the size its outline is made at.
struct Probe {
    name: String,
    /// `prst`, or "custom" for the zigzag.
    preset: String,
    adjust: Vec<(String, i64)>,
    /// The drawn rectangle's size: the shape's `a:ext`, or for the grouped shape the group's.
    drawn: (f32, f32),
    /// The shape's own size: its `a:ext`, or for the grouped shape its `a:ext` in the child space.
    own: (f32, f32),
    filled: bool,
    line_width: f32,
    line_alpha: f32,
    dash: bool,
    head: bool,
    tail: bool,
    connector: bool,
    grouped: bool,
    /// The size a document read the preset at, when Super's side resizes it afterwards.
    read_at: Option<(f32, f32)>,
}

fn probe(name: &str, preset: &str, drawn: (f32, f32)) -> Probe {
    Probe {
        name: name.to_string(),
        preset: preset.to_string(),
        adjust: Vec::new(),
        drawn,
        own: drawn,
        filled: true,
        line_width: 1.0,
        line_alpha: 1.0,
        dash: false,
        head: false,
        tail: false,
        connector: false,
        grouped: false,
        read_at: None,
    }
}

fn probes() -> Vec<Probe> {
    let mut out: Vec<Probe> = HOLES
        .iter()
        .map(|name| probe(&format!("holes {name}"), name, (200.0, 160.0)))
        .collect();
    out.push(probe("figure star5", "star5", (200.0, 200.0)));
    out.push(probe("figure heart", "heart", (200.0, 200.0)));
    out.push(probe("figure rightArrow", "rightArrow", (300.0, 150.0)));
    out.push(probe(
        "figure upArrow thicker than long",
        "upArrow",
        (240.0, 120.0),
    ));
    out.push(probe("figure roundRect", "roundRect", (300.0, 300.0)));
    out.push(Probe {
        filled: false,
        connector: true,
        ..probe(
            "figure curvedConnector3",
            "curvedConnector3",
            (300.0, 150.0),
        )
    });
    out.push(Probe {
        filled: false,
        line_width: 6.0,
        dash: true,
        ..probe("custom open dashed 6pt", "custom", (200.0, 100.0))
    });
    out.push(Probe {
        filled: false,
        line_width: 2.0,
        tail: true,
        ..probe("arc tail", "arc", (200.0, 200.0))
    });
    out.push(Probe {
        filled: false,
        line_width: 2.0,
        head: true,
        tail: true,
        ..probe("arc both", "arc", (200.0, 200.0))
    });
    out.push(Probe {
        line_width: 6.0,
        line_alpha: 0.5,
        ..probe("octagon line alpha", "octagon", (200.0, 200.0))
    });
    out.push(Probe {
        adjust: vec![("adj1".into(), 50_000), ("adj2".into(), 50_000)],
        read_at: Some((100.0, 100.0)),
        ..probe("rightArrow resized", "rightArrow", (300.0, 80.0))
    });
    out.push(Probe {
        own: (100.0, 100.0),
        grouped: true,
        ..probe("snip1Rect grouped", "snip1Rect", (200.0, 100.0))
    });
    out.push(Probe {
        filled: false,
        line_width: 2.0,
        head: true,
        tail: true,
        ..probe("flowChartOr heads", "flowChartOr", (200.0, 200.0))
    });
    out
}

/// `path` flattened to within 0.01 point, as subpaths of points with whether each is closed.
fn flat(path: &BezPath) -> Vec<(Vec<[f64; 2]>, bool)> {
    let mut out: Vec<(Vec<[f64; 2]>, bool)> = Vec::new();
    kurbo::flatten(path.iter(), 0.01, |el| match el {
        PathEl::MoveTo(p) => out.push((vec![[p.x, p.y]], false)),
        PathEl::LineTo(p) => {
            if let Some((pts, _)) = out.last_mut() {
                pts.push([p.x, p.y]);
            }
        }
        PathEl::ClosePath => {
            if let Some((_, closed)) = out.last_mut() {
                *closed = true;
            }
        }
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    out
}

fn subpaths_json(path: &BezPath) -> serde_json::Value {
    let subs: Vec<serde_json::Value> = flat(path)
        .into_iter()
        .map(|(pts, closed)| serde_json::json!({"closed": closed, "pts": pts}))
        .collect();
    serde_json::Value::Array(subs)
}

fn printed(p: &Probe) -> serde_json::Value {
    let shape = if p.preset == "custom" {
        shape_of(Geometry::Lines(Arc::new(Lines {
            size: [p.own.0, p.own.1],
            paths: vec![FreePath {
                pts: ZIGZAG.to_vec(),
                closed: false,
            }],
            ink: None,
        })))
    } else {
        let adjust: Vec<(&str, i64)> = p.adjust.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        preset(&p.preset, &adjust)
    };
    let to_page = Affine::translate(AT)
        * Affine::scale_non_uniform(
            f64::from(p.drawn.0 / p.own.0),
            f64::from(p.drawn.1 / p.own.1),
        );
    let o = outline(&shape, p.own.0, p.own.1);
    let parts: Vec<serde_json::Value> = o
        .parts
        .iter()
        .map(|part| {
            serde_json::json!({
                "filled": !matches!(part.fill, ew_shape::PartFill::None),
                "stroked": part.stroked,
                "even_odd": part.rule == ew_doc::shape::FillRule::EvenOdd,
                "subpaths": subpaths_json(&(to_page * part.path.clone())),
            })
        })
        .collect();
    let ends: Vec<serde_json::Value> = o
        .ends
        .iter()
        .map(|e| {
            let tip = to_page * kurbo::Point::new(f64::from(e.tip[0]), f64::from(e.tip[1]));
            serde_json::json!({"start": e.start, "tip": [tip.x, tip.y]})
        })
        .collect();
    // A document's own outline of a preset drawn from its definition: 8 steps a curve, made at the size it was read at.
    let today = (p.preset != "custom").then(|| {
        let (rw, rh) = p.read_at.unwrap_or(p.own);
        legacy_freeform(&p.preset, &p.adjust, rw, rh).map(|f| {
            let to = Affine::translate(AT)
                * Affine::scale_non_uniform(f64::from(p.drawn.0 / f.w), f64::from(p.drawn.1 / f.h));
            let subs: Vec<serde_json::Value> = f
                .paths
                .iter()
                .map(|fp| {
                    let pts: Vec<[f64; 2]> = fp
                        .pts
                        .iter()
                        .map(|[x, y]| {
                            let q = to * kurbo::Point::new(f64::from(*x), f64::from(*y));
                            [q.x, q.y]
                        })
                        .collect();
                    serde_json::json!({"closed": fp.closed, "pts": pts})
                })
                .collect();
            subs
        })
    });
    serde_json::json!({
        "name": p.name,
        "preset": p.preset,
        "adjust": p.adjust,
        "at": [AT.0, AT.1],
        "drawn": [p.drawn.0, p.drawn.1],
        "own": [p.own.0, p.own.1],
        "filled": p.filled,
        "line_width": p.line_width,
        "line_alpha": p.line_alpha,
        "dash": p.dash,
        "head": p.head,
        "tail": p.tail,
        "connector": p.connector,
        "grouped": p.grouped,
        "zigzag": ZIGZAG,
        "parts": parts,
        "ends": ends,
        "legacy": today,
    })
}

/// Whether the filled parts of `name`'s outline at 200 by 160 paint the shape's centre, each under its own rule.
fn centre_painted(name: &str) -> bool {
    use kurbo::Shape as _;
    let centre = kurbo::Point::new(100.0, 80.0);
    outline(&preset(name, &[]), 200.0, 160.0)
        .parts
        .iter()
        .filter(|p| p.fill == ew_shape::PartFill::Shape && p.path.elements().len() > 1)
        .take(1)
        .any(|p| {
            let n = p.path.winding(centre);
            match p.rule {
                ew_doc::shape::FillRule::NonZero => n != 0,
                ew_doc::shape::FillRule::EvenOdd => n % 2 != 0,
            }
        })
}

#[test]
fn an_inner_subpath_cuts_a_hole_in_the_face_as_word_fills_it() {
    // Word's PDF of these presets fills the face even-odd, so the icon's subpath, which winds the way the face does,
    // leaves the face unpainted under the icon; the donut's inner subpath winds the other way and is a hole either way.
    for name in ["actionButtonBackPrevious", "actionButtonDocument", "donut"] {
        assert!(
            !centre_painted(name),
            "{name}'s face is painted at its centre"
        );
    }
}

#[test]
#[ignore = "prints the Word probe's shapes"]
fn print_the_word_probe() {
    for p in probes() {
        println!("PROBE {}", printed(&p));
    }
}
