#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a case that cannot go on fails the test there"
)]

use std::collections::BTreeSet;
use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use super::{
    Atom, CUT_VERSION, Coupled, CutForm, CutRef, FileRef, Key, KeyValue, Kind, Moment, OrgRef,
    PartRef, SlotKey, Snap, SourceRef, State, View, names, slot_key, slots,
};
use crate::BlobRef;

/// The SHA-256 of `cut`, from Python's hashlib.
const BODY: &str = "378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633";
/// The SHA-256 of `picture`, from Python's hashlib.
const PICTURE: &str = "2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97";
/// The first 32 hex digits of the SHA-256 of the fixture's 99 key bytes, from Python's hashlib.
const SLOT: &str = "6c5c426ae2617cc02de8df15d7d643a9";
const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

const LINKED: &str = r#"{"is":"linked","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f1","part":{"kind":"chart","key":{"chart":2,"sheet":3}}}}"#;
const PAUSED: &str = r#"{"is":"paused","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f1","part":{"kind":"chart","key":{"chart":2,"sheet":3}}},"at":1795910460000,"cut":{"v":1,"kind":"chart","format":"sheet","seq":41,"taken":1795910400000,"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"]}}"#;
const UNLINKED: &str = r#"{"is":"unlinked","content":{"v":1,"kind":"chart","format":"sheet","seq":41,"taken":1795910400000,"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"]},"sealed":true}"#;
const SNAP: &str = r#"{"of":"6c5c426ae2617cc02de8df15d7d643a9","cut":{"v":1,"kind":"chart","format":"sheet","seq":41,"taken":1795910400000,"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"]}}"#;
const VIEW_DEFAULT: &str = "{}";
const VIEW_LIVE: &str = r#"{"live":true}"#;
const COUPLED: &str = r#"{"view":{"live":true},"state":{"is":"linked","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f1","part":{"kind":"chart","key":{"chart":2,"sheet":3}}}}}"#;
/// The Paused state as a board form writes it: a `Value`'s members are in name order.
const PAUSED_BY_NAME: &str = r#"{"at":1795910460000,"cut":{"blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"],"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","format":"sheet","kind":"chart","seq":41,"taken":1795910400000,"v":1},"is":"paused","source":{"file":"00000000-0000-0000-0000-0000000000f1","org":"00000000-0000-0000-0000-0000000000a1","part":{"key":{"chart":2,"sheet":3},"kind":"chart"}}}"#;

fn source() -> SourceRef {
    let key = Key::new([
        ("chart".into(), KeyValue::One(Atom::N(2))),
        ("sheet".into(), KeyValue::One(Atom::N(3))),
    ])
    .expect("a chart's key has no reserved member");
    SourceRef {
        org: OrgRef(Uuid::from_u128(0xa1)),
        file: FileRef(Uuid::from_u128(0xf1)),
        part: PartRef {
            kind: Kind::Chart,
            key,
        },
    }
}

/// Taken 2026-11-29T00:00:00Z.
fn cut() -> CutRef {
    CutRef {
        v: CUT_VERSION,
        kind: Kind::Chart,
        format: CutForm::Sheet,
        seq: 41,
        taken: Moment(1_795_910_400_000),
        body: BlobRef::of(b"cut"),
        blobs: vec![BlobRef::of(b"picture")],
    }
}

fn linked() -> State {
    State::Linked { source: source() }
}

/// Paused one minute after the cut was taken.
fn paused() -> State {
    State::Paused {
        source: source(),
        at: Moment(1_795_910_460_000),
        cut: cut(),
    }
}

fn unlinked() -> State {
    State::Unlinked {
        content: cut(),
        sealed: true,
    }
}

fn snap() -> Snap {
    Snap {
        of: slot_key(&source(), &View::default()),
        cut: cut(),
    }
}

fn live() -> View {
    View { live: true }
}

fn parsed(line: &str) -> Value {
    serde_json::from_str(line).expect("a pinned line is JSON")
}

fn with_member(mut value: Value, at: &str) -> Value {
    match value.pointer_mut(at) {
        Some(Value::Object(members)) => {
            members.insert("note".into(), Value::from(1));
        }
        other => panic!("{at} is no object of the value: {other:?}"),
    }
    value
}

fn with_value(mut value: Value, at: &str, new: Value) -> Value {
    *value
        .pointer_mut(at)
        .expect("the pointer names a value of the line") = new;
    value
}

fn pinned<T: Serialize + DeserializeOwned + PartialEq + Debug>(name: &str, value: &T, line: &str) {
    assert_eq!(
        serde_json::to_string(value).expect("a typed value writes"),
        line,
        "{name} writes the pinned line"
    );
    assert_eq!(
        serde_json::from_str::<T>(line).ok().as_ref(),
        Some(value),
        "{name}'s line reads back to the value"
    );
}

#[test]
fn each_value_writes_its_pinned_line_and_reads_back() {
    pinned("Linked", &linked(), LINKED);
    pinned("Paused", &paused(), PAUSED);
    pinned("Unlinked, sealed", &unlinked(), UNLINKED);
    pinned("Snap", &snap(), SNAP);
    pinned("the default View", &View::default(), VIEW_DEFAULT);
    pinned("the live View", &live(), VIEW_LIVE);
    let coupled = Coupled {
        view: live(),
        state: linked(),
    };
    pinned("Coupled", &coupled, COUPLED);

    for (name, state, line) in [
        ("Linked", linked(), LINKED),
        ("Paused", paused(), PAUSED),
        ("Unlinked", unlinked(), UNLINKED),
    ] {
        assert_eq!(
            State::read(&parsed(line)),
            Some(state),
            "{name}'s line reads through State::read as through its text"
        );
    }
    assert_eq!(
        Snap::read(&parsed(SNAP)),
        Some(snap()),
        "the Snap line reads through Snap::read"
    );
    assert_eq!(
        View::read(Some(&parsed(VIEW_LIVE))),
        Some(live()),
        "the live view reads through View::read"
    );
    assert_eq!(
        View::read(None),
        Some(View::default()),
        "an absent view is the default view"
    );
}

#[test]
fn a_board_form_writes_a_state_in_name_order_and_it_reads_the_same() {
    let paused = paused();
    assert_eq!(
        serde_json::to_string(&paused.to_value()).expect("a value writes"),
        PAUSED_BY_NAME,
        "to_value prints the name-ordered line"
    );
    assert_eq!(
        State::read(&parsed(PAUSED_BY_NAME)),
        State::read(&parsed(PAUSED)),
        "both orders read to one value"
    );
    assert_eq!(
        State::read(&parsed(PAUSED_BY_NAME)),
        Some(paused),
        "the name-ordered line reads to the Paused state"
    );
}

fn reads_state(value: &Value) -> bool {
    State::read(value).is_some()
}

fn reads_snap(value: &Value) -> bool {
    Snap::read(value).is_some()
}

fn reads_view(value: &Value) -> bool {
    View::read(Some(value)).is_some()
}

fn reads_coupled(value: &Value) -> bool {
    serde_json::from_str::<Coupled>(&value.to_string()).is_ok()
}

#[test]
fn every_level_refuses_a_member_it_does_not_know() {
    let levels: [(&str, &str, &str, fn(&Value) -> bool); 15] = [
        ("Linked", LINKED, "", reads_state),
        ("Linked", LINKED, "/source", reads_state),
        ("Linked", LINKED, "/source/part", reads_state),
        ("Paused", PAUSED, "", reads_state),
        ("Paused", PAUSED, "/source", reads_state),
        ("Paused", PAUSED, "/source/part", reads_state),
        ("Unlinked", UNLINKED, "", reads_state),
        ("Snap", SNAP, "", reads_snap),
        ("the live View", VIEW_LIVE, "", reads_view),
        ("the default View", VIEW_DEFAULT, "", reads_view),
        ("Coupled", COUPLED, "", reads_coupled),
        ("Coupled", COUPLED, "/view", reads_coupled),
        ("Coupled", COUPLED, "/state", reads_coupled),
        ("Coupled", COUPLED, "/state/source", reads_coupled),
        ("Coupled", COUPLED, "/state/source/part", reads_coupled),
    ];
    for (name, line, at, reads) in levels {
        assert!(reads(&parsed(line)), "{name}'s line reads");
        assert!(
            !reads(&with_member(parsed(line), at)),
            "{name} with one unknown member at `{at}` is refused"
        );
    }
}

#[test]
fn a_paused_cut_of_another_kind_than_its_source_is_refused() {
    let range = with_value(parsed(PAUSED), "/cut/kind", Value::from("range"));
    assert_eq!(
        State::read(&range),
        None,
        "State::read refuses a chart paused at a range's cut"
    );
    let coupled = serde_json::json!({ "view": {}, "state": range });
    assert!(
        !reads_coupled(&coupled),
        "a Coupled that holds it is refused"
    );
}

#[test]
fn a_kind_this_build_has_no_code_for_reads_as_other() {
    assert_eq!(
        serde_json::from_str::<PartRef>(r#"{"kind":"gantt2","key":{}}"#).ok(),
        Some(PartRef {
            kind: Kind::Other("gantt2".into()),
            key: Key::default(),
        }),
        "an unknown kind reads as Other"
    );
}

#[test]
fn a_key_member_that_would_name_a_hash_is_refused() {
    let key = |line: &str| serde_json::from_str::<Key>(line).ok();
    let in_state = |line: &str| {
        State::read(&with_value(
            parsed(LINKED),
            "/source/part/key",
            parsed(line),
        ))
    };
    let allowed = Key::new([("n".into(), KeyValue::One(Atom::N(1)))]).expect("`n` is a key's name");
    assert_eq!(
        key(r#"{"n":1}"#),
        Some(allowed),
        "a key of other names reads"
    );
    assert!(
        in_state(r#"{"n":1}"#).is_some(),
        "a state whose key has other names reads"
    );
    for name in ["body", "blobs", ""] {
        let line = format!(r#"{{"{name}":1}}"#);
        assert_eq!(key(&line), None, "a key member named {name:?} is refused");
        assert_eq!(
            in_state(&line),
            None,
            "a state whose key has a member named {name:?} is refused"
        );
    }
}

fn read_in_each(cut: &Value) -> [(&'static str, Option<CutRef>); 4] {
    let paused = State::read(&with_value(parsed(PAUSED), "/cut", cut.clone()));
    let unlinked = State::read(&with_value(parsed(UNLINKED), "/content", cut.clone()));
    let snap = Snap::read(&with_value(parsed(SNAP), "/cut", cut.clone()));
    [
        ("alone", serde_json::from_value(cut.clone()).ok()),
        (
            "in a Paused state",
            match paused {
                Some(State::Paused { cut, .. }) => Some(cut),
                _ => None,
            },
        ),
        (
            "in an Unlinked state",
            match unlinked {
                Some(State::Unlinked { content, .. }) => Some(content),
                _ => None,
            },
        ),
        ("in a Snap", snap.map(|snap| snap.cut)),
    ]
}

fn cut_value() -> Value {
    parsed(SNAP)
        .pointer("/cut")
        .cloned()
        .expect("the Snap line holds a cut")
}

#[test]
fn a_cut_whose_hash_is_not_one_is_refused_wherever_it_is_read() {
    for (holder, read) in read_in_each(&cut_value()) {
        assert_eq!(read, Some(cut()), "the fixture's cut reads {holder}");
    }
    let not_hashes = [
        Value::from(BODY.to_uppercase()),
        Value::from(&BODY[..63]),
        Value::from(1),
    ];
    for not_hash in not_hashes {
        for at in ["/body", "/blobs/0"] {
            let value = with_value(cut_value(), at, not_hash.clone());
            for (holder, read) in read_in_each(&value) {
                assert_eq!(
                    read, None,
                    "a cut with {not_hash} at `{at}` is refused {holder}"
                );
            }
        }
    }
    for (holder, read) in read_in_each(&with_member(cut_value(), "")) {
        assert_eq!(
            read, None,
            "a cut with an unknown member is refused {holder}"
        );
    }
}

#[test]
fn a_cut_reads_its_blobs_sorted_distinct_and_without_its_body() {
    let unordered = with_value(cut_value(), "/blobs", serde_json::json!([PICTURE, ZEROS]));
    let sorted = CutRef {
        blobs: vec![BlobRef(ZEROS.into()), BlobRef(PICTURE.into())],
        ..cut()
    };
    for (holder, read) in read_in_each(&unordered) {
        assert_eq!(
            read.as_ref(),
            Some(&sorted),
            "unordered blobs read in order {holder}"
        );
    }
    let repeated = with_value(
        cut_value(),
        "/blobs",
        serde_json::json!([PICTURE, BODY, PICTURE]),
    );
    for (holder, read) in read_in_each(&repeated) {
        assert_eq!(
            read,
            Some(cut()),
            "a repeated hash and a copy of the body read as the one other hash {holder}"
        );
    }
}

fn named(value: &Value) -> Vec<String> {
    let mut found = Vec::new();
    names(value, &mut |hash| found.push(hash.to_owned()));
    found.sort();
    found
}

#[test]
fn names_finds_the_hashes_of_each_line() {
    assert_eq!(
        named(&parsed(PAUSED)),
        [PICTURE, BODY],
        "the Paused line names both"
    );
    assert_eq!(
        named(&parsed(UNLINKED)),
        [PICTURE, BODY],
        "the Unlinked line names both"
    );
    assert_eq!(
        named(&parsed(SNAP)),
        [PICTURE, BODY],
        "the Snap line names both"
    );
    assert!(
        named(&parsed(LINKED)).is_empty(),
        "the Linked line names none"
    );
}

#[test]
fn the_fixture_has_the_pinned_slot_key_and_slots_reads_it_from_the_lines() {
    let key = SlotKey(SLOT.into());
    assert_eq!(
        slot_key(&source(), &View::default()),
        key,
        "the fixture's slot key is the hash of its 99 key bytes"
    );
    let linked = parsed(LINKED);
    let paused = parsed(PAUSED);
    let unread = with_member(parsed(LINKED), "");
    assert_eq!(
        slots([(&linked, None)]),
        Some(BTreeSet::from([key])),
        "a Linked part keeps its slot"
    );
    assert_eq!(
        slots([(&paused, None)]),
        Some(BTreeSet::new()),
        "a Paused part keeps none"
    );
    assert_eq!(
        slots([(&unread, None)]),
        None,
        "a state this build cannot read keeps every slot"
    );
}

fn sorted<'a>(hashes: impl Iterator<Item = &'a BlobRef>) -> Vec<String> {
    let mut hex: Vec<String> = hashes.map(|blob| blob.0.clone()).collect();
    hex.sort();
    hex
}

#[test]
fn names_of_a_stored_value_are_its_typed_hashes() {
    for state in [linked(), paused(), unlinked()] {
        assert_eq!(
            named(&state.to_value()),
            sorted(state.hashes()),
            "names of {state:?} are its hashes"
        );
    }
    let snap = snap();
    assert_eq!(
        named(&snap.to_value()),
        sorted(snap.cut.hashes()),
        "names of the Snap are its cut's hashes"
    );
}
