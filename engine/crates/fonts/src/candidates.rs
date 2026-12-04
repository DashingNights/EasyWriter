//! The order a fallback tries families in for a query's characters, as data (docs/plans/engine/font-resolution.md, "Structure"
//! 2). It reads no font database: which of these families are installed, and which installed families come after them, is the
//! resolver's question (installed_fallback.rs). A new script, or a correction from Word, is an edit to this data and nothing
//! else, and a list changes only in a package of its own with a Word probe's log beside it.

use unicode_script::{Script, UnicodeScript};

use crate::script::{needs_layout_tables, script_fallbacks};

/// Families preferred for right-to-left scripts (Persian, Arabic, Urdu, Hebrew) when the
/// document's font lacks them: open fonts with full Persian coverage first (the Persian-only
/// letters پ چ ژ گ, the Persian digits), then the platforms' own.
/// Right-to-left script fonts (Hebrew, Arabic, Persian, Syriac…) in fallback order.
/// Windows prioritizes David/Miriam (Office) and Segoe UI (standard).
/// macOS prioritizes Helvetica, Geeza Pro (system), and SF fonts.
/// Linux uses Noto fonts.
#[cfg(windows)]
pub(crate) const RTL_FALLBACKS: &[&str] = &[
    "Vazirmatn",
    "Noto Naskh Arabic",
    "Noto Sans Arabic",
    "Noto Sans Arabic UI",
    "Sahel",
    "Shabnam",
    "Samim",
    "Noto Sans Hebrew",
    "David",
    "Miriam",
    "Segoe UI",
    "Tahoma",
    "Arial",
    "DejaVu Sans",
];

#[cfg(target_os = "macos")]
pub(crate) const RTL_FALLBACKS: &[&str] = &[
    "Helvetica",
    "Vazirmatn",
    "Noto Naskh Arabic",
    "Noto Sans Arabic",
    "Noto Sans Hebrew",
    "Geeza Pro",
    "SF Arabic",
    "Arial",
    "Tahoma",
    "DejaVu Sans",
];

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const RTL_FALLBACKS: &[&str] = &[
    "Noto Naskh Arabic",
    "Noto Sans Arabic",
    "Noto Sans Hebrew",
    "Vazirmatn",
    "Segoe UI",
    "Arial",
    "Tahoma",
    "DejaVu Sans",
];

/// Families tried (when installed) for characters the loaded fonts lack: CJK, symbols, emoji.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const SYSTEM_FALLBACKS: &[&str] = &[
    "Helvetica Neue",
    "Arial",
    "Segoe UI",
    "Noto Sans",
    "DejaVu Sans",
    "PingFang SC",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Apple SD Gothic Neo",
    "Heiti SC",
    "STHeiti",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Noto Sans CJK SC",
    "Noto Sans CJK JP",
    "Arial Unicode MS",
    "Apple Symbols",
    "Segoe UI Symbol",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "Noto Emoji",
    "Segoe UI Emoji",
    "Apple Color Emoji",
    "Noto Color Emoji",
];

/// Arabic-script marks and digits (bidi classes NSM / AN): they belong with the Arabic letters
/// around them when choosing a fallback font.
fn arabic_block(c: char) -> bool {
    matches!(u32::from(c), 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

/// Families preferred for Han ideographs when the run's own fonts lack them. Word drew font-pages-wide.docx's ruby base 漢,
/// whose run names no East Asian font, in DengXian (Word 16.0.20527), with MS Mincho, Meiryo and Batang among
/// Office's cloud fonts and Microsoft YaHei installed.
// ponytail: one sample (one character, inside a zh-CN ruby, with this machine's Office languages) stands for every Han run: a
// ja-JP run would get a Mincho or Gothic in Word, and this also overrides the craft-fonts Mincho-first rule (which only applies
// with CRAFT_FONTS_DIR, unset in Super). Upgrade: a fallback that picks the East Asian font by the run's language, after Word
// probes of a Han run outside ruby and of one with `lang eastAsia=ja-JP` (docs/plans/known-bugs.md).
pub(crate) const HAN_FALLBACKS: &[&str] = &["DengXian"];

/// The families a fallback for `chars` tries first, in order, whatever else is loaded: for right-to-left text the fonts made
/// for its script ([`RTL_FALLBACKS`]), for Han ideographs Word's ([`HAN_FALLBACKS`]), for anything else none.
pub(crate) fn preferred_families(chars: &[char]) -> &'static [&'static str] {
    if chars.iter().any(|c| crate::is_rtl(*c) || arabic_block(*c)) {
        RTL_FALLBACKS
    } else if chars.iter().any(|c| c.script() == Script::Han) {
        HAN_FALLBACKS
    } else {
        &[]
    }
}

/// The black circle Word draws in a text face when the run's font lacks it.
pub(crate) const CIRCLE: char = '\u{25CF}';

/// Word uses this text face for an uncovered black circle, before a UI sans.
pub(crate) const CIRCLE_FAMILY: &str = "Times New Roman";

/// The families a native fallback tries for one query, in the tiers of font-resolution.md "Structure" 2, as far as they are
/// data: the built-in faces (2.2), the user's families (2.3), [`SYSTEM_FALLBACKS`] (2.4), every other installed family (2.5)
/// and the app's script fonts (3) come from the installed set, in the resolver.
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        dead_code,
        reason = "the web falls back within its font scope (scope.rs); only the native resolver reads the order"
    )
)]
pub(crate) struct CandidateOrder {
    /// Tier 1, any face of them: the right-to-left or the Han list ([`preferred_families`]), and [`CIRCLE_FAMILY`] for
    /// [`CIRCLE`].
    pub(crate) head: Vec<&'static str>,
    /// The query holds a complex-script character ([`needs_layout_tables`]): tiers 2.1 to 2.5 run twice, first taking only
    /// faces with a GSUB table, then any face.
    pub(crate) complex: bool,
    /// Tier 2.1: the families of one character's script ([`script_fallbacks`], the colour emoji list for an emoji).
    pub(crate) script: &'static [&'static str],
    /// Then, for a complex script, the installed families whose name holds this script name, by name.
    pub(crate) script_name: Option<String>,
    /// Tiers 2.4 and 2.5 run. Not for a query with a control character or of whitespace only, which reads no installed family
    /// but those named before them: the guards of the system search this order replaced (`system_fallback` and
    /// `indexed_run_fallback`).
    pub(crate) search_installed: bool,
}

/// The order a native fallback tries families in for `chars` ([`CandidateOrder`]). Tier 2.1 reads one character's row: for a
/// query with a complex-script character the lowest such character's, else the lowest character's whose row is not empty
/// (an emoji's or a Hangul character's); its script names the families in the script name rule, as [`crate::fallback_rank`] does.
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        dead_code,
        reason = "the web falls back within its font scope (scope.rs); only the native resolver reads the order"
    )
)]
pub(crate) fn candidate_order(chars: &[char]) -> CandidateOrder {
    let mut sorted = chars.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let complex = sorted.iter().copied().find(|c| needs_layout_tables(*c));
    let row = complex.or_else(|| {
        sorted
            .iter()
            .copied()
            .find(|c| !script_fallbacks(*c).is_empty())
    });
    let mut head = preferred_families(&sorted).to_vec();
    if sorted.contains(&CIRCLE) {
        head.push(CIRCLE_FAMILY);
    }
    CandidateOrder {
        head,
        complex: complex.is_some(),
        script: row.map_or(&[], script_fallbacks),
        script_name: complex.map(|c| c.script().full_name().replace('_', " ")),
        search_installed: !sorted.iter().any(|c| c.is_control())
            && !sorted.iter().all(|c| c.is_whitespace()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_of_several_characters_reads_one_characters_row() {
        // The lowest complex-script character's row: Devanagari's U+0915 comes before Thai's U+0E01.
        let order = candidate_order(&['\u{E01}', 'a', '\u{915}']);
        assert!(order.complex);
        assert_eq!(order.script, script_fallbacks('\u{915}'));
        assert_eq!(order.script_name.as_deref(), Some("Devanagari"));
        // No complex character: the lowest one with a row, an emoji's.
        let order = candidate_order(&['\u{1F600}', 'a', '\u{2705}']);
        assert!(!order.complex);
        assert_eq!(order.script, script_fallbacks('\u{2705}'));
        assert_eq!(order.script_name, None);
        // Han with Hangul: the Hangul character's row, the lowest with one, after the Han list that heads it.
        let order = candidate_order(&['\u{AC00}', '\u{6F22}']);
        assert!(!order.complex);
        assert_eq!(order.script, script_fallbacks('\u{AC00}'));
        assert_eq!(order.script, ["Batang", "Malgun Gothic"]);
        assert_eq!(order.head, HAN_FALLBACKS);
    }

    #[test]
    fn the_head_holds_the_right_to_left_list_and_the_circles_face() {
        assert_eq!(candidate_order(&['\u{5D0}']).head, RTL_FALLBACKS);
        assert_eq!(candidate_order(&[CIRCLE]).head, [CIRCLE_FAMILY]);
        assert!(candidate_order(&['a']).head.is_empty());
    }

    #[test]
    fn control_characters_and_whitespace_alone_search_no_installed_family() {
        assert!(candidate_order(&['a']).search_installed);
        assert!(candidate_order(&['a', ' ']).search_installed);
        assert!(!candidate_order(&[' ']).search_installed);
        assert!(!candidate_order(&['\u{3000}']).search_installed);
        assert!(!candidate_order(&['a', '\u{1}']).search_installed);
    }
}
