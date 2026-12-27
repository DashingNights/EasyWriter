//! `picture.crop` on a floating picture that is turned or flipped keeps what stays visible where it is drawn on
//! the page, as Word does. The expected points come from how a drawing is drawn (mirrored, then turned about its frame's centre:
//! DrawingML `a:xfrm`, ECMA-376 §20.1.7.6), never from the crop's own arithmetic. `picture.change` on a photo that Word turned by its
//! frame is held to the same points.

use ew_geom::Spin;

use super::{InlineObject, Session, json, png, selected};

/// An 80 by 60 pt floating picture (square wrap), turned `rot` degrees and flipped as given.
fn turned(rot: f32, flip_h: bool, flip_v: bool) -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    let bytes = png(&image::DynamicImage::new_rgba8(80, 60)).expect("a png");
    let data = crate::cmd::insert::base64_encode(&bytes);
    s.run("insert.picture", &json!({"data": data}))
        .expect("inserted");
    s.run(
        "picture.size",
        &json!({"width": 80.0, "height": 60.0, "lockAspect": false}),
    )
    .expect("sized");
    s.run("arrange.wrap", &json!({"wrap": "square"}))
        .expect("floating");
    s.run(
        "arrange.rotation",
        &json!({"degrees": rot, "flipH": flip_h, "flipV": flip_v}),
    )
    .expect("turned");
    s
}

/// The selected picture's offsets, size, crop and spin.
struct Shown {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    crop: [f32; 4],
    spin: Spin,
}

fn shown(s: &Session) -> Shown {
    match selected(s) {
        Some((
            _,
            InlineObject::Image {
                w, h, crop, float, ..
            },
        )) => Shown {
            x: float.x,
            y: float.y,
            w,
            h,
            crop,
            spin: Spin::new(float.rot, float.flip_h, float.flip_v),
        },
        other => panic!("expected a picture, got {other:?}"),
    }
}

impl Shown {
    /// Where the point at fractions `(u, v)` of the picture's whole source is drawn, in the anchor's points: its place in the
    /// unturned frame, mirrored and turned about the frame's centre.
    fn page_of(&self, u: f32, v: f32) -> (f32, f32) {
        let [l, t, r, b] = self.crop;
        let fx = self.x + (u - l) / (1.0 - l - r) * self.w;
        let fy = self.y + (v - t) / (1.0 - t - b) * self.h;
        self.spin
            .apply(self.x + self.w / 2.0, self.y + self.h / 2.0, fx, fy)
    }
}

/// Crops `share` of the source's side `side` (0 left, 1 top, 2 right, 3 bottom) with the frame's new size, as a crop handle's
/// release sends it.
fn crop_side(s: &mut Session, side: usize, share: f32) {
    let mut sides = [0.0_f32; 4];
    sides[side] = share;
    let across = side % 2 == 0;
    let (w, h) = if across {
        (80.0 * (1.0 - share), 60.0)
    } else {
        (80.0, 60.0 * (1.0 - share))
    };
    s.run(
        "picture.crop",
        &json!({"left": sides[0], "top": sides[1], "right": sides[2], "bottom": sides[3], "width": w, "height": h}),
    )
    .expect("cropped");
}

fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

/// The brief's case: an 80 by 60 frame turned 90 degrees is drawn 60 wide and 80 tall about the same centre, and its source's
/// right side is drawn at the bottom. Cropping 20 pt from the right raises the bottom by 20 and leaves the top, left and right
/// where they were: a 60 by 60 square at (x + 10, y - 10), which turned about its own centre is the same square.
#[test]
fn cropping_the_right_of_a_quarter_turned_picture_raises_its_bottom_only() {
    let mut s = turned(90.0, false, false);
    let before = shown(&s);
    crop_side(&mut s, 2, 0.25);
    let after = shown(&s);
    assert!(
        (after.x - (before.x + 10.0)).abs() < 0.01 && (after.y - (before.y - 10.0)).abs() < 0.01,
        "({}, {}) -> ({}, {})",
        before.x,
        before.y,
        after.x,
        after.y
    );
    assert_eq!(
        (after.w, after.h),
        (60.0, 60.0),
        "the frame is what the crop leaves"
    );
}

/// A photo of 40 by 60 px whose file holds it as 60 by 40 px with the note (EXIF orientation 6) that it is shown turned a quarter
/// clockwise.
const TURNED_PHOTO: &[u8] = include_bytes!("../../../../../geom/tests/fixtures/photo-turn-6.jpg");

/// A floating photo as Word places it, the file's own bytes in a frame of 80 by 60 pt turned `rot` degrees, with a quarter of its
/// stored left cropped and a wrap point at its stored top left; then changed to the same photo.
fn photo_changed(rot: f32) -> (Shown, Session) {
    let mut s = turned(rot, false, false);
    let key = s.doc.add_media(TURNED_PHOTO.to_vec(), "jpeg");
    let (pos, _) = selected(&s).expect("the picture");
    super::engine_pictures_2::as_in_file(&mut s, &pos, |p| {
        p.media = key.clone();
        p.crop = [0.25, 0.0, 0.0, 0.0];
        p.float.wrap_polygon =
            ew_doc::wrap::WrapPolygon::new(true, [(0, 0), (21_600, 5_400), (0, 21_600)])
                .map(std::sync::Arc::new);
    });
    let before = shown(&s);
    let data = crate::cmd::insert::base64_encode(TURNED_PHOTO);
    s.run("picture.change", &json!({"data": data}))
        .expect("changed");
    (before, s)
}

/// The new photo's pixels are upright, so the frame has no turn, and each point of the photo is drawn where it was: the point at
/// fractions (u, v) of the stored pixels is at (1 - v, u) of the upright ones.
#[test]
fn changing_a_photo_whose_frame_holds_its_turn_leaves_the_new_photo_upright() {
    let (before, s) = photo_changed(90.0);
    let after = shown(&s);
    assert!(after.spin.is_identity());
    assert_eq!((after.w, after.h), (60.0, 80.0));
    assert_eq!(after.crop, [0.0, 0.25, 0.0, 0.0]);
    for (u, v) in [(0.25, 0.0), (1.0, 0.0), (1.0, 1.0), (0.25, 1.0)] {
        let (was, now) = (before.page_of(u, v), after.page_of(1.0 - v, u));
        assert!(near(was, now), "({u}, {v}) moved {was:?} -> {now:?}");
    }
    let Some((_, InlineObject::Image { media, float, .. })) = selected(&s) else {
        panic!("a picture")
    };
    let stored = &s.doc.media[media.as_str()];
    assert_eq!(ew_geom::picture::dimensions(stored), Some((40, 60)));
    let wrap = float.wrap_polygon.as_ref().expect("its wrap points");
    assert_eq!(wrap.points, [[21_600, 0], [16_200, 21_600], [0, 0]]);
}

#[test]
fn changing_a_photo_turned_otherwise_than_its_note_keeps_the_frame() {
    let (before, s) = photo_changed(30.0);
    let after = shown(&s);
    assert_eq!(after.spin, before.spin);
    assert_eq!(
        (after.x, after.y, after.w, after.h, after.crop),
        (before.x, before.y, before.w, before.h, before.crop)
    );
}

/// Each side cropped by a quarter, turned 0, 90, 180 and 270 degrees, flipped and both, and turned by an odd angle: the corners
/// of what stays visible (the side opposite the crop among them) are drawn where they were. Upright and unflipped this is the
/// crop that moved only by the left and top trim before the fix.
#[test]
fn cropping_a_turned_or_flipped_picture_keeps_every_side_not_cropped_where_it_is_drawn() {
    let cases = [
        (0.0, false, false),
        (0.0, true, true),
        (90.0, false, false),
        (180.0, false, false),
        (270.0, false, false),
        (90.0, true, false),
        (180.0, true, true),
        (270.0, false, true),
        (30.0, true, false),
    ];
    for (rot, flip_h, flip_v) in cases {
        for side in 0..4 {
            let mut s = turned(rot, flip_h, flip_v);
            let before = shown(&s);
            crop_side(&mut s, side, 0.25);
            let after = shown(&s);
            // What stays of the source: a quarter off `side`.
            let (u0, u1) = match side {
                0 => (0.25, 1.0),
                2 => (0.0, 0.75),
                _ => (0.0, 1.0),
            };
            let (v0, v1) = match side {
                1 => (0.25, 1.0),
                3 => (0.0, 0.75),
                _ => (0.0, 1.0),
            };
            for (u, v) in [(u0, v0), (u1, v0), (u1, v1), (u0, v1)] {
                let (was, now) = (before.page_of(u, v), after.page_of(u, v));
                assert!(
                    near(was, now),
                    "turned {rot}, flipped {flip_h}/{flip_v}, side {side} cropped: source ({u}, {v}) moved {was:?} -> {now:?}"
                );
            }
        }
    }
}

/// Aligned on one axis only (`h_align` set, `v_align` none): the alignment owns the horizontal place, so the offset `x` stays
/// whatever the crop does, and the vertical offset still moves. An 80 by 60 picture turned 90 degrees and cropped 20 pt from the
/// right is drawn 60 wide and 60 tall about a centre 10 pt higher than the frame's. Its drawn top (centre minus half the drawn
/// height, which is the frame's width when turned a quarter) stays and its drawn bottom rises by 20.
#[test]
fn cropping_the_right_of_a_quarter_turned_picture_aligned_on_one_axis_raises_its_bottom_only() {
    let mut s = turned(90.0, false, false);
    s.run("arrange.align", &json!({"value": "center"}))
        .expect("aligned across");
    let before = shown(&s);
    crop_side(&mut s, 2, 0.25);
    let after = shown(&s);
    assert_eq!(
        after.x, before.x,
        "the alignment keeps the horizontal place"
    );
    // A quarter turn draws the frame's width as the height.
    let drawn = |p: &Shown| (p.y + p.h / 2.0 - p.w / 2.0, p.y + p.h / 2.0 + p.w / 2.0);
    let (was, now) = (drawn(&before), drawn(&after));
    assert!(
        (was.0 - now.0).abs() < 0.01 && ((was.1 - 20.0) - now.1).abs() < 0.01,
        "drawn top and bottom {was:?} -> {now:?}"
    );
}
