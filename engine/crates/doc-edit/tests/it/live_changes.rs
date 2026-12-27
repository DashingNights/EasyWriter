//! Accept and Reject's state answers from the count of tracked-change marks the session keeps: after every kind of edit it
//! agrees with a walk of every story (`Document::has_tracked_change`), and an ask reads it with no walk of the stories.
//!   cargo test -p ew-doc-edit --test it live_changes::
use ew_doc_edit::doc::{Document, PartKind, Path, Pos, StoryRef};
use ew_doc_edit::{Selection, Session};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, args: Value) -> Value {
    s.run(id, &args)
        .unwrap_or_else(|e| panic!("{id} {args}: {e}"))
}

/// Accept's state is on exactly when the document holds a tracked change in some story, and says so as `holds` expects.
fn agrees(s: &Session, holds: bool, step: &str) {
    assert_eq!(s.doc.has_tracked_change(), holds, "{step}: the walk");
    assert_eq!(
        s.why_disabled("review.accept").is_none(),
        holds,
        "{step}: Accept's state"
    );
    assert_eq!(
        s.why_disabled("review.reject").is_none(),
        holds,
        "{step}: Reject's state"
    );
}

/// The start of the first part of `kind`, a story of its own.
fn start_of(s: &Session, kind: PartKind) -> Pos {
    let id = s
        .doc
        .parts
        .iter()
        .find(|(_, part)| part.kind == kind)
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("a {kind:?}"));
    Pos {
        story: StoryRef::Part(id),
        path: Path::top(0),
        off: 0,
    }
}

fn end_of_body(s: &Session) -> Pos {
    let last = s.doc.body.len() - 1;
    let len = s
        .doc
        .para(StoryRef::Body, &Pos::body(last, 0).path)
        .map_or(0, |p| p.text.len());
    Pos::body(last, len)
}

#[test]
fn the_kept_count_agrees_with_every_story_after_each_edit() {
    let mut s = Session::new(Document::from_text("Alpha beta gamma."));
    agrees(&s, false, "a new document");
    run(&mut s, "review.trackChanges", json!({ "value": true }));
    agrees(&s, false, "tracking on, nothing changed");

    s.sel = Selection::caret(end_of_body(&s));
    run(&mut s, "text.insert", json!({ "text": " delta" }));
    agrees(&s, true, "typing");
    run(&mut s, "review.acceptAll", json!({}));
    agrees(&s, false, "Accept All");

    s.sel = Selection {
        anchor: Pos::body(0, 0),
        focus: Pos::body(0, 5),
    };
    run(&mut s, "text.delete", json!({}));
    agrees(&s, true, "a tracked delete");
    run(&mut s, "review.rejectAll", json!({}));
    agrees(&s, false, "Reject All");

    s.sel = Selection::caret(Pos::body(0, 0));
    run(&mut s, "edit.paste", json!({ "text": "Pasted " }));
    agrees(&s, true, "a paste");
    run(&mut s, "edit.undo", json!({}));
    agrees(&s, false, "undo");
    run(&mut s, "edit.redo", json!({}));
    agrees(&s, true, "redo");
    s.sel = Selection::caret(Pos::body(0, 2));
    run(&mut s, "review.accept", json!({}));
    agrees(&s, false, "Accept at the caret");

    s.sel = Selection::caret(end_of_body(&s));
    run(&mut s, "text.insert", json!({ "text": "!" }));
    run(&mut s, "review.trackChanges", json!({ "value": false }));
    agrees(&s, true, "a change left, tracking off");
    run(&mut s, "text.backspace", json!({}));
    agrees(&s, false, "the insertion's one letter taken away untracked");
    run(&mut s, "review.trackChanges", json!({ "value": true }));
    s.sel = Selection::caret(Pos::body(0, 0));
    run(&mut s, "text.insert", json!({ "text": "x" }));
    s.sel = Selection::caret(Pos::body(0, 1));
    run(&mut s, "review.reject", json!({}));
    agrees(&s, false, "Reject at the caret");

    run(&mut s, "review.trackChanges", json!({ "value": false }));
    run(&mut s, "insert.header", json!({ "text": "Head" }));
    s.sel = Selection::caret(Pos::body(0, 0));
    run(&mut s, "references.footnote", json!({ "text": "note" }));
    run(&mut s, "review.trackChanges", json!({ "value": true }));
    agrees(&s, false, "a header and a note, untracked");
    s.sel = Selection::caret(start_of(&s, PartKind::Header));
    run(&mut s, "text.insert", json!({ "text": "x" }));
    agrees(&s, true, "a change in a header");
    run(&mut s, "review.acceptAll", json!({}));
    agrees(&s, false, "the header's change accepted");
    s.sel = Selection::caret(start_of(&s, PartKind::Footnote));
    run(&mut s, "text.insert", json!({ "text": "y" }));
    agrees(&s, true, "a change in a note");
    run(&mut s, "review.rejectAll", json!({}));
    agrees(&s, false, "the note's change rejected");
    s.sel = Selection::caret(Pos::body(0, 0));

    run(
        &mut s,
        "review.compare",
        json!({ "text": "Alpha gamma changed." }),
    );
    agrees(&s, true, "Compare");

    run(
        &mut s,
        "file.open",
        json!({ "path": "other.txt", "data": "aGk=" }),
    );
    agrees(&s, false, "an open");
}

#[test]
fn accept_reads_the_kept_count_with_no_story_walk() {
    let mut s = Session::new(Document::from_text("Alpha beta gamma."));
    run(&mut s, "review.trackChanges", json!({ "value": true }));
    s.sel = Selection::caret(end_of_body(&s));
    run(&mut s, "text.insert", json!({ "text": " delta" }));
    let _ = s.why_disabled("review.accept");
    let walks = s.live_change_walks();
    for text in ["e", "p", "s"] {
        run(&mut s, "text.insert", json!({ "text": text }));
        for _ in 0..3 {
            assert!(s.why_disabled("review.accept").is_none());
        }
    }
    run(&mut s, "review.acceptAll", json!({}));
    assert!(s.why_disabled("review.accept").is_some());
    assert_eq!(
        s.live_change_walks(),
        walks,
        "edits and the asks after them walk no story"
    );
}
