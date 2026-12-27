//! EasyWriter: the commands of EasyWriter's own objects inside a document (docs/plans/engine/viewport-design.md section 5.3).
//! A box (a smart canvas, a plan chart) is a drawing whose `float.box` holds its kind and data; the drawing is its fallback.
//! Its data changes only through `box.set`, so a box edit is an undo step, saves and autosaves like any other edit, and the
//! component that edits it sends a new fallback picture with each commit, so the document never holds a fallback older
//! than its data.
use std::sync::Arc;

use ew_doc::para::{InlineObject, OBJ, ObjectBox};
use ew_doc::{Document, Id, Pos, RevisionKind, SectionProps, StoryRef};
use serde_json::{Value, json};

use super::insert::base64_decode;
use crate::cmd::new_revision;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Why `box.set` refuses a smart canvas whose newest form is a tracked deletion.
pub(crate) const DELETED: &str = "This smart canvas is deleted in a tracked change.";

/// The box kind whose `box.set` is a tracked change while Track Changes is on.
const CANVAS: &str = "canvas";

/// The box kind of a plan chart, whose data `box.list` leaves out.
const PLAN_CHART: &str = "planChart";

/// The largest box data taken (a canvas holding pictures carries them as data URLs).
pub(crate) const MAX_DATA: usize = 256 << 20;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("box.set", "Update Object", "Object", set).params(
            r#"{"id": number (the box's stable id, frames()), "data": string (JSON, the box kind's own), "fallback"?: string (a PNG as base64 or a data URL: the picture shown where the object is not drawn live, in PDF and print), "w"?: number, "h"?: number (points; the box's size, else kept)}"#,
        ),
        CommandSpec::new("box.get", "Object Data", "Object", get).params(r#"{"id": number} → {id (the box read: a changed box's newest), kind, data, file, w, h, deleted}"#).pure(),
        // Every story's boxes, for code that rewrites them (a flowchart removed from
        // the library leaves plain copies), and the caret section's text width, which a new box spans.
        CommandSpec::new("box.list", "Objects", "Object", list).params(r#"{} → {boxes: [{id, kind, data (left out for a planChart, whose data holds its cut: planChart.list reads it), w, h, deleted}], column: number (points)}"#).pure(),
        CommandSpec::new("box.refresh", "Refresh plan chart", "Object", set).params(
            r#"{"id": number (the box's stable id, frames()), "data": string (JSON, the box kind's own), "fallback"?: string (a PNG as base64 or a data URL), "w"?: number, "h"?: number (points; the box's size, else kept)}"#,
        ),
        CommandSpec::new("box.view", "View options", "Object", set).params(
            r#"{"id": number (the box's stable id, frames()), "data": string (JSON, the box kind's own), "fallback"?: string (a PNG as base64 or a data URL), "w"?: number, "h"?: number (points; the box's size, else kept)}"#,
        ),
        CommandSpec::new("box.fit", "Fit frame", "Object", set).params(
            r#"{"id": number (the box's stable id, frames()), "data": string (JSON, the box kind's own), "fallback"?: string (a PNG as base64 or a data URL), "w"?: number, "h"?: number (points; the box's size, else kept)}"#,
        ),
        CommandSpec::new("box.insert", "Insert Object", "Object", insert).params(
            r#"{"kind": "canvas|planChart", "data": string (JSON, the kind's own), "fallback": string (a PNG as base64 or a data URL), "w"?: number (points; default the text column, the height from the picture's aspect)} → {media, width, height}"#,
        ),
    ]
}

pub(crate) fn id_of(v: &Value) -> Result<u32, CmdError> {
    v.get("id")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n != 0)
        .ok_or_else(|| CmdError::Params("id: a box's id".into()))
}

/// The box with stable id `id` → (its drawing, its box).
pub(crate) fn find(s: &Session, id: u32) -> Result<(InlineObject, Arc<ObjectBox>), CmdError> {
    let at = s
        .doc
        .object_by_id(id)
        .ok_or_else(|| CmdError::Failed(format!("no object {id}")))?;
    let o = s
        .doc
        .para_at(&at)
        .and_then(|p| p.object_at(at.off))
        .ok_or_else(|| CmdError::Failed(format!("no object {id}")))?;
    let b = o
        .frame()
        .and_then(|(_, _, f)| f.r#box.clone())
        .ok_or_else(|| CmdError::Failed(format!("object {id} is not a box")))?;
    Ok((o.clone(), b))
}

/// The box a command names by id, as it reads now: while a change of it waits, the newest half of its pair,
/// so an id keeps naming the canvas at that place.
pub(crate) struct Newest {
    pub at: Pos,
    pub object: InlineObject,
    pub boxed: Arc<ObjectBox>,
    /// Its own stable id.
    pub id: u32,
    /// Its run is a tracked deletion.
    pub deleted: bool,
}

/// The box with stable id `id`, followed through `Paragraph::box_replacement` to the newest half of its chain.
pub(crate) fn newest(s: &Session, id: u32) -> Result<Newest, CmdError> {
    let missing = || CmdError::Failed(format!("no object {id}"));
    let mut at = s.doc.object_by_id(id).ok_or_else(missing)?;
    let p = s.doc.para_at(&at).ok_or_else(missing)?;
    while let Some(next) = p.box_replacement(at.off) {
        at.off = next;
    }
    let object = p.object_at(at.off).ok_or_else(missing)?;
    let (_, _, float) = object.frame().ok_or_else(missing)?;
    let boxed = float
        .r#box
        .clone()
        .ok_or_else(|| CmdError::Failed(format!("object {id} is not a box")))?;
    Ok(Newest {
        id: float.id.0,
        deleted: p.props_of_char(at.off).del.is_some(),
        object: object.clone(),
        boxed,
        at,
    })
}

fn get(s: &mut Session, v: &Value) -> CmdResult {
    let n = newest(s, id_of(v)?)?;
    let (w, h, _) = n.object.frame().unwrap_or((0.0, 0.0, &Default::default()));
    let b = &n.boxed;
    Ok(
        json!({"id": n.id, "kind": b.kind, "data": b.data, "file": b.file, "w": w, "h": h, "deleted": n.deleted}),
    )
}

fn list(s: &mut Session, _: &Value) -> CmdResult {
    let mut boxes = Vec::new();
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body)
        .chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)))
        .collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else {
                continue;
            };
            for (off, o) in p.objects_with_offsets() {
                if let Some((w, h, f)) = o.frame()
                    && let Some(b) = &f.r#box
                {
                    let deleted = p.props_of_char(off).del.is_some();
                    let mut entry =
                        json!({"id": f.id.0, "kind": b.kind, "w": w, "h": h, "deleted": deleted});
                    if b.kind != PLAN_CHART {
                        entry["data"] = json!(b.data);
                    }
                    boxes.push(entry);
                }
            }
        }
    }
    let column = section_of(&s.doc, &s.sel.focus).map_or(468.0, SectionProps::text_width);
    Ok(json!({"boxes": boxes, "column": column}))
}

/// The section `at` is in: the first whose last top-level paragraph is at or after `at`'s, else the last. A place in another
/// story than the body is in the body's last section.
pub fn section_of<'d>(doc: &'d Document, at: &Pos) -> Option<&'d SectionProps> {
    let top = if at.story == StoryRef::Body {
        at.path.0.first().map_or(usize::MAX, |i| *i as usize)
    } else {
        usize::MAX
    };
    let sections = doc.sections();
    sections
        .iter()
        .find(|(end, _)| *end >= top)
        .or(sections.last())
        .map(|(_, sp)| *sp)
}

/// The kinds a box can be (the docx stash's).
const KINDS: [&str; 2] = ["canvas", "planChart"];

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind")
        .filter(|k| KINDS.contains(k))
        .ok_or_else(|| CmdError::Params("kind: canvas or planChart".into()))?;
    let data = p::str(v, "data").ok_or_else(|| CmdError::Params("data: the box's JSON".into()))?;
    if data.len() > MAX_DATA || serde_json::from_str::<Value>(data).is_err() {
        return Err(CmdError::Params("data: JSON of at most 256 MB".into()));
    }
    let f = p::str(v, "fallback").ok_or_else(|| CmdError::Params("fallback: a PNG".into()))?;
    let b64 = f.split_once(";base64,").map_or(f, |(_, b)| b);
    if !base64_decode(b64).is_some_and(|b| b.starts_with(b"\x89PNG")) {
        return Err(CmdError::Params("fallback: a PNG".into()));
    }
    // An inline picture at the caret as wide as the text column, or `w` when that is less (insert.picture keeps the picture's
    // aspect), which then becomes the box: its U+FFFC ends where the caret is now.
    let w = p::f32(v, "w")
        .filter(|n| n.is_finite() && *n > 0.0)
        .unwrap_or(1e6)
        .min(1e6);
    let r = super::insert::picture(s, &json!({"data": b64, "width": w}))?;
    if r.get("canvasMember").is_some() {
        return Err(CmdError::Failed(
            "a box cannot go inside a drawing canvas".into(),
        ));
    }
    let at = s.sel.focus.clone();
    let placed = || CmdError::Failed("the box was not placed".into());
    let off = at
        .off
        .checked_sub('\u{FFFC}'.len_utf8())
        .ok_or_else(placed)?;
    let para = s.doc.para_mut(at.story, &at.path).map_err(|_| placed())?;
    let float = para
        .object_at_mut(off)
        .and_then(InlineObject::float_mut)
        .ok_or_else(placed)?;
    float.r#box = Some(Arc::new(ObjectBox {
        kind: kind.into(),
        data: data.to_string(),
        ..Default::default()
    }));
    para.touch();
    s.touch();
    Ok(r)
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let id = id_of(v)?;
    let data = p::str(v, "data").ok_or_else(|| CmdError::Params("data: the box's JSON".into()))?;
    if data.len() > MAX_DATA || serde_json::from_str::<Value>(data).is_err() {
        return Err(CmdError::Params("data: JSON of at most 256 MB".into()));
    }
    let target = newest(s, id)?;
    let size = |k: &str, was: f32| {
        v.get(k)
            .and_then(Value::as_f64)
            .map(|n| n as f32)
            .filter(|n| n.is_finite() && *n > 0.0)
            .map_or(was, |n| n.min(4000.0))
    };
    let (w0, h0, float) = target
        .object
        .frame()
        .map(|(w, h, f)| (w, h, f.clone()))
        .unwrap_or_default();
    let (w, h) = (size("w", w0), size("h", h0));
    let tracked = s.doc.settings.track_changes && target.boxed.kind == CANVAS;
    if tracked {
        if target.deleted {
            return Err(CmdError::Failed(DELETED.into()));
        }
        // The same data and size is no change, whatever the picture: no revision is made.
        if target.boxed.data == data && w == w0 && h == h0 {
            return Ok(json!({"id": target.id}));
        }
    }
    let fallback = match p::str(v, "fallback") {
        Some(f) => {
            let b64 = f.split_once(";base64,").map_or(f, |(_, b)| b);
            let bytes = base64_decode(b64)
                .filter(|b| b.starts_with(b"\x89PNG"))
                .ok_or_else(|| CmdError::Params("fallback: a PNG".into()))?;
            Some(s.doc.add_media(bytes, "png"))
        }
        None => None,
    };
    let mut float = float;
    // A medium's file is its source: a resize keeps it, or the box would lose its picture.
    float.r#box = Some(Arc::new(ObjectBox {
        kind: target.boxed.kind.clone(),
        data: data.to_string(),
        file: target.boxed.file.clone(),
    }));
    let alt = target.object.alt_text().to_string();
    let new = match fallback {
        // The new picture replaces the drawing (a Word drawing read from a file, or the last picture), in its place and wrap.
        Some(media) => ew_doc::para::Picture {
            media,
            w,
            h,
            alt,
            float,
            ..Default::default()
        }
        .build(),
        None => {
            let mut o = target.object.clone();
            o.set_size(w, h);
            if let Some(f) = o.float_mut() {
                *f = float;
            }
            o
        }
    };
    if tracked {
        set_tracked(s, &target, new)?;
    } else {
        replace(s, target.id, new);
    }
    Ok(json!({"id": target.id}))
}

/// Puts `new` in place of the drawing whose stable id is `id`.
fn replace(s: &mut Session, id: u32, new: InlineObject) {
    let mut new = Some(new);
    s.doc.objects_mut(
        &|o| o.frame().is_some_and(|(_, _, f)| f.id.0 == id),
        &mut |o| {
            if let Some(n) = new.take() {
                *o = n;
            }
        },
    );
    // A drawing with text boxes (a canvas read as Word shapes) leaves their stories unused.
    s.doc.prune_text_boxes();
    s.touch();
}

/// `box.set` of a smart canvas with Track Changes on: the change waits as Word keeps a replaced
/// object, the old drawing a tracked deletion with the new one a tracked insertion right after it. Every mark comes from
/// `new_revision`, so an assistant's call (`Session::run_as`) counts the revisions it made.
fn set_tracked(s: &mut Session, target: &Newest, mut new: InlineObject) -> Result<(), CmdError> {
    let at = &target.at;
    let end = at.off + OBJ.len_utf8();
    let gone = || CmdError::Failed("the box moved".into());
    let (props, base) = {
        let p = s.doc.para_at(at).ok_or_else(gone)?;
        (p.props_of_char(at.off).clone(), p.box_base(at.off))
    };
    // `track_delete_as`'s rule for one's own insertion, whatever its tag.
    let own = props
        .ins
        .and_then(|i| s.doc.revisions.get(&i))
        .is_some_and(|r| r.author == s.author);
    if own {
        // A second edit of one's own waiting change keeps one pair with the original base, and its records become this command's,
        // so a later request of the assistant takes over its earlier one.
        replace(s, target.id, new);
        let ins = new_revision(s, RevisionKind::Insert);
        let del = base.map(|_| new_revision(s, RevisionKind::Delete));
        let p = s.doc.para_mut(at.story, &at.path)?;
        p.format(at.off, end, &|c| c.ins = Some(ins))?;
        if let (Some(b), Some(del)) = (base, del) {
            p.format(b, at.off, &|c| c.del = Some(del))?;
        }
        p.touch();
        s.touch();
        return Ok(());
    }
    // A settled canvas, or another author's insertion (Word's nested rule: its insertion stays and is deleted too), is deleted,
    // and the new canvas goes in right after it with its formatting. Id 0 makes the session give it a fresh id after the command:
    // the old canvas keeps its own, as co-editing reads a repeated id as the same block.
    let del = new_revision(s, RevisionKind::Delete);
    let ins = new_revision(s, RevisionKind::Insert);
    if let Some(f) = new.float_mut() {
        f.id = Id(0);
    }
    let mut inserted = props;
    inserted.ins = Some(ins);
    inserted.del = None;
    inserted.fmt_change = None;
    s.doc
        .para_mut(at.story, &at.path)?
        .format(at.off, end, &|c| c.del = Some(del))?;
    let after = Pos {
        off: end,
        ..at.clone()
    };
    s.doc.insert_object(&after, new, &inserted)?;
    // A selection end past the old canvas keeps its place in the text.
    for pos in [&mut s.sel.anchor, &mut s.sel.focus] {
        if pos.story == at.story && pos.path == at.path && pos.off >= end {
            pos.off += OBJ.len_utf8();
        }
    }
    s.touch();
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    // 1 x 1 pictures, white and black.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==";
    const PNG2: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    #[test]
    fn set_replaces_the_drawing_with_its_new_picture_and_undoes_in_one_step() {
        let mut s = Session::new(ew_doc::Document::from_text("before"));
        s.run("insert.picture", &json!({"data": PNG})).unwrap();
        // Make the picture a box with id 7, as a file's stash does.
        s.doc.objects_mut(&|o| o.frame().is_some(), &mut |o| {
            let f = o.float_mut().unwrap();
            f.id = ew_doc::Id(7);
            f.r#box = Some(Arc::new(ObjectBox {
                kind: "canvas".into(),
                data: "{\"w\":1}".into(),
                ..Default::default()
            }));
        });
        let got = s.run("box.get", &json!({"id": 7})).unwrap();
        assert_eq!(
            (got["kind"].as_str(), got["data"].as_str()),
            (Some("canvas"), Some("{\"w\":1}"))
        );
        let before = s.doc.media.len();
        s.run("box.set", &json!({"id": 7, "data": "{\"w\":2}", "fallback": format!("data:image/png;base64,{PNG2}"), "w": 50})).unwrap();
        assert_eq!(
            s.run("box.get", &json!({"id": 7})).unwrap()["data"],
            "{\"w\":2}"
        );
        assert_eq!(s.doc.media.len(), before + 1);
        assert!(
            s.run("box.set", &json!({"id": 7, "data": "not json"}))
                .is_err()
        );
        assert!(s.run("box.set", &json!({"id": 8, "data": "{}"})).is_err());
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(
            s.run("box.get", &json!({"id": 7})).unwrap()["data"],
            "{\"w\":1}"
        );
    }

    #[test]
    fn set_keeps_a_medium_s_file_and_its_size() {
        let mut s = Session::new(ew_doc::Document::from_text("before"));
        s.run("insert.picture", &json!({"data": PNG})).unwrap();
        s.doc.objects_mut(&|o| o.frame().is_some(), &mut |o| {
            let f = o.float_mut().unwrap();
            f.id = ew_doc::Id(9);
            f.r#box = Some(Arc::new(ObjectBox {
                kind: "media".into(),
                data: "{\"name\":\"g.gif\"}".into(),
                file: "data:image/gif;base64,R0lGOD".into(),
            }));
        });
        // A resize sends the new data and size only: the medium's source must not be emptied, or the box loses its picture.
        s.run(
            "box.set",
            &json!({"id": 9, "data": "{\"name\":\"g.gif\",\"dw\":500}", "w": 500.0, "h": 625.0}),
        )
        .unwrap();
        let got = s.run("box.get", &json!({"id": 9})).unwrap();
        assert_eq!(got["file"], "data:image/gif;base64,R0lGOD");
        assert_eq!(got["data"], "{\"name\":\"g.gif\",\"dw\":500}");
        assert_eq!(
            (got["w"].as_f64(), got["h"].as_f64()),
            (Some(500.0), Some(625.0))
        );
    }

    #[test]
    fn insert_puts_a_box_at_the_caret_that_list_reports_and_one_undo_takes_back() {
        let mut s = Session::new(ew_doc::Document::from_text("before"));
        s.run("caret.docEnd", &json!({})).unwrap();
        let column = s.run("box.list", &json!({})).unwrap()["column"]
            .as_f64()
            .unwrap();
        assert!(column > 100.0, "the text column: {column}");
        assert!(
            s.run(
                "box.insert",
                &json!({"kind": "note", "data": "{}", "fallback": PNG})
            )
            .is_err(),
            "an unknown kind"
        );
        assert!(
            s.run(
                "box.insert",
                &json!({"kind": "canvas", "data": "{}", "fallback": "AAAA"})
            )
            .is_err(),
            "not a PNG"
        );
        let png = format!("data:image/png;base64,{PNG}");
        let r = s
            .run(
                "box.insert",
                &json!({"kind": "canvas", "data": "{\"w\":800}", "fallback": png}),
            )
            .unwrap();
        assert!(
            (r["width"].as_f64().unwrap() - column).abs() < 0.5,
            "as wide as the column: {r}"
        );
        // `w` narrower than the column (a 1 px picture is sized from at least 1 pt, so 40 asks for 30 here: insert.picture's rule).
        let narrow = s.run("box.insert", &json!({"kind": "planChart", "data": "{\"planId\":\"p\"}", "fallback": PNG2, "w": 40})).unwrap()["width"].as_f64().unwrap();
        assert!(narrow < 41.0);
        let l = s.run("box.list", &json!({})).unwrap();
        let got: Vec<(String, f64)> = l["boxes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                (
                    b["kind"].as_str().unwrap().to_string(),
                    b["w"].as_f64().unwrap().round(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("canvas".to_string(), column.round()),
                ("planChart".to_string(), narrow.round())
            ]
        );
        assert_eq!(
            l["boxes"][1].get("data"),
            None,
            "a plan chart's data is not listed"
        );
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(
            s.run("box.list", &json!({})).unwrap()["boxes"]
                .as_array()
                .unwrap()
                .len(),
            1,
            "one undo takes the last insert back"
        );
    }

    #[test]
    fn list_leaves_a_plan_charts_data_out_and_its_refresh_is_one_undo_step() {
        let mut s = Session::new(ew_doc::Document::from_text("before"));
        s.run("caret.docEnd", &json!({})).unwrap();
        for (kind, data) in [("canvas", "{\"w\":1}"), ("planChart", "{\"v\":1}")] {
            s.run(
                "box.insert",
                &json!({"kind": kind, "data": data, "fallback": PNG}),
            )
            .unwrap();
        }
        s.note_ids();
        let l = s.run("box.list", &json!({})).unwrap();
        let boxes = l["boxes"].as_array().unwrap();
        assert_eq!(boxes[0]["data"], "{\"w\":1}", "a canvas keeps its data");
        assert_eq!(boxes[1]["kind"], "planChart");
        assert_eq!(boxes[1].get("data"), None, "a plan chart's is left out");
        let id = boxes[1]["id"].as_u64().unwrap();
        s.run(
            "box.refresh",
            &json!({"id": id, "data": "{\"v\":2}", "fallback": PNG2, "w": 50, "h": 20}),
        )
        .unwrap();
        assert_eq!(s.undo_label(), Some("Refresh plan chart"));
        let got = s.run("box.get", &json!({"id": id})).unwrap();
        assert_eq!(
            (got["data"].as_str(), got["w"].as_f64(), got["h"].as_f64()),
            (Some("{\"v\":2}"), Some(50.0), Some(20.0)),
            "the new data and size"
        );
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(
            s.run("box.get", &json!({"id": id})).unwrap()["data"],
            "{\"v\":1}",
            "one undo puts the old data back"
        );
    }

    // D1 to D4 are box data, which
    // doc-edit never reads.
    const D1: &str = "{\"v\":1}";
    const D2: &str = "{\"v\":2}";
    const D3: &str = "{\"v\":3}";
    const D4: &str = "{\"v\":4}";

    /// A document holding canvas box 7 with data `data` (a picture made a box, as a file's stash does).
    fn canvas(kind: &str, data: &str) -> Session {
        let mut s = Session::new(ew_doc::Document::from_text("before"));
        s.run("insert.picture", &json!({"data": PNG})).unwrap();
        s.doc.objects_mut(&|o| o.frame().is_some(), &mut |o| {
            let f = o.float_mut().unwrap();
            f.id = ew_doc::Id(7);
            f.r#box = Some(Arc::new(ObjectBox {
                kind: kind.into(),
                data: data.into(),
                ..Default::default()
            }));
        });
        s.note_ids();
        s
    }

    /// Track Changes on, as `author`.
    fn tracking(s: &mut Session, author: &str) {
        s.author = author.into();
        s.run("review.trackChanges", &json!({"value": true}))
            .unwrap();
    }

    /// One U+FFFC of the paragraph: its box's data and id, and the authors of its run's insertion and deletion.
    #[derive(Debug, PartialEq)]
    struct Held {
        data: String,
        id: u32,
        ins: Option<String>,
        del: Option<String>,
    }

    fn held(s: &Session) -> Vec<Held> {
        let path = s.doc.para_paths(StoryRef::Body)[0].clone();
        let p = s.doc.para(StoryRef::Body, &path).unwrap();
        let author = |r: Option<u32>| r.map(|r| s.doc.revisions[&r].author.clone());
        p.objects_with_offsets()
            .filter_map(|(off, o)| {
                let (_, _, f) = o.frame()?;
                let c = p.props_of_char(off);
                Some(Held {
                    data: f.r#box.as_ref()?.data.clone(),
                    id: f.id.0,
                    ins: author(c.ins),
                    del: author(c.del),
                })
            })
            .collect()
    }

    fn set(s: &mut Session, data: &str) {
        s.run(
            "box.set",
            &json!({"id": 7, "data": data, "fallback": format!("data:image/png;base64,{PNG2}")}),
        )
        .unwrap();
        s.note_ids();
    }

    fn revs(s: &mut Session) -> Vec<u32> {
        s.run("review.changes", &json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["rev"].as_u64().map(|r| r as u32))
            .collect()
    }

    fn resolve(s: &mut Session, accept: bool, revs: &[u32]) {
        s.run("review.resolve", &json!({"accept": accept, "revs": revs}))
            .unwrap();
    }

    fn some(name: &str) -> Option<String> {
        Some(name.to_owned())
    }

    #[test]
    fn a_tracked_canvas_edit_is_the_old_canvas_deleted_and_the_new_one_inserted() {
        let mut s = canvas("canvas", D1);
        tracking(&mut s, "Kelvin");
        set(&mut s, D2);
        let got = held(&s);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(
            got[0],
            Held {
                data: D1.into(),
                id: 7,
                ins: None,
                del: some("Kelvin")
            }
        );
        let new = got[1].id;
        assert!(new != 7 && new != 0, "a fresh id: {new}");
        assert_eq!(
            (got[1].data.as_str(), &got[1].ins, &got[1].del),
            (D2, &some("Kelvin"), &None)
        );

        let read = s.run("box.get", &json!({"id": 7})).unwrap();
        assert_eq!(
            (&read["data"], &read["id"], &read["deleted"]),
            (&json!(D2), &json!(new), &json!(false)),
            "the old id reads the newest half"
        );
        let list = s.run("box.list", &json!({})).unwrap();
        let deleted: Vec<(u64, bool)> = list["boxes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| (b["id"].as_u64().unwrap(), b["deleted"].as_bool().unwrap()))
            .collect();
        assert_eq!(deleted, [(7, true), (u64::from(new), false)]);

        let changes = s.run("review.changes", &json!({})).unwrap();
        let changes = changes.as_array().unwrap();
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert_eq!(
            (changes[0]["kind"].as_str(), changes[1]["kind"].as_str()),
            (Some("delete"), Some("insert"))
        );
        assert_eq!(changes[0]["box"]["kind"], "canvas");
        assert_eq!(changes[1]["box"]["kind"], "canvas");
        assert_eq!(changes[0]["box"]["id"], 7);
        assert_eq!(changes[1]["box"]["id"], json!(new));
        let sigs = (
            changes[0]["box"]["sig"].as_str().unwrap(),
            changes[1]["box"]["sig"].as_str().unwrap(),
        );
        assert!(
            sigs.0 != sigs.1 && sigs.0.len() == 16 && sigs.1.len() == 16,
            "{sigs:?}"
        );

        let both = revs(&mut s);
        resolve(&mut s, true, &both);
        assert_eq!(
            held(&s),
            [Held {
                data: D2.into(),
                id: new,
                ins: None,
                del: None
            }],
            "Accept keeps the new canvas"
        );
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(held(&s).len(), 2, "one undo brings the pair back");
        resolve(&mut s, false, &both);
        assert_eq!(
            held(&s),
            [Held {
                data: D1.into(),
                id: 7,
                ins: None,
                del: None
            }],
            "Reject brings the old canvas back exactly"
        );
    }

    #[test]
    fn a_second_edit_takes_over_its_own_change_and_another_authors_nests() {
        let mut s = canvas("canvas", D1);
        tracking(&mut s, "Kelvin");
        set(&mut s, D2);
        set(&mut s, D3);
        let got = held(&s);
        assert_eq!(
            got.iter()
                .map(|h| (h.data.as_str(), h.ins.clone(), h.del.clone()))
                .collect::<Vec<_>>(),
            [(D1, None, some("Kelvin")), (D3, some("Kelvin"), None)],
            "one pair with the original base"
        );
        let both = revs(&mut s);
        resolve(&mut s, false, &both);
        assert_eq!(held(&s)[0].data, D1, "Reject gives D1");
        assert_eq!(held(&s).len(), 1);
        s.run("edit.undo", &json!({})).unwrap();

        s.author = "Ana".into();
        set(&mut s, D4);
        let got = held(&s);
        assert_eq!(
            got.iter()
                .map(|h| (h.data.as_str(), h.ins.clone(), h.del.clone()))
                .collect::<Vec<_>>(),
            [
                (D1, None, some("Kelvin")),
                (D3, some("Kelvin"), some("Ana")),
                (D4, some("Ana"), None)
            ],
            "Word's nested rule: Kelvin's insertion stays, deleted by Ana"
        );
        let anas: Vec<u32> = s
            .doc
            .revisions
            .iter()
            .filter(|(_, r)| r.author == "Ana")
            .map(|(k, _)| *k)
            .collect();
        resolve(&mut s, false, &anas);
        assert_eq!(
            held(&s)
                .iter()
                .map(|h| (h.data.as_str(), h.ins.clone(), h.del.clone()))
                .collect::<Vec<_>>(),
            [(D1, None, some("Kelvin")), (D3, some("Kelvin"), None)],
            "rejecting Ana's gives Kelvin's pair back"
        );
    }

    #[test]
    fn a_deleted_canvas_is_refused_and_nothing_to_do_makes_no_revision() {
        // A canvas whose run is deleted with nothing after it.
        let mut s = canvas("canvas", D1);
        tracking(&mut s, "Kelvin");
        let rid = s.doc.add_revision(ew_doc::Revision::new(
            RevisionKind::Delete,
            "Ana",
            "2026-11-09T00:00:00Z",
        ));
        let path = s.doc.para_paths(StoryRef::Body)[0].clone();
        s.doc
            .para_mut(StoryRef::Body, &path)
            .unwrap()
            .format(0, OBJ.len_utf8(), &|c| c.del = Some(rid))
            .unwrap();
        let (rev, records) = (s.rev(), s.doc.revisions.len());
        let refused = s.run("box.set", &json!({"id": 7, "data": D2}));
        assert!(
            matches!(&refused, Err(CmdError::Failed(why)) if why == DELETED),
            "{refused:?}"
        );
        assert_eq!(
            (s.rev(), s.doc.revisions.len()),
            (rev, records),
            "nothing changed"
        );
        assert_eq!(held(&s)[0].data, D1);

        // The box's own data and no size: no change, no record.
        let mut s = canvas("canvas", D1);
        tracking(&mut s, "Kelvin");
        let (rev, records) = (s.rev(), s.doc.revisions.len());
        s.run(
            "box.set",
            &json!({"id": 7, "data": D1, "fallback": format!("data:image/png;base64,{PNG2}")}),
        )
        .unwrap();
        assert_eq!(
            (s.rev(), s.doc.revisions.len()),
            (rev, records),
            "a new picture alone is no change"
        );

        // A plan chart changes in place with no record, as Word leaves a picture's resize untracked.
        let mut s = canvas("planChart", D1);
        tracking(&mut s, "Kelvin");
        let records = s.doc.revisions.len();
        set(&mut s, D2);
        assert_eq!(
            held(&s),
            [Held {
                data: D2.into(),
                id: 7,
                ins: None,
                del: None
            }]
        );
        assert_eq!(s.doc.revisions.len(), records);
    }

    #[test]
    fn the_assistant_s_canvas_edit_is_a_suggestion_and_its_next_request_takes_it_over() {
        let mut s = canvas("canvas", D1);
        let step = |data: &str| {
            vec![(
                "box.set".to_owned(),
                json!({"id": 7, "data": data, "fallback": format!("data:image/png;base64,{PNG2}")}),
            )]
        };
        let (_, made) = s.run_as("Assistant", Some("g1"), &step(D2), None).unwrap();
        assert_eq!(made.len(), 2, "two revisions: {made:?}");
        for r in &made {
            assert_eq!(s.doc.revisions[r].tag.as_deref(), Some("g1"));
        }
        s.note_ids();
        let (_, made) = s.run_as("Assistant", Some("g2"), &step(D3), None).unwrap();
        s.note_ids();
        let got = held(&s);
        assert_eq!(
            got.iter().map(|h| h.data.as_str()).collect::<Vec<_>>(),
            [D1, D3]
        );
        let path = s.doc.para_paths(StoryRef::Body)[0].clone();
        let p = s.doc.para(StoryRef::Body, &path).unwrap();
        let tags: Vec<Option<&str>> = [p.props_of_char(0).del, p.props_of_char(OBJ.len_utf8()).ins]
            .iter()
            .map(|r| r.and_then(|r| s.doc.revisions[&r].tag.as_deref()))
            .collect();
        assert_eq!(
            tags,
            [Some("g2"), Some("g2")],
            "both records are the later call's"
        );
        assert_eq!(made.len(), 2);
        assert!(
            !s.doc.settings.track_changes,
            "the user's Track Changes is still off"
        );
    }
}
