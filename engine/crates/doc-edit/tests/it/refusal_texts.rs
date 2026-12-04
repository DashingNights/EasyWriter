//! A document refusal gives its reason alone, with no command id in front.

use serde_json::{Value, json};
use ew_doc_edit::doc::Document;
use ew_doc_edit::{CmdError, Session};

/// The text `id` is refused with. Panics unless it is a refusal.
fn refusal(s: &mut Session, id: &str, params: Value) -> String {
    match s.run(id, &params) {
        Err(CmdError::Disabled(why)) => why,
        other => panic!("{id} is not refused: {other:?}"),
    }
}

/// Fails when `why` starts with a command id and ": ".
fn assert_reason_alone(s: &Session, why: &str) {
    if let Some((head, _)) = why.split_once(": ") {
        assert!(
            s.registry.get(head).is_none(),
            "the refusal names its command: {why}"
        );
    }
}

fn protected_read_only() -> Session {
    let mut s = Session::new(Document::from_text("Locked intro.\nFill in here."));
    s.run("review.restrict", &json!({"mode": "readOnly"}))
        .expect("protects");
    s
}

/// A read only document whose second paragraph is an exception anyone may edit.
fn protected_with_an_exception() -> Session {
    let mut s = Session::new(Document::from_text("Locked intro.\nFill in here."));
    s.run("select.text", &json!({"text": "Fill in here."}))
        .expect("selects");
    s.run("review.restrict", &json!({"exception": "add"}))
        .expect("adds the exception");
    s.run("review.restrict", &json!({"mode": "readOnly"}))
        .expect("protects");
    s
}

#[test]
fn a_command_refuses_with_its_reason_alone() {
    let mut s = Session::new(Document::from_text("One two three."));
    let mut refused = vec![
        refusal(&mut s, "edit.insertSpike", json!({})),
        refusal(&mut s, "edit.repaste", json!({"as": "text"})),
        refusal(&mut s, "developer.group", json!({})),
        refusal(&mut s, "developer.group", json!({"ungroup": true})),
        refusal(&mut s, "fields.click", json!({})),
        refusal(
            &mut s,
            "edit.moveTo",
            json!({"anchor": {"block": 0, "off": 2}, "focus": {"block": 0, "off": 2}}),
        ),
    ];
    s.run("developer.plainText", &json!({}))
        .expect("inserts a plain text control");
    s.run("caret.right", &json!({})).expect("moves into it");
    refused.push(refusal(
        &mut s,
        "text.insert",
        json!({"text": "a\nb", "paragraphs": true}),
    ));
    for why in &refused {
        assert_reason_alone(&s, why);
    }
}

#[test]
fn a_protected_document_refuses_with_its_reason_alone() {
    let mut s = protected_read_only();
    assert_eq!(
        refusal(&mut s, "review.trackChanges", json!({"value": true})),
        "the document is protected (read only)"
    );
    let mut refused = vec![
        refusal(&mut s, "edit.undo", json!({})),
        refusal(&mut s, "file.properties", json!({"title": "T"})),
    ];
    let mut s = protected_with_an_exception();
    s.run("select.text", &json!({"text": "intro"}))
        .expect("selects");
    refused.push(refusal(&mut s, "text.insert", json!({"text": "x"})));
    refused.push(refusal(
        &mut s,
        "review.trackingOptions",
        json!({"trackMoves": false}),
    ));
    for why in &refused {
        assert_reason_alone(&s, why);
    }
}

#[test]
fn a_command_run_inside_another_refuses_with_its_reason_alone() {
    let mut s = Session::new(Document::from_text("Locked intro."));
    s.run(
        "tools.macros",
        &json!({"define": {"name": "Bold", "steps": [{"command": "format.bold", "params": {}}]}}),
    )
    .expect("defines the macro");
    s.run("review.restrict", &json!({"mode": "readOnly"}))
        .expect("protects");
    let why = refusal(&mut s, "tools.macros", json!({"run": "Bold"}));
    assert_eq!(why, "the document is protected (read only)");
}

#[test]
fn an_assistants_call_refuses_with_its_reason_alone() {
    let mut s = Session::new(Document::from_text("One two three."));
    for step in [
        ("file.new", json!({})),
        ("file.properties", json!({"title": "T"})),
    ] {
        let steps = [(step.0.to_owned(), step.1)];
        match s.run_as("Assistant", None, &steps, None) {
            Err((Some(0), CmdError::Disabled(why))) => assert_reason_alone(&s, &why),
            other => panic!("{} is not refused: {other:?}", step.0),
        }
    }
}
