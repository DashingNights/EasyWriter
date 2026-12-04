//! A tracked change whose revision carries a suggestion group (an assistant's suggestion) draws in the
//! suggestion look whatever the markup's colour by author; other tracked changes keep it. Expected values are EasyWriter's
//! suggest.css tokens.

use ew_doc::props::{CharProps, Rgb};
use ew_doc::{Document, Pos, Revision, RevisionKind};
use ew_scene::PaintOptions;

use crate::display::{
    DisplayOptions, Draw, RenderOptions, page_display, render_page, revision_color,
};
use crate::{LayoutCache, LayoutOptions, layout};

/// "ADD DEL PLAIN Base text.": "ADD " a tagged insertion, "DEL " a tagged deletion, "PLAIN " an untagged insertion, all three
/// by "Assistant".
fn suggested() -> Document {
    let mut d = Document::from_text("Base text.");
    let tagged = |kind| Revision {
        tag: Some("g0000002a".to_owned()),
        ..Revision::new(kind, "Assistant", "2026-11-08T10:00:00Z")
    };
    let add = d.add_revision(tagged(RevisionKind::Insert));
    let del = d.add_revision(tagged(RevisionKind::Delete));
    let plain = d.add_revision(Revision::new(
        RevisionKind::Insert,
        "Assistant",
        "2026-11-08T10:00:00Z",
    ));
    for (text, props) in [
        (
            "PLAIN ",
            CharProps {
                ins: Some(plain),
                ..Default::default()
            },
        ),
        (
            "DEL ",
            CharProps {
                del: Some(del),
                ..Default::default()
            },
        ),
        (
            "ADD ",
            CharProps {
                ins: Some(add),
                ..Default::default()
            },
        ),
    ] {
        d.insert_text(&Pos::body(0, 0), text, &props)
            .expect("the paragraph takes the text");
    }
    d
}

/// The screen's options: suggestions in their own look (doc-edit's `display_options`).
fn screen() -> DisplayOptions {
    DisplayOptions {
        suggestions: true,
        ..DisplayOptions::default()
    }
}

fn draws(d: &Document) -> Vec<Draw> {
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    page_display(d, &l.pages[0], &screen())
}

/// The left and right ends of the glyph run whose text starts with `word`.
fn run_x(items: &[Draw], word: &str) -> (Rgb, f32, f32) {
    items
        .iter()
        .find_map(|i| match i {
            Draw::Glyphs {
                text,
                color,
                glyphs,
                ..
            } if text.starts_with(word) => {
                let x0 = glyphs.first().map(|g| g.1)?;
                let x1 = glyphs.last().map(|g| g.1)?;
                Some((*color, x0, x1))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("a glyph run for {word}"))
}

/// The lines in `color` that span `x` (an underline or a strike under or through the run there).
fn lines_at(items: &[Draw], color: Rgb, x: f32) -> usize {
    items
        .iter()
        .filter(|i| matches!(i, Draw::Line { x0, x1, color: c, .. } if *c == color && *x0 <= x && x <= *x1))
        .count()
}

#[test]
fn a_suggested_insertion_has_the_yellow_fill_and_underline_a_deletion_the_dark_yellow_strike() {
    let d = suggested();
    let items = draws(&d);
    let yellow = Rgb(255, 199, 0);
    // One rect per character, as a highlight is drawn.
    let fills: Vec<(f32, f32, f32)> = items
        .iter()
        .filter_map(|i| match i {
            Draw::Fill {
                rect, color, alpha, ..
            } if *color == yellow => Some((rect.x, rect.x + rect.w, *alpha)),
            _ => None,
        })
        .collect();
    assert!(
        !fills.is_empty(),
        "a yellow fill behind the suggested insertion"
    );
    assert!(
        fills.iter().all(|f| (f.2 - 0.22).abs() < 1e-4),
        "the fill is at 22 %: {fills:?}"
    );
    let left = fills.iter().map(|f| f.0).fold(f32::MAX, f32::min);
    let right = fills.iter().map(|f| f.1).fold(f32::MIN, f32::max);

    let (add_color, add_x0, add_x1) = run_x(&items, "ADD");
    assert!(
        left <= add_x0 + 0.5 && right >= add_x1,
        "the fill lies behind ADD: {left}..{right}, ADD {add_x0}..{add_x1}"
    );
    assert_ne!(
        add_color,
        revision_color(0),
        "suggested text keeps its own ink"
    );
    let mid = (add_x0 + add_x1) / 2.0;
    assert_eq!(
        lines_at(&items, Rgb(0xf2, 0xb4, 0x00), mid),
        1,
        "ADD is underlined in #f2b400"
    );

    let (del_color, del_x0, del_x1) = run_x(&items, "DEL");
    assert_eq!(del_color, Rgb(0xb8, 0x86, 0x00));
    assert_eq!(
        lines_at(&items, Rgb(0xb8, 0x86, 0x00), (del_x0 + del_x1) / 2.0),
        1,
        "DEL is struck in #b88600"
    );

    let (plain_color, plain_x0, plain_x1) = run_x(&items, "PLAIN");
    assert_eq!(
        plain_color,
        revision_color(0),
        "the untagged insertion keeps its author's colour"
    );
    let plain_mid = (plain_x0 + plain_x1) / 2.0;
    assert_eq!(lines_at(&items, Rgb(0xf2, 0xb4, 0x00), plain_mid), 0);
    assert!(
        !items.iter().any(|i| matches!(i, Draw::Fill { rect, color, .. } if *color == yellow && rect.x <= plain_mid && plain_mid <= rect.x + rect.w)),
        "no fill behind the untagged insertion"
    );
}

#[test]
fn no_markup_hides_the_suggestion_look_as_it_hides_other_tracked_changes() {
    let d = suggested();
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let items = page_display(
        &d,
        &l.pages[0],
        &DisplayOptions {
            markup: false,
            ..screen()
        },
    );
    assert!(
        !items
            .iter()
            .any(|i| matches!(i, Draw::Fill { color, .. } if *color == Rgb(255, 199, 0))),
        "No Markup draws no fill"
    );
}

/// The fill is drawn as a highlight is: on a dark page it is dimmed and keeps its hue (scene_paint.rs
/// `dark_page_dims_a_highlight_raster`).
#[test]
fn a_dark_page_dims_the_suggestion_fill_and_keeps_its_hue() {
    let d = suggested();
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let rect = page_display(&d, &l.pages[0], &screen())
        .iter()
        .find_map(|i| match i {
            Draw::Fill { rect, color, .. } if *color == Rgb(255, 199, 0) => Some(*rect),
            _ => None,
        })
        .expect("a yellow fill");
    // Just inside the top-left corner: above the capitals, so the fill on the page alone.
    let (px, py) = ((rect.x + 1.5) as u32, (rect.y + 1.5) as u32);
    let light = render_page(
        &d,
        &l.pages[0],
        1.0,
        &RenderOptions {
            display: screen(),
            ..Default::default()
        },
    );
    let [r, g, b, _] = light.pixel(px, py);
    // 22 % of (255, 199, 0) on white: (255, 243, 199).
    let near = |a: u8, e: u8| a.abs_diff(e) <= 12;
    assert!(
        near(r, 255) && near(g, 243) && near(b, 199),
        "light page: the fill blended on white, got {:?}",
        (r, g, b)
    );
    let dark = render_page(
        &d,
        &l.pages[0],
        1.0,
        &RenderOptions {
            display: screen(),
            paint: PaintOptions {
                dark: true,
                ..Default::default()
            },
        },
    );
    let [r8, g8, b8, _] = dark.pixel(px, py);
    assert!(
        r8 < 0x80 && g8 < 0x80,
        "dark page fill is dim, got {:?}",
        (r8, g8, b8)
    );
    assert!(
        r8 >= g8 && g8 > b8,
        "dark page fill stays yellow in hue, got {:?}",
        (r8, g8, b8)
    );
}

/// Print and export draw a suggestion as the tracked change it is, in its author's colour, never yellow
/// (the PDF exporter and `file.exportPng` take the default options).
#[test]
fn print_and_export_draw_a_suggestion_as_an_ordinary_tracked_change() {
    let d = suggested();
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let items = page_display(&d, &l.pages[0], &DisplayOptions::default());
    assert!(
        !items
            .iter()
            .any(|i| matches!(i, Draw::Fill { color, .. } if *color == Rgb(255, 199, 0))),
        "no yellow fill"
    );
    let (add_color, ..) = run_x(&items, "ADD");
    assert_eq!(add_color, revision_color(0), "its author's colour");
    let (del_color, ..) = run_x(&items, "DEL");
    assert_eq!(del_color, revision_color(0));
}

/// A ¶ the assistant inserted is drawn in the suggestion's yellow with formatting marks on.
#[test]
fn a_suggested_paragraph_mark_is_yellow() {
    let mut d = Document::from_text(
        "One
Two",
    );
    let add = d.add_revision(Revision {
        tag: Some("g0000002a".to_owned()),
        ..Revision::new(RevisionKind::Insert, "Assistant", "")
    });
    if let Some(block) = d.body.first_mut()
        && let ew_doc::Block::Para(p) = std::sync::Arc::make_mut(block)
    {
        p.mark.ins = Some(add);
    }
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let items = page_display(
        &d,
        &l.pages[0],
        &DisplayOptions {
            marks: true,
            ..screen()
        },
    );
    let marks: Vec<Option<Rgb>> = items
        .iter()
        .filter_map(|i| match i {
            Draw::Mark {
                ch: '¶', color, ..
            } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(
        marks.first(),
        Some(&Some(Rgb(0xf2, 0xb4, 0x00))),
        "{marks:?}"
    );
}
