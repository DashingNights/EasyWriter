//! Text in a chart: measuring it (Inter through ew-fonts, or a stand-in a test gives), fitting it to its room, and writing
//! numbers.

use ew_doc::numfmt;
use ew_fonts::{FaceRef, shape, word};

/// Inter's ascender and descender in ems (its `hhea`: 0.96875 and 0.2421875): a line box is their sum and the baseline sits
/// the ascender below the box's top.
pub const ASCENT: f64 = 0.97;
pub const LINE: f64 = 1.21;
/// The line box under the baseline, in ems.
pub const DESCENT: f64 = LINE - ASCENT;
/// Put after a cut text.
const ELLIPSIS: &str = "\u{2026}";

/// The two faces a chart uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    /// The title (shadcn's `font-semibold`).
    SemiBold,
}

/// A size in points and a weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f64,
    pub weight: Weight,
}

impl Font {
    pub const fn regular(size: f64) -> Font {
        Font {
            size,
            weight: Weight::Regular,
        }
    }

    /// The height of one line of this font.
    pub fn line(self) -> f64 {
        self.size * LINE
    }

    /// The ew-fonts family of the weight: the engine bundles Inter Regular and Inter SemiBold.
    fn family(self) -> &'static str {
        match self.weight {
            Weight::Regular => "Inter",
            Weight::SemiBold => "Inter SemiBold",
        }
    }
}

/// How wide a text is: `Inter` draws, a test gives a stand-in whose widths it can work out by hand.
pub trait Measure {
    /// The advance width of `text` in `font`, in points.
    fn width(&self, text: &str, font: Font) -> f64;
}

/// Writes a number in a number format code (Excel's, such as `#,##0` or `0.0%`), for an axis whose labels have one
/// (`Axis::label_format`). `step` is the distance between the axis's ticks, which tells a tick a hair off 0 from a small value. A
/// host that knows the codes gives one; None, or [`NoFormats`], writes the number as the chart writes numbers ([`tick_label`]).
pub trait Numbers {
    fn format(&self, value: f64, code: &str, step: f64) -> Option<String>;
}

/// Knows no format code.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoFormats;

impl Numbers for NoFormats {
    fn format(&self, _value: f64, _code: &str, _step: f64) -> Option<String> {
        None
    }
}

/// Writes the codes the Word chart reader's formatter (`ew_doc::numfmt`) can read, as a document's chart does: a date code,
/// and a code whose first section has a `0` or `#` and no `?`, `/` or `@`. Anything else ("General", an empty code, a fraction,
/// a text section) is None, so the chart writes the number itself. Dates count from 1900: the model holds no date system.
#[derive(Clone, Copy, Debug, Default)]
pub struct Codes;

impl Numbers for Codes {
    fn format(&self, value: f64, code: &str, step: f64) -> Option<String> {
        (numfmt::is_date_code(code) || has_placeholders(code))
            .then(|| numfmt::category_text(value, code, step, false))
    }
}

/// Whether the first section of a format code has a digit placeholder (`0`, `#`) and no fraction or text placeholder (`?`, `/`,
/// `@`), outside quoted text, brackets (`[Red]`, `[$€-407]`) and the character after `\`, `_` or `*`.
fn has_placeholders(code: &str) -> bool {
    let (mut digit, mut quoted, mut bracket) = (false, false, false);
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' if !bracket => quoted = !quoted,
            _ if quoted => {}
            '[' => bracket = true,
            ']' => bracket = false,
            _ if bracket => {}
            '\\' | '_' | '*' => {
                chars.next();
            }
            ';' => break,
            '?' | '/' | '@' => return false,
            '0' | '#' => digit = true,
            _ => {}
        }
    }
    digit
}

/// The app's UI font, shaped as super-sheet's paint shapes a cell (`word::resolve`, then `shape`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Inter;

impl Measure for Inter {
    fn width(&self, text: &str, font: Font) -> f64 {
        shaped(text, font).width
    }
}

/// A line of text shaped from pen position 0.
pub(crate) struct Shaped {
    pub face: FaceRef,
    pub synth_bold: bool,
    /// (glyph id, x, y offset from the baseline, down positive), in points.
    pub glyphs: Vec<(u32, f32, f32)>,
    pub width: f64,
}

// ponytail: a glyph Inter lacks draws as .notdef; font fallback per character comes with the editor's text, as in super-sheet.
pub(crate) fn shaped(text: &str, font: Font) -> Shaped {
    let resolved = word::resolve(font.family(), false, false);
    let face = resolved.face.get();
    let upem = if face.upem.is_finite() && face.upem > 0.0 {
        face.upem
    } else {
        1000.0
    };
    let k = font.size / upem;
    let mut pen = 0.0_f64;
    let mut glyphs = Vec::new();
    for g in shape(face, text, &[], |c| if c.is_control() { ' ' } else { c }) {
        glyphs.push((
            g.gid,
            (pen + f64::from(g.x_offset) * k) as f32,
            (-f64::from(g.y_offset) * k) as f32,
        ));
        pen += f64::from(g.x_advance) * k;
    }
    Shaped {
        face: resolved.face,
        synth_bold: resolved.synth_bold,
        glyphs,
        width: pen,
    }
}

/// `text` as it fits in `room` points: whole, or cut at a character with an ellipsis after it; `None` when not even the
/// ellipsis fits.
pub fn fit(text: &str, room: f64, font: Font, measure: &impl Measure) -> Option<String> {
    if measure.width(text, font) <= room {
        return Some(text.to_string());
    }
    // The longest head that fits with the ellipsis, by halving over the character boundaries.
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    let with = |end: usize| format!("{}{ELLIPSIS}", text[..end].trim_end());
    let (mut low, mut high) = (0_usize, ends.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        if measure.width(&with(ends[mid - 1]), font) <= room {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low > 0 {
        Some(with(ends[low - 1]))
    } else {
        (measure.width(ELLIPSIS, font) <= room).then(|| ELLIPSIS.to_string())
    }
}

/// The decimals a multiple of `step` needs (2.5 needs one, 0.25 two, 50 none), up to six.
fn decimals(step: f64) -> usize {
    (0..6)
        .find(|&d| {
            let scaled = step.abs() * 10_f64.powi(d as i32);
            (scaled - scaled.round()).abs() < 1e-6 * scaled.max(1.0)
        })
        .unwrap_or(6)
}

/// A tick's label: `value` with the decimals `step` needs, as a percentage when `percent` (0.25 is "25%").
pub fn tick_label(value: f64, step: f64, percent: bool) -> String {
    let (value, step) = if percent {
        (value * 100.0, step * 100.0)
    } else {
        (value, step)
    };
    let text = format!("{value:.*}", decimals(step));
    let text = if text.trim_start_matches(['-', '0', '.']).is_empty() {
        text.trim_start_matches('-').to_string()
    } else {
        text
    };
    if percent { format!("{text}%") } else { text }
}

/// A data label's text: the value with at most two decimals, trailing zeros left out.
pub fn value_label(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character half an em wide.
    struct Half;
    impl Measure for Half {
        fn width(&self, text: &str, font: Font) -> f64 {
            text.chars().count() as f64 * font.size / 2.0
        }
    }

    #[test]
    fn a_text_that_fits_is_kept_and_a_longer_one_is_cut_with_an_ellipsis() {
        let f = Font::regular(10.0);
        assert_eq!(fit("January", 35.0, f, &Half).as_deref(), Some("January"));
        // 5 pt a character: 30 pt holds five characters and the ellipsis.
        assert_eq!(
            fit("January", 30.0, f, &Half).as_deref(),
            Some("Janua\u{2026}")
        );
        // A space before the cut is left out.
        assert_eq!(
            fit("New York", 25.0, f, &Half).as_deref(),
            Some("New\u{2026}")
        );
        assert_eq!(fit("January", 6.0, f, &Half).as_deref(), Some("\u{2026}"));
        assert_eq!(fit("January", 4.0, f, &Half), None);
    }

    #[test]
    fn ticks_have_the_decimals_their_step_needs() {
        assert_eq!(tick_label(150.0, 50.0, false), "150");
        assert_eq!(tick_label(7.5, 2.5, false), "7.5");
        assert_eq!(tick_label(0.5, 0.25, false), "0.50");
        assert_eq!(tick_label(-0.0, 0.25, false), "0.00");
        assert_eq!(tick_label(0.75, 0.25, true), "75%");
        assert_eq!(tick_label(-1.0, 0.5, true), "-100%");
    }

    #[test]
    fn data_labels_keep_at_most_two_decimals() {
        assert_eq!(value_label(186.0), "186");
        assert_eq!(value_label(2.5), "2.5");
        assert_eq!(value_label(1.0 / 3.0), "0.33");
        assert_eq!(value_label(-0.001), "0");
    }
}
