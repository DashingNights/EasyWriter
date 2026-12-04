//! A smart canvas paints the finished draws `DisplayOptions::boxes` holds for it, scaled onto its box, in
//! place of its fallback picture. The case is bd-box.md's: a red 40 by 40 pt rectangle at (10, 10) in a 100 by 100 frame, in a
//! 200 by 200 pt box.

use std::collections::HashMap;
use std::sync::Arc;

use ew_doc::Document;
use ew_doc::para::{Float, ObjectBox, ShapeKind, Wrap};
use ew_doc::props::Rgb;

use crate::display::{
    BoxDraws, BoxPlaced, BoxSet, DisplayOptions, Draw, RenderOptions, page_display, render_page,
};
use crate::{LayoutCache, LayoutOptions, layout};

/// The drawing id of the box.
const ID: u32 = 7;

/// A document holding one 200 by 200 pt canvas box whose fallback is solid blue, placed by `float`.
fn canvas_doc(float: Float) -> Document {
    let mut d = Document::from_text("");
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    let media = d.add_media(png, "png");
    let mut float = float;
    float.id = ew_doc::Id(ID);
    float.r#box = Some(Arc::new(ObjectBox {
        kind: "canvas".into(),
        data: "{}".into(),
        ..Default::default()
    }));
    let obj = ew_doc::para::Picture {
        media,
        w: 200.0,
        h: 200.0,
        float,
        ..Default::default()
    }
    .build();
    let mut p = ew_doc::Paragraph::new();
    p.insert_object(0, obj, &Default::default())
        .expect("the box goes in");
    d.body = vec![ew_doc::para_block(p)];
    d
}

/// The box's draws: the red rectangle in its 100 by 100 frame.
fn red_square() -> BoxDraws {
    let square = Draw::Shape {
        rect: ew_geom::Rect::new(10.0, 10.0, 40.0, 40.0),
        kind: ShapeKind::Rectangle,
        fill: Some(crate::display::Paint::Solid(Rgb(255, 0, 0), 1.0)),
        stroke: None,
        stroke_width: 0.0,
        effects: Default::default(),
        corner: None,
        dash: Vec::new(),
        cap: Default::default(),
        join: ew_scene::Join::Round,
        miter: 4.0,
        outline_reach: None,
    };
    BoxDraws(Some(Arc::new(BoxSet {
        placed: HashMap::from([(
            ID,
            Arc::new(BoxPlaced {
                w: 100.0,
                h: 100.0,
                draws: vec![square],
                marks: Vec::new(),
            }),
        )]),
        media: Default::default(),
    })))
}

/// The box's rect on the page: where its fallback picture is drawn with no draws for it.
fn box_rect(d: &Document) -> ew_geom::Rect {
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    page_display(d, &l.pages[0], &DisplayOptions::default())
        .iter()
        .find_map(|i| match i {
            Draw::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("the fallback picture on the page")
}

/// The pixel `(dx, dy)` points from the box's top left, painted at 1 px a point with `boxes`.
fn pixel(d: &Document, boxes: BoxDraws, (dx, dy): (f32, f32)) -> [u8; 4] {
    let at = box_rect(d);
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    let opts = RenderOptions {
        display: DisplayOptions {
            boxes,
            ..Default::default()
        },
        ..Default::default()
    };
    let img = render_page(d, &l.pages[0], 1.0, &opts);
    img.pixel((at.x + dx) as u32, (at.y + dy) as u32)
}

fn is_red(p: [u8; 4]) -> bool {
    p[0] > 200 && p[1] < 60 && p[2] < 60
}

fn is_blue(p: [u8; 4]) -> bool {
    p[0] < 60 && p[1] < 60 && p[2] > 200
}

#[test]
fn canvas_box_paints_its_draws_scaled_onto_the_box() {
    let d = canvas_doc(Float::default());
    let inside = pixel(&d, red_square(), (40.0, 40.0));
    assert!(is_red(inside), "red at (40, 40): {inside:?}");
    let outside = pixel(&d, red_square(), (5.0, 5.0));
    assert!(
        !is_red(outside) && !is_blue(outside),
        "paper at (5, 5), neither the square nor the fallback: {outside:?}"
    );
    // Past the square's scaled edge (10 + 40) x 2 = 100.
    let past = pixel(&d, red_square(), (110.0, 110.0));
    assert!(!is_red(past), "the square ends at 100: {past:?}");
}

#[test]
fn canvas_box_with_no_draws_paints_its_fallback() {
    let d = canvas_doc(Float::default());
    let p = pixel(&d, BoxDraws::default(), (40.0, 40.0));
    assert!(is_blue(p), "the fallback picture: {p:?}");
}

#[test]
fn canvas_box_floating_paints_its_draws_too() {
    let d = canvas_doc(Float {
        wrap: Wrap::InFrontOfText,
        x: 30.0,
        y: 30.0,
        ..Default::default()
    });
    let inside = pixel(&d, red_square(), (40.0, 40.0));
    assert!(is_red(inside), "red at (40, 40): {inside:?}");
    let fallback = pixel(&d, BoxDraws::default(), (40.0, 40.0));
    assert!(is_blue(fallback), "the fallback picture: {fallback:?}");
}
