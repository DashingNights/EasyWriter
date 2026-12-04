//! On the desktop a settled session shows the pages its PDF and print layout gives, whatever fonts loaded while it laid the
//! Word fixture out; and what the fixture's first layout costs in fonts.
//!   cargo test -p ew-doc-edit --lib font_guards::
use std::time::Instant;

use ew_fonts::FontDb;

use super::layout_ids::fixture;
use super::totals_relayout::page_sig;

/// The session laid out as the host does (core.rs `laid_out`: its own font scope, laid out again while the scope grew), then
/// its `export_layout`, which starts from a new layout cache.
#[test]
fn a_settled_session_has_the_pages_of_its_pdf_layout() {
    const SCOPE: u64 = 424_242;
    let Some(mut s) = fixture() else {
        return;
    };
    ew_fonts::enter_font_scope(SCOPE);
    let mut shown = s.layout();
    for _ in 0..3 {
        if !shown.settled() || !ew_fonts::font_scope_grew() {
            break;
        }
        FontDb::global().scope_changed();
        s.fonts_changed();
        shown = s.layout();
    }
    let pdf = s.export_layout();
    ew_fonts::drop_font_scope(SCOPE);
    assert!(shown.settled(), "the session's layout is whole");
    let first = shown
        .pages
        .iter()
        .zip(&pdf.pages)
        .position(|(a, b)| page_sig(a) != page_sig(b));
    assert_eq!(
        first, None,
        "the first page that differs from the PDF layout"
    );
    assert_eq!(shown.pages.len(), pdf.pages.len(), "pages");
}

/// What the fixture's first whole layout in a new process leaves loaded, and the first search for a character no installed
/// font maps on a new database (every installed file read once to index it). Time from a release build.
#[test]
#[ignore = "a measure: cargo test --release -p ew-doc-edit --lib session::font_guards::first_layout_font_cost -- --ignored --exact --nocapture"]
fn first_layout_font_cost() {
    let Some(mut s) = fixture() else {
        return;
    };
    let db = FontDb::global();
    let t = Instant::now();
    let l = s.layout();
    let layout_ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(l.settled(), "the first layout is whole");
    let (indexed, loaded) = db.font_files_read();
    println!(
        "first layout: pages {} ms {layout_ms:.1} loaded_font_bytes {} files_indexed {indexed} files_loaded {loaded}",
        l.pages.len(),
        db.loaded_font_bytes()
    );
    let fresh = FontDb::with_font_dirs(ew_fonts::system_font_dirs());
    fresh.has_family("Arial");
    let t = Instant::now();
    let found = fresh.fallback_for('\u{10FFFD}', 0);
    let search_ms = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "uncovered search on a new database: ms {search_ms:.1} found {:?} loaded_font_bytes {}",
        found.map(|f| f.family.clone()),
        fresh.loaded_font_bytes()
    );
}
