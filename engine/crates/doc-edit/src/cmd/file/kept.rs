//! What a document keeps through every save and Super cannot edit, by kind (`file.kept`), and the removal of one kind of it
//! (`file.clearKept`).

use std::collections::BTreeSet;

use ew_doc::graphic::GraphicKind;
use ew_doc::para::OBJ;
use ew_doc::{Document, InlineObject, Pos};
use serde_json::{Value, json};

use crate::cmd::tools::inspect;
use crate::{CmdError, CmdResult, Session, p};

/// A kind of kept content, as the open notice lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// An OLE object, an embedded or linked file, other than a control.
    Embedded,
    /// An ActiveX control or a form control.
    Controls,
    /// A SmartArt graphic Super cannot edit.
    SmartArt,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Embedded, Kind::Controls, Kind::SmartArt];

    fn id(self) -> &'static str {
        match self {
            Kind::Embedded => "embedded",
            Kind::Controls => "controls",
            Kind::SmartArt => "smartArt",
        }
    }

    /// The kind `object` is; None for one Super edits or the notice does not list (a signature line, a chart, ink).
    fn of(object: &InlineObject) -> Option<Kind> {
        match object {
            // A kept OLE object's markup is its `w:object` (ECMA-376 Part 1 17.3.3.19), and a control's holds a `w:control`
            // (17.3.3.6).
            InlineObject::Image { ole: Some(ole), .. } if ole.xml.starts_with("<w:object ") => {
                Some(if ole.xml.contains("<w:control ") {
                    Kind::Controls
                } else {
                    Kind::Embedded
                })
            }
            InlineObject::Graphic { graphic, .. }
                if graphic.kind == GraphicKind::Diagram && graphic.smart_art.is_none() =>
            {
                Some(Kind::SmartArt)
            }
            _ => None,
        }
    }
}

/// Every kept item of the document with its place, story by story, each in reading order.
fn items(doc: &Document) -> Vec<(Kind, Pos)> {
    let mut out = Vec::new();
    for story in inspect::all_stories(doc) {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else {
                continue;
            };
            for off in p.object_offsets() {
                if let Some(kind) = p.object_at(off).and_then(Kind::of) {
                    out.push((
                        kind,
                        Pos {
                            story,
                            path: path.clone(),
                            off,
                        },
                    ));
                }
            }
        }
    }
    out
}

/// `{kinds: [{kind, count, pages?}]}`: each kind the document holds, in `Kind::ALL`'s order, with how many items. `pages`, from 1,
/// is there once the layout has settled and places every item of the kind.
pub(super) fn list(s: &mut Session, _: &Value) -> CmdResult {
    let items = items(&s.doc);
    let layout = s.layout();
    let settled = layout.settled();
    let kinds: Vec<Value> = Kind::ALL
        .into_iter()
        .filter_map(|kind| {
            let at: Vec<&Pos> = items
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, at)| at)
                .collect();
            if at.is_empty() {
                return None;
            }
            let mut entry = json!({"kind": kind.id(), "count": at.len()});
            let pages: Option<BTreeSet<usize>> = settled
                .then(|| {
                    at.iter()
                        .map(|at| layout.page_of(at).map(|page| page + 1))
                        .collect()
                })
                .flatten();
            if let Some(pages) = pages {
                entry["pages"] = json!(pages);
            }
            Some(entry)
        })
        .collect();
    Ok(json!({"kinds": kinds}))
}

/// Deletes every item of kind `{kind}` from every story; `{cleared}` is how many. Refused while the document tracks changes, as the
/// items would go with no revision to show for it.
pub(super) fn clear(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "kind")?;
    let kind = Kind::ALL
        .into_iter()
        .find(|k| k.id() == id)
        .ok_or_else(|| {
            CmdError::Params(format!(
                "`kind` is embedded, controls or smartArt, not {id}"
            ))
        })?;
    if s.doc.settings.track_changes {
        return Err(CmdError::Disabled(
            "stop tracking changes before clearing content EasyWriter does not support".into(),
        ));
    }
    let at: Vec<Pos> = items(&s.doc)
        .into_iter()
        .filter(|(k, _)| *k == kind)
        .map(|(_, at)| at)
        .collect();
    // Last first, so the offsets before each stay where they were.
    for at in at.iter().rev() {
        s.doc
            .para_mut(at.story, &at.path)?
            .delete(at.off, at.off + OBJ.len_utf8())?;
    }
    s.clamp_selection();
    Ok(json!({"cleared": at.len()}))
}
