//! A changed smart canvas's
//! items are marked on its new canvas. The case: an item added at (10, 60, 40, 40) in a 100 by 100 frame, drawn
//! on a box in a 200 by 200 pt rect, so the item is (20, 120, 80, 80) from the rect's corner and its outline's centres run
//! 1.5 pt outside it.

use std::collections::HashMap;
use std::sync::Arc;

use ew_doc::para::ObjectBox;
use ew_doc::props::{CharProps, Rgb};
use ew_doc::{Document, Revision, RevisionKind};

use crate::display::{
    BoxDraws, BoxMark, BoxMarkKind, BoxPlaced, BoxSet, DisplayOptions, Draw, SUGGEST_LINE, Stroke,
    page_display, revision_color,
};
use crate::{LayoutCache, LayoutOptions, layout};

const ID: u32 = 7;

/// A document holding one 200 by 200 pt canvas box, its run inserted by Kelvin, with a suggestion group's tag when `tagged`.
fn canvas_doc(tagged: bool) -> Document {
    let mut d = Document::from_text("");
    let mut rev = Revision::new(RevisionKind::Insert, "Kelvin", "2026-11-09T00:00:00Z");
    rev.tag = tagged.then(|| "g1".to_owned());
    let ins = d.add_revision(rev);
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    let media = d.add_media(png, "png");
    let float = ew_doc::para::Float {
        id: ew_doc::Id(ID),
        r#box: Some(Arc::new(ObjectBox {
            kind: "canvas".into(),
            data: "{}".into(),
            ..Default::default()
        })),
        ..Default::default()
    };
    let obj = ew_doc::para::Picture {
        media,
        w: 200.0,
        h: 200.0,
        float,
        ..Default::default()
    }
    .build();
    let mut p = ew_doc::Paragraph::new();
    let props = CharProps {
        ins: Some(ins),
        ..Default::default()
    };
    p.insert_object(0, obj, &props).expect("the box goes in");
    d.body = vec![ew_doc::para_block(p)];
    d
}

/// A ghost draw: a removed item's rectangle.
fn ghost() -> Draw {
    Draw::Fill {
        rect: ew_geom::Rect::new(60.0, 10.0, 40.0, 40.0),
        color: Rgb(255, 0, 0),
        alpha: 1.0,
        text_bg: false,
    }
}

fn boxes() -> BoxDraws {
    let mark = |kind, x, y, ghost: Vec<Draw>| BoxMark {
        kind,
        rect: ew_geom::Rect::new(x, y, 40.0, 40.0),
        ghost,
    };
    BoxDraws(Some(Arc::new(BoxSet {
        placed: HashMap::from([(
            ID,
            Arc::new(BoxPlaced {
                w: 100.0,
                h: 100.0,
                draws: Vec::new(),
                marks: vec![
                    mark(BoxMarkKind::Added, 10.0, 60.0, Vec::new()),
                    mark(BoxMarkKind::Changed, 20.0, 10.0, Vec::new()),
                    mark(BoxMarkKind::Removed, 60.0, 10.0, vec![ghost()]),
                ],
            }),
        )]),
        media: Default::default(),
    })))
}

/// Every draw of the page, groups, clips and turns opened, with the opacity of the groups each sits in.
fn flat(list: &[Draw], opacity: f32, out: &mut Vec<(Draw, f32)>) {
    for d in list {
        match d {
            Draw::Clip { items, .. } | Draw::Rotated { items, .. } => flat(items, opacity, out),
            Draw::Group(g) => flat(&g.items, opacity * g.opacity, out),
            other => out.push((other.clone(), opacity)),
        }
    }
}

/// The page's draws with `opts` and the canvas's marks, and the box's top left.
fn drawn(tagged: bool, opts: DisplayOptions) -> (Vec<(Draw, f32)>, (f32, f32)) {
    let d = canvas_doc(tagged);
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let at = page_display(&d, &l.pages[0], &DisplayOptions::default())
        .iter()
        .find_map(|i| match i {
            Draw::Image { rect, .. } => Some((rect.x, rect.y)),
            _ => None,
        })
        .expect("the fallback picture marks the box's place");
    let opts = DisplayOptions {
        boxes: boxes(),
        ..opts
    };
    let mut out = Vec::new();
    flat(&page_display(&d, &l.pages[0], &opts), 1.0, &mut out);
    (out, at)
}

/// The lines of `width`, as (x0, y0, x1, y1) from the box's corner, their colour and stroke.
fn lines(
    draws: &[(Draw, f32)],
    at: (f32, f32),
    width: f32,
) -> Vec<((f32, f32, f32, f32), Rgb, Stroke)> {
    draws
        .iter()
        .filter_map(|(d, _)| match d {
            Draw::Line {
                x0,
                y0,
                x1,
                y1,
                width: w,
                color,
                stroke,
                ..
            } if (*w - width).abs() < 1e-4 => Some((
                (x0 - at.0, y0 - at.1, x1 - at.0, y1 - at.1),
                *color,
                *stroke,
            )),
            _ => None,
        })
        .collect()
}

fn markup(suggestions: bool) -> DisplayOptions {
    DisplayOptions {
        markup: true,
        suggestions,
        ..Default::default()
    }
}

/// The four sides of the box (x, y, w, h), clockwise from the top left's top side.
fn sides(x: f32, y: f32, w: f32, h: f32) -> Vec<(f32, f32, f32, f32)> {
    let (x1, y1) = (x + w, y + h);
    vec![
        (x, y, x1, y),
        (x1, y, x1, y1),
        (x1, y1, x, y1),
        (x, y1, x, y),
    ]
}

fn near(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)]
        .iter()
        .all(|(p, q)| (p - q).abs() < 1e-3)
}

#[test]
fn canvas_marks_outline_an_added_item_in_the_suggestion_line() {
    let (draws, at) = drawn(true, markup(true));
    let wide = lines(&draws, at, 1.5);
    let added: Vec<_> = wide
        .iter()
        .filter(|(_, _, s)| *s == Stroke::Solid)
        .collect();
    assert_eq!(added.len(), 4, "four solid lines: {wide:?}");
    for ((got, color, _), want) in added.iter().zip(sides(18.5, 118.5, 83.0, 83.0)) {
        assert!(near(*got, want), "{got:?} for {want:?}");
        assert_eq!(*color, SUGGEST_LINE);
        assert_eq!(*color, Rgb(0xf2, 0xb4, 0x00));
    }
    let changed = wide.iter().filter(|(_, _, s)| *s == Stroke::Dashed).count();
    assert_eq!(changed, 4, "the changed item's four dashed lines");
}

#[test]
fn canvas_marks_take_the_authors_colour_without_the_suggestion_look() {
    let (draws, at) = drawn(true, markup(false));
    let wide = lines(&draws, at, 1.5);
    assert_eq!(wide.len(), 8);
    assert!(
        wide.iter().all(|(_, c, _)| *c == revision_color(0)),
        "{wide:?}"
    );
}

#[test]
fn canvas_marks_need_the_markup() {
    let off = DisplayOptions {
        markup: false,
        ..Default::default()
    };
    let (draws, at) = drawn(true, off);
    assert!(lines(&draws, at, 1.5).is_empty());
    assert!(lines(&draws, at, 0.75).is_empty());
}

#[test]
fn canvas_marks_draw_a_removed_item_as_a_faded_ghost() {
    let (draws, at) = drawn(true, markup(true));
    let ghosts: Vec<f32> = draws
        .iter()
        .filter_map(|(d, opacity)| {
            matches!(
                d,
                Draw::Fill {
                    color: Rgb(255, 0, 0),
                    ..
                }
            )
            .then_some(*opacity)
        })
        .collect();
    assert_eq!(ghosts.len(), 1);
    assert!((ghosts[0] - 0.35).abs() < 1e-6, "opacity {}", ghosts[0]);
    // The run's own insertion underline is 0.75 pt too, in the suggestion line's colour.
    let dashed: Vec<_> = lines(&draws, at, 0.75)
        .into_iter()
        .filter(|(_, c, _)| *c == crate::display::SUGGEST_STRIKE)
        .collect();
    assert_eq!(dashed.len(), 4, "its dashed outline");
    for ((got, color, stroke), want) in dashed.iter().zip(sides(120.0, 20.0, 80.0, 80.0)) {
        assert!(near(*got, want), "{got:?} for {want:?}");
        assert_eq!(
            (*color, *stroke),
            (crate::display::SUGGEST_STRIKE, Stroke::Dashed)
        );
    }
}
