//! A document's line breaks and page starts do not depend on which fonts the process loaded before it was laid out. One
//! child process lays a document out in a new font database; another first loads a seeded shuffle of the installed families
//! by name and then lays it out. A decision outside ew-fonts that reads face ids or load order breaks this; the fonts
//! crate's own order tests cannot see one.
//!   cargo test -p ew-doc-layout --test it load_order::

use ew_doc::numbering::{AbstractNum, Level, Num};
use ew_doc::props::NumRef;
use ew_doc::section::NumFormat;
use ew_doc::{CharProps, Document, Paragraph, para_block};
use ew_fonts::FontDb;

use crate::fonts::{Breaks, MODE_VAR, OUT_VAR, child, lay_out};

const SEED: u64 = 2;

/// How many of the shuffled families the second child loads before its layout. A part, not all: with every family loaded, each
/// script's first choice is loaded too, and an answer that follows load order matches a new database's.
const LOADED_FIRST: usize = 96;

const DEVANAGARI: &str =
    "यह पाठ देवनागरी लिपि में लिखा गया है और इसकी पंक्तियाँ अक्षरों की चौड़ाई से टूटती हैं। ";
const THAI: &str = "ภาษาไทยไม่มีการเว้นวรรคระหว่างคำ ข้อความนี้ใช้ทดสอบการตัดบรรทัดของเอกสาร ";
const KANA: &str =
    "これはひらがなとカタカナでかいたためしのぶんしょうです。ぎょうのおわりをたしかめます。";
const HANGUL: &str = "이 문장은 한글로 쓴 시험 문장입니다. 줄이 어디에서 바뀌는지 확인합니다. ";
const EMOJI: &str = "Weather 😀 ✅ ☕ 🔒 🤖 ⚡ ⬜ 💩 and the report goes on ";
const HEBREW: &str = "זהו משפט בדיקה בעברית כדי לבדוק היכן השורות נשברות. ";

/// Families that change a fallback when loaded before it (docs/plans/engine/font-resolution.md, the first table), each named
/// by a last paragraph with text in that script.
const NAMED: [(&str, &str); 5] = [
    ("Mangal", DEVANAGARI),
    ("Tahoma", THAI),
    ("MS Gothic", KANA),
    ("Batang", HANGUL),
    ("Segoe UI Symbol", EMOJI),
];

fn arial() -> CharProps {
    CharProps {
        font: Some("Arial".into()),
        font_ea: Some("Arial".into()),
        font_cs: Some("Arial".into()),
        size: Some(11.0),
        ..CharProps::default()
    }
}

/// A one-level list numbered in `format`, as `Numbering::nums` id `id`.
fn add_list(doc: &mut Document, id: u32, format: NumFormat) {
    let numbering = doc.numbering_mut();
    numbering.abstracts.push(AbstractNum {
        id,
        levels: vec![Level {
            format,
            chr: arial(),
            ..Level::default()
        }],
        ..AbstractNum::default()
    });
    numbering.nums.push(Num {
        id,
        abstract_id: id,
        ..Num::default()
    });
}

fn document() -> Document {
    let mut doc = Document::new();
    add_list(&mut doc, 1, NumFormat::HindiConsonants);
    add_list(&mut doc, 2, NumFormat::ThaiLetters);
    let mut paras = Vec::new();
    for round in 0..3 {
        for text in [DEVANAGARI, THAI, KANA, HANGUL, EMOJI, HEBREW] {
            paras.push(Paragraph::with_text(
                &format!("Round {round}: {}", text.repeat(3)),
                arial(),
            ));
        }
        for (num, text) in [(1, DEVANAGARI), (2, THAI)] {
            for _ in 0..4 {
                let mut p = Paragraph::with_text(text, arial());
                p.props.numbering = Some(NumRef { num, level: 0 });
                paras.push(p);
            }
        }
    }
    for (family, text) in NAMED {
        let props = CharProps {
            font: Some(family.into()),
            font_ea: Some(family.into()),
            font_cs: Some(family.into()),
            ..arial()
        };
        paras.push(Paragraph::with_text(&text.repeat(2), props));
    }
    doc.body = paras.into_iter().map(para_block).collect();
    doc
}

/// The first `n` of `items` after a Fisher-Yates shuffle driven by SplitMix64 from `seed`.
fn shuffled(mut items: Vec<String>, seed: u64, n: usize) -> Vec<String> {
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    for i in (1..items.len()).rev() {
        let j = (next() % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
    items.truncate(n);
    items
}

#[test]
fn line_breaks_do_not_depend_on_fonts_loaded_first() {
    if let Some(mode) = std::env::var_os(MODE_VAR) {
        if mode == "shuffled" {
            let db = FontDb::global();
            for family in shuffled(db.families(), SEED, LOADED_FIRST) {
                db.face(&family, "Regular");
            }
        }
        let breaks = lay_out(&document());
        let out = std::env::var_os(OUT_VAR).expect("the output file");
        std::fs::write(out, serde_json::to_string(&breaks).expect("JSON")).expect("written");
        return;
    }
    let test = concat!(
        module_path!(),
        "::line_breaks_do_not_depend_on_fonts_loaded_first"
    );
    let new: Breaks = child(test, "new");
    let shuffled: Breaks = child(test, "shuffled");
    let differ: Vec<usize> = (0..new.lines.len())
        .filter(|&b| new.lines.get(b) != shuffled.lines.get(b))
        .collect();
    assert!(
        differ.is_empty(),
        "blocks whose lines break elsewhere: {differ:?}"
    );
    assert_eq!(
        new.pages, shuffled.pages,
        "every page starts at the same place"
    );
}
