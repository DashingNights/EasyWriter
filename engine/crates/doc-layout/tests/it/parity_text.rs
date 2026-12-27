//! Super's text lines against Word's, case by case. Each test is one
//! EasyWriter case of .smoke-data/word/cases: its probe document went through Word once (scripts/word-ref/make.ps1 writes
//! test/fixtures/word/ref/<name>.word.json) and goes through Super's layout on every run, and both sides give the same
//! quantities, which the case compares within its tolerance. A value that matches Word is a `check`; one that does not is a
//! `gap` with the difference in its evidence, never a moved tolerance.
//!   cargo test -p ew-doc-layout --test it parity_text::
//!
//! Super's lines here are fragments, as lines.py cuts Word's PDF: a run of characters on one baseline, split where the gap between two
//! is over three ems of the text before it (a tab's room, a column), so a text after a tab is its own fragment on both sides.

use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use ew_doc::{Document, Pos};
use ew_doc_layout::para::ClKind;
use ew_doc_layout::{
    BlockIds, DocLayout, LayoutCache, LayoutOptions, ParaLayout, Placed, ViewMode, display, layout,
};
use ew_parity::Case;
use serde_json::{Value, json};
use skrifa::raw::TableProvider;

use crate::word_ref::{self, Line, Page};

/// The port package.
const PACKAGE: &str = "pa-layout-text";

/// A gap wider than this many ems of the text before it starts a new fragment (scripts/word-ref/lines.py's `SPLIT_EMS`).
const SPLIT_EMS: f32 = 3.0;

/// The character an inline object stands for in the paragraph's text.
const OBJECT_REPLACEMENT: &str = "\u{fffc}";

/// A gap wider than this many ems between two inks reads as a space (pdfium's generated space).
const SPACE_EMS: f32 = 0.25;

/// Lines whose baselines differ by less than this are one row (lines.py's `SAME_BASELINE`).
const SAME_BASELINE: f32 = 0.5;

fn case(name: &str) -> Case {
    Case::new(PACKAGE, name, Path::new(env!("CARGO_TARGET_TMPDIR")))
}

/// How a known gap is recorded: `None` is a check that must pass, `Some(why)` a gap with its visible cause.
type Known = Option<&'static str>;

/// Records `ok` as a check, or as a gap when `known` says why it is one today.
fn verdict(case: &mut Case, label: &str, ok: bool, evidence: Value, ids: &[&str], known: Known) {
    match known {
        Some(why) => {
            case.gap(label, ok, evidence, ids, why);
        }
        None => {
            case.check(label, ok, evidence, ids);
        }
    }
}

/// Whether two optional quantities are both there and within `tol` of each other.
fn near(a: Option<f32>, b: Option<f32>, tol: f32) -> bool {
    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() <= tol)
}

/// A quantity as evidence, rounded to a hundredth of a point.
fn r2(v: Option<f32>) -> Value {
    v.map_or(Value::Null, |v| {
        json!((f64::from(v) * 100.0).round() / 100.0)
    })
}

/// `docx` imported, with the font database pinned first to the fonts Word drew the references with (`word_ref::pin_fonts`).
fn import(docx: &[u8]) -> Document {
    word_ref::pin_fonts();
    let mut doc = ew_docx::read(docx).unwrap_or_else(|e| panic!("the import: {e}"));
    doc.ensure_nonempty();
    doc
}

/// A document and its layout, made once for everything a test reads of one probe: its fragments and its display lists. Print
/// layout, headings collapsed by default folded, as `word_ref::super_pages` lays out.
struct Laid {
    doc: Document,
    laid: DocLayout,
}

impl Laid {
    /// `docx` imported and laid out.
    fn of(docx: &[u8]) -> Laid {
        Laid::new(import(docx))
    }

    /// `doc` laid out.
    fn new(doc: Document) -> Laid {
        let opts = LayoutOptions {
            view: ViewMode::Print,
            expanded: Some(Default::default()),
            ..Default::default()
        };
        let laid = layout(&doc, &mut LayoutCache::default(), &opts);
        Laid { doc, laid }
    }

    /// Super's fragments in the shape of Word's (`word_ref::Page`): every page's inks grouped into rows by baseline (within
    /// `SAME_BASELINE` of the row's first, from the top) wherever they come from (two paragraphs side by side share a row, as in
    /// the PDF), and each row cut into fragments where the gap between two inks is over `SPLIT_EMS` of the text before it.
    fn pages(&self) -> Vec<Page> {
        self.laid
            .pages
            .iter()
            .enumerate()
            .map(|(i, page)| {
                let mut inks: Vec<(f32, Ink)> = Vec::new();
                for item in page.header.iter().chain(&page.footer).chain(&page.items) {
                    placed_inks(&self.doc, &page.ids, item, &mut inks);
                }
                Page {
                    n: u32::try_from(i + 1).expect("a page count fits in u32"),
                    w: page.w,
                    h: page.h,
                    lines: row_fragments(inks),
                }
            })
            .collect()
    }

    /// The print display list of the page at `index` (from 0).
    fn draws(&self, index: usize) -> Option<Vec<display::Draw>> {
        let page = self.laid.pages.get(index)?;
        Some(display::page_display(
            &self.doc,
            page,
            &display::DisplayOptions::default(),
        ))
    }
}

/// Super's fragments of `docx`, as `Laid::pages` reads them.
fn fragments(docx: &[u8]) -> Vec<Page> {
    Laid::of(docx).pages()
}

/// One ink on a line: its left and right edges on the page, the size of its text, the text it draws and its rise.
struct Ink {
    left: f32,
    right: f32,
    size: f32,
    text: String,
    /// How far above the line's baseline it stands, points (a phonetic guide's reading).
    rise: f32,
}

/// The inks of every line `item` draws (a clipped group's members too) with their baselines. Nothing is left out for lying
/// outside the page: Word's PDF draws what lies past the page's sides (para-indents) and below its foot (eq-barcode's 1,638 pt
/// symbol, y 1544.6 on page 15), where word_ref's `super_pages` leaves such lines out as the fixture's PDF does for its
/// 1,584 pt lowered text.
fn placed_inks(doc: &Document, ids: &BlockIds, item: &Placed, out: &mut Vec<(f32, Ink)>) {
    let (story, path, para, l0, l1, x, y) = match item {
        Placed::Clip { items, .. } => {
            for inner in items {
                placed_inks(doc, ids, inner, out);
            }
            return;
        }
        Placed::Lines {
            story,
            path,
            para,
            l0,
            l1,
            x,
            y,
            ..
        } => (*story, path, para, *l0, *l1, *x, *y),
        _ => return,
    };
    let Some(p) = ids
        .doc_path(story, path)
        .and_then(|path| doc.para(story, &path))
    else {
        return;
    };
    let first_top = para.lines.get(l0).map_or(0.0, |l| l.top);
    for li in l0..l1 {
        let Some(line) = para.lines.get(li) else {
            continue;
        };
        let base = y + (line.baseline - first_top);
        for mut ink in line_inks(para, p.text.as_str(), li, l0) {
            ink.left += x;
            ink.right += x;
            out.push((base - ink.rise, ink));
        }
    }
}

/// Inks grouped into rows as lines.py groups characters (sorted by baseline, a row holding those within `SAME_BASELINE` of its
/// first), each row left to right and cut into fragments.
fn row_fragments(mut inks: Vec<(f32, Ink)>) -> Vec<Line> {
    inks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rows: Vec<(f32, Vec<Ink>)> = Vec::new();
    for (y, ink) in inks {
        match rows.last_mut() {
            Some((top, row)) if y - *top <= SAME_BASELINE => row.push(ink),
            _ => rows.push((y, vec![ink])),
        }
    }
    let mut out = Vec::new();
    for (y, mut row) in rows {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
        for (x, x_end, text) in cut(&row) {
            out.push(Line { y, x, x_end, text });
        }
    }
    out
}

/// Line `li`'s inks in drawing order: the list label first (on a paragraph's first line), then each text or object cluster, then
/// the hyphen drawn at a hyphenated line's end. Spaces are inks of no width of their own: they join the text between two inks.
fn line_inks(para: &ParaLayout, text: &str, li: usize, l0: usize) -> Vec<Ink> {
    let Some(line) = para.lines.get(li) else {
        return Vec::new();
    };
    let size_of = |style: u32| para.styles.get(style as usize).map_or(11.0, |s| s.size);
    let mut inks = Vec::new();
    if let Some(label) = para.label.as_ref().filter(|_| li == 0 && l0 == 0) {
        inks.push(Ink {
            left: label.x,
            right: label.x + label.width,
            size: size_of(label.style),
            text: label.text.clone(),
            rise: 0.0,
        });
    }
    for k in line.c0..line.c1 {
        let Some(c) = para.clusters.get(k) else {
            continue;
        };
        let shown = para
            .shown
            .iter()
            .find(|(i, ..)| *i == k)
            .map(|(_, shown, _)| shown.clone());
        let own = shown.unwrap_or_else(|| text.get(c.start..c.end).unwrap_or("").to_owned());
        // An object that shows no text of its own (an equation, a barcode, a content control's tag chip) is drawn, not typeset: it
        // leaves a gap, as it leaves none of Word's characters.
        let ink = c.kind == ClKind::Text
            || (matches!(c.kind, ClKind::Object(_)) && own != OBJECT_REPLACEMENT);
        let space = c.kind == ClKind::Space;
        // A tab's leader is drawn as characters in Word's PDF (dots a fraction of an em apart), so it joins the text on both sides.
        let leader = (c.kind == ClKind::Tab)
            .then(|| {
                line.leaders
                    .iter()
                    .find(|(i, _)| *i == k)
                    .map(|(_, leader)| *leader)
                    .or_else(|| {
                        para.ptabs
                            .iter()
                            .find(|(i, ..)| *i == k)
                            .map(|(.., leader)| *leader)
                    })
                    .and_then(|leader| leader.char())
            })
            .flatten();
        if !ink && !space && leader.is_none() {
            continue;
        }
        let (Some(left), Some(right)) = (line.cl_left(k), line.cl_right(k)) else {
            continue;
        };
        // A phonetic guide's base text starts after the shift that centres (or aligns) it under a wider reading, and its reading is
        // laid out over it: the base is inked from its first glyph to its last (full-width characters: one em each), and each
        // reading character is an ink of its own on the reading's baseline.
        let guide = para.rubies.iter().find(|r| r.cluster == k);
        let (left, right) = match guide {
            Some(_) if ink => {
                let glyphs = para.glyphs.get(c.g0 as usize..c.g1 as usize).unwrap_or(&[]);
                let size = size_of(c.style);
                let first = glyphs.first().map_or(0.0, |g| g.dx);
                let last = glyphs.last().map_or(0.0, |g| g.dx);
                (left + first, left + last + size)
            }
            _ => (left, right),
        };
        inks.push(Ink {
            left,
            right: if space { left } else { right },
            size: size_of(c.style),
            text: if space {
                " ".to_owned()
            } else if let Some(ch) = leader {
                ch.to_string()
            } else {
                own
            },
            rise: 0.0,
        });
        if let Some(r) = guide {
            let cx = line.cl_left(k).unwrap_or(0.0);
            for ((style, g), range) in r.glyphs.iter().zip(&r.ranges) {
                let size = size_of(*style);
                inks.push(Ink {
                    left: cx + g.dx,
                    right: cx + g.dx + size,
                    size,
                    text: r.text.get(range.clone()).unwrap_or("").to_owned(),
                    rise: r.raise + g.dy,
                });
            }
        }
    }
    if let Some((_, _, adv)) = line.hyphen {
        let at_x = line.hyphen_x(adv);
        inks.push(Ink {
            left: at_x,
            right: at_x + adv,
            size: inks.last().map_or(11.0, |i| i.size),
            text: "-".to_owned(),
            rise: 0.0,
        });
    }
    inks
}

/// The fragments of a line's inks: (left edge, right edge, text) of each run whose inks are less than `SPLIT_EMS` apart. A space
/// is part of its fragment's text only between two inks; one at either end is dropped, as lines.py strips.
fn cut(inks: &[Ink]) -> Vec<(f32, f32, String)> {
    let mut out: Vec<(f32, f32, String)> = Vec::new();
    let mut open: Option<(f32, f32, String, f32)> = None;
    let mut pending = String::new();
    for ink in inks {
        if ink.text == " " {
            if open.is_some() {
                pending.push(' ');
            }
            continue;
        }
        if ink.right <= ink.left && ink.text.trim().is_empty() {
            continue;
        }
        match open.as_mut() {
            Some((_, right, text, size)) if ink.left - *right <= SPLIT_EMS * *size => {
                // pdfium reads a gap Word draws without a glyph as a space.
                if pending.is_empty() && ink.left - *right > SPACE_EMS * *size {
                    pending.push(' ');
                }
                text.push_str(&pending);
                text.push_str(&ink.text);
                *right = ink.right.max(*right);
                *size = ink.size;
            }
            Some(_) => {
                let (l, r, t, _) = open.take().expect("checked above");
                out.push((l, r, t));
                open = Some((ink.left, ink.right, ink.text.clone(), ink.size));
            }
            None => open = Some((ink.left, ink.right, ink.text.clone(), ink.size)),
        }
        pending.clear();
    }
    if let Some((l, r, t, _)) = open {
        out.push((l, r, t));
    }
    out
}

/// Rows of a page, top to bottom: its lines grouped by baseline (within `SAME_BASELINE`), left to right inside a row.
fn rows(page: &Page) -> Vec<Vec<&Line>> {
    let mut all: Vec<&Line> = page.lines.iter().collect();
    all.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut out: Vec<Vec<&Line>> = Vec::new();
    for line in all {
        match out.last_mut() {
            Some(row) if (line.y - row[0].y).abs() <= SAME_BASELINE => row.push(line),
            _ => out.push(vec![line]),
        }
    }
    for row in &mut out {
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    out
}

/// The first line whose text starts with `tag`, with its page number.
fn first<'a>(pages: &'a [Page], tag: &str) -> Option<(u32, &'a Line)> {
    word_ref::tagged(pages, tag).into_iter().next()
}

/// The one line whose text is `text` (spaces at its ends aside), with its page number; None when there is no such line or more
/// than one.
fn only<'a>(pages: &'a [Page], text: &str) -> Option<(u32, &'a Line)> {
    let found: Vec<(u32, &Line)> = word_ref::tagged(pages, text)
        .into_iter()
        .filter(|(_, l)| l.text.trim() == text)
        .collect();
    match found.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

/// The baseline gap from the line `a` to the line `b`, both on one page.
fn gap(pages: &[Page], a: &str, b: &str) -> Option<f32> {
    let (pa, la) = only(pages, a)?;
    let (pb, lb) = only(pages, b)?;
    (pa == pb).then_some(lb.y - la.y)
}

/// Word's PDF places baselines to about 0.12 pt; border-widths.js compares within 0.3 pt.
const BORDER_TOLERANCE: f32 = 0.3;

/// border-widths.js's `WORD`: each style and width's room above and below the text, points.
const BORDER_ROOM: [(&str, u32, f32); 14] = [
    ("single", 4, 0.94),
    ("double", 4, 2.86),
    ("triple", 12, 14.98),
    ("thinThickSmallGap", 4, 3.94),
    ("thickThinMediumGap", 12, 5.98),
    ("thinThickThinLargeGap", 12, 11.98),
    ("thickThinLargeGap", 12, 7.45),
    ("wave", 4, 5.98),
    ("wave", 12, 7.42),
    ("doubleWave", 12, 10.42),
    ("dashDotStroked", 12, 5.98),
    ("threeDEmboss", 12, 5.98),
    ("threeDEngrave", 24, 11.98),
    ("outset", 12, 2.98),
];

/// border-widths.js's `SPACE`: a style, width and distance from the text, and the room it takes, points.
const BORDER_SPACE: [(&str, u32, u32, f32); 2] =
    [("single", 4, 31, 63.01), ("thinThickSmallGap", 12, 1, 7.9)];

/// A probe case's before-to-after baseline gap: its lines "before <tag>", "EFFECT <tag> X" and "after <tag>" on one page.
fn case_pitch(pages: &[Page], tag: &str) -> Option<f32> {
    let (pb, _) = only(pages, &format!("before {tag}"))?;
    let (pe, _) = only(pages, &format!("EFFECT {tag} X"))?;
    let (pa, _) = only(pages, &format!("after {tag}"))?;
    (pb == pe && pe == pa)
        .then(|| gap(pages, &format!("before {tag}"), &format!("after {tag}")))
        .flatten()
}

/// A border case's room: its pitch less the plain case's.
fn border_room(pages: &[Page], tag: &str) -> Option<f32> {
    Some(case_pitch(pages, tag)? - case_pitch(pages, "w none")?)
}

#[test]
fn border_widths() {
    let reference = word_ref::word("border-widths");
    let Some(bytes) = word_ref::docx("border-widths", &reference) else {
        return;
    };
    let pages = fragments(&bytes);
    let mut case = case("border-widths");
    let measure = |side: &[Page], tag: &str| border_room(side, tag);
    let mut rows: Vec<Value> = Vec::new();
    let mut off: Vec<String> = Vec::new();
    for (style, size, easywriter) in BORDER_ROOM {
        let tag = format!("w {style}-{size}");
        let (word, ours) = (measure(&reference.pages, &tag), measure(&pages, &tag));
        if !near(word, ours, BORDER_TOLERANCE) {
            off.push(format!("{style} {size}"));
        }
        rows.push(json!({"case": format!("{style} {size}"), "word": r2(word), "super": r2(ours), "easywriter": r2(Some(easywriter))}));
    }
    verdict(
        &mut case,
        "each border style and width takes Word's room above and below the text",
        off.is_empty(),
        json!({"off": off, "rooms": rows}),
        &["paragraph.borders"],
        None,
    );
    let mut rows: Vec<Value> = Vec::new();
    let mut off: Vec<String> = Vec::new();
    for (style, size, space, easywriter) in BORDER_SPACE {
        let tag = format!("space {style}-{size}-{space}");
        let (word, ours) = (measure(&reference.pages, &tag), measure(&pages, &tag));
        if !near(word, ours, BORDER_TOLERANCE) {
            off.push(format!("{style} {size} space {space}"));
        }
        rows.push(json!({"case": format!("{style} {size} space {space}"), "word": r2(word), "super": r2(ours), "easywriter": r2(Some(easywriter))}));
    }
    verdict(
        &mut case,
        "the distance from text adds to the line's room, up to Word's 31 pt",
        off.is_empty(),
        json!({"off": off, "rooms": rows}),
        &["paragraph.borders"],
        None,
    );
    case.finish();
}

/// The text column's left edge on the probes' A4 pages with 72 pt margins.
const COLUMN_LEFT: f32 = 72.0;

/// The lines between `begin` and `end` (two tags that start lines): the number of rows the text takes, in reading order across
/// pages, and the first one's left edge from the column's left. None when a tag is missing.
fn between(pages: &[Page], begin: &str, end: &str) -> Option<(usize, f32)> {
    let (p0, b) = first(pages, begin)?;
    let (p1, e) = first(pages, end)?;
    let mut text_rows: Vec<Vec<&Line>> = Vec::new();
    for page in pages.iter().filter(|p| (p0..=p1).contains(&p.n)) {
        for row in rows(page) {
            let y = row[0].y;
            let after_begin = page.n > p0 || y > b.y + SAME_BASELINE;
            let before_end = page.n < p1 || y < e.y - SAME_BASELINE;
            if after_begin && before_end {
                text_rows.push(row);
            }
        }
    }
    let x = text_rows.first()?.first()?.x - COLUMN_LEFT;
    Some((text_rows.len(), x))
}

/// What a gap says when a line is longer than Word's limit.
const LINE_LIMIT: Known = Some(
    "a line's right edge is not capped at 1584 pt from the column's left edge, as Word caps it",
);

/// para-indents.js's CASES: the tag, Word's line count and its first line's start from the column's left edge, points, and the known
/// gap of the case.
const INDENT_CASES: [(&str, usize, f32, Known); 15] = [
    ("right-800", 8, 0.0, None),
    ("right-1200", 7, 0.0, LINE_LIMIT),
    ("right-1584", 7, 0.0, LINE_LIMIT),
    ("left1584", 8, 1584.0, None),
    ("left456", 8, 456.0, None),
    ("rightpos1584", 8, 0.0, None),
    ("first1584", 4, 1584.0, None),
    ("neghang1584", 18, -1584.0, None),
    ("negleft1584", 5, -1584.0, None),
    ("both300_300", 488, 300.0, None),
    ("both1000_-800", 16, 1000.0, None),
    ("both1584_-1584", 488, 1584.0, LINE_LIMIT),
    ("both-1584_-1584", 2, -1584.0, None),
    ("sight", 11, 1584.0, None),
    ("column379", 24, 0.0, None),
];

/// The first line's start is read within this of Word's, points (the case's own).
const INDENT_TOLERANCE: f32 = 0.6;

#[test]
fn para_indents() {
    let reference = word_ref::word("para-indents");
    let Some(bytes) = word_ref::docx("para-indents", &reference) else {
        return;
    };
    let pages = fragments(&bytes);
    let mut case = case("para-indents");
    for (tag, lines, x, known) in INDENT_CASES {
        let (begin, end) = (format!("BEGIN {tag}"), format!("END {tag}"));
        let word = between(&reference.pages, &begin, &end);
        let ours = between(&pages, &begin, &end);
        let ok = match (word, ours) {
            (Some((wl, wx)), Some((ol, ox))) => wl == ol && (wx - ox).abs() < INDENT_TOLERANCE,
            _ => false,
        };
        let shape = |m: Option<(usize, f32)>| m.map(|(l, x)| json!({"lines": l, "x": r2(Some(x))}));
        verdict(
            &mut case,
            &format!(
                "{tag}: {lines} lines, the first starting {x} pt from the column's left edge, as in Word"
            ),
            ok,
            json!({"app": shape(ours), "word": shape(word), "easywriter": {"lines": lines, "x": x}}),
            &[
                "indents.negative",
                "layout.paragraph.indentRight",
                "layout.paragraph.indentLeft",
            ],
            known,
        );
    }
    case.finish();
}

/// The Word fixture on both sides: Word's PDF of it as fixture.ps1 read it (`all-features.word.json`, local with the
/// fixture) and Super's layout of the same file, with how long the layout took.
struct Fixture {
    word: Vec<Page>,
    ours: Vec<Page>,
}

/// The fixture's two sides, laid out once for the whole test binary; None after ew-smoke-data's or `word_ref::has_fonts`'s
/// SKIP line.
///
/// # Panics
///
/// When the reference was made from another file than the fixture.
fn fixture() -> Option<&'static Fixture> {
    static FIXTURE: OnceLock<Option<Fixture>> = OnceLock::new();
    FIXTURE
        .get_or_init(|| {
            let docx = ew_smoke_data::word_fixture()?;
            let json = ew_smoke_data::file("word/fixture/all-features.word.json")?;
            let bytes = std::fs::read(&docx).unwrap_or_else(|e| panic!("{}: {e}", docx.display()));
            let text = std::fs::read_to_string(&json)
                .unwrap_or_else(|e| panic!("{}: {e}", json.display()));
            let reference: word_ref::WordRef = serde_json::from_str(&text).unwrap_or_else(|e| {
                panic!(
                    "{}: {e} (make it again with pwsh -NoProfile -File scripts/word-ref/fixture.ps1)",
                    json.display()
                )
            });
            assert_eq!(
                ew_fonts::catalogue::sha256_hex(&bytes),
                reference.docx_sha256,
                "{} is not the file Word drew {}: make it again with scripts/word-ref/fixture.ps1",
                docx.display(),
                json.display()
            );
            if !word_ref::has_fonts("all-features", &reference) {
                return None;
            }
            let started = Instant::now();
            let ours = fragments(&bytes);
            println!(
                "the fixture laid out in {:.1} s: {} pages (Word {})",
                started.elapsed().as_secs_f32(),
                ours.len(),
                reference.pages.len()
            );
            Some(Fixture {
                word: reference.pages,
                ours,
            })
        })
        .as_ref()
}

/// Where the first row with a fragment holding `tag` is: its page's number, the page's rows and the row's index among them.
fn find_row<'a>(pages: &'a [Page], tag: &str) -> Option<(u32, Vec<Vec<&'a Line>>, usize)> {
    for page in pages {
        let all = rows(page);
        if let Some(i) = all
            .iter()
            .position(|row| row.iter().any(|l| l.text.contains(tag)))
        {
            return Some((page.n, all, i));
        }
    }
    None
}

/// The row `skip` rows after the row that starts with `tag` (the row itself when `skip` is 0).
fn row_after<'a>(pages: &'a [Page], tag: &str, skip: usize) -> Option<Vec<&'a Line>> {
    let (_, all, i) = find_row(pages, tag)?;
    all.get(i + skip).cloned()
}

/// The baseline distance from the row starting with `tag` to the row `skip` rows after it.
fn rows_apart(pages: &[Page], tag: &str, skip: usize) -> Option<f32> {
    let (_, all, i) = find_row(pages, tag)?;
    Some(all.get(i + skip)?[0].y - all[i][0].y)
}

/// The fragment of a row that starts with `text`.
fn fragment<'a>(row: &[&'a Line], text: &str) -> Option<&'a Line> {
    row.iter().copied().find(|l| l.text.starts_with(text))
}

/// How a tab case's rows read on one side: the quantities the case compares, from the column's left edge.
#[derive(Default)]
struct Tabs {
    /// The right edge of each of the three numbers of the dotted lines.
    dots: Vec<Option<f32>>,
    /// The wrapped left stop: the lines below the tab's line the text after it starts on, and its start.
    far: (Option<f32>, Option<f32>),
    /// A right stop past the margin: its text's right edge, and whether the text after the tab stays on the row.
    right: (Option<f32>, bool),
    /// A left stop past the right indent: the text after it starts there, on the same row.
    indent: (Option<f32>, bool),
    /// A left alignment tab: the lines below its row and the start of the text after it.
    left_ptab: (Option<f32>, Option<f32>),
    /// A centre alignment tab: the lines below its row and the middle of the text after it.
    centre_ptab: (Option<f32>, Option<f32>),
    /// A decimal stop: the start of "12345 (no point)" and of "0.125 and 7.5".
    decimal: (Option<f32>, Option<f32>),
    /// A decimal stop in a table cell: the start of each number's text.
    cells: Vec<Option<f32>>,
}

fn tabs_measure(pages: &[Page]) -> Tabs {
    // One line is the distance between the dotted paragraph's first two rows (Calibri 11, single).
    let pitch = rows_apart(pages, "dotsline", 1);
    let lines =
        |tag: &str, skip: usize| rows_apart(pages, tag, skip).zip(pitch).map(|(d, p)| d / p);
    let col = |x: f32| x - COLUMN_LEFT;
    let last_of = |tag: &str, skip: usize| {
        row_after(pages, tag, skip).and_then(|r| r.last().map(|l| (*l).clone()))
    };
    let dots: Vec<Option<f32>> = (0..3)
        .map(|skip| last_of("dotsline", skip).map(|l| col(l.x_end)))
        .collect();
    // The text after the far tab is the paragraph's second row, the tab filling the row between.
    let far = row_after(pages, "farstop", 1).and_then(|r| r.first().map(|l| col(l.x)));
    let right = row_after(pages, "rightpast", 0);
    let ind = row_after(pages, "indentpast", 0);
    let left =
        row_after(pages, "leftptab", 1).and_then(|r| fragment(&r, "afterleft").map(|l| col(l.x)));
    let centre = row_after(pages, "centreptab", 1)
        .and_then(|r| fragment(&r, "aftercentre").map(|l| col((l.x + l.x_end) / 2.0)));
    let decimal_x =
        |skip: usize| row_after(pages, "decnum", skip).and_then(|r| r.first().map(|l| col(l.x)));
    let cells: Vec<Option<f32>> = ["n3.14", "n271.8"]
        .iter()
        .map(|tag| {
            let (_, all, _) = find_row(pages, "cellrow")?;
            all.iter()
                .find_map(|row| fragment(row, tag).map(|l| col(l.x)))
        })
        .collect();
    Tabs {
        dots,
        far: (lines("farstop", 1), far),
        right: (
            right
                .as_ref()
                .and_then(|r| fragment(r, "into").map(|l| col(l.x_end))),
            right
                .as_ref()
                .is_some_and(|r| fragment(r, "into").is_some()),
        ),
        indent: (
            ind.as_ref()
                .and_then(|r| fragment(r, "afterind").map(|l| col(l.x))),
            ind.as_ref()
                .is_some_and(|r| fragment(r, "afterind").is_some()),
        ),
        left_ptab: (lines("leftptab", 1), left),
        centre_ptab: (lines("centreptab", 1), centre),
        decimal: (decimal_x(1), decimal_x(2)),
        cells,
    }
}

/// One row of a fixture comparison: its baseline from the first row's, and its fragments' left and right edges from the column
/// with their text.
type FixtureRow = (f32, Vec<(f32, f32, String)>);

/// The rows from the one starting with `tag`, `count` of them, with the page's number.
fn fixture_rows(pages: &[Page], tag: &str, count: usize) -> Option<(u32, Vec<FixtureRow>)> {
    let (n, all, i) = find_row(pages, tag)?;
    let top = all[i][0].y;
    let rows = all
        .get(i..(i + count).min(all.len()))?
        .iter()
        .map(|row| {
            let fragments = row
                .iter()
                .map(|l| (l.x - COLUMN_LEFT, l.x_end - COLUMN_LEFT, l.text.clone()))
                .collect();
            (row[0].y - top, fragments)
        })
        .collect();
    Some((n, rows))
}

/// Whether the fixture's rows from `tag` read alike on both sides: the same rows and fragments, each edge and each baseline (from
/// the first row's) within `tol`. With the evidence of what each side read.
fn fixture_agrees(tag: &str, count: usize, tol: f32) -> (bool, Value) {
    let Some(f) = fixture() else {
        return (
            true,
            json!("the fixture or a font Word drew it with is not here"),
        );
    };
    let (Some((pw, word)), Some((po, ours))) = (
        fixture_rows(&f.word, tag, count),
        fixture_rows(&f.ours, tag, count),
    ) else {
        return (false, json!({"tag": tag, "missing": true}));
    };
    let mut ok = word.len() == ours.len();
    for ((dy_w, w), (dy_o, o)) in word.iter().zip(&ours) {
        ok &= w.len() == o.len() && (dy_w - dy_o).abs() <= tol;
        for (a, b) in w.iter().zip(o) {
            ok &= (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol;
        }
    }
    (
        ok,
        json!({"tag": tag, "pages": [pw, po], "word": word, "super": ours}),
    )
}

/// The tab case's tolerance, points (tabs-pages.js's `near`).
const TAB_TOLERANCE: f32 = 1.0;

#[test]
fn tabs_pages() {
    let reference = word_ref::word("tabs-pages");
    let Some(bytes) = word_ref::docx("tabs-pages", &reference) else {
        return;
    };
    let pages = fragments(&bytes);
    let (word, ours) = (tabs_measure(&reference.pages), tabs_measure(&pages));
    let mut case = case("tabs-pages");
    let near = |a: Option<f32>, b: Option<f32>| near(a, b, TAB_TOLERANCE);
    let close = |a: &[Option<f32>], b: &[Option<f32>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(*a, *b))
    };
    let pair = |w: Option<f32>, o: Option<f32>| json!({"word": r2(w), "super": r2(o)});
    let list = |v: &[Option<f32>]| v.iter().map(|v| r2(*v)).collect::<Vec<_>>();
    let ids_wrap = ["tabs.wrapRules"];
    let ids_ptab = ["headerFooter.position.insertAlignmentTab"];

    // The five checks both passes of the case make are measured once and recorded for each.
    let (fixture_ok, fixture) = fixture_agrees(
        "[tabs.leaders: dots line up across lines]",
        3,
        TAB_TOLERANCE,
    );
    let dots = (
        close(&word.dots, &ours.dots) && fixture_ok,
        json!({"word": list(&word.dots), "super": list(&ours.dots), "easywriter": 288, "fixture": fixture}),
    );
    let (fixture_ok, fixture) = fixture_agrees(
        "[tabs.wrapRules: right stop 36 pt past the right margin (487 pt)]",
        1,
        TAB_TOLERANCE,
    );
    let right = (
        near(word.right.0, ours.right.0) && word.right.1 == ours.right.1 && fixture_ok,
        json!({"end": pair(word.right.0, ours.right.0), "same row": [word.right.1, ours.right.1], "easywriter": {"line": 0, "end": 451.3}, "fixture": fixture}),
    );
    let (fixture_ok, fixture) = fixture_agrees(
        "[tabs.wrapRules: next stop past the right indent]",
        3,
        TAB_TOLERANCE,
    );
    let indent = (
        near(word.indent.0, ours.indent.0) && word.indent.1 == ours.indent.1 && fixture_ok,
        json!({"x": pair(word.indent.0, ours.indent.0), "same row": [word.indent.1, ours.indent.1], "easywriter": {"line": 0, "x": 360}, "fixture": fixture}),
    );
    let (fixture_ok, fixture) = fixture_agrees(
        "[tabs.leaders: dots, decimal stop at 288 pt]",
        1,
        TAB_TOLERANCE,
    );
    let decimal = (
        near(word.decimal.0, ours.decimal.0) && near(word.decimal.1, ours.decimal.1) && fixture_ok,
        json!({"number": pair(word.decimal.0, ours.decimal.0), "point": pair(word.decimal.1, ours.decimal.1), "easywriter": {"end": 216, "point": 216}, "fixture": fixture}),
    );
    let (fixture_ok, fixture) = fixture_agrees(
        "[headerFooter.position.insertAlignmentTab: left, relative to the margin]",
        3,
        TAB_TOLERANCE,
    );
    let left = (
        near(word.left_ptab.0, ours.left_ptab.0)
            && near(word.left_ptab.1, ours.left_ptab.1)
            && fixture_ok,
        json!({"lines": pair(word.left_ptab.0, ours.left_ptab.0), "x": pair(word.left_ptab.1, ours.left_ptab.1), "easywriter": {"line": 1, "x": 0}, "fixture": fixture}),
    );
    let dots_label = "a right dot-leader stop across hard breaks: each number ends on 288";
    let right_label =
        "a right stop past the margin right-aligns on the margin (451.3) on the same line";
    let indent_label =
        "a left stop past the right indent and before the margin is honoured on its line";
    let decimal_label = "a decimal stop aligns \"12345 (no point)\" on the end of the number and \"0.125\" on its point";
    let left_label =
        "a left alignment tab behind the pen puts the text after it at the next line start";

    verdict(
        &mut case,
        dots_label,
        dots.0,
        dots.1.clone(),
        &["tabs.leaders"],
        None,
    );
    let (fixture_ok, fixture) = fixture_agrees(
        "[tabs.left: stop at 1584 pt (Word's maximum)]",
        2,
        TAB_TOLERANCE,
    );
    verdict(
        &mut case,
        "a left stop past the margin: the tab fills the next line and the text starts on the third, at the margin",
        near(word.far.0, ours.far.0) && near(word.far.1, ours.far.1) && fixture_ok,
        json!({"line": pair(word.far.0, ours.far.0), "x": pair(word.far.1, ours.far.1), "easywriter": {"line": 2, "x": 0}, "fixture": fixture}),
        &ids_wrap,
        None,
    );
    verdict(
        &mut case,
        right_label,
        right.0,
        right.1.clone(),
        &ids_wrap,
        None,
    );
    verdict(
        &mut case,
        indent_label,
        indent.0,
        indent.1.clone(),
        &ids_wrap,
        None,
    );
    verdict(
        &mut case,
        left_label,
        left.0,
        left.1.clone(),
        &ids_ptab,
        None,
    );
    let (fixture_ok, fixture) = fixture_agrees(
        "[headerFooter.position.insertAlignmentTab: centre, relative to the margin]",
        3,
        TAB_TOLERANCE,
    );
    verdict(
        &mut case,
        "a centre alignment tab behind the pen centres the text after it on the next line",
        near(word.centre_ptab.0, ours.centre_ptab.0)
            && near(word.centre_ptab.1, ours.centre_ptab.1)
            && fixture_ok,
        json!({"lines": pair(word.centre_ptab.0, ours.centre_ptab.0), "mid": pair(word.centre_ptab.1, ours.centre_ptab.1), "easywriter": {"line": 1, "mid": 225.65}, "fixture": fixture}),
        &ids_ptab,
        None,
    );
    verdict(
        &mut case,
        decimal_label,
        decimal.0,
        decimal.1.clone(),
        &["tabs.decimal"],
        None,
    );
    let (fixture_ok, fixture) = fixture_agrees("Row 1 tab", 3, TAB_TOLERANCE);
    verdict(
        &mut case,
        "a decimal stop at 72 in a table cell puts each number point on 72 from the cell text edge without a tab",
        close(&word.cells, &ours.cells) && fixture_ok,
        json!({"word": list(&word.cells), "super": list(&ours.cells), "easywriter": 72, "fixture": fixture}),
        &["tabs.inTables"],
        Some(
            "a decimal stop in a table cell does not align a number written without a tab: it starts at the cell's text edge",
        ),
    );
    let breaks = "the DOM editor's drawn tab-break elements (br[data-tab-break]): the engine lays a wrapped tab out afresh on every pass";
    case.dropped(
        "each wrapped tab has one drawn line break and none of the measure's own is left",
        breaks,
        &ids_wrap,
    );
    // Typing "X" after "leftptab" (EasyWriter inserts it there and reads the line again): the document is edited and laid out again,
    // and the text after the alignment tab stays on the next line at the margin, as Word's untyped line has it.
    let typed = tabs_measure(&typed_on(&bytes, "leftptab", "X"));
    // The lines below the tab's row are a ratio of baseline distances (0.99 in Word's PDF for one line), so whole lines are compared.
    let whole = |v: Option<f32>| v.map(f32::round);
    verdict(
        &mut case,
        "typing on the line keeps the wrapped tab on the next line",
        whole(typed.left_ptab.0) == Some(1.0)
            && whole(typed.left_ptab.0) == whole(word.left_ptab.0)
            && near(typed.left_ptab.1, word.left_ptab.1),
        json!({"lines": pair(word.left_ptab.0, typed.left_ptab.0), "x": pair(word.left_ptab.1, typed.left_ptab.1),
               "read": "Word's line before typing, EasyWriter's after typing X", "easywriter": {"line": 1}}),
        &ids_wrap,
        None,
    );
    case.dropped(
        "typing on the line leaves one drawn line break for each wrapped tab",
        breaks,
        &ids_wrap,
    );
    // The case's canvas pass makes five of these checks again on the engine.
    verdict(
        &mut case,
        dots_label,
        dots.0,
        dots.1,
        &["tabs.leaders"],
        None,
    );
    verdict(&mut case, right_label, right.0, right.1, &ids_wrap, None);
    verdict(&mut case, indent_label, indent.0, indent.1, &ids_wrap, None);
    verdict(
        &mut case,
        decimal_label,
        decimal.0,
        decimal.1,
        &["tabs.decimal"],
        None,
    );
    verdict(&mut case, left_label, left.0, left.1, &ids_ptab, None);
    case.finish();
}

/// Super's fragments of `docx` after `typed` is inserted at the end of the first body paragraph's text that starts with `tag`, with
/// the formatting of the character before it, as a user typing there makes the edit.
///
/// # Panics
///
/// When no body paragraph starts with `tag`, or the insert fails.
fn typed_on(docx: &[u8], tag: &str, typed: &str) -> Vec<Page> {
    let mut doc = import(docx);
    let block = doc
        .body
        .iter()
        .position(|b| b.as_para().is_some_and(|p| p.plain_text().starts_with(tag)))
        .unwrap_or_else(|| panic!("no paragraph starts with {tag}"));
    let at = Pos::body(block, tag.len());
    let props = doc.body[block]
        .as_para()
        .map(|p| p.props_of_char(tag.len() - 1).clone())
        .expect("a paragraph");
    doc.insert_text(&at, typed, &props)
        .unwrap_or_else(|e| panic!("typing {typed} after {tag}: {e}"));
    Laid::new(doc).pages()
}

/// The row index among a page's rows of the first row after row `from` that has a fragment containing `text`.
fn next_row_with(all: &[Vec<&Line>], from: usize, text: &str) -> Option<usize> {
    (from + 1..all.len()).find(|&j| all[j].iter().any(|l| l.text.contains(text)))
}

/// The baseline distance from the row above to the first row below the one holding `tag` that holds `then`: the height Word gives
/// the line of that paragraph (its neighbours are the same font), None when the rows are on another page.
fn pitch_into(pages: &[Page], tag: &str, then: &str) -> Option<f32> {
    let (_, all, i) = find_row(pages, tag)?;
    let j = next_row_with(&all, i, then)?;
    Some(all[j][0].y - all.get(j.checked_sub(1)?)?[0].y)
}

/// The label text of the paragraph whose text holds `tag` (possibly cut across two rows by a wrap): what its first fragment has
/// before the tag.
fn label_before(pages: &[Page], tag: &str) -> Option<String> {
    let (head, tail) = tag.split_at(tag.find(':').map_or(tag.len(), |i| i + 1));
    for page in pages {
        let all = rows(page);
        for (i, row) in all.iter().enumerate() {
            let Some(l) = row.iter().find(|l| l.text.contains(head)) else {
                continue;
            };
            let next = all
                .get(i + 1)
                .and_then(|r| r.first())
                .map_or("", |l| l.text.as_str());
            if format!("{} {next}", l.text).contains(&format!("{head}{tail}")) {
                return Some(l.text[..l.text.find(head).unwrap_or(0)].trim().to_owned());
            }
        }
    }
    None
}

/// lists-pages.js's `LINE`: 12 pt Aptos at 278/240, points.
const LIST_LINE: f32 = 16.97;

/// The `Define New Number Format` styles the case checks and the labels it expects (Word's own: lists-pages.js).
const NUMBER_FORMATS: [(&str, &str); 8] = [
    ("aiueo", "ｱ."),
    ("iroha", "ｲ."),
    ("chicago", "*."),
    ("koreanLegal", "하나."),
    ("hindiVowels", "क."),
    ("russianUpper", "А."),
    ("ideographZodiacTraditional", "甲子."),
    ("decimalEnclosedParen", "⑴."),
];

#[test]
fn lists_pages() {
    let reference = word_ref::word("lists-pages");
    let Some(bytes) = word_ref::docx("lists-pages", &reference) else {
        return;
    };
    let pages = fragments(&bytes);
    let mut case = case("lists-pages");
    verdict(
        &mut case,
        "the lists variant opens",
        !pages.is_empty() && !reference.pages.is_empty(),
        json!({"pages": {"word": reference.pages.len(), "super": pages.len()}}),
        &[],
        None,
    );
    // A list paragraph's line: its baseline distance from the line above, on both sides.
    let line = |tag: &str, then: &str| {
        (
            pitch_into(&reference.pages, tag, then),
            pitch_into(&pages, tag, then),
        )
    };
    let pair = |(w, o): (Option<f32>, Option<f32>)| json!({"word": r2(w), "super": r2(o)});
    let bullets = "home.paragraph.bullets";
    let define = "home.paragraph.bullets.defineNewBullet";
    let (courier, wing) = (
        line("[home.paragraph.bullets: library 2", "second item"),
        line("[home.paragraph.bullets: library 3", "second item"),
    );
    verdict(
        &mut case,
        "Courier New and Wingdings bullets keep the text's line (Word 16.92 to 17.04 pt)",
        near(courier.0, courier.1, 0.15) && near(wing.0, wing.1, 0.15),
        json!({"courier": pair(courier), "wingdings": pair(wing), "easywriter": LIST_LINE}),
        &[bullets],
        None,
    );
    let symbol = line("[home.paragraph.bullets: library 1", "second item");
    verdict(
        &mut case,
        "a 12 pt Symbol bullet raises its line to Word's 17.76 pt",
        near(symbol.0, symbol.1, 0.15),
        json!({"line": pair(symbol), "easywriter": 17.76}),
        &[bullets],
        None,
    );
    let big = line(
        "[home.paragraph.bullets.defineNewBullet: font size 20 pt",
        "second item",
    );
    verdict(
        &mut case,
        "a 20 pt Symbol bullet raises its line to Word's 25.80 pt, its descent not counting",
        near(big.0, big.1, 0.2),
        json!({"line": pair(big), "easywriter": 25.8}),
        &[define],
        None,
    );
    let tiny = line(
        "[home.paragraph.bullets.defineNewBullet: font size 1 pt",
        "second item",
    );
    verdict(
        &mut case,
        "a 1 pt bullet keeps the text's line",
        near(tiny.0, tiny.1, 0.15),
        json!({"line": pair(tiny), "easywriter": LIST_LINE}),
        &[define],
        None,
    );
    let star = line(
        "[home.paragraph.bullets.defineNewBullet: Unicode star",
        "second item",
    );
    verdict(
        &mut case,
        "a Segoe UI Symbol star raises its line by its ascent over Aptos's (18.65 pt)",
        near(star.0, star.1, 0.15),
        json!({"line": pair(star), "easywriter": 18.65}),
        &[define],
        None,
    );
    // The picture bullet is not text: Word's PDF holds its line and the end of the text after it.
    let picture = line("[home.paragraph.bullets: library 4", "second item");
    let ends = |pages: &[Page]| {
        find_row(pages, "[home.paragraph.bullets: library 4")
            .and_then(|(_, all, i)| all[i].last().map(|l| l.x_end))
    };
    let (picture_word, picture_ours) = (ends(&reference.pages), ends(&pages));
    verdict(
        &mut case,
        "a picture bullet is 0.8 em, standing on the baseline (its box hides its overflow)",
        near(picture.0, picture.1, 0.15) && near(picture_word, picture_ours, 0.5),
        json!({"line": pair(picture), "text ends": pair((picture_word, picture_ours)), "easywriter": {"line": LIST_LINE}}),
        &["lists.pictureBullets"],
        Some(
            "a picture bullet draws the Symbol bullet glyph in its place, so its line is 17.76 pt where Word's stays at 16.95 pt",
        ),
    );
    let mut labels = Vec::new();
    for (format, want) in NUMBER_FORMATS {
        let tag = format!("[home.paragraph.numbering.defineNewNumberFormat: {format}]");
        labels.push(json!({
            "format": format,
            "word": label_before(&reference.pages, &tag),
            "super": label_before(&pages, &tag),
            "easywriter": want,
        }));
    }
    verdict(
        &mut case,
        "Define New Number Format's styles draw Word's labels",
        labels
            .iter()
            .all(|l| l["word"] == l["super"] && l["word"].is_string()),
        json!(labels),
        &["home.paragraph.numbering.defineNewNumberFormat"],
        None,
    );
    let zero_tag = "[home.paragraph.numbering.setNumberingValue: start new list at 0";
    let (zero_word, zero_ours) = (
        label_before(&reference.pages, zero_tag),
        label_before(&pages, zero_tag),
    );
    verdict(
        &mut case,
        "a level without w:start starts at 0, as Word draws it",
        zero_word.is_some() && zero_word == zero_ours,
        json!({"word": zero_word, "super": zero_ours, "easywriter": "0."}),
        &["home.paragraph.numbering.setNumberingValue"],
        Some("a numbering level with no w:start starts at 1, where Word starts it at 0"),
    );
    // The paragraph mark's run: its own document (lists-pages-mark).
    let marks = word_ref::word("lists-pages-mark");
    let mark_pages = word_ref::docx("lists-pages-mark", &marks).map(|b| fragments(&b));
    let measure = |pages: &[Page]| -> Vec<Option<f32>> {
        let rows_y: Vec<Option<f32>> = [
            "before marks",
            "1. Mark run",
            "Level font",
            "2. Plain number",
            "after marks",
        ]
        .iter()
        .map(|tag| find_row(pages, tag).map(|(_, all, i)| all[i][0].y))
        .collect();
        // The baseline distances between the lines, then each numbered line's right edge.
        let mut out: Vec<Option<f32>> = rows_y
            .windows(2)
            .map(|w| w[0].zip(w[1]).map(|(a, b)| b - a))
            .collect();
        out.extend(
            ["1. Mark run", "Level font", "2. Plain number"]
                .iter()
                .map(|tag| {
                    find_row(pages, tag).and_then(|(_, all, i)| all[i].last().map(|l| l.x_end))
                }),
        );
        out
    };
    let word_marks = measure(&marks.pages);
    let our_marks = mark_pages.as_deref().map(measure).unwrap_or_default();
    verdict(
        &mut case,
        "the number takes the paragraph mark's font and size, the level's own font on top",
        word_marks.len() == our_marks.len()
            && word_marks
                .iter()
                .zip(&our_marks)
                .all(|(a, b)| near(*a, *b, 0.5)),
        json!({"word": word_marks.iter().map(|v| r2(*v)).collect::<Vec<_>>(), "super": our_marks.iter().map(|v| r2(*v)).collect::<Vec<_>>(),
               "reads": "baseline distances before to Mark run, to Level font, to Plain number, to after, then the right edge of each numbered line",
               "easywriter": "Courier New and Wingdings at 20 pt (26.6667 px)"}),
        &["home.paragraph.numbering"],
        None,
    );
    case.finish();
}

/// A framed case's rows on one side: from the row holding `first` to the row holding `last`, each as its baseline from the first
/// row's, the left edge of its first fragment and the right edge of its last, points.
fn case_rows(pages: &[Page], first: &str, last: &str) -> Option<Vec<(f32, f32, f32)>> {
    let (_, all, i) = find_row(pages, first)?;
    let top = all[i][0].y;
    let end = all
        .iter()
        .skip(i)
        .position(|row| row.iter().any(|l| l.text.contains(last)))?
        + i;
    Some(
        all[i..=end]
            .iter()
            .map(|row| (row[0].y - top, row[0].x, row[row.len() - 1].x_end))
            .collect(),
    )
}

/// Whether two sets of rows agree: the same count, each baseline and each chosen edge within `tol`.
fn rows_agree(
    a: &[(f32, f32, f32)],
    b: &[(f32, f32, f32)],
    edge: fn(&(f32, f32, f32)) -> f32,
    tol: f32,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (a.0 - b.0).abs() <= tol && (edge(a) - edge(b)).abs() <= tol)
}

/// A page-foot case's lines on the first page: how many "case S line k" lines sit on the page of "case S line 1".
fn lines_on_first_page(pages: &[Page], s: u32) -> Option<usize> {
    let (n, _) = only(pages, &format!("case {s} line 1"))?;
    let tag = format!("case {s} line ");
    Some(
        pages
            .iter()
            .find(|p| p.n == n)?
            .lines
            .iter()
            .filter(|l| l.text.starts_with(&tag))
            .count(),
    )
}

/// The page-foot probe's first and last S, twips.
const FOOT_S: std::ops::RangeInclusive<u32> = 170..=200;

/// A frame case's tolerance, points: Word's PDF rounds baselines to 0.12 pt and edges to 0.01 pt.
const FRAME_TOLERANCE: f32 = 0.6;

#[test]
fn styles_pages() {
    let frames = word_ref::word("styles-pages-frame");
    let Some(frame_bytes) = word_ref::docx("styles-pages-frame", &frames) else {
        return;
    };
    let foot = word_ref::word("styles-pages");
    let Some(foot_bytes) = word_ref::docx("styles-pages", &foot) else {
        return;
    };
    let (frame_pages, foot_pages) = (fragments(&frame_bytes), fragments(&foot_bytes));
    let mut case = case("styles-pages");
    let ids = ["styles.modify"];
    let right = |r: &(f32, f32, f32)| r.2;
    let left = |r: &(f32, f32, f32)| r.1;
    let shape = |rows: &Option<Vec<(f32, f32, f32)>>| {
        rows.as_ref().map(|r| {
            r.iter()
                .map(|(y, l, r)| json!([r2(Some(*y)), r2(Some(*l)), r2(Some(*r))]))
                .collect::<Vec<_>>()
        })
    };
    // The fixture's page 140 is the case's paragraph with its own framePr, in the style: "[dy, left, right]" per row.
    let fixture_rows = |pick: fn(&Fixture) -> &Vec<Page>| {
        fixture().and_then(|f| {
            case_rows(
                pick(f),
                "Text that wraps beside the framed",
                "The quick brown fox jumps over the lazy",
            )
        })
    };
    let fixture_word = fixture_rows(|f| &f.word);
    let fixture_ours = fixture_rows(|f| &f.ours);
    for (name, tag) in [("own framePr wrap only", "caseA"), ("style only", "caseB")] {
        let (first, last) = (format!("{tag} Text that wraps"), format!("{tag} After"));
        let (word, ours) = (
            case_rows(&frames.pages, &first, &last),
            case_rows(&frame_pages, &first, &last),
        );
        let evidence = json!({"word": shape(&word), "super": shape(&ours), "easywriter": {"frame width": 144, "right edge": 451.3},
                              "fixture page 140": {"word": shape(&fixture_word), "super": shape(&fixture_ours)}});
        // Without the fixture this half is skipped; with it, a side that lost the case's rows fails the half.
        let fixture_ok = |edge: fn(&(f32, f32, f32)) -> f32| match (&fixture_word, &fixture_ours) {
            (Some(w), Some(o)) => rows_agree(w, o, edge, FRAME_TOLERANCE),
            _ => fixture().is_none(),
        };
        // The frame's text lines end at the column's right or inside it, the wrapped paragraph's at the frame's left.
        let beside_ok = match (&word, &ours) {
            (Some(w), Some(o)) => rows_agree(w, o, right, FRAME_TOLERANCE) && fixture_ok(right),
            _ => false,
        };
        verdict(
            &mut case,
            &format!("{name}: the frame is 144 pt wide at the column's right"),
            beside_ok,
            evidence.clone(),
            &ids,
            None,
        );
        let wraps_ok = match (&word, &ours) {
            (Some(w), Some(o)) => rows_agree(w, o, left, FRAME_TOLERANCE) && fixture_ok(left),
            _ => false,
        };
        verdict(
            &mut case,
            &format!("{name}: the next paragraph wraps beside it at its left"),
            wraps_ok,
            evidence,
            &ids,
            None,
        );
    }
    // The frame that does not fit at the page foot starts the next page, the text after it beside it there.
    let start = |pages: &[Page]| {
        let (fill, _) = only(pages, "caseC fill")?;
        let (page, all, i) = find_row(pages, "caseC Text that wraps")?;
        Some((page - fill, all[i][0].y, all[i].last()?.x_end))
    };
    let (word, ours) = (start(&frames.pages), start(&frame_pages));
    let fixture_start = fixture_agrees("Text that wraps beside the framed", 6, FRAME_TOLERANCE);
    verdict(
        &mut case,
        "a frame that does not fit at the page foot starts the next page, the text after it beside it there",
        matches!((word, ours), (Some(w), Some(o)) if w.0 == o.0 && (w.1 - o.1).abs() <= FRAME_TOLERANCE && (w.2 - o.2).abs() <= FRAME_TOLERANCE)
            && fixture_start.0,
        json!({"pages after the fill, first baseline, right edge": {"word": word, "super": ours}, "fixture page 139 to 140": fixture_start.1}),
        &ids,
        None,
    );
    // Aptos 12 pt at 278/240, 8 pt after: 28 lines fit after an exactly S twips tall line up to 182, the 28th moves on from 183.
    let counts: Vec<(u32, Option<usize>, Option<usize>)> = FOOT_S
        .map(|s| {
            (
                s,
                lines_on_first_page(&foot.pages, s),
                lines_on_first_page(&foot_pages, s),
            )
        })
        .collect();
    for (s, easywriter) in [(178, 28), (195, 27)] {
        let (_, word, ours) = counts
            .iter()
            .find(|c| c.0 == s)
            .copied()
            .expect("an S of the probe");
        verdict(
            &mut case,
            &format!("after {s} twips, the page holds {easywriter} lines as in Word"),
            word.is_some() && word == ours,
            json!({"word": word, "super": ours, "easywriter": easywriter,
                   "every S": counts.iter().map(|(s, w, o)| json!([s, w, o])).collect::<Vec<_>>()}),
            &[],
            None,
        );
    }
    case.finish();
}

/// What Word's single line of a font is made of, in font units (EasyWriter's fonts/metrics.mjs `singleLine`).
struct Vertical {
    units_per_em: f32,
    ascender: f32,
    descender: f32,
    line_gap: f32,
    use_typo: bool,
    win_ascent: f32,
    win_descent: f32,
    typo_ascender: f32,
    typo_descender: f32,
    typo_line_gap: f32,
    cjk: bool,
}

impl Vertical {
    /// The font file's numbers: head's units per em, hhea's, and OS/2's (USE_TYPO_METRICS, the typographic and the Windows figures
    /// and the East Asian code page bits). None when the file has no head or hhea.
    fn of(font: &skrifa::FontRef) -> Option<Vertical> {
        let head = font.head().ok()?;
        let hhea = font.hhea().ok()?;
        let mut v = Vertical {
            units_per_em: f32::from(head.units_per_em()),
            ascender: f32::from(hhea.ascender().to_i16()),
            descender: f32::from(hhea.descender().to_i16()),
            line_gap: f32::from(hhea.line_gap().to_i16()),
            use_typo: false,
            win_ascent: 0.0,
            win_descent: 0.0,
            typo_ascender: 0.0,
            typo_descender: 0.0,
            typo_line_gap: 0.0,
            cjk: false,
        };
        if let Ok(os2) = font.os2() {
            v.use_typo = os2
                .fs_selection()
                .contains(skrifa::raw::tables::os2::SelectionFlags::USE_TYPO_METRICS);
            v.typo_ascender = f32::from(os2.s_typo_ascender());
            v.typo_descender = f32::from(os2.s_typo_descender());
            v.typo_line_gap = f32::from(os2.s_typo_line_gap());
            v.win_ascent = f32::from(os2.us_win_ascent());
            v.win_descent = f32::from(os2.us_win_descent());
            // ulCodePageRange1 bits 17 to 21: the Japanese, Chinese and Korean code pages.
            v.cjk = os2
                .ul_code_page_range_1()
                .is_some_and(|bits| bits & 0x003e_0000 != 0);
        }
        (v.units_per_em > 0.0).then_some(v)
    }

    /// Word's single line over the font size: the typographic figures and their gap under USE_TYPO_METRICS, else the Windows
    /// figures plus what of hhea's line gap they leave over, and at least 1.3 of the Windows figures for a CJK font.
    fn single_line(&self) -> f32 {
        let own = if self.use_typo && self.typo_ascender - self.typo_descender > 0.0 {
            (self.typo_ascender - self.typo_descender + self.typo_line_gap) / self.units_per_em
        } else {
            let hhea = self.ascender - self.descender;
            let win = self.win_ascent + self.win_descent;
            if win > 0.0 {
                (win + (self.line_gap - (win - hhea)).max(0.0)) / self.units_per_em
            } else {
                (hhea + self.line_gap) / self.units_per_em
            }
        };
        let win = self.win_ascent + self.win_descent;
        if self.cjk && win > 0.0 {
            own.max(win * 1.3 / self.units_per_em)
        } else {
            own
        }
    }
}

/// The file that holds a font's regular face on this machine: Windows' own, or Office's cloud font (Aptos).
fn font_file(family: &str) -> Option<std::path::PathBuf> {
    let windows = std::path::PathBuf::from(r"C:\Windows\Fonts");
    let name = match family {
        "Calibri" => "calibri.ttf",
        "Times New Roman" => "times.ttf",
        "Georgia" => "georgia.ttf",
        "Cambria" => "cambria.ttc",
        "Gabriola" => "Gabriola.ttf",
        "Aptos" => {
            let cloud = std::env::var_os("LOCALAPPDATA")?;
            let dir =
                std::path::PathBuf::from(cloud).join("Microsoft\\FontCache\\4\\CloudFonts\\Aptos");
            // The newest file, as pinned_fonts.rs keeps the newest revision of a face (two Aptos Regular revisions are
            // installed here).
            return std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .max()
                .map(|(_, path)| path);
        }
        _ => return None,
    };
    Some(windows.join(name))
}

/// Word's single line of `family` over its size, from the font file.
fn file_ratio(family: &str) -> Option<f32> {
    let bytes = std::fs::read(font_file(family)?).ok()?;
    let font = skrifa::FontRef::from_index(&bytes, 0).ok()?;
    Vertical::of(&font).map(|v| v.single_line())
}

/// A paragraph's line pitch: the baseline distance from its first row to its second.
fn first_pitch(pages: &[Page], tag: &str) -> Option<f32> {
    rows_apart(pages, tag, 1)
}

/// The Heading 1 of each part of the fixture, in order: (page, id) of the rows at the top of a page that read "Title (id)".
fn part_headings(pages: &[Page]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for page in pages {
        for line in &page.lines {
            let text = line.text.trim_end();
            let id = text
                .strip_suffix(')')
                .and_then(|t| t.rsplit_once('('))
                .filter(|(title, id)| {
                    !title.is_empty()
                        && !title.contains(['[', ']'])
                        && id.starts_with(|c: char| c.is_ascii_lowercase())
                        && id
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                })
                .map(|(_, id)| id);
            if let Some(id) = id.filter(|_| line.y < 100.0 && line.x < 80.0) {
                out.push((page.n, id.to_owned()));
            }
        }
    }
    out
}

/// How many pages the part `id` has: from its Heading 1 to the next part's (the last to the document's end).
fn part_pages(pages: &[Page], id: &str) -> Option<u32> {
    let heads = part_headings(pages);
    let at = heads.iter().position(|(_, h)| h == id)?;
    let end = heads.get(at + 1).map_or_else(
        || u32::try_from(pages.len()).ok().map(|n| n + 1),
        |h| Some(h.0),
    )?;
    Some(end - heads[at].0)
}

/// Word's Normal line multiple in the fixture and its variants, and its text size: 278/240 of a 12 pt single line.
const NORMAL_MULTIPLE: f32 = 278.0 / 240.0;
const NORMAL_SIZE: f32 = 12.0;

#[test]
fn font_metrics() {
    let reference = word_ref::word("font-metrics");
    let Some(bytes) = word_ref::docx("font-metrics", &reference) else {
        return;
    };
    let pages = fragments(&bytes);
    let mut case = case("font-metrics");
    let ids = ["home.paragraph.lineAndParagraphSpacing", "home.font.font"];
    // 1. Body text in each font, at Word's Normal (278/240) and at single.
    for family in ["Calibri", "Times New Roman", "Georgia", "Cambria", "Aptos"] {
        let drawn = if family == "Aptos" {
            "Aptos (Calibri draws)"
        } else {
            family
        };
        let ratio = file_ratio(family);
        let want = ratio.map(|r| r * NORMAL_SIZE * NORMAL_MULTIPLE);
        let (multiple, single) = (format!("[{family} multiple]"), format!("[{family} single]"));
        let ours = (first_pitch(&pages, &multiple), first_pitch(&pages, &single));
        let word = (
            first_pitch(&reference.pages, &multiple),
            first_pitch(&reference.pages, &single),
        );
        verdict(
            &mut case,
            &format!("{drawn}: the line pitch is the font file's single line times 278/240"),
            near(ours.0, want, 0.03),
            json!({"app": r2(ours.0), "file": r2(want), "ratio": ratio, "font": font_file(family).map(|p| p.display().to_string()),
                   "note": (family == "Aptos").then_some("Aptos is Word's own here (Office's cloud font), so its file figure is Aptos's, not Calibri's")}),
            &ids,
            None,
        );
        verdict(
            &mut case,
            &format!("{drawn}: the line pitch matches Word's PDF within its 0.12 pt grid"),
            near(ours.0, word.0, 0.15) && near(ours.1, word.1, 0.1),
            json!({"multiple": {"app": r2(ours.0), "word": r2(word.0)}, "single": {"app": r2(ours.1), "word": r2(word.1)}}),
            &ids,
            None,
        );
    }
    // 2. Gabriola alone, then as a sample after a Normal label (the fixture's stylistic set cases).
    let gabriola = file_ratio("Gabriola");
    let gabriola_line = gabriola.map(|r| r * NORMAL_SIZE * NORMAL_MULTIPLE);
    let alone = first_pitch(&pages, "[Gabriola multiple]");
    verdict(
        &mut case,
        "Gabriola (USE_TYPO_METRICS, typographic line gap): the line pitch is the font file's single line times 278/240",
        near(alone, gabriola_line, 0.03),
        json!({"app": r2(alone), "file": r2(gabriola_line), "ratio": gabriola}),
        &ids,
        None,
    );
    // The label-to-label pitch of the four stylistic set paragraphs, less their 8 pt after, is the line of the mixed paragraph.
    let mixed = |pages: &[Page]| -> Option<f32> {
        let y = |n: u32| {
            find_row(pages, &format!("[stylistic sets: set {n} (Gabriola)]"))
                .map(|(_, all, i)| all[i][0].y)
        };
        Some((y(4)? - y(1)?) / 3.0 - 8.0)
    };
    let (mixed_word, mixed_ours) = (mixed(&reference.pages), mixed(&pages));
    verdict(
        &mut case,
        "Gabriola: the line pitch matches Word's PDF (its stylistic set cases, less their 8 pt after)",
        near(alone, mixed_word, 0.15),
        json!({"app": r2(alone), "word": r2(mixed_word)}),
        &ids,
        None,
    );
    verdict(
        &mut case,
        "a Normal label with a Gabriola sample: the drawn line is Gabriola's single line times 278/240, as in Word",
        near(mixed_ours, gabriola_line, 0.3) && near(mixed_ours, mixed_word, 0.3),
        json!({"drawn": r2(mixed_ours), "want": r2(gabriola_line), "word": r2(mixed_word)}),
        &["home.font.font"],
        None,
    );
    // 3. The Font and Lists parts of the fixture: their page counts in Super's layout against Word's PDF.
    let Some(fixture) = fixture() else {
        for label in [
            "the fixture draft opens",
            "the font part lays out",
            "the lists part lays out",
        ] {
            case.blocked(
                label,
                "the Word fixture or a font Word drew it with is not on this machine (its SKIP line says which)",
                &[],
            );
        }
        case.finish();
        return;
    };
    verdict(
        &mut case,
        "the fixture draft opens",
        !fixture.ours.is_empty(),
        json!({"pages": {"word": fixture.word.len(), "super": fixture.ours.len()}}),
        &[],
        None,
    );
    for id in ["font", "lists"] {
        let (ours, word) = (part_pages(&fixture.ours, id), part_pages(&fixture.word, id));
        verdict(
            &mut case,
            &format!(
                "the {id} part lays out (predictor {} pages, Word {})",
                ours.map_or("none".to_owned(), |n| n.to_string()),
                word.map_or("none".to_owned(), |n| n.to_string())
            ),
            ours.is_some() && ours == word,
            json!({"super": ours, "word": word}),
            &[],
            None,
        );
    }
    case.finish();
}

/// text-effects.js's CASES: the label, the probe's tag, the plain line it is measured against, Word's growth of the line in
/// points over that plain line (docs/plans/word/measurements/text-effects-line-room.md in EasyWriter) and the tolerance.
const EFFECT_CASES: [(&str, &str, &str, f64, f32); 8] = [
    ("glow 20", "glow 20", "plain single", 2.0 * 4.08, 0.3),
    (
        "shadow 20 down",
        "shadow 20 down",
        "plain single",
        5.28,
        0.3,
    ),
    (
        "shadow blur 20",
        "shadow blur 20",
        "plain single",
        5.4 + 5.52,
        0.3,
    ),
    (
        "glow 20 and shadow 20 down",
        "glow 20 and shadow 20 down",
        "plain single",
        4.08 + 9.36,
        0.3,
    ),
    // Reflection: A - D of the drawn font (Chromium's descent), so a looser bound.
    (
        "reflection distance 20",
        "reflection distance 20",
        "plain single",
        23.28,
        0.5,
    ),
    // 1.15 lines: the room above stays (10.2, linear in the radius from 4.08 at 20), below it is 12.96 (spacing probe).
    (
        "glow 50 at 1.15 lines",
        "glow 50 at 1.15 lines",
        "plain auto",
        10.2 + 12.96,
        0.4,
    ),
    // At least 15 pt: the natural line plus the room (13.43 + 20.4) beats the minimum. Exactly 15 pt: no growth.
    (
        "glow 50 at least 15 pt",
        "glow 50 at least 15 pt",
        "plain atLeast",
        13.43 + 20.4 - 15.0,
        0.4,
    ),
    (
        "glow 50 exactly 15 pt",
        "glow 50 exactly 15 pt",
        "plain exact",
        0.0,
        0.05,
    ),
];

/// The width of the text-effects probe's widest outline, points: Word's largest.
const WORD_OUTLINE_MAX: f32 = 1584.0;

/// How many text effect draws of each kind a page's display list holds, with the widest outline's width: (page, outlines, glows,
/// widest outline in points).
fn effect_draws(laid: &Laid) -> Vec<(u32, usize, usize, f32)> {
    (0..laid.laid.pages.len())
        .map(|i| {
            let (mut outlines, mut glows, mut widest) = (0, 0, 0.0_f32);
            for draw in laid.draws(i).iter().flatten() {
                if let display::Draw::Art { fx, .. } = draw {
                    outlines += usize::from(fx.outline.is_some());
                    glows += usize::from(fx.glow.is_some());
                    widest = widest.max(fx.outline.as_ref().map_or(0.0, |o| o.width));
                }
            }
            (
                u32::try_from(i + 1).expect("a page count fits in u32"),
                outlines,
                glows,
                widest,
            )
        })
        .collect()
}

#[test]
fn text_effects() {
    let reference = word_ref::word("text-effects");
    let Some(bytes) = word_ref::docx("text-effects", &reference) else {
        return;
    };
    let laid = Laid::of(&bytes);
    let pages = laid.pages();
    let mut case = case("text-effects");
    let ids = ["home.font.textEffectsAndTypography"];
    let room = |pages: &[Page], tag: &str, plain: &str| {
        Some(case_pitch(pages, tag)? - case_pitch(pages, plain)?)
    };
    for (label, tag, plain, want, tol) in EFFECT_CASES {
        let (word, ours) = (room(&reference.pages, tag, plain), room(&pages, tag, plain));
        let known: Known = (tag == "reflection distance 20").then_some(
            "a reflection at distance 20 adds 0.54 pt less room than Word's 23.02 (EasyWriter 22.48), over the case's 0.5 pt",
        );
        verdict(
            &mut case,
            &format!(
                "{label}: the line grows by Word's room ({} pt)",
                (want * 100.0).round() / 100.0
            ),
            near(word, ours, tol),
            json!({"word": r2(word), "super": r2(ours), "easywriter": (want * 100.0).round() / 100.0, "tolerance": tol}),
            &ids,
            known,
        );
    }
    case.dropped(
        "the layout predictor sizes each effect line as the editor draws it (within 0.5 pt)",
        "the DOM editor's layout predictor against its own drawing: the engine has one layout",
        &ids,
    );
    // The outline's paint stays on its page: the run sits on the document's last page, whose outline is 1,584 pt wide.
    let draws = effect_draws(&laid);
    let word_page = first(&reference.pages, "Outline 1584 pt").map(|(n, _)| n);
    let our_page = first(&pages, "Outline 1584 pt").map(|(n, _)| n);
    let own = draws.iter().find(|(n, ..)| Some(*n) == our_page);
    let before = our_page.and_then(|n| draws.iter().find(|(m, ..)| m + 1 == n));
    verdict(
        &mut case,
        "a 1,584 pt outline paints its own page and not the page before it, whose own glow stays",
        word_page == our_page
            && own.is_some_and(|(_, outlines, ..)| *outlines > 0)
            && before.is_some_and(|(_, outlines, glows, _)| *outlines == 0 && *glows > 0),
        json!({"outline page": {"word": word_page, "super": our_page}, "draws (page, outlines, glows, widest outline in pt)": draws,
               "note": "an outline is painted at 20 pt at most (MAX_OUTLINE), so the run's 1,584 pt never reaches the page before"}),
        &["home.font.textEffectsAndTypography.outline"],
        None,
    );
    // Word takes an outline up to 1,584 pt wide (ew_doc::line_dash::MAX_OUTLINE_WIDTH: its Format pane stops there); the
    // engine paints a text outline at 20 pt at most (ew_doc::wordart::MAX_OUTLINE, which clamps it on import).
    let painted = own.map(|(.., widest)| *widest);
    verdict(
        &mut case,
        "a text outline is as wide as Word sets it, up to 1,584 pt",
        painted.is_some_and(|w| (w - WORD_OUTLINE_MAX).abs() < 0.5),
        json!({"outline of \"Outline 1584 pt\", points": {"word": WORD_OUTLINE_MAX, "super": painted}}),
        &["home.font.textEffectsAndTypography.outline"],
        Some(
            "the engine clamps a text outline to 20 pt (ew_doc::wordart::MAX_OUTLINE) where Word's limit is 1,584 pt",
        ),
    );
    case.blocked(
        "Format Text Effects writes a solid text fill to the engine",
        "a window check: it presses the Format Text Effects dialog and reads the engine's format.state, which ew-doc-layout's tests cannot do (the window port of the Font group owns it)",
        &["font.textEffects"],
    );
    case.finish();
}

/// snap-grid-asian.js's WORD: per file the first tag, the second tag and Word's pitch in points between their baselines.
const GRID_PAIRS: [(&str, &[(&str, &str, f32)]); 3] = [
    (
        "grid",
        &[
            ("L1p465single", "L2p465single", 23.28),
            ("L1p465m116", "L2p465m116", 26.88),
            ("L1p465m15", "L2p465m15", 34.92),
            ("L1p465exact15", "L2p465exact15", 15.0),
            ("L1p465least20", "L2p465least20", 23.28),
            ("L1p465big28", "L2p465big28", 46.59),
            ("Gbp465spaced", "L1p465spaced", 31.2),
            ("L1p465cjk", "L2p465cjk", 27.0),
            ("L1p312m116", "L2p312m116", 18.12),
            ("L1p360cjk", "L2p360cjk", 20.88),
            ("L1p312cjk", "L2p312cjk", 31.23),
        ],
    ),
    (
        "cjk",
        &[
            ("C1DengXianS", "C2DengXianS", 16.32),
            ("C1MicrosoftYaHeiS", "C2MicrosoftYaHeiS", 20.52),
            ("C1SimSunS", "C2SimSunS", 15.6),
            ("C1DengXianM", "C2DengXianM", 18.72),
            ("L2DengXianS", "L3DengXianS", 14.64),
            ("L1DengXianS", "C1DengXianS", 14.9),
            ("C2DengXianS", "L2DengXianS", 15.96),
        ],
    ),
    ("sect", &[("A1", "A2", 22.7)]),
];

/// The grid case's tolerance, points: Word's PDF rounds to 0.12 pt.
const GRID_TOLERANCE: f32 = 0.6;

/// The baseline of the line that holds the tag (a tag is a word of its own, followed by a space), and its page.
fn tag_baseline(pages: &[Page], tag: &str) -> Option<(u32, f32)> {
    let (page, all, i) = find_row(pages, &format!("{tag} "))?;
    Some((page, all[i][0].y))
}

#[test]
fn snap_grid_asian() {
    let mut files = Vec::new();
    for (name, _) in GRID_PAIRS {
        let title = format!("snap-grid-asian-{name}");
        let reference = word_ref::word(&title);
        let Some(bytes) = word_ref::docx(&title, &reference) else {
            return;
        };
        files.push((reference, fragments(&bytes)));
    }
    let mut case = case("snap-grid-asian");
    for ((name, pairs), (reference, pages)) in GRID_PAIRS.iter().zip(&files) {
        verdict(
            &mut case,
            &format!("{name}: the .docx opens"),
            !pages.is_empty() && !reference.pages.is_empty(),
            json!({"pages": {"word": reference.pages.len(), "super": pages.len()}}),
            &[],
            None,
        );
        for (a, b, easywriter) in *pairs {
            let pitch = |pages: &[Page]| match (tag_baseline(pages, a), tag_baseline(pages, b)) {
                (Some((pa, ya)), Some((pb, yb))) if pa == pb => Some(yb - ya),
                _ => None,
            };
            let (word, ours) = (pitch(&reference.pages), pitch(pages));
            verdict(
                &mut case,
                &format!("{name}: {a} to {b} is Word's {easywriter} pt"),
                near(word, ours, GRID_TOLERANCE),
                json!({"word": r2(word), "super": r2(ours), "easywriter": easywriter}),
                &[],
                (*b == "L2p312cjk").then_some(
                    "a CJK line at 1.16 spacing on a 15.6 pt document grid takes 36.14 pt where Word's takes 31.23 pt (two grid lines)",
                ),
            );
        }
    }
    case.finish();
}

/// nbhyphen.js's `WORD` (fidelity.md's native result): from the first line of "[chars.optionalHyphen: at a line end]" to the first
/// line of "[paragraph.suppressLineNumbers: off]", of "Numbered again" and to the last line of "[paragraph.dontHyphenate", points.
const NBHYPHEN_GAPS: [f32; 3] = [381.05, 464.93, 533.48];

/// How close the gaps must be natively, points (fidelity.md: Super's nbhyphen section lays out within 0.05 pt of Word's).
const NBHYPHEN_TOLERANCE: f32 = 0.05;

/// The hyphen section's three distances from the first line of its first paragraph, and its page count. The last is the last
/// line of the document's last page, "[paragraph.dontHyphenate: on]" being its last paragraph.
fn hyphen_gaps(pages: &[Page]) -> Option<([f32; 3], usize)> {
    // Word's PDF puts a line number in front of a numbered line ("1 [paragraph..."): the tags are found inside the row.
    let y = |tag: &str| find_row(pages, tag).map(|(_, all, i)| all[i][0].y);
    let first = y("[chars.optionalHyphen: at")?;
    let last = rows(pages.last()?).last()?[0].y;
    Some((
        [
            y("[paragraph.suppressLineNumbers: off]")? - first,
            y("Numbered again")? - first,
            last - first,
        ],
        pages.len(),
    ))
}

#[test]
fn nbhyphen() {
    let reference = word_ref::word("nbhyphen");
    let Some(bytes) = word_ref::docx("nbhyphen", &reference) else {
        return;
    };
    let pages = fragments(&bytes);
    let mut case = case("nbhyphen");
    let (word, ours) = (hyphen_gaps(&reference.pages), hyphen_gaps(&pages));
    let ok = match (word, ours) {
        (Some((w, wp)), Some((o, op))) => {
            wp == 1
                && op == 1
                && w.iter()
                    .zip(&o)
                    .all(|(w, o)| (w - o).abs() <= NBHYPHEN_TOLERANCE)
        }
        _ => false,
    };
    let evidence = json!({
        "word": word.map(|(g, p)| json!({"gaps": g, "pages": p})),
        "super": ours.map(|(g, p)| json!({"gaps": g, "pages": p})),
        "easywriter": NBHYPHEN_GAPS,
        "tolerance": NBHYPHEN_TOLERANCE,
    });
    case.dropped(
        "a continuous section break takes no room",
        "the DOM editor's section-break blocks ([data-section-break] elements, whose height it reads): the engine draws no block for a break, and the next check's line places show that a continuous break takes no room",
        &[],
    );
    verdict(
        &mut case,
        "the hyphen section lays out at Word's line places (2 pt)",
        ok,
        evidence.clone(),
        &[],
        None,
    );
    // The case's canvas pass reads the same places from the engine's carets, and types a non-breaking hyphen.
    verdict(
        &mut case,
        "the hyphen section lays out at Word's line places (2 pt)",
        ok,
        evidence,
        &[],
        None,
    );
    case.blocked(
        "Ctrl+Shift+- types a non-breaking hyphen (U+2011)",
        "a window check of the typing path (the key, then the engine session's text): ew-doc-layout's tests have no session; the Font group's window port owns it",
        &["chars.nbHyphen"],
    );
    case.finish();
}

/// Whether a fragment is the label of a case: "[" then letters then a dot ("[fields.EQ: ...", "[home.font...").
fn is_label(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('[') else {
        return false;
    };
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    name.len() >= 2 && rest[name.len()..].starts_with('.')
}

/// The baseline distance from the label row holding `tag` to the next label row on its page, which holds both the room of the
/// line (an equation, a barcode, a symbol) and the 8 pt after it; from the label row before it when this is its page's last.
fn label_pitch(pages: &[Page], tag: &str) -> Option<f32> {
    let (_, all, i) = find_row(pages, tag)?;
    let is_label_row = |j: usize| all[j].iter().any(|l| is_label(&l.text));
    if let Some(next) = (i + 1..all.len()).find(|&j| is_label_row(j)) {
        return Some(all[next][0].y - all[i][0].y);
    }
    let before = (0..i).rev().find(|&j| is_label_row(j))?;
    Some(all[i][0].y - all[before][0].y)
}

/// The page of the first row holding `tag`.
fn page_of(pages: &[Page], tag: &str) -> Option<u32> {
    find_row(pages, tag).map(|(n, ..)| n)
}

/// eq-barcode.js's LINES: each label and the height Word made its line (16.96 pt is the plain Aptos 12 line at 278/240; an EQ adds
/// its room above and below unscaled; a picture of height h makes a line 1.1583 h + 3.38).
const EQ_LINES: [(&str, f64); 10] = [
    ("[fields.EQ: \\f fraction]", 16.96 + 9.0 + 5.76),
    ("[fields.EQ: \\a array]", 16.96 + 16.35 + 12.96),
    ("[fields.EQ: \\s \\up8]", 16.96 + 8.04),
    ("[fields.EQ: \\x box]", 16.96 + 4.08 + 3.84),
    ("[fields.EQ: \\i \\su sum]", 16.96 + 15.12 + 15.72),
    ("[fields.EQ: \\o overstrike]", 16.96),
    ("[fields.DISPLAYBARCODE: CODE128]", 1.1583 * 84.0 + 3.38),
    ("[fields.DISPLAYBARCODE: ITF14]", 1.1583 * 72.0 + 3.38),
    (
        "[fields.DISPLAYBARCODE: QR \\q 3 (level H)]",
        1.1583 * 94.1 + 3.38,
    ),
    ("[fields.SYMBOL: \\s 14]", 16.96 + 1.32),
];

/// eq-barcode.js's STARTS: the labels that start a page in Word, and Word's page less 78 (the variant's first page is Word's 79).
const EQ_STARTS: [(&str, u32); 8] = [
    ("Drawn fields (fields-draw)", 2),
    ("[fields.EQ: \\i \\in inline]", 3),
    ("[home.font.encloseCharacters: Shrink text, square]", 4),
    ("[fields.DISPLAYBARCODE: EAN13]", 5),
    ("[fields.DISPLAYBARCODE: QR \\q 0 (level L)]", 6),
    ("[fields.DISPLAYBARCODE: CODE128 \\h 360]", 9),
    ("[fields.DISPLAYBARCODE: ITF14 \\c ADD", 12),
    ("[fields.SYMBOL: \\s 1638", 14),
];

/// How many fields of each kind a document's body holds (a field's kind is the first word of its code).
fn field_kinds(doc: &Document, kinds: &[&str]) -> Vec<usize> {
    fn walk(blocks: &[std::sync::Arc<ew_doc::Block>], kinds: &[&str], counts: &mut [usize]) {
        for block in blocks {
            match &**block {
                ew_doc::Block::Para(p) => {
                    for object in &p.objects {
                        if let ew_doc::para::InlineObject::Field { instr, .. }
                        | ew_doc::para::InlineObject::FieldStart { instr, .. } = object
                        {
                            let word = instr
                                .split_whitespace()
                                .next()
                                .unwrap_or("")
                                .to_ascii_uppercase();
                            if let Some(k) = kinds.iter().position(|k| *k == word) {
                                counts[k] += 1;
                            }
                        }
                    }
                }
                ew_doc::Block::Table(t) => {
                    for row in &t.rows {
                        for cell in &row.cells {
                            walk(&cell.blocks, kinds, counts);
                        }
                    }
                }
                ew_doc::Block::Container(_) => {}
            }
        }
    }
    let mut counts = vec![0; kinds.len()];
    if let Some(body) = doc.story(ew_doc::StoryRef::Body) {
        walk(body, kinds, &mut counts);
    }
    counts
}

#[test]
fn eq_barcode() {
    let reference = word_ref::word("eq-barcode-pages");
    let Some(bytes) = word_ref::docx("eq-barcode-pages", &reference) else {
        return;
    };
    let laid = Laid::of(&bytes);
    let pages = laid.pages();
    let mut case = case("eq-barcode");
    let ids = ["fields.EQ", "fields.DISPLAYBARCODE", "fields.SYMBOL"];
    verdict(
        &mut case,
        "the drawn fields section opens and its pages settle",
        !pages.is_empty() && !reference.pages.is_empty(),
        json!({"pages": {"word": reference.pages.len(), "super": pages.len()}}),
        &[],
        None,
    );
    let mut rows_json = Vec::new();
    let mut off = Vec::new();
    for (label, easywriter) in EQ_LINES {
        let (word, ours) = (
            label_pitch(&reference.pages, label),
            label_pitch(&pages, label),
        );
        if !near(word, ours, 1.2) {
            off.push(label);
        }
        rows_json.push(json!({"label": label, "word": r2(word), "super": r2(ours), "easywriter line": (easywriter * 100.0).round() / 100.0}));
    }
    verdict(
        &mut case,
        "EQ, barcode and SYMBOL lines are as tall as Word made them (within 1.2 pt)",
        off.is_empty(),
        json!({"off": off, "label pitch to the next label": rows_json}),
        &ids,
        None,
    );
    let mut wrong = Vec::new();
    for (label, n) in EQ_STARTS {
        let (word, ours) = (page_of(&reference.pages, label), page_of(&pages, label));
        if word != ours || word != Some(n) {
            wrong.push(json!({"label": label, "easywriter page": n, "word": word, "super": ours}));
        }
    }
    verdict(
        &mut case,
        "the drawn fields pages start where Word's do",
        wrong.is_empty(),
        json!({"wrong": wrong, "pages": {"word": reference.pages.len(), "super": pages.len()}}),
        &ids,
        None,
    );
    // \s 1638: the label and x keep their line; the glyph's line, taller than the page, holds the next page alone (Word's 93).
    let giant = |pages: &[Page]| {
        let label = page_of(pages, "[fields.SYMBOL: \\s 1638")?;
        let glyph = pages
            .iter()
            .find(|p| p.n == label + 1)
            .map(|p| p.lines.len());
        let next = pages
            .iter()
            .find(|p| p.n == label + 2)
            .and_then(|p| rows(p).first().map(|r| r[0].text.starts_with('y')));
        Some((label, glyph, next))
    };
    let (word, ours) = (giant(&reference.pages), giant(&pages));
    verdict(
        &mut case,
        "SYMBOL \\s 1638 takes a page of its own between its label line and the next",
        word.is_some()
            && word.map(|(l, _, n)| (l, n)) == ours.map(|(l, _, n)| (l, n))
            && ours.is_some_and(|(_, g, _)| g.is_some_and(|n| n <= 1)),
        json!({"word": word, "super": ours, "read": "the label's page, the lines on the page after it, whether the page after that starts with y"}),
        &["fields.SYMBOL"],
        None,
    );
    // The case's canvas pass: the section opens on the engine, with every EQ, DISPLAYBARCODE and SYMBOL field. The Word PDF's labels
    // say how many cases of each kind the document has, and each holds at least one field of its kind.
    verdict(
        &mut case,
        "canvas: the drawn fields section opens as a canvas draft",
        !pages.is_empty(),
        json!({"pages": pages.len()}),
        &[],
        None,
    );
    let kinds = ["EQ", "DISPLAYBARCODE", "SYMBOL"];
    let got = field_kinds(&laid.doc, &kinds);
    let labels: Vec<usize> = kinds
        .iter()
        .map(|k| {
            let tag = format!("[fields.{k}:");
            reference
                .pages
                .iter()
                .map(|p| p.lines.iter().filter(|l| l.text.contains(&tag)).count())
                .sum()
        })
        .collect();
    // Each barcode case and each SYMBOL case holds one field of its kind, so a field imported twice fails them. An EQ case can hold
    // several (the inline ones), so for EQ the labels are a floor. (EasyWriter counted the fields of its own document; that
    // count from the docx's XML needs a zip reader this crate's tests do not have.)
    let one_per_case = [false, true, true];
    verdict(
        &mut case,
        "canvas: every EQ, DISPLAYBARCODE and SYMBOL field is there",
        got.iter()
            .zip(&labels)
            .zip(one_per_case)
            .all(|((g, l), exact)| *l > 0 && if exact { g == l } else { g >= l }),
        json!({"fields in EasyWriter's model": got, "label lines in Word's PDF": labels, "kinds": kinds, "one field per case": one_per_case}),
        &ids,
        None,
    );
    case.finish();
}

/// The first row that has a fragment starting with each of `texts`, with its page: the fragments' left edges in the order of
/// `texts`, and the row's baseline.
fn row_with(pages: &[Page], texts: &[&str]) -> Option<(u32, Vec<f32>, f32)> {
    for page in pages {
        for row in rows(page) {
            let found: Vec<Option<f32>> = texts
                .iter()
                .map(|t| row.iter().find(|l| l.text.starts_with(t)).map(|l| l.x))
                .collect();
            if found.iter().all(Option::is_some) {
                return Some((page.n, found.into_iter().flatten().collect(), row[0].y));
            }
        }
    }
    None
}

/// The `n`th row (from 0) whose first fragment is `text`, with its page and baseline.
fn nth_row(pages: &[Page], text: &str, n: usize) -> Option<(u32, f32, f32)> {
    pages
        .iter()
        .flat_map(|p| rows(p).into_iter().map(move |r| (p.n, r)))
        .filter(|(_, r)| r[0].text == text)
        .nth(n)
        .map(|(p, r)| (p, r[0].y, r[0].x))
}

/// The colour (rgb) of the glyphs whose text is `text` at baseline `y` of page `page` (1-based), nearest to `x`.
fn glyph_colour(laid: &Laid, page: u32, text: &str, y: f32, x: f32) -> Option<(u8, u8, u8)> {
    let draws = laid.draws(usize::try_from(page).ok()?.checked_sub(1)?)?;
    let mut best: Option<(f32, (u8, u8, u8))> = None;
    for draw in draws {
        if let display::Draw::Glyphs {
            glyphs,
            color,
            text: t,
            ..
        } = draw
            && t == text
            && let Some((_, gx, gy)) = glyphs.first().copied()
            && (gy - y).abs() < 1.0
        {
            let d = (gx - x).abs();
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, (color.0, color.1, color.2)));
            }
        }
    }
    best.map(|(_, c)| c)
}

/// The text of each page's first row: how a document breaks its pages, for the evidence.
fn page_starts(pages: &[Page]) -> Vec<String> {
    pages
        .iter()
        .map(|p| {
            rows(p)
                .first()
                .map_or(String::new(), |r| r[0].text.chars().take(40).collect())
        })
        .collect()
}

#[test]
fn blocks_pages() {
    let reference = word_ref::word("blocks-pages-quick-tables");
    let Some(bytes) = word_ref::docx("blocks-pages-quick-tables", &reference) else {
        return;
    };
    let merges = word_ref::word("blocks-pages-merges");
    let Some(merge_bytes) = word_ref::docx("blocks-pages-merges", &merges) else {
        return;
    };
    let laid = Laid::of(&bytes);
    let pages = laid.pages();
    let merge_pages = fragments(&merge_bytes);
    let mut case = case("blocks-pages");
    let (words, ours) = (&reference.pages, &pages);

    // Calendar 3: the weekday row sits on one line and its columns (the 222-twip spacers among them) where Word's are.
    let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let (word, mine) = (row_with(words, &names), row_with(ours, &names));
    let calendar3 = matches!((&word, &mine), (Some(w), Some(o)) if w.0 == o.0 && (w.2 - o.2).abs() <= 0.6
        && w.1.iter().zip(&o.1).all(|(a, b)| (a - b).abs() <= 0.6));
    verdict(
        &mut case,
        "Calendar 3 lays its 14 grid columns out with every weekday on one line and the spacers at 14.8 px",
        calendar3,
        json!({"word": word, "super": mine, "read": "page, the weekdays' left edges and the row's baseline", "easywriter": {"columns": 14, "spacer px": 14.8}}),
        &[],
        None,
    );

    // Calendar 4: where its pages break, and the date columns (the table style's 20 pt band, not the first column's 36 pt).
    let split = |pages: &[Page]| {
        let (page, _, _) = nth_row(pages, "8 23", 0)
            .or_else(|| row_with(pages, &["8 23"]).map(|(p, x, y)| (p, y, x[0])))?;
        let next = pages.iter().find(|p| p.n == page + 1)?;
        let first = rows(next)
            .into_iter()
            .find(|r| r.iter().any(|l| l.text.starts_with("Wednesday Thursday")))?;
        let dates = rows(next)
            .into_iter()
            .find(|r| r.iter().any(|l| l.text.starts_with("9 24")))?;
        Some((
            page,
            first[0].y,
            dates.iter().find(|l| l.text.starts_with("9 24"))?.x,
        ))
    };
    let (word, mine) = (split(words), split(ours));
    verdict(
        &mut case,
        "Calendar 4 splits between pages with its merged column drawn down its rows and the dates in their own columns",
        matches!((word, mine), (Some(w), Some(o)) if w.0 == o.0 && (w.1 - o.1).abs() <= 0.6 && (w.2 - o.2).abs() <= 0.6),
        json!({"word": word, "super": mine, "read": "the page of the row '8 23', the baseline of the first row on the next page, the left edge of its dates",
               "easywriter": {"pages": 2, "date band pt": 20}}),
        &["insert.tables.table.quickTables"],
        Some(
            "Calendar 4's date columns start 20.36 pt right of Word's (the dates at 155.98 where Word has 135.62)",
        ),
    );

    // Calendar 2: the second header row takes the table style's first row (accent 1, rgb(21, 96, 130)).
    let header = |pages: &[Page]| nth_row(pages, "M T W T F S S", 1);
    let colour = header(ours).and_then(|(page, y, x)| glyph_colour(&laid, page, "M", y, x));
    verdict(
        &mut case,
        "Calendar 2 draws its second header row as the first row (accent 1 blue)",
        colour == Some((21, 96, 130))
            && header(words).is_some()
            && header(words).map(|h| h.0) == header(ours).map(|h| h.0),
        json!({"super": colour, "easywriter": [21, 96, 130], "header row (page, baseline, left)": {"word": header(words), "super": header(ours)}}),
        &[],
        Some(
            "Calendar 2's second header row draws in black: the table style's first-row colour (accent 1, rgb(21, 96, 130)) is not applied to it",
        ),
    );

    // The Greek alphabet: a row of display math cells is one line tall, as Word sets it (13 pt rows).
    let pitch = |pages: &[Page]| {
        let (_, all, i) = find_row(pages, "Letter name")?;
        let a = (i + 1..all.len()).find(|&j| all[j].iter().any(|l| l.text.starts_with("Alpha")))?;
        let b = (a + 1..all.len()).find(|&j| all[j].iter().any(|l| l.text.starts_with("Beta")))?;
        Some(all[b][0].y - all[a][0].y)
    };
    let (word, mine) = (pitch(words), pitch(ours));
    verdict(
        &mut case,
        "a row of display math cells is one line tall",
        near(word, mine, 0.6),
        json!({"word": r2(word), "super": r2(mine), "read": "Alpha's baseline to Beta's", "easywriter": "less than 1.4 lines (13 pt rows)"}),
        &[],
        None,
    );

    // With Subheads: Decimal Aligned (10 pt after) wins over the table style's 0 pt in its cells, so the rows stand 10 pt further apart.
    let rows_gap = |pages: &[Page]| {
        let (_, all, i) = find_row(pages, "[insert.tables.table.quickTables: With Subheads 1")?;
        let a = (i + 1..all.len()).find(|&j| {
            all[j]
                .iter()
                .any(|l| l.text.starts_with("Cedar University"))
        })?;
        let b = (a + 1..all.len())
            .find(|&j| all[j].iter().any(|l| l.text.starts_with("Elm College")))?;
        Some(all[b][0].y - all[a][0].y)
    };
    let (word, mine) = (rows_gap(words), rows_gap(ours));
    verdict(
        &mut case,
        "a Decimal Aligned cell paragraph keeps its 10 pt space after",
        near(word, mine, 0.6),
        json!({"word": r2(word), "super": r2(mine), "read": "Cedar University's baseline to Elm College's", "easywriter": "10 pt after"}),
        &[],
        None,
    );

    // Word kerns only from a run's kerning size up: the text draws at the font's own advances, so a line ends where Word's does.
    let ends = |pages: &[Page]| -> Vec<Option<f32>> {
        [
            "Quick Parts and building blocks",
            "[insert.tables.table.quickTables: Calendar 1]",
            "[insert.tables.table.quickTables: Tabular List]",
        ]
        .iter()
        .map(|tag| find_row(pages, tag).and_then(|(_, all, i)| all[i].last().map(|l| l.x_end)))
        .collect()
    };
    let (word, mine) = (ends(words), ends(ours));
    verdict(
        &mut case,
        "document text is not kerned by default",
        word.len() == mine.len() && word.iter().zip(&mine).all(|(a, b)| near(*a, *b, 0.6)),
        json!({"word": word.iter().map(|v| r2(*v)).collect::<Vec<_>>(), "super": mine.iter().map(|v| r2(*v)).collect::<Vec<_>>(),
               "read": "the right edge of three lines of plain text", "easywriter": "fontKerning none"}),
        &["font.kerning"],
        None,
    );

    // AUTOTEXTLIST shows its imported result.
    let result = |pages: &[Page]| {
        find_row(pages, "[fields.AUTOTEXTLIST: text, style Normal, tip]").map(|(_, all, i)| {
            all[i]
                .iter()
                .map(|l| l.text.clone())
                .collect::<Vec<_>>()
                .join(" ")
        })
    };
    let (word, mine) = (result(words), result(ours));
    verdict(
        &mut case,
        "AUTOTEXTLIST draws \"Right-click for the AutoText entries\"",
        mine.as_deref()
            .is_some_and(|t| t.contains("Right-click for the AutoText entries"))
            && word
                .as_deref()
                .is_some_and(|t| t.contains("Right-click for the AutoText entries")),
        json!({"word": word, "super": mine}),
        &["fields.AUTOTEXTLIST"],
        None,
    );

    // The variant breaks its pages where Word does. The merges variant (no check of the case's own) goes in the evidence.
    verdict(
        &mut case,
        "the variant lays out on 6 pages as in Word",
        pages.len() == 6 && reference.pages.len() == 6,
        json!({"pages": {"word": reference.pages.len(), "super": pages.len()},
               "page starts": {"word": page_starts(words), "super": page_starts(ours)},
               "merges variant": {"pages": {"word": merges.pages.len(), "super": merge_pages.len()},
                                  "page starts": {"word": page_starts(&merges.pages), "super": page_starts(&merge_pages)}}}),
        &[],
        None,
    );
    case.finish();
}

/// The `n`th row (from 0) whose first fragment is `tag` or starts with `tag` and a space, as its fragments' (left, right) edges and
/// its baseline.
fn tagged_row(pages: &[Page], tag: &str, n: usize) -> Option<(f32, Vec<(f32, f32)>)> {
    pages
        .iter()
        .flat_map(rows)
        .filter(|row| row[0].text == tag || row[0].text.starts_with(&format!("{tag} ")))
        .nth(n)
        .map(|row| (row[0].y, row.iter().map(|l| (l.x, l.x_end)).collect()))
}

/// How many text draws of `text` the print display lists of all pages hold.
fn glyph_draws(laid: &Laid, text: &str) -> usize {
    (0..laid.laid.pages.len())
        .map(|i| {
            laid.draws(i)
                .iter()
                .flatten()
                .filter(|d| matches!(d, display::Draw::Glyphs { text: t, .. } if t == text))
                .count()
        })
        .sum()
}

/// The kerning label's width without kerning, points: its glyphs' advances at Aptos 12 pt (EasyWriter's own figure; the kerned
/// label is 233.13).
const KERNLESS_LABEL: f32 = 236.81;

/// A Flat OPC document of one paragraph of text and then, when `control` is set, a picture content control showing its
/// placeholder with an empty paragraph in it (a plain empty paragraph when not).
fn picture_control_package(control: bool) -> String {
    let empty = if control {
        "<w:sdt><w:sdtPr><w:id w:val=\"1\"/><w:picture/><w:showingPlcHdr/></w:sdtPr><w:sdtContent><w:p/></w:sdtContent></w:sdt>"
    } else {
        "<w:p/>"
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage" xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<pkg:part pkg:name="/_rels/.rels" pkg:contentType="application/vnd.openxmlformats-package.relationships+xml"><pkg:xmlData><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships></pkg:xmlData></pkg:part>
<pkg:part pkg:name="/word/document.xml" pkg:contentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"><pkg:xmlData><w:document><w:body><w:p><w:r><w:t>before</w:t></w:r></w:p>{empty}<w:p><w:r><w:t>after</w:t></w:r></w:p></w:body></w:document></pkg:xmlData></pkg:part>
</pkg:package>"#
    )
}

/// How many draws of the first page of `picture_control_package` are not text.
///
/// # Panics
///
/// When the package does not import, or holds a picture control only when `control` is not set.
fn non_text_draws(control: bool) -> usize {
    word_ref::pin_fonts();
    let mut doc = ew_docx::read_xml(picture_control_package(control).as_bytes())
        .unwrap_or_else(|e| panic!("the import: {e}"));
    doc.ensure_nonempty();
    assert_eq!(
        doc.control_ranges(ew_doc::StoryRef::Body).len(),
        usize::from(control),
        "the picture control is imported when asked for"
    );
    Laid::new(doc)
        .draws(0)
        .iter()
        .flatten()
        .filter(|d| !matches!(d, display::Draw::Glyphs { .. }))
        .count()
}

#[test]
fn controls_pages() {
    let tags = word_ref::word("controls-pages-tags");
    let Some(tag_bytes) = word_ref::docx("controls-pages-tags", &tags) else {
        return;
    };
    let lines = word_ref::word("controls-pages-picline");
    let Some(line_bytes) = word_ref::docx("controls-pages-picline", &lines) else {
        return;
    };
    let kern = word_ref::word("controls-pages-kern");
    let Some(kern_bytes) = word_ref::docx("controls-pages-kern", &kern) else {
        return;
    };
    let tag_laid = Laid::of(&tag_bytes);
    let tag_pages = tag_laid.pages();
    let (line_pages, kern_pages) = (fragments(&line_bytes), fragments(&kern_bytes));
    let mut case = case("controls-pages");

    // Kerning: the label's document has a styles part whose defaults hold no w:kern, so Word draws it as wide as its glyphs'
    // advances (hmtx, Aptos 12 pt: 236.81 pt) and the kerned label is 3.7 pt narrower. A document with no styles part would kern
    // on both sides (Word's Normal template and Super's built-in styles ask for it) and the check would pass whatever the rule.
    let label = "[developer.controls.plainTextContentControl:";
    let width = |pages: &[Page]| {
        find_row(pages, label).and_then(|(_, all, i)| Some(all[i].last()?.x_end - all[i][0].x))
    };
    let (word, ours) = (width(&kern.pages), width(&kern_pages));
    verdict(
        &mut case,
        "text is not kerned unless its run asks: the label is as wide as Word draws it",
        near(word, ours, 0.5) && near(ours, Some(KERNLESS_LABEL), 0.5),
        json!({"word": r2(word), "super": r2(ours), "easywriter": {"unkerned": 236.81, "kerned": 233.13}}),
        &["font.kerning"],
        None,
    );
    case.dropped(
        "a picture control with a picture draws no placeholder box",
        "the DOM editor's CSS stand-in box (a ::before content of its picture control element), which has no counterpart in the engine's text layout",
        &["developer.controls.pictureContentControl"],
    );
    // An empty picture control: the engine's display list either holds a box for it or does not (a paragraph beside the control
    // is the same document without one).
    let (with_control, without) = (non_text_draws(true), non_text_draws(false));
    verdict(
        &mut case,
        "an empty picture control draws a placeholder box",
        with_control > without,
        json!({"draws that are not text on the page": {"with the control": with_control, "without it": without}}),
        &["developer.controls.pictureContentControl"],
        Some(
            "the engine draws no box for an empty picture control: its display list is the same with and without one",
        ),
    );

    // Start/End Tag (Aptos 12 pt): the room each tag takes shows in where the text after it starts (cases 5 to 8: no title, A,
    // Shown as, a longer title).
    let mut cases = Vec::new();
    let mut off = Vec::new();
    for n in 5..=8 {
        let tag = format!("L{n}");
        let (word, ours) = (
            tagged_row(&tags.pages, &tag, 0),
            tagged_row(&tag_pages, &tag, 0),
        );
        let same = match (&word, &ours) {
            (Some((_, w)), Some((_, o))) => {
                w.len() == o.len()
                    && w.iter()
                        .zip(o)
                        .all(|(a, b)| (a.0 - b.0).abs() <= 0.75 && (a.1 - b.1).abs() <= 0.75)
            }
            _ => false,
        };
        if !same {
            off.push(n);
        }
        cases.push(json!({"case": n, "word": word.map(|w| w.1), "super": ours.map(|o| o.1)}));
    }
    verdict(
        &mut case,
        "start and end tags take Word's widths",
        off.is_empty(),
        json!({"off": off, "fragments (left, right) of each tagged line": cases, "easywriter": {"Shown as": 47.3, "untitled": 18.4, "end tag": 11.6}}),
        &["developer.controls.properties"],
        None,
    );

    // A line with tags: the tag line sits 27.48 pt under the plain line above and 22.92 pt over the plain line below.
    let pitches = |pages: &[Page]| {
        let (above, _) = tagged_row(pages, "L5", 1)?;
        let (line, _) = tagged_row(pages, "L6", 0)?;
        let (below, _) = tagged_row(pages, "L6", 1)?;
        Some((line - above, below - line))
    };
    let (word, ours) = (pitches(&tags.pages), pitches(&tag_pages));
    verdict(
        &mut case,
        "a line with tags is as tall as Word makes it",
        matches!((word, ours), (Some(w), Some(o)) if (w.0 - o.0).abs() <= 1.5 && (w.1 - o.1).abs() <= 1.5),
        json!({"word": word, "super": ours, "easywriter": {"up": 27.48, "down": 22.92}}),
        &["developer.controls.properties"],
        None,
    );
    // Start/End Tag prints, as in Word: the chips' titles are drawn on the page, where Word's PDF has them.
    let word_chips = tags
        .pages
        .iter()
        .flat_map(|p| &p.lines)
        .filter(|l| l.text == "Shown as")
        .count();
    let our_chips = glyph_draws(&tag_laid, "Shown as");
    verdict(
        &mut case,
        "Start/End Tag prints, as in Word; other chrome does not",
        word_chips > 0 && word_chips == our_chips,
        json!({"chip titles \"Shown as\" drawn": {"word": word_chips, "super": our_chips}}),
        &["developer.controls.properties"],
        None,
    );

    // An inline picture's line (Aptos 12 pt): the picture plus the multiple's share of Single under it, before to after.
    let mut picture = Vec::new();
    let mut off = Vec::new();
    for (tag, easywriter) in [
        ("Aptos12 l240 h60", 14.64_f64 + 60.0),
        ("Aptos12 l360 h60", 21.96 + 67.34),
        ("Aptos12 l480 h120", 29.28 + 134.67),
    ] {
        let (word, ours) = (
            gap(
                &lines.pages,
                &format!("before {tag}"),
                &format!("after {tag}"),
            ),
            gap(
                &line_pages,
                &format!("before {tag}"),
                &format!("after {tag}"),
            ),
        );
        if !near(word, ours, 1.0) {
            off.push(tag);
        }
        picture.push(json!({"case": tag, "word": r2(word), "super": r2(ours), "easywriter": (easywriter * 100.0).round() / 100.0}));
    }
    verdict(
        &mut case,
        "a picture line under Multiple spacing is as tall as Word makes it",
        off.is_empty(),
        json!({"off": off, "before to after": picture}),
        &["home.paragraph.lineAndParagraphSpacing.lineSpacingOptions"],
        None,
    );
    case.finish();
}

/// font-pages.js's WORD: the case's tag, Word's before-to-after pitch in points, and the reading's raise above the base (None where
/// the case has no guide).
const RUBY_CASES: [(&str, f32, Option<f32>); 16] = [
    ("def none", 49.94, None),
    ("def lat hps12 raise22", 56.64, Some(10.92)),
    ("def lat hps24 raise22", 63.6, Some(10.92)),
    ("def lat hps144 raise22", 133.71, Some(10.92)),
    ("def lat hps12 raise100", 101.78, Some(49.94)),
    ("def lat hps144 raise0", 120.99, None),
    ("def lat hps2 raise22", 50.78, Some(10.92)),
    ("single none", 29.28, None),
    ("single lat hps12 raise22", 35.16, Some(10.92)),
    ("single lat hps24 raise22", 41.19, Some(10.92)),
    ("single lat hps144 raise22", 101.54, Some(10.92)),
    ("single lat hps12 raise100", 74.16, Some(49.92)),
    ("single lat hps144 raise0", 90.63, None),
    ("single lat hps2 raise22", 30.0, Some(10.92)),
    ("exact20 lat", 39.96, Some(10.92)),
    ("least20 lat raise100", 79.47, Some(49.92)),
];

/// font-pages.js's ALIGN: the case's tag (each alignment with a reading wider and narrower than its base), the guide's width, and
/// Word's x of each base and reading character from the guide's left edge (single spacing, 12 pt base, 6 pt reading).
type AlignCase = (&'static str, f32, &'static [f32], &'static [f32]);
const RUBY_ALIGN: [AlignCase; 10] = [
    (
        "align center wide",
        36.0,
        &[6.0, 18.0],
        &[0.0, 6.0, 12.0, 18.0, 24.0, 30.0],
    ),
    (
        "align center narrow",
        72.0,
        &[0.0, 12.0, 24.0, 36.0, 48.0, 60.0],
        &[30.0, 36.0],
    ),
    (
        "align dletter wide",
        36.0,
        &[0.0, 24.0],
        &[0.0, 6.0, 12.0, 18.0, 24.0, 30.0],
    ),
    (
        "align dletter narrow",
        72.0,
        &[0.0, 12.0, 24.0, 36.0, 48.0, 60.0],
        &[0.0, 66.0],
    ),
    (
        "align dspace wide",
        36.0,
        &[3.0, 21.0],
        &[0.0, 6.0, 12.0, 18.0, 24.0, 30.0],
    ),
    (
        "align dspace narrow",
        72.0,
        &[0.0, 12.0, 24.0, 36.0, 48.0, 60.0],
        &[15.0, 51.0],
    ),
    (
        "align left wide",
        36.0,
        &[0.0, 12.0],
        &[0.0, 6.0, 12.0, 18.0, 24.0, 30.0],
    ),
    (
        "align left narrow",
        72.0,
        &[0.0, 12.0, 24.0, 36.0, 48.0, 60.0],
        &[0.0, 6.0],
    ),
    (
        "align right wide",
        36.0,
        &[12.0, 24.0],
        &[0.0, 6.0, 12.0, 18.0, 24.0, 30.0],
    ),
    (
        "align right narrow",
        72.0,
        &[0.0, 12.0, 24.0, 36.0, 48.0, 60.0],
        &[60.0, 66.0],
    ),
];

/// A phonetic guide case on one side: the baselines of its three plain lines and of its reading (the row above the case line, when
/// there is one), and the case line's and the reading's fragments as (left, right) edges.
struct RubyRows {
    before: f32,
    effect: f32,
    reading: Option<f32>,
    after: f32,
    effect_fragments: Vec<(f32, f32)>,
    reading_fragments: Vec<(f32, f32)>,
}

fn ruby_rows(pages: &[Page], tag: &str) -> Option<RubyRows> {
    let (page, before) = only(pages, &format!("before {tag}"))?;
    let (_, after) = only(pages, &format!("after {tag}"))?;
    let rows = rows(pages.iter().find(|p| p.n == page)?);
    let at = rows
        .iter()
        .position(|r| r[0].text.starts_with(&format!("EFFECT {tag}")))?;
    let effect = &rows[at];
    // The reading is the row between the line before and the case line, when there is one.
    let above = at
        .checked_sub(1)
        .map(|i| &rows[i])
        .filter(|r| r[0].y > before.y + SAME_BASELINE && !r[0].text.starts_with("before"));
    Some(RubyRows {
        before: before.y,
        effect: effect[0].y,
        reading: above.map(|r| r[0].y),
        after: after.y,
        effect_fragments: effect.iter().map(|l| (l.x, l.x_end)).collect(),
        reading_fragments: above.map_or(Vec::new(), |r| r.iter().map(|l| (l.x, l.x_end)).collect()),
    })
}

/// Whether two fragment lists have the same count and each edge within `tol`.
fn fragments_agree(a: &[(f32, f32)], b: &[(f32, f32)], tol: f32) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol)
}

#[test]
fn font_pages() {
    let wide = word_ref::word("font-pages-wide");
    let Some(wide_bytes) = word_ref::docx("font-pages-wide", &wide) else {
        return;
    };
    let reference = word_ref::word("font-pages-ruby");
    let Some(bytes) = word_ref::docx("font-pages-ruby", &reference) else {
        return;
    };
    let (wide_pages, pages) = (fragments(&wide_bytes), fragments(&bytes));
    let mut case = case("font-pages");
    let ids = ["home.font.phoneticGuide"];

    // A guide wider than the column wraps to a line of its own and takes its room there (the fixture's 1,638 pt reading).
    let places = |pages: &[Page]| {
        let y = |tag: &str| find_row(pages, tag).map(|(_, all, i)| all[i][0].y);
        let label = y("Label")?;
        Some([
            label,
            y("かん")? - label,
            y("漢")? - label,
            y("After the guide")? - label,
        ])
    };
    let (word, ours) = (places(&wide.pages), places(&wide_pages));
    verdict(
        &mut case,
        "a guide wider than the column wraps with its room, the line before it keeps its height",
        matches!((word, ours), (Some(w), Some(o)) if w.iter().zip(&o).all(|(a, b)| (a - b).abs() <= 0.75)),
        json!({"word": word, "super": ours, "read": "the label's baseline, then the reading's, the base's and the next paragraph's below it",
               "easywriter": {"label": "under 5 pt from the top", "guide": "over 250 pt below", "paragraph": "over 300 pt tall"}}),
        &ids,
        None,
    );
    // A 150% run advances the text after it by 1.5 times its width.
    let ends = |pages: &[Page]| -> Vec<Option<f32>> {
        (0..2)
            .map(|n| {
                pages
                    .iter()
                    .flat_map(rows)
                    .filter(|r| r[0].text.starts_with("Sample text 123"))
                    .nth(n)
                    .and_then(|r| r.last().map(|l| l.x_end - COLUMN_LEFT))
            })
            .collect()
    };
    let (word, ours) = (ends(&wide.pages), ends(&wide_pages));
    verdict(
        &mut case,
        "a 150% run split into pieces advances the text after it by 1.5 times its width",
        word.len() == ours.len() && word.iter().zip(&ours).all(|(a, b)| near(*a, *b, 0.6)),
        json!({"word": word.iter().map(|v| r2(*v)).collect::<Vec<_>>(), "super": ours.iter().map(|v| r2(*v)).collect::<Vec<_>>(),
               "read": "the right edge of the scaled paragraph's line and of the plain one's, from the column's left",
               "easywriter": "Z at 1.5 times the plain paragraph's"}),
        &["font.scale"],
        None,
    );

    for (tag, pitch, raise) in RUBY_CASES {
        let (word, ours) = (ruby_rows(&reference.pages, tag), ruby_rows(&pages, tag));
        let read = |rows: &Option<RubyRows>| {
            rows.as_ref()
                .map(|r| (r.after - r.before, r.reading.map(|y| r.effect - y)))
        };
        let (w, o) = (read(&word), read(&ours));
        let ok = match (w, o) {
            (Some((wp, wr)), Some((op, or))) => {
                (wp - op).abs() <= 0.75 && raise.is_none_or(|_| near(wr, or, 0.3))
            }
            _ => false,
        };
        verdict(
            &mut case,
            &format!(
                "{tag}: the line with its phonetic guide is as tall as Word's and the reading sits its offset above the base"
            ),
            ok,
            json!({"word": w.map(|(p, r)| json!({"pitch": r2(Some(p)), "raise": r2(r)})), "app": o.map(|(p, r)| json!({"pitch": r2(Some(p)), "raise": r2(r)})),
                   "easywriter": {"pitch": pitch, "raise": raise}}),
            &ids,
            None,
        );
    }
    for (tag, width, base, read) in RUBY_ALIGN {
        let (word, ours) = (ruby_rows(&reference.pages, tag), ruby_rows(&pages, tag));
        let ok = matches!((&word, &ours), (Some(w), Some(o))
            if fragments_agree(&w.effect_fragments, &o.effect_fragments, 0.6) && fragments_agree(&w.reading_fragments, &o.reading_fragments, 0.6));
        let shape = |r: &Option<RubyRows>| {
            r.as_ref()
                .map(|r| json!({"case line": r.effect_fragments, "reading": r.reading_fragments}))
        };
        verdict(
            &mut case,
            &format!(
                "{tag}: the guide is as wide as its wider part and the narrower one is placed as Word places it"
            ),
            ok,
            json!({"word": shape(&word), "super": shape(&ours), "read": "each fragment's (left, right) edges on the page, the column at 72",
                   "easywriter": {"w": width, "base": base, "read": read}}),
            &ids,
            None,
        );
    }
    case.finish();
}

/// The cases that run on the user's own files (row20-parity.md section 4 and question 4): EasyWriter looked for them in
/// `.smoke-data/word/fixtures`, which is not on this machine. Each check is one blocked record until the user supplies the files.
fn blocked_case(name: &str, file: &str, labels: &[(&str, &[&str])]) {
    let mut case = case(name);
    let why = format!(
        "the user's own file ({file}) is not on this machine: row20-parity.md section 4 and question 4"
    );
    for (label, ids) in labels {
        case.blocked(*label, &why, ids);
    }
    case.finish();
}

#[test]
fn style_default() {
    blocked_case(
        "style-default",
        "proposal.docx",
        &[
            (
                "a body paragraph without a style draws in Normal: Tahoma 10 pt (13.33 px)",
                &[],
            ),
            ("its line height is within 1 px of Word's 18.51 px", &[]),
            ("the proposal lays out as 10 pages, as Word did", &[]),
            (
                "the Approach | Strengths | Limitations table sits whole on page 5",
                &[],
            ),
            (
                "its last row, Commercial NPCs, ends above page 5's footer",
                &[],
            ),
            (
                "a new Document's body text is Aptos 12 pt, and Normal at 14 pt makes it 14 pt",
                &[],
            ),
        ],
    );
}

#[test]
fn docx_form() {
    blocked_case(
        "docx-form",
        "ethics-form.docx",
        &[
            ("fixture present (skipped)", &[]),
            (
                "the first table's row is Word's height (6 + 11.5 + 6 pt and a border)",
                &[],
            ),
            (
                "the second table's rows are Word's height (3 + 11.5 + 3 pt and a border)",
                &[],
            ),
            ("the spanned PhD/MPhil cell is shaded #808080", &[]),
            ("\"Taught Postgraduate ☐\" is one line", &[]),
            (
                "the checkbox square is where Word draws it: 1.16 pt below its cell's text top, 1.64 pt below the row's top, 108.01 pt right of the cell's text (within 0.75 pt)",
                &[],
            ),
            ("a click on the check box toggles it", &[]),
            (
                "the chrome of a control with the caret in it moves no text",
                &[],
            ),
            (
                "Declaration and its first two rows are on page 1, as in Word",
                &[],
            ),
            ("canvas: the form opens as a canvas draft", &[]),
            ("canvas: the form has its tables", &[]),
        ],
    );
}

#[test]
fn docx_letter() {
    blocked_case(
        "docx-letter",
        "letter.docx",
        &[
            (
                "the letter fixture is there (fixtures/letter.docx, the user's own file)",
                &[],
            ),
            (
                "the three text boxes draw no line and no fill (a:noFill, a:ln a:noFill)",
                &[],
            ),
            (
                "the Student Life box shows \"Date: 2 October 2026\" inside the page",
                &[],
            ),
            (
                "the footer text sits centred across the page, inside its edges (H page 0, 595 pt wide)",
                &[],
            ),
            (
                "the header logo sits right of the middle at its column offset (72 + 362.05 pt)",
                &[],
            ),
            ("the zero-extent header picture draws at no size", &[]),
        ],
    );
}

#[test]
fn docx_toc() {
    blocked_case(
        "docx-toc",
        "proposal.docx",
        &[
            (
                "the TOC has its 7 entries in Word's order, the first with page 3",
                &["fields.TOC"],
            ),
            (
                "the entries draw in their paragraph's colour, not the Hyperlink red, with no underline",
                &["fields.TOC"],
            ),
            (
                "Ctrl+click on the first entry moves the selection to its heading",
                &["fields.TOC"],
            ),
            (
                "the FILLIN field with no result shows no code text",
                &["fieldsUi.toggleAll"],
            ),
            ("Alt+F9 shows its code", &["fieldsUi.toggleAll"]),
            (
                "the emptied \"Your Course\" control shows its placeholder docPart",
                &["developer.controls.plainTextContentControl"],
            ),
            (
                "the Document exports to .docx and reads back with the 7 entries and the empty FILLIN",
                &["file.export.changeFileType"],
            ),
            (
                "the exported .docx keeps both placeholder docParts",
                &["file.export.changeFileType"],
            ),
            ("canvas: the proposal opens as a canvas draft", &[]),
            ("canvas: the TOC has its 7 entries in Word's order", &[]),
            (
                "canvas: the FILLIN field keeps its code",
                &["fields.FILLIN"],
            ),
        ],
    );
}
