//! The look commands, Edit Points, `shape.edit` and `shape.opacity` on a document's shapes through the one pool of shape
//! edits (docs/plans/shapes/design.md, "One pool of edits" and "Point editing in every editor"), and ink from a file left
//! alone (SH-05r, P-040r).

use std::io::Read;

use ew_doc::para::InlineObject;
use ew_doc::{CharProps, Document, Path, Pos, StoryRef};
use serde_json::{Value, json};

use crate::{CmdError, Session};

const INK: &str = "Ink from a file can be shown or deleted, not changed.";

/// A shape object in the stored form's old keys, 100 by 50, with `more` over them.
fn shape(kind: &str, more: Value) -> Value {
    let mut o = json!({"type": "shape", "kind": kind, "w": 100.0, "h": 50.0, "fill": [255, 0, 0], "stroke": [0, 0, 255],
        "stroke_width": 1.0, "float": {"wrap": "inline"}, "story": null});
    for (k, v) in more.as_object().expect("keys") {
        o[k] = v.clone();
    }
    o
}

/// A floating shape at (`x`, `y`) on the page.
fn floating(kind: &str, x: f32, y: f32, more: Value) -> Value {
    let mut o = shape(kind, more);
    o["float"] = json!({"wrap": "inFrontOfText", "hRel": "page", "vRel": "page", "x": x, "y": y});
    o
}

/// A document of one paragraph holding `objects` in order.
fn document(objects: &[Value]) -> Document {
    let mut d = Document::from_text("Anchor.");
    for o in objects {
        let obj: InlineObject = serde_json::from_value(o.clone()).expect("a shape object");
        let end = d.para(StoryRef::Body, &Path::top(0)).map_or(0, |p| p.len());
        d.insert_object(&Pos::body(0, end), obj, &CharProps::default())
            .expect("it goes in");
    }
    d
}

/// Selects the objects at these Selection Pane indexes.
fn pick(s: &mut Session, indexes: &[u64]) {
    s.run("select.objects", &json!({"index": indexes[0]}))
        .expect("selects");
    for i in &indexes[1..] {
        s.run("select.addObject", &json!({"index": i}))
            .expect("adds to the selection");
    }
}

/// The objects in the Selection Pane's order, as stored.
fn stored(s: &Session) -> Vec<Value> {
    super::select::all_objects(s)
        .into_iter()
        .map(|(_, o)| serde_json::to_value(o).expect("saves"))
        .collect()
}

/// What `object.get` says of the selected shape.
fn info(s: &mut Session) -> Value {
    s.run("object.get", &json!({})).expect("object.get")["shape"].clone()
}

/// The points `shape.points` gives for the selected shape's first path.
fn points(s: &mut Session) -> Vec<[f32; 2]> {
    let got = s.run("shape.points", &json!({})).expect("shape.points");
    serde_json::from_value(got["paths"][0]["pts"].clone()).expect("points")
}

/// The document as a .docx's `word/document.xml`.
fn saved_xml(d: &Document) -> String {
    let bytes = ew_docx::write(d).expect("it saves");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .expect("the body part")
        .read_to_string(&mut xml)
        .expect("text");
    xml
}

/// A theme colour a document's `shape.edit` names is stored as its value under the document's own theme.
#[test]
fn a_shape_edit_on_a_board_or_a_document_stores_a_theme_colour_fixed() {
    let mut doc = document(&[shape("rectangle", json!({}))]);
    let accent = ew_doc::Rgb(0x12, 0x34, 0x56);
    doc.settings.theme_colors[4] = accent;
    let mut s = Session::new(doc);
    pick(&mut s, &[0]);
    s.run(
        "shape.edit",
        &json!({"fillColour": {"color": {"slot": "accent1"}, "transparency": null}}),
    )
    .unwrap();
    let stored = serde_json::to_string(&stored(&s)).expect("JSON");
    assert!(
        !stored.contains(r#""slot""#),
        "no reference is stored: {stored}"
    );
    assert!(
        stored.contains(&format!("[{},{},{}]", accent.0, accent.1, accent.2)),
        "the document's accent is stored as its value: {stored}"
    );
}

#[test]
fn shape_fill_keeps_a_solid_fills_transparency_and_a_gradient_gives_an_opaque_colour() {
    let gradient = json!({"type": "gradient", "stops": [{"pos": 0.0, "color": [255, 0, 0], "transparency": 0.0},
        {"pos": 100.0, "color": [0, 0, 255], "transparency": 40.0}], "kind": {"type": "linear", "angle": 0.0, "scaled": false}});
    let mut s = Session::new(document(&[
        shape(
            "rectangle",
            json!({"fill": {"type": "solid", "color": [255, 0, 0], "transparency": 30.0}}),
        ),
        shape("rectangle", json!({"fill": gradient})),
    ]));
    pick(&mut s, &[0]);
    s.run("shape.fill", &json!({"color": "00FF00"})).unwrap();
    assert_eq!(
        info(&mut s)["fill"],
        json!({"color": "00FF00", "transparency": 30.0})
    );
    pick(&mut s, &[1]);
    s.run("shape.fill", &json!({"color": "00FF00"})).unwrap();
    assert_eq!(
        info(&mut s)["fill"],
        json!({"color": "00FF00", "transparency": 0.0})
    );
}

#[test]
fn shape_outline_keeps_a_paths_half_transparent_outline() {
    // A path with no ink mark, drawn in the paint a highlighter draws with: its outline half transparent.
    let path = json!({"w": 100.0, "h": 50.0, "paths": [{"pts": [[0.0, 0.0], [100.0, 50.0]], "closed": false}], "alpha": 0.5});
    let mut s = Session::new(document(&[shape(
        "freeform",
        json!({"fill": null, "freeform": path}),
    )]));
    pick(&mut s, &[0]);
    s.run("shape.outline", &json!({"color": "00FF00"})).unwrap();
    let xml = saved_xml(&s.doc);
    assert!(
        xml.contains(r#"<a:srgbClr val="00FF00"><a:alpha val="50000"/>"#),
        "{xml}"
    );
}

#[test]
fn edit_points_on_a_preset_gives_its_points_and_one_undo_brings_the_preset_back() {
    let mut s = Session::new(Document::from_text("Text."));
    s.run(
        "insert.shape",
        &json!({"kind": "triangle", "width": 60, "height": 40}),
    )
    .unwrap();
    let mut triangle = points(&mut s);
    triangle.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    assert_eq!(triangle, [[0.0, 40.0], [30.0, 0.0], [60.0, 40.0]]);
    let moved = [[0.0, 0.0], [60.0, 10.0], [30.0, 40.0], [5.0, 30.0]];
    s.run(
        "shape.setPoints",
        &json!({"paths": [{"pts": moved, "closed": true}]}),
    )
    .unwrap();
    assert_eq!(points(&mut s), moved);
    assert_eq!(info(&mut s)["kind"], json!("freeform"));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(info(&mut s)["kind"], json!("triangle"));
    let mut back = points(&mut s);
    back.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    assert_eq!(back, triangle, "the preset is back");
}

#[test]
fn a_line_arrow_keeps_its_head_when_a_point_moves() {
    let mut s = Session::new(Document::from_text("Text."));
    s.run(
        "insert.shape",
        &json!({"kind": "line", "width": 100, "height": 40, "arrow": "end"}),
    )
    .unwrap();
    s.run(
        "shape.setPoints",
        &json!({"paths": [{"pts": [[0, 0], [100, 20]], "closed": false}]}),
    )
    .unwrap();
    assert_eq!(
        info(&mut s)["outline"]["arrows"],
        json!({"start": false, "end": true})
    );
    // The head is drawn: the line draws more than its outline alone does.
    let drawn = |s: &mut Session| {
        let layout = s.layout();
        let list =
            ew_doc_layout::display::page_display(&s.doc, &layout.pages[0], &Default::default());
        format!("{list:?}").len()
    };
    let with_head = drawn(&mut s);
    s.run(
        "shape.outline",
        &json!({"arrows": {"start": false, "end": false}}),
    )
    .unwrap();
    assert!(
        with_head > drawn(&mut s),
        "the head is drawn at the moved end"
    );
}

#[test]
fn a_glued_connector_lets_go_when_its_points_are_edited() {
    let mut s = Session::new(document(&[
        floating("rectangle", 100.0, 200.0, json!({"extra": {"id": 1}})),
        floating("rectangle", 300.0, 200.0, json!({"extra": {"id": 2}})),
        floating(
            "straightConnector",
            200.0,
            225.0,
            json!({"fill": null, "extra": {"start": {"id": 1, "site": 3}, "end": {"id": 2, "site": 1}}}),
        ),
    ]));
    pick(&mut s, &[2]);
    let steps = s.undo_depth();
    s.run(
        "shape.setPoints",
        &json!({"paths": [{"pts": [[0, 0], [50, 30], [100, 0]], "closed": false}]}),
    )
    .unwrap();
    let connector = stored(&s)[2].clone();
    assert!(
        connector["extra"].get("start").is_none() && connector["extra"].get("end").is_none(),
        "{connector}"
    );
    assert_eq!(info(&mut s)["kind"], json!("freeform"), "no connector now");
    assert_eq!(s.undo_depth(), steps + 1, "in one step");
}

/// A document holding a pen stroke saved to a .docx and read back: Office ink from a file, then a rectangle.
fn office_ink() -> Session {
    let mut s = Session::new(Document::from_text("Ink here."));
    s.run(
        "draw.stroke",
        &json!({"page": 0, "points": [[100, 100], [150, 130], [200, 110]]}),
    )
    .unwrap();
    let read = ew_docx::read(&ew_docx::write(&s.doc).expect("saves")).expect("reads");
    let mut s = Session::new(read);
    let rect: InlineObject =
        serde_json::from_value(shape("rectangle", json!({}))).expect("a rectangle");
    let end = s
        .doc
        .para(StoryRef::Body, &Path::top(0))
        .map_or(0, |p| p.len());
    s.doc
        .insert_object(&Pos::body(0, end), rect, &CharProps::default())
        .expect("it goes in");
    let ink = stored(&s)
        .iter()
        .position(|o| o.to_string().contains("\"pen\""))
        .expect("the ink");
    assert_eq!(ink, 0, "the ink comes first: {:?}", stored(&s));
    s
}

#[test]
fn office_ink_refuses_every_shape_edit_and_is_deleted_as_any_object_is() {
    let mut s = office_ink();
    pick(&mut s, &[0]);
    let before = stored(&s);
    let edits = [
        (
            "shape.edit",
            json!({"fillColour": {"color": [0, 255, 0], "transparency": null}}),
        ),
        (
            "shape.setPoints",
            json!({"paths": [{"pts": [[0, 0], [10, 10]], "closed": false}]}),
        ),
        ("shape.fill", json!({"color": "00FF00"})),
        ("shape.outline", json!({"color": "00FF00"})),
        ("shape.effects", json!({"glow": 4})),
        ("shape.change", json!({"kind": "ellipse"})),
    ];
    for (id, params) in edits {
        assert_eq!(
            s.run(id, &params),
            Err(CmdError::Disabled(INK.into())),
            "{id}"
        );
    }
    assert_eq!(stored(&s), before, "the ink is as it was");
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(stored(&s).len(), 1, "the ink is gone, the rectangle stays");
}

#[test]
fn with_ink_and_a_rectangle_selected_shape_fill_changes_the_rectangle_only() {
    let mut s = office_ink();
    let ink = stored(&s)[0].clone();
    pick(&mut s, &[0, 1]);
    s.run("shape.fill", &json!({"color": "00FF00"})).unwrap();
    assert_eq!(stored(&s)[0], ink, "the ink is as it was");
    pick(&mut s, &[1]);
    assert_eq!(info(&mut s)["fill"]["color"], json!("00FF00"));
}

/// Where own-space point `p` of a frame at (`x`, `y`), `w` × `h`, turned by `rot` degrees clockwise and flipped, lies on
/// the page: flips then turn, about the frame's centre.
fn on_page(o: &Value, p: [f32; 2]) -> [f32; 2] {
    let f = |k: &str| o[k].as_f64().expect("a number");
    let float = &o["float"];
    let g = |k: &str| float[k].as_f64().unwrap_or(0.0);
    let (w, h) = (f("w"), f("h"));
    let (cx, cy) = (g("x") + w / 2.0, g("y") + h / 2.0);
    let mut v = (f64::from(p[0]) - w / 2.0, f64::from(p[1]) - h / 2.0);
    if float["flipH"].as_bool().unwrap_or(false) {
        v.0 = -v.0;
    }
    if float["flipV"].as_bool().unwrap_or(false) {
        v.1 = -v.1;
    }
    let (sin, cos) = g("rot").to_radians().sin_cos();
    [
        (cx + v.0 * cos - v.1 * sin) as f32,
        (cy + v.0 * sin + v.1 * cos) as f32,
    ]
}

#[test]
fn a_point_moved_on_a_turned_flipped_rectangle_leaves_the_other_points_in_place() {
    let turned = || {
        let mut s = Session::new(document(&[floating(
            "rectangle",
            100.0,
            200.0,
            json!({"float": {"wrap": "inFrontOfText", "hRel": "page", "vRel": "page", "x": 100.0, "y": 200.0,
                "rot": 90.0, "flipH": true}}),
        )]));
        pick(&mut s, &[0]);
        s
    };
    // A corner edit moves no point and leaves the frame.
    let mut s = turned();
    let before = stored(&s)[0].clone();
    s.run("shape.edit", &json!({"corners": {"radius": 5.0}}))
        .unwrap();
    let after = stored(&s)[0].clone();
    assert_eq!(
        (&after["float"], &after["w"], &after["h"]),
        (&before["float"], &before["w"], &before["h"])
    );
    // A point moved out of the frame: the frame grows, and the other points keep their place on the page.
    let mut s = turned();
    let corners = points(&mut s);
    let placed: Vec<[f32; 2]> = corners.iter().map(|p| on_page(&before, *p)).collect();
    s.run(
        "shape.edit",
        &json!({"network": {"move": {"to": [[0, [-20.0, -10.0]]]}}}),
    )
    .unwrap();
    let after = stored(&s)[0].clone();
    assert_ne!(after["w"], before["w"], "the frame follows the point");
    let moved = points(&mut s);
    assert_eq!(moved.len(), corners.len(), "{moved:?}");
    for i in 1..corners.len() {
        let (a, b) = (placed[i], on_page(&after, moved[i]));
        assert!(
            (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01,
            "point {i} moved from {a:?} to {b:?}"
        );
    }
}

#[test]
fn an_adjust_on_two_shapes_of_which_one_is_no_preset_changes_neither() {
    let mut s = Session::new(document(&[
        shape("rectangle", json!({"extra": {"preset": ["hexagon", []]}})),
        shape("rectangle", json!({})),
    ]));
    let before = stored(&s);
    pick(&mut s, &[0, 1]);
    assert_eq!(
        s.run(
            "shape.edit",
            &json!({"adjust": {"guide": "adj", "value": 10000}})
        ),
        Err(CmdError::Failed(
            "Only a preset shape has adjust handles.".into()
        ))
    );
    assert_eq!(stored(&s), before);
}

#[test]
fn shape_opacity_on_two_shapes_is_one_undo_step() {
    let mut s = Session::new(document(&[
        shape("rectangle", json!({})),
        shape("ellipse", json!({})),
    ]));
    pick(&mut s, &[0, 1]);
    let steps = s.undo_depth();
    s.run("shape.opacity", &json!({"opacity": 0.5})).unwrap();
    let opacities = |s: &Session| -> Vec<Value> {
        stored(s)
            .iter()
            .map(|o| o.get("opacity").cloned().unwrap_or(json!(1.0)))
            .collect()
    };
    assert_eq!(opacities(&s), [json!(0.5), json!(0.5)]);
    assert_eq!(s.undo_depth(), steps + 1);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(opacities(&s), [json!(1.0), json!(1.0)]);
}

#[test]
fn a_hexagon_saves_by_name_with_its_adjust_values() {
    // One made by Change Shape.
    let mut s = Session::new(Document::from_text("Text."));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 120, "height": 80}),
    )
    .unwrap();
    s.run(
        "shape.change",
        &json!({"preset": "hexagon", "av": [["adj", 30000], ["vf", 115470]]}),
    )
    .unwrap();
    let hexagon = r#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="val 30000"/><a:gd name="vf" fmla="val 115470"/></a:avLst></a:prstGeom>"#;
    let xml = saved_xml(&s.doc);
    assert!(xml.contains(hexagon), "{xml}");
    // One read from a .docx.
    let read = ew_docx::read(&ew_docx::write(&s.doc).expect("saves")).expect("reads");
    let xml = saved_xml(&read);
    assert!(xml.contains(hexagon), "{xml}");
}

#[test]
fn a_rectangle_with_even_corners_saves_as_a_round_rectangle() {
    let mut s = Session::new(Document::from_text("Text."));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 50}),
    )
    .unwrap();
    s.run("shape.edit", &json!({"corners": {"radius": 10.0}}))
        .unwrap();
    let xml = saved_xml(&s.doc);
    assert!(
        xml.contains(r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 20000"/></a:avLst></a:prstGeom>"#),
        "a 10 pt radius over a 50 pt side: {xml}"
    );
}
