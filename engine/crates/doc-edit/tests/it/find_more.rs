//! Find and Replace's More options against Word's own answers in
//! test/fixtures/word/find/format.json, which scripts/word-find/probe.ps1 made in Word through COM. The document is the probe's
//! (its `doc`), built here the same way; positions are Word's, characters from the body's start with one for each paragraph
//! mark (the probe's text is ASCII).
//!   cargo test -p ew-doc-edit --test it find_more::
use serde_json::{Value, json};
use ew_doc_edit::doc::props::{Align, Highlight, Rgb, TextColor};
use ew_doc_edit::doc::{Document, Pos, StoryRef};
use ew_doc_edit::{Selection, Session};

const PROBE: &str = include_str!("../../../../../test/fixtures/word/find/format.json");

fn probe() -> Value {
    serde_json::from_str(PROBE).expect("format.json is JSON")
}

fn run(s: &mut Session, id: &str, args: Value) -> Value {
    s.run(id, &args)
        .unwrap_or_else(|e| panic!("{id} {args}: {e}"))
}

fn text_of(para: &Value) -> String {
    para["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| run["t"].as_str().expect("t"))
        .collect()
}

/// The probe's document: its paragraphs' text, each run's bold, italic, colour and highlight, a paragraph's style and
/// alignment, and a bold paragraph mark.
fn document(probe: &Value) -> Session {
    let paras = probe["doc"].as_array().expect("doc");
    let mut s = Session::new(Document::new());
    let text: Vec<String> = paras.iter().map(text_of).collect();
    run(
        &mut s,
        "document.setText",
        json!({ "text": text.join("\n") }),
    );
    for (k, para) in paras.iter().enumerate() {
        let target = s
            .doc
            .para_mut(StoryRef::Body, &Pos::body(k, 0).path)
            .expect("a paragraph per probe paragraph");
        if para["style"] == "Heading1" {
            target.props.style = Some("Heading1".to_owned());
        }
        if para["align"] == "center" {
            target.props.align = Some(Align::Center);
        }
        if para["mark"] == "b" {
            target.mark.bold = Some(true);
        }
        let mut at = 0;
        for r in para["runs"].as_array().expect("runs") {
            let len = r["t"].as_str().expect("t").len();
            let bold = r.get("b").is_some();
            let italic = r.get("i").is_some();
            let color = match r["color"].as_str() {
                Some("red") => Some(TextColor::Rgb(Rgb(255, 0, 0))),
                Some("blue") => Some(TextColor::Rgb(Rgb(0, 0, 255))),
                _ => None,
            };
            let highlight = match r["hl"].as_str() {
                Some("yellow") => Some(Highlight::Yellow),
                // Word's wdBrightGreen (4), OOXML `green`.
                Some("green") => Some(Highlight::BrightGreen),
                _ => None,
            };
            target
                .format(at, at + len, &|c| {
                    if bold {
                        c.bold = Some(true);
                    }
                    if italic {
                        c.italic = Some(true);
                    }
                    if color.is_some() {
                        c.color = color;
                    }
                    if highlight.is_some() {
                        c.highlight = highlight;
                    }
                })
                .expect("the run is inside the paragraph");
            at += len;
        }
    }
    assert!(
        s.doc.styles.get("Heading1").is_some(),
        "a new document has Heading 1"
    );
    s
}

/// Word's position of `pos`: the characters of the paragraphs before it, a mark each, then its offset.
fn word_at(s: &Session, pos: &Pos) -> u64 {
    let block = pos.path.last();
    let before: usize = (0..block)
        .map(|k| {
            s.doc
                .para(StoryRef::Body, &Pos::body(k, 0).path)
                .map_or(0, |p| p.text.len() + 1)
        })
        .sum();
    (before + pos.off) as u64
}

fn pos(value: &Value) -> Pos {
    serde_json::from_value(value.clone()).expect("a position")
}

/// The format a probe search's `find` describes, as `edit.findFormat`'s arguments for the find side.
fn find_format(find: &Value) -> Value {
    let mut chr = serde_json::Map::new();
    if find.get("bold").is_some() {
        chr.insert("bold".to_owned(), json!(true));
    }
    if find.get("italic").is_some() {
        chr.insert("italic".to_owned(), json!(true));
    }
    if find["color"] == "red" {
        chr.insert("color".to_owned(), json!("FF0000"));
    }
    if find.get("highlight").is_some() {
        // A highlight in a find format is any colour.
        chr.insert("highlight".to_owned(), json!("yellow"));
    }
    let mut args = json!({ "which": "find", "clear": true, "chr": chr });
    if find["align"] == "center" {
        args["para"] = json!({ "align": "center" });
    }
    if find["style"] == "Heading1" {
        args["style"] = json!("Heading1");
    }
    args
}

#[test]
fn each_search_with_a_format_finds_the_ranges_word_finds() {
    let probe = probe();
    let finds = probe["finds"].as_array().expect("finds");
    assert!(finds.len() >= 13, "the probe's searches");
    for search in finds {
        let mut s = document(&probe);
        let name = search["name"].as_str().expect("name");
        run(&mut s, "edit.findFormat", find_format(&search["find"]));
        let found = run(
            &mut s,
            "edit.find",
            json!({ "text": search["find"]["text"] }),
        );
        let got: Vec<(u64, u64)> = found["matches"]
            .as_array()
            .expect("matches")
            .iter()
            .map(|m| (word_at(&s, &pos(&m["start"])), word_at(&s, &pos(&m["end"]))))
            .collect();
        let want: Vec<(u64, u64)> = search["ranges"]
            .as_array()
            .expect("ranges")
            .iter()
            .map(|r| {
                (
                    r["start"].as_u64().expect("start"),
                    r["end"].as_u64().expect("end"),
                )
            })
            .collect();
        assert_eq!(got, want, "{name}");
    }
}

/// The body as Word's probe lists it after a replace: runs of equal bold, italic, colour (red, blue or other) and highlight
/// (yellow, green or none), each paragraph's mark a "\r" with the mark's own formatting.
fn runs(s: &Session) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut push = |t: &str, key: Value| match out.last_mut() {
        Some(last) if last["key"] == key => {
            let joined = format!("{}{t}", last["t"].as_str().unwrap_or_default());
            last["t"] = json!(joined);
        }
        _ => out.push(json!({ "t": t, "key": key })),
    };
    for path in s.doc.para_paths(StoryRef::Body) {
        let para = s.doc.para(StoryRef::Body, &path).expect("a paragraph");
        let style = para.props.style.as_deref();
        let key = |props| {
            let c = s.doc.styles.resolve_char(style, props);
            let color = match c.color {
                TextColor::Rgb(Rgb(255, 0, 0)) => json!("red"),
                TextColor::Rgb(Rgb(0, 0, 255)) => json!("blue"),
                _ => Value::Null,
            };
            let hl = match c.highlight {
                Some(rgb) if Some(rgb) == Highlight::Yellow.rgb() => json!("yellow"),
                Some(rgb) if Some(rgb) == Highlight::BrightGreen.rgb() => json!("green"),
                _ => Value::Null,
            };
            json!({ "b": c.bold, "i": c.italic, "color": color, "hl": hl })
        };
        for (range, props) in para.run_ranges() {
            push(&para.text[range], key(props));
        }
        push("\r", key(&para.mark));
    }
    out
}

#[test]
fn replace_all_with_a_format_leaves_the_runs_word_leaves() {
    let probe = probe();
    let replaces = probe["replaces"].as_array().expect("replaces");
    assert!(replaces.len() >= 5, "the probe's replaces");
    for case in replaces {
        let mut s = document(&probe);
        let name = case["name"].as_str().expect("name");
        run(&mut s, "edit.findFormat", find_format(&case["find"]));
        let mut chr = serde_json::Map::new();
        if case["replacement"]["bold"] == true {
            chr.insert("bold".to_owned(), json!(true));
        }
        if case["replacement"]["color"] == "red" {
            chr.insert("color".to_owned(), json!("FF0000"));
        }
        run(
            &mut s,
            "edit.findFormat",
            json!({ "which": "replace", "clear": true, "chr": chr }),
        );
        let depth = s.undo_depth();
        run(
            &mut s,
            "edit.replaceAll",
            json!({ "text": case["find"]["text"], "with": case["with"] }),
        );
        assert_eq!(
            s.undo_depth(),
            depth + 1,
            "{name}: the replacements and their format are one undo step"
        );
        let text: String = s.doc.plain_text(StoryRef::Body).replace('\n', "\r");
        let want_text = case["text"].as_str().expect("text");
        assert_eq!(format!("{text}\r"), want_text, "{name}: the text");
        let want: Vec<Value> = case["runs"]
            .as_array()
            .expect("runs")
            .iter()
            .map(|r| {
                json!({ "t": r["t"], "key": { "b": r["b"], "i": r["i"], "color": r["color"], "hl": r["hl"] } })
            })
            .collect();
        assert_eq!(runs(&s), want, "{name}: the runs");
    }
}

/// The selection's Word positions.
fn selected(s: &Session) -> (u64, u64) {
    let (a, b) = s.sel.ordered();
    (word_at(s, &a), word_at(s, &b))
}

#[test]
fn down_and_up_stop_at_the_end_and_all_goes_on_from_the_start() {
    let probe = probe();
    for way in ["down", "up", "all"] {
        let mut s = document(&probe);
        let last = s.doc.para_paths(StoryRef::Body).len() - 1;
        let end = s
            .doc
            .para(StoryRef::Body, &Pos::body(last, 0).path)
            .map_or(0, |p| p.text.len());
        s.sel = Selection::caret(if way == "down" {
            Pos::body(0, 0)
        } else {
            Pos::body(last, end)
        });
        for (n, step) in probe["directions"][way]
            .as_array()
            .expect("steps")
            .iter()
            .enumerate()
        {
            let answer = run(
                &mut s,
                "edit.findNext",
                json!({ "text": "cat", "direction": way }),
            );
            let want = (
                step["start"].as_u64().expect("start"),
                step["end"].as_u64().expect("end"),
            );
            assert_eq!(selected(&s), want, "{way} step {n}");
            if step["found"] == false {
                assert_eq!(
                    (answer["atEnd"].clone(), answer["wrapped"].clone()),
                    (json!(true), json!(false)),
                    "{way} step {n}: the search stops at the end"
                );
            } else {
                assert!(answer.get("atEnd").is_none(), "{way} step {n}: {answer}");
            }
        }
    }
}

#[test]
fn wrap_goes_on_from_the_other_end_once_and_the_format_reads_back() {
    let mut s = document(&probe());
    s.sel = Selection::caret(Pos::body(0, 0));
    let answer = run(
        &mut s,
        "edit.findNext",
        json!({ "text": "Last", "direction": "up" }),
    );
    assert_eq!(answer["atEnd"], true, "nothing above the caret");
    assert_eq!(selected(&s), (0, 0), "the selection stays");
    run(
        &mut s,
        "edit.findNext",
        json!({ "direction": "up", "wrap": true }),
    );
    // "Last cat." is the last paragraph, from 159 (format.json "text").
    assert_eq!(selected(&s), (159, 163), "Up goes on from the end");
    let answer = run(&mut s, "edit.findNext", json!({ "direction": "up" }));
    assert_eq!(answer["atEnd"], true, "wrap was for one search");
    // The format a side holds reads back, its style named.
    run(
        &mut s,
        "edit.findFormat",
        json!({ "which": "find", "chr": { "bold": true } }),
    );
    let side = run(
        &mut s,
        "edit.findFormat",
        json!({ "which": "find", "style": "Heading1" }),
    );
    assert_eq!(
        (
            side["chr"].clone(),
            side["style"].clone(),
            side["styleName"].clone()
        ),
        (
            json!({ "bold": true }),
            json!("Heading1"),
            json!("Heading 1")
        )
    );
    let both = run(&mut s, "edit.findFormat", json!({}));
    assert_eq!(both["find"]["style"], "Heading1");
    assert_eq!(both["replace"], json!({}));
    run(
        &mut s,
        "edit.findFormat",
        json!({ "which": "find", "clear": true }),
    );
    assert_eq!(run(&mut s, "edit.findFormat", json!({}))["find"], json!({}));
    assert!(
        s.run("edit.findFormat", &json!({ "which": "both" }))
            .is_err(),
        "a side is find or replace"
    );
}

#[test]
fn replace_up_with_only_a_format_moves_to_the_match_before() {
    let mut s = Session::new(Document::new());
    run(&mut s, "document.setText", json!({ "text": "cat cat cat" }));
    run(
        &mut s,
        "edit.findFormat",
        json!({ "which": "replace", "chr": { "bold": true } }),
    );
    s.sel = Selection::caret(Pos::body(0, 11));
    let up = json!({ "text": "cat", "with": "", "direction": "up" });
    run(&mut s, "edit.findNext", up.clone());
    assert_eq!(selected(&s), (8, 11), "the last cat");
    run(&mut s, "edit.replace", up.clone());
    assert_eq!(
        selected(&s),
        (4, 7),
        "the replaced cat still matches, so Up goes on to the one before"
    );
    run(&mut s, "edit.replace", up);
    assert_eq!(selected(&s), (0, 3));
    let para = s
        .doc
        .para(StoryRef::Body, &Pos::body(0, 0).path)
        .expect("the paragraph");
    let bold: Vec<bool> = [0, 4, 8]
        .iter()
        .map(|&at| para.props_of_char(at).bold == Some(true))
        .collect();
    assert_eq!(
        bold,
        [false, true, true],
        "each Replace formatted its own cat"
    );
}
