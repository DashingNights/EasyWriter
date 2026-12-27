//! The record of a part: a piece of another file (a sheet's chart) shown live, paused or as an unlinked copy in a holder (a
//! board, a document, a deck, a workbook). The record's types and stored form, the seal rule an undo or a redo obeys, the
//! key of a part's snapshot slot, the scan that names a record's blobs, and what a cut carries between sessions.

#[cfg(any(test, feature = "test-support"))]
pub mod contract;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::iter;
use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::BlobRef;

/// The version of a cut's stored form this build writes and reads.
pub const CUT_VERSION: u32 = 1;

/// The board item type of a part, and its three registers. Inside a session a part is this item in every holder: a box's
/// canvas is opened with `state` and `view` set from the box's own map. Only a board stores them as registers, and only a
/// board uses `snap`.
pub const ITEM_TYPE: &str = "part";
/// The register of a part's state.
pub const STATE: &str = "state";
/// The register of a part's view.
pub const VIEW: &str = "view";
/// The register of a part's snapshot on a board.
pub const SNAP: &str = "snap";

/// What a part is a piece of. `Other` is a kind this build has no code for: kept, named and never drawn live.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Chart,
    Items,
    PlanView,
    Slides,
    Ticket,
    Other(Box<str>),
}

impl Kind {
    /// None for the empty string.
    pub fn parse(name: &str) -> Option<Kind> {
        match name {
            "" => None,
            "chart" => Some(Kind::Chart),
            "items" => Some(Kind::Items),
            "planView" => Some(Kind::PlanView),
            "slides" => Some(Kind::Slides),
            "ticket" => Some(Kind::Ticket),
            other => Some(Kind::Other(other.into())),
        }
    }

    /// The kind's name, as it is stored.
    pub fn as_str(&self) -> &str {
        match self {
            Kind::Chart => "chart",
            Kind::Items => "items",
            Kind::PlanView => "planView",
            Kind::Slides => "slides",
            Kind::Ticket => "ticket",
            Kind::Other(name) => name,
        }
    }
}

impl Serialize for Kind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Kind, D::Error> {
        let name = String::deserialize(deserializer)?;
        Kind::parse(&name).ok_or_else(|| D::Error::custom("a part's kind is a name, never empty"))
    }
}

/// The kinds the program names before their packages land. Each reads as `Other` until its package moves it into `Kind`.
pub const RESERVED: [&str; 6] = ["range", "table", "pivot", "section", "text", "tickets"];

/// One value of a part's key: an id or a count as a whole number, or a name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Atom {
    N(u64),
    S(Box<str>),
}

/// One member of a part's key: one atom or a list of them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeyValue {
    One(Atom),
    Many(Vec<Atom>),
}

/// A part's identity inside its source, as its kind writes it and only its kind reads it. A sheet chart's is
/// `{"chart": <chart key>, "sheet": <sheet key>}`. Members are in name order, so equal keys are equal bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Key(BTreeMap<Box<str>, KeyValue>);

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Key, D::Error> {
        let members: BTreeMap<Box<str>, KeyValue> = BTreeMap::deserialize(deserializer)?;
        Key::new(members).map_err(D::Error::custom)
    }
}

/// A key member's name was empty, `body` or `blobs`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a part's key cannot have a member named {0:?}")]
pub struct BadKey(pub Box<str>);

impl Key {
    /// The key of these members. Refuses an empty name, `body` and `blobs`, which name blob hashes in a stored record.
    pub fn new(members: impl IntoIterator<Item = (Box<str>, KeyValue)>) -> Result<Key, BadKey> {
        let mut key = BTreeMap::new();
        for (name, value) in members {
            if matches!(&*name, "" | "body" | "blobs") {
                return Err(BadKey(name));
            }
            key.insert(name, value);
        }
        Ok(Key(key))
    }

    /// The member named `name`.
    pub fn get(&self, name: &str) -> Option<&KeyValue> {
        self.0.get(name)
    }

    /// A member that is one whole number.
    pub fn n(&self, name: &str) -> Option<u64> {
        match self.get(name) {
            Some(KeyValue::One(Atom::N(n))) => Some(*n),
            _ => None,
        }
    }

    /// A member that is one name.
    pub fn s(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(KeyValue::One(Atom::S(s))) => Some(s),
            _ => None,
        }
    }
}

/// A part: its kind and its key inside its source.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartRef {
    pub kind: Kind,
    pub key: Key,
}

/// An organisation's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrgRef(pub uuid::Uuid);

/// A file's id: its drafts row, which a rename and a move keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileRef(pub uuid::Uuid);

/// Where a Linked or a Paused part comes from. `org` is the organisation the source was in when the part was made: a hint
/// for the open, which the server's answer overrides. Nothing compares it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRef {
    pub org: OrgRef,
    pub file: FileRef,
    pub part: PartRef,
}

/// Milliseconds since 1970-01-01T00:00:00Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Moment(pub u64);

/// The product whose engine form a cut's bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutForm {
    Document,
    Sheet,
    Deck,
    Board,
    Plan,
}

/// A pointer at a cut: the part as a small file of its product, stored as one blob.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "CutRefForm")]
pub struct CutRef {
    pub v: u32,
    pub kind: Kind,
    pub format: CutForm,
    /// The source's seq the cut was read at. 0 for content a visit landed, which has no source.
    pub seq: u64,
    pub taken: Moment,
    /// The cut's bytes.
    pub body: BlobRef,
    /// Every other blob the bytes name: sorted, distinct, without `body`.
    pub blobs: Vec<BlobRef>,
}

impl CutRef {
    /// `body`, then `blobs`.
    pub fn hashes(&self) -> impl Iterator<Item = &BlobRef> {
        iter::once(&self.body).chain(&self.blobs)
    }

    /// Whether this build reads the cut's form: `v` is `CUT_VERSION`.
    pub fn readable(&self) -> bool {
        self.v == CUT_VERSION
    }
}

/// `CutRef` as it is read: the same fields, refusing an unknown member.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CutRefForm {
    v: u32,
    kind: Kind,
    format: CutForm,
    seq: u64,
    taken: Moment,
    body: BlobRef,
    blobs: Vec<BlobRef>,
}

impl TryFrom<CutRefForm> for CutRef {
    type Error = &'static str;

    fn try_from(form: CutRefForm) -> Result<CutRef, &'static str> {
        let CutRefForm {
            v,
            kind,
            format,
            seq,
            taken,
            body,
            blobs,
        } = form;
        if !iter::once(&body)
            .chain(&blobs)
            .all(|blob| BlobRef::is_hash(&blob.0))
        {
            return Err("a blob is 64 lowercase hex digits");
        }
        Ok(CutRef {
            v,
            kind,
            format,
            seq,
            taken,
            blobs: other_blobs(&body, blobs),
            body,
        })
    }
}

fn other_blobs(body: &BlobRef, mut named: Vec<BlobRef>) -> Vec<BlobRef> {
    named.sort();
    named.dedup();
    named.retain(|blob| blob != body);
    named
}

/// A Paused state's cut was of another kind than its source.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a paused part's cut is of another kind than its source")]
pub struct BadState;

/// Where a part's content comes from now.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "lowercase", try_from = "StateForm")]
pub enum State {
    Linked {
        source: SourceRef,
    },
    /// `at` is when the person paused; `cut.taken` is when its content was read. They differ when the source could not be
    /// read.
    Paused {
        source: SourceRef,
        at: Moment,
        cut: CutRef,
    },
    /// `sealed`: the copy was edited. Set by a visit's first landing and never cleared.
    Unlinked {
        content: CutRef,
        sealed: bool,
    },
}

/// `State` as it is read: the same three variants, internally tagged by `is`, refusing an unknown member.
#[derive(Deserialize)]
#[serde(tag = "is", rename_all = "lowercase", deny_unknown_fields)]
enum StateForm {
    Linked {
        source: SourceRef,
    },
    Paused {
        source: SourceRef,
        at: Moment,
        cut: CutRef,
    },
    Unlinked {
        content: CutRef,
        sealed: bool,
    },
}

impl TryFrom<StateForm> for State {
    type Error = BadState;

    /// Refuses a Paused form whose `cut.kind` is not `source.part.kind`.
    fn try_from(form: StateForm) -> Result<State, BadState> {
        Ok(match form {
            StateForm::Linked { source } => State::Linked { source },
            StateForm::Paused { source, at, cut } => {
                if cut.kind != source.part.kind {
                    return Err(BadState);
                }
                State::Paused { source, at, cut }
            }
            StateForm::Unlinked { content, sealed } => State::Unlinked { content, sealed },
        })
    }
}

impl State {
    /// The part's kind: its source's, or its content's once unlinked.
    pub fn kind(&self) -> &Kind {
        match self {
            State::Linked { source } | State::Paused { source, .. } => &source.part.kind,
            State::Unlinked { content, .. } => &content.kind,
        }
    }

    /// The part's source. None once unlinked.
    pub fn source(&self) -> Option<&SourceRef> {
        match self {
            State::Linked { source } | State::Paused { source, .. } => Some(source),
            State::Unlinked { .. } => None,
        }
    }

    /// Whether the state is an edited copy.
    pub fn is_sealed(&self) -> bool {
        matches!(self, State::Unlinked { sealed: true, .. })
    }

    /// The hashes the state names: a paused cut's or the content's. None for Linked.
    pub fn hashes(&self) -> impl Iterator<Item = &BlobRef> {
        let cut = match self {
            State::Linked { .. } => None,
            State::Paused { cut, .. } => Some(cut),
            State::Unlinked { content, .. } => Some(content),
        };
        cut.into_iter().flat_map(CutRef::hashes)
    }

    /// None for a value this build cannot read. It is `serde_json::from_value`, so it refuses what every other reader refuses.
    pub fn read(value: &Value) -> Option<State> {
        State::deserialize(value).ok()
    }

    /// The state as a stored value.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// A part's display options. Never its content. A kind that needs an option adds a field here in its own package, with a
/// serde default that is left out of the stored form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct View {
    /// Stay live when this part is drawn inside another part.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
    /// A plan view's look. None is `PlanLook::default()`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanLook>,
    /// A ticket's look. None is `TicketLook::default()`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<TicketLook>,
}

impl View {
    /// None for a value this build cannot read. An absent value is the default view.
    pub fn read(value: Option<&Value>) -> Option<View> {
        match value {
            None => Some(View::default()),
            Some(value) => View::deserialize(value).ok(),
        }
    }

    /// The view as a stored value.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// The plan view's look, the default one when the view has none.
    pub fn plan_look(&self) -> PlanLook {
        self.plan.clone().unwrap_or_default()
    }

    /// The ticket's look, the default one when the view has none.
    pub fn ticket_look(&self) -> TicketLook {
        self.ticket.clone().unwrap_or_default()
    }
}

/// Which view of a plan a part shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanShow {
    Timeline,
    Board,
    List,
}

/// A plan view's look.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanLook {
    pub show: PlanShow,
    /// The whole chart's width in CSS px, the row header included. Read as no less than 200 and no more than 4,000.
    pub width: u32,
    /// The most ticket rows drawn, from 1 to 60. Missing means 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    /// The view's options in super-plan's saved-view form. A key that is missing means its default.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub options: serde_json::Map<String, Value>,
}

impl Default for PlanLook {
    /// The timeline, 624 px wide (the Letter text column), 60 rows and no options.
    fn default() -> PlanLook {
        PlanLook {
            show: PlanShow::Timeline,
            width: 624,
            rows: None,
            options: serde_json::Map::new(),
        }
    }
}

impl PlanLook {
    /// `width` as it is read: from 200 to 4,000.
    pub fn width_read(&self) -> u32 {
        self.width.clamp(200, 4000)
    }

    /// `rows` as it is read: 60 when missing, from 1 to 60.
    pub fn rows_read(&self) -> u32 {
        self.rows.unwrap_or(60).clamp(1, 60)
    }
}

/// A board lane's narrowest, in CSS px.
pub const LANE_MIN_W: f64 = 156.0;
/// Between two board lanes, in CSS px.
pub const LANE_GAP: f64 = 9.75;

/// How many lanes a board `width` px wide holds, each at least `LANE_MIN_W` wide with `LANE_GAP` between.
pub fn lanes_held(width: u32) -> u32 {
    ((f64::from(width) + LANE_GAP) / (LANE_MIN_W + LANE_GAP)).floor() as u32
}

/// A field a ticket part can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TicketField {
    Number,
    Title,
    Status,
    Priority,
    Dates,
    Description,
    Checklist,
}

impl TicketField {
    pub const ALL: [TicketField; 7] = [
        TicketField::Number,
        TicketField::Title,
        TicketField::Status,
        TicketField::Priority,
        TicketField::Dates,
        TicketField::Description,
        TicketField::Checklist,
    ];
}

/// A ticket part's look.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TicketLook {
    /// The card's width in CSS px. Read as no less than 200 and no more than 4,000.
    pub width: u32,
    /// The fields the card leaves out.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hide: BTreeSet<TicketField>,
}

impl Default for TicketLook {
    /// 624 px wide (the Letter text column), every field shown.
    fn default() -> TicketLook {
        TicketLook {
            width: 624,
            hide: BTreeSet::new(),
        }
    }
}

impl TicketLook {
    /// `width` as it is read: from 200 to 4,000.
    pub fn width_read(&self) -> u32 {
        self.width.clamp(200, 4000)
    }

    /// Whether the card shows `field`. A ticket part shows at least one field, so a look that hides all seven shows all seven.
    pub fn shows(&self, field: TicketField) -> bool {
        !self.hide.contains(&field) || self.hide.len() == TicketField::ALL.len()
    }

    pub fn only_description(&self) -> bool {
        self.shows(TicketField::Description)
            && TicketField::ALL
                .into_iter()
                .all(|f| f == TicketField::Description || !self.shows(f))
    }
}

/// What a plan view's cut reads of its view: `show`, the row cap as read, the five filters as the options hold them, null for a
/// missing key, and for a board the lanes its width holds. In this member order.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PlanCut {
    pub show: PlanShow,
    pub rows: u32,
    pub columns: Value,
    pub labels: Value,
    pub priority: Value,
    #[serde(rename = "hideDone")]
    pub hide_done: Value,
    #[serde(rename = "doneWithinDays")]
    pub done_within_days: Value,
    /// How many lanes a board's width holds (`lanes_held`), as they decide which columns its cut keeps. None for a timeline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lanes: Option<u32>,
}

/// The members of `view` that a cut of `kind` reads. None for a kind whose cut reads no view.
pub fn cut_view(kind: &Kind, view: &View) -> Option<PlanCut> {
    if *kind != Kind::PlanView {
        return None;
    }
    let look = view.plan_look();
    let option = |key: &str| look.options.get(key).cloned().unwrap_or(Value::Null);
    Some(PlanCut {
        show: look.show,
        rows: look.rows_read(),
        columns: option("columns"),
        labels: option("labels"),
        priority: option("priority"),
        hide_done: option("hideDone"),
        done_within_days: option("doneWithinDays"),
        lanes: (look.show == PlanShow::Board).then(|| lanes_held(look.width_read())),
    })
}

/// A part's record.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coupled {
    #[serde(default)]
    pub view: View,
    pub state: State,
}

impl Coupled {
    /// The part's kind, read from its state.
    pub fn kind(&self) -> &Kind {
        self.state.kind()
    }

    /// The key of the slot a Linked part's snapshot is in. None while Paused or Unlinked: the slot is not read then.
    pub fn slot(&self) -> Option<SlotKey> {
        match &self.state {
            State::Linked { source } => Some(slot_key(source, &self.view)),
            State::Paused { .. } | State::Unlinked { .. } => None,
        }
    }
}

/// What a snapshot is of: 32 lowercase hex digits.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SlotKey(Box<str>);

/// What `slot_key` hashes, in this member order.
#[derive(Serialize)]
struct Of<'a> {
    file: &'a FileRef,
    part: &'a PartRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<PlanCut>,
}

/// The key of the slot that holds the snapshot of `source` as `view` shows it: the first 32 hex digits of the SHA-256 of
/// the compact JSON `{"file": <file>, "part": <part>}`, written from a private struct with those two fields in that order.
/// A plan view's key also hashes what its cut reads of `view` (`cut_view`) as a third member, `view`; no other kind's does.
pub fn slot_key(source: &SourceRef, view: &View) -> SlotKey {
    let of = Of {
        file: &source.file,
        part: &source.part,
        view: cut_view(&source.part.kind, view),
    };
    let mut hex = BlobRef::of(&serde_json::to_vec(&of).unwrap_or_default()).0;
    hex.truncate(32);
    SlotKey(hex.into())
}

/// A snapshot slot's value where the slot is a register of the part's own item (a board).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snap {
    pub of: SlotKey,
    pub cut: CutRef,
}

impl Snap {
    /// None for a value this build cannot read.
    pub fn read(value: &Value) -> Option<Snap> {
        Snap::deserialize(value).ok()
    }

    /// The slot as a stored value.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// The snapshot to draw for `record` on a board: the register's cut when it is of this record's source. None for any other.
pub fn snap_of<'a>(record: &Coupled, snap: Option<&'a Snap>) -> Option<&'a CutRef> {
    let of = record.slot()?;
    snap.filter(|snap| snap.of == of).map(|snap| &snap.cut)
}

/// The snapshot to draw for `record` where slots are a map by key (a document, a deck, a workbook).
pub fn snap_in<'a>(record: &Coupled, snaps: &'a BTreeMap<SlotKey, CutRef>) -> Option<&'a CutRef> {
    snaps.get(&record.slot()?)
}

/// Which of two values an undo or a redo writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// The value as it is now: the press writes nothing here.
    Now,
    Wanted,
}

/// What an undo or a redo may write over a part's state. `now` is the state as the pressing replica holds it; `wanted` is
/// what the step would write.
pub fn keep(now: &State, wanted: &State) -> Keep {
    if now.is_sealed() && !wanted.is_sealed() {
        Keep::Now
    } else {
        Keep::Wanted
    }
}

/// Why a press was spent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The seal rule refused the step's change of a part's state.
    Sealed,
    /// The step's change was to a part this build cannot read.
    Unread,
}

/// Every blob hash a `state` or a `snap` value names, read by member name, so a value a newer build wrote is still named.
/// Each hash is given once per place it stands.
pub fn names(value: &Value, out: &mut dyn FnMut(&str)) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                match (name.as_str(), member) {
                    ("body", Value::String(text)) if BlobRef::is_hash(text) => out(text),
                    ("blobs", Value::Array(items)) => {
                        for item in items {
                            match item {
                                Value::String(text) if BlobRef::is_hash(text) => out(text),
                                other => names(other, out),
                            }
                        }
                    }
                    _ => names(member, out),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                names(item, out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// The slot keys a holder's form keeps, from the stored `state` and `view` of every part it holds. None when one of them
/// cannot be read by this build: that part's key is unknown here, so the form keeps every entry.
pub fn slots<'a>(
    records: impl IntoIterator<Item = (&'a Value, Option<&'a Value>)>,
) -> Option<BTreeSet<SlotKey>> {
    let mut keys = BTreeSet::new();
    for (state, view) in records {
        let record = Coupled {
            view: View::read(view)?,
            state: State::read(state)?,
        };
        keys.extend(record.slot());
    }
    Some(keys)
}

/// The scale at which a part of `natural` size is drawn in a `frame`: fitted inside it, top left, keeping its shape.
/// 1.0 when either size has no area.
pub fn fit(natural: (f64, f64), frame: (f64, f64)) -> f64 {
    let has_area = |(w, h): (f64, f64)| w > 0.0 && h > 0.0;
    if has_area(natural) && has_area(frame) {
        (frame.0 / natural.0).min(frame.1 / natural.1)
    } else {
        1.0
    }
}

/// Whether a part of `kind` takes the height of its content at its box's width, whatever its box's height: a ticket.
pub fn grows(kind: &Kind) -> bool {
    *kind == Kind::Ticket
}

/// The frame a part of `kind` in a `w` by `h` box is fitted to by [`fit`]: the box, or for a part that [`grows`] the box's width
/// with no bound on its height, so it is drawn at the box's width and its content's height.
pub fn fit_frame(kind: &Kind, (w, h): (f64, f64)) -> (f64, f64) {
    if grows(kind) {
        (w, f64::INFINITY)
    } else {
        (w, h)
    }
}

/// When a cut is taken: the source's seq and the time. The engine reads no clock, so the caller gives both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutAt {
    pub seq: u64,
    pub taken: Moment,
}

/// A cut with its bytes, as a kind makes it and a holder stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub cut: CutRef,
    pub bytes: Vec<u8>,
    /// The bytes of the blobs in `cut.blobs` that the source held. A holder puts these before it names them.
    pub media: BTreeMap<BlobRef, Arc<Vec<u8>>>,
}

impl Cut {
    /// `body` is `BlobRef::of(&bytes)`; `named` is every other hash the bytes name.
    pub fn new(
        kind: Kind,
        format: CutForm,
        at: CutAt,
        bytes: Vec<u8>,
        named: Vec<BlobRef>,
        media: BTreeMap<BlobRef, Arc<Vec<u8>>>,
    ) -> Cut {
        let body = BlobRef::of(&bytes);
        let blobs = other_blobs(&body, named);
        Cut {
            cut: CutRef {
                v: CUT_VERSION,
                kind,
                format,
                seq: at.seq,
                taken: at.taken,
                body,
                blobs,
            },
            bytes,
            media,
        }
    }
}

/// A part that was found: its natural size in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub w: f64,
    pub h: f64,
}

/// Why a part cannot be read in its model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoPart {
    #[error("the part is no longer in its file")]
    Gone,
    #[error("the part's key is not one its kind writes")]
    BadKey,
    #[error("this EasyWriter has no code for the part's kind")]
    NoKind,
}
