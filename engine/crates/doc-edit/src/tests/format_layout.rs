//! A character format over a range that reaches an empty paragraph lays that
//! paragraph out again, so the session shows the layout a fresh one of the same document makes.
use serde_json::json;
use ew_doc::Document;
use ew_doc_layout::display::{DisplayOptions, page_display};

use crate::Session;

/// Each page's frame, items and display list, as the property tests' layout digest reads them.
fn pages(s: &Session, l: &ew_doc_layout::DocLayout) -> Vec<String> {
    let opts = DisplayOptions::default();
    l.pages
        .iter()
        .map(|p| {
            format!(
                "{} x {}\n{:?}\n{:?}",
                p.w,
                p.h,
                p.items,
                page_display(&s.doc, p, &opts)
            )
        })
        .collect()
}

/// After each format, over a selection made by Select All or by an extended caret move, the session's layout is the one the
/// same document gets laid out from nothing.
#[test]
fn a_format_over_an_empty_paragraph_lays_it_out_again() {
    let formats = [
        ("format.size", json!({"size": 8})),
        ("format.size", json!({"size": 36})),
        ("format.bold", json!({"value": true})),
        ("format.italic", json!({})),
        ("format.doubleUnderline", json!({})),
        ("format.strikethrough", json!({})),
        ("format.font", json!({"name": "Courier New"})),
        ("format.color", json!({"color": "FF0000"})),
        ("format.highlight", json!({"color": "yellow"})),
    ];
    let selections = [
        ("select.all", json!({})),
        ("caret.left", json!({"extend": true})),
    ];
    for (format, args) in &formats {
        for (select, select_args) in &selections {
            let mut s = Session::new(Document::new());
            s.view.proofing = false;
            s.run("text.newParagraph", &json!({})).expect("Enter");
            // The empty paragraphs' lines are cached before the format.
            s.layout();
            s.run(select, select_args).expect("a selection");
            s.run(format, args).expect("the format");
            let layout = s.layout();
            let edited = pages(&s, &layout);
            s.relayout();
            let layout = s.layout();
            let fresh = pages(&s, &layout);
            assert!(
                edited == fresh,
                "{select} then {format} {args}: the layout differs from a fresh one"
            );
        }
    }
}
