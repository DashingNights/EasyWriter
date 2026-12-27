//! Text boxes' text direction, alignment and linked boxes (Shape Format › Text).

#[allow(unused_imports)]
use crate::*;
use ew_doc::props::{Align, TextVert, VAlign};
use ew_doc::{PartKind, Pos, TextBody, TextColumns, para_block};

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

/// A text box `w` × `h` showing `text`, inline at the end of body paragraph `para`; its story id.
fn text_box(d: &mut Document, para: usize, text: &str, w: f32, h: f32, body: TextBody) -> u32 {
    let id = d.add_part(
        PartKind::TextBox,
        vec![para_block(Paragraph::with_text(text, Default::default()))],
    );
    if let Some(p) = d.parts.get_mut(&id) {
        p.body = body;
    }
    let shape = ew_doc::shape::Legacy {
        kind: ew_doc::para::ShapeKind::TextBox,
        stroke_width: 1.0,
        ..Default::default()
    }
    .into_object(w, h, Default::default(), Some(id));
    let off = d
        .para(StoryRef::Body, &Path::top(para))
        .map_or(0, |p| p.len());
    d.insert_object(&Pos::body(para, off), shape, &Default::default())
        .unwrap();
    id
}

/// The lines of story `id` on the first page: (x, y, turn, l0, l1).
fn lines(l: &DocLayout, id: u32) -> Vec<(f32, f32, TextDirection, usize, usize)> {
    l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines {
                story: StoryRef::Part(s),
                x,
                y,
                turn,
                l0,
                l1,
                ..
            } if *s == id => Some((*x, *y, *turn, *l0, *l1)),
            _ => None,
        })
        .collect()
}

fn frame_of(l: &DocLayout, id: u32) -> Rect {
    l.find_object(0, |o| o.text_box == Some(id)).unwrap().rect
}

#[test]
fn align_text_and_text_direction_place_the_text_in_the_box() {
    let at = |body: TextBody| {
        let mut d = Document::from_text("x");
        let id = text_box(&mut d, 0, "Hi", 144.0, 144.0, body);
        let l = lay(&d);
        (lines(&l, id)[0], frame_of(&l, id))
    };
    let ((_, top, turn, ..), r) = at(TextBody::default());
    assert_eq!(turn, TextDirection::Horizontal);
    assert!(
        (top - (r.y + BOX_INSET_Y)).abs() < 1.0,
        "top-aligned text starts under the top inset: {top} in {r:?}"
    );
    let ((_, mid, ..), _) = at(TextBody {
        anchor: VAlign::Center,
        ..Default::default()
    });
    let ((_, bottom, ..), _) = at(TextBody {
        anchor: VAlign::Bottom,
        ..Default::default()
    });
    assert!(
        mid > top + 40.0 && bottom > mid + 40.0,
        "{top} {mid} {bottom}"
    );
    assert!(
        bottom < r.bottom() - BOX_INSET_Y,
        "the line stays inside the box"
    );
    // Rotated 90°: lines run down from the top right corner; 270°: up from the bottom left.
    let ((x, y, turn, ..), r) = at(TextBody {
        vert: TextVert::Vert,
        ..Default::default()
    });
    assert_eq!(turn, TextDirection::Rotate90);
    assert!(
        (x - (r.right() - BOX_INSET_X)).abs() < 1.0 && (y - (r.y + BOX_INSET_Y)).abs() < 1.0,
        "{x},{y} in {r:?}"
    );
    let ((x, y, turn, ..), r) = at(TextBody {
        vert: TextVert::Vert270,
        anchor: VAlign::Bottom,
        ..Default::default()
    });
    assert_eq!(turn, TextDirection::Up);
    assert!(
        x > r.x + 100.0 && (y - (r.bottom() - BOX_INSET_Y)).abs() < 1.0,
        "bottom-aligned turned text sits at the far side: {x},{y} in {r:?}"
    );
    // Stacked: one letter to a line, upright.
    let mut d = Document::from_text("x");
    let id = text_box(
        &mut d,
        0,
        "Hi",
        144.0,
        144.0,
        TextBody {
            vert: TextVert::Stacked,
            ..Default::default()
        },
    );
    let l = lay(&d);
    let (.., l0, l1) = lines(&l, id)[0];
    assert_eq!(l1 - l0, 2, "two letters, two lines");
}

/// A floating `w` × `h` box with no outline and `body`, as a slide's are, holding `n` one-line paragraphs, "Line 1" on; its
/// story id and the layout.
fn lines_box(n: usize, w: f32, h: f32, body: TextBody) -> (u32, DocLayout) {
    let mut d = Document::from_text("x");
    let blocks = (1..=n)
        .map(|i| {
            para_block(Paragraph::with_text(
                &format!("Line {i}"),
                Default::default(),
            ))
        })
        .collect();
    let id = d.add_part(PartKind::TextBox, blocks);
    d.parts.get_mut(&id).unwrap().body = body;
    let float = ew_doc::para::Float {
        wrap: ew_doc::para::Wrap::InFrontOfText,
        ..Default::default()
    };
    let shape = ew_doc::shape::Legacy {
        kind: ew_doc::para::ShapeKind::TextBox,
        stroke_width: 0.0,
        ..Default::default()
    }
    .into_object(w, h, float, Some(id));
    d.insert_object(&Pos::body(0, 1), shape, &Default::default())
        .unwrap();
    (id, lay(&d))
}

/// Each line of story `id` on the first page as (x, top, bottom), in the order the page holds them.
fn line_boxes(l: &DocLayout, id: u32) -> Vec<(f32, f32, f32)> {
    crate::hit::page_lines(&l.pages[0], StoryRef::Part(id))
        .iter()
        .map(|h| (h.x, h.top, h.bottom))
        .collect()
}

/// The distinct left edges of `lines`, left to right.
fn edges(lines: &[(f32, f32, f32)]) -> Vec<f32> {
    let mut xs: Vec<f32> = lines.iter().map(|(x, ..)| *x).collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    xs
}

const TWO_COLUMNS: TextColumns = TextColumns {
    count: 2,
    spacing: 457_200,
    rtl: false,
    balanced: false,
};

/// The line length of a 300 pt wide box: Word's 7.2 pt side margins in from each side.
const LINE_300: f32 = 300.0 - 2.0 * BOX_INSET_X;

#[test]
fn two_columns_fill_the_first_to_the_box_s_depth_and_run_on_in_the_second() {
    let body = TextBody {
        columns: TWO_COLUMNS,
        auto_fit: true,
        ..Default::default()
    };
    let (id, l) = lines_box(20, 300.0, 100.0, body);
    let r = frame_of(&l, id);
    let lines = line_boxes(&l, id);
    assert_eq!(lines.len(), 20, "every line shows once");
    // Two columns 36 pt (457,200 EMU) apart share the line length: each is (285.6 - 36) / 2 = 124.8 pt wide.
    let column = (LINE_300 - 36.0) / 2.0;
    let xs = edges(&lines);
    assert_eq!(xs.len(), 2, "two left edges: {xs:?}");
    assert!(
        (xs[1] - xs[0] - (column + 36.0)).abs() < 0.01,
        "the second column starts one column and the spacing to the right: {xs:?}, column {column}"
    );
    assert!(
        (lines[0].0 - xs[0]).abs() < 0.01 && (lines[19].0 - xs[1]).abs() < 0.01,
        "Line 1 is in the left column and Line 20 in the right"
    );
    let depth = r.bottom() - BOX_INSET_Y;
    let first: Vec<_> = lines
        .iter()
        .filter(|(x, ..)| (*x - xs[0]).abs() < 0.01)
        .collect();
    let second: Vec<_> = lines
        .iter()
        .filter(|(x, ..)| (*x - xs[1]).abs() < 0.01)
        .collect();
    assert!(
        first.iter().all(|(_, _, bottom)| *bottom <= depth + 0.01),
        "the first column ends within the box's depth at {depth}: {first:?}"
    );
    assert!(
        (second[0].1 - first[0].1).abs() < 0.01,
        "the second column starts at the first's top"
    );
    assert!(
        second.iter().any(|(_, _, bottom)| *bottom > depth),
        "the last column runs on below a box that keeps all its lines: {second:?}"
    );

    let (id, l) = lines_box(
        20,
        300.0,
        100.0,
        TextBody {
            columns: TWO_COLUMNS,
            ..Default::default()
        },
    );
    assert!(
        line_boxes(&l, id)
            .iter()
            .all(|(_, _, bottom)| *bottom <= depth + 0.01),
        "a box that does not keep all its lines cuts its last column to its depth"
    );
}

#[test]
fn right_to_left_columns_start_on_the_right() {
    let body = TextBody {
        columns: TextColumns {
            rtl: true,
            ..TWO_COLUMNS
        },
        auto_fit: true,
        ..Default::default()
    };
    let (id, l) = lines_box(20, 300.0, 100.0, body);
    let lines = line_boxes(&l, id);
    let xs = edges(&lines);
    assert_eq!(xs.len(), 2, "two left edges: {xs:?}");
    assert!(
        (lines[0].0 - xs[1]).abs() < 0.01 && (lines[19].0 - xs[0]).abs() < 0.01,
        "Line 1 is in the right column and Line 20 in the left: {lines:?}"
    );
}

#[test]
fn balanced_columns_end_within_a_line_of_each_other_whatever_the_box_s_depth() {
    let one = TextBody {
        auto_fit: true,
        ..Default::default()
    };
    let (id, l) = lines_box(10, 300.0, 40.0, one);
    let lines = line_boxes(&l, id);
    let height = lines[0].2 - lines[0].1;
    let one_column = lines[9].2 - lines[0].1;
    let body = TextBody {
        columns: TextColumns {
            balanced: true,
            ..TWO_COLUMNS
        },
        ..one
    };
    let (id, l) = lines_box(10, 300.0, 40.0, body);
    let lines = line_boxes(&l, id);
    assert_eq!(lines.len(), 10, "every line shows once");
    let xs = edges(&lines);
    let bottom = |x: f32| {
        lines
            .iter()
            .filter(|(at, ..)| (*at - x).abs() < 0.01)
            .map(|(.., b)| *b)
            .fold(f32::MIN, f32::max)
    };
    let (left, right) = (bottom(xs[0]), bottom(xs[1]));
    assert!(
        (left - right).abs() <= height + 0.01,
        "the columns end within one line ({height} pt) of each other: {left} and {right}"
    );
    let depth = left.max(right) - lines[0].1;
    assert!(
        depth <= one_column,
        "the balanced depth {depth} is at most the one column depth {one_column}"
    );
    assert!(
        depth > 40.0,
        "the depth is the text's, not the 40 pt box's: {depth}"
    );
}

#[test]
fn one_column_and_stacked_text_lay_out_as_without_columns() {
    let at = |body: TextBody| {
        let (id, l) = lines_box(20, 300.0, 100.0, body);
        (lines(&l, id), frame_of(&l, id))
    };
    let one = TextColumns {
        count: 1,
        rtl: true,
        balanced: true,
        ..TWO_COLUMNS
    };
    assert_eq!(
        format!(
            "{:?}",
            at(TextBody {
                columns: one,
                ..Default::default()
            })
        ),
        format!("{:?}", at(TextBody::default())),
        "one column is the box's own layout"
    );
    let stacked = TextBody {
        vert: TextVert::Stacked,
        ..Default::default()
    };
    assert_eq!(
        format!(
            "{:?}",
            at(TextBody {
                columns: TWO_COLUMNS,
                ..stacked
            })
        ),
        format!("{:?}", at(stacked)),
        "stacked text ignores the count"
    );
}

#[test]
fn linked_boxes_continue_the_text() {
    let mut d = Document::from_text("one\ntwo");
    let text = "Words that run on well past the first little box. ".repeat(6);
    let a = text_box(&mut d, 0, &text, 144.0, 48.0, TextBody::default());
    let b = text_box(&mut d, 1, "", 144.0, 400.0, TextBody::default());
    let unlinked = lay(&d);
    let shown = |l: &DocLayout| {
        lines(l, a)
            .iter()
            .map(|(.., l0, l1)| l1 - l0)
            .sum::<usize>()
    };
    let in_a = shown(&unlinked);
    d.parts.get_mut(&a).unwrap().body.next = Some(b);
    let l = lay(&d);
    // Both boxes show (and edit) the first box's story.
    let frames: Vec<Rect> = l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Object {
                rect,
                text_box: Some(s),
                ..
            } if *s == a => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(frames.len(), 2);
    let rb = frames[1];
    let ls = lines(&l, a);
    // The first box shows what fits; the second picks up at the next line, at its top.
    let (first, rest): (Vec<(f32, f32, TextDirection, usize, usize)>, Vec<_>) =
        ls.iter().partition(|(_, y, ..)| *y < rb.y);
    assert_eq!(
        first.iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>(),
        in_a
    );
    let (_, y, _, l0, _) = rest[0];
    assert_eq!(
        l0, in_a,
        "continues with the first line the first box couldn't show"
    );
    assert!((y - (rb.y + BOX_INSET_Y)).abs() < 1.0);
    // Every line shows once.
    let total = ls.iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>();
    let all = l.pages[0].items.iter().find_map(|it| match it {
        Placed::Lines {
            story: StoryRef::Part(s),
            para,
            ..
        } if *s == a => Some(para.lines.len()),
        _ => None,
    });
    assert_eq!(Some(total), all);
}

#[test]
fn hostile_link_chains_stay_bounded() {
    // Boxes linking in a circle show their own text; a box linking to itself too.
    let mut d = Document::from_text("one\ntwo\nthree");
    let a = text_box(&mut d, 0, "A", 72.0, 36.0, TextBody::default());
    let b = text_box(&mut d, 1, "B", 72.0, 36.0, TextBody::default());
    let c = text_box(&mut d, 2, "C", 72.0, 36.0, TextBody::default());
    d.parts.get_mut(&a).unwrap().body.next = Some(b);
    d.parts.get_mut(&b).unwrap().body.next = Some(a);
    d.parts.get_mut(&c).unwrap().body.next = Some(c);
    assert!(d.text_box_chains().is_empty());
    let l = lay(&d);
    for id in [a, b, c] {
        assert_eq!(lines(&l, id).len(), 1, "box {id} shows its own text");
    }
}

#[test]
fn own_margins_and_resize_to_fit_keep_the_text_in_view() {
    // #743: a cover page's two-line box with no margins (`lIns="0"`…) is just tall enough for
    // its text; with Word's default margins its second line would be cut.
    let two = |h: f32, body: TextBody| {
        let mut d = Document::from_text("x");
        let id = text_box(&mut d, 0, "One", 144.0, h, body);
        d.parts.get_mut(&id).unwrap().blocks = vec![
            para_block(Paragraph::with_text("One", Default::default())),
            para_block(Paragraph::with_text("Two", Default::default())),
        ];
        let l = lay(&d);
        let shown: usize = lines(&l, id).iter().map(|(.., l0, l1)| l1 - l0).sum();
        (
            shown,
            lines(&l, id).first().map(|(x, y, ..)| (*x, *y)),
            frame_of(&l, id),
        )
    };
    // How deep the two lines reach without margins, from a box with room to spare.
    let zero = TextBody {
        inset: Some([0; 4]),
        ..Default::default()
    };
    let mut d = Document::from_text("x");
    let id = text_box(&mut d, 0, "One", 144.0, 400.0, zero);
    d.parts.get_mut(&id).unwrap().blocks = vec![
        para_block(Paragraph::with_text("One", Default::default())),
        para_block(Paragraph::with_text("Two", Default::default())),
    ];
    let l = lay(&d);
    let r = frame_of(&l, id);
    let need = l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines {
                story: StoryRef::Part(s),
                para,
                l0,
                l1,
                y,
                ..
            } if *s == id => {
                let (first, last) = (para.lines.get(*l0)?, para.lines.get(l1.checked_sub(1)?)?);
                Some(y + last.top + last.height - first.top - r.y)
            }
            _ => None,
        })
        .fold(0.0f32, f32::max);
    assert!(need > 10.0, "{need}");
    let (shown, at, r) = two(need + 1.0, zero);
    assert_eq!(shown, 2, "both lines fit without margins");
    let (x, y) = at.unwrap();
    assert!(
        (x - r.x).abs() < 0.5 && (y - r.y).abs() < 0.5,
        "text starts at the box's corner: {x},{y} in {r:?}"
    );
    assert_eq!(
        two(need + 1.0, TextBody::default()).0,
        1,
        "Word's default margins cut the second line"
    );
    let (shown, ..) = two(
        need / 2.0,
        TextBody {
            auto_fit: true,
            ..Default::default()
        },
    );
    assert_eq!(shown, 2, "a box that resizes to fit its text shows it all");
    // Hostile margins wider than the box still lay out.
    let (shown, ..) = two(
        20.0,
        TextBody {
            inset: Some([u32::MAX; 4]),
            ..Default::default()
        },
    );
    assert!(shown >= 1);
}

/// An auto-fit inline box shrinks to its three lines and keeps the explicit page break on page
/// one; a fixed 10 cm box keeps its saved height and pushes the break and following text to
/// later pages.
#[test]
fn inline_box_that_resizes_to_fit_takes_its_texts_height() {
    // #2791: an inline box with Resize shape to fit text, saved 10 cm tall around three short
    // lines, shrinks to them as in Word; the page break after it stays on the first page.
    let brk = ew_doc::para::PAGE_BREAK;
    let doc = |auto_fit: bool| {
        let filler: Vec<String> = (1..=FILLER).map(|i| format!("Filler line {i}")).collect();
        let mut d = super::pagination_fixture_document(&format!(
            "{}\n\n\n{brk}\nSecond page text.",
            filler.join("\n")
        ));
        // Exact spacing is only for the filler/short text. The object paragraph must retain
        // automatic spacing so its inline box really contributes its physical height.
        d.para_mut(StoryRef::Body, &Path::top(FILLER))
            .unwrap()
            .props
            .line_spacing = Some(ew_doc::props::LineSpacing::Multiple(1.15));
        let probe = lay(&d);
        super::assert_pagination_fixture_font(&probe);
        let body_para = |layout: &DocLayout, index: usize| {
            layout
                .pages
                .iter()
                .enumerate()
                .find_map(|(page, p)| {
                    p.items.iter().find_map(|it| match it {
                        Placed::Lines {
                            story: StoryRef::Body,
                            path,
                            para,
                            y,
                            ..
                        } if path.0 == [index as u32] => {
                            Some((page, *y, para.height, para.rp.space_after))
                        }
                        _ => None,
                    })
                })
                .unwrap()
        };
        let (anchor_page, anchor_y, _, _) = body_para(&probe, FILLER);
        assert_eq!(
            anchor_page, 0,
            "all twenty-two original filler paragraphs must precede the box on page one"
        );
        assert_eq!(
            d.body.len(),
            FILLER + 4,
            "all original blank, break and following paragraphs remain"
        );
        assert_eq!(
            d.para(StoryRef::Body, &Path::top(FILLER + 1)).unwrap().text,
            ""
        );
        assert_eq!(
            d.para(StoryRef::Body, &Path::top(FILLER + 2)).unwrap().text,
            brk.to_string()
        );
        let available = probe.pages[0].body.bottom() - anchor_y;
        let (_, _, blank_h, blank_after) = body_para(&probe, FILLER + 1);
        let (_, _, break_h, break_after) = body_para(&probe, FILLER + 2);
        let id = text_box(
            &mut d,
            FILLER,
            "",
            453.5,
            283.46,
            TextBody {
                auto_fit,
                anchor: VAlign::Center,
                ..Default::default()
            },
        );
        d.parts.get_mut(&id).unwrap().blocks = (1..=3)
            .map(|i| {
                let mut p = Paragraph::with_text(&format!("Text box line {i}"), Default::default());
                p.props.line_spacing = Some(ew_doc::props::LineSpacing::Exactly(14.0));
                p.props.space_before = Some(0.0);
                p.props.space_after = Some(8.0);
                para_block(p)
            })
            .collect();
        let l = lay(&d);
        super::assert_pagination_fixture_font(&l);
        let (object_page, r) = l
            .pages
            .iter()
            .enumerate()
            .find_map(|(page, p)| {
                p.items.iter().find_map(|it| match it {
                    Placed::Object {
                        rect,
                        text_box: Some(s),
                        ..
                    } if *s == id => Some((page, *rect)),
                    _ => None,
                })
            })
            .unwrap();
        let (_, _, object_line_h, object_after) = body_para(&l, FILLER);
        let needed = object_line_h + object_after + blank_h + blank_after + break_h + break_after;
        assert!(
            available > 0.0,
            "the box anchor must have measured space available"
        );
        if auto_fit {
            assert!(
                needed < available - 1.0,
                "auto-fit box plus blank and break need {needed}pt, only {available}pt available"
            );
        } else {
            assert!(
                r.h > available + 1.0,
                "the fixed 10cm box itself must exceed the {available}pt remaining"
            );
        }
        let shown: Vec<_> = l
            .pages
            .iter()
            .flat_map(|p| &p.items)
            .filter_map(|it| match it {
                Placed::Lines {
                    story: StoryRef::Part(s),
                    path,
                    l0,
                    l1,
                    ..
                } if *s == id => Some((path.0.clone(), l1 - l0)),
                _ => None,
            })
            .collect();
        assert_eq!(
            shown.iter().map(|(_, count)| count).sum::<usize>(),
            3,
            "all three original text-box paragraphs remain visible"
        );
        assert_eq!(
            shown
                .iter()
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>(),
            vec![vec![0], vec![1], vec![2]]
        );
        assert_eq!(
            object_page,
            usize::from(!auto_fit),
            "the real inline box moves only when its saved height cannot fit"
        );
        assert_eq!(
            body_para(&l, FILLER + 2).0,
            usize::from(!auto_fit),
            "the explicit page break follows the box on its page"
        );
        assert_eq!(
            body_para(&l, FILLER + 3).0,
            if auto_fit { 1 } else { 2 },
            "the following text stays after the explicit break"
        );
        (l.pages.len(), r, d, l)
    };
    let (pages, r, d, l) = doc(true);
    assert!(
        r.h > 3.0 * 12.0 && r.h < 80.0,
        "the box fits its three lines: {r:?}{}",
        super::pagination_fixture_diagnostics("inline_autofit/height", Some(&d), &l)
    );
    assert_eq!(
        pages,
        2,
        "the page break stays on the first page; filler={FILLER} box={r:?}{}",
        super::pagination_fixture_diagnostics("inline_autofit/pages", Some(&d), &l)
    );
    let (pages, saved, d, l) = doc(false);
    assert_eq!(
        pages,
        3,
        "a box keeping its 10 cm pushes the page break over; filler={FILLER} box={saved:?}{}",
        super::pagination_fixture_diagnostics("inline_fixed/pages", Some(&d), &l)
    );
    assert!(
        (saved.h - 283.46).abs() < 1.0,
        "without auto-fit the box keeps its saved height: {saved:?}{}",
        super::pagination_fixture_diagnostics("inline_fixed/height", Some(&d), &l)
    );
}

/// Filler paragraphs before the box in [`inline_box_that_resizes_to_fit_takes_its_texts_height`]:
/// enough that a 10 cm box no longer leaves room for the page break on the first page.
const FILLER: usize = 22;

/// A 72 by 72 pt text box with no margins holding one paragraph of `text` aligned as `align`, whose lines wrap unless
/// `no_wrap`; its story id and the layout.
fn unwrapped(text: &str, align: Align, no_wrap: bool) -> (u32, DocLayout) {
    let mut d = Document::from_text("x");
    let id = text_box(
        &mut d,
        0,
        text,
        72.0,
        72.0,
        TextBody {
            inset: Some([0; 4]),
            drawing: Some(ew_doc::DrawingText {
                font_scale: 100_000,
                line_reduction: 0,
                no_wrap,
            }),
            ..Default::default()
        },
    );
    d.para_mut(StoryRef::Part(id), &Path::top(0))
        .expect("the box's paragraph")
        .props
        .align = Some(align);
    let l = lay(&d);
    (id, l)
}

/// Each line of story `id` on the first page: where its text starts and how long it is, without its trailing spaces and
/// breaks.
fn text_spans(l: &DocLayout, id: u32) -> Vec<(f32, f32)> {
    crate::hit::page_lines(&l.pages[0], StoryRef::Part(id))
        .iter()
        .map(|hit| {
            let line = &hit.para.lines[hit.li];
            let end = (line.c0..line.c1)
                .rev()
                .find(|k| {
                    !matches!(
                        hit.para.clusters[*k].kind,
                        crate::para::ClKind::Space | crate::para::ClKind::LineBreak
                    )
                })
                .map_or(line.c0, |k| k + 1);
            let start = line.cl_left(line.c0).expect("a first cluster");
            let stop = line.cl_right(end - 1).expect("a last cluster");
            (hit.x + start, stop - start)
        })
        .collect()
}

#[test]
fn an_unwrapped_line_runs_past_the_box_at_its_alignment() {
    const TEXT: &str = "A paragraph that runs well past both sides of its box";
    for (align, at) in [
        (Align::Left, 0.0),
        (Align::Center, 0.5),
        (Align::Right, 1.0),
    ] {
        let (id, l) = unwrapped(TEXT, align, true);
        let spans = text_spans(&l, id);
        assert_eq!(spans.len(), 1, "{align:?}: the paragraph is one line");
        let (start, len) = spans[0];
        assert!(len > 144.0, "the line is wider than two boxes: {len}");
        let r = frame_of(&l, id);
        let want = r.x + (72.0 - len) * at;
        assert!(
            (start - want).abs() < 0.5,
            "{align:?}: the text starts at {start}, not {want}, in {r:?}"
        );
    }
    let (id, l) = unwrapped(TEXT, Align::Left, false);
    assert!(
        text_spans(&l, id).len() > 1,
        "the same paragraph wraps in a box whose lines wrap"
    );
}

#[test]
fn an_unwrapped_paragraph_breaks_only_at_its_line_breaks() {
    let (id, l) = unwrapped(
        "The first long part of the paragraph\u{b}and the second long part after it",
        Align::Left,
        true,
    );
    assert_eq!(text_spans(&l, id).len(), 2, "a line for each part");
    // A long line would have its spaces shrunk and a short one ending in a line break stretched, were they wrapped.
    let xs = |text: &str, align: Align| {
        let (id, l) = unwrapped(text, align, true);
        crate::hit::page_lines(&l.pages[0], StoryRef::Part(id))
            .iter()
            .map(|hit| {
                let line = &hit.para.lines[hit.li];
                line.xs.iter().map(|x| hit.x + x).collect::<Vec<f32>>()
            })
            .collect::<Vec<_>>()
    };
    for text in [
        "A justified paragraph that runs well past both sides of its box",
        "Two words\u{b}and a second part that runs well past its box",
    ] {
        let left = xs(text, Align::Left);
        for align in [Align::Justify, Align::Distribute] {
            let lines = xs(text, align);
            assert_eq!(lines.len(), left.len(), "{align:?}: {text}");
            let same = lines.iter().zip(&left).all(|(a, b)| {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01)
            });
            assert!(
                same,
                "{align:?} places {text:?} as a left line: {lines:?} against {left:?}"
            );
        }
    }
}
