//! The holder contract: what every holder of parts does with a part's state, its snapshot slot and its history, run through
//! a `Probe` that drives the holder as its own commands and history drive it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use uuid::Uuid;

use super::{
    Atom, CUT_VERSION, CutForm, CutRef, FileRef, Key, KeyValue, Kind, Moment, OrgRef, PartRef,
    SourceRef, State, Why, names,
};
use crate::BlobRef;

/// What a press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Ran,
    Spent(Why),
    Nothing,
}

/// One of the probe's two parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    A,
    B,
}

/// A holder under test: two parts in it, driven as its own commands and history drive it.
pub trait Probe {
    /// A holder with two Linked parts, A of `a` and B of `b`, placed as one step. Where the holder's ops carry a part inside
    /// a larger object (a drawing's canvas), both are in one such object. Otherwise they are two items.
    fn with_parts(a: &SourceRef, b: &SourceRef) -> Self;
    /// This person's one holder step that sets each named part's state.
    fn step(&mut self, writes: &[(Of, &State)]);
    /// This person's write of the state that is no step.
    fn silent(&mut self, of: Of, state: &State);
    /// Another person's write of the state, arriving placed.
    fn other(&mut self, of: Of, state: &State);
    /// Another person's write of a stored state value as it stands, readable here or not.
    fn other_raw(&mut self, of: Of, value: &Value);
    /// A snapshot update of the part's first source.
    fn snap(&mut self, of: Of, cut: &CutRef);
    /// This person's holder step that changes anything but a part's state, view or slot, and carries the parts if the
    /// holder's ops can (a resize of their object, a change to the table or group that holds it).
    fn beside(&mut self);
    /// Another person's resize of the object that carries the parts, arriving placed.
    fn other_resize(&mut self, w: f64, h: f64);
    /// Another person's resize of the object that carries the parts, made on their copy as it was when the two parts were
    /// placed (they have seen nothing written since) and placed after everything written since.
    fn other_resize_behind(&mut self, w: f64, h: f64);
    /// This person's deletion of the part, as a step.
    fn delete(&mut self, of: Of);
    /// This person's undo.
    fn undo(&mut self) -> Press;
    /// This person's redo.
    fn redo(&mut self) -> Press;
    /// The part's stored state value, also while the part is deleted and the holder still keeps it (a board's gone item).
    /// None when the holder holds nothing of the part.
    fn raw(&self, of: Of) -> Option<Value>;
    /// `raw`, read.
    fn state(&self, of: Of) -> Option<State> {
        self.raw(of).and_then(|value| State::read(&value))
    }
    /// The cut in the slot of the part's first source, kept or not as `raw`.
    fn slot(&self, of: Of) -> Option<CutRef>;
    /// The size of the object that carries the parts (of A's item where they are two items).
    fn frame(&self) -> (f64, f64);
    /// Every hash the holder's next form and its unsent batch name.
    fn named(&self) -> BTreeSet<BlobRef>;
}

/// Runs H0 to H12 on a fresh `P` each, and H8 after every move of every case.
pub fn check<P: Probe>() {
    let fixture = Fixture::new();
    h0::<P>(&fixture);
    h1::<P>(&fixture);
    h2::<P>(&fixture, Before::Nothing);
    h2::<P>(&fixture, Before::Beside);
    h3::<P>(&fixture);
    h4::<P>(&fixture);
    h5::<P>(&fixture);
    h6::<P>(&fixture);
    h7::<P>(&fixture);
    h9::<P>(&fixture);
    h10::<P>(&fixture);
    h11::<P>(&fixture, Before::Nothing);
    h11::<P>(&fixture, Before::Other);
    h12::<P>(&fixture);
}

/// The sources, states and cuts the cases name.
struct Fixture {
    source_a: SourceRef,
    source_b: SourceRef,
    /// A's Linked state.
    l: State,
    /// B's Linked state.
    lb: State,
    u7: State,
    s7: State,
    s8: State,
    s9: State,
    pa: State,
    pb: State,
    pb2: State,
    a: CutRef,
    b: CutRef,
}

impl Fixture {
    fn new() -> Fixture {
        let source_a = source(1);
        let source_b = source(2);
        let paused = |source: &SourceRef, n: u64| State::Paused {
            source: source.clone(),
            at: Moment(n),
            cut: cut(n),
        };
        Fixture {
            l: State::Linked {
                source: source_a.clone(),
            },
            lb: State::Linked {
                source: source_b.clone(),
            },
            u7: unlinked(7, false),
            s7: unlinked(7, true),
            s8: unlinked(8, true),
            s9: unlinked(9, true),
            pa: paused(&source_a, 10),
            pb: paused(&source_b, 11),
            pb2: paused(&source_b, 12),
            a: cut(21),
            b: cut(22),
            source_a,
            source_b,
        }
    }
}

/// Chart `chart` of sheet 3 of one file.
fn source(chart: u64) -> SourceRef {
    SourceRef {
        org: OrgRef(Uuid::from_u128(0xa1)),
        file: FileRef(Uuid::from_u128(0xf1)),
        part: PartRef {
            kind: Kind::Chart,
            key: Key(BTreeMap::from([
                ("chart".into(), KeyValue::One(Atom::N(chart))),
                ("sheet".into(), KeyValue::One(Atom::N(3))),
            ])),
        },
    }
}

/// A chart's cut of content `n`, naming one picture.
fn cut(n: u64) -> CutRef {
    CutRef {
        v: CUT_VERSION,
        kind: Kind::Chart,
        format: CutForm::Sheet,
        seq: n,
        taken: Moment(n),
        body: BlobRef::of(format!("content {n}").as_bytes()),
        blobs: vec![BlobRef::of(format!("picture {n}").as_bytes())],
    }
}

fn unlinked(n: u64, sealed: bool) -> State {
    State::Unlinked {
        content: cut(n),
        sealed,
    }
}

/// What a case does before its own moves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Nothing,
    /// A `beside` step.
    Beside,
    /// Another person's write of B's state.
    Other,
}

/// Whether a case leaves B alone, so that B's stored state and slot are checked against the start after every move.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PartB {
    Alone,
    Moved,
}

/// A probe under one case. After every move it checks H8, and B against the start when the case leaves B alone.
struct Run<P> {
    probe: P,
    case: &'static str,
    b_at_start: Option<(Option<Value>, Option<CutRef>)>,
}

impl<P: Probe> Run<P> {
    fn new(case: &'static str, fixture: &Fixture, b: PartB) -> Run<P> {
        let probe = P::with_parts(&fixture.source_a, &fixture.source_b);
        let b_at_start = (b == PartB::Alone).then(|| (probe.raw(Of::B), probe.slot(Of::B)));
        let run = Run {
            probe,
            case,
            b_at_start,
        };
        run.after("with_parts");
        run
    }

    fn act(&mut self, what: &str, act: impl FnOnce(&mut P)) {
        act(&mut self.probe);
        self.after(what);
    }

    fn undo(&mut self) -> Press {
        let press = self.probe.undo();
        self.after("undo");
        press
    }

    fn redo(&mut self) -> Press {
        let press = self.probe.redo();
        self.after("redo");
        press
    }

    fn after(&self, what: &str) {
        let mut stored = BTreeSet::new();
        for of in [Of::A, Of::B] {
            if let Some(raw) = self.probe.raw(of) {
                names(&raw, &mut |hash| {
                    stored.insert(BlobRef(hash.to_owned()));
                });
            }
            if let Some(slot) = self.probe.slot(of) {
                stored.extend(slot.hashes().cloned());
            }
        }
        let named = self.probe.named();
        let unnamed: Vec<&BlobRef> = stored.difference(&named).collect();
        assert!(
            unnamed.is_empty(),
            "{} H8: after {what} the holder does not name {unnamed:?}",
            self.case
        );
        if let Some(start) = &self.b_at_start {
            assert_eq!(
                &(self.probe.raw(Of::B), self.probe.slot(Of::B)),
                start,
                "{}: after {what} B's stored state and slot are not what they were at the start",
                self.case
            );
        }
    }

    fn assert_state(&self, of: Of, want: &State, what: &str) {
        assert_eq!(
            self.probe.state(of).as_ref(),
            Some(want),
            "{}: {what}",
            self.case
        );
    }
}

fn h0<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H0", f, PartB::Alone);
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    let mut unread = f.u7.to_value();
    if let Value::Object(members) = &mut unread {
        members.insert("note".into(), Value::from(1));
    }
    run.act("other_raw(A)", |p| p.other_raw(Of::A, &unread));
    assert_eq!(
        run.undo(),
        Press::Spent(Why::Unread),
        "H0: an undo over a state this build cannot read is spent"
    );
    assert_eq!(
        run.probe.raw(Of::A),
        Some(unread),
        "H0: the value other_raw wrote stays"
    );
    assert_eq!(
        run.undo(),
        Press::Ran,
        "H0: the second undo takes the placing step"
    );
    assert_eq!(
        run.undo(),
        Press::Nothing,
        "H0: the placing step was the last"
    );
}

fn h1<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H1", f, PartB::Alone);
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    assert_eq!(run.undo(), Press::Ran, "H1: the undo runs");
    run.assert_state(Of::A, &f.l, "undo gives L");
    assert_eq!(run.redo(), Press::Ran, "H1: the redo runs");
    run.assert_state(Of::A, &f.u7, "redo gives U7");
}

fn h2<P: Probe>(f: &Fixture, before: Before) {
    let case = if before == Before::Beside {
        "H2 after beside"
    } else {
        "H2"
    };
    let mut run = Run::<P>::new(case, f, PartB::Alone);
    let frame = run.probe.frame();
    if before == Before::Beside {
        run.act("beside", P::beside);
    }
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    run.act("silent(A: S7)", |p| p.silent(Of::A, &f.s7));
    run.act("step(A: S8)", |p| p.step(&[(Of::A, &f.s8)]));
    assert_eq!(run.undo(), Press::Ran, "{case}: the first undo runs");
    run.assert_state(Of::A, &f.s7, "the first undo gives S7");
    assert_eq!(
        run.undo(),
        Press::Spent(Why::Sealed),
        "{case}: the undo of U7 over a sealed copy is spent"
    );
    run.assert_state(Of::A, &f.s7, "the spent undo leaves S7");
    assert_eq!(run.undo(), Press::Ran, "{case}: the third undo runs");
    if before == Before::Beside {
        assert_eq!(
            run.probe.frame(),
            frame,
            "{case}: the third undo reverts beside"
        );
        run.assert_state(Of::A, &f.s7, "reverting beside leaves S7");
    } else {
        assert_eq!(
            run.undo(),
            Press::Nothing,
            "{case}: the third undo took the placing step"
        );
    }
}

fn h3<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H3", f, PartB::Alone);
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    assert_eq!(run.undo(), Press::Ran, "H3: the undo runs");
    run.act("other(A: S9)", |p| p.other(Of::A, &f.s9));
    assert_eq!(
        run.redo(),
        Press::Spent(Why::Sealed),
        "H3: the redo of U7 over a sealed copy is spent"
    );
    run.assert_state(Of::A, &f.s9, "the spent redo leaves S9");
}

fn h4<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H4", f, PartB::Alone);
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    run.act("silent(A: S7)", |p| p.silent(Of::A, &f.s7));
    run.act("step(A: S8)", |p| p.step(&[(Of::A, &f.s8)]));
    run.act("silent(A: S9)", |p| p.silent(Of::A, &f.s9));
    run.undo();
    run.assert_state(Of::A, &f.s7, "undo gives S7");
    run.redo();
    run.assert_state(Of::A, &f.s9, "one redo covers the later landings: S9");
}

fn h5<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H5", f, PartB::Alone);
    run.act("snap(A: a)", |p| p.snap(Of::A, &f.a));
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    run.act("snap(A: b)", |p| p.snap(Of::A, &f.b));
    assert_eq!(
        run.probe.slot(Of::A).as_ref(),
        Some(&f.b),
        "H5: the slot is b"
    );
    run.undo();
    assert_eq!(
        run.probe.slot(Of::A).as_ref(),
        Some(&f.b),
        "H5: the undo leaves the slot b"
    );
    run.redo();
    assert_eq!(
        run.probe.slot(Of::A).as_ref(),
        Some(&f.b),
        "H5: the redo leaves the slot b"
    );
}

fn h6<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H6", f, PartB::Alone);
    run.act("delete(A)", |p| p.delete(Of::A));
    run.undo();
    run.act("other(A: S9)", |p| p.other(Of::A, &f.s9));
    run.act("snap(A: b)", |p| p.snap(Of::A, &f.b));
    run.redo();
    let state = run.probe.state(Of::A);
    assert!(
        state.is_none() || state.as_ref() == Some(&f.s9),
        "H6: after the delete's redo the state is None or S9, not {state:?}"
    );
    let slot = run.probe.slot(Of::A);
    assert!(
        slot.is_none() || slot.as_ref() == Some(&f.b),
        "H6: after the delete's redo the slot is None or b, not {slot:?}"
    );
    run.undo();
    run.assert_state(Of::A, &f.s9, "the undo after the redo keeps S9");
    assert_eq!(
        run.probe.slot(Of::A).as_ref(),
        Some(&f.b),
        "H6: the undo after the redo keeps the slot b"
    );
}

fn h7<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H7", f, PartB::Alone);
    run.act("beside", P::beside);
    run.act("other(A: S9)", |p| p.other(Of::A, &f.s9));
    run.undo();
    run.assert_state(Of::A, &f.s9, "undoing beside leaves the state S9");
}

fn h9<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H9", f, PartB::Alone);
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    run.act("silent(A: S7)", |p| p.silent(Of::A, &f.s7));
    run.act("step(A: S8)", |p| p.step(&[(Of::A, &f.s8)]));
    run.undo();
    run.assert_state(Of::A, &f.s7, "the undo gives S7");
    run.act("other_resize(300, 200)", |p| p.other_resize(300.0, 200.0));
    assert_eq!(
        run.undo(),
        Press::Spent(Why::Sealed),
        "H9: the undo of U7 over a sealed copy is spent"
    );
    assert_eq!(
        run.probe.frame(),
        (300.0, 200.0),
        "H9: the spent undo takes no frame back"
    );
    run.assert_state(Of::A, &f.s7, "the spent undo leaves S7");
}

fn h10<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H10", f, PartB::Moved);
    run.act("step(B: PB)", |p| p.step(&[(Of::B, &f.pb)]));
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    run.act("silent(A: S7)", |p| p.silent(Of::A, &f.s7));
    run.act("step(A: S8)", |p| p.step(&[(Of::A, &f.s8)]));
    run.act("other(B: PB2)", |p| p.other(Of::B, &f.pb2));
    assert_eq!(run.undo(), Press::Ran, "H10: the undo of S8 runs");
    run.assert_state(Of::A, &f.s7, "A is S7");
    run.assert_state(Of::B, &f.pb2, "B is PB2");
}

fn h11<P: Probe>(f: &Fixture, before: Before) {
    let case = if before == Before::Other {
        "H11 with B sealed"
    } else {
        "H11"
    };
    let mut run = Run::<P>::new(case, f, PartB::Moved);
    run.act("step(A: PA, B: PB)", |p| {
        p.step(&[(Of::A, &f.pa), (Of::B, &f.pb)]);
    });
    run.act("other(A: S9)", |p| p.other(Of::A, &f.s9));
    if before == Before::Other {
        run.act("other(B: S8)", |p| p.other(Of::B, &f.s8));
        assert_eq!(
            run.undo(),
            Press::Spent(Why::Sealed),
            "{case}: an undo refused for both parts is spent"
        );
        run.assert_state(Of::A, &f.s9, "A stays S9");
        run.assert_state(Of::B, &f.s8, "B stays S8");
        return;
    }
    assert_eq!(
        run.undo(),
        Press::Ran,
        "{case}: the refusal for A does not take the undo from B"
    );
    run.assert_state(Of::A, &f.s9, "the undo leaves A S9");
    run.assert_state(Of::B, &f.lb, "the undo gives B Linked");
    assert_eq!(run.redo(), Press::Ran, "{case}: the redo runs");
    run.assert_state(Of::A, &f.s9, "the redo leaves A S9");
    run.assert_state(Of::B, &f.pb, "the redo gives B PB");
}

fn h12<P: Probe>(f: &Fixture) {
    let mut run = Run::<P>::new("H12", f, PartB::Moved);
    run.act("step(A: U7)", |p| p.step(&[(Of::A, &f.u7)]));
    run.act("silent(A: S7)", |p| p.silent(Of::A, &f.s7));
    run.act("step(A: S8)", |p| p.step(&[(Of::A, &f.s8)]));
    run.act("step(B: PB)", |p| p.step(&[(Of::B, &f.pb)]));
    run.act("other_resize_behind(300, 200)", |p| {
        p.other_resize_behind(300.0, 200.0);
    });
    assert_eq!(
        run.probe.frame(),
        (300.0, 200.0),
        "H12: the resize made behind stands"
    );
    run.assert_state(Of::A, &f.s8, "a resize made behind leaves A S8");
    run.assert_state(Of::B, &f.pb, "a resize made behind leaves B PB");
    assert_eq!(run.undo(), Press::Ran, "H12: the undo of PB runs");
    run.assert_state(Of::B, &f.lb, "the undo gives B Linked");
    run.undo();
    run.assert_state(Of::A, &f.s7, "the next undo gives A S7");
    assert_eq!(
        run.undo(),
        Press::Spent(Why::Sealed),
        "H12: the undo of U7 over a sealed copy is spent"
    );
}

#[cfg(test)]
mod tests {
    use std::mem;

    use super::*;
    use crate::couple::{Keep, SlotKey, View, keep, slot_key};

    /// What a step holds for one register: its value before the step wrote it.
    enum Entry {
        State(Of, Value),
        Gone(Of, bool),
        Frame((f64, f64)),
    }

    /// A part's registers. A deleted part is kept, `gone`.
    struct Part {
        first: SourceRef,
        state: Value,
        gone: bool,
    }

    /// A holder whose units are registers and whose history is the board store's: a step holds the values before its
    /// writes, and the step that reverts it holds the values at the press.
    struct FakeHolder {
        parts: [Part; 2],
        slots: BTreeMap<SlotKey, CutRef>,
        frame: (f64, f64),
        undo: Vec<Vec<Entry>>,
        redo: Vec<Vec<Entry>>,
    }

    impl FakeHolder {
        fn part(&mut self, of: Of) -> &mut Part {
            &mut self.parts[of as usize]
        }

        fn slot_key(&self, of: Of) -> SlotKey {
            slot_key(&self.parts[of as usize].first, &View::default())
        }

        fn push(&mut self, step: Vec<Entry>) {
            self.undo.push(step);
            self.redo.clear();
        }

        /// Writes each entry's value back, a state only as `keep` lets it, and answers the press with the step that reverts
        /// it.
        fn revert(&mut self, step: Vec<Entry>) -> (Press, Vec<Entry>) {
            let mut back = Vec::new();
            let mut refused = None;
            for entry in step.into_iter().rev() {
                match entry {
                    Entry::State(of, wanted) => {
                        let part = self.part(of);
                        let read = State::read(&part.state).zip(State::read(&wanted));
                        match read.map(|(now, wanted)| keep(&now, &wanted)) {
                            Some(Keep::Wanted) => {
                                back.push(Entry::State(of, mem::replace(&mut part.state, wanted)));
                            }
                            Some(Keep::Now) => refused = refused.or(Some(Why::Sealed)),
                            None => refused = Some(Why::Unread),
                        }
                    }
                    Entry::Gone(of, gone) => {
                        back.push(Entry::Gone(of, mem::replace(&mut self.part(of).gone, gone)));
                    }
                    Entry::Frame(frame) => {
                        back.push(Entry::Frame(mem::replace(&mut self.frame, frame)));
                    }
                }
            }
            match refused {
                Some(why) if back.is_empty() => (Press::Spent(why), back),
                _ => (Press::Ran, back),
            }
        }
    }

    impl Probe for FakeHolder {
        fn with_parts(a: &SourceRef, b: &SourceRef) -> FakeHolder {
            let part = |source: &SourceRef| Part {
                first: source.clone(),
                state: State::Linked {
                    source: source.clone(),
                }
                .to_value(),
                gone: false,
            };
            FakeHolder {
                parts: [part(a), part(b)],
                slots: BTreeMap::new(),
                frame: (200.0, 100.0),
                undo: vec![vec![Entry::Gone(Of::A, true), Entry::Gone(Of::B, true)]],
                redo: Vec::new(),
            }
        }

        fn step(&mut self, writes: &[(Of, &State)]) {
            let mut step = Vec::new();
            for (of, state) in writes {
                let old = mem::replace(&mut self.part(*of).state, state.to_value());
                step.push(Entry::State(*of, old));
            }
            self.push(step);
        }

        fn silent(&mut self, of: Of, state: &State) {
            self.part(of).state = state.to_value();
        }

        fn other(&mut self, of: Of, state: &State) {
            self.part(of).state = state.to_value();
        }

        fn other_raw(&mut self, of: Of, value: &Value) {
            self.part(of).state = value.clone();
        }

        fn snap(&mut self, of: Of, cut: &CutRef) {
            let key = self.slot_key(of);
            self.slots.insert(key, cut.clone());
        }

        fn beside(&mut self) {
            let (w, h) = self.frame;
            self.frame = (w + 50.0, h + 25.0);
            self.push(vec![Entry::Frame((w, h))]);
        }

        fn other_resize(&mut self, w: f64, h: f64) {
            self.frame = (w, h);
        }

        fn other_resize_behind(&mut self, w: f64, h: f64) {
            self.frame = (w, h);
        }

        fn delete(&mut self, of: Of) {
            let old = mem::replace(&mut self.part(of).gone, true);
            self.push(vec![Entry::Gone(of, old)]);
        }

        fn undo(&mut self) -> Press {
            let Some(step) = self.undo.pop() else {
                return Press::Nothing;
            };
            let (press, back) = self.revert(step);
            if press == Press::Ran {
                self.redo.push(back);
            }
            press
        }

        fn redo(&mut self) -> Press {
            let Some(step) = self.redo.pop() else {
                return Press::Nothing;
            };
            let (press, back) = self.revert(step);
            if press == Press::Ran {
                self.undo.push(back);
            }
            press
        }

        fn raw(&self, of: Of) -> Option<Value> {
            Some(self.parts[of as usize].state.clone())
        }

        fn slot(&self, of: Of) -> Option<CutRef> {
            self.slots.get(&self.slot_key(of)).cloned()
        }

        fn frame(&self) -> (f64, f64) {
            self.frame
        }

        fn named(&self) -> BTreeSet<BlobRef> {
            let mut named = BTreeSet::new();
            for part in &self.parts {
                names(&part.state, &mut |hash| {
                    named.insert(BlobRef(hash.to_owned()));
                });
            }
            for cut in self.slots.values() {
                named.extend(cut.hashes().cloned());
            }
            named
        }
    }

    #[test]
    fn the_fake_holder_passes_the_holder_contract() {
        check::<FakeHolder>();
    }
}
