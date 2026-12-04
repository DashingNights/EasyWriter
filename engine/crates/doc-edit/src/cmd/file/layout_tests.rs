//! `document.layout`'s caret `line` and `column` and its pages' `label`: the numbers Word's status bar shows as Line Number, Column
//! and Formatted Page Number. Expected values come from Word's definitions, not from a run of the code: a line
//! counts from the top of the caret's page, a column from the start of its line, and a page number is written in its section's
//! format.

use serde_json::{Value, json};
use ew_doc::{Document, Pos};
use ew_doc_layout::Placed;

use crate::{Selection, Session};

/// `n` words that wrap into several lines on a page.
fn words(n: usize) -> String {
    (0..n)
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn summary(s: &mut Session) -> Value {
    s.run("document.layout", &json!({}))
        .expect("document.layout answers")
}

/// The byte offsets where the first paragraph's lines start, as the layout broke them.
fn line_starts(s: &mut Session) -> Vec<usize> {
    let layout = s.layout();
    layout.pages[0]
        .items
        .iter()
        .find_map(|item| match item {
            Placed::Lines { para, .. } => Some(para.lines.iter().map(|line| line.start).collect()),
            _ => None,
        })
        .expect("the first page holds a paragraph")
}

#[test]
fn the_caret_on_the_second_lines_fourth_character_is_line_2_column_4() {
    let mut s = Session::new(Document::from_text(&words(120)));
    let starts = line_starts(&mut s);
    assert!(
        starts.len() >= 3,
        "a paragraph of three or more lines: {starts:?}"
    );
    s.sel = Selection::caret(Pos::body(0, starts[1] + 3));
    let caret = summary(&mut s)["caret"].clone();
    assert_eq!(caret["line"], 2, "{caret}");
    assert_eq!(caret["column"], 4, "{caret}");

    s.sel = Selection::caret(Pos::body(0, 0));
    let caret = summary(&mut s)["caret"].clone();
    assert_eq!(
        (caret["line"].clone(), caret["column"].clone()),
        (json!(1), json!(1))
    );

    s.sel = Selection::caret(Pos::body(0, starts[2]));
    let caret = summary(&mut s)["caret"].clone();
    assert_eq!(
        (caret["line"].clone(), caret["column"].clone()),
        (json!(3), json!(1))
    );
}

#[test]
fn a_column_counts_characters_not_bytes() {
    // "é" and "ö" take two bytes each.
    let text = "h\u{e9}llo w\u{f6}rld";
    let mut s = Session::new(Document::from_text(text));
    let before_r = text.find('r').expect("an r");
    s.sel = Selection::caret(Pos::body(0, before_r));
    let caret = summary(&mut s)["caret"].clone();
    // Eight characters come before the r: h, é, l, l, o, a space, w and ö.
    assert_eq!(caret["column"], 9, "{caret}");
}

#[test]
fn a_line_counts_from_the_top_of_the_carets_page() {
    // One short paragraph per line, so the document runs over several pages.
    let text = (0..150)
        .map(|i| format!("Line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut s = Session::new(Document::from_text(&text));
    let blocks = s.doc.body.len();
    s.sel = Selection::caret(Pos::body(blocks - 1, 0));
    let reply = summary(&mut s);
    let page = reply["caret"]["page"].as_u64().expect("a caret page") as usize;
    assert!(page >= 1, "the last line is not on the first page: {reply}");
    // The caret is on the last line of its page, so its line number is the page's line count.
    assert_eq!(
        reply["caret"]["line"], reply["pages"][page]["lines"],
        "{reply}"
    );
    s.sel = Selection::caret(Pos::body(0, 0));
    assert_eq!(summary(&mut s)["caret"]["line"], 1);
}

#[test]
fn a_page_label_is_its_number_in_its_sections_format() {
    let mut s = Session::new(Document::from_text("First page text"));
    let plain = summary(&mut s);
    assert_eq!(plain["pages"][0]["label"], "1");
    // Format Page Numbers: lower-case Roman numerals starting at 3, so the first page reads iii.
    s.run(
        "layout.pageNumberFormat",
        &json!({ "format": "lowerRoman", "start": 3 }),
    )
    .expect("format the numbers");
    let roman = summary(&mut s);
    assert_eq!(roman["pages"][0]["number"], 3, "{roman}");
    assert_eq!(roman["pages"][0]["label"], "iii", "{roman}");
}
