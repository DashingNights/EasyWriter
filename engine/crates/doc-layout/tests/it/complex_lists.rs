//! A list label of a Hindi or Thai number format takes Word's font for it (Mangal, Angsana New), and Hangul
//! falls back to Batang, as Word's lines show. The probe (scripts/word-ref/probes/complex-lists.py) holds Devanagari, Thai and
//! Hangul body text in Arial runs, then Hindi, Thai and Korean lists in Arial; Word's side is its PDF, drawn by a new Word process
//! (test/fixtures/word/ref/complex-lists.word.json). The lines test compares baselines and the pitch from line to line, not
//! fonts: Word's font for a Hindi label's letter depends on what its process drew before, and the line's height does not.
//!   cargo test -p ew-doc-layout --test it complex_lists::

use std::sync::Arc;

use ew_doc::Document;
use ew_doc::section::NumFormat;
use ew_doc_layout::{LayoutCache, LayoutOptions, Placed, ViewMode, layout};
use ew_fonts::FontDb;

use crate::word_ref::{self, Line, Page};

/// The probe and its reference.
const NAME: &str = "complex-lists";

/// The tag each of the probe's paragraphs starts with, in order: complex-lists.py's `BODY`, then its `LISTS` items.
const TAGS: [&str; 22] = [
    "[latin]",
    "[deva 1]",
    "[deva 2]",
    "[thai 1]",
    "[thai 2]",
    "[hang 1]",
    "[hang 2]",
    "[hindi letters 1]",
    "[hindi letters 2]",
    "[hindi letters 3]",
    "[hindi numbers 1]",
    "[hindi numbers 2]",
    "[hindi numbers 3]",
    "[thai letters 1]",
    "[thai letters 2]",
    "[thai letters 3]",
    "[thai numbers 1]",
    "[thai numbers 2]",
    "[thai numbers 3]",
    "[korean 1]",
    "[korean 2]",
    "[korean 3]",
];

/// Word's PDF places a baseline to about 0.12 pt: its pitches between lines of one font differ by up to 0.15 pt in this
/// reference (15.96 to 16.11 for the Hindi labels), so a pitch takes 0.2 pt.
const PITCH_TOLERANCE: f32 = 0.2;

/// A baseline carries the pitches above it, and the reference's first is the top margin plus an Arial line: 0.5 pt.
const BASELINE_TOLERANCE: f32 = 0.5;

/// The one line of `pages` holding `tag` (a list item's line starts with its label, so the tag is not at its start).
fn line<'a>(pages: &'a [Page], tag: &str) -> &'a Line {
    let found: Vec<(u32, &Line)> = pages
        .iter()
        .flat_map(|p| p.lines.iter().map(move |l| (p.n, l)))
        .filter(|(_, l)| l.text.contains(tag))
        .collect();
    match found.as_slice() {
        [(1, line)] => line,
        _ => panic!("one line on page 1 holds {tag:?}: {found:?}"),
    }
}

#[test]
fn complex_script_lines_sit_where_word_puts_them() {
    let reference = word_ref::word(NAME);
    let Some(bytes) = word_ref::docx(NAME, &reference) else {
        return;
    };
    let ours = word_ref::super_pages(&bytes);
    println!(
        "Word {} build {} on {}",
        reference.word, reference.build, reference.date
    );
    let mut off = Vec::new();
    let mut before: Option<(f32, f32)> = None;
    for tag in TAGS {
        let (word, super_) = (line(&reference.pages, tag).y, line(&ours, tag).y);
        let (wp, sp) = before.map_or((0.0, 0.0), |(w, s)| (word - w, super_ - s));
        println!(
            "{tag:20} baseline Word {word:7.2} EasyWriter {super_:7.2}   pitch Word {wp:6.2} EasyWriter {sp:6.2}"
        );
        if (word - super_).abs() > BASELINE_TOLERANCE {
            off.push(format!(
                "{tag} baseline: Word {word:.2}, EasyWriter {super_:.2}"
            ));
        }
        if before.is_some() && (wp - sp).abs() > PITCH_TOLERANCE {
            off.push(format!("{tag} pitch: Word {wp:.2}, EasyWriter {sp:.2}"));
        }
        before = Some((word, super_));
    }
    assert!(
        off.is_empty(),
        "lines off Word's by more than {BASELINE_TOLERANCE} pt (baseline) or {PITCH_TOLERANCE} pt (pitch): {off:#?}"
    );
}

/// Each list paragraph's label text and the family of each of its runs, in order, after `edit` changed the document.
fn label_fonts(docx: &[u8], edit: impl FnOnce(&mut Document)) -> Vec<(String, Vec<String>)> {
    word_ref::pin_fonts();
    let mut doc = ew_docx::read(docx).unwrap_or_else(|e| panic!("the import: {e}"));
    doc.ensure_nonempty();
    edit(&mut doc);
    let opts = LayoutOptions {
        view: ViewMode::Print,
        ..Default::default()
    };
    let laid = layout(&doc, &mut LayoutCache::default(), &opts);
    let mut out = Vec::new();
    for page in &laid.pages {
        for it in &page.items {
            let Placed::Lines {
                story,
                path,
                para,
                l0: 0,
                ..
            } = it
            else {
                continue;
            };
            let (Some(label), Some(p)) = (
                &para.label,
                page.ids
                    .doc_path(*story, path)
                    .and_then(|path| doc.para(*story, &path)),
            ) else {
                continue;
            };
            let families = label
                .runs
                .iter()
                .map(|r| para.styles[r.style as usize].face.get().family.clone())
                .collect();
            out.push((format!("{} {}", label.text, p.text), families));
        }
    }
    out
}

/// A Hindi number format's label draws in Mangal and a Thai one's in Angsana New where the family is installed, letters and
/// period: Word draws a Thai label so, and a Hindi label's period in Mangal every time (its letter in Nirmala UI or Mangal, by
/// what its process drew before; font-resolution.md, "What Word does"). A Korean label's letter falls back to Batang and its
/// period stays in the run's Arial, as Word draws it.
#[test]
fn hindi_and_thai_labels_draw_in_words_label_fonts() {
    let reference = word_ref::word(NAME);
    let Some(bytes) = word_ref::docx(NAME, &reference) else {
        return;
    };
    let labels = label_fonts(&bytes, |_| {});
    let db = FontDb::global();
    for (tag, want) in [
        ("[hindi letters", &["Mangal"][..]),
        ("[hindi numbers", &["Mangal"]),
        ("[thai letters", &["Angsana New"]),
        ("[thai numbers", &["Angsana New"]),
        ("[korean", &["Batang", "Arial"]),
    ] {
        if !want.iter().all(|f| db.has_family(f)) {
            eprintln!("skipped {tag}: {want:?} not all installed");
            continue;
        }
        let found: Vec<&(String, Vec<String>)> = labels
            .iter()
            .filter(|(text, _)| text.contains(tag))
            .collect();
        println!("{found:?}");
        assert_eq!(found.len(), 3, "{tag}: {labels:?}");
        for (text, families) in found {
            assert_eq!(families, want, "{text}");
        }
    }
}

/// A label whose level names its own complex-script font, installed and drawing every character of the label, keeps that font:
/// the label rule fills only what the run's own font lacks, as `chinese_fallback` does, and Word was probed with Arial runs only.
/// The probe's levels are given the body fonts Word drew (Nirmala UI, Leelawadee UI) as `w:cs`.
#[test]
fn a_label_keeps_its_own_complex_script_font() {
    let reference = word_ref::word(NAME);
    let Some(bytes) = word_ref::docx(NAME, &reference) else {
        return;
    };
    let own = |format: NumFormat| match format {
        NumFormat::HindiConsonants | NumFormat::HindiNumbers => Some("Nirmala UI"),
        NumFormat::ThaiLetters | NumFormat::ThaiNumbers => Some("Leelawadee UI"),
        _ => None,
    };
    let labels = label_fonts(&bytes, |doc| {
        let numbering = Arc::make_mut(&mut doc.numbering);
        for level in numbering
            .abstracts
            .iter_mut()
            .flat_map(|a| a.levels.iter_mut())
        {
            if let Some(family) = own(level.format) {
                level.chr.font_cs = Some(family.into());
            }
        }
    });
    let db = FontDb::global();
    for (tag, want) in [
        ("[hindi letters", "Nirmala UI"),
        ("[hindi numbers", "Nirmala UI"),
        ("[thai letters", "Leelawadee UI"),
        ("[thai numbers", "Leelawadee UI"),
    ] {
        if !db.has_family(want) {
            eprintln!("skipped {tag}: {want} is not installed");
            continue;
        }
        let found: Vec<&(String, Vec<String>)> = labels
            .iter()
            .filter(|(text, _)| text.contains(tag))
            .collect();
        println!("{found:?}");
        assert_eq!(found.len(), 3, "{tag}: {labels:?}");
        for (text, families) in found {
            assert_eq!(families, &[want], "{text}");
        }
    }
}
