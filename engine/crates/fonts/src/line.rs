//! A text on one line in its own font, where each character the font lacks is drawn in the face a document would take for it
//! (docs/plans/engine/font-resolution.md). A sheet's text and a chart's are shaped here.

use std::ops::Range;

use crate::{FaceRef, FontDb, ShapedGlyph, shape, word};

/// A text shaped on one line, its pen from 0, in points.
#[derive(Clone, Debug)]
pub struct ShapedLine {
    /// (glyph id, x, y offset from the baseline, down positive).
    pub glyphs: Vec<(u32, f32, f32)>,
    /// (byte offset of a glyph's cluster in the text, the pen position where the glyph starts), one per glyph, the bytes rising.
    pub pens: Vec<(usize, f32)>,
    pub width: f64,
    /// `word::line_metrics` of the text's own font. The faces that fill in for it leave them alone, so a line is as high as its
    /// font says, whatever it holds.
    pub ascent: f64,
    pub descent: f64,
    /// The faces the text is drawn in, side by side over all of its bytes: one when its font has every character.
    pub pieces: Vec<FacePiece>,
}

/// A stretch of a line in one face.
#[derive(Clone, Debug)]
pub struct FacePiece {
    /// Bytes of the line's text.
    pub bytes: Range<usize>,
    pub face: FaceRef,
    pub synth_bold: bool,
    pub synth_italic: bool,
}

impl FacePiece {
    /// Which of the line's glyphs are the piece's, by the line's `pens`.
    pub fn glyphs(&self, pens: &[(usize, f32)]) -> Range<usize> {
        let at = |byte: usize| pens.partition_point(|&(cluster, _)| cluster < byte);
        at(self.bytes.start)..at(self.bytes.end)
    }
}

/// `text` at `size` points in `own`, the face its font resolved to. The East Asian characters that face lacks go together to one
/// face that has them all, and any other to its own fallback face, `bold` and `italic` as asked. A control character such as a
/// line break takes the room of a space.
pub fn shape_line(
    text: &str,
    own: word::Resolved,
    size: f64,
    bold: bool,
    italic: bool,
) -> ShapedLine {
    let glyphs = shape_plain(own.face, text);
    let stretches = if glyphs.iter().all(|g| g.gid != 0) {
        vec![(0..text.len(), None, glyphs)]
    } else {
        cut_by_face(text, own.face, &glyphs, bold, italic)
            .into_iter()
            .map(|(bytes, face)| {
                let glyphs = shape_plain(face.unwrap_or(own.face), &text[bytes.clone()]);
                (bytes, face, glyphs)
            })
            .collect()
    };
    let (ascent, descent) = word::line_metrics(own.face.get());
    let own_k = size / upem(own.face);
    let mut line = ShapedLine {
        glyphs: Vec::new(),
        pens: Vec::new(),
        width: 0.0,
        ascent: ascent * own_k,
        descent: descent * own_k,
        pieces: Vec::new(),
    };
    for (bytes, face, glyphs) in stretches {
        let k = size / upem(face.unwrap_or(own.face));
        let mut cluster = None;
        for g in glyphs {
            let at = bytes.start + g.cluster;
            let opens = cluster.replace(at) != Some(at);
            line.pens.push((at, line.width as f32));
            line.glyphs.push((
                g.gid,
                (line.width + f64::from(g.x_offset) * k) as f32,
                (-(f64::from(g.y_offset) * k)) as f32,
            ));
            let missing = text[at..].chars().next().filter(|_| g.gid == 0);
            line.width += match missing.and_then(ems_with_no_face) {
                Some(ems) if opens => ems * size,
                Some(_) => 0.0,
                None => f64::from(g.x_advance) * k,
            };
        }
        line.pieces.push(match face {
            None => FacePiece {
                bytes,
                face: own.face,
                synth_bold: own.synth_bold,
                synth_italic: own.synth_italic,
            },
            Some(face) => FacePiece {
                bytes,
                face,
                synth_bold: bold && face.get().weight < 600.0,
                synth_italic: italic && !face.get().italic,
            },
        });
    }
    line
}

fn shape_plain(face: FaceRef, text: &str) -> Vec<ShapedGlyph> {
    shape(
        face.get(),
        text,
        &[],
        |c| if c.is_control() { ' ' } else { c },
    )
}

fn upem(face: FaceRef) -> f64 {
    let upem = face.get().upem;
    if upem.is_finite() && upem > 0.0 {
        upem
    } else {
        1000.0
    }
}

/// `text`, which `own` shapes to `glyphs`, cut where its face changes: the bytes of each stretch and the face that fills in for `own`
/// there, None where `own` draws it or no face has the character. The order of the choices is the one of a document's run.
fn cut_by_face(
    text: &str,
    own: FaceRef,
    glyphs: &[ShapedGlyph],
    bold: bool,
    italic: bool,
) -> Vec<(Range<usize>, Option<FaceRef>)> {
    // A character that came out as a glyph is not lacking, whatever the face's character map says: a symbol font's "\u{fc}" is mapped
    // at U+F0FC.
    let lacks = |at: usize, c: char| {
        let shaped = &glyphs[..glyphs.partition_point(|g| g.cluster <= at)];
        let cluster = shaped.last().map(|g| g.cluster);
        !c.is_whitespace()
            && !c.is_control()
            && !own.covers(c)
            && shaped
                .iter()
                .rev()
                .take_while(|g| Some(g.cluster) == cluster)
                .any(|g| g.gid == 0)
    };
    let east_asian: Vec<char> = text
        .char_indices()
        .filter(|&(at, c)| is_east_asian(c) && lacks(at, c))
        .map(|(_, c)| c)
        .collect();
    let db = FontDb::global();
    let together = db
        .fallback_for_run(&east_asian, own.id(), bold, italic)
        .map(|f| FaceRef::of(&f));
    let mut stretches: Vec<(Range<usize>, Option<FaceRef>)> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let before = stretches.last().map(|&(_, face)| face);
        let face = match before {
            Some(face) if joins(c) => face,
            _ if !lacks(at, c) => None,
            Some(Some(face)) if face.covers(c) => Some(face),
            _ if together.is_some() && is_east_asian(c) => together,
            _ => db
                .fallback_styled(c, own.id(), bold, italic)
                .map(|f| FaceRef::of(&f)),
        };
        match stretches.last_mut() {
            Some((bytes, last)) if *last == face => bytes.end = end,
            _ => stretches.push((at..end, face)),
        }
    }
    stretches
}

/// Whether `c` is drawn with the character before it: a combining mark, a joiner or a variation selector.
fn joins(c: char) -> bool {
    use unicode_bidi::BidiClass::{BN, NSM};
    !c.is_control() && matches!(unicode_bidi::bidi_class(c), NSM | BN)
}

/// Whether `c` is East Asian text: CJK ideographs, kana, bopomofo, CJK punctuation, and
/// fullwidth/halfwidth forms (not spaces, not combining sound marks).
pub fn is_east_asian(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x2FFF          // radicals, ideographic description
        | 0x3001..=0x303F        // CJK symbols and punctuation (not the ideographic space)
        | 0x3040..=0x3098        // hiragana
        | 0x309B..=0x30FF        // sound marks, katakana
        | 0x3100..=0x312F        // bopomofo
        | 0x3190..=0x31FF        // kanbun, CJK strokes, katakana extensions
        | 0x3400..=0x4DBF        // CJK extension A
        | 0x4E00..=0x9FFF        // CJK unified ideographs
        | 0xF900..=0xFAFF        // compatibility ideographs
        | 0xFE30..=0xFE4F        // CJK compatibility forms
        | 0xFF01..=0xFFEF        // fullwidth and halfwidth forms
        | 0x20000..=0x3FFFF) // supplementary ideographs
}

/// How many ems wide a character counts as while no face has it, for an East Asian character or a Hangul syllable. The missing glyph is
/// narrower than the fonts that have them draw it, so a row fitted before the font arrives would be too low after it.
fn ems_with_no_face(c: char) -> Option<f64> {
    match u32::from(c) {
        // Halfwidth forms.
        0xff61..=0xffdc | 0xffe8..=0xffee => Some(0.5),
        // Hangul syllables, and the enclosed and squared characters such as ㈱ and ㎡.
        0xac00..=0xd7a3 | 0x3200..=0x33ff => Some(1.0),
        _ => is_east_asian(c).then_some(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FALLBACK_USE, track_families};

    fn inter(text: &str) -> ShapedLine {
        shape_line(
            text,
            word::resolve("Inter", false, false),
            10.0,
            false,
            false,
        )
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_text_its_font_has_is_one_piece_and_no_other_font_is_looked_for() {
        let (line, used) = track_families(|| inter("naïve\ttext"));
        assert_eq!(line.pieces.len(), 1);
        assert_eq!(line.pieces[0].bytes, 0..11);
        assert_eq!(line.pieces[0].face.family, "Inter");
        assert!(!used.iter().any(|name| name == FALLBACK_USE), "{used:?}");
    }

    #[test]
    fn a_character_the_font_lacks_takes_its_mark_to_another_face_and_leaves_the_line_as_high() {
        // Inter lacks the full block, which the compiled-in JetBrains Mono has.
        let line = inter("a\u{2588}\u{301}b");
        let bytes: Vec<_> = line.pieces.iter().map(|p| p.bytes.clone()).collect();
        assert_eq!(bytes, [0..1, 1..6, 6..7]);
        let own: Vec<bool> = line
            .pieces
            .iter()
            .map(|p| p.face.family == "Inter")
            .collect();
        assert_eq!(own, [true, false, true]);
        let glyphs: Vec<_> = line.pieces.iter().map(|p| p.glyphs(&line.pens)).collect();
        assert_eq!((glyphs[0].start, glyphs[2].end), (0, line.glyphs.len()));
        assert!(glyphs.windows(2).all(|w| w[0].end == w[1].start));
        assert!(line.glyphs.iter().all(|g| g.0 != 0), "{:?}", line.glyphs);
        let plain = inter("ab");
        assert_eq!((line.ascent, line.descent), (plain.ascent, plain.descent));
    }

    #[test]
    fn an_east_asian_character_no_face_has_counts_as_one_em() {
        // Code points of the ideographs' plane and of the halfwidth forms that hold no character, so no font has them.
        assert!(near(inter("\u{3fffd}\u{3fffd}").width, 20.0));
        assert!(near(inter("\u{ffbf}").width, 5.0));
        let a = inter("a").width;
        assert!(near(inter("a\u{3fffd}").width, a + 10.0));
    }
}
