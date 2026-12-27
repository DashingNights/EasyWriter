#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a case that cannot go on fails the test there"
)]

use std::collections::BTreeSet;
use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Atom, CUT_VERSION, Coupled, CutForm, CutRef, FileRef, Key, KeyValue, Kind, Moment, OrgRef,
    PartRef, PlanLook, PlanShow, RESERVED, SlotKey, Snap, SourceRef, State, TicketField,
    TicketLook, View, fit, fit_frame, grows, names, slot_key, slots,
};
use crate::BlobRef;

/// The SHA-256 of `cut`, from Python's hashlib.
const BODY: &str = "378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633";
/// The SHA-256 of `picture`, from Python's hashlib.
const PICTURE: &str = "2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97";
/// The first 32 hex digits of the SHA-256 of the fixture's 99 key bytes, from Python's hashlib.
const SLOT: &str = "6c5c426ae2617cc02de8df15d7d643a9";
/// The first 32 hex digits of the SHA-256 of the plan fixture's 203 key bytes, from Python's hashlib:
/// `{"file":"00000000-0000-0000-0000-0000000000f2","part":{"kind":"planView","key":{}},"view":{"show":"timeline","rows":60,
/// "columns":null,"labels":null,"priority":null,"hideDone":null,"doneWithinDays":null}}` with no line break.
const PLAN_SLOT: &str = "a90e9b342e4630e2641036acb7c3b587";
const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

const LINKED: &str = r#"{"is":"linked","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f1","part":{"kind":"chart","key":{"chart":2,"sheet":3}}}}"#;
const PAUSED: &str = r#"{"is":"paused","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f1","part":{"kind":"chart","key":{"chart":2,"sheet":3}}},"at":1795910460000,"cut":{"v":1,"kind":"chart","format":"sheet","seq":41,"taken":1795910400000,"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"]}}"#;
const UNLINKED: &str = r#"{"is":"unlinked","content":{"v":1,"kind":"chart","format":"sheet","seq":41,"taken":1795910400000,"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"]},"sealed":true}"#;
const SNAP: &str = r#"{"of":"6c5c426ae2617cc02de8df15d7d643a9","cut":{"v":1,"kind":"chart","format":"sheet","seq":41,"taken":1795910400000,"body":"378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633","blobs":["2cea274d0bedc39ec4ab6ba9e59ec889e3ed6fb56a1cf088a64d9b383378dc97"]}}"#;
const VIEW_DEFAULT: &str = "{}";
const VIEW_LIVE: &str = r#"{"live":true}"#;
const COUPLED: &str = r#"{"view":{"live":true},"state":{"is":"linked","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f1","part":{"kind":"chart","key":{"chart":2,"sheet":3}}}}}"#;
const PLAN_COUPLED: &str = r#"{"view":{"plan":{"show":"timeline","width":624,"rows":28}},"state":{"is":"linked","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f2","part":{"kind":"planView","key":{}}}}}"#;
const TICKET_COUPLED: &str = r#"{"view":{"ticket":{"width":468,"hide":["status","priority"]}},"state":{"is":"linked","source":{"org":"00000000-0000-0000-0000-0000000000a1","file":"00000000-0000-0000-0000-0000000000f3","part":{"kind":"ticket","key":{"ticket":"00000000-0000-0000-0000-000000000007"}}}}}"#;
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
    View {
        live: true,
        plan: None,
        ticket: None,
    }
}

/// A plan's timeline as a part: the plan view of plan file 0xf2.
fn plan_source() -> SourceRef {
    SourceRef {
        org: OrgRef(Uuid::from_u128(0xa1)),
        file: FileRef(Uuid::from_u128(0xf2)),
        part: PartRef {
            kind: Kind::PlanView,
            key: Key::default(),
        },
    }
}

fn plan_view(value: Value) -> View {
    View::read(Some(&value)).expect("a plan view reads")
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
fn board_items_are_a_kind_of_their_own_stored_as_items() {
    assert_eq!(Kind::parse("items"), Some(Kind::Items));
    assert_eq!(
        serde_json::to_value(Kind::Items).ok(),
        Some(json!("items")),
        "stored as its name"
    );
    assert!(
        !RESERVED.contains(&"items"),
        "no longer a name that waits for its package"
    );
}

#[test]
fn a_plan_view_is_a_kind_of_its_own_stored_as_plan_view() {
    assert_eq!(Kind::parse("planView"), Some(Kind::PlanView));
    assert_eq!(
        serde_json::to_value(Kind::PlanView).ok(),
        Some(json!("planView")),
        "stored as its name"
    );
    assert_eq!(RESERVED.len(), 6);
    assert!(
        !RESERVED.contains(&"planView"),
        "no longer a name that waits for its package"
    );
}

#[test]
fn slides_are_a_kind_of_their_own_stored_as_slides() {
    assert_eq!(
        Kind::parse("slides"),
        Some(Kind::Slides),
        "read as its own kind"
    );
    assert_eq!(
        serde_json::to_value(Kind::Slides).ok(),
        Some(json!("slides")),
        "stored as its name"
    );
    assert_eq!(RESERVED.len(), 6, "six names wait for their packages");
    assert!(
        !RESERVED.contains(&"slides"),
        "no longer a name that waits for its package"
    );
}

#[test]
fn a_ticket_is_a_kind_of_its_own_stored_as_ticket() {
    assert_eq!(
        Kind::parse("ticket"),
        Some(Kind::Ticket),
        "read as its own kind"
    );
    assert_eq!(
        serde_json::to_value(Kind::Ticket).ok(),
        Some(json!("ticket")),
        "stored as its name"
    );
    assert_eq!(RESERVED.len(), 6, "six names wait for their packages");
    assert!(
        RESERVED.contains(&"tickets") && !RESERVED.contains(&"ticket"),
        "a ticket list still waits, a single ticket no longer does"
    );
}

#[test]
fn a_record_whose_view_shows_a_ticket_writes_its_pinned_line_and_reads_back() {
    let key = Key::new([(
        "ticket".into(),
        KeyValue::One(Atom::S("00000000-0000-0000-0000-000000000007".into())),
    )])
    .expect("a ticket's key has no reserved member");
    let mut view = View::default();
    view.ticket = Some(TicketLook {
        width: 468,
        hide: BTreeSet::from([TicketField::Status, TicketField::Priority]),
    });
    let record = Coupled {
        view,
        state: State::Linked {
            source: SourceRef {
                org: OrgRef(Uuid::from_u128(0xa1)),
                file: FileRef(Uuid::from_u128(0xf3)),
                part: PartRef {
                    kind: Kind::Ticket,
                    key,
                },
            },
        },
    };
    pinned("a ticket's record", &record, TICKET_COUPLED);
    assert_eq!(
        serde_json::to_string(&View::default()).ok().as_deref(),
        Some(VIEW_DEFAULT),
        "a view with no ticket writes no ticket member"
    );
    assert!(
        !reads_view(&json!({"ticket": {"width": 468, "note": 1}})),
        "a ticket look refuses a member it does not know"
    );
    let shown = |look: &TicketLook| {
        TicketField::ALL
            .into_iter()
            .filter(|f| look.shows(*f))
            .count()
    };
    let default = View::default().ticket_look();
    assert_eq!(default.width, 624, "the Letter text column");
    assert_eq!(shown(&default), 7, "the default look shows every field");
    let all_hidden = TicketLook {
        width: 624,
        hide: BTreeSet::from(TicketField::ALL),
    };
    assert_eq!(
        shown(&all_hidden),
        7,
        "a ticket part shows at least one field"
    );
    let description = TicketLook {
        width: 624,
        hide: TicketField::ALL
            .into_iter()
            .filter(|f| *f != TicketField::Description)
            .collect(),
    };
    assert!(
        description.only_description() && !default.only_description(),
        "only the look that hides every other field is the description alone"
    );
}

#[test]
fn a_record_whose_view_shows_a_plan_writes_its_pinned_line_and_reads_back() {
    let mut view = View::default();
    view.plan = Some(PlanLook {
        show: PlanShow::Timeline,
        width: 624,
        rows: Some(28),
        options: serde_json::Map::new(),
    });
    let record = Coupled {
        view,
        state: State::Linked {
            source: plan_source(),
        },
    };
    pinned("a plan chart's record", &record, PLAN_COUPLED);
    assert_eq!(
        serde_json::to_string(&View::default()).ok().as_deref(),
        Some(VIEW_DEFAULT),
        "a view with no plan writes no plan member"
    );
}

#[test]
fn a_view_with_no_plan_member_is_the_timeline_at_624_px_with_60_rows() {
    let look = View::default().plan_look();
    assert_eq!(
        look,
        PlanLook {
            show: PlanShow::Timeline,
            width: 624,
            rows: None,
            options: serde_json::Map::new(),
        }
    );
    assert_eq!((look.width_read(), look.rows_read()), (624, 60));
    let read = |width: u32, rows: Option<u32>| {
        let look = PlanLook {
            width,
            rows,
            ..PlanLook::default()
        };
        (look.width_read(), look.rows_read())
    };
    assert_eq!(
        read(100, Some(0)),
        (200, 1),
        "read as no less than the floors"
    );
    assert_eq!(
        read(9000, Some(99)),
        (4000, 60),
        "read as no more than the ceilings"
    );
}

#[test]
fn a_plan_views_slot_key_hashes_what_its_cut_reads_of_the_view() {
    assert_eq!(
        slot_key(&source(), &live()),
        SlotKey(SLOT.into()),
        "a chart's key reads nothing of its view"
    );
    let default = slot_key(&plan_source(), &View::default());
    assert_eq!(default, SlotKey(PLAN_SLOT.into()), "the pinned plan key");
    let key = |view: Value| slot_key(&plan_source(), &plan_view(view));
    assert_eq!(
        key(json!({"plan": {"show": "timeline", "width": 624, "rows": 60}})),
        default,
        "the options name no key, so the view is the default one"
    );
    assert_ne!(
        key(
            json!({"plan": {"show": "timeline", "width": 624, "rows": 60, "options": {"hideDone": false}}})
        ),
        default,
        "a key that is present is not read as missing"
    );
    assert_ne!(
        key(json!({"plan": {"show": "timeline", "width": 624, "rows": 28}})),
        default,
        "another row cap"
    );
    assert_eq!(
        key(json!({"plan": {"show": "timeline", "width": 900, "rows": 60}})),
        default,
        "the width changes no cut"
    );
    assert_eq!(
        key(json!({"plan": {"show": "timeline", "width": 624, "options": {"zoom": "week"}}})),
        default,
        "an option the cut does not read"
    );
    assert_eq!(
        key(
            json!({"plan": {"show": "timeline", "width": 624, "options": {"labels": ["a"], "hideDone": true}}})
        ),
        key(
            json!({"plan": {"show": "timeline", "width": 624, "options": {"hideDone": true, "labels": ["a"]}}})
        ),
        "the options' order does not matter"
    );
}

#[test]
fn a_plan_look_shown_as_board_reads_and_writes_board() {
    let board = json!({"plan": {"show": "board", "width": 624}});
    let view = View::read(Some(&board)).expect("a board view reads");
    assert_eq!(view.plan_look().show, PlanShow::Board, "shown as board");
    assert_eq!(view.to_value(), board, "written back as board");
    assert_eq!(
        View::read(Some(&json!({"plan": {"show": "list", "width": 624}})))
            .map(|v| v.plan_look().show),
        Some(PlanShow::List),
        "a list look reads as the list"
    );
    assert_ne!(
        slot_key(&plan_source(), &view),
        slot_key(
            &plan_source(),
            &plan_view(json!({"plan": {"show": "timeline", "width": 624}}))
        ),
        "a board's cut is not the timeline's"
    );
}

#[test]
fn a_plan_look_shown_as_list_reads_and_writes_list() {
    let shown =
        json!({"plan": {"show": "list", "width": 624, "options": {"listColumns": ["status"]}}});
    let view = View::read(Some(&shown)).expect("a list view reads");
    let look = view.plan_look();
    assert_eq!(look.show, PlanShow::List, "shown as list");
    assert_eq!(
        look.options.get("listColumns"),
        Some(&json!(["status"])),
        "its columns kept"
    );
    assert_eq!(view.to_value(), shown, "written back with its columns");
}

// A board's width decides how many lanes it shows, (width + 9.75) / (156 + 9.75) floored, and so which tickets its cut holds: 624
// and 600 px hold three lanes and share a slot key, 400 px holds two and has its own. A timeline's width is no cut member.
#[test]
fn a_boards_slot_key_reads_how_many_lanes_its_width_holds() {
    let key = |show: &str, width: u32| {
        slot_key(
            &plan_source(),
            &plan_view(json!({"plan": {"show": show, "width": width}})),
        )
    };
    assert_eq!(
        key("board", 624),
        key("board", 600),
        "three lanes at 624 and at 600"
    );
    assert_ne!(key("board", 624), key("board", 400), "two lanes at 400");
    assert_eq!(
        key("timeline", 624),
        key("timeline", 400),
        "a timeline's width is no cut member"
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

// A ticket part takes its box's width and its content's height there, the one exception to Fit; every other kind is fitted
// inside its box.
#[test]
fn a_ticket_grows_to_its_content_at_its_boxs_width() {
    assert!(grows(&Kind::Ticket), "a ticket grows");
    for kind in [Kind::Chart, Kind::Items, Kind::PlanView, Kind::Slides] {
        assert!(!grows(&kind), "{kind:?} is fitted");
    }
    assert_eq!(
        fit_frame(&Kind::Ticket, (234.0, 10.0)),
        (234.0, f64::INFINITY),
        "the box's width with no bound on its height"
    );
    assert_eq!(
        fit((468.0, 170.0), fit_frame(&Kind::Ticket, (234.0, 10.0))),
        0.5,
        "drawn at the box's width"
    );
    assert_eq!(
        fit_frame(&Kind::PlanView, (234.0, 10.0)),
        (234.0, 10.0),
        "the box itself"
    );
}
