//! The name of the block that starts each page (`Page::first_block`, which the board's page keys are made from) through random edits,
//! undo and redo, in whole layouts and in layouts made in slices. After every step each page must be named for the block that starts
//! it: the one a fresh layout of the same document names, and, where that block holds the page's first line, the block of that line.
//! It must also have the number the fresh layout gives it. The edits are page moves, typing, splitting and joining paragraphs, deleting a range, tables, page and section breaks, undo and
//! redo, and blocks swapped outside a command (the shape of a paste). The probe's
//! random numbers are its own, so a seed is the same run on every machine.
//!   cargo test -p ew-doc-edit --test it page_names::
use std::sync::Arc;

use serde_json::json;
use ew_doc_edit::doc::{Block, Document, Paragraph, Pos, StoryRef, para_block};
use ew_doc_edit::layout::Placed;
use ew_doc_edit::{Selection, Session};

use crate::settle_bound::SettleBound;

/// The sequences run, and the edits in each.
const SEEDS: u64 = 150;
const STEPS: usize = 30;

/// Slices of a layout made in slices that take no time: each does one unit of work, so a run is the same on a fast machine
/// and a slow one.
const NO_TIME: f64 = 0.0;
/// Slices of 50 ms: they end where the machine's clock says, so runs differ by machine and by load.
const SHORT: f64 = 50.0;
/// Slices of a second, which lay most documents here out in one.
const LONG: f64 = 1000.0;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn long(n: usize, tag: usize) -> String {
    (0..n)
        .map(|i| format!("t{tag}w{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn start_doc(r: &mut Rng) -> Document {
    let mut d = Document::new();
    let n = 6 + r.below(8);
    d.body = (0..n)
        .map(|i| {
            let words = match r.below(4) {
                0 => 2,
                1 => 40,
                2 => 250,
                _ => 600,
            };
            let mut q = Paragraph::with_text(&long(words, i), Default::default());
            q.props.page_break_before = (i > 0 && r.below(2) == 0).then_some(true);
            para_block(q)
        })
        .collect();
    d
}

fn paras(s: &Session) -> Vec<(usize, usize)> {
    s.doc
        .body
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.as_para().map(|p| (i, p.len())))
        .collect()
}

fn pos(s: &Session, r: &mut Rng) -> Option<Pos> {
    let ps = paras(s);
    let (b, len) = *ps.get(r.below(ps.len()))?;
    let off = match r.below(3) {
        0 => 0,
        1 => len,
        _ => r.below(len + 1),
    };
    Some(Pos::body(b, off))
}

/// Each page's first block as the layout names it, with the block of the page's first body line and the page's number.
fn names(s: &mut Session) -> Vec<(u32, Option<u32>, u32)> {
    let l = s.layout();
    l.pages
        .iter()
        .map(|p| {
            let first_line = p.items.iter().find_map(|it| match it {
                Placed::Lines {
                    story: StoryRef::Body,
                    path,
                    ..
                } => path.0.first().copied(),
                _ => None,
            });
            (p.first_block, first_line, p.number)
        })
        .collect()
}

/// One random edit, and a line saying what it was.
fn op(s: &mut Session, r: &mut Rng) -> String {
    let k = r.below(12);
    let pages = s.layout().pages.len();
    match k {
        0 | 1 => {
            let (from, before) = (r.below(pages), r.below(pages + 1));
            let res = s.run("page.move", &json!({"from": from, "before": before}));
            format!("page.move {from}->{before} {}", res.is_ok())
        }
        2 => {
            let Some(p) = pos(s, r) else {
                return "skip".into();
            };
            s.sel = Selection::caret(p.clone());
            let res = s.run("text.insert", &json!({"text": "typed words here "}));
            format!("type at {:?} {}", (p.path.0.first(), p.off), res.is_ok())
        }
        3 => {
            let Some(p) = pos(s, r) else {
                return "skip".into();
            };
            s.sel = Selection::caret(p.clone());
            let res = s.run("text.newParagraph", &json!({}));
            format!("split at {:?} {}", (p.path.0.first(), p.off), res.is_ok())
        }
        4 => {
            // Delete forward at a paragraph's end: it joins the next.
            let ps = paras(s);
            let Some(&(b, len)) = ps.get(r.below(ps.len())) else {
                return "skip".into();
            };
            s.sel = Selection::caret(Pos::body(b, len));
            let res = s.run("text.delete", &json!({}));
            format!("join at {b} {}", res.is_ok())
        }
        5 => {
            let (Some(a), Some(f)) = (pos(s, r), pos(s, r)) else {
                return "skip".into();
            };
            s.sel = Selection {
                anchor: a.clone(),
                focus: f.clone(),
            };
            let res = s.run("text.delete", &json!({}));
            format!(
                "delete {:?}..{:?} {}",
                (a.path.0.first(), a.off),
                (f.path.0.first(), f.off),
                res.is_ok()
            )
        }
        6 => {
            let Some(p) = pos(s, r) else {
                return "skip".into();
            };
            s.sel = Selection::caret(p.clone());
            let res = s.run("insert.table", &json!({"rows": 2, "cols": 2}));
            format!("table at {:?} {}", (p.path.0.first(), p.off), res.is_ok())
        }
        7 => {
            let Some(p) = pos(s, r) else {
                return "skip".into();
            };
            s.sel = Selection::caret(p.clone());
            let kind = if r.below(2) == 0 { "nextPage" } else { "page" };
            let res = s.run("layout.break", &json!({"kind": kind}));
            format!(
                "break {kind} at {:?} {}",
                (p.path.0.first(), p.off),
                res.is_ok()
            )
        }
        8 | 9 => format!("undo {}", s.run("edit.undo", &json!({})).is_ok()),
        10 => format!("redo {}", s.run("edit.redo", &json!({})).is_ok()),
        _ => {
            // Blocks swapped outside a command.
            let n = s.doc.body.len();
            let (a, b) = (r.below(n), r.below(n));
            s.doc.body.swap(a, b);
            s.touch();
            format!("swap {a} {b}")
        }
    }
}

/// One run of `STEPS` edits from `seed`: the checks made, or what went wrong with the steps that led to it.
fn run_seed(seed: u64, slice_ms: f64) -> Result<usize, String> {
    let mut r = Rng(seed.wrapping_mul(7919).wrapping_add(17));
    let mut s = Session::new(start_doc(&mut r));
    s.layout();
    let mut log: Vec<String> = Vec::new();
    let mut checks = 0;
    for _ in 0..STEPS {
        let sliced = r.below(4) == 0;
        if sliced {
            s.set_layout_ahead(Some(1));
        }
        log.push(format!(
            "{}{}",
            if sliced { "[sliced] " } else { "" },
            op(&mut s, &mut r)
        ));
        if sliced {
            // A second edit before the rest is laid out, sometimes.
            if r.below(2) == 0 {
                log.push(format!("[sliced2] {}", op(&mut s, &mut r)));
            }
            let mut bound = SettleBound::new(&s);
            while !s.advance_layout(slice_ms).settled() {
                if let Err(e) = bound.check(&s, format_args!("the slices")) {
                    return Err(format!(
                        "seed {seed}, {slice_ms} ms slices: {e}\n  {}",
                        log.join("\n  ")
                    ));
                }
            }
            s.set_layout_ahead(None);
        }
        let fail = |what: String| {
            format!(
                "seed {seed}, {slice_ms} ms slices: {what}\n  {}",
                log.join("\n  ")
            )
        };
        if !s.layout().settled() {
            return Err(fail("unsettled after the slices".into()));
        }
        let got = names(&mut s);
        let fresh = names(&mut Session::new(s.doc.clone()));
        checks += 1;
        if got.len() != fresh.len() {
            return Err(fail(format!(
                "{} pages, a fresh layout has {}",
                got.len(),
                fresh.len()
            )));
        }
        let (mut wrong, mut from_line, mut numbered) = (Vec::new(), Vec::new(), Vec::new());
        for (i, (g, f)) in got.iter().zip(&fresh).enumerate() {
            if g.0 != f.0 {
                wrong.push(i);
            }
            if g.2 != f.2 {
                numbered.push(i);
            }
            // Where the block a fresh layout starts the page with holds the page's first line, that block is the line's.
            if let (Some(line), Some(fresh_line)) = (g.1, f.1)
                && f.0 == fresh_line
                && g.0 != line
            {
                from_line.push(i);
            }
        }
        if !wrong.is_empty() || !from_line.is_empty() || !numbered.is_empty() {
            return Err(fail(format!(
                "pages {wrong:?} are not named as a fresh layout names them, {from_line:?} not for the block of their first line, {numbered:?} not numbered as it numbers them\n  got   {got:?}\n  fresh {fresh:?}"
            )));
        }
    }
    Ok(checks)
}

/// The runs of `seeds` with slices of `slice_ms`, across the machine's cores (each run is a session of its own): what went
/// wrong in those that failed.
fn failures_of(seeds: &[u64], slice_ms: f64) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let mut failures: Vec<(u64, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    seeds
                        .iter()
                        .skip(t)
                        .step_by(threads)
                        .filter_map(|seed| run_seed(*seed, slice_ms).err().map(|e| (*seed, e)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    failures.sort_by_key(|(seed, _)| *seed);
    failures.into_iter().map(|(_, e)| e).collect()
}

/// Every seed's run with slices of `slice_ms`.
fn probe(slice_ms: f64) {
    let seeds: Vec<u64> = (0..SEEDS).collect();
    let failures = failures_of(&seeds, slice_ms);
    assert!(
        failures.is_empty(),
        "{} of {} runs failed\n{}",
        failures.len(),
        seeds.len(),
        failures.join("\n")
    );
}

#[test]
fn every_page_is_named_for_the_block_that_starts_it_through_random_edits_undo_and_redo() {
    probe(NO_TIME);
}

#[test]
fn every_page_is_named_for_the_block_that_starts_it_with_slices_of_50_ms() {
    probe(SHORT);
}

#[test]
fn every_page_is_named_for_the_block_that_starts_it_with_slices_of_1000_ms() {
    probe(LONG);
}

/// A document of `words` paragraphs, each after the first on a page of its own.
fn paged(words: &[&str]) -> Session {
    let mut d = Document::new();
    d.body = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let mut q = Paragraph::with_text(w, Default::default());
            q.props.page_break_before = (i > 0).then_some(true);
            para_block(q)
        })
        .collect();
    Session::new(d)
}

/// The stable id of the first table in the body.
fn table_id(s: &Session) -> u32 {
    s.doc
        .body
        .iter()
        .find_map(|b| match &**b {
            Block::Table(t) => Some(t.id.0),
            _ => None,
        })
        .expect("a table in the body")
}

// A table inserted before the block a page began with is the block that starts the page now: the layout takes the page it was
// filling over from its mark, and that page must not keep the name of the block the table went in front of.
#[test]
fn a_table_inserted_at_the_start_of_the_document_is_the_block_that_starts_the_first_page() {
    let mut s = paged(&["one", "two", "three"]);
    let before = names(&mut s);
    s.sel = Selection::caret(Pos::body(0, 0));
    s.run("insert.table", &json!({"rows": 2, "cols": 2}))
        .unwrap();
    // The layout gives the new block its id.
    let got = names(&mut s);
    let table = table_id(&s);
    assert_eq!(
        got[0].0, table,
        "the table starts page 1: {before:?} then {got:?}"
    );
    assert_eq!(
        got,
        names(&mut Session::new(s.doc.clone())),
        "as a fresh layout names the pages"
    );
}

// The same in a document whose first section ends with a next-page break (the section's first page is the first page of the document):
// the pages after the table are named as they were, and the first is the table's.
#[test]
fn a_table_inserted_at_the_top_of_a_next_page_section_is_the_block_that_starts_its_page() {
    let mut s = paged(&["one", "two"]);
    // Break the first paragraph's section here: "two" begins the next section, on a page of its own.
    s.sel = Selection::caret(Pos::body(0, 3));
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    let before = names(&mut s);
    s.sel = Selection::caret(Pos::body(0, 0));
    s.run("insert.table", &json!({"rows": 2, "cols": 2}))
        .unwrap();
    let got = names(&mut s);
    let table = table_id(&s);
    assert_eq!(
        got[0].0, table,
        "the table starts the first section's page: {before:?} then {got:?}"
    );
    assert_eq!(got[1..], before[1..], "the pages after it keep their names");
    assert_eq!(
        got,
        names(&mut Session::new(s.doc.clone())),
        "as a fresh layout names the pages"
    );
}

/// A document of paragraphs of `words` words each (as the probe writes them), those `breaks` names starting a page.
fn worded(words: &[usize], breaks: &[usize]) -> Session {
    let mut d = Document::new();
    d.body = words
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut q = Paragraph::with_text(&long(*n, i), Default::default());
            q.props.page_break_before = breaks.contains(&i).then_some(true);
            para_block(q)
        })
        .collect();
    Session::new(d)
}

/// Lays out the rest of a layout made in slices of no time, and stops slicing.
fn settle(s: &mut Session) {
    let mut bound = SettleBound::new(s);
    while !s.advance_layout(NO_TIME).settled() {
        bound.slice(s, format_args!("slices of no time"));
    }
    s.set_layout_ahead(None);
    assert!(s.layout().settled(), "the layout settles");
}

/// The pages as a fresh layout of the same document names them.
fn fresh(s: &Session) -> Vec<(u32, Option<u32>, u32)> {
    names(&mut Session::new(s.doc.clone()))
}

// The first block swapped with the fourth (the shape of a paste) while the layout goes on in slices: the walk lays the pages out
// again from the mark before the first block, and the marks before it, the document's top among them, named the block that
// had been first. A pass done again from the top then began where that block went, and the three blocks before it were lost.
#[test]
fn the_first_block_swapped_while_laid_out_in_slices_keeps_every_page() {
    let mut s = worded(&[40, 2, 40, 600, 250, 600], &[3, 5]);
    s.layout();
    s.set_layout_ahead(Some(1));
    s.doc.body.swap(0, 3);
    s.touch();
    settle(&mut s);
    assert_eq!(names(&mut s), fresh(&s));
}

// The same while a layout made from the start in slices is still under way: the edit goes on from the paused pass's marks.
#[test]
fn the_first_block_swapped_while_a_layout_is_still_being_made_keeps_every_page() {
    let mut s = worded(&[40, 2, 40, 600, 250, 600], &[3, 5]);
    s.set_layout_ahead(Some(1));
    assert!(
        !s.layout().settled(),
        "the layout pauses after the first page"
    );
    s.doc.body.swap(0, 3);
    s.touch();
    settle(&mut s);
    assert_eq!(names(&mut s), fresh(&s));
}

// The edit's walk goes on before the block with the number its mark was before, not where the mark's old block went: it lays
// out the edited page and the next and pauses, rather than giving up and laying the pass out again from the start.
#[test]
fn an_edit_at_a_paused_layouts_mark_lays_out_again_from_that_mark() {
    let mut s = worded(&[40, 2, 40, 600, 250, 600], &[3, 5]);
    s.set_layout_ahead(Some(1));
    assert!(
        !s.layout().settled(),
        "the layout pauses after the first page"
    );
    s.doc.body.swap(0, 3);
    s.touch();
    assert!(!s.layout().settled(), "the edit's walk pauses");
    let got = names(&mut s);
    let fresh = fresh(&s);
    assert!(
        got.len() >= 2,
        "the edit's walk lays out the edited page and the next, not the pass again from the start: {got:?}"
    );
    assert_eq!(got[..], fresh[..got.len()], "as a fresh layout names them");
}

// A walk that takes the old pages over part way down a page keeps the old pass's marks after that point on the page, which
// kept the page as the old pass had filled it: the top of the page held blocks a page move had put there. Undone, the layout
// went on from one of those marks and began the page with a block the undo had taken away.
#[test]
fn undoing_a_page_move_made_while_laid_out_in_slices_keeps_each_page_its_blocks() {
    let mut s = worded(&[40, 600, 2, 600, 600, 40, 250, 600, 40, 40, 250, 2], &[10]);
    s.layout();
    s.sel = Selection::caret(Pos::body(6, 153));
    s.run("insert.table", &json!({"rows": 2, "cols": 2}))
        .expect("a table goes in");
    s.layout();
    s.set_layout_ahead(Some(1));
    s.run("page.move", &json!({"from": 1, "before": 3}))
        .expect("the page moves");
    settle(&mut s);
    for _ in 0..2 {
        s.run("edit.undo", &json!({})).expect("undo");
        assert_eq!(names(&mut s), fresh(&s));
    }
}

// The last block ends a section, so a section with no blocks follows: a layout made in slices recorded a mark at that section's
// top, which names no block, paused there, could not go on, and began again from the start, for ever.
#[test]
fn a_layout_in_slices_settles_when_the_last_block_ends_a_section() {
    let mut d = worded(&[600, 600, 600, 40], &[]).doc;
    if let Some(Block::Para(p)) = d.body.last_mut().map(Arc::make_mut) {
        p.section = Some(Default::default());
    }
    let mut s = Session::new(d);
    s.set_layout_ahead(Some(1));
    settle(&mut s);
    assert_eq!(names(&mut s), fresh(&s));
}

// A section that starts on the next page after a paragraph ending in a page break: the break starts a page that the section's
// first page takes back. An edit's walk that came back to the old pass at the section's top took the old pages over on that
// page, which still had the paragraph's name (and its section), not the first page of the section in its place.
#[test]
fn joining_paragraphs_before_a_page_break_and_a_next_page_section_keeps_the_sections_page_its_name()
{
    let mut s = worded(&[600, 40, 2, 40, 2], &[2, 3, 4]);
    s.layout();
    let end = s.doc.body[3].as_para().map_or(0, |p| p.len());
    s.sel = Selection::caret(Pos::body(3, end));
    s.run("layout.break", &json!({"kind": "page"}))
        .expect("a page break goes in");
    let end = s.doc.body[3].as_para().map_or(0, |p| p.len());
    s.sel = Selection::caret(Pos::body(3, end));
    s.run("layout.break", &json!({"kind": "nextPage"}))
        .expect("a section break goes in");
    assert_eq!(names(&mut s), fresh(&s), "before the join");
    s.sel = Selection::caret(Pos::body(1, s.doc.body[1].as_para().map_or(0, |p| p.len())));
    s.run("text.delete", &json!({}))
        .expect("the paragraphs join");
    assert_eq!(names(&mut s), fresh(&s));
}

// The pass in slices pauses at the top of the second section's first page, before its first block, and the edit swaps that
// block with the next: the pass goes on from that mark, its last, with the page it was filling, both named for the block now
// first in the section.
#[test]
fn blocks_swapped_where_a_layout_in_slices_paused_keep_the_page_its_name() {
    let mut d = worded(&[600, 40, 40], &[]).doc;
    if let Some(Block::Para(p)) = d.body.first_mut().map(Arc::make_mut) {
        p.section = Some(Default::default());
    }
    let mut s = Session::new(d);
    s.set_layout_ahead(Some(2));
    assert!(!s.layout().settled(), "the layout pauses");
    s.doc.body.swap(1, 2);
    s.touch();
    settle(&mut s);
    assert_eq!(names(&mut s), fresh(&s));
}
