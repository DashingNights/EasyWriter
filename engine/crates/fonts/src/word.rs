//! Word-processor font resolution: map a requested family + bold/italic to an available face,
//! with metric-compatible substitutes for common proprietary document fonts, and Word-style line
//! metrics (Windows ascent/descent, which is what Word uses for single line spacing).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use skrifa::raw::TableProvider;

use crate::{FaceRef, FontDb};

/// A requested font resolved to a face.
#[derive(Clone, Copy, Debug)]
pub struct Resolved {
    pub face: FaceRef,
    /// The face isn't bold but bold was asked for: embolden when drawing.
    pub synth_bold: bool,
    /// The face isn't italic but italic was asked for: slant when drawing.
    pub synth_italic: bool,
    /// The requested family wasn't available.
    pub substituted: bool,
}

/// Substitutes to try, in order, for a family that isn't installed. Open fonts that are
/// metric-compatible come first (Carlito ↔ Calibri, Caladea ↔ Cambria, Liberation ↔ Arial /
/// Times New Roman / Courier New), then common system fonts, then our bundled families.
fn substitutes(family: &str) -> &'static [&'static str] {
    substitutes_by_name(family).0
}

/// Does `family` have substitutes of its own, picked by its name (a metric-compatible clone such
/// as Liberation Serif for Times New Roman, or the same design under another name), rather than
/// the generic lists any unknown font gets?
pub fn has_named_substitutes(family: &str) -> bool {
    substitutes_by_name(charset_base_family(family)).1
}

/// [`substitutes`], and whether they were chosen for this family by name.
fn substitutes_by_name(family: &str) -> (&'static [&'static str], bool) {
    const SANS: &[&str] = &[
        "Carlito",
        "Helvetica Neue",
        "Arial",
        "Liberation Sans",
        "Noto Sans",
        "DejaVu Sans",
        "Source Sans 3",
    ];
    const SERIF: &[&str] = &[
        "Caladea",
        "Times New Roman",
        "Liberation Serif",
        "Georgia",
        "Noto Serif",
        "DejaVu Serif",
        "Source Serif 4",
    ];
    const MONO: &[&str] = &[
        "Courier New",
        "Liberation Mono",
        "Menlo",
        "Consolas",
        "DejaVu Sans Mono",
        "JetBrains Mono",
    ];
    const ARIAL: &[&str] = &[
        "Liberation Sans",
        "Helvetica",
        "Helvetica Neue",
        "Arimo",
        "Source Sans 3",
    ];
    const ARIAL_UNICODE: &[&str] = &[
        "Arial",
        "Liberation Sans",
        "Helvetica",
        "Helvetica Neue",
        "Arimo",
        "Source Sans 3",
    ];
    const TIMES: &[&str] = &["Liberation Serif", "Times", "Tinos", "Source Serif 4"];
    // Word's symbol fonts (Symbol, Wingdings…) are proprietary: their characters are drawn as their
    // Unicode equivalents (`ew_doc::symbol_fonts`) from these faces or any face that has them.
    const SYMBOL: &[&str] = &[
        "Apple Symbols",
        "Segoe UI Symbol",
        "DejaVu Sans",
        "Noto Sans Symbols",
        "Noto Sans Symbols 2",
        "Source Sans 3",
    ];
    // Persian / Arabic document fonts. Naskh (book) faces such as B Nazanin, B Lotus, B Zar and
    // Traditional Arabic, then the sans faces (B Yekan, B Titr, IRANSans) people use for
    // headings and screens. Open fonts with full Persian coverage first.
    const NASKH: &[&str] = &[
        "Noto Naskh Arabic",
        "XB Zar",
        "XB Niloofar",
        "Amiri",
        "Vazirmatn",
        "Noto Sans Arabic",
        "DejaVu Sans",
        "Source Serif 4",
    ];
    const ARABIC_SANS: &[&str] = &[
        "Vazirmatn",
        "Sahel",
        "Shabnam",
        "Samim",
        "Noto Sans Arabic",
        "Noto Naskh Arabic",
        "DejaVu Sans",
        "Source Sans 3",
    ];
    // Hebrew document fonts: platform-specific fonts first, then common open source fallbacks.
    // Windows: Microsoft Office fonts (David, Miriam) are common; Segoe UI is standard.
    // macOS: Helvetica has good Hebrew support; Geeza Pro is included by default.
    // Linux: Noto Sans Hebrew is the best option.
    #[cfg(windows)]
    const HEBREW: &[&str] = &[
        "Noto Sans Hebrew",
        "David",
        "Miriam",
        "Segoe UI",
        "Arial",
        "Tahoma",
        "DejaVu Sans",
        "Source Sans 3",
    ];
    #[cfg(target_os = "macos")]
    const HEBREW: &[&str] = &[
        "Helvetica",
        "Noto Sans Hebrew",
        "Arial",
        "Tahoma",
        "Geeza Pro",
        "DejaVu Sans",
        "Source Sans 3",
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    const HEBREW: &[&str] = &[
        "Noto Sans Hebrew",
        "Segoe UI",
        "Arial",
        "Tahoma",
        "DejaVu Sans",
        "Source Sans 3",
    ];
    // Thai document fonts (TH Sarabun New, Cordia New, the UPC families…): Thai faces, every one
    // with Thai letters; [`substitute`] prefers one with Latin letters and digits too, so a run
    // mixing Thai and Latin keeps one font at one size, as Word substitutes Cordia New for the
    // whole run (#1549). Windows' own Thai fonts first, then the Mac's, then the open Noto and Thai
    // Linux Working Group families. The Mac's Thonburi and Sathu carry Apple's `morx` tables
    // instead of OpenType ones; the shaper applies those, so their marks stack as they should.
    #[cfg(windows)]
    const THAI: &[&str] = &[
        "Cordia New",
        "Leelawadee UI",
        "Leelawadee",
        "Tahoma",
        "Noto Sans Thai",
        "Browallia New",
        "Angsana New",
    ];
    #[cfg(target_os = "macos")]
    const THAI: &[&str] = &[
        "Thonburi",
        "Ayuthaya",
        "Sathu",
        "Krungthep",
        "Noto Sans Thai",
        "Tahoma",
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    const THAI: &[&str] = &[
        "Noto Sans Thai",
        "Laksaman",
        "Garuda",
        "Waree",
        "Tlwg Typo",
        "Loma",
        "Umpush",
        "Noto Serif Thai",
    ];
    // Serif Thai document fonts (Angsana New, EucrosiaUPC, Norasi…) prefer a serif Thai face.
    #[cfg(windows)]
    const THAI_SERIF: &[&str] = &[
        "Angsana New",
        "AngsanaUPC",
        "Noto Serif Thai",
        "Cordia New",
        "Leelawadee UI",
        "Tahoma",
        "Noto Sans Thai",
    ];
    #[cfg(target_os = "macos")]
    const THAI_SERIF: &[&str] = &[
        "Sathu",
        "Noto Serif Thai",
        "Thonburi",
        "Ayuthaya",
        "Krungthep",
        "Noto Sans Thai",
        "Tahoma",
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    const THAI_SERIF: &[&str] = &[
        "Noto Serif Thai",
        "Norasi",
        "Kinnari",
        "Noto Sans Thai",
        "Laksaman",
        "Garuda",
        "Waree",
    ];
    // Khmer document fonts (Khmer OS …, Khmer Mool1…): a missing one is drawn in the system's
    // Khmer font, as Word does, not in whatever Khmer font the document happens to load: the Khmer
    // OS fonts are wider, so lines wrap and boxes overflow where Word's don't.
    #[cfg(windows)]
    const KHMER: &[&str] = &[
        "Leelawadee UI",
        "Khmer UI",
        "DaunPenh",
        "MoolBoran",
        "Noto Sans Khmer",
    ];
    #[cfg(target_os = "macos")]
    const KHMER: &[&str] = &["Khmer Sangam MN", "Khmer MN", "Noto Sans Khmer"];
    #[cfg(not(any(windows, target_os = "macos")))]
    const KHMER: &[&str] = &["Noto Sans Khmer", "Noto Serif Khmer"];
    // Palatino Linotype / Book Antiqua: macOS ships the same design as "Palatino"; open
    // look-alikes with matching metrics (TeX Gyre Pagella, URW P052 / Palladio) on Linux.
    const PALATINO: &[&str] = &[
        "Palatino Linotype",
        "Palatino",
        "Book Antiqua",
        "TeX Gyre Pagella",
        "P052",
        "URW Palladio L",
        "Palladio",
        "Caladea",
        "Times New Roman",
        "Liberation Serif",
        "Georgia",
        "Noto Serif",
        "DejaVu Serif",
        "Source Serif 4",
    ];
    // Segoe UI: Selawik has its widths (src/vendor/fonts/README.md), then the sans list.
    const SEGOE: &[&str] = &[
        "Selawik",
        "Carlito",
        "Helvetica Neue",
        "Arial",
        "Liberation Sans",
        "Noto Sans",
        "DejaVu Sans",
        "Source Sans 3",
    ];
    // Windows' Traditional and Simplified Chinese fonts: the open Noto fonts of the same script and look. Every ideograph and
    // full-width sign is one em in both, and the line comes from the named font ([`named_line`]). The HK fonts follow Hong
    // Kong's character list and cover Big5 and HKSCS, which Cantonese text needs; the SC fonts the simplified characters.
    const HK_SERIF: &[&str] = &["Noto Serif HK", "Noto Sans HK"];
    const HK_SANS: &[&str] = &["Noto Sans HK"];
    const SC_SERIF: &[&str] = &["Noto Serif SC"];
    const SC_SANS: &[&str] = &["Noto Sans SC"];
    let f = family.to_ascii_lowercase();
    match chinese_key(&f) {
        "pmingliu" | "mingliu" | "mingliu_hkscs" | "dfkai-sb" | "新細明體" | "細明體"
        | "細明體_hkscs" | "標楷體" => return (HK_SERIF, true),
        "microsoft jhenghei" | "微軟正黑體" => return (HK_SANS, true),
        "simsun" | "nsimsun" | "宋体" | "新宋体" => return (SC_SERIF, true),
        "dengxian" | "microsoft yahei" | "等线" | "微软雅黑" => return (SC_SANS, true),
        _ => {}
    }
    if is_thai_serif(&f) {
        return (THAI_SERIF, true);
    }
    if is_thai(&f) {
        return (THAI, true);
    }
    if is_hebrew(&f) {
        return (HEBREW, true);
    }
    if is_khmer(&f) {
        return (KHMER, true);
    }
    if is_persian_naskh(&f) {
        return (NASKH, true);
    }
    if is_persian_sans(&f) {
        return (ARABIC_SANS, true);
    }
    match f.as_str() {
        "palatino linotype" | "book antiqua" | "palatino" => (PALATINO, true),
        "arial" | "helvetica" | "arial nova" => (ARIAL, true),
        "arial unicode ms" => (ARIAL_UNICODE, true),
        "segoe ui" => (SEGOE, true),
        "times new roman" | "times" => (TIMES, true),
        "courier new" | "courier" | "consolas" | "lucida console" | "cascadia code"
        | "cascadia mono" => (MONO, true),
        "symbol" | "wingdings" | "wingdings 2" | "wingdings 3" | "segoe ui symbol" | "webdings" => {
            (SYMBOL, true)
        }
        // Serif faces with no open clone of their own: the generic serif list, as for any font.
        "cambria"
        | "cambria math"
        | "georgia"
        | "garamond"
        | "constantia"
        | "baskerville old face"
        | "century"
        | "century schoolbook"
        | "bookman old style"
        | "sitka text"
        | "sitka"
        | "aptos serif" => (SERIF, false),
        _ if f.contains("mono") || f.contains("code") => (MONO, false),
        _ if f.contains("serif") && !f.contains("sans") => (SERIF, false),
        _ => (SANS, false),
    }
}

/// The line Word gives a run in `family`, in em, when a stand-in draws it: (ascent, descent), both positive. Latin fonts carry
/// their hhea ascent plus line gap and descent (as [`line_metrics`] measures an installed face); East Asian fonts carry
/// their Windows ascent and descent, which doc-layout widens by 0.15 of their sum on each side as for any East Asian face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NamedLine {
    pub ascent: f64,
    pub descent: f64,
    pub east_asian: bool,
}

/// One row of [`named_line`]'s table: the font's names (lowercase, its own name table's Chinese names too), its ascent and
/// descent in its units, its units per em, and whether it is East Asian.
struct LineRow {
    names: &'static [&'static str],
    ascent: f64,
    descent: f64,
    upem: f64,
    east_asian: bool,
}

/// Measured from the installed fonts' own tables (Windows 11 with Office): four numbers a font, no font data.
/// Symbol and Wingdings are the values Word's PDFs give them (`/Ascent`, `/Descent`), in thousandths of an em.
const LINES: &[LineRow] = &[
    LineRow {
        names: &["symbol", "symbol (pcl6)"],
        ascent: 1005.0,
        descent: 216.0,
        upem: 1000.0,
        east_asian: false,
    },
    LineRow {
        names: &["wingdings"],
        ascent: 899.0,
        descent: 205.0,
        upem: 1000.0,
        east_asian: false,
    },
    LineRow {
        names: &["calibri", "calibri light"],
        ascent: 1988.0,
        descent: 512.0,
        upem: 2048.0,
        east_asian: false,
    },
    LineRow {
        names: &["cambria"],
        ascent: 1946.0,
        descent: 455.0,
        upem: 2048.0,
        east_asian: false,
    },
    LineRow {
        names: &["segoe ui"],
        ascent: 2210.0,
        descent: 514.0,
        upem: 2048.0,
        east_asian: false,
    },
    LineRow {
        names: &["aptos", "aptos display"],
        ascent: 1923.0,
        descent: 577.0,
        upem: 2048.0,
        east_asian: false,
    },
    LineRow {
        names: &[
            "pmingliu",
            "mingliu",
            "mingliu_hkscs",
            "dfkai-sb",
            "新細明體",
            "細明體",
            "細明體_hkscs",
            "標楷體",
        ],
        ascent: 820.0,
        descent: 204.0,
        upem: 1024.0,
        east_asian: true,
    },
    LineRow {
        names: &["microsoft jhenghei", "微軟正黑體"],
        ascent: 2203.0,
        descent: 521.0,
        upem: 2048.0,
        east_asian: true,
    },
    LineRow {
        names: &["microsoft yahei", "微软雅黑"],
        ascent: 2167.0,
        descent: 536.0,
        upem: 2048.0,
        east_asian: true,
    },
    LineRow {
        names: &["dengxian", "等线"],
        ascent: 1659.0,
        descent: 475.0,
        upem: 2048.0,
        east_asian: true,
    },
    LineRow {
        names: &["simsun", "nsimsun", "宋体", "新宋体"],
        ascent: 220.0,
        descent: 36.0,
        upem: 256.0,
        east_asian: true,
    },
];

/// `family` as [`named_line`] and the Chinese substitution rows match it: trimmed, lowercase, an `-ExtB` font (the
/// companion file for Extension B ideographs) as its base font.
fn chinese_key(family: &str) -> &str {
    let f = family.trim();
    let cut = f.len().saturating_sub("-extb".len());
    match (f.get(..cut), f.get(cut..)) {
        (Some(base), Some(tail)) if !base.is_empty() && tail.eq_ignore_ascii_case("-extb") => base,
        _ => f,
    }
}

/// The line Word gives a run in `family` (any case, English or the font's own Chinese name), from the installed font's
/// measurements: `None` for a font not in the table.
pub fn named_line(family: &str) -> Option<NamedLine> {
    let key = chinese_key(base_family(family)).to_lowercase();
    LINES
        .iter()
        .find(|row| row.names.contains(&key.as_str()))
        .map(|row| NamedLine {
            ascent: row.ascent / row.upem,
            descent: row.descent / row.upem,
            east_asian: row.east_asian,
        })
}

/// [`named_line`] when `resolved` stands in for `family`: the family isn't installed (`resolved` is a substitute), or, for
/// a symbol font, the installed face is one em tall, as Apple's Symbol is (hhea 0.701 / -0.299, no gap): Word for Mac spaces
/// such lines like Windows' Symbol, 1.222 em at 11 and 20 pt on synthetic documents (#2681). An installed font keeps its own
/// line.
pub fn stand_in_line(family: &str, resolved: &Resolved) -> Option<NamedLine> {
    let line = named_line(family)?;
    let symbol = matches!(
        base_family(family).trim().to_ascii_lowercase().as_str(),
        "symbol" | "wingdings"
    );
    (resolved.substituted || (symbol && one_em(line_metrics(&resolved.face), resolved.face.upem)))
        .then_some(line)
}

/// Is a line's (ascent, descent) one `upem` em tall?
fn one_em((ascent, descent): (f64, f64), upem: f64) -> bool {
    upem > 0.0 && ((ascent + descent) / upem - 1.0).abs() < 0.005
}

/// The font a Windows 3.1-era charset name stands for: `Times New Roman Cyr`, `Arial CE`,
/// `Courier New Baltic`, `Arial (Hebrew)`… are aliases Windows keeps (its FontSubstitutes) for
/// the font itself, and old Russian and Central European documents name them. Other names are
/// returned unchanged.
pub fn charset_base_family(family: &str) -> &str {
    const SUFFIXES: &[&str] = &[
        " cyr",
        " ce",
        " greek",
        " tur",
        " baltic",
        " (arabic)",
        " (hebrew)",
        " (vietnamese)",
    ];
    let lower = family.trim_end().to_ascii_lowercase();
    SUFFIXES
        .iter()
        .find(|s| lower.ends_with(*s) && lower.len() > s.len())
        .and_then(|s| family.trim_end().get(..lower.len() - s.len()))
        .map_or(family, str::trim_end)
}

/// Naskh-style Persian/Arabic document fonts (the "B …" family names come from the common
/// Persian font packs; matched by name only).
fn is_persian_naskh(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b nazanin",
        "b lotus",
        "b zar",
        "b mitra",
        "b badr",
        "b yagut",
        "b roya",
        "b compset",
        "b nazanin bold",
        "b lotus bold",
        "nazanin",
        "lotus",
        "zar",
        "mitra",
        "badr",
        "yagut",
        "roya",
        "ir nazanin",
        "ir lotus",
        "ir zar",
        "ir mitra",
        "ir badr",
        "irnazanin",
        "irlotus",
        "irzar",
        "irmitra",
        "irbadr",
        "traditional arabic",
        "simplified arabic",
        "arabic typesetting",
        "sakkal majalla",
        "adobe arabic",
        "andalus",
        "times new roman (arabic)",
    ];
    NAMES.contains(&f)
}

/// Sans Persian/Arabic fonts for headings and screens.
fn is_persian_sans(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b yekan",
        "b titr",
        "b homa",
        "b koodak",
        "b traffic",
        "b jadid",
        "b elham",
        "b kamran",
        "b davat",
        "b ferdosi",
        "yekan",
        "titr",
        "homa",
        "koodak",
        "traffic",
        "ir titr",
        "ir homa",
        "irtitr",
        "irhoma",
        "iransans",
        "iransansweb",
        "iran sans",
        "iranyekan",
        "iran yekan",
        "iranyekanweb",
        "dana",
        "estedad",
        "dubai",
        "aldhabi",
        "urdu typesetting",
        "arabic transparent",
    ];
    NAMES.contains(&f) || f.starts_with("iransans") || f.starts_with("iranyekan")
}

/// Thai document fonts: Word's Thai families (Cordia New, Angsana New, Browallia New, the UPC
/// families, Leelawadee), the Thai national fonts (TH Sarabun New and the other "TH …" fonts),
/// the Mac's, the Thai Linux Working Group's and Noto's. Matched by name only.
fn is_thai(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "cordia new",
        "cordiaupc",
        "angsana new",
        "angsanaupc",
        "browallia new",
        "browalliaupc",
        "leelawadee",
        "leelawadee ui",
        "leelawadee ui semilight",
        "th sarabun new",
        "th sarabunpsk",
        "th sarabun psk",
        "th sarabun",
        "thonburi",
        "ayuthaya",
        "sathu",
        "krungthep",
        "silom",
        "sukhumvit set",
        "norasi",
        "kinnari",
        "garuda",
        "laksaman",
        "loma",
        "purisa",
        "sawasdee",
        "umpush",
        "waree",
        "tlwg typo",
        "tlwg typist",
        "tlwg mono",
    ];
    NAMES.contains(&f) || f.ends_with("upc") || f.starts_with("th ") || f.contains("thai")
}

/// Serif Thai document fonts.
fn is_thai_serif(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "angsana new",
        "angsanaupc",
        "eucrosiaupc",
        "jasmineupc",
        "kodchiangupc",
        "dilleniaupc",
        "norasi",
        "kinnari",
    ];
    NAMES.contains(&f) || (f.contains("thai") && f.contains("serif"))
}

/// Is `family` a Thai document font ([`is_thai`])? A missing one is drawn in a Thai face for the
/// whole run, never in a Latin substitute (#1549).
pub fn is_thai_family(family: &str) -> bool {
    let f = family.to_ascii_lowercase();
    is_thai(&f) || is_thai_serif(&f)
}

/// Khmer document fonts: the Khmer OS family, Khmer Mool1 and the like, Windows' and the Mac's
/// own and Noto's. Matched by name only.
fn is_khmer(f: &str) -> bool {
    f.starts_with("khmer")
        || f.contains("khmer")
        || matches!(
            f,
            "daunpenh"
                | "moolboran"
                | "limon"
                | "battambang"
                | "bokor"
                | "content"
                | "dangrek"
                | "angkor"
        )
}

/// Hebrew document fonts.
fn is_hebrew(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "david",
        "miriam",
        "noto sans hebrew",
        "arial hebrew",
        "calibri hebrew",
    ];
    NAMES.contains(&f) || f.contains("hebrew")
}

/// The family [`resolve`] draws a missing `family` in (EasyWriter patch: a font that arrives lays
/// out again the text of a missing family only when this changes).
pub(crate) fn stand_in(db: &FontDb, family: &str) -> &'static str {
    substitute(db, base_family(family)).unwrap_or(crate::FALLBACK_FAMILY)
}

/// The fonts [`resolve`] tries for a missing `family`, in order: the first one loaded is its stand-in (EasyWriter patch: the
/// app supplies the first one it has, so the engine, not the app, decides the stand-in). For a Thai family the order is a
/// preference only: [`substitute`] also weighs which faces cover Thai and Latin letters.
pub fn stand_ins(family: &str) -> &'static [&'static str] {
    substitutes(base_family(family))
}

/// The family `family` is looked up as: printer-driver Symbol aliases as Symbol, a charset name as its font.
fn base_family(family: &str) -> &str {
    if family.trim().eq_ignore_ascii_case("Symbol (PCL6)") {
        "Symbol"
    } else {
        charset_base_family(family)
    }
}

/// The first installed substitute for a missing `family`. For a Thai font, the first with Latin
/// letters and digits as well as Thai ones (a Thai face without Latin would leave a mixed run in
/// two fonts, #1549), else the first with Thai letters, else the first installed.
fn substitute(db: &FontDb, family: &str) -> Option<&'static str> {
    let mut installed = substitutes(family)
        .iter()
        .copied()
        .filter(|s| db.has_family(s));
    if !is_thai_family(family) {
        return installed.next();
    }
    let installed: Vec<&'static str> = installed.collect();
    let covers = |name: &str, chars: &[char]| {
        let face = db.face(name, "Regular");
        face.named(name) && chars.iter().all(|c| face.covers(*c))
    };
    installed
        .iter()
        .copied()
        .find(|s| covers(s, &['\u{0E19}', 'A', 'z', '0', '9']))
        .or_else(|| installed.iter().copied().find(|s| covers(s, &['\u{0E19}'])))
        .or_else(|| installed.first().copied())
}

fn style_name(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    }
}

type Memo = (u64, HashMap<(String, bool, bool), Resolved>);

fn resolve_cache() -> &'static Mutex<Memo> {
    static CACHE: OnceLock<Mutex<Memo>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((0, HashMap::new())))
}

const FAMILY_CACHE_MAX: usize = 4096;
/// Family names longer than this (bytes) are resolved but never remembered.
const FAMILY_KEY_MAX: usize = 256;

/// Resolve `family` with bold/italic to a face (memoised until user fonts are added or removed,
/// [`FontDb::generation`]).
pub fn resolve(family: &str, bold: bool, italic: bool) -> Resolved {
    let cache = resolve_cache();
    let db = FontDb::global();
    // A memoised answer still makes the paragraph depend on the family (EasyWriter patch, track_families).
    crate::fontdb::note_used(family);
    // The family is in reach of this document's fallback (EasyWriter patch, fontdb/scope.rs).
    crate::fontdb::note_named(family);
    let generation = db.generation();
    let cacheable = family.len() <= FAMILY_KEY_MAX;
    let key = (
        if cacheable {
            family.to_string()
        } else {
            String::new()
        },
        bold,
        italic,
    );
    {
        let mut c = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if c.0 != generation {
            *c = (generation, HashMap::new());
        }
        if cacheable && let Some(r) = c.1.get(&key) {
            return *r;
        }
    }
    // Printer-driver Symbol aliases use the same encoding as Symbol.
    let base = base_family(family);
    let (fam, substituted) = if db.has_family(family) {
        (family.to_string(), false)
    } else if base != family && db.has_family(base) {
        // Windows maps the charset names to the font itself: not a substitution.
        (base.to_string(), false)
    } else {
        // Reported to the app, which may supply it (EasyWriter patch, [`FontDb::take_missing_families`]).
        let s = substitute(db, base).unwrap_or(crate::FALLBACK_FAMILY);
        db.note_missing(family, s);
        (s.to_string(), true)
    };
    let face = db.face(&fam, style_name(bold, italic));
    let r = Resolved {
        synth_bold: bold && face.weight < 600.0,
        synth_italic: italic && !face.italic,
        substituted,
        face: FaceRef::of(&face),
    };
    let mut c = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if cacheable && c.0 == generation {
        if c.1.len() >= FAMILY_CACHE_MAX {
            c.1.clear();
        }
        c.1.insert(key, r);
    }
    r
}

/// The face of `family` with bold and italic, when `family` is a built-in, user or installed family (never a document's own
/// font or a fetched one): for a font Word draws by its own rule where the document names none, as a Hindi list label's
/// Mangal. Unlike [`resolve`] it never makes `family` one the document asked for (the font scope's
/// names) nor reports it missing, so the Font Substitution dialog never lists it and the web's scope never grows by it. The
/// paragraph still lays out again when the family changes. The caller checks that the face has its characters.
pub fn installed_face(family: &str, bold: bool, italic: bool) -> Option<FaceRef> {
    crate::fontdb::note_used(family);
    let face = FontDb::global().face(family, style_name(bold, italic));
    (face.family.eq_ignore_ascii_case(family)
        && matches!(
            face.source,
            crate::Source::BuiltIn | crate::Source::User | crate::Source::Installed
        ))
    .then(|| FaceRef::of(&face))
}

/// Reports `family` to the app as missing when no face of it is loaded, as [`resolve`] does, without making it a family the
/// document asked for (EasyWriter patch): for a font a fallback rule may need once another missing font arrives, so the first
/// report names both and one round of fonts brings them.
pub fn want(family: &str) {
    let db = FontDb::global();
    let base = base_family(family);
    if !db.has_family(family) && !db.has_family(base) {
        db.note_missing(
            family,
            substitute(db, base).unwrap_or(crate::FALLBACK_FAMILY),
        );
    }
}

/// A line's (ascent, descent) from hhea values, both positive: the line gap goes above the ascent.
fn hhea_line(ascender: i16, descender: i16, line_gap: i16) -> (f64, f64) {
    (
        f64::from(ascender) + f64::from(line_gap.max(0)),
        f64::from(descender).abs(),
    )
}

/// Line metrics for a face in font units: (ascent, descent), both positive, the way word
/// processors measure single line spacing: the hhea values with the line gap above the ascent
/// (Word puts the first baseline that far below the line top), falling back to OS/2
/// usWinAscent/usWinDescent.
pub fn line_metrics(face: &crate::FontFace) -> (f64, f64) {
    static CACHE: OnceLock<Mutex<HashMap<u32, (f64, f64)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&face.id())
    {
        return *v;
    }
    let mut v = (face.ascent.max(1.0), face.descent.abs());
    if let Some(f) = face.skrifa() {
        // hhea ascender + descender + line gap (Word on macOS), the gap above the ascent; OS/2
        // win metrics only when the hhea values are missing, and never more than twice the em.
        let hhea = f.hhea().ok().map(|h| {
            hhea_line(
                h.ascender().to_i16(),
                h.descender().to_i16(),
                h.line_gap().to_i16(),
            )
        });
        let win = f
            .os2()
            .ok()
            .map(|o| (o.us_win_ascent() as f64, o.us_win_descent() as f64));
        let ok = |m: &(f64, f64)| m.0 > 0.0 && m.0 + m.1 <= face.upem * 2.0;
        if let Some(m) = hhea.filter(ok) {
            v = m;
        } else if let Some(m) = win.filter(ok) {
            v = m;
        }
    }
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(face.id(), v);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_gap_goes_above_the_ascent() {
        // Times New Roman (hhea 1825 / -443, gap 87), and a font with a large gap: Word puts the
        // first baseline the ascent plus the whole gap below the line top.
        assert_eq!(hhea_line(1825, -443, 87), (1912.0, 443.0));
        assert_eq!(hhea_line(1536, -512, 452), (1988.0, 512.0));
        // A negative gap adds nothing; the most negative descender doesn't overflow.
        assert_eq!(hhea_line(1000, -300, -50), (1000.0, 300.0));
        assert_eq!(hhea_line(1000, i16::MIN, 0), (1000.0, 32768.0));
    }

    #[test]
    fn family_cache_stays_bounded() {
        // Every name here is a loaded family in another case (a family name matches in any case), so the cache gets a key
        // for each and the process-wide missing list gets none. Missing names would fill that list to its cap
        // (`changes::MAX_MISSING`), and the tests that run after this one would find their own missing family dropped
        // (`want_reports_a_missing_family_without_naming_it`, `word_resolution_reports_a_missing_family`).
        const FAMILY: &str = "JetBrains Mono";
        // Bit k of `bits` upper-cases the k-th letter: the 13 letters give 8,192 names, more than the cache holds.
        for bits in 0..(FAMILY_CACHE_MAX + 50) {
            let mut letter = 0;
            let name: String = FAMILY
                .chars()
                .map(|c| {
                    if !c.is_ascii_alphabetic() {
                        return c;
                    }
                    letter += 1;
                    if (bits >> (letter - 1)) & 1 == 1 {
                        c.to_ascii_uppercase()
                    } else {
                        c.to_ascii_lowercase()
                    }
                })
                .collect();
            assert!(!resolve(&name, false, false).substituted, "{name}");
        }
        assert!(
            resolve_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .1
                .len()
                <= FAMILY_CACHE_MAX
        );
        let long = "L".repeat(10_000);
        let _ = resolve(&long, false, false);
        assert!(
            !resolve_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .1
                .keys()
                .any(|k| k.0.len() > 1000)
        );
    }

    #[test]
    fn unknown_family_substitutes() {
        let r = resolve("Definitely Not A Font 123", false, false);
        assert!(r.substituted);
        let b = resolve("Source Serif 4", true, false);
        assert!(!b.substituted);
        assert!(!b.synth_bold);
        let (a, d) = line_metrics(&b.face);
        assert!(a > 0.0 && d >= 0.0);
    }

    #[test]
    fn palatino_family_prefers_palatino_look_alikes_over_generic_serif() {
        for name in ["Palatino Linotype", "Book Antiqua", "palatino"] {
            let list = substitutes(name);
            let pos = |n: &str| list.iter().position(|x| *x == n);
            assert!(
                pos("Palatino").is_some()
                    && pos("TeX Gyre Pagella").is_some()
                    && pos("P052").is_some(),
                "{name}"
            );
            // All of them come before the generic serif fallbacks (Caladea, Times New Roman).
            assert!(
                pos("Palatino") < pos("Caladea")
                    && pos("TeX Gyre Pagella") < pos("Times New Roman"),
                "{name}"
            );
        }
        // Other serif families are unchanged.
        assert_eq!(substitutes("Georgia").first(), Some(&"Caladea"));
        // Charset aliases are the font itself, so they substitute like it.
        assert_eq!(
            charset_base_family("Times New Roman Cyr"),
            "Times New Roman"
        );
        assert_eq!(charset_base_family("Arial CYR"), "Arial");
        assert_eq!(charset_base_family("Courier New CE"), "Courier New");
        assert_eq!(charset_base_family("Arial (Hebrew)"), "Arial");
        assert_eq!(charset_base_family("Cyr"), "Cyr");
        assert_eq!(charset_base_family("Calibri"), "Calibri");
        assert_eq!(
            substitutes(charset_base_family("Times New Roman Cyr")),
            substitutes("Times New Roman")
        );
    }

    #[test]
    fn pcl6_symbol_has_symbols_line_metrics() {
        assert_eq!(named_line("Symbol (PCL6)"), named_line("Symbol"));
        assert_eq!(named_line("Arial"), None);
    }

    #[test]
    fn a_one_em_symbol_face_takes_windows_symbols_line() {
        // Apple's Symbol (2048 units): hhea 1436 / -612, no gap, one em; Windows' Symbol line is 1.221 em.
        assert!(one_em(hhea_line(1436, -612, 0), 2048.0));
        assert!(!one_em((1005.0, 216.0), 1000.0));
        assert!(!one_em((899.0, 211.0), 1000.0));
        assert!(!one_em((0.0, 0.0), 0.0));
        let arial = resolve("Arial", false, false);
        assert_eq!(stand_in_line("Arial", &arial), None);
        let symbol = resolve("Symbol", false, false);
        if symbol.substituted {
            assert_eq!(stand_in_line("Symbol", &symbol), named_line("Symbol"));
        }
    }

    #[test]
    fn pcl6_symbol_resolves_as_symbol() {
        let actual = resolve("Symbol (PCL6)", false, false);
        let db = FontDb::global();
        if db.has_family("Symbol (PCL6)") {
            assert_eq!(actual.face.id(), db.face("Symbol (PCL6)", "Regular").id());
            assert!(!actual.substituted);
            return;
        }
        let expected = resolve("Symbol", false, false);
        assert_eq!(actual.face.id(), expected.face.id());
        assert_eq!(actual.substituted, expected.substituted);
    }

    #[test]
    fn unicode_arial_is_proportional() {
        for name in ["Arial Unicode MS", "ARIAL UNICODE MS"] {
            let candidates = substitutes(name);
            assert_eq!(candidates.first(), Some(&"Arial"));
            assert_eq!(&candidates[1..], substitutes("Arial"));
        }
        assert_eq!(substitutes("Cascadia Code").first(), Some(&"Courier New"));
    }

    #[test]
    fn symbol_fonts_substitute_symbol_faces() {
        for f in [
            "Symbol",
            "Wingdings",
            "Wingdings 2",
            "Wingdings 3",
            "Webdings",
        ] {
            assert!(substitutes(f).contains(&"Noto Sans Symbols 2"), "{f}");
        }
    }

    #[test]
    fn resolves_weights_named_as_their_own_family() {
        // Word stores a Medium face as the family "Inter Medium" (#219).
        let r = resolve("Inter Medium", false, false);
        assert!(!r.substituted && !r.synth_bold && !r.synth_italic);
        assert_eq!(
            (r.face.family.as_str(), r.face.style.as_str()),
            ("Inter", "Medium")
        );
        // Bold and italic within it are drawn from the Medium face.
        let b = resolve("Inter Medium", true, true);
        assert_eq!(b.face.style, "Medium");
        assert!(!b.substituted && b.synth_bold && b.synth_italic);
    }

    #[test]
    fn want_reports_a_missing_family_without_naming_it() {
        let db = FontDb::global();
        want("EasyWriter Wanted Family");
        assert!(
            db.missing_families()
                .iter()
                .any(|m| m.family == "EasyWriter Wanted Family")
        );
        want("Source Sans 3");
        assert!(
            !db.missing_families()
                .iter()
                .any(|m| m.family == "Source Sans 3")
        );
    }

    /// A label's font looked up by name, installed or not, leaves the document's font scope and the missing families as they
    /// were: [`resolve`] would add it to both.
    #[test]
    fn installed_face_leaves_the_scope_and_the_missing_families_alone() {
        const SCOPE: u64 = 0x5eed_1abe;
        const NONE: &str = "EasyWriter No Such Label Font";
        crate::enter_font_scope(SCOPE);
        let before = crate::font_scope_names();
        for family in ["Source Sans 3", "Mangal", "Angsana New", NONE] {
            for (bold, italic) in [(false, false), (true, true)] {
                let _ = installed_face(family, bold, italic);
            }
        }
        let after = crate::font_scope_names();
        crate::drop_font_scope(SCOPE);
        assert_eq!(after, before);
        assert!(installed_face(NONE, false, false).is_none());
        assert!(
            !FontDb::global()
                .missing_families()
                .iter()
                .any(|m| m.family == NONE)
        );
        // A built-in family, asked in another case.
        assert_eq!(
            installed_face("source sans 3", false, false).map(|f| f.family.clone()),
            Some("Source Sans 3".to_string())
        );
    }

    #[test]
    fn synthesizes_missing_styles() {
        // JetBrains Mono ships only Regular here.
        let r = resolve("JetBrains Mono", true, true);
        assert!(r.synth_bold && r.synth_italic);
    }

    #[test]
    fn hebrew_fonts_substitute_hebrew_faces() {
        for f in [
            "David",
            "Miriam",
            "Arial Hebrew",
            "Calibri Hebrew",
            "Noto Sans Hebrew",
        ] {
            assert!(substitutes(f).contains(&"Noto Sans Hebrew"), "{f}");
            // David is a Windows font; only the Windows list offers it.
            if cfg!(target_os = "windows") {
                assert!(substitutes(f).contains(&"David") || f == "David", "{f}");
            }
        }
        // Generic names with "Hebrew" in them also get Hebrew substitutions
        assert!(substitutes("SomeFont Hebrew").contains(&"Noto Sans Hebrew"));
    }

    #[test]
    fn khmer_fonts_substitute_khmer_faces() {
        for f in [
            "Khmer OS Bokor",
            "Khmer OS Battambang",
            "Khmer Mool1",
            "Khmer OS Muol Light",
        ] {
            assert!(
                substitutes(f).iter().any(|s| s.contains("Khmer")),
                "{f}: {:?}",
                substitutes(f)
            );
        }
    }

    #[test]
    fn thai_fonts_substitute_thai_faces() {
        // Every Thai document family maps to a list of Thai faces, never to the Latin lists.
        for f in [
            "TH Sarabun New",
            "TH SarabunPSK",
            "Angsana New",
            "AngsanaUPC",
            "Cordia New",
            "CordiaUPC",
            "Browallia New",
            "BrowalliaUPC",
            "JasmineUPC",
            "KodchiangUPC",
            "LilyUPC",
            "DilleniaUPC",
            "EucrosiaUPC",
            "FreesiaUPC",
            "IrisUPC",
            "Leelawadee",
            "Leelawadee UI",
            "Noto Sans Thai",
            "TH Niramit AS",
        ] {
            assert!(is_thai_family(f), "{f}");
            let list = substitutes(f);
            assert!(list.iter().any(|s| s.contains("Thai")), "{f}: {list:?}");
            assert!(
                !list.contains(&"Carlito") && !list.contains(&"Caladea"),
                "{f}: {list:?}"
            );
        }
        // Serif Thai families prefer a serif Thai face; the sans families a sans one.
        let pos = |family: &str, name: &str| {
            substitutes(family)
                .iter()
                .position(|s| *s == name)
                .unwrap_or(usize::MAX)
        };
        assert!(pos("Angsana New", "Noto Serif Thai") < pos("Angsana New", "Noto Sans Thai"));
        assert!(pos("TH Sarabun New", "Noto Sans Thai") < pos("TH Sarabun New", "Noto Serif Thai"));
        // Latin and other script families are unchanged.
        assert!(
            !is_thai_family("Arial")
                && !is_thai_family("Tahoma")
                && !is_thai_family("Calibri")
                && !is_thai_family("David")
        );
        assert_eq!(substitutes("Calibri").first(), Some(&"Carlito"));
    }

    #[test]
    fn a_missing_thai_font_resolves_to_an_installed_thai_face() {
        // The issue's run (#1549): Thai letters and digits, Latin letters, digits and the baht
        // sign in one run of a Thai font that isn't installed.
        const RUN: &str = "[D] น้ำ ค่ำ ปั้น ฝั่ง ปู่ ๑๒๓๔๕๖๗๘๙๐ ฿1,250.50";
        let db = FontDb::global();
        for family in [
            "TH Sarabun New",
            "Angsana New",
            "Cordia New",
            "BrowalliaUPC",
        ] {
            if db.has_family(family) {
                continue;
            }
            let r = resolve(family, false, false);
            let face = r.face.get();
            if !face.covers('\u{0E19}') {
                eprintln!("skipped {family}: no Thai face from its substitute list is installed");
                continue;
            }
            assert!(r.substituted, "{family}");
            let thai: Vec<char> = RUN
                .chars()
                .filter(|c| ('\u{0E00}'..='\u{0E7F}').contains(c) && !face.covers(*c))
                .collect();
            assert!(thai.is_empty(), "{family} → {} lacks {thai:?}", face.family);
            // A listed Thai face with Latin letters and digits wins over one without them.
            let latin = |name: &str| {
                let f = db.face(name, "Regular");
                f.named(name) && f.covers('\u{0E19}') && f.covers('D') && f.covers('5')
            };
            if substitutes(family)
                .iter()
                .any(|s| db.has_family(s) && latin(s))
            {
                let missing: Vec<char> = RUN
                    .chars()
                    .filter(|c| !c.is_whitespace() && !face.covers(*c))
                    .collect();
                assert!(
                    missing.is_empty(),
                    "{family} → {} lacks {missing:?}",
                    face.family
                );
            }
        }
    }

    #[test]
    fn thonburi_stacks_thai_marks_through_its_apple_tables() {
        // Thonburi has `morx` but no GSUB: the shaper must still move a tone mark up over an upper
        // vowel (ปั่) instead of drawing it where it sits on a bare consonant (ป่).
        let db = FontDb::global();
        if !db.has_family("Thonburi") {
            eprintln!("skipped: Thonburi not installed");
            return;
        }
        let face = db.face("Thonburi", "Regular");
        let tone = |text: &str| {
            crate::shape(&face, text, &[], |c| c)
                .into_iter()
                .last()
                .map(|g| (g.gid, g.y_offset))
        };
        let (bare, stacked) = (tone("\u{0E1B}\u{0E48}"), tone("\u{0E1B}\u{0E31}\u{0E48}"));
        assert!(bare.is_some() && stacked.is_some());
        assert_ne!(bare, stacked, "the tone mark over ั is raised or swapped");
    }

    #[test]
    fn fonts_with_a_clone_have_named_substitutes() {
        for f in [
            "Times New Roman",
            "Times New Roman Cyr",
            "Arial",
            "Courier New",
            "Palatino Linotype",
            "Symbol",
        ] {
            assert!(has_named_substitutes(f), "{f}");
        }
        for f in ["No Such Brand Font", "Cambria", "Georgia", "Brand Serif"] {
            assert!(!has_named_substitutes(f), "{f}");
        }
    }

    #[test]
    fn a_substituted_font_takes_the_named_fonts_line() {
        // PMingLiU's Windows ascent and descent, 820 and 204 of 1,024 units, under each of its names.
        let pmingliu = NamedLine {
            ascent: 820.0 / 1024.0,
            descent: 204.0 / 1024.0,
            east_asian: true,
        };
        for name in [
            "PMingLiU",
            "新細明體",
            "PMingLiU-ExtB",
            "MingLiU_HKSCS-ExtB",
            "細明體_HKSCS",
        ] {
            assert_eq!(named_line(name), Some(pmingliu), "{name}");
        }
        let calibri = named_line("Calibri").expect("Calibri has a row");
        assert!(!calibri.east_asian);
        assert!(((calibri.ascent + calibri.descent) - 2500.0 / 2048.0).abs() < 1e-9);
        assert_eq!(named_line("Calibri Light"), Some(calibri));
        let mut substituted = resolve("Engine Fonts Zz Pmingliu Probe", false, false);
        assert!(substituted.substituted);
        assert_eq!(stand_in_line("PMingLiU", &substituted), Some(pmingliu));
        substituted.substituted = false;
        assert_eq!(
            stand_in_line("PMingLiU", &substituted),
            None,
            "an installed PMingLiU keeps its own line"
        );
    }

    #[test]
    fn chinese_and_segoe_fonts_list_their_open_stand_ins_first() {
        for (family, first) in [
            ("PMingLiU", "Noto Serif HK"),
            ("新細明體", "Noto Serif HK"),
            ("MingLiU_HKSCS-ExtB", "Noto Serif HK"),
            ("DFKai-SB", "Noto Serif HK"),
            ("Microsoft JhengHei", "Noto Sans HK"),
            ("微軟正黑體", "Noto Sans HK"),
            ("SimSun", "Noto Serif SC"),
            ("宋体", "Noto Serif SC"),
            ("DengXian", "Noto Sans SC"),
            ("等线", "Noto Sans SC"),
            ("Microsoft YaHei", "Noto Sans SC"),
            ("Segoe UI", "Selawik"),
        ] {
            assert_eq!(stand_ins(family).first(), Some(&first), "{family}");
            assert!(has_named_substitutes(family), "{family}");
        }
    }
}
