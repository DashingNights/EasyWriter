use std::collections::BTreeMap;

use super::{Blocks, Deserialize, Document, IdSource, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Comment {
    pub author: String,
    pub initials: String,
    /// ISO 8601.
    pub date: String,
    /// Reply to this comment id.
    pub parent: Option<u32>,
    pub resolved: bool,
    /// `Document::parts` id of the comment text.
    pub part: u32,
    /// Word's durable id for the comment (`w16cid:durableId`, hex), kept across saves so Word
    /// keeps tracking the same comment. `None` for comments made here: the writer assigns one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub durable_id: Option<String>,
    /// The comment's UTC timestamp: from the file (`w16cex:dateUtc`, where `date` is local time),
    /// or the time EasyWriter stamped the comment with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_utc: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RevisionKind {
    #[default]
    Insert,
    Delete,
    Format,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Revision {
    pub kind: RevisionKind,
    pub author: String,
    pub date: String,
    /// A move (ECMA-376 §17.13.5.21–28): the name linking the source (an `Delete` revision,
    /// `w:moveFrom`) with the destination (an `Insert` revision, `w:moveTo`). `None` = a plain
    /// insertion or deletion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_name: Option<String>,
    /// EasyWriter: the suggestion group of an assistant's edit (docs/plans/engine/stage2b.md decision 4), so the app can show
    /// the changes one assistant call made as one suggestion; `None` on every other revision. Schema version 3. Only the
    /// engine's own form keeps it: the .docx writer leaves it out, as Word has no such attribute.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

impl Revision {
    pub fn new(kind: RevisionKind, author: impl Into<String>, date: impl Into<String>) -> Revision {
        Revision {
            kind,
            author: author.into(),
            date: date.into(),
            move_name: None,
            tag: None,
        }
    }
}

impl Document {
    /// The move name of revision `idx`, when it is one end of a move.
    pub fn move_name(&self, idx: Option<u32>) -> Option<&str> {
        idx.and_then(|i| self.revisions.get(&i))
            .and_then(|r| r.move_name.as_deref())
    }
}

/// Adds `r` to `revisions` under a key no record there has and returns it: the next number `id_source` gives when it is live, else
/// one past the largest key (0 for the first). The one place a record is added: [`Document::add_revision`] is this on the
/// document's own records, and a command that builds its records apart from the document (Compare, formatting changes) calls
/// it on the map it builds.
pub fn add_revision_to(
    revisions: &mut BTreeMap<u32, Revision>,
    id_source: &IdSource,
    r: Revision,
) -> u32 {
    let key = id_source
        .take_free(|n| revisions.contains_key(&n))
        .or_else(|| {
            super::free_id(
                revisions.keys().next_back().copied(),
                revisions.keys().copied(),
                0,
            )
        })
        .unwrap_or(u32::MAX);
    revisions.insert(key, r);
    key
}

/// Reads `revisions` as a map, or as the list schema 17 and older wrote (a record's key is its position).
pub(crate) fn read_revisions<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<u32, Revision>, D::Error> {
    struct Records;
    impl<'de> serde::de::Visitor<'de> for Records {
        type Value = BTreeMap<u32, Revision>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map of tracked-change records, or a list of them")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((key, record)) = map.next_entry::<u32, Revision>()? {
                out.insert(key, record);
            }
            Ok(out)
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some(record) = seq.next_element::<Revision>()? {
                let key = u32::try_from(out.len())
                    .map_err(|_| serde::de::Error::custom("too many tracked-change records"))?;
                out.insert(key, record);
            }
            Ok(out)
        }
    }
    d.deserialize_any(Records)
}

/// A building block (Insert › Quick Parts, AutoText…) kept in the document's glossary
/// (ECMA-376 §17.12: `w:docPart`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct BuildingBlock {
    /// The entry's name (`w:docPartPr/w:name`).
    pub name: String,
    /// Its gallery (`w:category/w:gallery`: `docParts` for Quick Parts, `autoTxt` for AutoText…).
    pub gallery: String,
    /// Its category within the gallery (`w:category/w:name`, e.g. "General").
    pub category: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The entry's identity (`w:guid`), kept as read.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub guid: String,
    /// The paragraph style it's associated with (`w:style`), kept as read.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub style: String,
    /// Its types (`w:types/w:type`: `normal`, `bbPlcHdr` for a content control's placeholder…).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    /// How it's inserted (`w:behaviors/w:behavior`: `content`, `p`, `pg`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub behaviors: Vec<String>,
    /// The content (`w:docPartBody`).
    pub blocks: Blocks,
}

/// The gallery Quick Parts saves to (`w:gallery w:val="docParts"`).
pub const QUICK_PARTS_GALLERY: &str = "docParts";

/// The AutoText gallery (`w:gallery w:val="autoTxt"`).
pub const AUTO_TEXT_GALLERY: &str = "autoTxt";
