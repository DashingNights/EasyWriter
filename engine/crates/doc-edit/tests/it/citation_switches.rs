//! The CITATION field's switches, Source Manager's preview and AutoCaption. The expected citations are
//! Word's (test/fixtures/word/refs/citations.json, made by scripts/word-refs/citations.ps1 in a Word of its own); the preview's
//! book is the one ew-doc-edit's citations test takes from EasyWriter, and the captions are `references.caption`'s own.

use serde_json::{Value, json};
use ew_doc_edit::Session;
use ew_doc_edit::doc::para::InlineObject;
use ew_doc_edit::doc::{Block, Document, StoryRef};

const WORD: &str = include_str!("../../../../../test/fixtures/word/refs/citations.json");

fn word() -> Value {
    serde_json::from_str(WORD).expect("citations.json is JSON")
}

/// Every simple field of the body, in order, as (instruction, result).
fn fields(s: &Session) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else {
            continue;
        };
        for o in &p.objects {
            if let InlineObject::Field { instr, result, .. } = o {
                out.push((instr.clone(), result.clone()));
            }
        }
    }
    out
}

/// A document with citations.json's two sources and its fields of `style`, one a paragraph, in `engine`'s style, updated.
fn probe_document(style: &str, engine: &str) -> (Session, Vec<(String, String)>) {
    let word = word();
    let mut s = Session::new(Document::new());
    for source in word["sources"].as_array().expect("sources") {
        s.run("references.sources", &json!({ "add": source }))
            .expect("adds the source");
    }
    s.run("references.citationStyle", &json!({ "style": engine }))
        .expect("sets the style");
    let expected: Vec<(String, String)> = word["styles"][style]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .map(|f| {
            let code = f["code"].as_str().expect("code").to_owned();
            // Word puts a space before every citation but the document's first; Super writes none, so the text is compared
            // without it.
            let result = f["result"]
                .as_str()
                .expect("result")
                .trim_start()
                .to_owned();
            (code, result)
        })
        .collect();
    for (at, (code, _)) in expected.iter().enumerate() {
        if at > 0 {
            s.run("text.newParagraph", &json!({})).expect("a paragraph");
        }
        s.run("insert.field", &json!({ "instr": code }))
            .expect("inserts the field");
    }
    s.run("references.updateCitations", &json!({}))
        .expect("updates the citations");
    (s, expected)
}

#[test]
fn each_citation_switch_gives_words_text_in_apa_and_ieee() {
    for (style, engine) in [("apa", "APA"), ("ieee", "IEEE")] {
        let (s, expected) = probe_document(style, engine);
        let shown: Vec<(String, String)> = fields(&s);
        assert_eq!(shown.len(), expected.len(), "{style}: one field a case");
        for ((instr, result), (code, word)) in shown.iter().zip(&expected) {
            assert_eq!(instr, code, "{style}: the field keeps its code");
            assert_eq!(result, word, "{style}: {code}");
        }
    }
}

/// The caret on the first field of `s`'s body (a simple field selects as its object).
fn caret_on_first_field(s: &mut Session) {
    s.run("caret.docStart", &json!({})).expect("to the start");
}

#[test]
fn edit_citation_rewrites_the_switches_keeps_the_others_and_undoes_in_one_step() {
    let word = word();
    let mut s = Session::new(Document::new());
    s.run("references.sources", &json!({ "add": word["sources"][0] }))
        .expect("adds Smi20");
    s.run(
        "insert.field",
        &json!({ "instr": "CITATION Smi20 \\l 1033" }),
    )
    .expect("inserts the citation");
    s.run("references.updateCitations", &json!({}))
        .expect("updates it");
    caret_on_first_field(&mut s);
    let read = s
        .run("references.citationField", &json!({}))
        .expect("the caret is on a citation");
    assert_eq!(
        read,
        json!({ "tag": "Smi20", "pages": "", "author": false, "year": false, "title": false })
    );
    let before = fields(&s);
    // Word's `\p 12 \y`: "(Smith, p. 12)".
    let want = word["styles"]["apa"]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .find(|f| f["code"] == "CITATION Smi20 \\l 1033 \\p 12 \\y")
        .and_then(|f| f["result"].as_str())
        .expect("the probe has pages 12 with the year left out")
        .trim_start()
        .to_owned();
    let out = s
        .run(
            "references.editCitation",
            &json!({ "pages": "12", "year": true }),
        )
        .expect("edits the citation");
    assert_eq!(out["result"], json!(want));
    assert_eq!(
        fields(&s),
        vec![("CITATION Smi20 \\l 1033 \\p 12 \\y".to_owned(), want)]
    );
    caret_on_first_field(&mut s);
    assert_eq!(
        s.run("references.citationField", &json!({}))
            .expect("still a citation"),
        json!({ "tag": "Smi20", "pages": "12", "author": false, "year": true, "title": false })
    );
    s.run("edit.undo", &json!({})).expect("undoes");
    assert_eq!(fields(&s), before, "one undo takes the edit back whole");
}

#[test]
fn edit_citation_is_refused_off_a_citation() {
    let mut s = Session::new(Document::from_text("plain text"));
    assert!(s.run("references.citationField", &json!({})).is_err());
    assert!(
        s.run("references.editCitation", &json!({ "pages": "3" }))
            .is_err()
    );
}

#[test]
fn the_preview_is_the_citation_and_the_entry_the_document_would_show() {
    let mut s = Session::new(Document::new());
    // The book of ew-doc-edit's citations test (from EasyWriter), in APA.
    let book = json!({"tag": "Riv21", "kind": "book", "author": "Rivera, Alex; Chen, Mei", "title": "Shared Spaces", "year": "2021", "publisher": "Harbor Books", "city": "Portland"});
    assert_eq!(
        s.run("references.preview", &json!({ "source": book }))
            .expect("previews"),
        json!({"citation": "(Rivera & Chen, 2021)", "entry": "Rivera, A., & Chen, M. (2021). Shared Spaces. Harbor Books."})
    );
    // A journal article: what its citation and its bibliography entry show once it is cited.
    let article = json!({"tag": "Oka19", "kind": "article", "author": "Okafor, Ngozi", "title": "Kilns and Clay", "year": "2019", "journal": "Studio Quarterly", "volume": "4", "pages": "10-20"});
    let before = s.doc.clone();
    let preview = s
        .run("references.preview", &json!({ "source": article }))
        .expect("previews");
    assert!(before.same_content(&s.doc), "a preview changes nothing");
    s.run("references.citation", &json!({ "source": article }))
        .expect("cites it");
    s.run("text.newParagraph", &json!({})).expect("a paragraph");
    s.run("references.bibliography", &json!({}))
        .expect("a bibliography");
    let text = s.doc.plain_text(StoryRef::Body);
    for key in ["citation", "entry"] {
        let shown = preview[key].as_str().expect("text");
        assert!(
            !shown.is_empty() && text.contains(shown),
            "{key}: {shown} in {text}"
        );
    }
}

/// The caption paragraphs of the body, in order, as their text.
fn captions(s: &Session) -> Vec<String> {
    s.doc
        .body
        .iter()
        .filter_map(|block| match block.as_ref() {
            Block::Para(p) if p.props.style.as_deref() == Some("Caption") => Some(p.text.clone()),
            _ => None,
        })
        .collect()
}

/// The place of the first top-level block that is no paragraph (a table), and of the first caption.
fn places(s: &Session) -> (Option<usize>, Option<usize>) {
    let table = s
        .doc
        .body
        .iter()
        .position(|block| !matches!(block.as_ref(), Block::Para(_)));
    let caption = s.doc.body.iter().position(
        |block| matches!(block.as_ref(), Block::Para(p) if p.props.style.as_deref() == Some("Caption")),
    );
    (table, caption)
}

#[test]
fn a_table_insert_adds_the_caption_its_rule_asks_for_in_one_undo_step() {
    let mut s = Session::new(Document::new());
    s.run(
        "references.autoCaptionRules",
        &json!({ "rules": [{ "kind": "table", "label": "Table", "position": "above" }] }),
    )
    .expect("takes the rules");
    let before = s.doc.clone();
    s.run("insert.table", &json!({ "rows": 2, "cols": 2 }))
        .expect("inserts a table");
    assert_eq!(captions(&s).len(), 1, "one caption");
    assert!(captions(&s)[0].starts_with("Table "), "{:?}", captions(&s));
    let (table, caption) = places(&s);
    assert_eq!(
        caption.map(|c| c + 1),
        table,
        "the caption is right above the table"
    );
    // The caret stays in the table the insert made, so a composite insert's next step acts on it.
    let focus = s.sel.focus.clone();
    assert_eq!(focus.path.0.first().map(|top| *top as usize), table);
    assert!(focus.path.0.len() > 1, "the caret is in a cell");
    s.run("edit.undo", &json!({})).expect("undoes");
    assert!(s.doc.same_content(&before), "one undo takes both back");
}

/// The top-level block that holds the inserted item (a table, or the paragraph with an object in it), and the caption's.
fn item_and_caption(s: &Session) -> (usize, usize) {
    let is_caption = |block: &Block| matches!(block, Block::Para(p) if p.props.style.as_deref() == Some("Caption"));
    let item = s
        .doc
        .body
        .iter()
        .position(|block| match block.as_ref() {
            Block::Para(p) => !is_caption(block) && !p.objects.is_empty(),
            _ => true,
        })
        .expect("the inserted item");
    let caption = s
        .doc
        .body
        .iter()
        .position(|block| is_caption(block))
        .expect("the caption");
    (item, caption)
}

#[test]
fn every_listed_kind_adds_its_caption_with_its_label_and_position() {
    // Each insert with its params, as the app sends them, and the kind its rule names.
    let inserts: [(&str, &str, Value); 7] = [
        ("table", "insert.table", json!({ "rows": 1, "cols": 1 })),
        (
            "picture",
            "insert.picture",
            json!({ "data": PIXEL_PNG, "width": 20 }),
        ),
        ("chart", "insert.chart", json!({ "type": "column" })),
        ("equation", "insert.equation", json!({})),
        (
            "diagram",
            "insert.smartArt",
            json!({ "layout": "basicList" }),
        ),
        ("textBox", "insert.textBox", json!({})),
        ("canvas", "insert.canvas", json!({})),
    ];
    for (kind, insert, params) in inserts {
        for position in ["above", "below"] {
            let mut s = Session::new(Document::from_text("Before"));
            s.run("caret.docEnd", &json!({})).expect("to the end");
            s.run("text.newParagraph", &json!({})).expect("a paragraph");
            s.run(
                "references.autoCaptionRules",
                &json!({ "rules": [{ "kind": kind, "label": "Exhibit", "position": position }] }),
            )
            .expect("takes the rules");
            let before = s.doc.clone();
            s.run(insert, &params)
                .unwrap_or_else(|e| panic!("{insert}: {e}"));
            let shown = captions(&s);
            assert_eq!(shown.len(), 1, "{kind} {position}: one caption");
            assert!(shown[0].starts_with("Exhibit "), "{kind}: {shown:?}");
            let (item, caption) = item_and_caption(&s);
            let next_to = if position == "above" {
                item.checked_sub(1)
            } else {
                Some(item + 1)
            };
            assert_eq!(
                Some(caption),
                next_to,
                "{kind} {position}: the caption is next to the item, on its side"
            );
            s.run("edit.undo", &json!({})).expect("undoes");
            assert!(
                s.doc.same_content(&before),
                "{kind} {position}: one undo takes the insert and its caption back"
            );
        }
    }
}

#[test]
fn repeat_after_a_captioned_insert_repeats_the_insert_with_its_caption() {
    let mut s = Session::new(Document::new());
    s.run(
        "references.autoCaptionRules",
        &json!({ "rules": [{ "kind": "table", "label": "Table", "position": "below" }] }),
    )
    .expect("takes the rules");
    s.run("insert.table", &json!({ "rows": 1, "cols": 1 }))
        .expect("inserts a table");
    s.run("caret.docEnd", &json!({})).expect("to the end");
    // Repeat (F4) is the user's last command, the insert, and not the caption the insert added.
    s.run("edit.repeat", &json!({})).expect("repeats");
    let tables = s
        .doc
        .body
        .iter()
        .filter(|block| !matches!(block.as_ref(), Block::Para(_)))
        .count();
    assert_eq!((tables, captions(&s).len()), (2, 2), "{:?}", captions(&s));
}

#[test]
fn a_macro_records_a_captioned_insert_as_the_insert_alone() {
    let mut s = Session::new(Document::new());
    s.run(
        "references.autoCaptionRules",
        &json!({ "rules": [{ "kind": "table", "label": "Table", "position": "below" }] }),
    )
    .expect("takes the rules");
    s.run("tools.recordMacro", &json!({ "name": "Grid" }))
        .expect("records");
    s.run("insert.table", &json!({ "rows": 1, "cols": 1 }))
        .expect("inserts a table");
    s.run("tools.recordMacro", &json!({})).expect("stops");
    let steps: Vec<&str> = s.macros["Grid"].iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(steps, ["insert.table"], "the caption is the insert's own");
    // Run again, the insert captions itself: one more table and one more caption, never two.
    s.run("caret.docEnd", &json!({})).expect("to the end");
    s.run("tools.macros", &json!({ "run": "Grid" }))
        .expect("runs the macro");
    assert_eq!(captions(&s).len(), 2, "{:?}", captions(&s));
}

#[test]
fn an_insert_with_no_rule_adds_no_caption_and_the_rules_are_replaced_whole() {
    let mut s = Session::new(Document::new());
    s.run(
        "references.autoCaptionRules",
        &json!({ "rules": [{ "kind": "picture", "label": "Figure", "position": "below" }] }),
    )
    .expect("takes the rules");
    s.run("insert.table", &json!({ "rows": 1, "cols": 1 }))
        .expect("inserts a table");
    assert!(captions(&s).is_empty(), "no rule for a table");
    s.run(
        "references.autoCaptionRules",
        &json!({ "rules": [{ "kind": "table", "label": "Table", "position": "below" }] }),
    )
    .expect("takes the rules");
    s.run("references.autoCaptionRules", &json!({ "rules": [] }))
        .expect("no rules");
    s.run("caret.docEnd", &json!({})).expect("to the end");
    s.run("insert.table", &json!({ "rows": 1, "cols": 1 }))
        .expect("inserts a table");
    assert!(captions(&s).is_empty(), "the empty list took the rule away");
    assert!(
        s.run(
            "references.autoCaptionRules",
            &json!({ "rules": [{ "kind": "ole", "label": "Figure" }] })
        )
        .is_err(),
        "an unknown kind is refused"
    );
}

/// A 1 by 1 PNG, base64.
const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
