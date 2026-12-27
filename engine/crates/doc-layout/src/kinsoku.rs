//! Asian typography line-breaking rules (the paragraph's `kinsoku` and `word_wrap` flags), applied
//! on top of the Unicode line-break opportunities (UAX #14).
//!
//! - Kinsoku on (the default): no line starts with closing East Asian punctuation (、。，）」…)
//!   and none ends with opening punctuation (（「【…). UAX #14 already forbids most of these
//!   breaks; the lists make sure of it for the standard Japanese/Chinese sets. A document whose
//!   level ([`Kinsoku`]) is not `Unicode` decides every break between two East Asian characters
//!   by its two lists alone.
//! - Kinsoku off: a line may break between any two East Asian characters, punctuation included.
//! - Word wrap off: Latin words may break at any character.
//! - Automatic spacing (`autoSpaceDE`, `autoSpaceDN`): which neighbouring characters get room
//!   between Asian text and Latin text or digits ([`auto_space`]).
//!
//! Only East Asian characters are in the lists, and the extra breaks need letters on both sides,
//! so text with no East Asian characters breaks exactly as before unless word wrap is off.

use ew_doc::Kinsoku;
pub use ew_fonts::is_east_asian;
use unicode_segmentation::UnicodeSegmentation;

/// East Asian characters a line may not start with: closing brackets and quotes, the
/// ideographic comma and full stop, fullwidth and halfwidth punctuation, the middle dot,
/// iteration and sound marks.
const NO_START: &str = "、。，．・：；？！゛゜ヽヾゝゞ々〻〉》」』】〕〗〙〛〞〟）］｝｠｡｣､･ﾞﾟ％￠";

/// East Asian characters a line may not end with: opening brackets and quotes, currency signs.
const NO_END: &str = "〈《「『【〔〖〘〚〝（［｛｟｢＄￡￥";

/// Whether `c` is one of the characters a strict level adds to the no-start list: UAX #14's class CJ (Unicode 15.0 in
/// unicode-linebreak 0.1.5), the small kana and the prolonged sound marks, which UAX #14 keeps off a line's start under strict
/// breaking.
fn strict_start(c: char) -> bool {
    unicode_linebreak::break_property(c as u32)
        == unicode_linebreak::BreakClass::ConditionalJapaneseStarter
}

/// The byte offsets of `text` at which a line may start, under the document's line break `level` and the paragraph's `kinsoku` and
/// `word_wrap` settings: the Unicode opportunities as Word takes them, put right by [`apply`]. Sorted, with no duplicates; the end of
/// the text may be among them.
pub fn break_places(text: &str, level: &Kinsoku, kinsoku: bool, word_wrap: bool) -> Vec<usize> {
    let mut found = Vec::new();
    for (i, o) in unicode_linebreak::linebreaks(text) {
        // Word keeps "and/or" and web addresses whole: no break right after a slash (a word
        // too long for the line still breaks anywhere).
        let after_slash = text.get(..i).is_some_and(|t| t.ends_with('/'))
            && text
                .get(i..)
                .and_then(|t| t.chars().next())
                .is_some_and(char::is_alphanumeric);
        if (o == unicode_linebreak::BreakOpportunity::Allowed || i < text.len()) && !after_slash {
            found.push(i);
        }
    }
    // UAX #14 (LB13) also forbids a break between a space and a slash, so with the break after the
    // slash gone as well, "caption /word" had no break at all and the word split mid-letter. Word
    // wraps "/word" whole to the next line: break before a slash that starts a word.
    let before_slash: Vec<usize> = text
        .match_indices('/')
        .filter(|&(i, _)| {
            text.get(..i)
                .and_then(|t| t.chars().next_back())
                .is_some_and(|c| {
                    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')
                })
                && text
                    .get(i + 1..)
                    .and_then(|t| t.chars().next())
                    .is_some_and(char::is_alphanumeric)
        })
        .map(|(i, _)| i)
        .collect();
    if !before_slash.is_empty() {
        found.extend(before_slash);
    }

    // Word breaks after a hyphen even when a digit follows ("2016-" / "2022"), where UAX #14
    // keeps a hyphen and a number together (LB25): add those positions back. Only U+002D before
    // ASCII digits is added here; a non-breaking hyphen (U+2011) and a minus sign (U+2212) stay
    // unbreakable, and the other dashes keep their ordinary UAX #14 breaks.
    let hyphen_breaks: Vec<usize> = text
        .match_indices('-')
        .filter_map(|(pos, _)| {
            let i = pos + 1;
            text.get(i..)
                .and_then(|t| t.chars().next())
                .is_some_and(|n| n.is_ascii_digit())
                .then_some(i)
        })
        .collect();
    if !hyphen_breaks.is_empty() {
        found.extend(hyphen_breaks);
        found.sort_unstable();
        found.dedup();
    }
    // Myanmar has no spaces between words: it wraps between syllables.
    if text
        .chars()
        .any(|c| matches!(u32::from(c), 0x1000..=0x109F | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F))
    {
        found.extend(ew_doc::cluster::myanmar_breaks(text));
        found.sort_unstable();
        found.dedup();
    }
    // Asian typography: kinsoku and breaking Latin words anywhere.
    apply(text, &mut found, level, kinsoku, word_wrap);
    found
}

/// Adjust the break opportunities `opps` (byte offsets into `text`: a line may start there) for
/// the document's line break `level` and the paragraph's kinsoku and word-wrap settings. The
/// result is sorted and has no duplicates.
pub fn apply(text: &str, opps: &mut Vec<usize>, level: &Kinsoku, kinsoku: bool, word_wrap: bool) {
    let next_char = |i: usize| text.get(i..).and_then(|t| t.chars().next());
    let prev_char = |i: usize| text.get(..i).and_then(|t| t.chars().next_back());
    if kinsoku {
        let (no_start, no_end): (&str, &str) = match level {
            Kinsoku::Custom { no_start, no_end } => (no_start, no_end),
            Kinsoku::Unicode | Kinsoku::Standard | Kinsoku::Strict => (NO_START, NO_END),
        };
        let strict = *level == Kinsoku::Strict;
        if !level.is_unicode() {
            // Between any two East Asian characters, whole graphemes, before the lists remove some.
            for (i, g) in text.grapheme_indices(true).skip(1) {
                if g.chars().next().is_some_and(is_east_asian)
                    && prev_char(i).is_some_and(is_east_asian)
                {
                    opps.push(i);
                }
            }
        }
        opps.retain(|&i| {
            !next_char(i).is_some_and(|c| no_start.contains(c) || (strict && strict_start(c)))
                && !prev_char(i).is_some_and(|c| no_end.contains(c))
        });
    } else {
        // Between any two East Asian characters.
        for (i, c) in text.char_indices().skip(1) {
            if is_east_asian(c) && prev_char(i).is_some_and(is_east_asian) {
                opps.push(i);
            }
        }
    }
    if !word_wrap {
        // Between any two letters or digits that are not East Asian (whole graphemes, so accents
        // stay with their letters).
        let latin = |g: &str| {
            g.chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() && !is_east_asian(c))
        };
        let mut prev: Option<&str> = None;
        for (i, g) in text.grapheme_indices(true) {
            if prev.is_some_and(latin) && latin(g) {
                opps.push(i);
            }
            prev = Some(g);
        }
    }
    opps.sort_unstable();
    opps.dedup();
}

/// Which of two adjacent characters is the Asian one, when the paragraph's automatic spacing puts
/// room between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsianSide {
    Left,
    Right,
}

/// Whether the paragraph's `autoSpaceDE` (Asian and Latin text) or `autoSpaceDN` (Asian text and
/// digits) spaces `a` from the `b` right after it, and which side is Asian. Asian text is
/// ideographs, kana and bopomofo, not their punctuation: Word leaves "5、" and "、8" alone. Hangul
/// is neither Asian nor Latin here, and Latin punctuation such as `%` or `(` is not Latin.
pub fn auto_space(a: char, b: char, de: bool, dn: bool) -> Option<AsianSide> {
    let spaced = |other: char| (de && is_latin_letter(other)) || (dn && other.is_ascii_digit());
    if is_asian_text(a) && spaced(b) {
        Some(AsianSide::Left)
    } else if is_asian_text(b) && spaced(a) {
        Some(AsianSide::Right)
    } else {
        None
    }
}

fn is_asian_text(c: char) -> bool {
    is_east_asian(c) && c.is_alphanumeric() && !is_hangul(c)
}

fn is_latin_letter(c: char) -> bool {
    c.is_alphabetic() && !is_east_asian(c) && !is_hangul(c)
}

/// Hangul jamo, compatibility jamo, extended jamo, syllables and halfwidth Hangul.
pub fn is_hangul(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xFFA0..=0xFFDC)
}

#[cfg(test)]
mod tests {
    use super::{AsianSide, apply, auto_space};
    use ew_doc::Kinsoku;

    #[test]
    fn auto_space_pairs() {
        assert_eq!(auto_space('院', '9', true, true), Some(AsianSide::Left));
        assert_eq!(auto_space('A', 'カ', true, true), Some(AsianSide::Right));
        assert_eq!(auto_space('院', '9', true, false), None);
        assert_eq!(auto_space('A', '字', false, true), None);
        for (a, b) in [
            ('5', '、'),
            ('、', '8'),
            ('漢', '%'),
            ('漢', '한'),
            ('한', 'A'),
            ('a', 'b'),
            ('漢', '字'),
            ('漢', '１'),
        ] {
            assert_eq!(auto_space(a, b, true, true), None, "{a}{b}");
        }
    }

    /// The opportunities inside `text` that a line may start at, under `level`, as byte offsets.
    fn starts(text: &str, level: &Kinsoku, kinsoku: bool, word_wrap: bool) -> Vec<usize> {
        let mut opps: Vec<usize> = unicode_linebreak::linebreaks(text)
            .map(|(i, _)| i)
            .filter(|&i| i < text.len())
            .collect();
        apply(text, &mut opps, level, kinsoku, word_wrap);
        opps
    }

    /// Where a line may start, as the text from there to the next opportunity.
    fn breaks(text: &str, kinsoku: bool, word_wrap: bool) -> Vec<String> {
        let opps = starts(text, &Kinsoku::Unicode, kinsoku, word_wrap);
        opps.iter()
            .map(|&i| {
                text.get(i..)
                    .and_then(|t| t.chars().next())
                    .map(String::from)
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn kinsoku_and_word_wrap_break_opportunities() {
        let ja = "日本語、「漢字」。テスト";
        let on = breaks(ja, true, true);
        for c in ["、", "」", "。", "漢"] {
            assert!(
                !on.iter().any(|s| s == c),
                "kinsoku: no line starts with {c}: {on:?}"
            );
        }
        assert!(
            on.iter().any(|s| s == "「"),
            "a line may start at an opening bracket: {on:?}"
        );
        assert!(on.iter().any(|s| s == "テ"), "{on:?}");
        let off = breaks(ja, false, true);
        for c in ["、", "」", "。", "漢"] {
            assert!(
                off.iter().any(|s| s == c),
                "kinsoku off: a line may start with {c}: {off:?}"
            );
        }
        // Latin text: unchanged by kinsoku, broken anywhere without word wrap.
        let en = "Hello wonderful (world), 50%.";
        assert_eq!(breaks(en, true, true), breaks(en, false, true));
        assert_eq!(breaks(en, true, true), ["w", "(", "5"]);
        let any = breaks("Hello café", true, false);
        assert_eq!(any, ["e", "l", "l", "o", "c", "a", "f", "é"]);
    }

    /// One character between two あ: a line may start at byte 3 (the middle character) or 6 (the last あ). Unicode's breaks
    /// allow only the last あ in the first six; `Standard` lets a line start with a small kana or the prolonged sound mark and
    /// not with 、, 々 or ？; `Strict` keeps the small kana and the sound mark off a line's start (UAX #14 class CJ); a `Custom`
    /// level's lists decide alone.
    #[test]
    fn each_level_decides_the_breaks_between_east_asian_characters() {
        let probes = [
            "あっあ",
            "あーあ",
            "あゃあ",
            "あ、あ",
            "あ々あ",
            "あ？あ",
            "あああ",
        ];
        let at = |level: &Kinsoku| -> Vec<Vec<usize>> {
            probes
                .iter()
                .map(|t| starts(t, level, true, true))
                .collect()
        };
        let (last, both): (&[usize], &[usize]) = (&[6], &[3, 6]);
        assert_eq!(
            at(&Kinsoku::Unicode),
            [last, last, last, last, last, last, both],
            "Unicode"
        );
        assert_eq!(
            at(&Kinsoku::Standard),
            [both, both, both, last, last, last, both],
            "Standard"
        );
        assert_eq!(
            at(&Kinsoku::Strict),
            [last, last, last, last, last, last, both],
            "Strict"
        );
        let open = Kinsoku::Custom {
            no_start: String::new(),
            no_end: String::new(),
        };
        assert_eq!(at(&open), [both; 7], "Custom with empty lists");
        let no_a = Kinsoku::Custom {
            no_start: "あ".into(),
            no_end: String::new(),
        };
        let middle: &[usize] = &[3];
        assert_eq!(
            at(&no_a),
            [middle, middle, middle, middle, middle, middle, &[]],
            "Custom whose no-start list is あ"
        );
        for level in [Kinsoku::Standard, Kinsoku::Strict, no_a] {
            assert_eq!(
                starts("あ、あ", &level, false, true),
                starts("あ、あ", &Kinsoku::Unicode, false, true),
                "{level:?} with kinsoku off"
            );
        }
    }
}
