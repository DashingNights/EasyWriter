//! AutoFormat Now: Word's one pass over the whole body by the AutoFormat options (`AutoCorrectPrefs`' `format_*`). The paragraph
//! rules (lists, headings, body text) take the plain top-level paragraphs, then the replace rules (quotes, ordinals, fractions,
//! dashes, bold and italic, links) every body paragraph outside a code block. Under Track Changes the text it removes and
//! inserts is tracked, and the run's formatting comparison records the styles it sets. Nothing changes in the content of a
//! control locked against editing: a paragraph rule that would remove such content (a list mark, a heading's leading tabs)
//! leaves its paragraph as typed, and the replace rules plan no edit that touches it.

use std::ops::Range;

use ew_doc::props::{NumRef, VertAlign};
use ew_doc::{Block, Document, ListKind, Paragraph, Path, Pos, StoryRef};
use serde_json::{Value, json};

use super::autoformat::{curly_quote, heading_text, list_for, list_mark};
use crate::cmd::tools::{
    AUTOCORRECT, AutoCorrectPrefs, FRACTIONS, emphasis_span, link_range, link_target,
    ordinal_suffix,
};
use crate::{CmdError, CmdResult, Selection, Session};

/// The fewest words the paragraph after a short line holds for the line to become a heading, so a closing line such as "Thanks"
/// stays body text.
const HEADING_NEXT_WORDS: usize = 6;

/// `autoformat.document`: the paragraph rules, then the replace rules, as one undo step; the caret goes to the body's start.
pub(super) fn run(s: &mut Session, _: &Value) -> CmdResult {
    let ac = s.prefs.autocorrect.clone();
    // A paragraph that already holds a tracked deletion is left as it is.
    let held: Vec<Path> = s
        .doc
        .para_paths(StoryRef::Body)
        .into_iter()
        .filter(|path| s.doc.para(StoryRef::Body, path).is_some_and(has_deletion))
        .collect();
    let locked = locked_paras(&s.doc);
    let counts = paragraphs(s, &ac, &held)?;
    let replaced = replace(s, &ac, &held, &locked)?;
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    Ok(json!({
        "headings": counts.headings,
        "lists": counts.lists,
        "body": counts.body,
        "replaced": replaced,
    }))
}

fn has_deletion(p: &Paragraph) -> bool {
    p.run_ranges().any(|(_, c)| c.del.is_some())
}

/// The body paragraphs that hold content of a control locked against editing.
fn locked_paras(doc: &Document) -> Vec<Path> {
    doc.control_ranges(StoryRef::Body)
        .iter()
        .filter(|r| !r.control.lock.can_edit())
        .flat_map(|r| doc.paths_between(&r.content_start(), &r.end))
        .collect()
}

/// Whether bytes `range` of body paragraph `path` touch the content of a control locked against editing.
fn touches_locked(doc: &Document, path: &Path, range: &Range<usize>) -> bool {
    let at = |off| Pos {
        story: StoryRef::Body,
        path: path.clone(),
        off,
    };
    crate::cmd::controls::edit_refused(doc, &at(range.start), &at(range.end))
}

/// What the paragraph rules make of one plain top-level paragraph: the first rule that applies.
#[derive(Clone, Copy)]
enum ParaRule {
    /// A list item: its mark's kind and byte length, and the number typed in the mark (1 for a mark with no digits).
    List(ListKind, usize, u32),
    /// Heading 1, 2 or 3.
    Heading(u8),
    /// Body Text.
    Body,
}

impl ParaRule {
    /// The bytes at the paragraph's start the rule removes: a list item's mark, a heading's leading tabs.
    fn removed(self) -> Range<usize> {
        match self {
            ParaRule::List(_, len, _) => 0..len,
            ParaRule::Heading(level) => 0..usize::from(level - 1),
            ParaRule::Body => 0..0,
        }
    }
}

#[derive(Default)]
struct Counts {
    headings: usize,
    lists: usize,
    body: usize,
}

/// A paragraph the paragraph rules take: Normal (any style with Preserve Styles off), in no list and with no outline level,
/// also none its style gives.
fn plain(s: &Session, ac: &AutoCorrectPrefs, p: &Paragraph) -> bool {
    let resolved = s.doc.styles.resolve_para(&p.props);
    (!ac.format_preserve_styles || p.props.style.as_deref().is_none_or(|st| st == "Normal"))
        && resolved.numbering.is_none_or(|n| n.num == 0)
        && resolved.outline_level.is_none_or(|l| l >= 9)
}

/// The rule for plain paragraph `i`. A paragraph that starts with a list mark is a list item or, with its option off, nothing.
fn para_rule(s: &Session, ac: &AutoCorrectPrefs, i: usize, p: &Paragraph) -> Option<ParaRule> {
    if let Some((kind, len, number)) = list_mark(&p.text)
        .map(|(kind, len)| (kind, len, 1))
        .or_else(|| number_mark(&p.text))
    {
        let on = if kind.is_bullet() {
            ac.format_bullets
        } else {
            ac.format_lists
        };
        return on.then_some(ParaRule::List(kind, len, number));
    }
    if ac.format_headings
        && let Some(level) = heading_text(s, p)
        && matches!(
            s.doc.block(StoryRef::Body, &Path::top(i + 1)),
            Some(Block::Para(next)) if next.text.split_whitespace().count() >= HEADING_NEXT_WORDS
        )
    {
        return Some(ParaRule::Heading(level));
    }
    (ac.format_other_styles && !p.text.is_empty()).then_some(ParaRule::Body)
}

/// A number mark: one to nine digits and ". " or ") ", as (kind, the mark's byte length, the number).
fn number_mark(text: &str) -> Option<(ListKind, usize, u32)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=9).contains(&digits) {
        return None;
    }
    let kind = match text.get(digits..digits + 2)? {
        ". " => ListKind::Numbered,
        ") " => ListKind::NumberedParen,
        _ => return None,
    };
    Some((kind, digits + 2, text[..digits].parse().ok()?))
}

/// A new list of `kind` whose first item shows `start`.
fn new_list(s: &mut Session, kind: ListKind, start: u32) -> Result<u32, CmdError> {
    let num = list_for(s, kind)?;
    if start != 1
        && let Some(n) = s.doc.numbering_mut().nums.iter_mut().find(|n| n.id == num)
    {
        n.start_overrides = vec![(0, start)];
    }
    Ok(num)
}

/// The paragraph rules over the body's top-level paragraphs. Consecutive items with marks of one kind are one list, and so is an
/// item whose typed number is one above the last item of its kind, across the paragraphs between them. A new list starts at the
/// number its first item typed.
fn paragraphs(s: &mut Session, ac: &AutoCorrectPrefs, held: &[Path]) -> Result<Counts, CmdError> {
    let mut counts = Counts::default();
    // Each kind's last item: its kind, index, list and typed number.
    let mut last_of_kind: Vec<(ListKind, usize, u32, u32)> = Vec::new();
    let mut body_style: Option<String> = None;
    for i in 0..s.doc.body.len() {
        let path = Path::top(i);
        let rule = match s.doc.block(StoryRef::Body, &path) {
            Some(Block::Para(p)) if !held.contains(&path) && plain(s, ac, p) => {
                para_rule(s, ac, i, p)
            }
            _ => None,
        }
        .filter(|rule| {
            let removed = rule.removed();
            removed.is_empty() || !touches_locked(&s.doc, &path, &removed)
        });
        match rule {
            None => {}
            Some(rule @ ParaRule::List(kind, _, number)) => {
                let joins = last_of_kind
                    .iter()
                    .find(|&&(k, at, _, typed)| k == kind && (at + 1 == i || typed + 1 == number));
                let num = match joins {
                    Some(&(.., num, _)) => num,
                    None => new_list(s, kind, number)?,
                };
                last_of_kind.retain(|&(k, ..)| k != kind);
                last_of_kind.push((kind, i, num, number));
                remove(s, &path, rule.removed())?;
                let p = s.doc.para_mut(StoryRef::Body, &path)?;
                p.props.numbering = Some(NumRef { num, level: 0 });
                if p.props.style.as_deref().is_none_or(|st| st == "Normal") {
                    p.props.style = Some("ListParagraph".into());
                }
                p.touch();
                counts.lists += 1;
            }
            Some(rule @ ParaRule::Heading(level)) => {
                remove(s, &path, rule.removed())?;
                crate::cmd::para::set_heading(s, StoryRef::Body, &path, Some(level))?;
                counts.headings += 1;
            }
            Some(ParaRule::Body) => {
                let id = match &body_style {
                    Some(id) => id.clone(),
                    None => body_style
                        .insert(crate::cmd::para::ensure_style(s, "Body Text")?)
                        .clone(),
                };
                let p = s.doc.para_mut(StoryRef::Body, &path)?;
                if p.props.style.as_deref() != Some(id.as_str()) {
                    p.props.style = Some(id);
                    p.touch();
                    counts.body += 1;
                }
            }
        }
    }
    Ok(counts)
}

/// Removes bytes `range` of body paragraph `path`, tracked under Track Changes (an insertion of this author's goes).
fn remove(s: &mut Session, path: &Path, range: Range<usize>) -> Result<(), CmdError> {
    let at = |off| Pos {
        story: StoryRef::Body,
        path: path.clone(),
        off,
    };
    s.sel = Selection {
        anchor: at(range.start),
        focus: at(range.end),
    };
    crate::cmd::delete_selection(s).map(|_| ())
}

/// One change a replace rule plans in a paragraph, by byte offsets into its text.
enum Edit {
    /// The bytes become the text.
    Text(Range<usize>, String),
    /// The bytes become superscript.
    Superscript(Range<usize>),
    /// The bytes link to the href.
    Link(Range<usize>, String),
    /// The marks at `open` and `close` go and the text between them becomes bold, or italic.
    Emphasis {
        open: usize,
        close: usize,
        bold: bool,
    },
}

impl Edit {
    fn range(&self) -> Range<usize> {
        match self {
            Edit::Text(r, _) | Edit::Superscript(r) | Edit::Link(r, _) => r.clone(),
            Edit::Emphasis { open, close, .. } => *open..close + 1,
        }
    }
}

/// Whether none of bytes `range` is marked deleted (under Track Changes deleted text stays in the paragraph).
fn live(p: &Paragraph, range: &Range<usize>) -> bool {
    !p.run_ranges()
        .any(|(r, c)| c.del.is_some() && r.start < range.end && range.start < r.end)
}

/// The white-space separated words of `text` with their byte offsets.
fn words(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(a)) => {
                out.extend(text.get(a..i).map(|w| (a, w)));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(a) = start {
        out.extend(text.get(a..).map(|w| (a, w)));
    }
    out
}

/// Straight quotes become curly by the character before each, as typed ones do.
fn quotes(p: &Paragraph) -> Vec<Edit> {
    let mut out = Vec::new();
    let mut prev = None;
    for (i, c) in p.text.char_indices() {
        let curly = curly_quote(prev, c);
        if let Some(q) = curly {
            out.push(Edit::Text(i..i + c.len_utf8(), q.to_string()));
        }
        prev = Some(curly.unwrap_or(c));
    }
    out
}

/// "1st", "22nd": the suffix becomes superscript, unless it is already.
fn ordinals(p: &Paragraph) -> Vec<Edit> {
    words(&p.text)
        .into_iter()
        .filter_map(|(start, word)| {
            let end = start + word.len();
            let range = end - ordinal_suffix(word)?..end;
            let done = p
                .run_ranges()
                .filter(|(r, _)| r.start < range.end && range.start < r.end)
                .all(|(_, c)| c.vert_align == Some(VertAlign::Superscript));
            (!done).then_some(Edit::Superscript(range))
        })
        .collect()
}

/// A whole word "1/2", "1/4" or "3/4" becomes its fraction character.
fn fractions(p: &Paragraph) -> Vec<Edit> {
    words(&p.text)
        .into_iter()
        .filter(|(_, word)| FRACTIONS.contains(word))
        .filter_map(|(start, word)| {
            let (_, to) = AUTOCORRECT.iter().find(|(from, _)| *from == word)?;
            Some(Edit::Text(start..start + word.len(), (*to).to_owned()))
        })
        .collect()
}

/// One scan from the start: " -- " and " - " between words become an en dash, "--" between two words an em dash.
fn dashes(p: &Paragraph) -> Vec<Edit> {
    let text = p.text.as_str();
    let solid = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    let before = |i: usize| text.get(..i).and_then(|t| t.chars().next_back());
    let after = |i: usize| text.get(i..).and_then(|t| t.chars().next());
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(rest) = text.get(i..).filter(|r| !r.is_empty()) {
        let spaced = [(" -- ", 2), (" - ", 1)]
            .into_iter()
            .find(|(m, _)| rest.starts_with(m) && solid(before(i)) && solid(after(i + m.len())));
        if let Some((mark, dashes)) = spaced {
            out.push(Edit::Text(i + 1..i + 1 + dashes, "\u{2013}".into()));
            i += mark.len();
        } else if rest.starts_with("--") && solid(before(i)) && solid(after(i + 2)) {
            out.push(Edit::Text(i..i + 2, "\u{2014}".into()));
            i += 2;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// `*bold*` and `_italic_` spans, each ending at a mark, in order; a span overlapping one kept before is left.
fn emphasis(p: &Paragraph) -> Vec<Edit> {
    let mut out = Vec::new();
    let mut last_close = None;
    for (i, c) in p.text.char_indices() {
        if c != '*' && c != '_' {
            continue;
        }
        let Some((open, close, bold)) = p.text.get(..=i).and_then(emphasis_span) else {
            continue;
        };
        if last_close.is_some_and(|end| open <= end) || !live(p, &(open..close + 1)) {
            continue;
        }
        last_close = Some(close);
        out.push(Edit::Emphasis { open, close, bold });
    }
    out
}

/// Web addresses not linked yet become links, trailing punctuation outside.
fn links(p: &Paragraph) -> Vec<Edit> {
    words(&p.text)
        .into_iter()
        .filter(|(start, _)| p.props_of_char(*start).link.is_none())
        .filter_map(|(start, word)| {
            let (len, href) = link_target(word)?;
            Some(Edit::Link(start..start + len, href))
        })
        .collect()
}

/// The replace rules over every body paragraph outside a code block, each planning on the text the rules before it left and
/// applying its changes from the paragraph's end backwards; the count of changes made. In the `locked` paragraphs an edit
/// that touches locked content is left out.
fn replace(
    s: &mut Session,
    ac: &AutoCorrectPrefs,
    held: &[Path],
    locked: &[Path],
) -> Result<usize, CmdError> {
    // Formatting limited to the document's styles allows no direct bold or italic.
    let styles_only = crate::cmd::protect::enforced(&s.doc) && s.doc.settings.protect_formatting;
    let rules: [(bool, fn(&Paragraph) -> Vec<Edit>); 6] = [
        (ac.format_quotes, quotes),
        (ac.format_ordinals, ordinals),
        (ac.format_fractions, fractions),
        (ac.format_dashes, dashes),
        (ac.format_bold_italic && !styles_only, emphasis),
        (ac.format_links, links),
    ];
    let mut count = 0;
    for path in s.doc.para_paths(StoryRef::Body) {
        if held.contains(&path) || crate::cmd::container::in_code_at(&s.doc, StoryRef::Body, &path)
        {
            continue;
        }
        for (on, plan) in rules {
            let Some(p) = s.doc.para(StoryRef::Body, &path).filter(|_| on) else {
                continue;
            };
            let mut edits = plan(p);
            let guarded = locked.contains(&path);
            edits.retain(|e| {
                live(p, &e.range()) && !(guarded && touches_locked(&s.doc, &path, &e.range()))
            });
            count += edits.len();
            for edit in edits.into_iter().rev() {
                apply(s, &path, edit)?;
            }
        }
    }
    Ok(count)
}

fn apply(s: &mut Session, path: &Path, edit: Edit) -> Result<(), CmdError> {
    let at = |off| Pos {
        story: StoryRef::Body,
        path: path.clone(),
        off,
    };
    match edit {
        Edit::Text(range, text) if s.doc.settings.track_changes => {
            s.sel = Selection {
                anchor: at(range.start),
                focus: at(range.end),
            };
            s.pending = None;
            crate::cmd::type_text(s, &text)
        }
        Edit::Text(range, text) => {
            let p = s.doc.para_mut(StoryRef::Body, path)?;
            // The new text takes the formatting of the first character it replaces.
            let props = p.props_of_char(range.start).clone().without_symbol();
            p.delete(range.start, range.end)?;
            p.insert_text(range.start, &text, &props)?;
            Ok(())
        }
        Edit::Superscript(range) => {
            Ok(s.doc.format_range(&at(range.start), &at(range.end), &|c| {
                c.vert_align = Some(VertAlign::Superscript)
            })?)
        }
        Edit::Link(range, href) => link_range(s, &at(range.start), &at(range.end), &href),
        Edit::Emphasis { open, close, bold } => {
            let len = |s: &Session| s.doc.para(StoryRef::Body, path).map_or(0, Paragraph::len);
            remove(s, path, close..close + 1)?;
            let before = len(s);
            remove(s, path, open..open + 1)?;
            // The opening mark is gone (one byte) or stays marked deleted (none).
            let gone = before - len(s);
            Ok(s.doc
                .format_range(&at(open + 1 - gone), &at(close - gone), &|c| {
                    if bold {
                        c.bold = Some(true);
                        c.bold_cs = Some(true);
                    } else {
                        c.italic = Some(true);
                        c.italic_cs = Some(true);
                    }
                })?)
        }
    }
}

#[cfg(test)]
mod tests {
    use ew_doc::para::OBJ;
    use ew_doc::props::VertAlign;
    use ew_doc::{Paragraph, Path, Pos, StoryRef};
    use serde_json::{Value, json};

    use crate::{Selection, Session};

    /// A heading line, a long body line, two bullets, two numbers and a closing line.
    const LINES: &str = "Overview\nThis paragraph has more than six words in it.\n* first\n* second\n1. one\n2. two\nThanks";
    /// One change for each replace rule: two quotes, an ordinal, a dash, a fraction, a bold span and a web address.
    const MIXED: &str = "He said \"go\" on the 1st -- at 1/2 past *noon* see www.example.com.";

    fn session(text: &str) -> Session {
        Session::new(ew_doc::Document::from_text(text))
    }

    fn run(s: &mut Session, id: &str, args: Value) -> Value {
        s.run(id, &args).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn autoformat(s: &mut Session) -> Value {
        run(s, "autoformat.document", json!({}))
    }

    fn para(s: &Session, i: usize) -> &Paragraph {
        s.doc
            .para(StoryRef::Body, &Path::top(i))
            .expect("a paragraph")
    }

    fn style(s: &Session, i: usize) -> Option<String> {
        para(s, i).props.style.clone()
    }

    fn num(s: &Session, i: usize) -> Option<u32> {
        para(s, i).props.numbering.map(|n| n.num)
    }

    fn texts(s: &Session) -> String {
        (0..s.doc.body.len())
            .map(|i| para(s, i).text.clone())
            .collect::<Vec<String>>()
            .join("\n")
    }

    #[test]
    fn short_lines_become_headings_marks_lists_and_the_rest_body_text_in_one_undo_step() {
        let mut s = session(LINES);
        let before: Vec<Option<String>> = (0..7).map(|i| style(&s, i)).collect();
        assert_eq!(
            autoformat(&mut s),
            json!({"headings": 1, "lists": 4, "body": 2, "replaced": 0}),
            "the counts"
        );
        assert_eq!(style(&s, 0).as_deref(), Some("Heading1"), "Overview");
        for i in [2, 3] {
            assert_eq!(
                style(&s, i).as_deref(),
                Some("ListParagraph"),
                "paragraph {i}"
            );
        }
        assert_eq!(
            (para(&s, 2).text.as_str(), para(&s, 3).text.as_str()),
            ("first", "second"),
            "the bullets lost their marks"
        );
        assert!(
            num(&s, 2).is_some() && num(&s, 2) == num(&s, 3),
            "the bullets are one list"
        );
        assert!(
            num(&s, 4).is_some() && num(&s, 4) == num(&s, 5),
            "the numbers are one list"
        );
        assert_ne!(num(&s, 2), num(&s, 4), "bullets and numbers are two lists");
        let body = crate::cmd::para::ensure_style(&mut s, "Body Text").expect("Body Text");
        for i in [1, 6] {
            assert_eq!(style(&s, i), Some(body.clone()), "paragraph {i}");
        }
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(texts(&s), LINES, "one undo gives the text back");
        let after: Vec<Option<String>> = (0..7).map(|i| style(&s, i)).collect();
        assert_eq!(after, before, "one undo gives every style back");
    }

    #[test]
    fn the_heading_and_body_text_options_turned_off_leave_those_paragraphs() {
        let mut s = session(LINES);
        let before = style(&s, 0);
        run(
            &mut s,
            "tools.autocorrect",
            json!({"formatHeadings": false, "formatOtherStyles": false}),
        );
        let counts = autoformat(&mut s);
        assert_eq!(
            (&counts["headings"], &counts["body"]),
            (&json!(0), &json!(0)),
            "{counts}"
        );
        assert_eq!(style(&s, 0), before, "Overview keeps its style");
    }

    #[test]
    fn a_line_that_starts_with_a_mark_is_a_list_item_and_never_a_heading() {
        let mut s = session("* first\nThis paragraph has more than six words in it.");
        autoformat(&mut s);
        assert!(num(&s, 0).is_some(), "a bullet list item");
        assert_eq!(para(&s, 0).text, "first", "its mark is gone");
        assert_ne!(style(&s, 0).as_deref(), Some("Heading1"), "not a heading");
    }

    #[test]
    fn later_numbers_join_the_list_and_a_letter_after_a_is_no_mark() {
        let mut s =
            session("1. one\n12. twelve\nb. bee\nThis paragraph has more than six words in it.");
        autoformat(&mut s);
        assert!(
            num(&s, 0).is_some() && num(&s, 0) == num(&s, 1),
            "one numbered list"
        );
        assert_eq!(para(&s, 2).text, "b. bee", "b. is no mark");
        assert_eq!(num(&s, 2), None, "b. bee is not numbered");
    }

    /// Each body paragraph's shown list label, "" for one in no list.
    fn labels(s: &Session) -> Vec<String> {
        let mut counters = ew_doc::numbering::Counters::default();
        (0..s.doc.body.len())
            .map(|i| {
                para(s, i)
                    .props
                    .numbering
                    .and_then(|n| counters.next_label(&s.doc.numbering, n.num, n.level))
                    .map(|(label, _)| label)
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn the_typed_numbers_stay_across_the_paragraphs_between_them() {
        let mut s = session(
            "1. Introduction\nThis paragraph has more than six words in it.\n2. Method\nThis paragraph has more than six words in it too.\n1. Again",
        );
        autoformat(&mut s);
        assert_eq!(labels(&s), ["1.", "", "2.", "", "1."]);
    }

    #[test]
    fn a_list_starts_at_its_first_typed_number() {
        let mut s = session("5. five\n6. six\nThis paragraph has more than six words in it.");
        autoformat(&mut s);
        assert_eq!(labels(&s), ["5.", "6.", ""]);
    }

    #[test]
    fn under_track_changes_the_marks_are_deleted_tracked_and_the_styles_are_formatting_changes() {
        let mut s = session(LINES);
        s.doc.settings.track_changes = true;
        autoformat(&mut s);
        let item = para(&s, 2);
        assert!(item.text.starts_with("* "), "the mark stays, deleted");
        assert!(
            item.props_at(0).del.is_some(),
            "the mark is a tracked deletion"
        );
        assert!(item.props.numbering.is_some(), "a list item");
        assert_eq!(style(&s, 0).as_deref(), Some("Heading1"), "Overview");
        assert!(
            para(&s, 0).props.fmt_change.is_some(),
            "the heading is a formatting change"
        );
    }

    #[test]
    fn preserve_styles_keeps_a_styled_paragraph_and_off_lets_it_become_a_heading() {
        for (preserve, want) in [(true, "Quote"), (false, "Heading1")] {
            let mut s = session("Summary\nThis paragraph has more than six words in it.");
            let quote = crate::cmd::para::ensure_style(&mut s, "Quote").expect("Quote");
            s.doc
                .para_mut(StoryRef::Body, &Path::top(0))
                .expect("paragraph 0")
                .props
                .style = Some(quote.clone());
            run(
                &mut s,
                "tools.autocorrect",
                json!({ "formatPreserveStyles": preserve }),
            );
            autoformat(&mut s);
            let want = if preserve { quote } else { want.to_owned() };
            assert_eq!(style(&s, 0), Some(want), "preserve {preserve}");
        }
    }

    /// AutoFormat Now on `text`, with option `off` turned off first.
    fn replaced_with(text: &str, off: Option<&str>) -> (Session, Value) {
        let mut s = session(text);
        if let Some(flag) = off {
            run(&mut s, "tools.autocorrect", json!({ flag: false }));
        }
        let counts = autoformat(&mut s);
        (s, counts)
    }

    #[test]
    fn each_replace_rule_makes_its_own_change_and_its_option_leaves_it_out() {
        let (s, counts) = replaced_with(MIXED, None);
        let p = para(&s, 0);
        assert_eq!(
            p.text,
            "He said \u{201C}go\u{201D} on the 1st \u{2013} at \u{00BD} past noon see www.example.com.",
            "the text"
        );
        assert_eq!(counts["replaced"], json!(7), "{counts}");
        let st = p.text.find("1st").expect("1st") + 1;
        for off in [st, st + 1] {
            assert_eq!(
                p.props_of_char(off).vert_align,
                Some(VertAlign::Superscript),
                "st is superscript"
            );
        }
        let noon = p.text.find("noon").expect("noon");
        for off in noon..noon + 4 {
            assert_eq!(p.props_of_char(off).bold, Some(true), "noon is bold");
        }
        let www = p.text.find("www.").expect("www.");
        for off in [www, www + 14] {
            let c = p.props_of_char(off);
            assert_eq!(
                c.link.as_deref(),
                Some("http://www.example.com"),
                "the address links"
            );
            assert_eq!(c.style.as_deref(), Some("Hyperlink"), "Hyperlink");
        }
        assert_eq!(
            p.props_of_char(www + 15).link,
            None,
            "the full stop stays outside"
        );
        let left_out: [(&str, u64, fn(&Paragraph) -> bool); 6] = [
            ("formatQuotes", 2, |p| p.text.contains("\"go\"")),
            ("formatOrdinals", 1, |p| {
                p.runs.iter().all(|r| r.props.vert_align.is_none())
            }),
            ("formatFractions", 1, |p| p.text.contains("1/2")),
            ("formatDashes", 1, |p| p.text.contains(" -- ")),
            ("formatBoldItalic", 1, |p| p.text.contains("*noon*")),
            ("formatLinks", 1, |p| {
                p.runs.iter().all(|r| r.props.link.is_none())
            }),
        ];
        for (flag, count, kept) in left_out {
            let (s, counts) = replaced_with(MIXED, Some(flag));
            assert_eq!(counts["replaced"], json!(7 - count), "{flag}: {counts}");
            assert!(kept(para(&s, 0)), "{flag} leaves its change out");
        }
    }

    /// A rich text control locked against editing keeps its text as typed (Change Case's rule, `controls::check_edit`), and the
    /// paragraph after it is formatted, with Track Changes off and on.
    #[test]
    fn a_locked_control_keeps_its_text_and_the_rest_is_formatted() {
        for track in [false, true] {
            let mut s = session("He said \"go\" -- now\nShe said \"stop\" -- then");
            run(&mut s, "edit.find", json!({"text": "\"go\" -- now"}));
            lock_selection(&mut s, track);
            autoformat(&mut s);
            let shown = |i: usize| para(&s, i).text.replace(OBJ, "");
            assert_eq!(
                shown(0),
                "He said \"go\" -- now",
                "track {track}: the locked text"
            );
            assert!(
                !para(&s, 0)
                    .run_ranges()
                    .any(|(_, c)| c.ins.is_some() || c.del.is_some()),
                "track {track}: a tracked change in the locked paragraph"
            );
            let changed = para(&s, 1)
                .run_ranges()
                .any(|(_, c)| c.ins.is_some() || c.del.is_some());
            if track {
                assert!(changed, "the next paragraph holds tracked changes");
            } else {
                assert!(
                    !shown(1).contains('"') && !shown(1).contains("--"),
                    "the next paragraph is formatted: {}",
                    shown(1)
                );
            }
        }
    }

    /// Locks the rich text control made over the selection against editing, then turns Track Changes on when `track`.
    fn lock_selection(s: &mut Session, track: bool) {
        run(s, "developer.richText", json!({"tag": "locked"}));
        run(
            s,
            "developer.properties",
            json!({"control": "locked", "lockEdit": true}),
        );
        if track {
            run(s, "review.trackChanges", json!({"value": true}));
        }
    }

    #[test]
    fn a_paragraph_holding_a_locked_control_takes_its_rule() {
        for track in [false, true] {
            let mut s = session("1. Name: Ann\nShe said \"stop\" -- then and more words here");
            run(&mut s, "edit.find", json!({"text": "Ann"}));
            lock_selection(&mut s, track);
            autoformat(&mut s);
            assert!(num(&s, 0).is_some(), "track {track}: a list item");
            let shown = para(&s, 0).text.replace(OBJ, "");
            if track {
                assert_eq!(shown, "1. Name: Ann", "the mark stays, deleted");
                assert!(
                    para(&s, 0).props_at(0).del.is_some(),
                    "the mark is a tracked deletion"
                );
            } else {
                assert_eq!(shown, "Name: Ann", "the mark is gone");
            }
        }
    }

    /// The control spans two paragraphs, so the second's list mark lies inside its locked content.
    #[test]
    fn a_locked_list_mark_stays() {
        for track in [false, true] {
            let mut s = session("1. Kept\n2. Also\nShe said \"stop\" -- then");
            let at = |i: usize, off: usize| Pos {
                story: StoryRef::Body,
                path: Path::top(i),
                off,
            };
            s.sel = Selection {
                anchor: at(0, 0),
                focus: at(1, "2. Also".len()),
            };
            lock_selection(&mut s, track);
            autoformat(&mut s);
            for (i, typed) in [(0, "1. Kept"), (1, "2. Also")] {
                assert_eq!(
                    para(&s, i).text.replace(OBJ, ""),
                    typed,
                    "track {track}: paragraph {i}"
                );
                assert_eq!(
                    num(&s, i),
                    None,
                    "track {track}: paragraph {i} is no list item"
                );
            }
            let next = para(&s, 2);
            if track {
                assert!(
                    next.run_ranges().any(|(_, c)| c.del.is_some()),
                    "the next paragraph holds tracked changes"
                );
            } else {
                assert!(!next.text.contains('"'), "the next paragraph is formatted");
            }
        }
    }

    #[test]
    fn a_quote_inside_a_bold_span_is_turned_first() {
        let (s, counts) = replaced_with("*say \"hi\" now*", None);
        let p = para(&s, 0);
        assert_eq!(p.text, "say \u{201C}hi\u{201D} now", "the text");
        assert!(
            p.runs.iter().all(|r| r.props.bold == Some(true)),
            "all of it is bold"
        );
        assert_eq!(counts["replaced"], json!(3), "{counts}");
    }
}
