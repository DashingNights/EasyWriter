//! A changed smart canvas is a
//! box pair, the old canvas a tracked deletion with the new one a tracked insertion right after it. Outside Original the old half
//! takes no room, so the page shows one canvas and nothing reflows; Original shows the old one.

use std::sync::Arc;

use ew_doc::para::{Float, OBJ, ObjectBox, Wrap};
use ew_doc::{Document, Revision, RevisionKind};

use crate::para::ClKind;
use crate::placed::Placed;
use crate::{HideDeleted, LayoutCache, LayoutOptions, layout};

/// A 200 by 100 pt canvas box holding `data`, its fallback `media`, placed by `float`.
fn canvas(d: &mut Document, data: &str, float: &Float) -> ew_doc::para::InlineObject {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(2, 1, image::Rgba([0, 0, 255, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    let media = d.add_media(png, "png");
    let mut float = float.clone();
    float.r#box = Some(Arc::new(ObjectBox {
        kind: "canvas".into(),
        data: data.into(),
        ..Default::default()
    }));
    ew_doc::para::Picture {
        media,
        w: 200.0,
        h: 100.0,
        float,
        ..Default::default()
    }
    .build()
}

/// A paragraph holding the pair (old `{"v":1}` deleted, new `{"v":2}` inserted), or the new canvas alone, then "after".
fn doc(pair: bool, float: &Float) -> Document {
    let mut d = Document::from_text("");
    let del = d.add_revision(Revision::new(
        RevisionKind::Delete,
        "Kelvin",
        "2026-11-09T00:00:00Z",
    ));
    let ins = d.add_revision(Revision::new(
        RevisionKind::Insert,
        "Kelvin",
        "2026-11-09T00:00:00Z",
    ));
    let mut p = ew_doc::Paragraph::new();
    let mut off = 0;
    if pair {
        let old = canvas(&mut d, "{\"v\":1}", float);
        let props = ew_doc::CharProps {
            del: Some(del),
            ..Default::default()
        };
        p.insert_object(off, old, &props).expect("the old canvas");
        off += OBJ.len_utf8();
    }
    let new = canvas(&mut d, "{\"v\":2}", float);
    let props = ew_doc::CharProps {
        ins: Some(ins),
        ..Default::default()
    };
    p.insert_object(off, new, &props).expect("the new canvas");
    d.body = vec![
        ew_doc::para_block(p),
        ew_doc::para_block(ew_doc::Paragraph::with_text("after", Default::default())),
    ];
    d
}

fn all_markup() -> LayoutOptions {
    LayoutOptions::default()
}

fn original() -> LayoutOptions {
    LayoutOptions {
        hide_marked: HideDeleted::ORIGINAL,
        ..Default::default()
    }
}

fn no_markup() -> LayoutOptions {
    LayoutOptions {
        hide_deleted: true,
        ..Default::default()
    }
}

/// The objects the first paragraph lays out with room, by their index in the paragraph, with their widths; and the top of
/// the paragraph after it.
fn laid(d: &Document, opts: &LayoutOptions) -> (Vec<(usize, f32)>, f32) {
    let l = layout(d, &mut LayoutCache::new(), opts);
    let mut objects = Vec::new();
    let mut after = None;
    for item in &l.pages[0].items {
        let Placed::Lines { path, para, y, .. } = item else {
            continue;
        };
        if path.last() == 1 {
            after = Some(*y);
            continue;
        }
        for c in &para.clusters {
            if let ClKind::Object(k) = c.kind {
                objects.push((k, c.adv));
            }
        }
    }
    (objects, after.expect("the paragraph after"))
}

/// The media keys of the pictures placed on the first page.
fn pictures(d: &Document, opts: &LayoutOptions) -> Vec<String> {
    let l = layout(d, &mut LayoutCache::new(), opts);
    l.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Placed::Image { media, .. } => Some(media.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn canvas_pair_shows_one_canvas_and_nothing_reflows() {
    let inline = Float::default();
    let pair = doc(true, &inline);
    let (objects, after) = laid(&pair, &all_markup());
    assert_eq!(
        objects,
        [(1, 200.0)],
        "one object cluster, the new canvas, 200 pt wide"
    );
    let (_, alone) = laid(&doc(false, &inline), &all_markup());
    assert_eq!(after, alone, "the page as with the new canvas alone");
}

#[test]
fn canvas_pair_original_shows_the_old_canvas_and_no_markup_the_new() {
    let pair = doc(true, &Float::default());
    assert_eq!(laid(&pair, &original()).0, [(0, 200.0)]);
    assert_eq!(laid(&pair, &no_markup()).0, [(1, 200.0)]);
}

#[test]
fn canvas_pair_floating_places_one_float() {
    let float = Float {
        wrap: Wrap::InFrontOfText,
        x: 30.0,
        y: 30.0,
        ..Default::default()
    };
    let pair = doc(true, &float);
    let media: Vec<String> = pair.body[0]
        .as_para()
        .expect("a paragraph")
        .objects
        .iter()
        .filter_map(|o| match o {
            ew_doc::para::InlineObject::Image { media, .. } => Some(media.as_str().to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(
        pictures(&pair, &all_markup()),
        [media[1].clone()],
        "the new canvas only"
    );
    assert_eq!(
        pictures(&pair, &original()),
        [media[0].clone()],
        "Original: the old one"
    );
}
