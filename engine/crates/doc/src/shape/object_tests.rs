//! A document's shape object in the stored form: every old form reads into the one shape model and saves as `shape` with no
//! old key, and the object keeps an opacity of its own. The expected shapes are the rows of the design's `from_legacy` table
//! (docs/plans/shapes/design.md, "Types"), written out as their stored form.

use serde_json::{Value, json};

use crate::para::InlineObject;

/// The keys only the old forms wrote: the object's look fields, and the look keys of its `extra`.
const OLD_KEYS: [&str; 6] = [
    "kind",
    "fill",
    "stroke",
    "stroke_width",
    "freeform",
    "effects",
];
const OLD_EXTRA_KEYS: [&str; 8] = [
    "arrowStart",
    "arrowEnd",
    "corner",
    "dash",
    "cap",
    "outlineFill",
    "preset",
    "editPaths",
];

fn read(v: &Value) -> InlineObject {
    serde_json::from_value(v.clone()).expect("the object reads")
}

fn saved(o: &InlineObject) -> Value {
    serde_json::to_value(o).expect("the object saves")
}

/// A shape object in the old form: 100 by 50, filled red, outlined blue 2 pt wide, with `more` keys over those.
fn old(kind: &str, more: Value) -> Value {
    let mut o = json!({"type": "shape", "kind": kind, "w": 100.0, "h": 50.0, "fill": [255, 0, 0], "stroke": [0, 0, 255],
        "stroke_width": 2.0, "float": {"wrap": "inline"}, "story": null});
    for (k, v) in more.as_object().expect("keys") {
        o[k] = v.clone();
    }
    o
}

/// `v` read and saved: the save holds `shape` and no old key, and reads back as the same object. The saved object.
fn moved(v: &Value) -> Value {
    let o = read(v);
    let s = saved(&o);
    for k in OLD_KEYS {
        assert!(s.get(k).is_none(), "`{k}` is still saved: {s}");
    }
    for k in OLD_EXTRA_KEYS {
        assert!(
            s.get("extra").and_then(|e| e.get(k)).is_none(),
            "`extra.{k}` is still saved: {s}"
        );
    }
    assert!(s.get("shape").is_some(), "no `shape` saved: {s}");
    assert_eq!(read(&s), o, "the save reads back as the same object");
    s
}

fn geometry(v: &Value) -> Value {
    moved(v)["shape"]["geometry"].clone()
}

fn preset(name: &str, adjust: Value) -> Value {
    json!({"type": "preset", "name": name, "adjust": adjust})
}

#[test]
fn each_old_geometry_reads_as_its_row_of_the_table() {
    let whole = json!({"type": "ellipse", "start": 0.0, "sweep": 360.0, "inner": 0.0});
    let stale = json!({"w": 100.0, "h": 50.0, "paths": [{"pts": [[0, 0], [100, 0], [50, 50]], "closed": true}], "alpha": 1.0});
    let rows = [
        // `extra.preset` gives that preset, its stored outline dropped; `rect` and `ellipse` with no adjust values are the
        // generators.
        (
            old(
                "rectangle",
                json!({"freeform": stale, "extra": {"preset": ["hexagon", [["adj", 30000]]]}}),
            ),
            preset("hexagon", json!([["adj", 30000]])),
        ),
        (
            old("rectangle", json!({"extra": {"preset": ["rect", []]}})),
            json!({"type": "rect"}),
        ),
        (
            old("ellipse", json!({"extra": {"preset": ["ellipse", []]}})),
            whole.clone(),
        ),
        (old("rectangle", json!({})), json!({"type": "rect"})),
        (old("textBox", json!({})), json!({"type": "rect"})),
        // A rounded rectangle is `roundRect` with its own corner as `adj`.
        (
            old("roundedRectangle", json!({"extra": {"corner": 20000}})),
            preset("roundRect", json!([["adj", 20000]])),
        ),
        (
            old("roundedRectangle", json!({})),
            preset("roundRect", json!([])),
        ),
        (old("ellipse", json!({})), whole),
        // Every other kind is the preset the docx writer writes for it.
        (old("triangle", json!({})), preset("triangle", json!([]))),
        (old("star", json!({})), preset("star5", json!([]))),
        (old("arrow", json!({})), preset("rightArrow", json!([]))),
        (old("line", json!({})), preset("line", json!([]))),
        (
            old("straightConnector", json!({})),
            preset("straightConnector1", json!([])),
        ),
        // A freeform with no paths draws its frame.
        (old("freeform", json!({})), json!({"type": "rect"})),
    ];
    for (old, want) in rows {
        assert_eq!(geometry(&old), want, "{old}");
    }
}

#[test]
fn a_text_box_keeps_its_flag_beside_the_shape() {
    let s = moved(&old("textBox", json!({"story": 7})));
    assert_eq!(s["extra"]["textBox"], json!(true), "{s}");
    assert_eq!(s["story"], json!(7));
    assert!(
        moved(&old("rectangle", json!({}))).get("extra").is_none(),
        "a shape that is no text box keeps no flag"
    );
}

#[test]
fn a_freeforms_paths_read_as_points_kept_whole() {
    let paths = json!([{"pts": [[0.0, 0.0], [40.0, 10.0], [80.0, 0.0]], "closed": false},
        {"pts": [[0.0, 20.0], [80.0, 20.0], [40.0, 30.0]], "closed": true}]);
    let s = moved(&old(
        "freeform",
        json!({"freeform": {"w": 80.0, "h": 30.0, "paths": paths, "alpha": 1.0}}),
    ));
    assert_eq!(
        s["shape"]["geometry"],
        json!({"type": "lines", "size": [80.0, 30.0], "paths": paths, "ink": null}),
    );
}

#[test]
fn edit_points_paths_with_a_curve_read_as_a_network() {
    // A closed path of three nodes whose first side is a curve, as Edit Points left it: the freeform holds the curve
    // flattened into 16 steps (EditPath::flatten), which the network's curve is.
    let at = |t: f64| {
        let u = 1.0 - t;
        // From (0, 100) through the handle (0, 0) and (100, 0) itself to (100, 0).
        let x = 3.0 * u * t * t * 100.0 + t * t * t * 100.0;
        let y = u * u * u * 100.0;
        json!([x as f32, y as f32])
    };
    let mut pts = vec![json!([0.0, 100.0])];
    pts.extend((1..=16).map(|k| at(f64::from(k) / 16.0)));
    pts.push(json!([100.0, 100.0]));
    let edit = json!([{"closed": true, "nodes": [{"at": [0.0, 100.0], "cOut": [0.0, 0.0], "kind": "smooth"},
        {"at": [100.0, 0.0], "kind": "corner"}, {"at": [100.0, 100.0], "kind": "corner"}]}]);
    let s = moved(&old(
        "freeform",
        json!({"freeform": {"w": 100.0, "h": 100.0, "paths": [{"pts": pts, "closed": true}], "alpha": 1.0},
            "extra": {"editPaths": edit}}),
    ));
    let g = &s["shape"]["geometry"];
    assert_eq!(g["type"], json!("network"), "{g}");
    assert_eq!(
        g["segments"][0],
        json!({"a": 0, "b": 1, "ta": [0.0, -100.0], "tb": [0.0, 0.0], "bare": false}),
        "the curve's handle is its first segment's tangent"
    );
    assert_eq!(g["vertices"][0]["kind"], json!("smooth"));
}

#[test]
fn the_fill_and_outline_read_as_one_paint_each() {
    let s = moved(&old(
        "rectangle",
        json!({"extra": {"dash": "dash", "cap": "round", "arrowStart": true, "arrowEnd": true}}),
    ));
    let shape = &s["shape"];
    assert_eq!(
        shape["fills"],
        json!([{"paint": [255, 0, 0], "blend": "normal", "hidden": false}])
    );
    assert_eq!(
        shape["stroke"],
        json!({"paints": [{"paint": [0, 0, 255], "blend": "normal", "hidden": false}], "width": 2.0,
            "position": "center", "join": "round", "miter": 4.0, "cap": "round", "dash": "dash", "start": "arrow",
            "end": "arrow"})
    );
    // No fill and no outline: empty lists.
    let s = moved(&old("rectangle", json!({"fill": null, "stroke": null})));
    assert_eq!(
        (&s["shape"]["fills"], &s["shape"]["stroke"]["paints"]),
        (&json!([]), &json!([]))
    );
}

#[test]
fn an_outline_gradient_is_the_paint_while_its_main_colour_is_the_outline() {
    let gradient = json!({"type": "gradient", "stops": [{"pos": 0.0, "color": [255, 0, 0], "transparency": 0.0},
        {"pos": 50.0, "color": [0, 0, 255], "transparency": 0.0}, {"pos": 100.0, "color": [0, 128, 0], "transparency": 0.0}],
        "kind": {"type": "linear", "angle": 0.0, "scaled": false}, "rotWithShape": false});
    let kept = moved(&old(
        "rectangle",
        json!({"extra": {"outlineFill": gradient}}),
    ));
    assert_eq!(
        kept["shape"]["stroke"]["paints"][0]["paint"], gradient,
        "the gradient's middle stop is the outline's colour"
    );
    let stale = moved(&old(
        "rectangle",
        json!({"stroke": [9, 9, 9], "extra": {"outlineFill": gradient}}),
    ));
    assert_eq!(
        stale["shape"]["stroke"]["paints"],
        json!([{"paint": [9, 9, 9], "blend": "normal", "hidden": false}]),
        "a recoloured outline drops the stale gradient"
    );
}

#[test]
fn a_highlighter_stroke_reads_half_transparent_with_round_ends() {
    let s = moved(&old(
        "freeform",
        json!({"fill": null, "stroke": [255, 255, 0], "stroke_width": 12.0,
            "freeform": {"w": 100.0, "h": 20.0, "paths": [{"pts": [[0.0, 10.0], [100.0, 10.0]], "closed": false}],
                "alpha": 0.5, "ink": "highlighter", "order": 4},
            "extra": {"dash": "dash"}}),
    ));
    let shape = &s["shape"];
    assert_eq!(
        shape["geometry"]["ink"],
        json!({"tool": "highlighter", "order": 4})
    );
    assert_eq!(
        shape["stroke"]["paints"][0]["paint"],
        json!({"type": "solid", "color": [255, 255, 0], "transparency": 50.0})
    );
    assert_eq!(
        (&shape["stroke"]["cap"], &shape["stroke"]["dash"]),
        (&json!("round"), &json!("solid")),
        "ink is drawn solid with round ends"
    );
}

#[test]
fn a_shape_beside_the_old_keys_is_the_one_read() {
    let o = read(
        &json!({"type": "shape", "kind": "ellipse", "fill": [1, 2, 3], "w": 10.0, "h": 10.0,
        "shape": {"geometry": {"type": "rect"}}, "extra": {"corner": 30000, "id": 4}}),
    );
    let s = saved(&o);
    assert_eq!(s["shape"]["geometry"], json!({"type": "rect"}));
    assert_eq!(s["shape"]["fills"], json!([]));
    assert_eq!(
        s["extra"],
        json!({"id": 4}),
        "the old keys beside it are ignored"
    );
}

#[test]
fn an_objects_opacity_is_its_own_and_held_to_zero_to_one() {
    let new = |opacity: Value| json!({"type": "shape", "w": 10.0, "h": 10.0, "opacity": opacity, "shape": {"geometry": {"type": "rect"}}});
    let half = read(&new(json!(0.5)));
    let s = saved(&half);
    assert_eq!(s["opacity"], json!(0.5));
    assert_eq!(read(&s), half, "it reads back");
    assert!(
        saved(&read(&new(json!(1.0)))).get("opacity").is_none(),
        "opaque writes none"
    );
    let opacity = |v: Value| saved(&read(&new(v))).get("opacity").cloned();
    assert_eq!(opacity(json!(3.0)), None, "above 1 reads 1");
    assert_eq!(opacity(json!(-2.0)), Some(json!(0.0)), "below 0 reads 0");
    assert_eq!(
        opacity(Value::Null),
        None,
        "no number (a NaN saved as JSON) reads 1"
    );
    assert!(
        saved(&read(&old("rectangle", json!({}))))
            .get("opacity")
            .is_none(),
        "an old object is opaque"
    );
}

#[test]
fn a_shapes_pictures_in_any_paint_are_renamed() {
    let picture = |key: &str| json!({"type": "picture", "media": key});
    let mut o = read(&json!({"type": "shape", "w": 10.0, "h": 10.0, "shape": {
        "fills": [{"paint": picture("under")}, {"paint": [1, 2, 3]}],
        "stroke": {"paints": [{"paint": picture("line")}], "width": 1.0}}}));
    o.rename_media(&mut |k| format!("{k}2"));
    let s = saved(&o);
    assert_eq!(
        (
            &s["shape"]["fills"][0]["paint"]["media"],
            &s["shape"]["stroke"]["paints"][0]["paint"]["media"]
        ),
        (&json!("under2"), &json!("line2")),
        "{s}"
    );
}
