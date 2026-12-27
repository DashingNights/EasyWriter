//! File > Print's preview shows the pages the print prints: while it shows (`file.printPreview`), the session's view is laid out
//! as `export_layout_with` lays the document out for the print, with Print Markup on or off, whatever markup the view shows.
//!   cargo test -p ew-doc-edit --test it print_preview::
use ew_doc_edit::doc::{Document, Pos};
use ew_doc_edit::{Selection, Session};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, args: Value) -> Value {
    s.run(id, &args)
        .unwrap_or_else(|e| panic!("{id} {args}: {e}"))
}

/// Each page's size: what the preview draws and counts.
fn pages(l: &ew_doc_edit::layout::DocLayout) -> Vec<(f32, f32)> {
    l.pages.iter().map(|p| (p.w, p.h)).collect()
}

#[test]
fn the_print_preview_lays_the_view_out_as_the_print_does() {
    let line = "A paragraph long enough to fill most of a line on the page, so that the pages fill quickly.";
    let text = vec![line; 160].join("\n");
    let mut s = Session::new(Document::from_text(&text));
    run(&mut s, "review.trackChanges", json!({ "value": true }));
    // Half the document a tracked deletion: No Markup leaves it out of the view, and the print keeps it.
    s.sel = Selection {
        anchor: Pos::body(0, 0),
        focus: Pos::body(80, 0),
    };
    run(&mut s, "text.delete", json!({}));
    s.sel = Selection {
        anchor: Pos::body(100, 0),
        focus: Pos::body(100, 11),
    };
    run(&mut s, "review.newComment", json!({ "text": "A note" }));
    run(&mut s, "review.markup", json!({ "value": "noMarkup" }));
    let view = pages(&s.layout());
    run(&mut s, "file.printPreview", json!({ "value": true }));
    for markup in [false, true, false] {
        run(&mut s, "file.printMarkup", json!({ "value": markup }));
        let print = pages(&s.export_layout_with(markup));
        assert_ne!(
            view, print,
            "Print Markup {markup}: the print's pages differ from the view's"
        );
        assert_eq!(
            pages(&s.layout()),
            print,
            "Print Markup {markup}: the preview's pages are the print's"
        );
    }
    run(&mut s, "file.printPreview", json!({ "value": false }));
    assert_eq!(pages(&s.layout()), view, "the view's own pages after");
}
