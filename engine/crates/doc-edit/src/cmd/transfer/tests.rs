//! Moving content between a document and a board. Expected values come from bd-dragout.md (its harness's 2 pt), never from a run of this
//! code.
//!   cargo test -p ew-doc-edit transfer

use serde_json::{Value, json};
use ew_doc::para::Wrap;
use ew_doc::{Pos, StoryRef};

use super::{CHANGED, SELECT_FIRST};
use crate::{CmdError, Session};

fn session(text: &str) -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({ "text": text })).unwrap();
    s
}

fn select(s: &mut Session, from: usize, to: usize) {
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": from}, "focus": {"block": 0, "off": to}}),
    )
    .unwrap();
}

fn body_text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// The fragment's answer as `edit.deleteIf`'s arguments.
fn guard_of(answer: &Value) -> Value {
    json!({"anchor": answer["anchor"], "head": answer["head"], "step": answer["step"]})
}

fn refusal(r: Result<Value, CmdError>) -> String {
    r.expect_err("the command refuses").to_string()
}

#[test]
fn the_fragment_is_the_selection_and_the_step_before_it() {
    let mut s = session("Hello world");
    select(&mut s, 6, 11);
    let top = s.top_step_ids().0;
    let answer = s.run("edit.fragment", &json!({})).unwrap();
    let body = answer["model"]["body"].as_array().expect("a body");
    assert_eq!(body.len(), 1, "one paragraph: {body:?}");
    assert_eq!(body[0]["kind"], "para");
    assert_eq!(body[0]["text"], "world");
    assert_eq!(
        answer["step"],
        json!(top),
        "the top undo step as it was read"
    );
    assert_eq!(body_text(&s), "Hello world", "a read changes nothing");
    assert_eq!(s.clipboard, None, "and leaves the clipboard alone");
}

#[test]
fn a_collapsed_selection_gives_no_fragment() {
    let mut s = session("Hello world");
    select(&mut s, 3, 3);
    assert_eq!(refusal(s.run("edit.fragment", &json!({}))), SELECT_FIRST);
}

#[test]
fn the_guarded_delete_takes_the_selection_the_fragment_read_as_one_step() {
    let mut s = session("Hello world");
    select(&mut s, 6, 11);
    let answer = s.run("edit.fragment", &json!({})).unwrap();
    let depth = s.undo_depth();
    s.run("edit.deleteIf", &guard_of(&answer)).unwrap();
    assert_eq!(body_text(&s), "Hello ");
    assert_eq!(s.undo_depth(), depth + 1, "one step");
    assert_eq!(s.undo_history().first().copied(), Some("Move"));
    assert_eq!(
        s.clipboard, None,
        "a delete, so the clipboard is not replaced"
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(body_text(&s), "Hello world", "one undo puts it back");
}

#[test]
fn a_moved_selection_is_not_deleted() {
    let mut s = session("Hello world");
    select(&mut s, 6, 11);
    let answer = s.run("edit.fragment", &json!({})).unwrap();
    let depth = s.undo_depth();
    select(&mut s, 0, 5);
    assert_eq!(refusal(s.run("edit.deleteIf", &guard_of(&answer))), CHANGED);
    assert_eq!(body_text(&s), "Hello world");
    assert_eq!(s.undo_depth(), depth, "the refusal leaves no step");
}

#[test]
fn a_new_step_since_the_read_is_not_deleted_even_with_the_same_selection() {
    let mut s = session("Hello world");
    select(&mut s, 6, 11);
    let answer = s.run("edit.fragment", &json!({})).unwrap();
    select(&mut s, 11, 11);
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    select(&mut s, 6, 11);
    assert_eq!(refusal(s.run("edit.deleteIf", &guard_of(&answer))), CHANGED);
    assert_eq!(body_text(&s), "Hello world!");
}

/// A model that is one picture, read from another document as `edit.fragment` reads it.
fn picture_model() -> Value {
    let mut src = Session::new(ew_doc::Document::new());
    let img = image::RgbaImage::from_pixel(20, 10, image::Rgba([200, 30, 30, 255]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let data = super::super::insert::base64_encode(&png);
    src.run("insert.picture", &json!({"data": data, "width": 100}))
        .unwrap();
    let pic = Pos::body(0, 0);
    let end = Pos {
        off: super::OBJ.len(),
        ..pic.clone()
    };
    src.run("select.range", &json!({"anchor": pic, "focus": end}))
        .unwrap();
    src.run("edit.fragment", &json!({})).unwrap()["model"].clone()
}

/// Each body line's top on page 0, in order.
fn line_tops(s: &mut Session) -> Vec<f32> {
    let l = s.layout();
    ew_doc_layout::hit::page_lines(&l.pages[0], StoryRef::Body)
        .iter()
        .map(|line| line.top)
        .collect()
}

#[test]
fn a_placed_picture_joins_in_front_of_the_text_at_the_point_as_one_step() {
    let model = picture_model();
    let mut s = session("Some text on the page.\nA second paragraph under it.");
    let tops = line_tops(&mut s);
    let depth = s.undo_depth();
    let at = json!({"block": 0, "off": 5});
    s.run(
        "edit.insertModel",
        &json!({"model": model, "at": at, "place": {"page": 0, "x": 200, "y": 300, "front": true}}),
    )
    .unwrap();
    assert_eq!(
        s.undo_depth(),
        depth + 1,
        "the paste and its place are one step"
    );
    assert_eq!(s.undo_history().first().copied(), Some("Paste"));
    let o = s
        .layout()
        .find_object(0, |o| o.text_box.is_none())
        .expect("the picture is on page 0");
    assert_eq!(o.wrap, Wrap::InFrontOfText);
    assert!(
        (o.rect.x - 200.0).abs() <= 2.0 && (o.rect.y - 300.0).abs() <= 2.0,
        "its top left within 2 pt of (200, 300): {:?}",
        o.rect
    );
    assert_eq!(line_tops(&mut s), tops, "no line of the page's text moved");
    s.run("edit.undo", &json!({})).unwrap();
    assert!(
        s.layout()
            .find_object(0, |o| o.text_box.is_none())
            .is_none(),
        "one undo takes the paste and its place back"
    );
    assert_eq!(
        body_text(&s),
        "Some text on the page.\nA second paragraph under it."
    );
}

/// A board shape's model (test/fixtures/board/shape-model.json: one floating red rectangle), as the board's `ModelFor` gives it.
fn shape_model() -> Value {
    let fixture = include_str!("../../../../../../test/fixtures/board/shape-model.json");
    serde_json::from_str(fixture).expect("the fixture is JSON")
}

#[test]
fn a_floating_shape_from_the_board_lands_at_the_point_as_one_step() {
    let mut s = session("Some text on the page.\nA second paragraph under it.");
    let depth = s.undo_depth();
    s.run(
        "edit.insertModel",
        &json!({"model": shape_model(), "at": {"block": 1, "off": 3}, "place": {"page": 0, "x": 150, "y": 275, "front": true}}),
    )
    .unwrap();
    assert_eq!(s.undo_depth(), depth + 1);
    let o = s
        .layout()
        .find_object(0, |o| o.text_box.is_none())
        .expect("the shape is on page 0");
    assert!(
        (o.rect.x - 150.0).abs() <= 2.0 && (o.rect.y - 275.0).abs() <= 2.0,
        "{:?}",
        o.rect
    );
}

/// The number of entries in the model's table `key` (an object of comments, or of revisions).
fn table_len(model: &Value, key: &str) -> usize {
    match &model[key] {
        Value::Object(m) => m.len(),
        Value::Array(a) => a.len(),
        _ => 0,
    }
}

// A comment or a tracked change elsewhere in the document is not part of the fragment, so a plain selection reads
// as plain (board transfer.rs `refusal` refuses any non-empty table); one inside the selection stays.
#[test]
fn a_comment_or_a_change_elsewhere_is_not_in_the_fragment() {
    let mut s = session("Hello world\nNote here");
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 4}}),
    )
    .unwrap();
    s.run("review.newComment", &json!({"text": "a remark"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    select(&mut s, 11, 11);
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    s.run("review.trackChanges", &json!({"value": false}))
        .unwrap();
    assert!(table_len(&serde_json::to_value(&s.doc).unwrap(), "comments") == 1);
    select(&mut s, 0, 5);
    let plain = s.run("edit.fragment", &json!({})).unwrap();
    assert_eq!(
        table_len(&plain["model"], "comments"),
        0,
        "{}",
        plain["model"]["comments"]
    );
    assert_eq!(
        table_len(&plain["model"], "revisions"),
        0,
        "{}",
        plain["model"]["revisions"]
    );
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 9}}),
    )
    .unwrap();
    let commented = s.run("edit.fragment", &json!({})).unwrap();
    assert_eq!(
        table_len(&commented["model"], "comments"),
        1,
        "the comment the selection holds stays"
    );
    select(&mut s, 6, 12);
    let changed = s.run("edit.fragment", &json!({})).unwrap();
    assert_eq!(
        table_len(&changed["model"], "revisions"),
        1,
        "the change the selection holds stays"
    );
}
