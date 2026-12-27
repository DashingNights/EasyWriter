//! Find and Replace's More options against Word's own answers in
//! test/fixtures/word/find/format.json, which scripts/word-find/probe.ps1 made in Word through COM. The document is the probe's
//! (its `doc`), built here the same way; positions are Word's, characters from the body's start with one for each paragraph
//! mark (the probe's text is ASCII).
//!   cargo test -p ew-doc-edit --test it find_more::
use ew_doc_edit::doc::props::{Align, Highlight, Ink, Rgb, TextColor};
use ew_doc_edit::doc::{Document, Pos, StoryRef};
use ew_doc_edit::{Selection, Session};
use serde_json::{Value, json};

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
            let c = s
                .doc
                .styles
                .resolve_char(s.doc.settings.theme_scope(), style, props);
            let color = match c.color {
                Ink::Rgb(Rgb(255, 0, 0)) => json!("red"),
                Ink::Rgb(Rgb(0, 0, 255)) => json!("blue"),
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

/// The paragraph's text, its own properties, its mark and each character's formatting: what Reject All must give back.
fn shape(s: &Session) -> (String, Value, Value, Vec<Value>) {
    let para = s
        .doc
        .para(StoryRef::Body, &Pos::body(0, 0).path)
        .expect("the paragraph");
    let chars = para
        .text
        .char_indices()
        .map(|(at, _)| json!(para.props_of_char(at)))
        .collect();
    (
        para.text.clone(),
        json!(para.props),
        json!(para.mark),
        chars,
    )
}

/// "one cat two cat" with Track Changes on and a Replace with format of bold and centred: Replace (once) or Replace All of "cat"
/// with `with`.
fn replaced_under_tracking(with: &str, all: bool) -> (Session, (String, Value, Value, Vec<Value>)) {
    let mut s = Session::new(Document::new());
    run(
        &mut s,
        "document.setText",
        json!({ "text": "one cat two cat" }),
    );
    let before = shape(&s);
    run(&mut s, "review.trackChanges", json!({ "value": true }));
    run(
        &mut s,
        "edit.findFormat",
        json!({ "which": "replace", "chr": { "bold": true }, "para": { "align": "center" } }),
    );
    s.sel = Selection::caret(Pos::body(0, 0));
    let args = json!({ "text": "cat", "with": with, "direction": "down" });
    if all {
        run(&mut s, "edit.replaceAll", args);
    } else {
        run(&mut s, "edit.findNext", args.clone());
        run(&mut s, "edit.replace", args);
    }
    (s, before)
}

/// Word's recorder keeps every edit made under Track Changes, a Replace's format included: the match stays a tracked deletion
/// with its own formatting, the new text is a tracked insertion that carries the format, and the format's paragraph properties
/// are a tracked paragraph formatting change. Reject All gives the paragraph back as it was and Accept All the replaced one.
#[test]
fn replace_with_a_format_under_track_changes_is_tracked() {
    for all in [false, true] {
        let (s, _) = replaced_under_tracking("dog", all);
        let para = s
            .doc
            .para(StoryRef::Body, &Pos::body(0, 0).path)
            .expect("the paragraph");
        let (mut deleted, mut inserted) = (String::new(), String::new());
        for (range, props) in para.run_ranges() {
            let text = &para.text[range];
            if props.del.is_some() {
                deleted.push_str(text);
                assert_ne!(
                    props.bold,
                    Some(true),
                    "all {all}: the deleted match keeps its own formatting"
                );
            }
            if props.ins.is_some() {
                inserted.push_str(text);
                assert_eq!(
                    props.bold,
                    Some(true),
                    "all {all}: the insertion carries the format"
                );
                assert!(
                    props.fmt_change.is_none(),
                    "all {all}: formatting an insertion is no change of its own"
                );
            }
        }
        let n = if all { 2 } else { 1 };
        assert_eq!(
            (deleted, inserted),
            ("cat".repeat(n), "dog".repeat(n)),
            "all {all}"
        );
        assert_eq!(para.props.align, Some(Align::Center), "all {all}");
        assert!(
            para.props.fmt_change.is_some(),
            "all {all}: the paragraph's new alignment is a tracked formatting change"
        );
    }
    for all in [false, true] {
        let (mut s, before) = replaced_under_tracking("dog", all);
        run(&mut s, "review.rejectAll", json!({}));
        assert_eq!(
            shape(&s),
            before,
            "all {all}: Reject All gives the paragraph back as it was"
        );

        let (mut s, _) = replaced_under_tracking("dog", all);
        run(&mut s, "review.acceptAll", json!({}));
        let para = s
            .doc
            .para(StoryRef::Body, &Pos::body(0, 0).path)
            .expect("the paragraph");
        let want = if all {
            "one dog two dog"
        } else {
            "one dog two cat"
        };
        assert_eq!(para.text, want, "all {all}");
        assert_eq!(para.props.align, Some(Align::Center), "all {all}");
        assert!(para.props.fmt_change.is_none(), "all {all}");
        assert_eq!(
            para.props_of_char(4).bold,
            Some(true),
            "all {all}: the accepted dog is bold"
        );
        assert!(
            !s.doc.has_tracked_change(),
            "all {all}: nothing is left to review"
        );
    }
}

/// A Replace with nothing to put in and a format only formats the match (format.json "cat-empty-bold"); under Track Changes that
/// is a tracked formatting change, which Reject All takes back.
#[test]
fn a_format_only_replace_under_track_changes_is_a_tracked_formatting_change() {
    for all in [false, true] {
        let (mut s, before) = replaced_under_tracking("", all);
        let para = s
            .doc
            .para(StoryRef::Body, &Pos::body(0, 0).path)
            .expect("the paragraph");
        assert_eq!(para.text, "one cat two cat", "all {all}: the text stays");
        let cat = para.props_of_char(4);
        assert_eq!(cat.bold, Some(true), "all {all}");
        assert!(
            cat.fmt_change.is_some(),
            "all {all}: the bold is a tracked formatting change"
        );
        assert!(cat.ins.is_none() && cat.del.is_none(), "all {all}");
        run(&mut s, "review.rejectAll", json!({}));
        assert_eq!(
            shape(&s),
            before,
            "all {all}: Reject All takes the format back"
        );
    }
}

/// A Down or Up search that stops says which way it went and what it searched for, in Find and Replace's own fields, so the app
/// can ask in the words of that way and go on with the same search. Browse Previous (`edit.findPrevious`) goes back whatever the
/// Search direction.
#[test]
fn a_search_that_stops_says_which_way_it_went_and_what_it_searched() {
    let mut s = Session::new(Document::new());
    run(&mut s, "document.setText", json!({ "text": "cat dog" }));
    s.sel = Selection::caret(Pos::body(0, 7));
    let down = run(
        &mut s,
        "edit.findNext",
        json!({ "text": "cat", "direction": "down", "matchCase": true }),
    );
    assert_eq!(
        (down["atEnd"].clone(), down["back"].clone()),
        (json!(true), json!(false))
    );
    assert_eq!(
        down["search"],
        json!({
            "text": "cat",
            "direction": "down",
            "matchCase": true,
            "wholeWord": false,
            "wildcards": false,
            "matchPrefix": false,
            "matchSuffix": false,
            "ignorePunct": false,
            "ignoreSpace": false,
        })
    );
    s.sel = Selection::caret(Pos::body(0, 0));
    let back = run(&mut s, "edit.findPrevious", json!({}));
    assert_eq!(
        (
            back["atEnd"].clone(),
            back["back"].clone(),
            back["search"]["direction"].clone()
        ),
        (json!(true), json!(true), json!("down"))
    );
    let replaced = run(
        &mut s,
        "edit.replace",
        json!({ "with": "cow", "direction": "up" }),
    );
    assert_eq!(
        (
            replaced["atEnd"].clone(),
            replaced["back"].clone(),
            replaced["search"]["text"].clone()
        ),
        (json!(true), json!(true), json!("cat")),
        "Replace that stops says it too"
    );
}

/// Find and Replace's Format > Frame: a find side holding a frame matches the paragraph whose frame is that frame and no
/// other.
#[test]
fn a_frame_to_find_finds_only_the_framed_paragraph() {
    let mut s = Session::new(Document::new());
    run(
        &mut s,
        "document.setText",
        json!({ "text": "plain cat\nframed cat\nlast cat" }),
    );
    let frame = json!({"w": 144.0, "h": null, "hExact": false, "x": 0.0, "y": 0.0, "xAlign": "right", "yAlign": null,
        "hAnchor": "margin", "vAnchor": "text", "wrap": "around", "hSpace": 9.0, "vSpace": 0.0});
    let framed: ew_doc_edit::doc::props::TextFrame =
        serde_json::from_value(frame.clone()).expect("a frame");
    s.doc
        .para_mut(StoryRef::Body, &ew_doc_edit::doc::Path::top(1))
        .expect("the second paragraph")
        .props
        .frame = Some(framed);
    run(
        &mut s,
        "edit.findFormat",
        json!({ "which": "find", "para": { "frame": frame } }),
    );
    let found = run(&mut s, "edit.find", json!({ "text": "cat" }));
    let starts: Vec<Value> = found["matches"]
        .as_array()
        .expect("matches")
        .iter()
        .map(|m| m["start"]["path"].clone())
        .collect();
    assert_eq!(starts, vec![json!([1])], "{found}");
}
