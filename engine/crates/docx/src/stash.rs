//! The part that carries Super's own objects through a Word file (docs/plans/engine/viewport-design.md section 5.3). Word holds a
//! smart canvas or a plan chart only as the drawing or picture drawn for it, so the object rides along in docProps/super.json
//! (`STASH`), keyed by that drawing's `wp:docPr` id, with a hash of every other part: `{hash, nodes: {"<docPr id>": {type,
//! attrs}}}`. No relationship names the part, so Word leaves it alone. The objects come back only while the hash matches, so a
//! file Word (or anything else) has changed opens with Word's drawings. Each object becomes a box on its drawing (`Float::box`,
//! its kind the node's type and its data the node's attrs as JSON); writing does the reverse. A file written before the part had
//! this name holds it as docProps/easywriter.json (`OLD_STASH`, EasyWriter's export.mjs), which is still read.
//!
//! A shape the drawing's DrawingML cannot give back rides beside the nodes whole, under its own drawing id (the `wp:docPr` id
//! of a drawing, the `wps:cNvPr` id of a group's or a canvas's member): `shapes: {"<id>": {shape, opacity}}`, the opacity left
//! out at 1. Each picture such a shape names is a part of the package, and the stashed shape names it by that part's name.
use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use ew_doc::para::ObjectBox;
use ew_doc::shape::Shape;

use crate::package::Package;

/// The part's name.
pub const STASH: &str = "docProps/easywriter.json";
/// The part's name in a file written with Super's stash name, read when the file has no `STASH`.
const OLD_STASH: &str = "docProps/super.json";
/// The node types import.mjs takes from it (anything else leaves the drawing a drawing).
const KINDS: [&str; 2] = ["canvas", "planChart"];
/// Where the pictures a stashed shape names are, as the stash names them.
pub(crate) const MEDIA: &str = "word/media/";

/// What the stash part of a package kept, by drawing id.
#[derive(Default)]
pub(crate) struct Stash {
    /// Super's own objects drawn as a drawing: each becomes a box on it.
    pub(crate) boxes: HashMap<u32, Arc<ObjectBox>>,
    /// Shapes the DrawingML of their drawing does not give back.
    pub(crate) shapes: HashMap<u32, Kept>,
}

/// A shape as the stash kept it, its pictures named by their parts, and its object's opacity.
pub(crate) struct Kept {
    pub(crate) shape: Shape,
    pub(crate) opacity: f32,
}

/// SHA-256 of a package's parts but the stash under either name, in name order, each as its name, a NUL, its length in bytes, a
/// NUL and its bytes (export.mjs packageHash) → lowercase hex.
pub fn package_hash<'a>(parts: impl Iterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut list: Vec<(&str, &[u8])> = parts
        .filter(|(n, _)| ![STASH, OLD_STASH].contains(n))
        .collect();
    list.sort_by(|a, b| a.0.cmp(b.0));
    let mut h = Sha256::new();
    for (name, bytes) in list {
        h.update(format!("{name}\0{}\0", bytes.len()).as_bytes());
        h.update(bytes);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The stash part of package `pkg` read as `T`, when it is there, its `hash` is that of every other part as the stash's writer
/// left them, and it reads as `T`.
pub fn read_stash<T: DeserializeOwned>(pkg: &Package) -> Option<T> {
    #[derive(Deserialize)]
    struct Hashed {
        hash: String,
    }
    let bytes = pkg.get(STASH).or_else(|| pkg.get(OLD_STASH))?;
    let Hashed { hash } = serde_json::from_slice(bytes).ok()?;
    if hash != package_hash(pkg.parts()) {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

/// What the stash of package `pkg` kept ([`read_stash`]); nothing when it has none or another part changed.
pub(crate) fn read(pkg: &Package) -> Stash {
    let Some(stash) = read_stash::<Map<String, Value>>(pkg) else {
        return Stash::default();
    };
    let id = |id: &str| id.parse::<u32>().ok().filter(|id| *id != 0);
    let boxes = stash
        .get("nodes")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, n)| {
            let kind = n["type"].as_str().filter(|k| KINDS.contains(k))?;
            let data = n["attrs"]
                .as_object()
                .map(|a| Value::Object(a.clone()).to_string())?;
            Some((
                id(key)?,
                Arc::new(ObjectBox {
                    kind: kind.into(),
                    data,
                    ..Default::default()
                }),
            ))
        })
        .collect();
    let shapes = stash
        .get("shapes")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, kept)| {
            let shape: Shape = serde_json::from_value(kept.get("shape")?.clone()).ok()?;
            let opacity = kept
                .get("opacity")
                .and_then(Value::as_f64)
                .filter(|o| (0.0..=1.0).contains(o))
                .map_or(1.0, |o| o as f32);
            Some((id(key)?, Kept { shape, opacity }))
        })
        .collect();
    Stash { boxes, shapes }
}

/// The stash for `boxes` (drawing id → box, as written) and `shapes` (drawing id → shape as written, with its pictures named
/// by their parts, and its opacity) over package `entries`, the part to add last; None with neither.
pub(crate) fn write(
    entries: &[(String, Vec<u8>)],
    boxes: &[(String, Arc<ObjectBox>)],
    shapes: &[(String, Shape, f32)],
) -> Option<(String, Vec<u8>)> {
    if boxes.is_empty() && shapes.is_empty() {
        return None;
    }
    let nodes: Map<String, Value> = boxes
        .iter()
        .filter_map(|(id, b)| {
            let attrs = serde_json::from_str::<Value>(&b.data)
                .ok()
                .filter(Value::is_object)?;
            Some((
                id.clone(),
                serde_json::json!({"type": b.kind, "attrs": attrs}),
            ))
        })
        .collect();
    let shapes: Map<String, Value> = shapes
        .iter()
        .filter_map(|(id, shape, opacity)| {
            let mut kept = Map::new();
            kept.insert("shape".into(), serde_json::to_value(shape).ok()?);
            if *opacity < 1.0 {
                kept.insert("opacity".into(), Value::from(*opacity));
            }
            Some((id.clone(), Value::Object(kept)))
        })
        .collect();
    let hash = package_hash(entries.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    let mut stash = serde_json::json!({"hash": hash, "nodes": nodes});
    if !shapes.is_empty() {
        stash["shapes"] = Value::Object(shapes);
    }
    Some((STASH.into(), stash.to_string().into_bytes()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_export_mjs_packagehash() {
        // packageHash([['b', 'yy'], ['a', 'x'], [STASH, '{}']]) in node, with export.mjs's STASH, OLD_STASH here.
        let parts = [("b", &b"yy"[..]), ("a", &b"x"[..]), (OLD_STASH, &b"{}"[..])];
        assert_eq!(
            package_hash(parts.into_iter()),
            "c797c321d9f898365c9beee448a9d3a043a09dcafc8afdac37e79b64e7fbecf2"
        );
    }

    #[test]
    fn the_hash_leaves_out_the_stash_under_either_name() {
        // The same two parts as export.mjs's packageHash above, so the same hash.
        let hash = "c797c321d9f898365c9beee448a9d3a043a09dcafc8afdac37e79b64e7fbecf2";
        let parts = [("b", &b"yy"[..]), ("a", &b"x"[..]), (STASH, &b"{}"[..])];
        assert_eq!(package_hash(parts.into_iter()), hash);
        let both = [
            ("b", &b"yy"[..]),
            (OLD_STASH, &b"[]"[..]),
            ("a", &b"x"[..]),
            (STASH, &b"{}"[..]),
        ];
        assert_eq!(package_hash(both.into_iter()), hash);
    }
}
