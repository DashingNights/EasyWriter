//! Word's own layout as the expected values: the lines
//! of Word's PDF of a probe document, committed as test/fixtures/word/ref/<name>.word.json by scripts/word-ref/make.ps1, and
//! Super's lines of the same document in the same shape. The tests here read the committed files and never need Word.
//!   cargo test -p ew-doc-layout --test it word_ref::

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ew_doc::Document;
use ew_doc_layout::para::ClKind;
use ew_doc_layout::{BlockIds, LayoutCache, LayoutOptions, ParaLayout, Placed, ViewMode, layout};
use ew_fonts::{FontDb, catalogue};
use serde::{Deserialize, Serialize};

use crate::pinned_fonts;

/// A reference's page and line, the same shape lines.py writes.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Page {
    /// The page's number, from 1.
    pub n: u32,
    /// The page's size, points.
    pub w: f32,
    pub h: f32,
    pub lines: Vec<Line>,
}

/// One line of text: its baseline from the page's top, its first glyph's left edge and its last glyph's right edge, points.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Line {
    pub y: f32,
    pub x: f32,
    pub x_end: f32,
    pub text: String,
}

/// Word's lines of a document: the Word version and build that drew them, the day, the document's sha256, and the families
/// Word drew its text in.
#[derive(Clone, Debug, Deserialize)]
pub struct WordRef {
    pub word: String,
    pub build: String,
    pub date: String,
    pub docx_sha256: String,
    /// Every family Word's PDF draws text in, as Windows and Office's cloud font folders name it (lines.py): the fonts the
    /// tests lay the document out with ([`pin_fonts`]).
    pub fonts: Vec<String>,
    pub pages: Vec<Page>,
}

/// test/fixtures/word/ref, where make.ps1 writes the references.
fn ref_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../test/fixtures/word/ref")
}

/// test/fixtures/word/ref/<name>.word.json.
///
/// # Panics
///
/// Naming the file when it is missing or not a reference (make it with scripts/word-ref/make.ps1).
pub fn word(name: &str) -> WordRef {
    let path = ref_dir().join(format!("{name}.word.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e} (make it with pwsh -NoProfile -File scripts/word-ref/make.ps1 {name})",
            path.display()
        )
    });
    serde_json::from_str(&text).unwrap_or_else(|e| {
        panic!(
            "{}: {e} (make it again with pwsh -NoProfile -File scripts/word-ref/make.ps1 {name})",
            path.display()
        )
    })
}

/// test/fixtures/word/ref/<name>.docx, else the local variant `.smoke-data/word/fixture/variants/<name>.docx` through
/// ew-smoke-data (None after its SKIP line); None too after [`has_fonts`]'s SKIP line.
///
/// # Panics
///
/// When the bytes' sha256 is not the reference's, the file cannot be read, or as [`has_fonts`] does.
pub fn docx(name: &str, reference: &WordRef) -> Option<Vec<u8>> {
    if !has_fonts(name, reference) {
        return None;
    }
    let committed = ref_dir().join(format!("{name}.docx"));
    let path = if committed.is_file() {
        committed
    } else {
        ew_smoke_data::file(&format!("word/fixture/variants/{name}.docx"))?
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let sha = catalogue::sha256_hex(&bytes);
    assert_eq!(
        sha,
        reference.docx_sha256,
        "{} is not the document Word {} (build {}) drew on {}: remake the reference with make.ps1 {name}",
        path.display(),
        reference.word,
        reference.build,
        reference.date
    );
    Some(bytes)
}

/// Whether this machine has every family Word drew the reference `name` in. When it lacks one, prints "SKIP word_ref <name>:
/// needs <families>" and gives false, before anything pins or reads the font database, so a test that lays the reference out
/// can skip and leave the next test's fonts as they were.
///
/// # Panics
///
/// When a family is missing and SUPER_REQUIRE_WORD_FONTS is 1 (the main PC's package check sets it), or as
/// [`reference_fonts`] does.
pub fn has_fonts(name: &str, reference: &WordRef) -> bool {
    static MISSING: OnceLock<Vec<String>> = OnceLock::new();
    let missing = MISSING.get_or_init(|| pinned_fonts::missing(&reference_fonts()));
    let needs: Vec<&str> = reference
        .fonts
        .iter()
        .filter(|f| missing.contains(f))
        .map(String::as_str)
        .collect();
    if needs.is_empty() {
        return true;
    }
    assert!(
        std::env::var("SUPER_REQUIRE_WORD_FONTS").as_deref() != Ok("1"),
        "Word drew {name} with {needs:?}, which this machine has neither installed nor in Office's cloud fonts \
         (%LOCALAPPDATA%\\Microsoft\\FontCache\\4\\CloudFonts\\<family>), and SUPER_REQUIRE_WORD_FONTS=1 asks for every \
         reference font: open a document that uses them in Word, so Office downloads them"
    );
    println!("SKIP word_ref {name}: needs {}", needs.join(", "));
    false
}

/// Every family Word drew a reference in, sorted: the committed references' and the local Word fixture's (parity_text's
/// `fixture`, when .smoke-data has it).
///
/// # Panics
///
/// When a reference cannot be read or has no `fonts` list (made before lines.py wrote one).
fn reference_fonts() -> Vec<String> {
    let dir = ref_dir();
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let mut families: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name();
        if let Some(name) = file.to_string_lossy().strip_suffix(".word.json") {
            families.extend(word(name).fonts);
        }
    }
    if let Some(path) = ew_smoke_data::file("word/fixture/all-features.word.json") {
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let fixture: WordRef = serde_json::from_str(&text).unwrap_or_else(|e| {
            panic!(
                "{}: {e} (make it again with pwsh -NoProfile -File scripts/word-ref/fixture.ps1)",
                path.display()
            )
        });
        families.extend(fixture.fonts);
    }
    families.sort();
    families.dedup();
    families
}

/// Pins the process's font database to the fonts Word drew its references with, once ([`pinned_fonts::pin`]): the system's
/// fonts and the cloud fonts a reference names ([`reference_fonts`]), but for those this machine lacks ([`has_fonts`]). All
/// the references' together, since the tests share one process and one font database: a test's fonts then do not depend on
/// which tests ran before it.
///
/// # Panics
///
/// As [`reference_fonts`] and [`pinned_fonts::pin`] do.
pub fn pin_fonts() {
    static PINNED: OnceLock<()> = OnceLock::new();
    PINNED.get_or_init(|| pinned_fonts::pin(&reference_fonts()));
}

/// Super's pages of `docx`: ew-docx's import, ew-doc-layout's layout in print layout with default options but for the
/// headings collapsed by default, which fold as in Word's PDF (`expanded` is an empty set, as fixture_pages.rs has it), the fonts
/// the references name ([`pin_fonts`]), and per page every line it draws (body, tables, headers, footers, notes, text boxes) in
/// placement order.
///
/// # Panics
///
/// When the import fails, or as [`pin_fonts`] does.
pub fn super_pages(docx: &[u8]) -> Vec<Page> {
    pin_fonts();
    let mut doc = ew_docx::read(docx).unwrap_or_else(|e| panic!("the import: {e}"));
    doc.ensure_nonempty();
    let opts = LayoutOptions {
        view: ViewMode::Print,
        expanded: Some(Default::default()),
        ..Default::default()
    };
    let laid = layout(&doc, &mut LayoutCache::default(), &opts);
    let mut pages = Vec::new();
    for (i, page) in laid.pages.iter().enumerate() {
        let mut lines = Vec::new();
        let size = (page.w, page.h);
        for it in page.header.iter().chain(&page.footer).chain(&page.items) {
            placed_lines(&doc, &page.ids, it, size, &mut lines);
        }
        pages.push(Page {
            n: u32::try_from(i + 1).expect("a page count fits in u32"),
            w: page.w,
            h: page.h,
            lines,
        });
    }
    pages
}

/// The lines `it` draws (a clipped group's members too), as fixture_pages.rs reads a body line's baseline and text, with the
/// left edge of its first glyph and the right edge of its last. A line drawn outside the page (`w`, `h`) is left out, as
/// Word's PDF leaves out text drawn there (fixture_pages' rule).
fn placed_lines(
    doc: &Document,
    ids: &BlockIds,
    it: &Placed,
    (w, h): (f32, f32),
    out: &mut Vec<Line>,
) {
    let (story, path, para, l0, l1, x, y) = match it {
        Placed::Clip { items, .. } => {
            for inner in items {
                placed_lines(doc, ids, inner, (w, h), out);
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
    for (i, line) in para.lines.get(l0..l1).unwrap_or(&[]).iter().enumerate() {
        let base = y + (line.baseline - first_top);
        let left = x + para.x_of(l0 + i, line.start).unwrap_or(0.0);
        if base > h || base < 0.0 || left > w {
            continue;
        }
        let label = para.label.as_ref().filter(|_| i == 0 && l0 == 0);
        let mut text = label.map(|l| l.text.clone()).unwrap_or_default();
        let mut at = line.start;
        for (k, shown, _) in para
            .shown
            .iter()
            .filter(|(k, ..)| (line.c0..line.c1).contains(k))
        {
            let c = &para.clusters[*k];
            text.push_str(p.text.get(at..c.start).unwrap_or(""));
            text.push_str(shown);
            at = c.end;
        }
        text.push_str(p.text.get(at..line.stop.max(at)).unwrap_or(""));
        let (first, last) = match (label, glyph_edges(para, l0 + i)) {
            (Some(l), Some((_, last))) => (l.x, last),
            (Some(l), None) => (l.x, l.x + l.width),
            (None, Some(edges)) => edges,
            (None, None) => continue,
        };
        out.push(Line {
            y: base,
            x: x + first,
            x_end: x + last,
            text,
        });
    }
}

/// The left edge of line `li`'s leftmost glyph and the right edge of its rightmost, from the column's left: text and objects,
/// not spaces, tabs or breaks, and the hyphen drawn at a hyphenated line's end. None for a line without one.
fn glyph_edges(para: &ParaLayout, li: usize) -> Option<(f32, f32)> {
    let line = para.lines.get(li)?;
    let mut edges: Option<(f32, f32)> = None;
    for k in line.c0..line.c1 {
        let ink = para
            .clusters
            .get(k)
            .is_some_and(|c| matches!(c.kind, ClKind::Text | ClKind::Object(_)));
        if let (true, Some(a), Some(b)) = (ink, line.cl_left(k), line.cl_right(k)) {
            edges = Some(edges.map_or((a, b), |(l, r)| (l.min(a), r.max(b))));
        }
    }
    let (left, right) = edges?;
    Some(match line.hyphen {
        Some((_, _, adv)) => {
            let at = line.hyphen_x(adv);
            (left.min(at), right.max(at + adv))
        }
        None => (left, right),
    })
}

/// The lines whose text starts with `tag`, with their page number, on either side.
pub fn tagged<'a>(pages: &'a [Page], tag: &str) -> Vec<(u32, &'a Line)> {
    let mut out = Vec::new();
    for page in pages {
        for line in &page.lines {
            if line.text.starts_with(tag) {
                out.push((page.n, line));
            }
        }
    }
    out
}

/// The one line whose text is `text` (spaces at its ends aside), with its page number.
fn only(pages: &[Page], text: &str) -> (u32, Line) {
    let found: Vec<(u32, &Line)> = tagged(pages, text)
        .into_iter()
        .filter(|(_, l)| l.text.trim() == text)
        .collect();
    match found.as_slice() {
        [(n, line)] => (*n, (*line).clone()),
        _ => panic!("{} lines read {text:?}: {found:?}", found.len()),
    }
}

/// Word's version and build, for a test's message.
fn drawn_by(reference: &WordRef) -> String {
    format!(
        "Word {} build {} on {}",
        reference.word, reference.build, reference.date
    )
}

/// Word's PDF places baselines to about 0.12 pt; border-widths.js compares within 0.3 pt.
const BORDER_TOLERANCE: f32 = 0.3;

/// The baseline gap from "before <case>" to "after <case>", all three of the case's lines on one page (measure.py's rule).
fn case_pitch(pages: &[Page], case: &str) -> f32 {
    let (pb, before) = only(pages, &format!("before {case}"));
    let (pe, _) = only(pages, &format!("EFFECT {case} X"));
    let (pa, after) = only(pages, &format!("after {case}"));
    assert!(
        pb == pe && pe == pa,
        "{case} is split over pages {pb}, {pe} and {pa}"
    );
    after.y - before.y
}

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

#[test]
fn border_widths_word_gives_the_cases_room() {
    let reference = word("border-widths");
    let plain = case_pitch(&reference.pages, "w none");
    let mut got = Vec::new();
    for (style, size, want) in BORDER_ROOM {
        let room = case_pitch(&reference.pages, &format!("w {style}-{size}")) - plain;
        got.push((format!("{style} {size}"), room, want));
    }
    for (style, size, space, want) in BORDER_SPACE {
        let room = case_pitch(&reference.pages, &format!("space {style}-{size}-{space}")) - plain;
        got.push((format!("{style} {size} space {space}"), room, want));
    }
    println!("{}", drawn_by(&reference));
    for (case, room, want) in &got {
        println!("{case:28} room {room:6.2}  border-widths.js {want:6.2}");
    }
    let off: Vec<_> = got
        .iter()
        .filter(|(_, room, want)| (room - want).abs() > BORDER_TOLERANCE)
        .collect();
    assert!(
        off.is_empty(),
        "{}: rooms off border-widths.js's by more than {BORDER_TOLERANCE} pt: {off:?}",
        drawn_by(&reference)
    );
}

#[test]
fn odd_even_word_leaves_pages_two_and_five_blank() {
    let reference = word("odd-even");
    let text: Vec<(u32, usize)> = reference
        .pages
        .iter()
        .map(|p| (p.n, p.lines.len()))
        .collect();
    println!("{}: lines per page {text:?}", drawn_by(&reference));
    let blank: Vec<u32> = text
        .iter()
        .filter(|(_, n)| *n == 0)
        .map(|(p, _)| *p)
        .collect();
    assert_eq!(
        (reference.pages.len(), blank),
        (6, vec![2, 5]),
        "{}: odd-even.js has six pages with 2 and 5 blank",
        drawn_by(&reference)
    );
}

/// nbhyphen.js's `WORD` (fidelity.md's native result): from the first line of "[chars.optionalHyphen: at a line end]" to
/// the first line of "[paragraph.suppressLineNumbers: off]", of "Numbered again" and to the last line of
/// "[paragraph.dontHyphenate", points.
const NBHYPHEN_GAPS: [f32; 3] = [381.05, 464.93, 533.48];

/// How close the gaps must be, points.
const NBHYPHEN_TOLERANCE: f32 = 0.05;

#[test]
fn nbhyphen_word_places_the_cases_lines() {
    let reference = word("nbhyphen");
    let page = |tag: &str| -> (u32, f32) {
        match tagged(&reference.pages, tag).as_slice() {
            [(n, line)] => (*n, line.y),
            found => panic!("{} lines start {tag:?}: {found:?}", found.len()),
        }
    };
    // Word's PDF draws a line's number on the line's baseline, three ems or less before its text, so it starts the line.
    let (p0, first) = page("[chars.optionalHyphen: at");
    let (p1, suppress_off) = page("1 [paragraph.suppressLineNumbers: off]");
    let (p2, numbered) = page("3 Numbered again");
    let (p3, _) = page("[paragraph.dontHyphenate");
    // "[paragraph.dontHyphenate: on]" is the document's last paragraph, so its last line is its page's last line.
    let last_page = &reference.pages[reference.pages.len() - 1];
    let last = last_page.lines.last().expect("the last page has text");
    let got = [suppress_off - first, numbered - first, last.y - first];
    println!(
        "{}: gaps {got:?}, nbhyphen.js {NBHYPHEN_GAPS:?}",
        drawn_by(&reference)
    );
    assert!(
        [p0, p1, p2, p3, last_page.n].iter().all(|&p| p == 1) && reference.pages.len() == 1,
        "every case on one page: {p0}, {p1}, {p2}, {p3}, {}",
        last_page.n
    );
    for (got, want) in got.iter().zip(NBHYPHEN_GAPS) {
        assert!(
            (got - want).abs() <= NBHYPHEN_TOLERANCE,
            "{}: gap {got} against nbhyphen.js's {want}",
            drawn_by(&reference)
        );
    }
}

/// Every line of every page reads left to right: `x` is not past `x_end`.
fn assert_left_to_right(pages: &[Page]) {
    for page in pages {
        for line in &page.lines {
            assert!(
                line.x <= line.x_end,
                "page {}: x {} is past x_end {} on {:?}",
                page.n,
                line.x,
                line.x_end,
                line.text
            );
        }
    }
}

#[test]
fn super_pages_reads_the_border_widths_lines_on_page_one() {
    let reference = word("border-widths");
    let Some(bytes) = docx("border-widths", &reference) else {
        return;
    };
    let pages = super_pages(&bytes);
    for tag in ["before w none", "EFFECT w none X", "after w none"] {
        let found = tagged(&pages, tag);
        assert!(
            found.iter().any(|(n, _)| *n == 1),
            "EasyWriter's page 1 has no line starting {tag:?}: {found:?}"
        );
        println!("EasyWriter: {found:?}");
    }
    assert_left_to_right(&pages);
}

/// odd-even.docx's page 1 has the header "HDRODD1 p" and the footer "FTRODD1 p" of section 1, each with a PAGE field: the
/// lines super_pages reads from the header and footer, which the body-only border-widths test does not reach.
#[test]
fn super_pages_reads_the_odd_even_header_and_footer_on_page_one() {
    let reference = word("odd-even");
    let Some(bytes) = docx("odd-even", &reference) else {
        return;
    };
    let pages = super_pages(&bytes);
    println!("EasyWriter: {:?}", pages.first().map(|p| &p.lines));
    for tag in ["HDRODD1 p1", "FTRODD1 p1"] {
        let found = tagged(&pages, tag);
        assert!(
            found.iter().any(|(n, _)| *n == 1),
            "EasyWriter's page 1 has no line starting {tag:?}: {found:?}"
        );
    }
    assert_left_to_right(&pages);
}

/// The parity tests lay out with the fonts Word drew their references with and no others: once pinned, the
/// font database has every family a reference names, and no family of Office's cloud fonts folder that none names and no
/// installed font has. Meiryo, which Office downloads to that folder, moved parity_text::font_pages 3.75 pt while every cloud
/// font was in the database.
#[test]
fn pinned_fonts_are_the_references_fonts() {
    pin_fonts();
    let named = reference_fonts();
    let lacked = pinned_fonts::missing(&named);
    let db = FontDb::global();
    let missing: Vec<&String> = named
        .iter()
        .filter(|f| !lacked.contains(f) && !db.has_family(f))
        .collect();
    assert!(
        missing.is_empty(),
        "named, on this machine, but not in the font database: {missing:?}"
    );
    let Some(cloud) = pinned_fonts::cloud_dir() else {
        return;
    };
    let installed = FontDb::with_font_dirs(pinned_fonts::system_dirs());
    let mut leaked = Vec::new();
    for entry in std::fs::read_dir(cloud).into_iter().flatten().flatten() {
        let family = entry.file_name().to_string_lossy().into_owned();
        if !named.contains(&family) && !installed.has_family(&family) && db.has_family(&family) {
            leaked.push(family);
        }
    }
    assert!(
        leaked.is_empty(),
        "cloud fonts no reference names are in the font database: {leaked:?}"
    );
}
