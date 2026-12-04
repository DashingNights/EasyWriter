//! `picture.colorAt` reads the picture's own pixel under a page point with its crop, turn and mirror undone. The
//! expected page point of a pixel comes from how a drawing is drawn (its crop stretched over the frame, then mirrored and turned
//! about the frame's centre: DrawingML `a:srcRect` and `a:xfrm`, ECMA-376 §20.1.8.55 and §20.1.7.6), and its colour from how the
//! test made the bitmap, never from the query's own arithmetic.

use ew_geom::Spin;

use super::{InlineObject, Session, json, png, selected};

/// The colour the test bitmap has at pixel (x, y): each pixel its own.
fn colour(x: u32, y: u32) -> [u8; 3] {
    [(x * 3) as u8, (y * 4) as u8, 7]
}

/// A floating picture of an 80 by 60 pixel bitmap drawn 1 pt a pixel, its left quarter cropped off (60 by 60 pt) and turned
/// 90 degrees clockwise.
fn cropped_and_turned() -> Session {
    let img = image::RgbaImage::from_fn(80, 60, |x, y| {
        let [r, g, b] = colour(x, y);
        image::Rgba([r, g, b, 255])
    });
    let bytes = png(&image::DynamicImage::ImageRgba8(img)).expect("a png");
    let mut s = Session::new(ew_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&bytes);
    s.run("insert.picture", &json!({"data": data}))
        .expect("inserted");
    for (id, args) in [
        (
            "picture.size",
            json!({"width": 80.0, "height": 60.0, "lockAspect": false}),
        ),
        ("arrange.wrap", json!({"wrap": "square"})),
        (
            "picture.crop",
            json!({"left": 0.25, "width": 60.0, "height": 60.0}),
        ),
        ("arrange.rotation", json!({"degrees": 90.0})),
    ] {
        s.run(id, &args).expect(id);
    }
    s
}

/// Where the centre of bitmap pixel (x, y) is drawn on page 0: its place across the cropped source stretched over the frame
/// the layout gave the picture, then mirrored and turned about the frame's centre as the picture's own settings say.
fn drawn_at(s: &mut Session, x: u32, y: u32) -> (f32, f32) {
    let (pos, o) = selected(s).expect("the picture is selected");
    let InlineObject::Image { crop, float, .. } = o else {
        panic!("a picture");
    };
    let hit = s.layout().object(&pos, 0).expect("laid out on page 0");
    let r = hit.rect;
    let [l, t, right, b] = crop;
    let (u, v) = ((x as f32 + 0.5) / 80.0, (y as f32 + 0.5) / 60.0);
    let fx = r.x + (u - l) / (1.0 - l - right) * r.w;
    let fy = r.y + (v - t) / (1.0 - t - b) * r.h;
    Spin::new(float.rot, float.flip_h, float.flip_v).apply(r.x + r.w / 2.0, r.y + r.h / 2.0, fx, fy)
}

fn color_at(s: &mut Session, x: f32, y: f32) -> serde_json::Value {
    s.run("picture.colorAt", &json!({"page": 0, "x": x, "y": y}))
        .expect("a pure query")
}

#[test]
fn on_a_cropped_and_turned_picture_the_colour_under_a_point_is_the_bitmaps_pixel_drawn_there() {
    let mut s = cropped_and_turned();
    let (_, o) = selected(&s).expect("selected");
    let InlineObject::Image { crop, float, .. } = o else {
        panic!("a picture");
    };
    assert_eq!(crop[0], 0.25, "the left quarter is cropped");
    assert_eq!(float.rot, 90.0, "turned a quarter");
    for (x, y) in [(50, 10), (20, 0), (79, 59), (33, 41)] {
        let (px, py) = drawn_at(&mut s, x, y);
        let [r, g, b] = colour(x, y);
        assert_eq!(
            color_at(&mut s, px, py),
            json!(format!("{r:02X}{g:02X}{b:02X}")),
            "pixel ({x}, {y}) drawn at ({px}, {py})"
        );
    }
}

#[test]
fn off_the_picture_and_on_the_cropped_away_part_there_is_no_colour() {
    let mut s = cropped_and_turned();
    // The cropped-off quarter (bitmap x below 20) is not drawn: the point it would be drawn at is off the frame.
    let (px, py) = drawn_at(&mut s, 5, 30);
    assert_eq!(color_at(&mut s, px, py), serde_json::Value::Null);
    let (pos, _) = selected(&s).expect("selected");
    let hit = s.layout().object(&pos, 0).expect("laid out");
    assert_eq!(
        color_at(&mut s, hit.rect.x - 40.0, hit.rect.y - 40.0),
        serde_json::Value::Null
    );
}

#[test]
fn the_clear_runs_are_the_cells_whose_pixel_the_transparent_colour_clears() {
    // A 20 by 10 bitmap, white on its left half and blue on its right, with white made clear.
    let img = image::RgbaImage::from_fn(20, 10, |x, _| {
        if x < 10 {
            image::Rgba([255, 255, 255, 255])
        } else {
            image::Rgba([40, 90, 200, 255])
        }
    });
    let bytes = png(&image::DynamicImage::ImageRgba8(img)).expect("a png");
    let mut s = Session::new(ew_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&bytes);
    s.run("insert.picture", &json!({"data": data}))
        .expect("inserted");
    let runs = |s: &mut Session| {
        s.run("picture.clearRuns", &json!({"cols": 4, "rows": 2}))
            .expect("a pure query")["runs"]
            .clone()
    };
    assert_eq!(runs(&mut s), json!([]), "nothing is clear yet");
    s.run("picture.transparentColor", &json!({"color": "FFFFFF"}))
        .expect("set");
    // Each row's two left cells, of four across.
    assert_eq!(runs(&mut s), json!([[0, 0, 2], [1, 0, 2]]));
}
