//! The catalogue's twins against the Word fonts they stand in for:
//! the advance widths of the characters both fonts have, letter-pair kerning, and the ligatures both have. Ignored:
//! it needs Windows with the originals installed, and prints and passes where an original is missing.
//!   cargo test -p ew-fonts --test it twins:: -- --ignored --nocapture

use std::path::Path;
use std::sync::Arc;

use ew_fonts::catalogue::{self, Entry, Style};
use ew_fonts::{FontDb, FontFace, feature_value, shape};

/// "Same width" allows a thousandth of an em: Caladea has 1,000 units to the em and Cambria 2,048.
const SAME: f64 = 0.001;

/// The ranges measured: Basic Latin, Latin-1, Latin Extended-A and B, Greek, Cyrillic, General Punctuation.
const RANGES: &[(u32, u32)] = &[
    (0x20, 0x7e),
    (0xa0, 0x24f),
    (0x370, 0x3ff),
    (0x400, 0x4ff),
    (0x2000, 0x206f),
];

/// For each original, at most how many letter pairs kern differently in Regular and Bold, as measured.
/// `None`: not asserted (Segoe UI kerns 3,406 pairs, Selawik none).
fn kerning_allowed(original: &str) -> Option<(usize, usize)> {
    match original {
        "Calibri" => Some((0, 11)),
        "Cambria" | "Arial" | "Times New Roman" | "Courier New" => Some((0, 0)),
        _ => None,
    }
}

/// The em advance of `text` shaped in `face`, with kerning on or off and the font's default ligatures.
fn advance(face: &FontFace, text: &str, kern: bool) -> f64 {
    let features = [feature_value(b"kern", u32::from(kern))];
    let units: i64 = shape(face, text, &features, |c| c)
        .iter()
        .map(|g| i64::from(g.x_advance))
        .sum();
    units as f64 / face.upem
}

fn twin_face(entry: &Entry) -> Arc<FontFace> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/vendor/fonts")
        .join(entry.path);
    let db = FontDb::with_font_dirs(vec![]);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(db.add_font(bytes) > 0, "{} parses", entry.path);
    db.face(entry.family, entry.style.name())
}

#[test]
#[ignore = "needs Windows with Calibri, Cambria, Arial, Times New Roman, Courier New and Segoe UI installed"]
fn twins_have_their_originals_widths_kerning_and_ligatures() {
    let system = FontDb::with_font_dirs(ew_fonts::system_font_dirs());
    system.load_system_fonts();
    let letters: Vec<char> = ('A'..='Z').chain('a'..='z').collect();
    for entry in catalogue::entries()
        .iter()
        .filter(|e| !e.twin_of.is_empty())
    {
        let twin = twin_face(entry);
        for original in &entry.twin_of {
            let style = entry.style.name();
            let face = system.face(original, style);
            if !face.family.eq_ignore_ascii_case(original) || face.style != style {
                println!(
                    "{original} {style} is not installed: {} not checked",
                    entry.path
                );
                continue;
            }
            let mut shared = 0;
            let mut differ: Vec<char> = Vec::new();
            for &(from, to) in RANGES {
                for c in (from..=to).filter_map(char::from_u32) {
                    if !face.covers(c) || !twin.covers(c) {
                        continue;
                    }
                    shared += 1;
                    let s = c.to_string();
                    if (advance(&face, &s, false) - advance(&twin, &s, false)).abs() > SAME {
                        differ.push(c);
                    }
                }
            }
            let kerning = kerning_allowed(original);
            println!(
                "{} {style} against {original}: {} of {shared} shared characters differ {differ:?}",
                entry.family,
                differ.len()
            );
            // Decision 1 measured the upright styles. Every character of Basic Latin and Latin-1 has the original's width
            // there; the others are reported (combining marks, rare signs, and Caladea Bold Italic's `$` and `` ` ``).
            let upright = matches!(entry.style, Style::Regular | Style::Bold);
            let latin: Vec<&char> = differ.iter().filter(|c| u32::from(**c) <= 0xff).collect();
            assert!(
                !upright || latin.is_empty(),
                "{} {style}: Latin-1 differs from {original}: {latin:?}",
                entry.family
            );
            let mut kern_differ = Vec::new();
            for a in &letters {
                for b in &letters {
                    let pair = format!("{a}{b}");
                    let kern = |f: &FontFace| advance(f, &pair, true) - advance(f, &pair, false);
                    let (k_original, k_twin) = (kern(&face), kern(&twin));
                    if (k_original - k_twin).abs() > SAME {
                        kern_differ.push(format!("{pair} {k_twin:.4}/{k_original:.4}"));
                    }
                }
            }
            println!(
                "  {} letter pairs kern differently {:?}",
                kern_differ.len(),
                &kern_differ[..kern_differ.len().min(12)]
            );
            match (entry.style, kerning) {
                (Style::Regular, Some((n, _))) | (Style::Bold, Some((_, n))) => assert!(
                    kern_differ.len() <= n,
                    "{} {style} kerns {} letter pairs unlike {original}",
                    entry.family,
                    kern_differ.len()
                ),
                _ => {}
            }
            // Ligatures both fonts make: the same advance.
            for lig in ["fi", "fl", "ff", "ffi", "ffl", "fj", "ft", "tt", "Th"] {
                let ligates = |f: &FontFace| shape(f, lig, &[], |c| c).len() < lig.chars().count();
                if ligates(&face) && ligates(&twin) {
                    let (a, b) = (advance(&face, lig, false), advance(&twin, lig, false));
                    assert!(
                        (a - b).abs() <= SAME,
                        "{} {style} {lig}: {b} against {original}'s {a}",
                        entry.family
                    );
                }
            }
        }
    }
}
