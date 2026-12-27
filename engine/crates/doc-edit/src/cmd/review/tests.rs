use ew_doc::Document;
use ew_doc_layout::display::{DisplayOptions, Draw, page_display};
use serde_json::json;

use crate::Session;

/// What the first page draws with the session's Track Changes Options.
fn draws(s: &mut Session) -> (Vec<Draw>, f32) {
    let l = s.layout();
    let page = &l.pages[0];
    let opts = DisplayOptions {
        revisions: s.prefs.markup.clone(),
        ..Default::default()
    };
    (page_display(&s.doc, page, &opts), page.body.x)
}

fn glyph_colors(d: &[Draw]) -> Vec<(ew_doc::Rgb, bool)> {
    d.iter()
        .filter_map(|x| {
            if let Draw::Glyphs {
                color, synth_bold, ..
            } = x
            {
                Some((*color, *synth_bold))
            } else {
                None
            }
        })
        .collect()
}

fn lines(d: &[Draw]) -> Vec<(f32, f32, f32, f32)> {
    d.iter()
        .filter_map(|x| {
            if let Draw::Line { x0, y0, x1, y1, .. } = x {
                Some((*x0, *y0, *x1, *y1))
            } else {
                None
            }
        })
        .collect()
}

/// #328: Track Changes Options change how an insertion and a deletion are drawn, the bar
/// beside changed lines, and whether deletions take room.
#[test]
fn tracking_options_change_how_revisions_are_drawn() {
    let mut s = Session::new(Document::new());
    // No proofing squiggles among the lines.
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "keep gone"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "new "})).unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 9}, "focus": {"block": 0, "off": 13}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();

    // Defaults: underlined insertion and struck deletion in the author's colour, a bar left of
    // the text.
    let (d, body_x) = draws(&mut s);
    let bars: Vec<_> = lines(&d)
        .into_iter()
        .filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x)
        .collect();
    assert_eq!(
        bars.len(),
        1,
        "one changed line, one bar in the left margin"
    );
    let horizontal = lines(&d)
        .into_iter()
        .filter(|(_, y0, _, y1)| y0 == y1)
        .count();
    assert_eq!(
        horizontal,
        2,
        "an underline and a strikethrough: {:?}",
        lines(&d)
    );
    let author = glyph_colors(&d)
        .iter()
        .filter(|(c, _)| *c != ew_doc::Rgb::BLACK)
        .count();
    assert!(author >= 2, "insertion and deletion in the author's colour");

    // Bold, fixed-colour insertions; hidden deletions; no bars.
    let r = s
        .run(
            "review.trackingOptions",
            &json!({"insertMark": "bold", "insertColor": "00AA00", "deleteMark": "hidden", "changedLines": "none", "balloons": "inline"}),
        )
        .unwrap();
    assert_eq!(
        (
            r["insertMark"].as_str(),
            r["deleteColor"].as_str(),
            r["balloons"].as_str()
        ),
        (Some("bold"), Some("byAuthor"), Some("inline"))
    );
    let (d, _) = draws(&mut s);
    assert!(
        lines(&d).is_empty(),
        "no underline, no strikethrough, no bar: {:?}",
        lines(&d)
    );
    assert!(
        glyph_colors(&d).contains(&(ew_doc::Rgb(0, 0xaa, 0), true)),
        "a bold green insertion"
    );
    let text: String = d
        .iter()
        .filter_map(|x| {
            if let Draw::Glyphs { text, .. } = x {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect();
    assert!(
        !text.contains("gone"),
        "the deletion takes no room: {text:?}"
    );

    // Unknown choices are refused; reading changes nothing.
    assert!(
        s.run("review.trackingOptions", &json!({"deleteMark": "sparkles"}))
            .is_err()
    );
    assert_eq!(
        s.run("review.trackingOptions", &json!({})).unwrap()["insertColor"],
        "00AA00"
    );
}

/// #1055: comments show in the margin as in Word unless the option says otherwise.
#[test]
fn comment_display_defaults_to_margin_and_is_validated() {
    let mut s = Session::new(ew_doc::Document::new());
    assert_eq!(
        s.run("review.trackingOptions", &json!({})).unwrap()["commentDisplay"],
        "margin"
    );
    assert_eq!(
        s.run(
            "review.trackingOptions",
            &json!({"commentDisplay": "selected"})
        )
        .unwrap()["commentDisplay"],
        "selected"
    );
    assert_eq!(
        s.run("review.trackingOptions", &json!({})).unwrap()["commentDisplay"],
        "selected"
    );
    assert!(
        s.run(
            "review.trackingOptions",
            &json!({"commentDisplay": "never"})
        )
        .is_err()
    );
    assert_eq!(
        s.run(
            "review.trackingOptions",
            &json!({"commentDisplay": "margin"})
        )
        .unwrap()["commentDisplay"],
        "margin"
    );
}

/// Gap #5 (Track Changes Options › Moves): moved text is drawn with the Moved from / Moved
/// to marks and colours, by default green with a double strikethrough where it was and a
/// double underline where it went.
#[test]
fn move_marks_and_colours_change_how_moved_text_is_drawn() {
    use ew_doc::Rgb;
    use ew_doc_layout::display::{MOVE_COLOR, Stroke};
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run(
        "document.setText",
        &json!({"text": "First one.\nSecond one.\nThird one."}),
    )
    .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}}),
    )
    .unwrap();
    s.run("edit.cut", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": {"block": 0, "off": 0}}))
        .unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    // Horizontal lines (underlines, strikethroughs) with their colour and stroke.
    let strokes = |d: &[Draw]| -> Vec<(Rgb, Stroke)> {
        d.iter()
            .filter_map(|x| {
                if let Draw::Line {
                    y0,
                    y1,
                    color,
                    stroke,
                    ..
                } = x
                {
                    (y0 == y1).then_some((*color, *stroke))
                } else {
                    None
                }
            })
            .collect()
    };

    let r = s.run("review.trackingOptions", &json!({})).unwrap();
    assert_eq!(
        (
            r["moveFromMark"].as_str(),
            r["moveFromColor"].as_str(),
            r["moveToMark"].as_str(),
            r["moveToColor"].as_str()
        ),
        (
            Some("doubleStrikethrough"),
            Some(MOVE_COLOR.hex().as_str()),
            Some("doubleUnderline"),
            Some(MOVE_COLOR.hex().as_str())
        ),
    );
    let (d, _) = draws(&mut s);
    let st = strokes(&d);
    assert_eq!(
        st.iter()
            .filter(|(c, k)| *c == MOVE_COLOR && *k == Stroke::Double)
            .count(),
        2,
        "green double underline and strikethrough: {st:?}"
    );
    assert!(glyph_colors(&d).contains(&(MOVE_COLOR, false)));

    // Red single strikethrough where it was; bold blue where it went.
    let r = s
        .run(
            "review.trackingOptions",
            &json!({"moveFromMark": "strikethrough", "moveFromColor": "FF0000", "moveToMark": "bold", "moveToColor": "0000FF"}),
        )
        .unwrap();
    assert_eq!(
        (r["moveFromMark"].as_str(), r["moveToColor"].as_str()),
        (Some("strikethrough"), Some("0000FF"))
    );
    let (d, _) = draws(&mut s);
    let st = strokes(&d);
    assert_eq!(
        st,
        vec![(Rgb(0xff, 0, 0), Stroke::Solid)],
        "only a red strikethrough is left"
    );
    let g = glyph_colors(&d);
    assert!(
        g.contains(&(Rgb(0, 0, 0xff), true)) && g.contains(&(Rgb(0xff, 0, 0), false)),
        "{g:?}"
    );
    assert!(!g.iter().any(|(c, _)| *c == MOVE_COLOR), "{g:?}");

    // By author: the insertion and deletion colour of the author.
    s.run(
        "review.trackingOptions",
        &json!({"moveToColor": "byAuthor"}),
    )
    .unwrap();
    let (d, _) = draws(&mut s);
    let author = ew_doc_layout::display::revision_color(0);
    assert!(
        glyph_colors(&d).contains(&(author, true)),
        "{:?}",
        glyph_colors(&d)
    );

    // Unknown choices are refused.
    assert!(
        s.run("review.trackingOptions", &json!({"moveToMark": "sparkles"}))
            .is_err()
    );
    assert!(
        s.run("review.trackingOptions", &json!({"moveFromColor": "green"}))
            .is_err()
    );
}

/// Three paragraphs; with Track Changes on, the second cut and pasted before the first, then
/// the Track Changes Options `opts` applied.
fn moved_with(opts: serde_json::Value) -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run(
        "document.setText",
        &json!({"text": "First one.\nSecond one.\nThird one."}),
    )
    .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}}),
    )
    .unwrap();
    s.run("edit.cut", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": {"block": 0, "off": 0}}))
        .unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    s.run("review.trackingOptions", &opts).unwrap();
    s
}

/// The caret at body paragraph `block`, offset `off`: (x, top).
fn caret_at(s: &mut Session, block: usize, off: usize) -> (f32, f32) {
    let c = s.layout().caret(&ew_doc::Pos::body(block, off)).unwrap();
    (c.x, c.top)
}

/// Review of gap #5: Moved from = Hidden takes the moved-away paragraph out of the layout,
/// as Hidden does for deletions: the text below closes up as if the move were accepted, the
/// caret can't land inside it, and nothing of it is drawn, not even its ¶.
#[test]
fn hidden_moved_from_text_takes_no_room() {
    let mut accepted = moved_with(json!({}));
    accepted.run("review.acceptAll", &json!({})).unwrap();
    let third_accepted = caret_at(&mut accepted, 2, 0).1;

    let mut s = moved_with(json!({"moveFromMark": "hidden"}));
    assert_eq!(
        s.doc.body.len(),
        4,
        "the moved-away paragraph is still in the document"
    );
    assert!(
        (caret_at(&mut s, 3, 0).1 - third_accepted).abs() < 0.01,
        "no blank line where it was"
    );
    // Inside it is the same place as its start and as the paragraph after it.
    assert_eq!(caret_at(&mut s, 2, 5), caret_at(&mut s, 2, 0));
    assert_eq!(caret_at(&mut s, 2, 0), caret_at(&mut s, 3, 0));
    let (d, _) = draws(&mut s);
    assert_eq!(
        glyph_text(&d).matches("Second").count(),
        1,
        "{:?}",
        glyph_text(&d)
    );
    // Formatting marks shown: one ¶ per visible paragraph.
    let l = s.layout();
    let opts = DisplayOptions {
        marks: true,
        revisions: s.prefs.markup.clone(),
        ..Default::default()
    };
    let d = page_display(&s.doc, &l.pages[0], &opts);
    assert_eq!(
        d.iter()
            .filter(|x| matches!(x, Draw::Mark { ch: '¶', .. }))
            .count(),
        3
    );
}

/// Each "Second" run drawn, in page order (the moved-to paragraph first, then the moved-from
/// one): (colour, bold, italic).
fn seconds(d: &[Draw]) -> Vec<(ew_doc::Rgb, bool, bool)> {
    d.iter()
        .filter_map(|x| match x {
            Draw::Glyphs {
                text,
                color,
                synth_bold,
                synth_italic,
                ..
            } if text.starts_with("Second") => Some((*color, *synth_bold, *synth_italic)),
            _ => None,
        })
        .collect()
}

/// Horizontal lines (underlines and strikethroughs): their strokes.
fn h_strokes(d: &[Draw]) -> Vec<ew_doc_layout::display::Stroke> {
    d.iter()
        .filter_map(|x| {
            if let Draw::Line { y0, y1, stroke, .. } = x {
                (y0 == y1).then_some(*stroke)
            } else {
                None
            }
        })
        .collect()
}

/// Change bars: vertical lines left of the body.
fn bars(d: &[Draw], body_x: f32) -> usize {
    lines(d)
        .into_iter()
        .filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x)
        .count()
}

/// Gap #5, Word for Mac 16.113.4: Moved to = (none) draws the moved text as
/// plain text, no mark and no colour, although the colour stays set; the change bar stays.
#[test]
fn moved_to_none_is_plain_text_with_its_change_bar() {
    use ew_doc_layout::display::{MOVE_COLOR, Stroke};
    let mut s = moved_with(json!({}));
    let (d, body_x) = draws(&mut s);
    let default_bars = bars(&d, body_x);
    assert!(default_bars > 0);
    let mut s = moved_with(json!({"moveToMark": "none"}));
    assert_eq!(
        s.run("review.trackingOptions", &json!({})).unwrap()["moveToColor"],
        MOVE_COLOR.hex()
    );
    let (d, body_x) = draws(&mut s);
    let sec = seconds(&d);
    assert_eq!(
        sec.first().map(|c| c.0),
        Some(ew_doc::Rgb::BLACK),
        "{sec:?}"
    );
    assert_eq!(
        sec.get(1).map(|c| c.0),
        Some(MOVE_COLOR),
        "the moved-from end keeps its colour"
    );
    assert_eq!(
        h_strokes(&d),
        vec![Stroke::Double],
        "only the moved-from strikethrough"
    );
    assert_eq!(bars(&d, body_x), default_bars, "the change bars stay");
}

/// Gap #5, Word for Mac 16.113.4: Deletions and Moved from offer (none), Bold, Italic and
/// Double underline too. Moved from (none) is plain text, as Moved to (none); an ordinary
/// deletion marked (none) keeps its colour.
#[test]
fn deletion_marks_none_bold_italic_and_double_underline() {
    use ew_doc_layout::display::{MOVE_COLOR, Stroke};
    let plain = json!({"moveToMark": "none", "moveToColor": "byAuthor"});
    let with = |extra: serde_json::Value| {
        let mut o = plain.clone();
        o.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        moved_with(o)
    };
    let mut s = with(json!({"moveFromMark": "none"}));
    let (d, _) = draws(&mut s);
    assert_eq!(
        seconds(&d).get(1).map(|c| c.0),
        Some(ew_doc::Rgb::BLACK),
        "{:?}",
        seconds(&d)
    );
    assert!(h_strokes(&d).is_empty(), "{:?}", h_strokes(&d));
    let mut s = with(json!({"moveFromMark": "bold"}));
    let (d, _) = draws(&mut s);
    assert_eq!(seconds(&d).get(1), Some(&(MOVE_COLOR, true, false)));
    assert!(h_strokes(&d).is_empty());
    let mut s = with(json!({"moveFromMark": "italic"}));
    let (d, _) = draws(&mut s);
    assert_eq!(seconds(&d).get(1), Some(&(MOVE_COLOR, false, true)));
    let mut s = with(json!({"moveFromMark": "doubleUnderline"}));
    let (d, _) = draws(&mut s);
    assert_eq!(h_strokes(&d), vec![Stroke::Double]);
    let r = s
        .run("review.trackingOptions", &json!({"deleteMark": "none"}))
        .unwrap();
    assert_eq!(
        (r["deleteMark"].as_str(), r["moveFromMark"].as_str()),
        (Some("none"), Some("doubleUnderline"))
    );

    // An ordinary deletion marked (none): no line, the author's colour.
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "keep gone"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 9}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run("review.trackingOptions", &json!({"deleteMark": "none"}))
        .unwrap();
    let (d, _) = draws(&mut s);
    assert!(h_strokes(&d).is_empty());
    let gone = d.iter().find_map(|x| {
        if let Draw::Glyphs { text, color, .. } = x {
            text.contains("gone").then_some(*color)
        } else {
            None
        }
    });
    assert_eq!(gone, Some(ew_doc_layout::display::revision_color(0)));
}

/// Review of gap #5: Deletions = Hidden hides deletions, not moved-away text, which follows
/// Moved from (left at its default: shown, green, double strikethrough) and keeps its room,
/// as in Word for Mac 16.113.4.
#[test]
fn hidden_deletions_leave_moved_from_text_shown() {
    use ew_doc_layout::display::{MOVE_COLOR, Stroke};
    let mut accepted = moved_with(json!({}));
    accepted.run("review.acceptAll", &json!({})).unwrap();
    let third_accepted = caret_at(&mut accepted, 2, 0).1;
    let mut s = moved_with(json!({"deleteMark": "hidden"}));
    assert!(
        caret_at(&mut s, 3, 0).1 > third_accepted + 1.0,
        "the moved-away paragraph keeps its line"
    );
    let (d, _) = draws(&mut s);
    assert_eq!(
        glyph_text(&d).matches("Second").count(),
        2,
        "{:?}",
        glyph_text(&d)
    );
    let struck = d.iter().any(|x| matches!(x, Draw::Line { color, stroke: Stroke::Double, y0, y1, .. } if *color == MOVE_COLOR && y0 == y1));
    assert!(struck, "green double lines");
}

/// Gap #5: Track moves is a document setting (`w:doNotTrackMoves`): turning it off is one
/// undo step, and setting it to what it is adds none.
#[test]
fn track_moves_is_a_document_setting_with_one_undo_step() {
    let mut s = Session::new(Document::new());
    assert_eq!(
        s.run("review.trackingOptions", &json!({})).unwrap()["trackMoves"],
        true
    );
    assert!(s.doc.settings.track_moves);
    assert!(!s.can_undo());
    assert_eq!(
        s.run("review.trackingOptions", &json!({"trackMoves": true}))
            .unwrap()["trackMoves"],
        true
    );
    assert!(!s.can_undo(), "no change, no undo step");
    assert_eq!(
        s.run("review.trackingOptions", &json!({"trackMoves": false}))
            .unwrap()["trackMoves"],
        false
    );
    assert!(!s.doc.settings.track_moves && s.dirty);
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.doc.settings.track_moves);
    assert!(!s.can_undo());
    // A refused parameter changes nothing.
    assert!(
        s.run(
            "review.trackingOptions",
            &json!({"trackMoves": false, "moveToMark": "sparkles"})
        )
        .is_err()
    );
    assert!(s.doc.settings.track_moves);
    // Documents saved before the setting existed keep tracking moves.
    let old: ew_doc::Settings = serde_json::from_value(json!({"trackChanges": true})).unwrap();
    assert!(old.track_moves);
}

/// The comment's marks go into the text, so the selection moves with the text it was on.
#[test]
fn a_new_comment_keeps_the_selection_on_its_text() {
    use ew_doc::Pos;
    let typed = |text: &str, a: Pos, b: Pos| {
        let mut s = Session::new(ew_doc::Document::from_text(text));
        s.sel = crate::Selection {
            anchor: a,
            focus: b,
        };
        s.run("review.newComment", &json!({"text": "note"}))
            .unwrap();
        s.run("text.insert", &json!({"text": "X"})).unwrap();
        s.doc
            .plain_text(ew_doc::StoryRef::Body)
            .replace(ew_doc::para::OBJ, "")
            .trim_end()
            .to_string()
    };
    let at = Pos::body;
    assert_eq!(typed("Last line.", at(0, 0), at(0, 4)), "X line.");
    assert_eq!(
        typed("Last line.", at(0, 9), at(0, 5)),
        "Last X.",
        "selected backwards"
    );
    assert_eq!(
        typed("One two\nthree four", at(0, 4), at(1, 5)),
        "One X four",
        "over two paragraphs"
    );
    assert_eq!(
        typed("Last line.", at(0, 2), at(0, 2)),
        "LaXst line.",
        "a caret in a word"
    );
    assert_eq!(
        typed("Last  line.", at(0, 5), at(0, 5)),
        "Last X line.",
        "a caret after the space the commented word ends before"
    );
}

#[test]
fn deleting_a_comment_keeps_the_selection_on_its_text() {
    let mut s = Session::new(ew_doc::Document::from_text("Last line."));
    s.run("select.text", &json!({"text": "Last"})).unwrap();
    let id = s
        .run("review.newComment", &json!({"text": "note"}))
        .unwrap()["id"]
        .clone();
    s.run("select.text", &json!({"text": "line"})).unwrap();
    s.run("review.deleteComment", &json!({"id": id})).unwrap();
    s.run("text.insert", &json!({"text": "X"})).unwrap();
    assert_eq!(
        s.doc.plain_text(ew_doc::StoryRef::Body).trim_end(),
        "Last X."
    );
}

/// #1055: the caret's own comment is the one whose range holds it, not any in its paragraph.
#[test]
fn comment_range_at_caret_needs_the_caret_inside_the_range() {
    let mut s = Session::new(ew_doc::Document::from_text("one two three"));
    s.run("select.text", &json!({"text": "two"})).unwrap();
    let id = s
        .run("review.newComment", &json!({"text": "note"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    s.run("select.text", &json!({"text": "two"})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(
        super::comment_range_at_caret(&s),
        Some(id),
        "inside the commented text"
    );
    s.run("select.text", &json!({"text": "three"})).unwrap();
    assert_eq!(
        super::comment_range_at_caret(&s),
        None,
        "elsewhere in the paragraph"
    );
    assert_eq!(
        super::comment_at_caret(&s),
        Some(id),
        "the older lookup still falls back to the paragraph's comment"
    );
}

fn glyph_text(d: &[Draw]) -> String {
    d.iter()
        .filter_map(|x| {
            if let Draw::Glyphs { text, .. } = x {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect()
}

/// Show revisions in balloons: a tracked deletion leaves the text for a balloon at its place
/// and keeps its change bar; it comes back inline in the other modes and wherever no balloons
/// are shown (here the Comments pane, which changes the view without a relayout call).
#[test]
fn revisions_in_balloons_take_deletions_out_of_the_text() {
    use super::{DeletionBalloon, deletion_balloons};
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "keep gone stay"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 10}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();

    // The default (only comments and formatting in balloons): struck through inline.
    assert!(!s.revisions_in_balloons());
    let (d, _) = draws(&mut s);
    assert!(glyph_text(&d).contains("gone"), "{:?}", glyph_text(&d));

    s.run("review.trackingOptions", &json!({"balloons": "revisions"}))
        .unwrap();
    assert!(s.revisions_in_balloons());
    let (d, body_x) = draws(&mut s);
    assert!(
        !glyph_text(&d).contains("gone"),
        "the deletion left the text: {:?}",
        glyph_text(&d)
    );
    let horizontal = lines(&d)
        .into_iter()
        .filter(|(_, y0, _, y1)| y0 == y1)
        .count();
    assert_eq!(
        horizontal,
        0,
        "no strikethrough left behind: {:?}",
        lines(&d)
    );
    assert_eq!(
        lines(&d)
            .into_iter()
            .filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x)
            .count(),
        1,
        "the changed line keeps its bar"
    );
    let at = ew_doc::Pos::body(0, 5);
    assert_eq!(
        deletion_balloons(&s),
        vec![DeletionBalloon {
            at: at.clone(),
            author: "Ana".into(),
            text: "gone ".into()
        }]
    );
    // The balloon's anchor is where the deletion was: between "keep " and "stay".
    let l = s.layout();
    let (anchor, stay) = (
        l.caret(&at).unwrap().x,
        l.caret(&ew_doc::Pos::body(0, 10)).unwrap().x,
    );
    assert!(
        (anchor - stay).abs() < 0.01,
        "the deletion takes no room: {anchor} vs {stay}"
    );

    // No balloons beside the page while the Comments pane lists comments: inline again.
    s.run("view.commentsPane", &json!({"value": true})).unwrap();
    assert!(!s.revisions_in_balloons());
    assert!(glyph_text(&draws(&mut s).0).contains("gone"));
    s.run("view.commentsPane", &json!({"value": false}))
        .unwrap();
    assert!(!glyph_text(&draws(&mut s).0).contains("gone"));
    s.run("review.trackingOptions", &json!({"balloons": "inline"}))
        .unwrap();
    assert!(!s.revisions_in_balloons());
    assert!(glyph_text(&draws(&mut s).0).contains("gone"));
}

/// Deleted text running on across runs, separate deletions and a paragraph mark is one balloon
/// per author; a long deletion shows its start.
#[test]
fn deletion_balloons_join_runs_and_paragraph_marks_and_stay_short() {
    use super::{DELETION_TEXT_CHARS, deletion_balloons};
    let mut s = Session::new(Document::new());
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "one two\nthree four"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    // "two", then the paragraph mark and "three" in a second deletion: one balloon.
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 4}, "focus": {"block": 0, "off": 7}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 7}, "focus": {"block": 1, "off": 5}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();
    // Bo's deletion right after Ana's is a balloon of its own.
    s.author = "Bo".into();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 5}, "focus": {"block": 1, "off": 10}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();
    let b = deletion_balloons(&s);
    let got: Vec<(&str, &str)> = b
        .iter()
        .map(|d| (d.author.as_str(), d.text.as_str()))
        .collect();
    assert_eq!(got, vec![("Ana", "two¶three"), ("Bo", " four")]);
    assert_eq!(b[0].at, ew_doc::Pos::body(0, 4));

    // A deletion far longer than a balloon shows: its first characters and an ellipsis.
    let mut s = Session::new(Document::new());
    let long = "word ".repeat(400);
    s.run("document.setText", &json!({"text": long})).unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run("select.all", &json!({})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    let b = deletion_balloons(&s);
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].text.chars().count(), DELETION_TEXT_CHARS + 1);
    assert!(b[0].text.starts_with("word word") && b[0].text.ends_with('…'));
}

/// #404: the source of a move is a deletion revision with a move name. With revisions in
/// balloons it leaves the text like a deletion but has only its "Moved from" balloon, not a
/// "Deleted: …" one as well; a plain deletion right after it is a balloon of its own.
#[test]
fn a_moves_source_gets_no_deletion_balloon() {
    use super::{DeletionBalloon, deletion_balloons, has_deletions, move_changes};
    use ew_doc::Pos;
    let mut s = Session::new(Document::new());
    s.run(
        "document.setText",
        &json!({"text": "First one.\nSecond one.\nThird one."}),
    )
    .unwrap();
    s.run("file.setAuthor", &json!({"name": "Ana"})).unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    // The second paragraph, with its mark, cut and pasted before the first: a move.
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}}),
    )
    .unwrap();
    s.run("edit.cut", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": {"block": 0, "off": 0}}))
        .unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    s.run("review.trackingOptions", &json!({"balloons": "revisions"}))
        .unwrap();
    assert!(s.revisions_in_balloons());

    let ends: Vec<(Pos, bool)> = move_changes(&s)
        .into_iter()
        .map(|(at, _, from)| (at, from))
        .collect();
    assert_eq!(
        ends,
        vec![(Pos::body(0, 0), false), (Pos::body(2, 0), true)]
    );
    assert!(
        deletion_balloons(&s).is_empty(),
        "the move's source has its \"Moved from\" balloon only: {:?}",
        deletion_balloons(&s)
    );
    assert!(
        !has_deletions(&s.doc),
        "a move alone needs no deletion balloons"
    );
    assert_eq!(
        glyph_text(&draws(&mut s).0),
        "Second one.First one.Third one.",
        "the moved-away text left the text"
    );

    // "Third " deleted right where the moved-away paragraph ends: not joined to it.
    s.run(
        "select.range",
        &json!({"anchor": {"block": 3, "off": 0}, "focus": {"block": 3, "off": 6}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert!(has_deletions(&s.doc));
    assert_eq!(
        deletion_balloons(&s),
        vec![DeletionBalloon {
            at: Pos::body(3, 0),
            author: "Ana".into(),
            text: "Third ".into()
        }]
    );
    assert_eq!(
        move_changes(&s).len(),
        2,
        "the move keeps both its balloons"
    );
}

/// Revisions in balloons take deletions out of the body only, where their balloons are:
/// headers, footers, footnotes, endnotes and text boxes get no balloons, so their deletions
/// stay in the text, struck through, as in the other modes.
#[test]
fn deletions_outside_the_body_stay_inline_when_revisions_go_in_balloons() {
    use super::{DeletionBalloon, deletion_balloons};
    use ew_doc::{Path, Pos, StoryRef};
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "Body zeta keep"}))
        .unwrap();
    let part = |v: serde_json::Value, key: &str| StoryRef::Part(v[key].as_u64().unwrap() as u32);
    let header = part(
        s.run("insert.header", &json!({"text": "Head alpha"}))
            .unwrap(),
        "story",
    );
    s.run("insert.closeHeader", &json!({})).unwrap();
    let footer = part(
        s.run("insert.footer", &json!({"text": "Foot beta"}))
            .unwrap(),
        "story",
    );
    s.run("insert.closeHeader", &json!({})).unwrap();
    let in_body = json!({"pos": {"block": 0, "off": 4}});
    s.run("caret.set", &in_body).unwrap();
    let footnote = part(
        s.run("references.footnote", &json!({"text": "Note gamma"}))
            .unwrap(),
        "id",
    );
    s.run("caret.set", &in_body).unwrap();
    let endnote = part(
        s.run("references.endnote", &json!({"text": "End delta"}))
            .unwrap(),
        "id",
    );
    s.run("caret.set", &in_body).unwrap();
    let text_box = part(
        s.run("insert.textBox", &json!({"text": "Box epsilon"}))
            .unwrap(),
        "story",
    );

    // With Track Changes on, a word deleted in each story.
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    let words = [
        (StoryRef::Body, "zeta"),
        (header, "alpha"),
        (footer, "beta"),
        (footnote, "gamma"),
        (endnote, "delta"),
        (text_box, "epsilon"),
    ];
    for (story, word) in words {
        let at = s
            .doc
            .para(story, &Path::top(0))
            .and_then(|p| p.text.find(word))
            .unwrap();
        let pos = |off: usize| json!({"story": story, "path": [0], "off": off});
        s.run(
            "select.range",
            &json!({"anchor": pos(at), "focus": pos(at + word.len())}),
        )
        .unwrap();
        s.run("text.delete", &json!({})).unwrap();
        let p = s.doc.para(story, &Path::top(0)).unwrap();
        assert!(
            p.run_ranges()
                .any(|(r, c)| c.del.is_some() && p.text.get(r) == Some(word)),
            "{word} is a tracked deletion"
        );
    }
    let struck = |d: &[Draw]| {
        lines(d)
            .into_iter()
            .filter(|(_, y0, _, y1)| y0 == y1)
            .count()
    };

    // Comments and formatting in balloons: every deletion struck through where it was.
    let (d, _) = draws(&mut s);
    let text = glyph_text(&d);
    for (_, word) in words {
        assert!(text.contains(word), "{word} in {text:?}");
    }
    let all_struck = struck(&d);

    // Revisions in balloons: only the body's deletion leaves the text, for its balloon.
    s.run("review.trackingOptions", &json!({"balloons": "revisions"}))
        .unwrap();
    assert!(s.revisions_in_balloons());
    let (d, _) = draws(&mut s);
    let text = glyph_text(&d);
    assert!(
        !text.contains("zeta"),
        "the body's deletion left the text: {text:?}"
    );
    for (_, word) in &words[1..] {
        assert!(text.contains(word), "{word} stays inline: {text:?}");
    }
    assert_eq!(
        struck(&d),
        all_struck - 1,
        "the other deletions stay struck through"
    );
    // Its balloon is the only one: the notes' and text box's objects sit before "zeta".
    let at = s
        .doc
        .para(StoryRef::Body, &Path::top(0))
        .and_then(|p| p.text.find("zeta"))
        .unwrap();
    assert_eq!(
        deletion_balloons(&s),
        vec![DeletionBalloon {
            at: Pos::body(0, at),
            author: "Ana".into(),
            text: "zeta".into()
        }]
    );
}

fn body_para(s: &Session) -> &ew_doc::Paragraph {
    s.doc
        .para(ew_doc::StoryRef::Body, &ew_doc::Path::top(0))
        .unwrap()
}

/// A comment inside a tracked insertion splits it into several runs; Accept and Reject at the
/// caret resolve the whole insertion, not just the run around the caret.
#[test]
fn accept_and_reject_cover_a_change_split_by_a_comment() {
    for accept in [true, false] {
        let mut s = Session::new(Document::new());
        s.view.proofing = false;
        s.author = "Ana".into();
        s.run("review.trackChanges", &json!({"value": true}))
            .unwrap();
        s.run("text.insert", &json!({"text": "hello world"}))
            .unwrap();
        s.run(
            "select.range",
            &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 8}}),
        )
        .unwrap();
        s.run("review.newComment", &json!({"text": "note"}))
            .unwrap();
        assert!(
            body_para(&s).runs.len() > 3,
            "the comment anchors split the insertion"
        );
        s.run(
            "select.range",
            &json!({"anchor": {"block": 0, "off": 1}, "focus": {"block": 0, "off": 1}}),
        )
        .unwrap();
        s.run(
            if accept {
                "review.accept"
            } else {
                "review.reject"
            },
            &json!({}),
        )
        .unwrap();
        let p = body_para(&s);
        assert!(
            p.runs.iter().all(|r| r.props.ins.is_none()),
            "no tracked insertion is left"
        );
        // The comment's anchors are objects in the text; read past them.
        let shown: String = p.text.chars().filter(|c| *c != ew_doc::para::OBJ).collect();
        assert_eq!(shown.contains("hello"), accept, "{:?}", p.text);
    }
}

/// engine-compare-keep: the Reviewing pane lists a change split by a comment's anchors once, as Word does, and as Accept
/// and Reject at the caret treat it.
#[test]
fn a_change_split_by_a_comment_is_listed_once() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run("text.insert", &json!({"text": "hello world"}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 8}}),
    )
    .unwrap();
    s.run("review.newComment", &json!({"text": "note"}))
        .unwrap();
    let listed = s.run("review.changes", &json!({})).unwrap();
    let listed: Vec<(&str, &str)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["kind"].as_str().unwrap(), c["text"].as_str().unwrap()))
        .collect();
    assert_eq!(listed, vec![("insert", "hello world")]);
}

/// "one two three" with "new " typed at the start, "two " deleted and " end" typed at the end,
/// under Track Changes: three changes.
fn three_changes() -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "one two three"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "new "})).unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 12}}),
    )
    .unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " end"})).unwrap();
    s
}

fn change_spans(s: &mut Session) -> Vec<(String, u64, u64)> {
    let list = s.run("review.changes", &json!({})).unwrap();
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["kind"].as_str().unwrap().to_string(),
                c["start"]["off"].as_u64().unwrap(),
                c["end"]["off"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn selected(s: &Session) -> (usize, usize) {
    let (a, b) = s.sel.ordered();
    (a.off, b.off)
}

/// Accept and Move to Next, Reject and Move to Next: the change at the caret is resolved and
/// the next one is selected; without `next` the caret stays where the change was.
#[test]
fn accept_and_reject_can_move_to_the_next_change() {
    for (cmd, accept) in [("review.accept", true), ("review.reject", false)] {
        let mut s = three_changes();
        let before = change_spans(&mut s);
        assert_eq!(
            before.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
            ["insert", "delete", "insert"],
            "{cmd}"
        );
        s.run("caret.docStart", &json!({})).unwrap();
        s.run(cmd, &json!({"next": true})).unwrap();
        let after = change_spans(&mut s);
        assert_eq!(after.len(), 2, "{cmd}: the first insertion is resolved");
        assert_eq!(after[0].0, "delete", "{cmd}");
        let deletion = (after[0].1 as usize, after[0].2 as usize);
        assert_eq!(
            selected(&s),
            deletion,
            "{cmd}: the deletion is selected next"
        );
        assert_eq!(
            s.doc.plain_text(ew_doc::StoryRef::Body).starts_with("new "),
            accept,
            "{cmd}"
        );

        // Without `next`, the caret stays at the resolved change.
        let mut s = three_changes();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run(cmd, &json!({})).unwrap();
        assert_eq!(selected(&s), (0, 0), "{cmd}");
    }
}

/// With the caret on no change, Accept and Move to Next selects the next change without
/// resolving it, as Accept and Next Change do.
#[test]
fn accept_and_move_to_next_off_a_change_selects_it_unresolved() {
    let mut s = three_changes();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 5}}),
    )
    .unwrap();
    s.run("review.accept", &json!({"next": true})).unwrap();
    let after = change_spans(&mut s);
    assert_eq!(after.len(), 3, "nothing is resolved");
    assert_eq!(
        selected(&s),
        (after[1].1 as usize, after[1].2 as usize),
        "the deletion after the caret is selected"
    );
}

/// Accept and Reject are on while the document has a tracked change, wherever the caret is, and off once none is
/// left, though the records of the resolved changes stay (Word disables them then).
#[test]
fn accept_and_reject_are_on_while_a_change_is_left() {
    let mut s = Session::new(Document::from_text("Plain text."));
    for id in ["review.accept", "review.reject"] {
        assert_eq!(
            s.why_disabled(id),
            Some("this document has no tracked changes"),
            "{id}"
        );
    }
    let mut s3 = three_changes();
    s3.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 5}}),
    )
    .unwrap();
    for id in ["review.accept", "review.reject"] {
        assert_eq!(
            s3.why_disabled(id),
            None,
            "{id} with the caret off a change"
        );
    }
    // Each change in turn, never Accept All, which empties the records.
    for _ in 0..3 {
        s3.run("review.nextChange", &json!({})).unwrap();
        s3.run("review.accept", &json!({}))
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
    assert!(change_spans(&mut s3).is_empty());
    assert!(!s3.doc.revisions.is_empty(), "the records stay");
    for id in ["review.accept", "review.reject"] {
        assert_eq!(
            s3.why_disabled(id),
            Some("this document has no tracked changes"),
            "{id}"
        );
    }
    assert!(s.run("review.accept", &json!({})).is_err());
}

/// A tracked change only in a header, or only in a footnote, keeps Accept and Reject on, and Accept with the
/// caret in it resolves it (Next Change walks the body only, so the gate does not ask it).
#[test]
fn accept_is_on_for_a_change_only_outside_the_body() {
    use ew_doc::{Path, StoryRef};
    for story in ["header", "footnote"] {
        let mut s = Session::new(Document::new());
        s.view.proofing = false;
        s.run("document.setText", &json!({"text": "Body text"}))
            .unwrap();
        let made = if story == "header" {
            s.run("insert.header", &json!({"text": "Head alpha"}))
                .unwrap()["story"]
                .clone()
        } else {
            s.run("caret.set", &json!({"pos": {"block": 0, "off": 4}}))
                .unwrap();
            s.run("references.footnote", &json!({"text": "Note alpha"}))
                .unwrap()["id"]
                .clone()
        };
        let part = StoryRef::Part(made.as_u64().unwrap() as u32);
        s.run("review.trackChanges", &json!({"value": true}))
            .unwrap();
        let at = s
            .doc
            .para(part, &Path::top(0))
            .unwrap()
            .text
            .find("alpha")
            .unwrap();
        let pos = |off: usize| json!({"story": part, "path": [0], "off": off});
        s.run(
            "select.range",
            &json!({"anchor": pos(at), "focus": pos(at + 5)}),
        )
        .unwrap();
        s.run("text.delete", &json!({})).unwrap();
        for id in ["review.accept", "review.reject"] {
            assert_eq!(s.why_disabled(id), None, "{id} in the {story}");
        }
        s.run(
            "select.range",
            &json!({"anchor": pos(at + 2), "focus": pos(at + 2)}),
        )
        .unwrap();
        s.run("review.accept", &json!({}))
            .unwrap_or_else(|e| panic!("{story}: {e:?}"));
        let text = &s.doc.para(part, &Path::top(0)).unwrap().text;
        assert!(
            !text.contains("alpha"),
            "{story}: the deletion is accepted: {text}"
        );
        assert_eq!(
            s.why_disabled("review.accept"),
            Some("this document has no tracked changes"),
            "{story}"
        );
    }
}

/// Reject and Move to Next on the only text of a centered paragraph: the paragraph's formatting
/// change, now empty at the caret, is selected next, not the insertion after it.
#[test]
fn move_to_next_selects_a_change_left_at_the_caret() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "one\n\nthree"}))
        .unwrap();
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}}),
    )
    .unwrap();
    s.run("para.align", &json!({"value": "center"})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let before = change_spans(&mut s);
    assert_eq!(
        before.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
        ["format", "insert", "insert"],
        "{before:?}"
    );
    s.run(
        "select.range",
        &json!({"anchor": {"block": 1, "off": 1}, "focus": {"block": 1, "off": 1}}),
    )
    .unwrap();
    s.run("review.reject", &json!({"next": true})).unwrap();
    let after = change_spans(&mut s);
    assert_eq!(
        after.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
        ["format", "insert"],
        "{after:?}"
    );
    let (a, b) = s.sel.ordered();
    let at = (ew_doc::Path::top(1), 0);
    assert_eq!(
        ((a.path.clone(), a.off), (b.path.clone(), b.off)),
        (at.clone(), at),
        "the centering is selected"
    );
}

/// Accept All Changes and Stop Tracking, Reject All Changes and Stop Tracking: every change is
/// resolved and Track Changes is off; plain Accept All and Reject All leave it on.
#[test]
fn accept_and_reject_all_can_stop_tracking() {
    for cmd in ["review.acceptAll", "review.rejectAll"] {
        let mut s = three_changes();
        s.run(cmd, &json!({"stopTracking": true})).unwrap();
        assert!(change_spans(&mut s).is_empty(), "{cmd}");
        assert!(!s.doc.settings.track_changes, "{cmd}: Track Changes is off");
        s.run("edit.undo", &json!({})).unwrap();
        assert!(
            s.doc.settings.track_changes,
            "{cmd}: one undo step brings tracking and the changes back"
        );
        assert_eq!(change_spans(&mut s).len(), 3, "{cmd}");

        let mut s = three_changes();
        s.run(cmd, &json!({})).unwrap();
        assert!(change_spans(&mut s).is_empty(), "{cmd}");
        assert!(
            s.doc.settings.track_changes,
            "{cmd}: Track Changes stays on"
        );
    }
}

/// "plain words here" with "words" made bold, then 14 pt, and the paragraph centred, under
/// Track Changes by Ana.
fn formatted_while_tracking() -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "plain words here"}))
        .unwrap();
    // Untracked formatting is no revision.
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 12}, "focus": {"block": 0, "off": 16}}),
    )
    .unwrap();
    s.run("format.italic", &json!({})).unwrap();
    assert!(
        body_para(&s)
            .runs
            .iter()
            .all(|r| r.props.fmt_change.is_none())
    );
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}}),
    )
    .unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("format.size", &json!({"size": 14})).unwrap();
    s.run("para.alignCenter", &json!({})).unwrap();
    s
}

/// #41: formatting with Track Changes on records the formatting before the author's first
/// change; it's listed in the Reviewing Pane and marked by a bar beside the line.
#[test]
fn formatting_is_tracked_while_tracking_changes() {
    let mut s = formatted_while_tracking();
    let p = body_para(&s);
    let ch = p
        .props_of_char(6)
        .fmt_change
        .as_deref()
        .expect("a formatting change on \"words\"");
    assert_eq!(
        (ch.old.bold, ch.old.size),
        (None, None),
        "the formatting before the first change is kept"
    );
    let rev = &s.doc.revisions[&ch.rev];
    assert_eq!(
        (rev.kind, rev.author.as_str()),
        (ew_doc::RevisionKind::Format, "Ana")
    );
    assert!(p.props_of_char(0).fmt_change.is_none() && p.props_of_char(13).fmt_change.is_none());
    assert_eq!(
        p.props.fmt_change.as_deref().map(|c| c.old.align),
        Some(None)
    );

    let list = s.run("review.changes", &json!({})).unwrap();
    let desc: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "format")
        .filter_map(|c| c["description"].as_str())
        .collect();
    assert_eq!(
        desc,
        [
            "Formatted: Align: center",
            "Formatted: Bold, Bold cs, Size: 14, Size cs: 14"
        ],
        "{list:#}"
    );

    let (d, body_x) = draws(&mut s);
    let bars = lines(&d)
        .into_iter()
        .filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x)
        .count();
    assert_eq!(bars, 1, "one changed line, one bar");

    // Formatting changed back is no change any more.
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}}),
    )
    .unwrap();
    s.run("format.set", &json!({"props": {"bold": false}}))
        .unwrap();
    s.run("format.size", &json!({"size": 11})).unwrap();
    assert!(
        body_para(&s).props_of_char(6).fmt_change.is_some(),
        "explicit Not Bold and 11 pt differ from inherited"
    );
}

/// #41: rejecting restores the formatting before the change; accepting keeps the new
/// formatting and drops the record. Both find formatting changes at the caret too.
#[test]
fn formatting_changes_are_accepted_and_rejected() {
    let mut s = formatted_while_tracking();
    s.run("review.rejectAll", &json!({})).unwrap();
    let p = body_para(&s);
    let c = p.props_of_char(6);
    assert_eq!((c.bold, c.size, c.fmt_change.is_none()), (None, None, true));
    assert_eq!((p.props.align, p.props.fmt_change.is_none()), (None, true));
    assert_eq!(
        p.props_of_char(13).italic,
        Some(true),
        "untracked formatting stays"
    );

    s.run("edit.undo", &json!({})).unwrap();
    // Accept at the caret: just the run's change.
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 8}}),
    )
    .unwrap();
    s.run("review.accept", &json!({})).unwrap();
    let p = body_para(&s);
    assert_eq!(
        (
            p.props_of_char(6).bold,
            p.props_of_char(6).fmt_change.is_none()
        ),
        (Some(true), true)
    );
    assert!(
        p.props.fmt_change.is_some(),
        "the paragraph's change is still there"
    );
    s.run("review.acceptAll", &json!({})).unwrap();
    let p = body_para(&s);
    assert_eq!(
        (p.props.align, p.props.fmt_change.is_none()),
        (Some(ew_doc::props::Align::Center), true)
    );
    assert!(
        s.run("review.changes", &json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

/// Clearing formatting in the Style Inspector keeps pending formatting revisions.
#[test]
fn inspector_clear_keeps_formatting_changes() {
    let mut s = formatted_while_tracking();
    s.run("review.trackChanges", &json!({"value": false}))
        .unwrap();
    s.run(
        "styles.inspectorClear",
        &json!({"level": "paragraphFormatting"}),
    )
    .unwrap();
    assert!(
        body_para(&s).props.fmt_change.is_some(),
        "paragraph formatting change survives"
    );

    let mut s = formatted_while_tracking();
    s.run("review.trackChanges", &json!({"value": false}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}}),
    )
    .unwrap();
    s.run(
        "styles.inspectorClear",
        &json!({"level": "characterFormatting"}),
    )
    .unwrap();
    assert!(
        body_para(&s).props_of_char(6).fmt_change.is_some(),
        "character formatting change survives"
    );
}

const ANN: &str = "7c9e6679-7425-40de-944b-e07fc1f90ae7";

fn ann() -> Option<ew_doc::people::MemberId> {
    Some(serde_json::from_value(json!(ANN)).unwrap())
}

/// "plain words here" with "words" a mention of Ann, then made bold, under Track Changes when
/// `track`.
fn bold_mention(track: bool) -> Session {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "plain words here"}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}}),
    )
    .unwrap();
    s.run("format.set", &json!({"props": {"mention": ANN}}))
        .unwrap();
    if track {
        s.run("review.trackChanges", &json!({"value": true}))
            .unwrap();
    }
    s.run("format.bold", &json!({})).unwrap();
    let c = body_para(&s).props_of_char(6);
    assert_eq!(
        (c.bold, c.mention, c.fmt_change.is_some()),
        (Some(true), ann(), track)
    );
    s
}

#[test]
fn rejecting_a_format_change_keeps_a_mention() {
    let mut s = bold_mention(true);
    s.run("review.rejectAll", &json!({})).unwrap();
    let c = body_para(&s).props_of_char(6);
    assert_eq!(
        (c.bold, c.fmt_change.is_none(), c.mention),
        (None, true, ann())
    );
}

#[test]
fn removing_character_formatting_keeps_a_mention() {
    let mut s = bold_mention(false);
    s.run(
        "styles.inspectorClear",
        &json!({"level": "characterFormatting"}),
    )
    .unwrap();
    let c = body_para(&s).props_of_char(6);
    assert_eq!((c.bold, c.mention), (None, ann()));
}

/// Comment anchors left in any story (the body, headers, footers, notes and text boxes), with
/// the story each sits in.
fn anchors(s: &Session) -> Vec<(ew_doc::StoryRef, u32)> {
    use ew_doc::StoryRef;
    use ew_doc::para::InlineObject;
    let stories =
        std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)));
    let mut ids = Vec::new();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let p = s.doc.para(story, &path).unwrap();
            for o in p.object_offsets() {
                if let Some(InlineObject::CommentStart { id } | InlineObject::CommentEnd { id }) =
                    p.object_at(o)
                {
                    ids.push((story, *id));
                }
            }
        }
    }
    ids
}

/// #1345: deleting a comment anchored in a header removes its anchors there, not just in the
/// body; Undo brings the comment and its anchors back.
#[test]
fn deleting_a_header_comment_removes_its_anchors() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body text"}))
        .unwrap();
    let hdr = s
        .run("insert.header", &json!({"text": "Header text"}))
        .unwrap()["story"]
        .as_u64()
        .unwrap() as u32;
    s.run("select.all", &json!({})).unwrap();
    let id = s
        .run("review.newComment", &json!({"text": "in the header"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    let in_header = vec![(ew_doc::StoryRef::Part(hdr), id); 2];
    assert_eq!(anchors(&s), in_header, "both anchors sit in the header");
    s.run("review.deleteComment", &json!({"id": id})).unwrap();
    assert!(
        anchors(&s).is_empty(),
        "no anchor points at the deleted comment"
    );
    assert!(s.doc.comments.is_empty());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(anchors(&s), in_header);
    assert!(s.doc.comments.contains_key(&id));
}

/// #1345: deleting a comment deletes the whole thread below it, replies to replies included,
/// with their text parts; Undo restores all of them.
#[test]
fn deleting_a_comment_deletes_replies_to_replies() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "hello world"}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}}),
    )
    .unwrap();
    let root = s
        .run("review.newComment", &json!({"text": "root"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let reply = s
        .run("review.reply", &json!({"id": root, "text": "reply"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let nested = s
        .run(
            "review.reply",
            &json!({"id": reply, "text": "reply to reply"}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let parts = |s: &Session| s.doc.comments.values().map(|c| c.part).collect::<Vec<_>>();
    let before = parts(&s);
    let deleted = s.run("review.deleteComment", &json!({"id": root})).unwrap();
    assert_eq!(deleted["deleted"], json!([root, reply, nested]));
    assert!(
        s.doc.comments.is_empty(),
        "no reply is left without its parent: {:?}",
        s.doc.comments
    );
    assert!(
        before.iter().all(|p| !s.doc.parts.contains_key(p)),
        "the comments' text parts are gone"
    );
    assert!(anchors(&s).is_empty());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(
        s.doc
            .comments
            .keys()
            .map(|k| u64::from(*k))
            .collect::<Vec<_>>(),
        vec![root, reply, nested]
    );
    assert_eq!(parts(&s), before);
    assert_eq!(anchors(&s).len(), 2);
}

/// A parent cycle (possible in a hostile file) doesn't hang Delete; both comments go.
#[test]
fn deleting_a_comment_in_a_parent_cycle_ends() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "hello"}))
        .unwrap();
    s.run("select.all", &json!({})).unwrap();
    let a = s.run("review.newComment", &json!({"text": "a"})).unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    let b = s
        .run("review.reply", &json!({"id": a, "text": "b"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    s.doc.comments.get_mut(&a).unwrap().parent = Some(b);
    s.run("review.deleteComment", &json!({"id": a})).unwrap();
    assert!(s.doc.comments.is_empty());
}

/// A very long reply chain (as a hostile file could hold) is deleted in one pass over the
/// comments, not one pass per reply: 50,000 replies would otherwise freeze the app.
#[test]
fn deleting_a_long_reply_chain_stays_fast() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "hello"}))
        .unwrap();
    s.run("select.all", &json!({})).unwrap();
    let root = s
        .run("review.newComment", &json!({"text": "root"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    let template = s.doc.comments.get(&root).unwrap().clone();
    for k in 1..=50_000u32 {
        s.doc.comments.insert(
            root + k,
            ew_doc::Comment {
                parent: Some(root + k - 1),
                ..template.clone()
            },
        );
    }
    let started = std::time::Instant::now();
    s.run("review.deleteComment", &json!({"id": root})).unwrap();
    assert!(s.doc.comments.is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}

/// A comment on the whole of the story the caret is in; its id and that story.
fn comment_here(s: &mut Session, text: &str) -> (u64, ew_doc::StoryRef) {
    let story = s.sel.focus.story;
    s.run("select.all", &json!({})).unwrap();
    (
        s.run("review.newComment", &json!({"text": text})).unwrap()["id"]
            .as_u64()
            .unwrap(),
        story,
    )
}

/// Comments in a header, a footer, a text box and a footnote, made in that order, then one
/// on a word of the body. Returns each comment's id and story in reading order, which isn't
/// the order they were made: the body, the text box and footnote it shows, then the header
/// and the footer.
fn comments_in_every_story(s: &mut Session) -> Vec<(u64, ew_doc::StoryRef)> {
    s.view.proofing = false;
    s.run(
        "document.setText",
        &json!({"text": "Body text with a comment on it."}),
    )
    .unwrap();
    s.run("insert.header", &json!({"text": "header"})).unwrap();
    let header = comment_here(s, "header");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("insert.footer", &json!({"text": "footer"})).unwrap();
    let footer = comment_here(s, "footer");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.textBox", &json!({"text": "boxed"})).unwrap();
    let text_box = comment_here(s, "text box");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.footnote", &json!({"text": "noted"}))
        .unwrap();
    let note = comment_here(s, "footnote");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("select.text", &json!({"text": "comment"})).unwrap();
    let body = (
        s.run("review.newComment", &json!({"text": "body"}))
            .unwrap()["id"]
            .as_u64()
            .unwrap(),
        ew_doc::StoryRef::Body,
    );
    s.run("caret.docStart", &json!({})).unwrap();
    vec![body, text_box, note, header, footer]
}

/// `review.comments` as (id, the anchor's story).
fn listed(s: &mut Session) -> Vec<(u64, Option<ew_doc::StoryRef>)> {
    let list = s.run("review.comments", &json!({})).unwrap();
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["id"].as_u64().unwrap(),
                serde_json::from_value(c["anchor"]["story"].clone()).ok(),
            )
        })
        .collect()
}

/// The stories Next Comment visits, `n` presses from the caret.
fn next_stories(s: &mut Session, n: usize) -> Vec<ew_doc::StoryRef> {
    (0..n)
        .map(|_| {
            s.run("review.nextComment", &json!({})).unwrap();
            s.sel.focus.story
        })
        .collect()
}

/// #2289: comments in headers, footers, text boxes and footnotes are listed with their
/// anchors, in reading order rather than the order their stories were made.
#[test]
fn comments_outside_the_body_are_listed_with_their_anchors() {
    let mut s = Session::new(Document::new());
    let want: Vec<_> = comments_in_every_story(&mut s)
        .into_iter()
        .map(|(id, st)| (id, Some(st)))
        .collect();
    assert_eq!(listed(&mut s), want);
}

/// #2289: Next and Previous Comment go through every story's comments in reading order and
/// wrap around.
#[test]
fn next_and_previous_comment_reach_comments_outside_the_body() {
    let mut s = Session::new(Document::new());
    let want: Vec<_> = comments_in_every_story(&mut s)
        .into_iter()
        .map(|(_, st)| st)
        .collect();
    let mut wrapped = want.clone();
    wrapped.push(want[0]);
    assert_eq!(
        next_stories(&mut s, want.len() + 1),
        wrapped,
        "Next visits each comment, then wraps to the first"
    );
    let back: Vec<_> = (0..want.len())
        .map(|_| {
            s.run("review.previousComment", &json!({})).unwrap();
            s.sel.focus.story
        })
        .collect();
    let mut rev = want.clone();
    rev.reverse();
    assert_eq!(
        back, rev,
        "Previous from the first comment wraps to the last"
    );
}

/// #2289: a header comes before the footer whichever was made first.
#[test]
fn next_comment_reaches_the_header_before_the_footer() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Body"})).unwrap();
    s.run("insert.footer", &json!({"text": "footer"})).unwrap();
    let footer = comment_here(&mut s, "footer").1;
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("insert.header", &json!({"text": "header"})).unwrap();
    let header = comment_here(&mut s, "header").1;
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(next_stories(&mut s, 2), vec![header, footer]);
}

/// #2289: a comment left in a story nothing shows any more (a removed header, a deleted
/// footnote's text) has no anchor, and Next never takes the caret into that hidden story.
#[test]
fn comments_in_hidden_stories_are_not_navigated_to() {
    let mut s = Session::new(Document::new());
    let all = comments_in_every_story(&mut s);
    let (note, header) = (all[2], all[3]);
    s.run("insert.removeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert!(
        !s.doc.shown_stories().contains(&note.1),
        "the footnote's reference is gone"
    );
    let list = listed(&mut s);
    for hidden in [note, header] {
        assert!(
            list.contains(&(hidden.0, None)),
            "comment {} sits in a hidden story: {list:?}",
            hidden.0
        );
    }
    let shown = [all[0].1, all[1].1, all[4].1];
    for st in next_stories(&mut s, all.len()) {
        assert!(shown.contains(&st), "Next went to hidden {st:?}");
    }
}

/// A body comment, then, with `option` on, a comment in the header of page `page`; `option`
/// is turned off again. Returns the header comment's id and story.
fn comment_in_header_version(
    s: &mut Session,
    option: &str,
    page: usize,
) -> (u64, ew_doc::StoryRef) {
    s.view.proofing = false;
    s.run(
        "document.setText",
        &json!({"text": "Body text with a comment on it."}),
    )
    .unwrap();
    s.run("select.text", &json!({"text": "comment"})).unwrap();
    s.run("review.newComment", &json!({"text": "body"}))
        .unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run(option, &json!({"value": true})).unwrap();
    s.run("insert.editHeader", &json!({"page": page})).unwrap();
    s.run("text.insert", &json!({"text": "header"})).unwrap();
    let header = comment_here(s, "header");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run(option, &json!({"value": false})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    header
}

/// A first-page or even-page header is hidden while its option is off: its comments have no
/// anchor and Next skips them.
#[test]
fn comments_in_header_versions_whose_option_is_off_are_not_navigated_to() {
    for (option, page, slot) in [
        ("layout.differentFirstPage", 0, "first"),
        ("layout.differentOddEven", 1, "even"),
    ] {
        let mut s = Session::new(Document::new());
        let (id, story) = comment_in_header_version(&mut s, option, page);
        let headers = s
            .doc
            .sections()
            .first()
            .map(|(_, sec)| sec.headers)
            .unwrap();
        let want = if slot == "first" {
            headers.first
        } else {
            headers.even
        };
        assert_eq!(
            want.map(ew_doc::StoryRef::Part),
            Some(story),
            "{option}: the comment is in the {slot} header"
        );
        assert!(
            listed(&mut s).contains(&(id, None)),
            "{option} off: no anchor"
        );
        for st in next_stories(&mut s, 3) {
            assert_eq!(
                st,
                ew_doc::StoryRef::Body,
                "{option} off: Next went to the hidden {slot} header"
            );
        }
        s.run(option, &json!({"value": true})).unwrap();
        assert!(
            listed(&mut s).contains(&(id, Some(story))),
            "{option} on: anchored again"
        );
    }
}

/// With Different First Page on, the first page's header comes before the later pages'
/// header, in the list and for Next.
#[test]
fn first_page_header_comes_before_the_default_header() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Page one"}))
        .unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run("layout.differentFirstPage", &json!({"value": true}))
        .unwrap();
    let mut header = |page: usize| {
        s.run("insert.editHeader", &json!({"page": page})).unwrap();
        s.run("text.insert", &json!({"text": "header"})).unwrap();
        let c = comment_here(&mut s, "header");
        s.run("insert.closeHeader", &json!({})).unwrap();
        c
    };
    let (first, default) = (header(0), header(1));
    assert_ne!(first.1, default.1);
    s.run("caret.docStart", &json!({})).unwrap();
    assert_eq!(
        listed(&mut s),
        vec![(first.0, Some(first.1)), (default.0, Some(default.1))]
    );
    assert_eq!(next_stories(&mut s, 2), vec![first.1, default.1]);
}

/// A linked text box shows the first box's text: comments in its own text have no anchor and
/// Next skips them.
#[test]
fn comments_in_a_linked_text_box_own_text_are_not_navigated_to() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run(
        "document.setText",
        &json!({"text": "Body text with a comment on it."}),
    )
    .unwrap();
    s.run("select.text", &json!({"text": "comment"})).unwrap();
    s.run("review.newComment", &json!({"text": "body"}))
        .unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.textBox", &json!({"text": "first box"}))
        .unwrap();
    let first = s.sel.focus.story;
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    // Only a blank box can be linked to.
    s.run("insert.textBox", &json!({"text": " "})).unwrap();
    let (id, follower) = comment_here(&mut s, "follower");
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run(
        "caret.set",
        &json!({"pos": {"story": first, "path": [0], "off": 0}}),
    )
    .unwrap();
    s.run("shape.link", &json!({"target": 1})).unwrap();
    assert_eq!(
        s.doc
            .text_box_chains()
            .first()
            .and_then(|c| c.get(1))
            .copied()
            .map(ew_doc::StoryRef::Part),
        Some(follower)
    );
    s.run("caret.docStart", &json!({})).unwrap();
    assert!(listed(&mut s).contains(&(id, None)), "linked: no anchor");
    for st in next_stories(&mut s, 3) {
        assert_ne!(st, follower, "Next went into the linked box's own text");
    }
    s.run(
        "caret.set",
        &json!({"pos": {"story": first, "path": [0], "off": 0}}),
    )
    .unwrap();
    s.run("shape.breakLink", &json!({})).unwrap();
    assert!(
        listed(&mut s).contains(&(id, Some(follower))),
        "unlinked: anchored again"
    );
}

/// Text inside a comment isn't an anchor: a comment marker in a comment's own story is not
/// listed as that comment's place in the document.
#[test]
fn comment_list_skips_comment_text() {
    let mut s = Session::new(Document::new());
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "hello"}))
        .unwrap();
    s.run("select.all", &json!({})).unwrap();
    let id = s
        .run("review.newComment", &json!({"text": "note"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    let part = s.doc.comments.get(&id).unwrap().part;
    let at = ew_doc::Pos {
        story: ew_doc::StoryRef::Part(part),
        path: ew_doc::Path::top(0),
        off: 0,
    };
    s.doc
        .insert_object(
            &at,
            ew_doc::InlineObject::CommentStart { id },
            &Default::default(),
        )
        .unwrap();
    let list = super::comment_list(&s);
    assert_eq!(list.iter().filter(|(x, _)| *x == id).count(), 1);
    assert_eq!(
        list.first().and_then(|(_, p)| p.as_ref()).map(|p| p.story),
        Some(ew_doc::StoryRef::Body)
    );
}

#[test]
fn rtf_tracked_changes_accept_and_reject_after_opening_and_round_trip() {
    // Gap 19: an RTF file's tracked insertions and deletions open as tracked changes, also
    // after an EasyWriter → RTF → EasyWriter round trip.
    let rtf: &[u8] = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}{\*\revtbl {Unknown;}{Alice;}{Bob;}}
\pard Keep {\revised\revauth1\revdttm-1480361314 added }text{\deleted\revauthdel2\revdttmdel-2016341499  gone} end{\revised\revauth1\revdttm-1480361314\deleted\revauthdel2\revdttmdel-2016341499  both}.\par}";
    let opened = ew_formats::rtf::import(rtf).unwrap();
    let again = ew_formats::rtf::import(ew_formats::rtf::export(&opened).as_bytes()).unwrap();
    for doc in [opened, again] {
        for (cmd, want) in [
            ("review.acceptAll", "Keep added text end."),
            ("review.rejectAll", "Keep text gone end."),
        ] {
            let mut s = Session::new(doc.clone());
            assert!(
                !s.run("review.changes", &json!({}))
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .is_empty(),
                "{cmd}"
            );
            s.run(cmd, &json!({})).unwrap();
            assert_eq!(
                s.doc.plain_text(ew_doc::StoryRef::Body).trim_end(),
                want,
                "{cmd}"
            );
            assert!(
                s.run("review.changes", &json!({}))
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .is_empty(),
                "{cmd}"
            );
        }
    }
}

/// The ribbon's state of command `id` at the selection (the wasm host's `state`): `(checked, value)`.
fn state_of(s: &Session, id: &str) -> (serde_json::Value, serde_json::Value) {
    let f = s
        .registry
        .get(id)
        .and_then(|c| c.state)
        .unwrap_or_else(|| panic!("{id} has no state"));
    f(s)
}

/// engine-cmd-review (stage2.md S5, G2): Track Changes and the review commands report their state on a canvas draft, and
/// review.counts says whether a change or a comment is left.
#[test]
fn review_commands_report_their_state() {
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": "plain text"}))
        .unwrap();
    assert_eq!(state_of(&s, "review.trackChanges").0, json!(false));
    assert_eq!(
        s.run("review.counts", &json!({})).unwrap(),
        json!({"changes": false, "comments": 0})
    );
    s.run("review.trackChanges", &json!({"value": true}))
        .unwrap();
    assert_eq!(state_of(&s, "review.trackChanges").0, json!(true));
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "new "})).unwrap();
    assert_eq!(
        s.run("review.counts", &json!({})).unwrap()["changes"],
        json!(true)
    );
    s.run("review.acceptAll", &json!({})).unwrap();
    assert_eq!(
        s.run("review.counts", &json!({})).unwrap()["changes"],
        json!(false),
        "Accept All emptied the revisions"
    );
    assert_eq!(state_of(&s, "review.markup").1, json!("allMarkup"));
    s.run("review.markup", &json!({"value": "noMarkup"}))
        .unwrap();
    assert_eq!(state_of(&s, "review.markup").1, json!("noMarkup"));
    // An empty comment, for the card to fill (G55).
    s.run("review.newComment", &json!({})).unwrap();
    assert_eq!(
        s.run("review.counts", &json!({})).unwrap(),
        json!({"changes": false, "comments": 1})
    );
    assert_eq!(state_of(&s, "view.marks").0, json!(false));
    s.run("view.marks", &json!({"value": true})).unwrap();
    assert_eq!(state_of(&s, "view.marks").0, json!(true));
    s.run("file.printMarkup", &json!({"value": true})).unwrap();
    assert_eq!(state_of(&s, "file.printMarkup").0, json!(true));
}

/// Outline view's controls and Collapsed by Default read their state at the caret.
#[test]
fn outline_controls_report_their_state() {
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": "Title\nBody"}))
        .unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("para.style", &json!({"style": "Heading 1"})).unwrap();
    assert_eq!(state_of(&s, "outline.level").1, json!(1));
    assert_eq!(state_of(&s, "view.outline").0, json!(false));
    s.run("view.outline", &json!({})).unwrap();
    assert_eq!(state_of(&s, "view.outline").0, json!(true));
    s.run("outline.showLevel", &json!({"level": 2})).unwrap();
    assert_eq!(state_of(&s, "outline.showLevel").1, json!(2));
    s.run("outline.firstLineOnly", &json!({"value": true}))
        .unwrap();
    assert_eq!(state_of(&s, "outline.firstLineOnly").0, json!(true));
    assert_eq!(state_of(&s, "outline.showFormatting").0, json!(true));
    assert_eq!(state_of(&s, "outline.collapsedByDefault").0, json!(false));
    s.run("outline.collapsedByDefault", &json!({})).unwrap();
    assert_eq!(state_of(&s, "outline.collapsedByDefault").0, json!(true));
    assert_eq!(
        s.doc.para_at(&s.sel.focus).and_then(|p| p.props.collapsed),
        Some(true)
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(
        state_of(&s, "outline.collapsedByDefault").0,
        json!(false),
        "one undo step"
    );
}

/// Accept All Changes Shown: with Formatting hidden in Track Changes Options, only the insertions
/// and deletions are accepted and the formatting changes stay; with both kinds shown it is Accept All.
#[test]
fn accept_all_shown_keeps_the_kinds_hidden() {
    let mut s = formatted_while_tracking();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " more"})).unwrap();
    s.run("review.trackingOptions", &json!({"formatting": false}))
        .unwrap();
    s.run("review.acceptAll", &json!({"shown": true})).unwrap();
    let p = body_para(&s);
    assert!(
        s.doc.plain_text(ew_doc::StoryRef::Body).contains(" more"),
        "the insertion stays"
    );
    assert!(
        p.runs.iter().all(|r| r.props.ins.is_none()),
        "the insertion is accepted"
    );
    assert!(
        p.props_of_char(6).fmt_change.is_some() && p.props.fmt_change.is_some(),
        "the formatting changes stay"
    );
    s.run("review.trackingOptions", &json!({"formatting": true}))
        .unwrap();
    s.run("review.rejectAll", &json!({"shown": true})).unwrap();
    let p = body_para(&s);
    assert!(
        p.props_of_char(6).fmt_change.is_none() && p.props_of_char(6).bold.is_none(),
        "both kinds shown: all rejected"
    );
}

/// Lock Tracking is Restrict Editing's tracked changes mode: the Track Changes state says so.
#[test]
fn track_changes_state_says_when_tracking_is_locked() {
    let mut s = Session::new(Document::new());
    let st = |s: &Session| {
        s.registry
            .get("review.trackChanges")
            .and_then(|c| c.state)
            .map(|f| f(s).1)
            .unwrap()
    };
    assert_eq!(st(&s), serde_json::Value::Null);
    s.run(
        "review.restrict",
        &json!({"mode": "trackedChanges", "password": "pw"}),
    )
    .unwrap();
    assert_eq!(st(&s), json!("locked"));
    assert!(
        s.run("review.trackChanges", &json!({"value": false}))
            .is_err(),
        "off is refused while locked"
    );
}

// ---------- engine-compare-keep: Compare keeps what a changed paragraph holds ----------
// Word marks only the changed words of a changed paragraph: the rest keeps its formatting, its objects and both documents'
// comments. Each case changes "cat" to "dog" in a paragraph that holds one kind of thing elsewhere.

mod compare_keep {
    use ew_doc::para::{InlineObject, OBJ};
    use ew_doc::props::CharProps;
    use ew_doc::{Document, Paragraph, Pos, RevisionKind, StoryRef};
    use serde_json::{Value, json};

    use crate::{Selection, Session};

    /// "The cat sat on the mat." with `f` run on it.
    fn made(f: &dyn Fn(&mut Session)) -> Document {
        let mut s = Session::new(Document::from_text("The cat sat on the mat."));
        f(&mut s);
        s.doc
    }
    fn first(doc: &Document) -> &Paragraph {
        doc.body[0].as_para().unwrap()
    }
    /// Selects `word` (where it first occurs) in the first paragraph.
    fn select(s: &mut Session, word: &str) {
        let off = first(&s.doc).text.find(word).unwrap();
        s.sel = Selection {
            anchor: Pos::body(0, off),
            focus: Pos::body(0, off + word.len()),
        };
    }
    /// `doc` with "cat" changed to "dog" in its first paragraph, the new word formatted by `f` (from the old word's formatting).
    fn reworded(doc: &Document, f: &dyn Fn(&mut CharProps)) -> Document {
        let mut d = doc.clone();
        let mut p = first(&d).clone();
        let at = p.text.find("cat").unwrap();
        let mut props = p.props_of_char(at).clone();
        f(&mut props);
        p.delete(at, at + 3).unwrap();
        p.insert_text(at, "dog", &props).unwrap();
        d.body[0] = ew_doc::para_block(p);
        d
    }
    /// `original` compared with `revised` (handed over in the engine's own form, as another canvas draft is) under `opts`.
    fn compared(original: &Document, revised: &Document, opts: Value) -> Session {
        let mut s = Session::new(original.clone());
        let data = crate::cmd::insert::base64_encode(&serde_json::to_vec(revised).unwrap());
        let mut v = json!({"revisedData": data, "revisedKind": "engine", "author": "Rev"});
        v.as_object_mut()
            .unwrap()
            .extend(opts.as_object().unwrap().clone());
        s.run("review.compare", &v).unwrap();
        s
    }
    /// The text of `p`'s runs whose formatting `pick` chooses.
    fn text_where(p: &Paragraph, pick: &dyn Fn(&CharProps) -> bool) -> String {
        p.run_ranges()
            .filter(|(_, c)| pick(c))
            .map(|(r, _)| p.text[r].to_string())
            .collect()
    }
    /// A paragraph's stored text and objects, comment marks left out (each document's comments have their own ids).
    fn content(p: &Paragraph) -> (String, Vec<InlineObject>) {
        let marks = |o: &InlineObject| {
            matches!(
                o,
                InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. }
            )
        };
        let mut objects = p.objects.iter();
        let text = p
            .text
            .chars()
            .filter(|c| *c != OBJ || !objects.next().is_some_and(marks))
            .collect();
        (
            text,
            p.objects.iter().filter(|o| !marks(o)).cloned().collect(),
        )
    }
    /// What every kind shares: only "cat" and "dog" are marked, each one change in the Reviewing pane, accepting every change
    /// gives the revised paragraph and rejecting every change the original one, objects included. → the session holding the
    /// result.
    fn only_the_word_changes(original: &Document, revised: &Document, opts: Value) -> Session {
        let mut s = compared(original, revised, opts);
        let p = first(&s.doc);
        let (del, ins) = (
            text_where(p, &|c| c.del.is_some()),
            text_where(p, &|c| c.ins.is_some()),
        );
        assert_eq!(
            (del.trim(), ins.trim()),
            ("cat", "dog"),
            "only the changed word is marked in {:?}",
            p.text
        );
        let listed = s.run("review.changes", &json!({})).unwrap();
        let listed: Vec<String> = listed
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kind"] != "format")
            .map(|c| format!("{} {}", c["kind"], c["text"]))
            .collect();
        assert_eq!(
            listed,
            vec![r#""delete" "cat ""#, r#""insert" "dog ""#],
            "each word is one change"
        );
        accepting_and_rejecting_give(&s, original, revised);
        s
    }
    /// Accepting every change in `s` gives the revised paragraph and rejecting every change the original one, objects included.
    fn accepting_and_rejecting_give(s: &Session, original: &Document, revised: &Document) {
        for (command, want) in [
            ("review.acceptAll", revised),
            ("review.rejectAll", original),
        ] {
            let mut t = Session::new(s.doc.clone());
            t.run(command, &json!({})).unwrap();
            assert_eq!(content(first(&t.doc)), content(first(want)), "{command}");
        }
    }
    /// The one object `pick` chooses in `p`, with its run's formatting.
    fn kept<'a>(
        p: &'a Paragraph,
        pick: &dyn Fn(&InlineObject) -> bool,
    ) -> (&'a InlineObject, &'a CharProps) {
        let found: Vec<_> = p.objects_with_offsets().filter(|(_, o)| pick(o)).collect();
        assert_eq!(found.len(), 1, "the object stays, once: {:?}", p.objects);
        let (off, o) = found[0];
        (o, p.props_of_char(off))
    }
    fn unmarked(c: &CharProps) -> bool {
        c.ins.is_none() && c.del.is_none() && c.fmt_change.is_none()
    }

    #[test]
    fn compare_keeps_a_picture_in_a_changed_paragraph() {
        let png = {
            let img =
                image::RgbaImage::from_fn(8, 6, |x, _| image::Rgba([(x * 30) as u8, 90, 160, 255]));
            let mut b = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
                .unwrap();
            b
        };
        let original = made(&|s| {
            select(s, "on");
            s.sel.focus = s.sel.anchor.clone();
            s.run(
                "insert.picture",
                &json!({"data": crate::cmd::insert::base64_encode(&png)}),
            )
            .unwrap();
        });
        let s = only_the_word_changes(&original, &reworded(&original, &|_| {}), json!({}));
        let (o, c) = kept(first(&s.doc), &|o| matches!(o, InlineObject::Image { .. }));
        let InlineObject::Image { media, .. } = o else {
            unreachable!()
        };
        assert!(unmarked(c), "the picture is not a change");
        assert_eq!(
            s.doc.media.get(media.as_str()).map(|b| b.as_slice()),
            Some(png.as_slice()),
            "the picture shows its own bytes"
        );
    }

    #[test]
    fn compare_tracks_an_object_that_changed_as_deleted_and_inserted() {
        let png = {
            let img =
                image::RgbaImage::from_fn(8, 6, |x, _| image::Rgba([(x * 30) as u8, 90, 160, 255]));
            let mut b = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
                .unwrap();
            b
        };
        let original = made(&|s| {
            select(s, "on");
            s.sel.focus = s.sel.anchor.clone();
            s.run(
                "insert.picture",
                &json!({"data": crate::cmd::insert::base64_encode(&png)}),
            )
            .unwrap();
            select(s, "mat");
            s.run("developer.plainText", &json!({"title": "Place"}))
                .unwrap();
        });
        // The revised document resized the picture, locked the control's content and named the picture's bytes its own way.
        let edited = |doc: &Document| {
            let mut d = doc.clone();
            let mut p = first(&d).clone();
            for o in &mut p.objects {
                match o {
                    InlineObject::Image { w, h, media, .. } => {
                        (*w, *h) = (*w * 2.0, *h * 2.0);
                        let bytes = d.media.remove(media.as_str()).unwrap();
                        d.media.insert("renamed.png".into(), bytes);
                        o.rename_media(&mut |_| "renamed.png".into());
                    }
                    InlineObject::ControlStart { control } => {
                        control.lock = ew_doc::control::ControlLock::ContentLocked
                    }
                    _ => {}
                }
            }
            d.body[0] = ew_doc::para_block(p);
            d
        };
        let kinds = |p: &Paragraph, pick: &dyn Fn(&CharProps) -> bool| -> Vec<&'static str> {
            p.objects_with_offsets()
                .filter(|(off, _)| pick(p.props_of_char(*off)))
                .map(|(_, o)| match o {
                    InlineObject::Image { .. } => "picture",
                    InlineObject::ControlStart { .. } => "control",
                    _ => "other",
                })
                .collect()
        };
        // In a paragraph whose words changed too, and in one whose words did not.
        for (revised, words) in [
            (edited(&reworded(&original, &|_| {})), "dog "),
            (edited(&original), ""),
        ] {
            let s = compared(&original, &revised, json!({}));
            let p = first(&s.doc);
            assert_eq!(
                kinds(p, &|c| c.del.is_some()),
                ["picture", "control"],
                "the original's objects are deleted"
            );
            assert_eq!(
                kinds(p, &|c| c.ins.is_some()),
                ["picture", "control"],
                "the revised ones inserted"
            );
            assert_eq!(text_where(p, &|c| c.ins.is_some()).replace(OBJ, ""), words);
            for (_, o) in p
                .objects_with_offsets()
                .filter(|(_, o)| matches!(o, InlineObject::Image { .. }))
            {
                let InlineObject::Image { media, .. } = o else {
                    unreachable!()
                };
                assert_eq!(
                    s.doc.media.get(media.as_str()).map(|b| b.as_slice()),
                    Some(png.as_slice()),
                    "each picture shows its own bytes"
                );
            }
            let mut want = revised.clone();
            let mut q = first(&want).clone();
            for o in &mut q.objects {
                if let InlineObject::Image { media, .. } = o {
                    // The original's name for the same bytes.
                    *media = first(&original)
                        .objects
                        .iter()
                        .find_map(|o| {
                            if let InlineObject::Image { media, .. } = o {
                                Some(media.clone())
                            } else {
                                None
                            }
                        })
                        .unwrap();
                }
            }
            want.body[0] = ew_doc::para_block(q);
            accepting_and_rejecting_give(&s, &original, &want);
        }
    }

    #[test]
    fn compare_matches_a_text_box_both_documents_hold() {
        let original = made(&|s| {
            s.run("caret.docEnd", &json!({})).unwrap();
            s.run("insert.textBox", &json!({"text": "in the box"}))
                .unwrap();
        });
        let boxes = |d: &Document| -> Vec<String> {
            first(d)
                .objects
                .iter()
                .flat_map(|o| o.text_boxes())
                .map(|id| d.plain_text(StoryRef::Part(id)))
                .collect()
        };
        assert_eq!(
            boxes(&original),
            vec!["in the box".to_string()],
            "the test's own premise"
        );

        // Compared with itself: nothing is marked.
        let mut s = compared(&original, &original, json!({}));
        let listed = s.run("review.changes", &json!({})).unwrap();
        assert_eq!(listed, json!([]), "an unchanged text box is no change");

        // One word changed: the box stays, unmarked, still holding its text.
        let s = only_the_word_changes(&original, &reworded(&original, &|_| {}), json!({}));
        let (o, c) = kept(first(&s.doc), &|o| !o.text_boxes().is_empty());
        assert!(unmarked(c), "the text box is not a change: {o:?}");
        assert_eq!(boxes(&s.doc), vec!["in the box".to_string()]);
    }

    #[test]
    fn compare_keeps_a_field_in_a_changed_paragraph() {
        let original = made(&|s| {
            s.run("caret.docEnd", &json!({})).unwrap();
            s.run("insert.field", &json!({"instr": "PAGE", "result": "1"}))
                .unwrap();
        });
        let s = only_the_word_changes(&original, &reworded(&original, &|_| {}), json!({}));
        let (o, c) = kept(first(&s.doc), &|o| matches!(o, InlineObject::Field { .. }));
        assert!(
            matches!(o, InlineObject::Field { instr, result, .. } if instr == "PAGE" && result == "1"),
            "{o:?}"
        );
        assert!(unmarked(c), "the field is not a change");
    }

    #[test]
    fn compare_keeps_a_content_control_in_a_changed_paragraph() {
        let original = made(&|s| {
            select(s, "mat");
            s.run("developer.plainText", &json!({"title": "Place"}))
                .unwrap();
        });
        let s = only_the_word_changes(&original, &reworded(&original, &|_| {}), json!({}));
        let p = first(&s.doc);
        let (o, c) = kept(p, &|o| matches!(o, InlineObject::ControlStart { .. }));
        assert!(
            matches!(o, InlineObject::ControlStart { control } if control.title == "Place"),
            "{o:?}"
        );
        assert!(
            unmarked(c) && unmarked(kept(p, &|o| matches!(o, InlineObject::ControlEnd)).1),
            "the control is not a change"
        );
        let (start, end) = (p.text.find(OBJ).unwrap(), p.text.rfind(OBJ).unwrap());
        assert_eq!(
            &p.text[start + OBJ.len_utf8()..end],
            "mat",
            "the control still holds its word"
        );
    }

    #[test]
    fn compare_keeps_a_note_reference_in_a_changed_paragraph() {
        let original = made(&|s| {
            s.run("caret.docEnd", &json!({})).unwrap();
            s.run("references.footnote", &json!({"text": "A note"}))
                .unwrap();
        });
        let s = only_the_word_changes(&original, &reworded(&original, &|_| {}), json!({}));
        let (o, c) = kept(first(&s.doc), &|o| {
            matches!(o, InlineObject::NoteRef { .. })
        });
        let InlineObject::NoteRef { id, .. } = o else {
            unreachable!()
        };
        assert!(unmarked(c), "the reference is not a change");
        // The note's text follows its own reference mark and a space, as Word's does.
        assert_eq!(
            s.doc.plain_text(StoryRef::Part(*id)).trim(),
            "A note",
            "the reference still points at its note"
        );
    }

    #[test]
    fn compare_keeps_both_documents_comments_in_a_changed_paragraph() {
        let note = |word: &'static str, text: &'static str| {
            move |s: &mut Session| {
                select(s, word);
                s.run("review.newComment", &json!({"text": text})).unwrap();
            }
        };
        // The original's comment is on the word the revision replaces, the revised one's on a word both hold.
        let original = made(&note("cat", "Original note"));
        let revised = reworded(&made(&note("mat", "Revised note")), &|_| {});
        let s = only_the_word_changes(&original, &revised, json!({}));
        let p = first(&s.doc);
        let mut anchored: Vec<(String, String)> = p
            .objects_with_offsets()
            .filter_map(|(off, o)| {
                let InlineObject::CommentStart { id } = o else {
                    return None;
                };
                let end = p
                    .objects_with_offsets()
                    .find(|(_, e)| matches!(e, InlineObject::CommentEnd { id: x } if x == id))?
                    .0;
                let text = p
                    .text
                    .get(off..end)?
                    .chars()
                    .filter(|c| *c != OBJ)
                    .collect();
                Some((
                    s.doc
                        .plain_text(StoryRef::Part(s.doc.comments.get(id)?.part)),
                    text,
                ))
            })
            .collect();
        anchored.sort();
        assert_eq!(
            anchored,
            vec![
                ("Original note".into(), "cat".into()),
                ("Revised note".into(), "mat".into())
            ]
        );
    }

    #[test]
    fn compare_keeps_each_words_formatting_in_a_changed_paragraph() {
        let original = made(&|s| {
            select(s, "sat");
            s.run("format.bold", &json!({})).unwrap();
        });
        // The new word is italic, and "mat" turned bold.
        let mut revised = reworded(&original, &|c| c.italic = Some(true));
        let mut p = first(&revised).clone();
        let at = p.text.find("mat").unwrap();
        p.format(at, at + 3, &|c| c.bold = Some(true)).unwrap();
        revised.body[0] = ew_doc::para_block(p);

        let s = only_the_word_changes(&original, &revised, json!({}));
        let p = first(&s.doc);
        let bold = |c: &CharProps| c.bold == Some(true);
        assert_eq!(
            text_where(p, &|c| bold(c) && unmarked(c)),
            "sat",
            "an unchanged bold word stays bold, unmarked"
        );
        assert_eq!(
            text_where(p, &|c| c.ins.is_some() && c.italic == Some(true)),
            "dog",
            "the inserted word keeps its own formatting"
        );
        assert_eq!(
            text_where(p, &|c| c.del.is_some() && c.italic.is_none()),
            "cat ",
            "the deleted word keeps its own"
        );
        let restyled = text_where(p, &|c| {
            bold(c)
                && c.fmt_change
                    .as_ref()
                    .is_some_and(|f| f.old.bold != Some(true))
        });
        assert_eq!(
            restyled, "mat",
            "a word whose formatting alone changed is a formatting revision"
        );
        assert!(
            s.doc
                .revisions
                .values()
                .any(|r| r.kind == RevisionKind::Format && r.author == "Rev")
        );

        // Formatting off: the revised formatting shows, unmarked.
        let s = only_the_word_changes(&original, &revised, json!({"formatting": false}));
        let p = first(&s.doc);
        assert_eq!(text_where(p, &|c| bold(c) && unmarked(c)), "satmat");
        assert!(
            !s.doc
                .revisions
                .values()
                .any(|r| r.kind == RevisionKind::Format)
        );
    }
}

/// `review.issues {"kind": "grammar"}` returns the grammar issues only (ph-misc-2): the article in
/// "an cat" and the doubled space are grammar, and no spelling request is made.
#[test]
fn issues_kind_grammar_returns_grammar_issues_only() {
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": "an cat sat.  it ran"}))
        .unwrap();
    let issues = s.run("review.issues", &json!({"kind": "grammar"})).unwrap();
    let list = issues.as_array().expect("an array of issues");
    assert!(!list.is_empty(), "the text has grammar issues");
    for i in list {
        assert_eq!(i["kind"], "grammar", "only grammar issues: {i}");
    }
}

/// `review.spelling {"kind": "spelling"}` walks misspellings only: a misspelling then a
/// repeated word, and with grammar skipped the walk ends after the misspelling. "Teh" is out of
/// the brief's own case: Moby's list holds it (engine/assets/hyphenation/en-us.dic), so the
/// engine knows it; "Recieve" is the same shape and is not in the list.
#[test]
fn spelling_only_f7_skips_grammar_issues() {
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": "Recieve the the cat"}))
        .unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    let first = s
        .run("review.spelling", &json!({"kind": "spelling"}))
        .unwrap();
    assert_eq!(first["text"], "Recieve", "{first}");
    assert_eq!(first["kind"], "spelling", "{first}");
    let next = s
        .run("review.spelling", &json!({"kind": "spelling"}))
        .unwrap();
    assert_eq!(next, json!({"done": true}));
}

/// F7 with the caret after the misspelling it should find (Word's Editor): the search goes to the
/// end of the story, wraps to the start and stops at the caret, so a word before the caret in the
/// caret's own paragraph is reached, and a second F7 has nothing more to find.
#[test]
fn f7_wraps_to_a_misspelling_before_the_caret_in_the_same_paragraph() {
    let mut s = Session::new(Document::new());
    s.run("text.insert", &json!({"text": "Recieve cat"}))
        .unwrap();
    let listed = s.run("review.issues", &json!({})).unwrap();
    assert_eq!(listed[0]["text"], "Recieve", "the pane lists it: {listed}");
    let found = s.run("review.spelling", &json!({})).unwrap();
    assert_eq!(found["text"], "Recieve", "{found}");
    assert_eq!(
        (s.sel.anchor.off, s.sel.focus.off),
        (0, 7),
        "the word is selected"
    );
    let again = s.run("review.spelling", &json!({})).unwrap();
    assert_eq!(again, json!({"done": true}));
}

/// `review.spelling {"wrap": false}` stops at the end of the caret's story instead of wrapping: from
/// after "wrold" it answers done and leaves the caret there, where no issue is the selection; from the
/// start it finds "Helo", then "wrold", then nothing. Without `wrap` the walk wraps, as the test above
/// shows.
#[test]
fn spelling_with_no_wrap_stops_at_the_storys_end() {
    let no_wrap = json!({"kind": "spelling", "wrap": false});
    let selected = json!({"selected": true});
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": "Helo there wrold."}))
        .unwrap();
    s.sel = crate::Selection::caret(ew_doc::Pos::body(0, 16));
    assert_eq!(
        s.run("review.spelling", &no_wrap).unwrap(),
        json!({"done": true}),
        "nothing follows the caret"
    );
    assert!(s.sel.is_collapsed(), "the selection collapses");
    assert_eq!(s.sel.focus.off, 16, "the caret stays after the word");
    assert_eq!(
        s.run("review.suggestions", &selected).unwrap(),
        serde_json::Value::Null,
        "no issue is the selection"
    );

    s.run("caret.docStart", &json!({})).unwrap();
    let first = s.run("review.spelling", &no_wrap).unwrap();
    assert_eq!(first["text"], "Helo", "{first}");
    assert_eq!(
        s.run("review.suggestions", &selected).unwrap()["text"],
        "Helo",
        "the selection is the issue"
    );
    let second = s.run("review.spelling", &no_wrap).unwrap();
    assert_eq!(second["text"], "wrold", "{second}");
    assert_eq!(
        s.run("review.spelling", &no_wrap).unwrap(),
        json!({"done": true}),
        "the story ends"
    );
}

// The old half of a changed smart canvas is not on the page, so Accept at the new half and
// Next Change take the pair whole.
mod canvas_pair {
    use std::sync::Arc;

    use ew_doc::para::{OBJ, ObjectBox};
    use ew_doc::{Document, Pos, StoryRef};
    use serde_json::json;

    use crate::{Selection, Session};

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==";
    const W: usize = OBJ.len_utf8();

    /// "ab" then canvas 7 holding `{"v":1}`, changed to `{"v":2}` with Track Changes on: the pair at bytes 2 and 5.
    fn pair() -> Session {
        let mut s = Session::new(Document::from_text("ab"));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.picture", &json!({"data": PNG})).unwrap();
        s.doc.objects_mut(&|o| o.frame().is_some(), &mut |o| {
            let f = o.float_mut().unwrap();
            f.id = ew_doc::Id(7);
            f.r#box = Some(Arc::new(ObjectBox {
                kind: "canvas".into(),
                data: "{\"v\":1}".into(),
                ..Default::default()
            }));
        });
        s.note_ids();
        s.author = "Kelvin".into();
        s.run("review.trackChanges", &json!({"value": true}))
            .unwrap();
        s.run("box.set", &json!({"id": 7, "data": "{\"v\":2}"}))
            .unwrap();
        s.note_ids();
        s
    }

    /// Each box of the first paragraph: its data, and whether its run has any change mark.
    fn boxes(s: &Session) -> Vec<(String, bool)> {
        let p = s.doc.body[0].as_para().unwrap();
        p.objects_with_offsets()
            .filter_map(|(off, o)| {
                let data = o.frame()?.2.r#box.as_ref()?.data.clone();
                let c = p.props_of_char(off);
                Some((data, c.ins.is_some() || c.del.is_some()))
            })
            .collect()
    }

    #[test]
    fn accept_at_the_new_half_takes_the_pair() {
        let mut s = pair();
        assert_eq!(boxes(&s).len(), 2);
        s.sel = Selection {
            anchor: Pos::body(0, 2 + W),
            focus: Pos::body(0, 2 + 2 * W),
        };
        s.run("review.accept", &json!({})).unwrap();
        assert_eq!(boxes(&s), [("{\"v\":2}".to_owned(), false)]);
    }

    #[test]
    fn next_change_selects_the_pair_whole() {
        let mut s = pair();
        s.sel = Selection::caret(Pos::body(0, 0));
        s.run("review.nextChange", &json!({})).unwrap();
        let (a, b) = s.sel.ordered();
        assert_eq!(
            (a.story, a.off, b.off),
            (StoryRef::Body, 2, 2 + 2 * W),
            "from the old half's start to the new half's end"
        );
        // The next search starts past the new half: back to the pair, the only change.
        s.run("review.nextChange", &json!({})).unwrap();
        let (a, b) = s.sel.ordered();
        assert_eq!((a.off, b.off), (2, 2 + 2 * W));
    }
}
