//! Compare's token diff of two paragraphs, public for the offline merge: runs.rs's
//! tokens, `lcs_ops`, and at character level `collapse_noise_matches`, cut into the regions that differ. Compare's own code does
//! not call it.

use std::ops::Range;

use ew_doc::Paragraph;
use ew_doc::para::{InlineObject, OBJ};
use ew_doc::props::CharProps;

use super::runs::{Token, tokens};
use super::{MAX_COMPARE_CELLS, Op, collapse_noise_matches, lcs_ops};

/// Above this many characters in a paragraph a diff works on words, as Compare does.
pub const MAX_CHAR_DIFF: usize = super::MAX_CHAR_DIFF;

/// One changed region between two paragraphs: byte ranges of `a.text` and `b.text`, in order, with equal text between them. An
/// insertion has an empty `a`, a deletion an empty `b`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub a: Range<usize>,
    pub b: Range<usize>,
}

/// A comment mark taken out of a paragraph: it anchors a comment rather than being content. `at` is its offset in the text
/// without the marks.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentMark {
    pub at: usize,
    pub object: InlineObject,
    pub props: CharProps,
}

fn is_comment_mark(o: &InlineObject) -> bool {
    matches!(
        o,
        InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. }
    )
}

/// `p` without its comment marks (`CommentStart` and `CommentEnd`), and the marks.
pub fn without_comment_marks(p: &Paragraph) -> (Paragraph, Vec<CommentMark>) {
    let found: Vec<(usize, InlineObject, CharProps)> = p
        .objects_with_offsets()
        .filter(|(_, o)| is_comment_mark(o))
        .map(|(off, o)| (off, o.clone(), p.props_of_char(off).clone()))
        .collect();
    let mut stripped = p.clone();
    for (off, _, _) in found.iter().rev() {
        let _ = stripped.delete(*off, off + OBJ.len_utf8());
    }
    // Each mark's offset once the marks before it are out.
    let marks = found
        .into_iter()
        .enumerate()
        .map(|(n, (off, object, props))| CommentMark {
            at: off - n * OBJ.len_utf8(),
            object,
            props,
        })
        .collect();
    (stripped, marks)
}

/// What a token matches: a word's text, or an object equal to it.
#[derive(PartialEq)]
enum Key<'a> {
    Text(&'a str),
    Object(&'a InlineObject),
}

fn keys<'a>(p: &'a Paragraph, tokens: &[Token]) -> Vec<Key<'a>> {
    let key = |t: &Token| match t.object.and_then(|k| p.objects.get(k)) {
        Some(o) => Key::Object(o),
        None => Key::Text(p.text.get(t.at.clone()).unwrap_or_default()),
    };
    tokens.iter().map(key).collect()
}

/// Compare's diff of `a` and `b`: words, or characters when `characters` and both texts are at most `MAX_CHAR_DIFF` characters;
/// an object is one token and two objects match when they are equal; comment marks match nothing and differ from nothing.
/// No budget is shared with a Compare.
pub fn diff_tokens(a: &Paragraph, b: &Paragraph, characters: bool) -> Vec<Hunk> {
    let ((sa, ma), (sb, mb)) = (without_comment_marks(a), without_comment_marks(b));
    let chars = characters && sa.text.chars().count().max(sb.text.chars().count()) <= MAX_CHAR_DIFF;
    let (ta, tb) = (tokens(&sa.text, chars), tokens(&sb.text, chars));
    let mut budget = MAX_COMPARE_CELLS;
    let ops = lcs_ops(&keys(&sa, &ta), &keys(&sb, &tb), &mut budget);
    let ops = if chars {
        collapse_noise_matches(&ops)
    } else {
        ops
    };
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    // The end of the last token each side consumed.
    let (mut a_end, mut b_end) = (0, 0);
    let mut open: Option<(Range<usize>, Range<usize>)> = None;
    for op in ops {
        if op == Op::Same {
            hunks.extend(open.take().map(|(a, b)| Hunk { a, b }));
        } else {
            let (x, y) = open.get_or_insert((a_end..a_end, b_end..b_end));
            if op == Op::Del {
                x.end = ta.get(i).map_or(x.end, |t| t.at.end);
            } else {
                y.end = tb.get(j).map_or(y.end, |t| t.at.end);
            }
        }
        if op != Op::Ins {
            a_end = ta.get(i).map_or(a_end, |t| t.at.end);
            i += 1;
        }
        if op != Op::Del {
            b_end = tb.get(j).map_or(b_end, |t| t.at.end);
            j += 1;
        }
    }
    hunks.extend(open.map(|(a, b)| Hunk { a, b }));
    hunks
        .into_iter()
        .map(|h| Hunk {
            a: with_marks(&h.a, &ma),
            b: with_marks(&h.b, &mb),
        })
        .collect()
}

/// `r`, a range of the text without marks, as a range of the text with them: a mark at an edge of a range stays outside it, and
/// an empty range sits after the marks at its offset.
fn with_marks(r: &Range<usize>, marks: &[CommentMark]) -> Range<usize> {
    let width = OBJ.len_utf8();
    let before = |x: usize, inclusive: bool| {
        marks
            .iter()
            .filter(|m| m.at < x || (inclusive && m.at == x))
            .count()
            * width
    };
    let empty = r.is_empty();
    (r.start + before(r.start, true))..(r.end + before(r.end, empty))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ew_doc::para::OBJ;

    fn para(text: &str) -> Paragraph {
        Paragraph::with_text(text, CharProps::default())
    }

    #[test]
    fn equal_paragraphs_have_no_hunks() {
        assert_eq!(
            diff_tokens(&para("The cat sat."), &para("The cat sat."), true),
            vec![]
        );
    }

    #[test]
    fn an_insertion_has_an_empty_a_and_a_deletion_an_empty_b() {
        let hunks = diff_tokens(&para("The cat sat."), &para("The cat sat down."), true);
        assert_eq!(
            hunks,
            vec![Hunk {
                a: 11..11,
                b: 11..16
            }]
        );
        let hunks = diff_tokens(&para("The cat sat down."), &para("The cat sat."), true);
        assert_eq!(
            hunks,
            vec![Hunk {
                a: 11..16,
                b: 11..11
            }]
        );
    }

    #[test]
    fn a_replacement_is_one_hunk_and_words_diff_by_word() {
        assert_eq!(
            diff_tokens(&para("the cat"), &para("the cow"), true),
            vec![Hunk { a: 5..7, b: 5..7 }]
        );
        // Word level: the whole word "cat" with its trailing space is replaced.
        assert_eq!(
            diff_tokens(&para("a cat b"), &para("a cow b"), false),
            vec![Hunk { a: 2..6, b: 2..6 }]
        );
    }

    #[test]
    fn comment_marks_match_nothing_and_differ_from_nothing() {
        let mut marked = para("ab");
        marked
            .insert_object(
                1,
                InlineObject::CommentStart { id: 7 },
                &CharProps::default(),
            )
            .expect("a mark goes in");
        assert_eq!(marked.text, format!("a{OBJ}b"));
        assert_eq!(diff_tokens(&marked, &para("ab"), true), vec![]);
        assert_eq!(diff_tokens(&para("ab"), &marked, true), vec![]);
        // A change on either side of the mark: the hunk's ranges are over the text with the mark in it.
        let hunks = diff_tokens(&marked, &para("aXb"), true);
        assert_eq!(
            hunks,
            vec![Hunk {
                a: 1 + OBJ.len_utf8()..1 + OBJ.len_utf8(),
                b: 1..2
            }]
        );
    }

    #[test]
    fn an_object_matches_an_equal_object_only() {
        let mut one = para("ab");
        one.insert_object(
            1,
            InlineObject::BookmarkStart { name: "x".into() },
            &CharProps::default(),
        )
        .expect("an object goes in");
        let mut two = para("ab");
        two.insert_object(
            1,
            InlineObject::BookmarkStart { name: "y".into() },
            &CharProps::default(),
        )
        .expect("an object goes in");
        assert_eq!(diff_tokens(&one, &one.clone(), true), vec![]);
        assert_eq!(diff_tokens(&one, &two, true).len(), 1);
    }
}
