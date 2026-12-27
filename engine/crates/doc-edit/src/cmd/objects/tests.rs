use super::*;

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        if x > 2 && x < w - 3 && y > 2 && y < h - 3 {
            image::Rgba([200, 30, 30, 255])
        } else {
            image::Rgba([255, 255, 255, 255])
        }
    });
    let mut b = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
        .unwrap();
    b
}
/// The laid-out area of the only picture or shape (not a text box).
fn object_area(s: &mut Session) -> ew_doc_layout::hit::ObjectHit {
    s.layout().find_object(0, |o| o.text_box.is_none()).unwrap()
}

/// What a click and a handle or body drag do in the editor (#142, #82): hit-test the object,
/// select it, then resize and move it with `arrange.bounds`.
fn click_resize_and_drag(insert: &str, params: Value) {
    use ew_doc::para::Wrap;
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Some text "}))
        .unwrap();
    s.run(insert, &params).unwrap();
    assert!(selected(&s).is_some(), "{insert}: a new object is selected");
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("text.insert", &json!({"text": " more text"}))
        .unwrap();
    assert!(
        selected(&s).is_none(),
        "{insert}: typing moved off the object"
    );
    // Click: the hit test finds it, and selecting its character selects the object.
    let o = object_area(&mut s);
    let (cx, cy) = (o.rect.x + o.rect.w / 2.0, o.rect.y + o.rect.h / 2.0);
    let hit = s
        .layout()
        .object_at(o.page, cx, cy, 4.0)
        .unwrap_or_else(|| panic!("{insert}: click misses it"));
    assert_eq!(hit.pos(), o.pos());
    let end = Pos {
        off: o.off + ew_doc::para::OBJ.len_utf8(),
        ..o.pos()
    };
    s.run("select.range", &json!({"anchor": o.pos(), "focus": end}))
        .unwrap();
    assert!(selected(&s).is_some(), "{insert}: not selected");
    // Resize by a handle: stays inline.
    s.run("arrange.bounds", &json!({"width": 160, "height": 90}))
        .unwrap();
    let o = object_area(&mut s);
    assert_eq!(
        (o.rect.w, o.rect.h, o.wrap),
        (160.0, 90.0, Wrap::Inline),
        "{insert}"
    );
    // Drag the body: it floats with Square wrap where it was dropped, still selected.
    let r = s
        .run("arrange.bounds", &json!({"page": 0, "x": 250, "y": 300}))
        .unwrap();
    assert_eq!(r["object"]["float"]["wrap"], "square", "{insert}");
    let o = object_area(&mut s);
    assert_eq!(
        (o.page, o.rect.x, o.rect.y, o.rect.w, o.rect.h),
        (0, 250.0, 300.0, 160.0, 90.0),
        "{insert}"
    );
    assert!(selected(&s).is_some());
    // Arrow keys nudge it once it floats.
    s.run("arrange.nudge", &json!({"dx": 6, "dy": -2})).unwrap();
    let n = object_area(&mut s).rect;
    assert!(
        (n.x - 256.0).abs() < 0.01 && (n.y - 298.0).abs() < 0.01,
        "{insert}: {n:?}"
    );
    // The text around it is untouched, and each change is one undo step.
    assert_eq!(
        s.doc
            .plain_text(StoryRef::Body)
            .replace(ew_doc::para::OBJ, ""),
        "Some text  more text"
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(
        (object_area(&mut s).rect.x, object_area(&mut s).rect.y),
        (250.0, 300.0),
        "{insert}"
    );
}

/// Ctrl+drag: a copy lands where dropped and is selected; the original stays, the clipboard
/// is untouched, and it is one undo step.
#[test]
fn copy_to_drops_a_copy_and_leaves_the_original() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Some text "}))
        .unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle"}))
        .unwrap();
    s.run(
        "arrange.bounds",
        &json!({"width": 100, "height": 60, "page": 0, "x": 100, "y": 200}),
    )
    .unwrap();
    s.clipboard_text = "keep".into();
    let count = |s: &Session| {
        s.doc
            .para(StoryRef::Body, &ew_doc::Path::top(0))
            .unwrap()
            .objects
            .len()
    };
    assert_eq!(count(&s), 1);
    s.run("arrange.copyTo", &json!({"page": 0, "x": 300, "y": 200}))
        .unwrap();
    assert_eq!(count(&s), 2);
    assert_eq!(s.clipboard_text, "keep");
    let (_, sel) = selected(&s).unwrap();
    assert!(matches!(sel, InlineObject::Shape { .. }));
    let at = s
        .layout()
        .find_object(0, |o| (o.rect.x - 300.0).abs() < 0.5)
        .expect("the copy is at the drop point");
    assert_eq!(at.pos(), selected(&s).unwrap().0);
    assert!(
        s.layout()
            .find_object(0, |o| (o.rect.x - 100.0).abs() < 0.5)
            .is_some(),
        "the original stays"
    );
    assert!(s.run("arrange.copyTo", &json!({"page": 0})).is_err());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(count(&s), 1);
}

/// The body's top-level paragraphs, an object's character shown as ▣.
fn body_text(s: &Session) -> String {
    (0..2)
        .filter_map(|i| s.doc.para(StoryRef::Body, &ew_doc::Path::top(i)))
        .map(|p| p.text.replace(ew_doc::para::OBJ, "▣"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Two paragraphs, the second starting with an inline picture (bold, so its formatting can be
/// followed), selected.
fn inline_picture_session() -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "First paragraph."}))
        .unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data, "width": 100}))
        .unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " second paragraph."}))
        .unwrap();
    let pic = Pos::body(1, 0);
    s.run("select.range", &json!({"anchor": pic, "focus": Pos { off: pic.off + ew_doc::para::OBJ.len_utf8(), ..pic.clone() }})).unwrap();
    assert!(selected(&s).is_some_and(|(_, o)| !o.is_floating()));
    s
}

/// #2234: dragging an In Line with Text picture into the text (`to`) moves it there and it stays
/// inline, with its formatting, selected, in one undo step; it never floats.
#[test]
fn an_inline_picture_dragged_into_the_text_stays_inline() {
    let mut s = inline_picture_session();
    let text = body_text;
    assert_eq!(text(&s), "First paragraph.\n▣ second paragraph.");
    // Into the first paragraph, after "First".
    let r = s
        .run("arrange.bounds", &json!({"to": Pos::body(0, 5)}))
        .unwrap();
    assert_eq!(text(&s), "First▣ paragraph.\n second paragraph.");
    assert_eq!(r["object"]["float"]["wrap"], "inline", "{r}");
    let (pos, obj) = selected(&s).expect("still selected");
    assert_eq!(pos, Pos::body(0, 5));
    assert!(!obj.is_floating());
    assert!(
        s.doc.para_at(&pos).unwrap().props_of_char(pos.off).bold == Some(true),
        "keeps its run's formatting"
    );
    // Later in its own paragraph (after "paragraph", counted with it still there): the offset
    // accounts for its own character leaving.
    s.run("arrange.bounds", &json!({"to": Pos::body(0, 18)}))
        .unwrap();
    assert_eq!(text(&s), "First paragraph▣.\n second paragraph.");
    // Each move is one undo step.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(text(&s), "First▣ paragraph.\n second paragraph.");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(text(&s), "First paragraph.\n▣ second paragraph.");
    // Dropped on itself (either side): nothing changes.
    let here = selected(&s).unwrap().0;
    s.run("arrange.bounds", &json!({"to": here})).unwrap();
    s.run(
        "arrange.bounds",
        &json!({"to": Pos { off: here.off + ew_doc::para::OBJ.len_utf8(), ..here.clone() }}),
    )
    .unwrap();
    assert_eq!(text(&s), "First paragraph.\n▣ second paragraph.");
    assert_eq!(selected(&s).unwrap().0, here);
}

/// `to` is only for In Line with Text objects, in their own text; bad targets change nothing.
#[test]
fn moving_into_the_text_refuses_bad_targets() {
    let mut s = inline_picture_session();
    let before = body_text(&s);
    for bad in [
        json!({"to": "junk"}),
        json!({"to": {"story": "body", "path": [9], "off": 0}}),
        json!({"to": Pos::body(0, 0), "x": 10, "y": 10}),
        json!({"to": {"story": {"part": 99}, "path": [0], "off": 0}}),
    ] {
        assert!(s.run("arrange.bounds", &bad).is_err(), "{bad}");
        assert!(s.run("arrange.copyTo", &bad).is_err(), "{bad}");
    }
    // A huge offset is clamped to the paragraph's end.
    s.run(
        "arrange.bounds",
        &json!({"to": {"story": "body", "path": [0], "off": 999_999}}),
    )
    .unwrap();
    assert_eq!(body_text(&s), "First paragraph.▣\n second paragraph.");
    assert_ne!(body_text(&s), before);
    // A floating object is moved by x/y, not into the text.
    s.run("arrange.bounds", &json!({"page": 0, "x": 200, "y": 300}))
        .unwrap();
    assert!(
        s.run("arrange.bounds", &json!({"to": Pos::body(1, 0)}))
            .is_err()
    );
}

/// Ctrl+drag of an inline picture into the text: a copy lands there, inline and selected; the
/// original stays.
#[test]
fn copying_an_inline_picture_into_the_text() {
    let mut s = inline_picture_session();
    s.clipboard_text = "keep".into();
    s.run("arrange.copyTo", &json!({"to": Pos::body(0, 5)}))
        .unwrap();
    assert_eq!(body_text(&s), "First▣ paragraph.\n▣ second paragraph.");
    let (pos, obj) = selected(&s).expect("the copy is selected");
    assert_eq!(pos, Pos::body(0, 5));
    assert!(!obj.is_floating());
    assert_eq!(s.clipboard_text, "keep");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(body_text(&s), "First paragraph.\n▣ second paragraph.");
}

#[test]
fn shapes_can_be_clicked_resized_and_dragged() {
    for kind in ["rectangle", "ellipse", "star", "arrow"] {
        click_resize_and_drag("insert.shape", json!({"kind": kind}));
    }
}

#[test]
fn pictures_can_be_clicked_resized_and_dragged() {
    let data = super::super::insert::base64_encode(&png(20, 10));
    click_resize_and_drag("insert.picture", json!({"data": data, "width": 100}));
}

/// #965: a picture or icon inserted by a command leaves the caret after it, so a script's next
/// Enter or typing keeps it (and the saved file has it); Picture Format commands still reach it.
#[test]
fn typing_after_an_inserted_picture_keeps_it() {
    let data = super::super::insert::base64_encode(&png(20, 10));
    for (id, params) in [
        ("insert.picture", json!({"data": data, "width": 100})),
        ("insert.icon", json!({"id": "sun"})),
    ] {
        let mut s = Session::new(ew_doc::Document::new());
        s.run("text.insert", &json!({"text": "x"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run(id, &params).unwrap();
        assert!(s.sel.is_collapsed(), "{id}: caret, not a selection");
        assert!(
            selected(&s).is_some(),
            "{id}: still the object Picture Format acts on"
        );
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "cap"})).unwrap();
        assert_eq!(
            s.run("arrange.selectionPane", &json!({}))
                .unwrap()
                .as_array()
                .map(Vec::len),
            Some(1),
            "{id}"
        );
        let paras: Vec<String> = s
            .doc
            .body
            .iter()
            .filter_map(|b| match &**b {
                ew_doc::Block::Para(p) => Some(p.text.replace(ew_doc::para::OBJ, "#")),
                _ => None,
            })
            .collect();
        assert_eq!(paras, ["X", "#", "cap"], "{id}");
        let docx = crate::io::save_bytes("p.docx", &s.doc).unwrap();
        assert!(
            docx.windows(11).any(|w| w == b"word/media/"),
            "{id}: the saved file keeps the picture"
        );
    }
}

/// #965: two pictures inserted by commands in a row are both kept; the second doesn't
/// replace the first.
#[test]
fn two_inserted_pictures_in_a_row_are_both_kept() {
    let data = super::super::insert::base64_encode(&png(20, 10));
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run("insert.picture", &json!({"data": data})).unwrap();
    assert_eq!(
        s.run("arrange.selectionPane", &json!({}))
            .unwrap()
            .as_array()
            .map(Vec::len),
        Some(2)
    );
}

/// #2019: Insert › Shapes adds each new shape beside the selected one, as Word draws it, so
/// shapes inserted in a row are all kept (the second used to replace the first, which stays
/// selected after its insert). Selected text stays too, and the new shape is selected.
#[test]
fn shapes_inserted_in_a_row_are_all_kept_and_keep_selected_text() {
    let objects = |s: &mut Session| {
        s.run("arrange.selectionPane", &json!({}))
            .unwrap()
            .as_array()
            .map(Vec::len)
    };
    let mut s = Session::new(ew_doc::Document::new());
    for kind in ["rectangle", "ellipse", "star"] {
        s.run("insert.shape", &json!({"kind": kind})).unwrap();
    }
    assert_eq!(objects(&mut s), Some(3));

    let mut s = Session::new(ew_doc::Document::from_text("Kiln room"));
    s.run("select.text", &json!({"text": "Kiln"})).unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle"}))
        .unwrap();
    let text = s.doc.plain_text(StoryRef::Body);
    assert!(
        text.starts_with("Kiln") && text.ends_with(" room"),
        "{text:?}"
    );
    assert_eq!(objects(&mut s), Some(1));
    let (a, b) = s.sel.ordered();
    let obj = ew_doc::para::OBJ.len_utf8();
    assert_eq!(
        (a.off, b.off),
        (4, 4 + obj),
        "the new shape, after the text, is selected"
    );
}

/// Insert › Pictures does replace a selected picture, as Word does (checked in Word for
/// Windows while fixing #2019): only shapes are added beside the selection.
#[test]
fn an_inserted_picture_replaces_a_selected_picture() {
    let data = super::super::insert::base64_encode(&png(20, 10));
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.sel = crate::Selection {
        anchor: Pos::body(0, 0),
        focus: Pos::body(0, ew_doc::para::OBJ.len_utf8()),
    };
    s.run("insert.picture", &json!({"data": data})).unwrap();
    assert_eq!(
        s.run("arrange.selectionPane", &json!({}))
            .unwrap()
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

/// A PNG whose header (valid CRC) declares `w` × `h` pixels, with one pixel of data.
fn header_only_png(w: u32, h: u32) -> Vec<u8> {
    let mut b = png(8, 8);
    b[16..20].copy_from_slice(&w.to_be_bytes());
    b[20..24].copy_from_slice(&h.to_be_bytes());
    let mut crc = 0xffff_ffffu32;
    for &byte in &b[12..29] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    b[29..33].copy_from_slice(&(!crc).to_be_bytes());
    b
}

#[test]
fn picture_edits_refuse_an_over_budget_header_before_decoding() {
    // Inserting reads the size only; every edit then refuses it from the header (#3644, #3647).
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.picture",
        &json!({"data": super::super::insert::base64_encode(&header_only_png(20_000, 20_000))}),
    )
    .unwrap();
    let media = s.doc.media.len();
    for (id, v) in [
        ("picture.corrections", json!({"brightness": 10})),
        (
            "picture.color",
            json!({"mode": "saturation", "saturation": 0}),
        ),
        ("picture.removeBackground", json!({})),
        ("picture.style", json!({"style": "shadow"})),
    ] {
        let e = s.run(id, &v).unwrap_err().to_string();
        assert!(e.contains("too large to edit"), "{id}: {e}");
    }
    assert_eq!(s.doc.media.len(), media, "nothing was added");
}

/// The Shadow style before #3647: the rectangle blurred with `image`'s Gaussian.
fn blurred_shadow(img: &image::DynamicImage) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    let off = (w.max(h) / 40).max(4);
    let mut out = image::RgbaImage::from_pixel(w + off * 2, h + off * 2, image::Rgba([0, 0, 0, 0]));
    let shadow = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 90]));
    let mut padded =
        image::RgbaImage::from_pixel(w + off * 2, h + off * 2, image::Rgba([0, 0, 0, 0]));
    image::imageops::overlay(
        &mut padded,
        &shadow,
        (off + off / 2) as i64,
        (off + off / 2) as i64,
    );
    let blurred = image::DynamicImage::ImageRgba8(padded)
        .blur(off as f32 / 2.0)
        .to_rgba8();
    image::imageops::overlay(&mut out, &blurred, 0, 0);
    image::imageops::overlay(&mut out, &img.to_rgba8(), 0, 0);
    out
}

/// #3647: the shadow drawn from two profiles looks like the blur it replaces.
#[test]
fn the_shadow_style_matches_the_blur_it_replaces() {
    for (w, h) in [(80, 40), (400, 220), (37, 300)] {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (x * 7) as u8,
                (y * 5) as u8,
                90,
                if (x + y) % 3 == 0 { 255 } else { 120 },
            ])
        }));
        let new = picture_style(img.clone(), "shadow").unwrap().to_rgba8();
        let old = blurred_shadow(&img);
        assert_eq!(new.dimensions(), old.dimensions());
        let worst = new
            .pixels()
            .zip(old.pixels())
            .flat_map(|(a, b)| a.0.into_iter().zip(b.0).map(|(a, b)| a.abs_diff(b)))
            .max();
        assert!(worst.is_some_and(|d| d <= 2), "{w} x {h}: {worst:?}");
    }
}

/// #3647: Remove Background fills a span at a time, so its stack stays near the border's seeds
/// instead of growing with the picture, and it clears the same region.
#[test]
fn remove_background_keeps_a_small_stack() {
    let mut uniform = image::RgbaImage::from_pixel(2000, 2000, image::Rgba([250, 250, 250, 255]));
    let most = clear_background(&mut uniform, 30.0);
    assert!(most <= 4 * (2000 + 2000) + 8, "{most}");
    assert!(uniform.pixels().all(|p| p.0[3] == 0));
    // A square ring keeps what it encloses: only background reachable from the border goes.
    let mut ring = image::RgbaImage::from_fn(60, 60, |x, y| {
        let d = (x as i32 - 30).abs().max((y as i32 - 30).abs());
        if (10..14).contains(&d) {
            image::Rgba([200, 20, 20, 255])
        } else {
            image::Rgba([255, 255, 255, 255])
        }
    });
    clear_background(&mut ring, 30.0);
    assert_eq!(
        ring.get_pixel(0, 0).0,
        [255, 255, 255, 0],
        "outside: cleared, colour kept"
    );
    assert_eq!(ring.get_pixel(5, 30).0[3], 0);
    assert_eq!(ring.get_pixel(30, 18).0[3], 255, "the ring");
    assert_eq!(ring.get_pixel(30, 30).0[3], 255, "inside the ring");
    assert_eq!(clear_background(&mut image::RgbaImage::new(0, 0), 30.0), 0);
}

/// #3611: a style or border is drawn only when the picture it makes can still be drawn. On a
/// 1 × 2,000,000 picture Thick Frame asked for about 1.8 TB and aborted the process.
#[test]
fn picture_styles_and_borders_check_the_size_they_draw() {
    let mut thin = Vec::new();
    image::GrayImage::new(1, 2_000_000)
        .write_to(
            &mut std::io::Cursor::new(&mut thin),
            image::ImageFormat::Png,
        )
        .unwrap();
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.picture",
        &json!({"data": super::super::insert::base64_encode(&thin)}),
    )
    .unwrap();
    let media = s.doc.media.len();
    for (id, v) in [
        ("picture.style", json!({"style": "thickFrame"})),
        ("picture.style", json!({"style": "shadow"})),
        ("picture.style", json!({})),
        ("picture.border", json!({"width": 200})),
    ] {
        let e = s.run(id, &v).unwrap_err().to_string();
        assert!(e.contains("too large to edit"), "{id} {v}: {e}");
    }
    assert_eq!(s.doc.media.len(), media, "nothing was drawn");
    assert_eq!(grown(u32::MAX, 1, 1), None);
}

#[test]
fn picture_pipeline() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    assert!(selected(&s).is_some());
    s.run("picture.size", &json!({"width": 100})).unwrap();
    let (_, o) = selected(&s).unwrap();
    assert_eq!(obj_size(&o), (100.0, 50.0));
    let before = s.doc.media.len();
    s.run("picture.color", &json!({"mode": "grayscale"}))
        .unwrap();
    s.run("picture.removeBackground", &json!({})).unwrap();
    assert!(s.doc.media.len() > before);
    s.run("arrange.rotate", &json!({"direction": "right"}))
        .unwrap();
    // The frame keeps its size; it turns.
    assert_eq!(obj_size(&selected(&s).unwrap().1), (100.0, 50.0));
    s.run("picture.reset", &json!({})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    // Text on one side only (#354), one undo step; an unknown side is refused.
    let side = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.wrap_text;
    s.run("arrange.wrapText", &json!({"side": "largest"}))
        .unwrap();
    assert_eq!(side(&s), WrapText::Largest);
    assert!(
        s.run("arrange.wrapText", &json!({"side": "middle"}))
            .is_err()
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(side(&s), WrapText::BothSides);
    s.run("arrange.position", &json!({"preset": "topRight"}))
        .unwrap();
    let l = s.run("arrange.selectionPane", &json!({})).unwrap();
    assert_eq!(l.as_array().unwrap().len(), 1);
    let _ = s.layout();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    assert!(s.run("picture.crop", &json!({"left": 0.1})).is_err());
}

/// A `sharpen` too small to be a normal blur width must not reach the blur, which asserts on it.
#[test]
fn a_tiny_sharpen_value_does_not_panic() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    for sharpen in [-1e-40_f64, -1e-45, -1e-38, 1e-40, -1e-30, 0.0, -0.5] {
        s.run("picture.corrections", &json!({"sharpen": sharpen}))
            .unwrap_or_else(|e| panic!("sharpen {sharpen}: {e:?}"));
    }
}

/// Transparency is absolute from the original pixels: 80% then 0% is opaque again
/// (it used to stay faded), and repeating a value is idempotent. Corrections and color
/// re-set the same way: brightness 0 and saturation 100 restore the original.
#[test]
fn transparency_is_absolute_from_the_original() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    // EasyWriter engine-pictures-2: as it is shown (picture.data), its colour settings drawn on it.
    let rgba = |s: &mut Session| shown(s).pixels().map(|p| p.0).collect::<Vec<_>>();
    let alpha = |s: &mut Session| rgba(s).iter().map(|p| p[3]).collect::<Vec<_>>();
    let orig = rgba(&mut s);
    assert!(orig.iter().all(|p| p[3] == 255));
    s.run("picture.transparency", &json!({"percent": 80}))
        .unwrap();
    assert!(alpha(&mut s).iter().all(|&a| a == 51), "255 * 0.2");
    s.run("picture.transparency", &json!({"percent": 0}))
        .unwrap();
    assert_eq!(rgba(&mut s), orig, "back to opaque");
    s.run("picture.transparency", &json!({"percent": 50}))
        .unwrap();
    let once = rgba(&mut s);
    assert!(once.iter().all(|p| p[3] == 128), "255 * 0.5");
    s.run("picture.transparency", &json!({"percent": 50}))
        .unwrap();
    assert_eq!(rgba(&mut s), once, "repeating is idempotent");
    s.run("picture.transparency", &json!({"percent": 0}))
        .unwrap();
    s.run("picture.corrections", &json!({"brightness": 20}))
        .unwrap();
    assert_ne!(rgba(&mut s), orig);
    s.run("picture.corrections", &json!({"brightness": 0}))
        .unwrap();
    assert_eq!(rgba(&mut s), orig, "brightness 0 restores the original");
    s.run(
        "picture.color",
        &json!({"mode": "saturation", "saturation": 0}),
    )
    .unwrap();
    assert!(
        rgba(&mut s).iter().all(|p| p[0] == p[1] && p[1] == p[2]),
        "grayscale"
    );
    s.run(
        "picture.color",
        &json!({"mode": "saturation", "saturation": 100}),
    )
    .unwrap();
    assert_eq!(rgba(&mut s), orig, "saturation 100 is the original itself");
    s.run(
        "picture.color",
        &json!({"mode": "saturation", "saturation": 0}),
    )
    .unwrap();
    s.run("picture.reset", &json!({})).unwrap();
    assert_eq!(rgba(&mut s), orig, "reset still finds the original");
}

/// #2052: a picture style picked after another replaces it (Thick Frame then Simple Frame is
/// only the simple frame), a border replaces the border and keeps the style, an artistic
/// effect replaces the effect, and transparency 50% then 10% is 10%, as in Word.
#[test]
fn picture_styles_borders_and_effects_replace_the_last_one() {
    let picture = || {
        let mut s = Session::new(ew_doc::Document::new());
        s.run(
            "insert.picture",
            &json!({"data": super::super::insert::base64_encode(&png(80, 40))}),
        )
        .unwrap();
        s
    };
    let bitmap = |s: &Session| {
        let (_, o) = selected(s).unwrap();
        let InlineObject::Image { media, .. } = o else {
            panic!("a picture")
        };
        image::load_from_memory(&s.doc.media.get(media.as_str()).cloned().unwrap())
            .unwrap()
            .to_rgba8()
    };
    let after = |cmds: &[(&str, Value)]| {
        let mut s = picture();
        for (id, v) in cmds {
            s.run(id, v).unwrap();
        }
        bitmap(&s)
    };
    let (thick, simple) = (
        json!({"style": "thickFrame"}),
        json!({"style": "simpleFrame"}),
    );
    assert_eq!(
        after(&[
            ("picture.style", thick.clone()),
            ("picture.style", simple.clone())
        ]),
        after(&[("picture.style", simple.clone())])
    );
    let (wide, thin) = (json!({"width": 8}), json!({"width": 2}));
    assert_eq!(
        after(&[
            ("picture.style", thick.clone()),
            ("picture.border", wide.clone()),
            ("picture.border", thin.clone())
        ]),
        after(&[
            ("picture.style", thick.clone()),
            ("picture.border", thin.clone())
        ]),
        "a border replaces the border and keeps the style"
    );
    assert_eq!(
        after(&[("picture.border", wide), ("picture.style", simple.clone())]),
        after(&[("picture.style", simple)]),
        "a style replaces the border too"
    );
    assert_eq!(
        after(&[
            ("picture.effects", json!({"effect": "invert"})),
            ("picture.effects", json!({"effect": "posterize"}))
        ]),
        after(&[("picture.effects", json!({"effect": "posterize"}))])
    );
    assert_eq!(
        after(&[
            ("picture.effects", json!({"effect": "invert"})),
            ("picture.effects", json!({"effect": "none"}))
        ]),
        bitmap(&picture())
    );
    let mut faded = picture();
    faded
        .run("picture.transparency", &json!({"percent": 50}))
        .unwrap();
    faded
        .run("picture.transparency", &json!({"percent": 10}))
        .unwrap();
    assert!(
        shown(&mut faded).pixels().all(|p| p.0[3] == 230),
        "255 * 0.9"
    );

    // Undo then a new edit reusing the drawn bitmap's media key starts from what is there.
    let mut s = picture();
    s.run("picture.style", &thick).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    s.run("picture.effects", &json!({"effect": "invert"}))
        .unwrap();
    s.run("picture.border", &json!({"width": 2})).unwrap();
    let (w, h) = bitmap(&s).dimensions();
    assert_eq!(
        (w, h),
        (84, 44),
        "the effect and a 2 px border, no thick frame from before the undo"
    );
}

/// #513: Wrap Text › Fix Position on Page / Move with Text re-anchor a floating picture
/// vertically without moving it; one undo step each; an inline picture can't.
#[test]
fn move_with_text_and_fix_position_keep_the_picture_in_place() {
    use ew_doc::para::Anchor;
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "First paragraph\nSecond"}))
        .unwrap();
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data, "width": 100}))
        .unwrap();
    assert!(
        s.run("arrange.moveWithText", &json!({"value": false}))
            .is_err(),
        "inline: no anchoring"
    );
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    let v_rel = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.v_rel;
    let with_text = |s: &Session| moves_with_text(selected(s).unwrap().1.frame().unwrap().2);
    let rect = |s: &mut Session| {
        let pos = selected(s).unwrap().0;
        s.layout().object(&pos, 0).unwrap().rect
    };
    let before = rect(&mut s);
    s.run("arrange.moveWithText", &json!({"value": false}))
        .unwrap();
    assert_eq!(v_rel(&s), Anchor::Page);
    assert!(!with_text(&s));
    assert!((rect(&mut s).y - before.y).abs() < 0.01, "it stays put");
    s.run("arrange.moveWithText", &json!({"value": true}))
        .unwrap();
    assert!(with_text(&s));
    assert!((rect(&mut s).y - before.y).abs() < 0.01, "it stays put");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(v_rel(&s), Anchor::Page);
}

/// engine-fidelity-4: a floating picture sized relative to the page (`Float::rel_w`) gets an absolute size when resized, as in
/// Word, by a handle drag and by the Size command alike; before, only its stored size changed and the relative side stayed.
#[test]
fn resizing_a_relative_picture_makes_its_size_absolute() {
    use ew_doc::para::Anchor;
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Some text"})).unwrap();
    let data = super::super::insert::base64_encode(&png(40, 20));
    s.run("insert.picture", &json!({"data": data, "width": 100}))
        .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    let pos = selected(&s).unwrap().0;
    let relative = |s: &mut Session| {
        edit_obj(s, &pos, |o| {
            if let Some(f) = o.float_mut() {
                f.rel_w = Some((Anchor::Margin, 0.5));
            }
        })
        .unwrap();
    };
    let width = |s: &mut Session| s.layout().object(&pos, 0).unwrap().rect.w;
    relative(&mut s);
    assert!(
        width(&mut s) > 200.0,
        "half the text width: {}",
        width(&mut s)
    );
    s.run("arrange.bounds", &json!({"width": 120, "height": 60}))
        .unwrap();
    assert!(
        (width(&mut s) - 120.0).abs() < 0.01,
        "a handle drag: {}",
        width(&mut s)
    );
    assert!(selected(&s).unwrap().1.frame().unwrap().2.rel_w.is_none());
    relative(&mut s);
    s.run("picture.size", &json!({"width": 150, "height": 75}))
        .unwrap();
    assert!(
        (width(&mut s) - 150.0).abs() < 0.01,
        "the Size command: {}",
        width(&mut s)
    );
}

/// #332: Rotate and Flip turn the frame (an angle and mirroring), never the pixels; an exact
/// angle is normalised; each is one undo step; the rotated frame takes its rotated room.
#[test]
fn rotate_and_flip_turn_the_frame_not_the_pixels() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data, "width": 200}))
        .unwrap();
    let (pos, before) = selected(&s).unwrap();
    let InlineObject::Image { media, .. } = &before else {
        panic!("a picture")
    };
    let (media, media_count) = (media.clone(), s.doc.media.len());
    let spin = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.spin();
    s.run("arrange.rotate", &json!({"direction": "right"}))
        .unwrap();
    assert_eq!(spin(&s).deg, 90.0);
    let (_, o) = selected(&s).unwrap();
    assert!(
        matches!(&o, InlineObject::Image { media: m, w: 200.0, h: 100.0, .. } if *m == media),
        "{o:?}"
    );
    assert_eq!(s.doc.media.len(), media_count, "no new bitmap");
    // Inline, the line makes room for the turned picture: 100 wide, 200 tall.
    let r = s.layout().object(&pos, 0).unwrap();
    let b = r.bounds();
    assert!(
        (b.w - 100.0).abs() < 0.5 && (b.h - 200.0).abs() < 0.5,
        "{b:?}"
    );
    s.run("arrange.rotate", &json!({"direction": "left"}))
        .unwrap();
    s.run("arrange.rotate", &json!({"direction": "left"}))
        .unwrap();
    assert_eq!(spin(&s).deg, 270.0);
    // A flip mirrors the page view: the angle reverses.
    s.run("arrange.rotate", &json!({"direction": "flipHorizontal"}))
        .unwrap();
    assert_eq!(spin(&s), ew_geom::Spin::new(90.0, true, false));
    s.run("arrange.rotation", &json!({"degrees": -30.0}))
        .unwrap();
    assert_eq!(spin(&s), ew_geom::Spin::new(330.0, true, false));
    assert!(
        s.run("arrange.rotation", &json!({"degrees": "NaN"}))
            .is_err()
    );
    assert!(
        s.run("arrange.rotate", &json!({"direction": "sideways"}))
            .is_err()
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(spin(&s), ew_geom::Spin::new(90.0, true, false));
    // Shapes and text boxes turn too.
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.shape", &json!({"kind": "textBox"})).unwrap();
    s.run("arrange.rotation", &json!({"degrees": 45})).unwrap();
    assert_eq!(spin(&s).deg, 45.0);
}

/// The page rectangle of the object at `pos`.
fn rect_of(s: &mut Session, pos: &Pos) -> [f32; 4] {
    let r = s.layout().object(pos, 0).unwrap().rect;
    [r.x, r.y, r.w, r.h]
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5)
}

/// Two floating shapes, Shift+clicked together and grouped: one object that moves as one with
/// its members in place; ungrouping puts them back where the group showed them, still
/// selected, so Group regroups them.
#[test]
fn group_moves_as_one_and_ungroups() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "document.setText",
        &json!({"text": "one\ntwo\nthree\nfour"}),
    )
    .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 50}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150}))
        .unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run(
        "insert.shape",
        &json!({"kind": "ellipse", "width": 60, "height": 40}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200}))
        .unwrap();
    // One shape selected: nothing to group yet.
    assert!(s.run("arrange.group", &json!({})).is_err());
    let r = s.run("select.addObject", &json!({"index": 0})).unwrap();
    assert_eq!(r["selected"].as_array().unwrap().len(), 2);
    let g = s.run("arrange.group", &json!({})).unwrap();
    let pos: Pos = serde_json::from_value(g["pos"].clone()).unwrap();
    let list = s.run("arrange.selectionPane", &json!({})).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["kind"], "group");
    assert!(s.also_selected.is_empty());
    assert!(
        near(rect_of(&mut s, &pos), [100.0, 150.0, 260.0, 90.0]),
        "{:?}",
        rect_of(&mut s, &pos)
    );

    // Moving the group moves its members with it.
    s.run("arrange.nudge", &json!({"dx": 20, "dy": 10}))
        .unwrap();
    let (pos, obj) = selected(&s).unwrap();
    let [x, y, w, h] = rect_of(&mut s, &pos);
    let members: Vec<[f32; 4]> = obj
        .group_rects(x, y, w, h)
        .into_iter()
        .map(|(r, _)| r)
        .collect();
    assert!(
        near(members[0], [120.0, 160.0, 100.0, 50.0])
            && near(members[1], [320.0, 210.0, 60.0, 40.0]),
        "{members:?}"
    );
    // Drawn there too: the page shows both shapes inside the group's frame.
    let shapes = s.layout().pages[0]
        .items
        .iter()
        .filter(|i| matches!(i, ew_doc_layout::Placed::Shape { .. }))
        .count();
    assert_eq!(shapes, 2);

    // Ungroup: two shapes again, where the group showed them, both still selected.
    s.run("arrange.ungroup", &json!({})).unwrap();
    let list = all_objects(&s);
    assert_eq!(list.len(), 2);
    let rects: Vec<[f32; 4]> = list.iter().map(|(p, _)| rect_of(&mut s, p)).collect();
    assert!(
        rects.iter().any(|r| near(*r, [120.0, 160.0, 100.0, 50.0])),
        "{rects:?}"
    );
    assert!(
        rects.iter().any(|r| near(*r, [320.0, 210.0, 60.0, 40.0])),
        "{rects:?}"
    );
    assert_eq!(picked_objects(&s).len(), 2);
    s.run("arrange.group", &json!({})).unwrap();
    assert_eq!(all_objects(&s).len(), 1);
    // Undo goes back step by step.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(all_objects(&s).len(), 2);
}

#[test]
fn group_and_ungroup_keep_each_members_own_link() {
    let link = |o: &InlineObject| o.frame().and_then(|(_, _, f)| f.hyperlink.clone());
    let intro = Some("#Intro".to_string());
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "document.setText",
        &json!({"text": "one\ntwo\nthree\nfour"}),
    )
    .expect("the text goes in");
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 50}),
    )
    .expect("the rectangle goes in");
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150}))
        .expect("the rectangle floats");
    let (rectangle, _) = selected(&s).expect("the rectangle");
    edit_obj(&mut s, &rectangle, |o| {
        if let Some(f) = o.float_mut() {
            f.hyperlink = Some("#Intro".into());
        }
    })
    .expect("the rectangle takes a link");
    s.run("select.collapse", &json!({"end": true}))
        .expect("the caret goes after it");
    s.run(
        "insert.shape",
        &json!({"kind": "ellipse", "width": 60, "height": 40}),
    )
    .expect("the ellipse goes in");
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200}))
        .expect("the ellipse floats");
    s.run("select.addObject", &json!({"index": 0}))
        .expect("both are selected");
    s.run("arrange.group", &json!({})).expect("they group");
    let (_, group) = selected(&s).expect("the group is selected");
    let InlineObject::Group { children, .. } = &group else {
        panic!("a group: {group:?}")
    };
    assert_eq!(link(&group), None, "the group has no link of its own");
    let linked = children.iter().filter(|c| link(&c.obj) == intro).count();
    assert_eq!(linked, 1, "the rectangle keeps its link in the group");
    s.run("arrange.ungroup", &json!({})).expect("they ungroup");
    let list = all_objects(&s);
    assert_eq!(list.len(), 2, "two objects again");
    let linked = list.iter().filter(|(_, o)| link(o) == intro).count();
    assert_eq!(linked, 1, "only the rectangle has the link after Ungroup");
}

/// Select the objects at `at` in the list of all objects (the first as the selection, the rest added).
fn pick_objects(s: &mut Session, at: &[usize]) {
    let list = all_objects(s);
    let first = &list[at[0]].0;
    s.sel = Selection {
        anchor: first.clone(),
        focus: Pos {
            off: first.off + ew_doc::para::OBJ.len_utf8(),
            ..first.clone()
        },
    };
    s.also_selected = at[1..].iter().map(|i| list[*i].0.clone()).collect();
}

#[test]
fn group_refuses_more_than_the_child_cap() {
    let cap = ew_doc::para::MAX_GROUP_CHILDREN;
    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({"text": "one"})).unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    for _ in 0..=cap {
        s.run(
            "insert.shape",
            &json!({"kind": "rectangle", "width": 10, "height": 10}),
        )
        .unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 100}))
            .unwrap();
        s.run("select.collapse", &json!({"end": true})).unwrap();
    }
    let n = all_objects(&s).len();
    assert_eq!(n, cap + 1);

    // Flat: every shape picked.
    pick_objects(&mut s, &(0..n).collect::<Vec<_>>());
    assert_eq!(picked_objects(&s).len(), n);
    let before = s.doc.clone();
    assert!(s.run("arrange.group", &json!({})).is_err());
    assert_eq!(s.doc, before);

    // Nested: a group of cap - 1 and a group of 2; grouping those two would hold cap + 1 members.
    pick_objects(&mut s, &(0..cap - 1).collect::<Vec<_>>());
    s.run("arrange.group", &json!({})).unwrap();
    let rest = all_objects(&s).len();
    assert_eq!(rest, 3);
    pick_objects(&mut s, &[1, 2]);
    s.run("arrange.group", &json!({})).unwrap();
    assert_eq!(all_objects(&s).len(), 2);
    pick_objects(&mut s, &[0, 1]);
    assert_eq!(picked_objects(&s).len(), 2);
    let before = s.doc.clone();
    assert!(s.run("arrange.group", &json!({})).is_err());
    assert_eq!(s.doc, before);
}

/// Page 1 as exported (`file.exportPng` at scale 1), its pixels.
fn page_pixels(s: &Session) -> Vec<u8> {
    let l = s.export_layout();
    ew_doc_layout::display::render_page(&s.doc, &l.pages[0], 1.0, &Default::default()).pixels
}

/// How many pixels of two renders clearly differ (not just in antialiasing).
fn pixels_differing(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    a.chunks(4)
        .zip(b.chunks(4))
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 96))
        .count()
}

/// A rectangle at (100, 100) and an arrow at (250, 100), both 80 × 40, on a blank page; the
/// arrow turned `arrow_deg`.
fn rectangle_and_arrow(arrow_deg: f32) -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 80, "height": 40}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"x": 100, "y": 100}))
        .unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run(
        "insert.shape",
        &json!({"kind": "arrow", "width": 80, "height": 40}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"x": 250, "y": 100}))
        .unwrap();
    s.run("arrange.rotation", &json!({"degrees": arrow_deg}))
        .unwrap();
    s
}

fn select_both(s: &mut Session) {
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("select.addObject", &json!({"index": 1})).unwrap();
}

/// #441: grouping keeps a turned member's orientation, through save and reopen too.
#[test]
fn group_keeps_a_rotated_members_orientation() {
    for deg in [90.0, 0.0] {
        let mut s = rectangle_and_arrow(deg);
        let before = page_pixels(&s);
        select_both(&mut s);
        s.run("arrange.group", &json!({})).unwrap();
        let (_, g) = selected(&s).unwrap();
        let InlineObject::Group {
            children, float, ..
        } = &g
        else {
            panic!("a group: {g:?}")
        };
        assert_eq!(children.len(), 2, "both members stay shapes");
        assert!(
            children
                .iter()
                .all(|c| matches!(c.obj, InlineObject::Shape { .. }))
        );
        let rots: Vec<f32> = children
            .iter()
            .filter_map(|c| c.obj.frame().map(|(_, _, f)| f.rot))
            .collect();
        assert_eq!(
            rots,
            vec![0.0, deg],
            "the rectangle unturned, the arrow keeps its turn"
        );
        assert_eq!(float.rot, 0.0, "the group itself is unturned");
        assert!(
            pixels_differing(&before, &page_pixels(&s)) < 20,
            "{deg}°: grouping changes nothing on the page"
        );
        // Saved and reopened, it looks the same.
        let back = ew_docx::read(&ew_docx::write(&s.doc).unwrap()).unwrap();
        let reopened = Session::new(back);
        assert!(
            pixels_differing(&before, &page_pixels(&reopened)) < 20,
            "{deg}°: reopened"
        );
        // Undo gives back the two objects.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(all_objects(&s).len(), 2);
        assert!(pixels_differing(&before, &page_pixels(&s)) < 20);
    }
}

/// #442: Size resizes a selected group, its members scaled with it, as Move or Resize does.
#[test]
fn size_resizes_a_group() {
    let grouped = || {
        let mut s = Session::new(ew_doc::Document::new());
        s.run(
            "insert.shape",
            &json!({"kind": "rectangle", "width": 80, "height": 40}),
        )
        .unwrap();
        s.run("arrange.bounds", &json!({"x": 100, "y": 100}))
            .unwrap();
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run(
            "insert.shape",
            &json!({"kind": "rectangle", "width": 80, "height": 40}),
        )
        .unwrap();
        s.run("arrange.bounds", &json!({"x": 250, "y": 100}))
            .unwrap();
        s.run("select.addObject", &json!({"index": 0})).unwrap();
        s.run("arrange.group", &json!({})).unwrap();
        assert_eq!(
            s.run("arrange.selectionPane", &json!({})).unwrap()[0]["size"],
            json!([230.0, 40.0])
        );
        s
    };
    let mut sized = grouped();
    sized
        .run("picture.size", &json!({"width": 400, "height": 200}))
        .unwrap();
    let list = sized.run("arrange.selectionPane", &json!({})).unwrap();
    assert_eq!(
        (
            list.as_array().unwrap().len(),
            &list[0]["kind"],
            &list[0]["size"]
        ),
        (1, &json!("group"), &json!([400.0, 200.0]))
    );
    let mut moved = grouped();
    moved
        .run("arrange.bounds", &json!({"width": 400, "height": 200}))
        .unwrap();
    let (_, a) = selected(&sized).unwrap();
    let (_, b) = selected(&moved).unwrap();
    assert_eq!(
        a, b,
        "the same group, members and all, as Move or Resize makes"
    );
    let InlineObject::Group { children, .. } = &a else {
        panic!()
    };
    assert_eq!(children.len(), 2);
    let members: Vec<[f32; 4]> = a
        .group_rects(0.0, 0.0, 400.0, 200.0)
        .into_iter()
        .map(|(r, _)| r)
        .collect();
    assert!(
        near(
            members[1],
            [400.0 * 150.0 / 230.0, 0.0, 400.0 * 80.0 / 230.0, 200.0]
        ),
        "scaled with the group: {members:?}"
    );
}

/// #443: ungrouping a turned group keeps its members where, and as turned as, it showed them.
#[test]
fn ungroup_keeps_a_rotated_groups_arrangement() {
    for turn in [true, false] {
        let mut s = rectangle_and_arrow(0.0);
        select_both(&mut s);
        s.run("arrange.group", &json!({})).unwrap();
        if turn {
            s.run("arrange.rotation", &json!({"degrees": 90})).unwrap();
        }
        let before = page_pixels(&s);
        s.run("arrange.ungroup", &json!({})).unwrap();
        let list = all_objects(&s);
        assert_eq!(list.len(), 2, "two separate objects");
        let want = if turn { 90.0 } else { 0.0 };
        assert!(
            list.iter()
                .all(|(_, o)| o.frame().is_some_and(|(_, _, f)| f.rot == want))
        );
        assert!(
            pixels_differing(&before, &page_pixels(&s)) < 20,
            "turned {turn}: ungrouping changes nothing on the page"
        );
        if turn {
            // The rectangle is above the arrow now, as the turned group showed it.
            let r: Vec<[f32; 4]> = list.iter().map(|(p, _)| rect_of(&mut s, p)).collect();
            assert!(
                (r[0][0] - r[1][0]).abs() < 0.5 && r[0][1] < r[1][1],
                "{r:?}"
            );
        }
        s.run("edit.undo", &json!({})).unwrap();
        assert!(matches!(
            all_objects(&s).as_slice(),
            [(_, InlineObject::Group { .. })]
        ));
        assert_eq!(pixels_differing(&before, &page_pixels(&s)), 0);
    }
}

#[test]
fn picture_alt_and_crop_round_trip() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run("picture.altText", &json!({"text": "A red box"}))
        .unwrap();
    s.run(
        "picture.crop",
        &json!({"left": 0.1, "top": 0.2, "right": 0.05, "bottom": 0.0}),
    )
    .unwrap();
    let (_, o) = selected(&s).unwrap();
    let InlineObject::Image { alt, crop, .. } = o else {
        panic!("expected image")
    };
    assert_eq!(alt, "A red box");
    assert_eq!(crop, [0.1, 0.2, 0.05, 0.0]);
}

/// #2573: Size from the original. `original` alone gives the picture back its original size
/// (its pixels at 96 ppi, less what is cropped) and `scale` is a percentage of it; Compress
/// Pictures doesn't change what the original is. Only a picture has one.
#[test]
fn picture_size_counts_from_the_original() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(40, 20));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    let size = |s: &Session| obj_size(&selected(s).unwrap().1);
    assert_eq!(size(&s), (30.0, 15.0), "40×20 px at 96 ppi");
    s.run(
        "picture.size",
        &json!({"width": 300.0, "height": 100.0, "lockAspect": false}),
    )
    .unwrap();
    s.run("picture.compress", &json!({"maxPixels": 32}))
        .unwrap();
    let Some((_, InlineObject::Image { media, .. })) = selected(&s) else {
        panic!("a picture")
    };
    assert_eq!(
        ew_scene::image_size(&s.doc.media[media.as_str()]),
        Some((32, 16)),
        "compressed"
    );
    assert_eq!(
        original_size(&s, &media),
        Some(OriginalSize {
            w: 30.0,
            h: 15.0,
            pixels: Some((40, 20))
        })
    );
    s.run("picture.size", &json!({"original": true})).unwrap();
    assert_eq!(size(&s), (30.0, 15.0));
    s.run("picture.size", &json!({"original": true, "scale": 250}))
        .unwrap();
    assert_eq!(size(&s), (75.0, 37.5));
    // Half the width cropped away: half the original width is left.
    s.run("picture.crop", &json!({"left": 0.25, "right": 0.25}))
        .unwrap();
    s.run("picture.size", &json!({"original": true})).unwrap();
    assert_eq!(size(&s), (15.0, 15.0));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(size(&s), (75.0, 37.5), "one undo step");
    s.run("insert.shape", &json!({"kind": "rectangle"}))
        .unwrap();
    assert!(
        s.run("picture.size", &json!({"original": true})).is_err(),
        "a shape has no original size"
    );
}

/// #2573: a size past 4000 pt (or under 1 pt) that keeps the proportions scales as a whole
/// instead of flattening against the limit; both sides given are clamped each on its own.
#[test]
fn picture_size_past_the_limit_keeps_the_proportions() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(40, 20));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    let size = |s: &Session| obj_size(&selected(s).unwrap().1);
    s.run("picture.size", &json!({"width": 9000.0})).unwrap();
    assert_eq!(size(&s), (4000.0, 2000.0));
    s.run("picture.size", &json!({"scale": 1000})).unwrap();
    assert_eq!(size(&s), (4000.0, 2000.0));
    s.run("picture.size", &json!({"width": 9000.0, "height": 10.0}))
        .unwrap();
    assert_eq!(size(&s), (4000.0, 10.0));
    s.run(
        "picture.size",
        &json!({"height": 30.0, "lockAspect": false}),
    )
    .unwrap();
    assert_eq!(size(&s), (4000.0, 30.0));
    // Below 1 pt as well: a 1% scale of 50×200 pt is 1×4 pt, not 1×2.
    s.run("picture.size", &json!({"width": 50.0, "height": 200.0}))
        .unwrap();
    s.run("picture.size", &json!({"scale": 1})).unwrap();
    assert_eq!(size(&s), (1.0, 4.0));
    // Too long and thin for one factor: side by side. NaN and infinity stay in range.
    assert_eq!(fit_size(0.5, 5000.0, true), (1.0, 4000.0));
    assert_eq!(fit_size(f32::NAN, 10.0, true), (1.0, 10.0));
    assert_eq!(fit_size(f32::INFINITY, 10.0, true), (4000.0, 10.0));
    // Hostile values never leave the 1–4000 pt range.
    for v in [
        json!({"scale": -50}),
        json!({"width": -1.0}),
        json!({"original": "yes", "scale": 1e30}),
        json!({"height": 1e30}),
    ] {
        s.run("picture.size", &v).unwrap();
        let (w, h) = size(&s);
        assert!(
            (1.0..=4000.0).contains(&w) && (1.0..=4000.0).contains(&h),
            "{v}: {w}×{h}"
        );
    }
}

/// A crop handle drop: `picture.crop` with the new size is one edit, one undo step.
#[test]
fn picture_crop_with_size_is_one_undo_step() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run(
        "picture.size",
        &json!({"width": 200.0, "height": 100.0, "lockAspect": false}),
    )
    .unwrap();
    let image = |s: &Session| match selected(s) {
        Some((_, InlineObject::Image { w, h, crop, .. })) => (w, h, crop),
        other => panic!("expected image, got {other:?}"),
    };
    s.run("picture.crop", &json!({"left": 0.25, "top": 0.0, "right": 0.0, "bottom": 0.1, "width": 150.0, "height": 90.0})).unwrap();
    assert_eq!(image(&s), (150.0, 90.0, [0.25, 0.0, 0.0, 0.1]));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(image(&s), (200.0, 100.0, [0.0; 4]));
    // Clamps: each side at most 0.95; hostile sizes are ignored or clamped, never applied raw.
    s.run(
        "picture.crop",
        &json!({"left": 9.0, "right": -3.0, "width": "x", "height": -5.0}),
    )
    .unwrap();
    let (w, h, crop) = image(&s);
    assert_eq!(crop, [0.95, 0.0, 0.0, 0.0]);
    assert_eq!(w, 200.0);
    assert!(h >= 1.0, "{h}");
}

/// #3135: a picture can be cropped to any part of itself, not just its middle. A side goes to
/// 0.95 (5% stays, as the renderer draws), and the two sides of an axis keep their 5%.
#[test]
fn a_picture_can_be_cropped_to_any_part_of_itself() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run(
        "picture.size",
        &json!({"width": 200.0, "height": 100.0, "lockAspect": false}),
    )
    .unwrap();
    let crop = |s: &Session| match selected(s) {
        Some((_, InlineObject::Image { crop, .. })) => crop,
        other => panic!("expected image, got {other:?}"),
    };
    let left = |s: &Session| {
        let (_, o) = selected(s).unwrap();
        super::cropped_original_size(s, &o).unwrap().0
    };
    // 90% off the left keeps the rightmost tenth: the side is not held at 45%.
    s.run("picture.crop", &json!({"left": 0.9})).unwrap();
    assert_eq!(crop(&s), [0.9, 0.0, 0.0, 0.0]);
    assert!(
        (left(&s) - 1.5).abs() < 1e-3,
        "a tenth of the 15 pt original: {}",
        left(&s)
    );
    // With the left at 0.9 the right can take only 5% more, and what the crop leaves of the
    // original follows the crop down to that 5%.
    s.run("picture.crop", &json!({"left": 0.9, "right": 0.9}))
        .unwrap();
    let c = crop(&s);
    assert!(
        (c[0] - 0.9).abs() < 1e-6 && (c[2] - 0.05).abs() < 1e-5 && c[1] == 0.0 && c[3] == 0.0,
        "{c:?}"
    );
    assert!(
        (left(&s) - 0.75).abs() < 1e-3,
        "5% of the 15 pt original: {}",
        left(&s)
    );
    // A single side past the cap stops at 0.95.
    s.run("picture.crop", &json!({"right": 4.0})).unwrap();
    assert_eq!(crop(&s), [0.0, 0.0, 0.95, 0.0]);
}

/// Cropping a floating picture's left or top with its new size keeps the visible part where
/// it is on the page: the frame moves by the trimmed amount, in the same undo step.
#[test]
fn cropping_a_floating_picture_keeps_the_visible_part_in_place() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run(
        "picture.size",
        &json!({"width": 200.0, "height": 100.0, "lockAspect": false}),
    )
    .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    let at = |s: &Session| match selected(s) {
        Some((_, InlineObject::Image { float, .. })) => (float.x, float.y),
        other => panic!("expected image, got {other:?}"),
    };
    let (x0, y0) = at(&s);
    s.run(
        "picture.crop",
        &json!({"left": 0.25, "top": 0.1, "width": 150.0, "height": 90.0}),
    )
    .unwrap();
    let (x1, y1) = at(&s);
    assert!(
        (x1 - (x0 + 50.0)).abs() < 1e-3 && (y1 - (y0 + 10.0)).abs() < 1e-3,
        "{x0},{y0} -> {x1},{y1}"
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(at(&s), (x0, y0));
}

/// Flipped left to right, the source's right edge is on the page's left: cropping it moves
/// the frame; cropping the source's left (now on the right) doesn't.
#[test]
fn cropping_a_flipped_floating_picture_moves_it_by_the_side_on_its_left() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run(
        "picture.size",
        &json!({"width": 200.0, "height": 100.0, "lockAspect": false}),
    )
    .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.run(
        "arrange.rotation",
        &json!({"degrees": 0.0, "flipH": true, "flipV": true}),
    )
    .unwrap();
    let at = |s: &Session| match selected(s) {
        Some((_, InlineObject::Image { float, .. })) => (float.x, float.y),
        other => panic!("expected image, got {other:?}"),
    };
    let (x0, y0) = at(&s);
    s.run(
        "picture.crop",
        &json!({"right": 0.25, "bottom": 0.1, "width": 150.0, "height": 90.0}),
    )
    .unwrap();
    let (x1, y1) = at(&s);
    assert!(
        (x1 - (x0 + 50.0)).abs() < 1e-3 && (y1 - (y0 + 10.0)).abs() < 1e-3,
        "{x0},{y0} -> {x1},{y1}"
    );
    s.run(
        "picture.crop",
        &json!({"left": 0.25, "right": 0.25, "bottom": 0.1, "width": 100.0, "height": 90.0}),
    )
    .unwrap();
    assert!(
        (at(&s).0 - x1).abs() < 1e-3,
        "the source's left is on the right: no move"
    );
}

/// A header picture resizes and drags like a body one: the move stays in the header story
/// and lands where dropped; the header hit test finds it.
#[test]
fn header_pictures_can_be_resized_and_dragged() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.editHeader", &json!({})).unwrap();
    let story = s.sel.focus.story;
    assert!(
        matches!(story, StoryRef::Part(_)),
        "editing the header, got {story:?}"
    );
    let data = super::super::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data, "width": 100}))
        .unwrap();
    let (pos, _) = selected(&s).expect("a new header picture is selected");
    assert_eq!(pos.story, story);
    s.run("arrange.bounds", &json!({"width": 160, "height": 90}))
        .unwrap();
    let r = s
        .run("arrange.bounds", &json!({"page": 0, "x": 200, "y": 60}))
        .unwrap();
    assert_eq!(r["object"]["float"]["wrap"], "square");
    let o = s
        .layout()
        .object(&selected(&s).unwrap().0, 0)
        .expect("laid out");
    assert_eq!(o.story, story);
    assert!(
        (o.rect.x - 200.0).abs() < 1.0 && (o.rect.y - 60.0).abs() < 1.0,
        "{:?}",
        o.rect
    );
    let hit = s
        .layout()
        .object_at_in(o.page, o.rect.x + 5.0, o.rect.y + 5.0, 4.0, story)
        .expect("header hit");
    assert_eq!(hit.pos(), o.pos());
    s.run("arrange.nudge", &json!({"dx": 6, "dy": 4})).unwrap();
    let n = s
        .layout()
        .object(&selected(&s).unwrap().0, 0)
        .expect("laid out");
    assert!(
        (n.rect.x - 206.0).abs() < 1.0 && (n.rect.y - 64.0).abs() < 1.0,
        "{:?}",
        n.rect
    );
    s.run("edit.undo", &json!({})).unwrap();
    let u = s
        .layout()
        .object(&selected(&s).unwrap().0, 0)
        .expect("laid out");
    assert!(
        (u.rect.x - 200.0).abs() < 1.0 && (u.rect.y - 60.0).abs() < 1.0,
        "{:?}",
        u.rect
    );
}

/// Shape Format › Text (#369): direction and alignment on the box the caret is in, then
/// Create Link to an empty box and Break Link, each one undo step.
#[test]
fn text_direction_alignment_and_links() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.textBox",
        &json!({"text": "Some text that flows on"}),
    )
    .unwrap();
    let a = text_box_target(&s).unwrap().1;
    s.run("shape.textDirection", &json!({"dir": "vert270"}))
        .unwrap();
    s.run("shape.alignText", &json!({"anchor": "ctr"})).unwrap();
    let body = |s: &Session, id: u32| s.doc.parts.get(&id).unwrap().body;
    assert_eq!(
        (body(&s, a).vert, body(&s, a).anchor),
        (TextVert::Vert270, VAlign::Center)
    );
    assert!(
        s.run("shape.textDirection", &json!({"dir": "sideways"}))
            .is_err()
    );
    assert_eq!(
        body(&s, a).vert,
        TextVert::Vert270,
        "a bad value changes nothing"
    );

    // A second, empty box after the first; link the first to it by its pane index.
    s.run("caret.set", &json!({"pos": Pos::body(0, 3)}))
        .unwrap();
    s.run("insert.textBox", &json!({})).unwrap();
    let b = text_box_target(&s).unwrap().1;
    s.run("select.objects", &json!({"index": 0})).unwrap();
    assert_eq!(text_box_target(&s).map(|t| t.1), Some(a));
    s.run("shape.link", &json!({"target": 1})).unwrap();
    assert_eq!(s.doc.text_box_chains(), vec![vec![a, b]]);
    assert!(can_link(&s).is_some(), "linked once: Break Link first");
    // The second box shows the first one's story.
    let l = s.layout();
    assert_eq!(l.pages[0].items.iter().filter(|it| matches!(it, ew_doc_layout::Placed::Object { text_box: Some(t), .. } if *t == a)).count(), 2);
    // Linking back to the start, or to a box with text, is refused.
    s.run("select.objects", &json!({"index": 1})).unwrap();
    assert!(s.run("shape.link", &json!({"target": 0})).is_err());
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("shape.breakLink", &json!({})).unwrap();
    assert!(s.doc.text_box_chains().is_empty());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.text_box_chains(), vec![vec![a, b]]);
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.doc.text_box_chains().is_empty());
}

#[test]
fn shape_alt_text_and_decorative_are_one_undo_step_each() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.shape", &json!({"kind": "ellipse"})).unwrap();
    s.run(
        "object.altText",
        &json!({"text": "A green circle", "title": "Logo"}),
    )
    .unwrap();
    let (_, o) = selected(&s).unwrap();
    assert_eq!(
        (
            o.alt_text(),
            o.frame().map(|f| f.2.alt.title.as_str()),
            o.is_decorative()
        ),
        ("A green circle", Some("Logo"), false)
    );
    s.run("object.altText", &json!({"decorative": true}))
        .unwrap();
    assert!(selected(&s).unwrap().1.is_decorative());
    s.run("edit.undo", &json!({})).unwrap();
    let (_, o) = selected(&s).unwrap();
    assert!(!o.is_decorative() && o.alt_text() == "A green circle");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(selected(&s).unwrap().1.alt_text(), "");
    // Hostile input is capped, and nothing to set is an error.
    s.run("object.altText", &json!({"text": "x".repeat(50_000)}))
        .unwrap();
    assert_eq!(
        selected(&s).unwrap().1.alt_text().len(),
        ew_doc::para::MAX_ALT_TEXT
    );
    assert!(s.run("object.altText", &json!({})).is_err());
    // A picture-only alias stays a picture-only alias.
    assert!(s.run("picture.altText", &json!({"text": "no"})).is_err());
}

#[test]
fn table_alt_text_sets_title_and_description() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.table", &json!({"rows": 2, "cols": 2}))
        .unwrap();
    s.run(
        "table.altText",
        &json!({"title": "Prices", "text": "Prices by year"}),
    )
    .unwrap();
    let t = s
        .doc
        .body
        .iter()
        .find_map(|b| {
            if let ew_doc::Block::Table(t) = &**b {
                Some(t.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(
        (t.props.caption.as_deref(), t.props.description.as_deref()),
        (Some("Prices"), Some("Prices by year"))
    );
    s.run("table.altText", &json!({"text": ""})).unwrap();
    let t = s
        .doc
        .body
        .iter()
        .find_map(|b| {
            if let ew_doc::Block::Table(t) = &**b {
                Some(t.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(
        (t.props.caption.as_deref(), t.props.description.as_deref()),
        (Some("Prices"), None)
    );
}

/// The lines of `page` beside `r` vertically (top above its bottom, bottom below its top).
fn lines_beside(s: &mut Session, page: usize, r: ew_geom::Rect) -> Vec<(f32, f32, f32)> {
    let layout = s.layout();
    ew_doc_layout::hit::page_lines(&layout.pages[page], StoryRef::Body)
        .iter()
        .filter(|l| l.top < r.bottom() - 0.5 && l.bottom > r.y + 0.5)
        .map(|l| (l.top, l.left, l.right))
        .collect()
}

/// #884: a Square-wrapped shape dragged across a two-column page: the text in whichever
/// column it lands in wraps around it there, and its old place closes up.
#[test]
fn dragged_square_shape_wraps_text_in_its_new_column() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    for i in 0..40 {
        if i > 0 {
            s.run("text.newParagraph", &json!({})).unwrap();
        }
        s.run("text.insert", &json!({"text": format!("Paragraph {i} has words enough to run over two or three lines of a narrow column.")})).unwrap();
    }
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle"}))
        .unwrap();
    s.run("arrange.bounds", &json!({"width": 80, "height": 60}))
        .unwrap();
    let cols: Vec<(f32, f32)> = {
        let layout = s.layout();
        let mut v: Vec<(f32, f32)> =
            ew_doc_layout::hit::page_lines(&layout.pages[0], StoryRef::Body)
                .iter()
                .map(|l| (l.left, l.right))
                .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.dedup_by(|a, b| (a.0 - b.0).abs() < 1.0);
        v
    };
    assert_eq!(cols.len(), 2, "two columns: {cols:?}");
    let mid = |c: (f32, f32)| (c.0 + c.1) / 2.0 - 40.0;
    let wrapped = |s: &mut Session, r: ew_geom::Rect| {
        let beside = lines_beside(s, 0, r);
        assert!(!beside.is_empty(), "text beside {r:?}");
        for (top, left, right) in beside {
            assert!(
                right <= r.x + 0.5 || left >= r.right() - 0.5,
                "line at {top} ({left}..{right}) runs into {r:?}"
            );
        }
    };
    let full = |s: &mut Session, r: ew_geom::Rect, c: (f32, f32)| {
        for (top, left, right) in lines_beside(s, 0, r) {
            if left < c.1 && right > c.0 {
                assert!(
                    (left - c.0).abs() < 0.5 && (right - c.1).abs() < 0.5,
                    "line at {top} ({left}..{right}) still kept clear in {c:?}"
                );
            }
        }
    };
    // Into the second column, then back into the first, then again to the second, lower.
    for (col, y, from) in [(1, 300.0, None), (0, 200.0, Some(1)), (1, 400.0, Some(0))] {
        let old = object_area(&mut s).rect;
        s.run(
            "arrange.bounds",
            &json!({"page": 0, "x": mid(cols[col]), "y": y}),
        )
        .unwrap();
        let o = object_area(&mut s);
        assert_eq!(
            (o.page, o.rect.x, o.rect.y),
            (0, mid(cols[col]), y),
            "dropped where asked"
        );
        wrapped(&mut s, o.rect);
        if let Some(c) = from {
            full(&mut s, old, cols[c]);
        }
    }
}

/// Two columns of `n` paragraphs.
fn two_column_doc(n: usize) -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    for i in 0..n {
        if i > 0 {
            s.run("text.newParagraph", &json!({})).unwrap();
        }
        let text = format!(
            "Paragraph {i} has words enough to run over several lines of a narrow column, and then some more words. "
        );
        s.run("text.insert", &json!({"text": text.repeat(3)}))
            .unwrap();
    }
    s
}

/// The page's columns (left, right) from its section's geometry.
fn page_columns(s: &mut Session, page: usize) -> Vec<(f32, f32)> {
    let layout = s.layout();
    let pg = &layout.pages[page];
    let boxes = s.doc.sections()[pg.section].1.column_boxes();
    boxes
        .iter()
        .map(|(x, w)| (pg.body.x + x, pg.body.x + x + w))
        .collect()
}

/// Mirrored indents shift some paragraphs on even pages; that shift isn't taken
/// for a column of its own, so the drop anchors to the paragraph under it, mirrored or not.
#[test]
fn mirrored_indents_make_no_extra_column() {
    let mut s = two_column_doc(40);
    for i in (1..40).step_by(2) {
        let p = s
            .doc
            .para_mut(StoryRef::Body, &ew_doc::Path::top(i))
            .unwrap();
        p.props.mirror_indents = Some(true);
        p.props.indent_right = Some(36.0);
        p.touch();
    }
    s.touch();
    assert!(s.layout().pages.len() > 1);
    let cols = page_columns(&mut s, 1);
    // On page 2, a plain paragraph starting in the first column below a mirrored one.
    let layout = s.layout();
    let starts: Vec<(usize, f32, f32)> = layout.pages[1]
        .items
        .iter()
        .filter_map(|it| match it {
            ew_doc_layout::Placed::Lines {
                path, l0: 0, x, y, ..
            } if path.depth() == 0 && *x < cols[1].0 - 0.5 => {
                Some((layout.ids.block(path.0[0]).unwrap(), *x, *y))
            }
            _ => None,
        })
        .collect();
    assert!(
        starts.iter().any(|p| p.1 > cols[0].0 + 1.0),
        "mirrored paragraphs shift right: {starts:?}"
    );
    let &(plain, _, top) = starts.iter().skip(1).find(|p| p.0 % 2 == 0).unwrap();
    let mid = (cols[0].0 + cols[0].1) / 2.0;
    let got = anchor_paragraph(&s.doc, &layout, 1, (mid, top + 1.0), StoryRef::Body);
    assert_eq!(got, Some(ew_doc::Path::top(plain)));
}

/// A Word file whose only paragraph holds a group of a rectangle and Word's own ink (with its
/// picture fallback).
fn group_with_word_ink() -> Vec<u8> {
    use std::io::Write;
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:wpi="http://schemas.microsoft.com/office/word/2010/wordprocessingInk""#;
    let rect = r#"<wps:wsp><wps:cNvPr id="2" name="Box"/><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp>"#;
    let ink = r#"<mc:AlternateContent><mc:Choice Requires="wpi"><w14:contentPart bwMode="auto" r:id="rInk"><w14:nvContentPartPr><w14:cNvPr id="3" name="Ink 3"/><w14:cNvContentPartPr/></w14:nvContentPartPr><w14:xfrm><a:off x="914400" y="0"/><a:ext cx="914400" cy="457200"/></w14:xfrm></w14:contentPart></mc:Choice><mc:Fallback><pic:pic><pic:nvPicPr><pic:cNvPr id="3" name="Ink 3"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rPreview"/></pic:blipFill><pic:spPr><a:xfrm><a:off x="914400" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></mc:Fallback></mc:AlternateContent>"#;
    let group = format!(
        r#"<w:drawing><wp:anchor behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1" relativeHeight="1" simplePos="0" distT="0" distB="0" distL="0" distR="0"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1828800" cy="914400"/><wp:wrapNone/><wp:docPr id="1" name="Group 1"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/><a:chOff x="0" y="0"/><a:chExt cx="1828800" cy="914400"/></a:xfrm></wpg:grpSpPr>{rect}{ink}</wpg:wgp></a:graphicData></a:graphic></wp:anchor></w:drawing>"#
    );
    let rel = |id: &str, ty: &str, target: &str| {
        format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}" Target="{target}"/>"#
        )
    };
    let parts = [
        ("_rels/.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#, rel("rId1", "officeDocument", "word/document.xml"))),
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/ink/ink1.xml" ContentType="application/inkml+xml"/><Default Extension="png" ContentType="image/png"/></Types>"#.to_string()),
        ("word/document.xml", format!(r#"<w:document {ns}><w:body><w:p><w:r>{group}</w:r></w:p></w:body></w:document>"#)),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}{}</Relationships>"#, rel("rInk", "customXml", "ink/ink1.xml"), rel("rPreview", "image", "media/preview.png")),
        ),
        ("word/ink/ink1.xml", r#"<ink xmlns="http://www.w3.org/2003/InkML"><trace>0 0, 1 1</trace></ink>"#.to_string()),
    ];
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, xml) in parts {
        zw.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(xml.as_bytes()).unwrap();
    }
    zw.start_file(
        "word/media/preview.png",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zw.write_all(&png(8, 4)).unwrap();
    zw.finish().unwrap().into_inner()
}

fn ink_members(doc: &ew_doc::Document) -> usize {
    let groups: Vec<_> = doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.objects.iter())
        .collect();
    let nested = groups
        .iter()
        .filter_map(|o| match o {
            InlineObject::Group { children, .. } => Some(
                children
                    .iter()
                    .filter(|c| matches!(c.obj, InlineObject::Graphic { .. }))
                    .count(),
            ),
            _ => None,
        })
        .sum::<usize>();
    let alone = groups
        .iter()
        .filter(|o| matches!(o, InlineObject::Graphic { .. }))
        .count();
    nested + alone
}

/// Gap 2 review: a group holding Word's own ink can't be ungrouped (its ink can't stand alone
/// yet), so open → Ungroup → save → reopen keeps the ink in the group with its part.
#[test]
fn ungroup_refuses_a_group_holding_word_ink_and_the_ink_survives_saving() {
    use std::io::Read;
    let mut s = Session::new(ew_docx::read(&group_with_word_ink()).unwrap());
    assert_eq!(
        ink_members(&s.doc),
        1,
        "the fixture's ink is read into the group"
    );
    let pos = Pos::body(0, 0);
    s.sel = Selection {
        anchor: pos.clone(),
        focus: Pos {
            off: pos.off + ew_doc::para::OBJ.len_utf8(),
            ..pos
        },
    };
    assert!(matches!(
        selected(&s),
        Some((_, InlineObject::Group { .. }))
    ));
    let before = ew_docx::write(&s.doc).unwrap();
    assert!(has_group(&s).is_some(), "Ungroup is greyed out");
    let err = s.run("arrange.ungroup", &json!({})).unwrap_err();
    assert!(matches!(err, CmdError::Disabled(_)), "{err:?}");
    let err = ungroup(&mut s, &json!({})).unwrap_err();
    assert!(matches!(err, CmdError::Disabled(_)), "{err:?}");
    let bytes = ew_docx::write(&s.doc).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let mut xml = String::new();
    z.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert_eq!(xml.matches("<w14:contentPart").count(), 1, "{xml}");
    assert!(xml.contains("<mc:Fallback>"), "{xml}");
    assert_eq!(
        bytes, before,
        "the refused ungroup leaves the document unchanged"
    );
    let names: Vec<String> = z.file_names().map(String::from).collect();
    assert_eq!(
        names.iter().filter(|n| n.starts_with("word/ink/")).count(),
        1,
        "{names:?}"
    );
    let mut rels = String::new();
    z.by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    assert_eq!(
        rels.matches("/customXml\"").count(),
        1,
        "one ink relationship: {rels}"
    );
    let back = ew_docx::read(&bytes).unwrap();
    assert_eq!(ink_members(&back), 1);
}

/// Review: only Word's ink pins a group; a group of charts or diagrams ungroups as before.
#[test]
fn only_ink_members_pin_a_group() {
    let s = Session::new(ew_docx::read(&group_with_word_ink()).unwrap());
    let pos = Pos::body(0, 0);
    let mut s = s;
    s.sel = Selection {
        anchor: pos.clone(),
        focus: Pos {
            off: pos.off + ew_doc::para::OBJ.len_utf8(),
            ..pos
        },
    };
    let Some((_, mut group)) = selected(&s) else {
        panic!("no group")
    };
    assert!(holds_ink(&group));
    let InlineObject::Group { children, .. } = &mut group else {
        panic!("not a group")
    };
    for c in children.iter_mut() {
        if let InlineObject::Graphic { graphic, .. } = &mut c.obj {
            std::sync::Arc::make_mut(graphic).kind = GraphicKind::Chart;
        }
    }
    assert!(!holds_ink(&group), "a group of charts is not pinned");
}

/// Stage 2 S2 (docs/plans/engine/stage2.md G18): the stacking order steps as Word's and the DOM editor's do (arrange/order.mjs
/// zOps): unset and equal orders spread to 1..n first, Send to Back at the floor renumbers with the object at 1.
#[test]
fn z_order_steps_like_word() {
    use super::arrange::z_ops;
    assert_eq!(z_ops(&[0, 0, 0], 0, "front"), vec![(0, 4), (1, 2), (2, 3)]);
    assert_eq!(z_ops(&[1, 2, 3], 0, "forward"), vec![(0, 2), (1, 1)]);
    assert_eq!(z_ops(&[1, 2, 3], 2, "backward"), vec![(1, 3), (2, 2)]);
    assert_eq!(z_ops(&[5, 9, 7], 1, "back"), vec![(1, 4)]);
    assert_eq!(z_ops(&[1, 2, 3], 2, "back"), vec![(0, 2), (1, 3), (2, 1)]);
    assert!(z_ops(&[1, 2, 3], 2, "front").is_empty(), "already in front");
}

/// Two floating shapes: Bring to Front and Send Backward change `Float::z` and keep the wrap; Align and Position store Word's
/// alignment instead of an offset; object.get and the specs' state readings report them (G4, G12, G18, G2).
#[test]
fn order_align_position_and_object_get() {
    use ew_doc::para::{Anchor, FloatAlign, Wrap};
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Some text "}))
        .unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle"}))
        .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"}))
        .unwrap();
    let first = selected(&s).unwrap().0;
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse"})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"}))
        .unwrap();
    let state = |s: &Session, id: &str| {
        s.registry
            .get(id)
            .and_then(|c| c.state)
            .map(|f| f(s))
            .unwrap()
    };
    assert_eq!(state(&s, "arrange.wrap").1, json!("inFrontOfText"));
    let z = |s: &Session, p: &Pos| {
        s.doc
            .para_at(p)
            .unwrap()
            .object_at(p.off)
            .unwrap()
            .frame()
            .unwrap()
            .2
            .z
    };
    // The first one to the front: above the second, the wrap kept.
    super::select::select_object(&mut s, &first);
    s.run("arrange.order", &json!({"op": "front"})).unwrap();
    let second = Pos {
        off: first.off + ew_doc::para::OBJ.len_utf8(),
        ..first.clone()
    };
    assert!(
        z(&s, &first) > z(&s, &second),
        "{} {}",
        z(&s, &first),
        z(&s, &second)
    );
    assert_eq!(
        selected(&s).unwrap().1.frame().unwrap().2.wrap,
        Wrap::InFrontOfText
    );
    s.run("arrange.order", &json!({"op": "backward"})).unwrap();
    assert!(z(&s, &first) < z(&s, &second));
    s.run("edit.undo", &json!({})).unwrap();
    assert!(z(&s, &first) > z(&s, &second), "one undo step");
    // Align Bottom to the page, then Align Center to the margin: alignments, not offsets.
    super::select::select_object(&mut s, &first);
    s.run("arrange.align", &json!({"value": "bottom", "to": "page"}))
        .unwrap();
    s.run("arrange.align", &json!({"value": "center"})).unwrap();
    let f = selected(&s).unwrap().1.frame().unwrap().2.clone();
    assert_eq!(
        (f.h_rel, f.h_align, f.v_rel, f.v_align),
        (
            Anchor::Margin,
            Some(FloatAlign::Center),
            Anchor::Page,
            Some(FloatAlign::End)
        )
    );
    assert_eq!(
        state(&s, "arrange.moveWithText").0,
        json!(false),
        "aligned to the page, it no longer moves with its text"
    );
    s.run("arrange.position", &json!({"preset": "bottomRight"}))
        .unwrap();
    assert_eq!(state(&s, "arrange.position").1, json!("bottomRight"));
    let info = s.run("object.get", &json!({})).unwrap();
    assert_eq!(info["wrap"], "square");
    assert_eq!(info["position"]["hAlign"], "right");
    assert_eq!(info["position"]["vAlign"], "bottom");
    assert_eq!(info["shape"]["kind"], "rectangle");
    // An inline object can't be aligned, as in Word.
    s.run("arrange.wrap", &json!({"wrap": "inline"})).unwrap();
    assert!(s.run("arrange.align", &json!({"value": "left"})).is_err());
    assert!(s.run("arrange.order", &json!({"op": "front"})).is_err());
}

/// Shape Outline's parts (G20): Weight alone keeps the colour, Dashes and Arrows set theirs, null is No Outline.
#[test]
fn outline_parts_keep_the_rest() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.shape", &json!({"kind": "line"})).unwrap();
    s.run("shape.outline", &json!({"color": "C00000"})).unwrap();
    s.run("shape.outline", &json!({"width": 3})).unwrap();
    s.run("shape.outline", &json!({"dash": "roundDot"}))
        .unwrap();
    s.run(
        "shape.outline",
        &json!({"arrows": {"start": false, "end": true}}),
    )
    .unwrap();
    let st = s
        .registry
        .get("shape.outline")
        .and_then(|c| c.state)
        .map(|f| f(&s))
        .unwrap()
        .1;
    assert_eq!(
        st,
        json!({"color": "C00000", "width": 3.0, "dash": "sysDot", "arrows": {"start": false, "end": true}})
    );
    assert!(
        s.run("shape.outline", &json!({"color": "none"})).is_err(),
        "a colour that doesn't parse is refused"
    );
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["shape"]["outline"]["color"],
        "C00000",
        "and keeps the outline"
    );
    s.run("shape.outline", &json!({"color": null})).unwrap();
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["shape"]["outline"]["color"],
        Value::Null
    );
}

/// Shape Format › Text reports its direction, alignment and link for the ribbon (G2).
#[test]
fn text_box_state() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("insert.textBox", &json!({"text": "Box"})).unwrap();
    let pos = s
        .layout()
        .find_object(0, |o| o.text_box.is_some())
        .unwrap()
        .pos();
    super::select::select_object(&mut s, &pos);
    s.run("shape.textDirection", &json!({"dir": "vert"}))
        .unwrap();
    s.run("shape.alignText", &json!({"anchor": "ctr"})).unwrap();
    let state = |s: &Session, id: &str| {
        s.registry
            .get(id)
            .and_then(|c| c.state)
            .map(|f| f(s))
            .unwrap()
    };
    assert_eq!(state(&s, "shape.textDirection").1, json!("vert"));
    assert_eq!(state(&s, "shape.alignText").1, json!("ctr"));
    assert_eq!(state(&s, "shape.breakLink").0, json!(false));
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["shape"]["textBox"]["anchor"],
        "center"
    );
}

/// Insert > Shapes and Change Shape take any DrawingML preset: a hexagon is drawn from its definition and kept as the preset;
/// a native kind drops that outline again.
#[test]
fn change_shape_takes_a_preset() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 120, "height": 80}),
    )
    .unwrap();
    s.run("shape.change", &json!({"preset": "hexagon"}))
        .unwrap();
    let Some((_, InlineObject::Shape { shape, .. })) = selected(&s) else {
        panic!("a shape")
    };
    assert!(
        matches!(&shape.geometry, ew_doc::shape::Geometry::Preset(p) if p.name.as_str() == "hexagon"),
        "{shape:?}"
    );
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["shape"]["preset"],
        "hexagon"
    );
    s.run("shape.change", &json!({"preset": "ellipse"}))
        .unwrap();
    let Some((_, InlineObject::Shape { shape, .. })) = selected(&s) else {
        panic!("a shape")
    };
    assert_eq!(
        shape.geometry,
        ew_doc::shape::Geometry::Ellipse(ew_doc::shape::Sweep::WHOLE)
    );
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["shape"]["preset"],
        Value::Null
    );
}

/// `av` gives a preset its adjust values: they are kept with the preset (so the file writes its `a:avLst` back), and its
/// outline is made from them.
#[test]
fn change_shape_applies_adjust_values() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 120, "height": 80}),
    )
    .unwrap();
    s.run("shape.change", &json!({"preset": "hexagon"}))
        .unwrap();
    s.run(
        "shape.change",
        &json!({"preset": "hexagon", "av": [["adj", 35000], ["vf", 115470]]}),
    )
    .unwrap();
    let adjust = |s: &Session| match selected(s) {
        Some((_, InlineObject::Shape { shape, .. })) => match &shape.geometry {
            ew_doc::shape::Geometry::Preset(p) => p.adjust.clone(),
            g => panic!("{g:?}"),
        },
        o => panic!("{o:?}"),
    };
    assert_eq!(
        adjust(&s),
        vec![("adj".to_string(), 35000), ("vf".to_string(), 115470)]
    );
    // A value that does not parse is left out, and no preset keeps no adjust values.
    s.run(
        "shape.change",
        &json!({"preset": "hexagon", "av": [["adj", "wide"]]}),
    )
    .unwrap();
    assert_eq!(adjust(&s).len(), 0);
}

/// object.get reports a picture's border and its crop, so Weight keeps the colour and the crop overlay knows the source (G4).
#[test]
fn object_get_reads_a_picture_border() {
    let mut s = Session::new(ew_doc::Document::new());
    let data = super::super::insert::base64_encode(&png(40, 20));
    s.run("insert.picture", &json!({"data": data, "width": 80}))
        .unwrap();
    let pos = selected(&s).unwrap().0;
    super::select::select_object(&mut s, &pos);
    s.run(
        "picture.crop",
        &json!({"left": 0.25, "right": 0.25, "width": 40, "height": 40}),
    )
    .unwrap();
    s.run("picture.border", &json!({"color": "00B050", "width": 1}))
        .unwrap();
    s.run("picture.border", &json!({"color": "00B050", "width": 4}))
        .unwrap();
    let o = s.run("object.get", &json!({})).unwrap();
    assert_eq!(
        o["picture"]["border"],
        json!({"color": "00B050", "width": 4}),
        "{o}"
    );
    assert_eq!((o["w"].as_f64(), o["h"].as_f64()), (Some(40.0), Some(40.0)));
    s.run("picture.border", &json!({"color": null})).unwrap();
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["picture"]["border"],
        Value::Null,
        "No Outline"
    );
}

/// Bring to Front on a shape anchored in an earlier paragraph puts it above one anchored in a later paragraph (G18): the
/// page draws its floating objects, and a press grabs them, by their order across the page, not paragraph by paragraph.
#[test]
fn bring_to_front_stacks_across_paragraphs() {
    let mut s = Session::new(ew_doc::Document::new());
    let add = |s: &mut Session, kind: &str| {
        s.run("insert.shape", &json!({"kind": kind})).unwrap();
        s.run("arrange.position", &json!({"preset": "topLeft"}))
            .unwrap();
        s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"}))
            .unwrap();
        let pos = selected(s).unwrap().0;
        s.run("select.collapse", &json!({"end": true})).unwrap();
        pos
    };
    s.run("text.insert", &json!({"text": "One "})).unwrap();
    let first = add(&mut s, "rectangle");
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Two "})).unwrap();
    let second = add(&mut s, "ellipse");
    assert_ne!(first.path, second.path, "anchored in two paragraphs");
    // Drawn: which shape item comes last on the page, and which one a press at the shared centre grabs.
    let top = |s: &mut Session| {
        let l = s.layout();
        let items = &l.pages[0].items;
        let order = ew_doc_layout::stacked(items).unwrap_or_else(|| (0..items.len()).collect());
        let drawn: Vec<Pos> = order
            .iter()
            .filter_map(|&i| {
                if let ew_doc_layout::Placed::Shape {
                    object: Some(o), ..
                } = &items[i]
                {
                    l.ids.doc_pos(o)
                } else {
                    None
                }
            })
            .collect();
        let hit = l.find_object(0, |o| o.pos() == first).unwrap();
        let (x, y) = (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0);
        (
            drawn.last().cloned().unwrap(),
            l.object_at(0, x, y, 0.0).unwrap().pos(),
        )
    };
    assert_eq!(
        top(&mut s),
        (second.clone(), second.clone()),
        "the later paragraph's shape on top by default"
    );
    super::select::select_object(&mut s, &first);
    s.run("arrange.order", &json!({"op": "front"})).unwrap();
    assert_eq!(
        top(&mut s),
        (first.clone(), first.clone()),
        "Bring to Front lifts the earlier paragraph's shape"
    );
    s.run("arrange.order", &json!({"op": "back"})).unwrap();
    assert_eq!(
        top(&mut s),
        (second.clone(), second),
        "Send to Back lowers it again"
    );
}

/// The Selection pane's eye on a canvas draft (object.hidden): one object by its list index, or every floating one, each one
/// undo step; the list reports the order and whether each floats.
#[test]
fn selection_pane_hides_and_shows() {
    let mut s = Session::new(ew_doc::Document::new());
    for kind in ["rectangle", "ellipse"] {
        s.run("insert.shape", &json!({"kind": kind})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
        s.run("select.collapse", &json!({"end": true})).unwrap();
    }
    let hidden = |s: &mut Session| -> Vec<bool> {
        s.run("arrange.selectionPane", &json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["hidden"].as_bool().unwrap())
            .collect()
    };
    s.run("object.hidden", &json!({"hidden": true, "index": 1}))
        .unwrap();
    assert_eq!(hidden(&mut s), [false, true]);
    s.run("object.hidden", &json!({"hidden": true})).unwrap();
    assert_eq!(hidden(&mut s), [true, true], "Hide All");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(hidden(&mut s), [false, true], "one undo step");
    let list = s.run("arrange.selectionPane", &json!({})).unwrap();
    assert_eq!(list[0]["floating"], true);
}

/// EasyWriter engine-gaps-pictures: the picture's draws on the first page, flattened through groups and turns.
fn picture_draws(s: &mut Session) -> Vec<ew_doc_layout::display::Draw> {
    use ew_doc_layout::display::{DisplayOptions, Draw, page_display};
    fn flat(d: Vec<Draw>, out: &mut Vec<Draw>) {
        for x in d {
            match x {
                Draw::Rotated { items, .. } | Draw::Clip { items, .. } => flat(items, out),
                Draw::Group(g) => {
                    out.push(Draw::Group(g.clone()));
                    flat(g.items.clone(), out);
                }
                x => out.push(x),
            }
        }
    }
    let l = s.layout();
    let mut out = Vec::new();
    flat(
        page_display(&s.doc, &l.pages[0], &DisplayOptions::default()),
        &mut out,
    );
    out
}

/// G14, G20 and Crop to Shape: an outline keeps what it is not told to change, an outer and an inner shadow replace each
/// other, every effect lands in the picture's look and drawn group, each change is one undo step, and Reset Picture takes
/// them all off.
#[test]
fn picture_outline_effects_and_crop_shape() {
    use ew_doc_layout::display::Draw;
    use ew_scene::Effect;
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.picture",
        &json!({"data": super::super::insert::base64_encode(&png(20, 10)), "width": 100}),
    )
    .unwrap();
    let look = |s: &mut Session| s.run("object.get", &json!({})).unwrap()["picture"].clone();
    s.run(
        "picture.format",
        &json!({"outline": {"color": "C00000", "width": 3, "dash": "dash"}}),
    )
    .unwrap();
    s.run(
        "picture.format",
        &json!({"outline": {"sketch": "scribble"}}),
    )
    .unwrap();
    let l = look(&mut s);
    assert_eq!(
        l["outline"],
        json!({"color": "C00000", "width": 3.0, "dash": "dash", "sketch": "scribble"})
    );
    s.run("picture.format", &json!({"shadow": {"color": "000000", "transparency": 60, "blur": 4, "distance": 3, "angle": 45}})).unwrap();
    s.run(
        "picture.format",
        &json!({"innerShadow": {"blur": 5, "distance": 4, "angle": 225}}),
    )
    .unwrap();
    let l = look(&mut s);
    assert!(
        l["fx"]["shadow"].is_null() && l["fx"]["innerShadow"]["blur"] == 5.0,
        "{l}"
    );
    s.run(
        "picture.format",
        &json!({"shadow": {"blur": 4, "distance": 3, "angle": 45}, "reflection": {"size": 55, "distance": 4, "transparency": 50},
            "glow": {"color": "156082", "size": 8, "transparency": 60}, "softEdge": 2.5, "bevel": {"kind": "angle", "width": 6, "height": 6},
            "rotation": {"x": 20, "y": 10, "z": 0, "fov": 0}}),
    )
    .unwrap();
    let l = look(&mut s);
    for k in [
        "shadow",
        "reflection",
        "glow",
        "softEdge",
        "bevel",
        "rotation",
    ] {
        assert!(!l["fx"][k].is_null(), "{k}: {l}");
    }
    assert!(
        l["fx"]["innerShadow"].is_null(),
        "the outer shadow replaced the inner one"
    );
    // Room for them: the reflection's share of the 50 pt height below, the glow round it.
    let (_, o) = selected(&s).unwrap();
    let ext = o.frame().unwrap().2.effect;
    assert!(
        ext[3] >= 4.0 + 50.0 * 0.55 - 0.01 && ext[0] >= 8.0,
        "{ext:?}"
    );
    // Drawn as one group with the outline, its effects and its turn.
    let d = picture_draws(&mut s);
    let group = d
        .iter()
        .find_map(|x| {
            if let Draw::Group(g) = x {
                Some(g.clone())
            } else {
                None
            }
        })
        .expect("a group");
    assert!(
        group
            .effects
            .iter()
            .any(|e| matches!(e, Effect::Reflection { .. }))
            && group
                .effects
                .iter()
                .any(|e| matches!(e, Effect::InnerShadow { .. }))
    );
    assert!(group.transform.as_coeffs()[0] < 0.99, "turned");
    assert!(
        d.iter().any(|x| matches!(x, Draw::Vector(_))),
        "the outline"
    );
    // Crop to Shape: an oval, the outline follows it; a rectangle takes it off.
    s.run("picture.cropToShape", &json!({"preset": "ellipse"}))
        .unwrap();
    assert_eq!(look(&mut s)["cropShape"], "ellipse");
    assert!(
        s.run("picture.cropToShape", &json!({"preset": "noSuchShape"}))
            .is_err()
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert!(look(&mut s)["cropShape"].is_null(), "one undo step");
    s.run("picture.cropToShape", &json!({"preset": "star5"}))
        .unwrap();
    // Null removes one effect; Reset Picture takes the look off.
    s.run("picture.format", &json!({"glow": null, "outline": null}))
        .unwrap();
    let l = look(&mut s);
    assert!(l["fx"]["glow"].is_null() && l["outline"].is_null() && !l["fx"]["bevel"].is_null());
    s.run("picture.reset", &json!({})).unwrap();
    let l = look(&mut s);
    assert!(
        l["fx"] == json!({}) && l["outline"].is_null() && l["cropShape"].is_null(),
        "{l}"
    );
    assert!(
        !picture_draws(&mut s)
            .iter()
            .any(|x| matches!(x, Draw::Group(_)))
    );
}

/// A Word shape in 3-D: a cube in metal with a red extrusion, in line with text.
const CUBE_DRAWING: &str = r#"<w:drawing><wp:inline><wp:extent cx="1828800" cy="914400"/><wp:docPr id="1" name="Cube"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:scene3d><a:camera prst="isometricOffAxis1Right"/><a:lightRig rig="balanced" dir="tl"/></a:scene3d><a:sp3d extrusionH="76200" contourW="12700" prstMaterial="metal"><a:extrusionClr><a:srgbClr val="FF0000"/></a:extrusionClr></a:sp3d></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing>"#;

/// A Word picture with its own 3-D format: a light rig, a depth, a material, a top bevel and a contour colour.
const PICTURE_DRAWING: &str = r#"<w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><wp:docPr id="2" name="Picture"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="2" name="Picture"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="balanced" dir="tl"/></a:scene3d><a:sp3d extrusionH="38100" prstMaterial="plastic"><a:bevelT w="63500" h="25400" prst="angle"/><a:contourClr><a:srgbClr val="00B050"/></a:contourClr></a:sp3d></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#;

/// A Word file whose only paragraph holds `drawing`, with a picture `media/p.png` as `rId2`.
fn three_d_docx(drawing: &str) -> Vec<u8> {
    use std::io::Write;
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let rel = |id: &str, ty: &str, target: &str| {
        format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}" Target="{target}"/>"#
        )
    };
    let parts = [
        (
            "_rels/.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
                rel("rId1", "officeDocument", "word/document.xml")
            ),
        ),
        (
            "word/document.xml",
            format!(
                r#"<w:document {ns}><w:body><w:p><w:r>{drawing}</w:r></w:p></w:body></w:document>"#
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
                rel("rId2", "image", "media/p.png")
            ),
        ),
    ];
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, xml) in parts {
        zw.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(xml.as_bytes()).unwrap();
    }
    zw.start_file("word/media/p.png", zip::write::SimpleFileOptions::default())
        .unwrap();
    zw.write_all(&png(20, 10)).unwrap();
    zw.finish().unwrap().into_inner()
}

/// The word/document.xml of `doc` saved as a Word file.
fn saved_xml(doc: &ew_doc::Document) -> String {
    use std::io::Read;
    let bytes = crate::io::save_bytes("k.docx", doc).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    z.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

/// The kept 3-D format and effects of each picture in `objects` (`pictures`) or each shape, members of groups included.
fn kept_looks<'a>(
    objects: impl Iterator<Item = &'a InlineObject>,
    pictures: bool,
) -> Vec<(
    Option<std::sync::Arc<ew_doc::para::KeptLook>>,
    ew_doc::effects::ShapeEffects,
)> {
    objects
        .flat_map(|o| match o {
            InlineObject::Group { children, .. } => children.iter().map(|c| &c.obj).collect(),
            o => vec![o],
        })
        .filter(|o| match o {
            InlineObject::Image { .. } => pictures,
            InlineObject::Shape { .. } => !pictures,
            _ => false,
        })
        .filter_map(InlineObject::frame)
        .map(|(_, _, f)| (f.kept_look.clone(), f.fx))
        .collect()
}

fn body_objects(doc: &ew_doc::Document) -> Vec<InlineObject> {
    let mut out = Vec::new();
    doc.objects_in_reading_order(&mut |o| out.push(o.clone()));
    out
}

#[test]
fn a_kept_3d_format_survives_copy_paste_undo_and_another_document() {
    let mut s = Session::new(ew_docx::read(&three_d_docx(CUBE_DRAWING)).unwrap());
    let read = kept_looks(body_objects(&s.doc).iter(), false);
    assert!(
        matches!(&read[..], [(Some(_), _)]),
        "the shape's 3-D format is kept as read: {read:?}"
    );
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("edit.copy", &json!({})).unwrap();
    s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
    s.run("edit.paste", &json!({})).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    s.run("edit.redo", &json!({})).unwrap();
    let both = kept_looks(body_objects(&s.doc).iter(), false);
    assert_eq!(
        both,
        [read[0].clone(), read[0].clone()],
        "the copy's paste is a second shape with the same kept 3-D format"
    );
    let xml = saved_xml(&s.doc);
    for value in [
        r#"prst="isometricOffAxis1Right""#,
        r#"rig="balanced""#,
        r#"dir="tl""#,
        r#"extrusionH="76200""#,
        r#"contourW="12700""#,
        r#"prstMaterial="metal""#,
        r#"<a:extrusionClr><a:srgbClr val="FF0000"/>"#,
    ] {
        assert_eq!(
            xml.matches(value).count(),
            2,
            "both shapes keep {value} in the save: {xml}"
        );
    }
    let mut other = Session::new(ew_doc::Document::new());
    let pasted = crate::cmd::paste::adopt(&mut other, s.doc.clone());
    let into_other = kept_looks(
        pasted
            .blocks
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| p.objects.iter()),
        false,
    );
    assert_eq!(
        into_other,
        [read[0].clone(), read[0].clone()],
        "a paste into another document keeps each shape's 3-D format"
    );
}

#[test]
fn clearing_a_picture_s_effects_drops_its_kept_3d_format() {
    for (cmd, args) in [
        ("picture.format", json!({"clear": true})),
        ("picture.reset", json!({})),
    ] {
        let mut s = Session::new(ew_docx::read(&three_d_docx(PICTURE_DRAWING)).unwrap());
        s.run("select.objects", &json!({"index": 0})).unwrap();
        assert!(
            matches!(
                &kept_looks(body_objects(&s.doc).iter(), true)[..],
                [(Some(_), _)]
            ),
            "the picture's 3-D format is kept as read"
        );
        s.run(cmd, &args).unwrap();
        let after = kept_looks(body_objects(&s.doc).iter(), true);
        assert!(
            matches!(&after[..], [(None, _)]),
            "{cmd} drops the kept 3-D format: {after:?}"
        );
        let xml = saved_xml(&s.doc);
        assert!(
            !xml.contains("<a:scene3d") && !xml.contains("<a:sp3d"),
            "after {cmd} a save holds no 3-D format: {xml}"
        );
    }
}

#[test]
fn group_and_ungroup_keep_a_member_s_3d_format() {
    let mut s = Session::new(ew_docx::read(&three_d_docx(PICTURE_DRAWING)).unwrap());
    let read = kept_looks(body_objects(&s.doc).iter(), true);
    assert!(
        matches!(&read[..], [(Some(_), _)]),
        "the picture's 3-D format is kept as read: {read:?}"
    );
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 40, "height": 20}),
    )
    .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    let objects = body_objects(&s.doc);
    let group = objects
        .iter()
        .find_map(|o| match o {
            InlineObject::Group { float, .. } => Some(float),
            _ => None,
        })
        .expect("the picture and the shape are grouped");
    assert!(
        group.kept_look.is_none(),
        "the group holds no member's 3-D format"
    );
    assert_eq!(
        kept_looks(objects.iter(), true),
        read,
        "the grouped picture keeps its 3-D format"
    );
    assert_eq!(
        saved_xml(&s.doc).matches(r#"rig="balanced""#).count(),
        1,
        "the grouped picture's 3-D format is saved"
    );
    s.run("arrange.ungroup", &json!({})).unwrap();
    assert_eq!(
        kept_looks(body_objects(&s.doc).iter(), true),
        read,
        "the ungrouped picture keeps its 3-D format"
    );
    assert_eq!(
        saved_xml(&s.doc).matches(r#"rig="balanced""#).count(),
        1,
        "the ungrouped picture's 3-D format is saved"
    );
}

/// G28: the dark and light variations recolour through the picture's greys, Black and White follows its threshold, Color
/// Tone warms, No Recolor gives the original back, and Set Transparent Color clears one colour.
#[test]
fn recolours_and_the_transparent_colour() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "insert.picture",
        &json!({"data": super::super::insert::base64_encode(&png(20, 10))}),
    )
    .unwrap();
    let pixel = |s: &mut Session, x: u32, y: u32| shown(s).get_pixel(x, y).0;
    let (red, white) = (pixel(&mut s, 10, 5), pixel(&mut s, 0, 0));
    s.run("picture.color", &json!({"mode": "dark", "color": "0000FF"}))
        .unwrap();
    let p = pixel(&mut s, 0, 0);
    assert!(p[2] > 240 && p[0] < 10, "white goes to the colour: {p:?}");
    s.run(
        "picture.color",
        &json!({"mode": "light", "color": "0000FF"}),
    )
    .unwrap();
    assert!(
        pixel(&mut s, 10, 5)[0] > 50,
        "red's grey lightens toward white"
    );
    s.run(
        "picture.color",
        &json!({"mode": "blackAndWhite", "threshold": 25}),
    )
    .unwrap();
    assert_eq!(
        pixel(&mut s, 10, 5)[..3],
        [255, 255, 255],
        "red is lighter than a 25% threshold"
    );
    s.run(
        "picture.color",
        &json!({"mode": "blackAndWhite", "threshold": 75}),
    )
    .unwrap();
    assert_eq!(pixel(&mut s, 10, 5)[..3], [0, 0, 0]);
    // Recolor and tone are settings of their own: No Recolor first, then the tone shows on the picture's own colours.
    s.run("picture.color", &json!({"mode": "none"})).unwrap();
    s.run(
        "picture.color",
        &json!({"mode": "tone", "temperature": 4700}),
    )
    .unwrap();
    let warm = pixel(&mut s, 0, 0);
    assert!(warm[2] < warm[0], "warmer: less blue {warm:?}");
    // Tone and Recolor are settings of their own, as in Word: each goes back to its own neutral.
    s.run(
        "picture.color",
        &json!({"mode": "tone", "temperature": 6500}),
    )
    .unwrap();
    s.run("picture.color", &json!({"mode": "none"})).unwrap();
    assert_eq!((pixel(&mut s, 10, 5), pixel(&mut s, 0, 0)), (red, white));
    s.run("picture.transparentColor", &json!({"color": "FFFFFF"}))
        .unwrap();
    assert_eq!((pixel(&mut s, 0, 0)[3], pixel(&mut s, 10, 5)), (0, red));
    assert!(s.run("picture.transparentColor", &json!({})).is_err());
}

/// Compress Pictures: a resolution of the drawn size, cropped areas deleted, the selected picture or all of them.
#[test]
fn compress_by_resolution_and_crop() {
    let mut s = Session::new(ew_doc::Document::new());
    let noisy = {
        let img = image::RgbImage::from_fn(400, 300, |x, y| {
            image::Rgb([
                (x * 7 % 251) as u8,
                (y * 13 % 241) as u8,
                ((x ^ y) % 255) as u8,
            ])
        });
        let mut b = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
            .unwrap();
        b
    };
    let data = super::super::insert::base64_encode(&noisy);
    s.run("insert.picture", &json!({"data": data, "width": 72}))
        .unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.picture", &json!({"data": data, "width": 72}))
        .unwrap();
    let size = |s: &Session, o: &InlineObject| {
        let InlineObject::Image { media, .. } = o else {
            unreachable!()
        };
        image::load_from_memory(s.doc.media.get(media.as_str()).unwrap())
            .unwrap()
            .width()
    };
    s.run("picture.crop", &json!({"left": 0.5})).unwrap();
    let r = s
        .run(
            "picture.compress",
            &json!({"ppi": 96, "deleteCropped": true}),
        )
        .unwrap();
    assert_eq!(r["compressed"], 1);
    let (_, o) = selected(&s).unwrap();
    // One inch drawn at 96 ppi, from the half the crop showed.
    assert_eq!(size(&s, &o), 96);
    let InlineObject::Image { crop, .. } = &o else {
        unreachable!()
    };
    assert_eq!(*crop, [0.0; 4]);
    let r = s
        .run("picture.compress", &json!({"ppi": 48, "all": true}))
        .unwrap();
    assert_eq!(r["compressed"], 2);
    assert!(all_objects(&s).iter().all(|(_, o)| size(&s, o) == 48));
    s.run("edit.undo", &json!({})).unwrap();
    assert!(
        all_objects(&s).iter().any(|(_, o)| size(&s, o) == 400),
        "one undo step"
    );
}

/// EasyWriter engine-gaps-pictures: the Word probe. With `EW_PICTURE_PROBE` naming a folder, writes `pictures.docx` (one picture
/// per effect, outline and crop shape, made by the commands) and `pictures-ours.png` (its first page as the engine draws it),
/// for `pdf.ps1` to render in Word and compare. Run with `--ignored`.
#[test]
#[ignore]
fn word_probe_of_picture_looks() {
    let Ok(dir) = std::env::var("EW_PICTURE_PROBE") else {
        return;
    };
    let mut s = Session::new(ew_doc::Document::new());
    let pic = {
        let img = image::RgbaImage::from_fn(160, 100, |x, y| {
            if (40..120).contains(&x) && (25..75).contains(&y) {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([48, 112, 192, 255])
            }
        });
        let mut b = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
            .unwrap();
        super::super::insert::base64_encode(&b)
    };
    let looks: Vec<(&str, &str, Value)> = vec![
        (
            "shadow",
            "picture.format",
            json!({"shadow": {"color": "000000", "transparency": 60, "blur": 4, "distance": 3, "angle": 45}}),
        ),
        (
            "inner",
            "picture.format",
            json!({"innerShadow": {"color": "000000", "transparency": 50, "blur": 5, "distance": 4, "angle": 45}}),
        ),
        (
            "reflection",
            "picture.format",
            json!({"reflection": {"size": 55, "distance": 4, "transparency": 50, "blur": 0.5}}),
        ),
        (
            "glow",
            "picture.format",
            json!({"glow": {"color": "E97132", "size": 8, "transparency": 60}}),
        ),
        ("soft", "picture.format", json!({"softEdge": 10})),
        (
            "bevel",
            "picture.format",
            json!({"bevel": {"kind": "circle", "width": 6, "height": 6}}),
        ),
        (
            "rotation",
            "picture.format",
            json!({"rotation": {"x": -45, "y": 35, "z": 0, "fov": 0}}),
        ),
        (
            "dashed",
            "picture.format",
            json!({"outline": {"color": "C00000", "width": 3, "dash": "dashDot"}}),
        ),
        (
            "sketched",
            "picture.format",
            json!({"outline": {"color": "C00000", "width": 2, "sketch": "freehand"}}),
        ),
        ("oval", "picture.cropToShape", json!({"preset": "ellipse"})),
    ];
    for (label, id, args) in &looks {
        s.run("text.insert", &json!({"text": format!("{label}: ")}))
            .unwrap();
        s.run("insert.picture", &json!({"data": pic, "width": 96}))
            .unwrap();
        s.run(id, args).unwrap_or_else(|e| panic!("{label}: {e}"));
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = ew_docx::write(&s.doc).unwrap();
    std::fs::write(std::path::Path::new(&dir).join("pictures.docx"), &bytes).unwrap();
    // As read back from the file, so what is drawn is what was saved.
    let mut back = Session::new(ew_docx::read(&bytes).unwrap());
    let l = back.layout();
    for (i, page) in l.pages.iter().enumerate().take(3) {
        let img = ew_doc_layout::display::render_page(&back.doc, page, 1.5, &Default::default());
        std::fs::write(
            std::path::Path::new(&dir).join(format!("pictures-ours-{}.png", i + 1)),
            img.to_png(),
        )
        .unwrap();
    }
}

/// A floating picture keeps its look on the page too (the page's items name its block by its id).
#[test]
fn a_floating_picture_is_drawn_with_its_look() {
    use ew_doc_layout::display::Draw;
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Text beside a picture."}))
        .unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run(
        "insert.picture",
        &json!({"data": super::super::insert::base64_encode(&png(20, 10)), "width": 100}),
    )
    .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.run(
        "picture.format",
        &json!({"glow": {"color": "156082", "size": 8, "transparency": 60}}),
    )
    .unwrap();
    assert!(
        picture_draws(&mut s)
            .iter()
            .any(|x| matches!(x, Draw::Group(_)))
    );
}

/// EasyWriter engine-pictures-2: the selected picture as it is shown (`picture.data`), its colour settings drawn on it.
fn shown(s: &mut Session) -> image::RgbaImage {
    let d = s.run("picture.data", &json!({})).unwrap();
    let bytes = super::super::insert::base64_decode(d["base64"].as_str().unwrap()).unwrap();
    image::load_from_memory(&bytes).unwrap().to_rgba8()
}

/// The page point at the middle of the character at `pos`'s line, just right of `pos`.
fn point_at(s: &mut Session, pos: &Pos) -> (usize, f32, f32) {
    let c = s.layout().caret(pos).expect("a caret there");
    (c.page, c.x + 2.0, c.top + c.height / 2.0)
}

fn context_point(s: &mut Session, (page, x, y): (usize, f32, f32)) {
    s.run(
        "select.contextPoint",
        &json!({"page": page, "x": x, "y": y}),
    )
    .expect("select.contextPoint runs");
}

// Word's right press. On a picture it selects the picture alone; inside a selected word it keeps the
// selection; past the selection it is a caret at the point.
#[test]
fn select_context_point_takes_a_picture_keeps_a_selection_and_moves_a_caret() {
    let mut s = inline_picture_session();
    s.run("caret.docStart", &json!({})).unwrap();
    assert!(selected(&s).is_none() || s.sel.is_collapsed());
    let o = object_area(&mut s);
    context_point(
        &mut s,
        (o.page, o.rect.x + o.rect.w / 2.0, o.rect.y + o.rect.h / 2.0),
    );
    let (a, b) = s.sel.ordered();
    assert_eq!(
        (a.clone(), b.off),
        (o.pos(), o.off + ew_doc::para::OBJ.len_utf8()),
        "the picture alone is selected"
    );
    assert!(
        !s.run("object.get", &json!({})).unwrap().is_null(),
        "object.get answers the picture"
    );

    // "First paragraph." with "paragraph" selected: a right press in it keeps the selection.
    let word = (Pos::body(0, 6), Pos::body(0, 15));
    s.run("select.range", &json!({"anchor": word.0, "focus": word.1}))
        .unwrap();
    let inside = point_at(&mut s, &Pos::body(0, 9));
    context_point(&mut s, inside);
    assert_eq!(s.sel.ordered(), word, "a press inside keeps the selection");

    // Past the selection, at "First": a caret at the point.
    let before = point_at(&mut s, &Pos::body(0, 2));
    context_point(&mut s, before);
    assert!(s.sel.is_collapsed(), "a caret");
    assert_eq!(s.sel.focus.path, Pos::body(0, 0).path);
    assert!(
        (2..=3).contains(&s.sel.focus.off),
        "at the point: {:?}",
        s.sel.focus
    );
}

// Remove Hyperlink at a caret takes the whole link, so `select.link` selects the link's run around the
// caret, across runs of other formatting, and nothing else.
#[test]
fn select_link_selects_the_whole_link_around_the_caret() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "See the quick fox now"}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": Pos::body(0, 4), "focus": Pos::body(0, 17)}),
    )
    .unwrap();
    s.run("insert.link", &json!({"url": "https://example.com/a"}))
        .unwrap();
    // "quick" bold inside the link: two more runs, one link.
    s.run(
        "select.range",
        &json!({"anchor": Pos::body(0, 8), "focus": Pos::body(0, 13)}),
    )
    .unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": Pos::body(0, 10)}))
        .unwrap();
    s.run("select.link", &json!({})).unwrap();
    assert_eq!(s.sel.ordered(), (Pos::body(0, 4), Pos::body(0, 17)));
    s.run("insert.removeLink", &json!({})).unwrap();
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert!(p.runs.iter().all(|r| r.props.link.is_none()));

    s.run("caret.set", &json!({"pos": Pos::body(0, 1)}))
        .unwrap();
    assert!(
        s.run("select.link", &json!({})).is_err(),
        "outside a link it is off"
    );
}

/// The text of the body's first paragraph, and the link of each of its characters.
fn linked(s: &Session) -> (String, Vec<Option<String>>) {
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let links = p
        .text
        .char_indices()
        .map(|(at, _)| p.props_of_char(at).link.clone())
        .collect();
    (p.text.clone(), links)
}

/// `insert.link` with `edit` is PowerPoint's Edit Hyperlink: a caret in a link relinks the whole link and types nothing, and a
/// selection whose text the dialog changed is replaced by the new text, linked. Without `edit` the command acts as before.
#[test]
fn insert_link_with_edit_relinks_the_whole_link_or_replaces_a_changed_text() {
    let (a, b, c) = (
        "https://example.com/a",
        "https://example.com/b",
        "https://example.com/c",
    );
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "See Example now"}))
        .unwrap();
    s.run(
        "select.range",
        &json!({"anchor": Pos::body(0, 4), "focus": Pos::body(0, 11)}),
    )
    .unwrap();
    s.run("insert.link", &json!({"url": a})).unwrap();
    s.run("caret.set", &json!({"pos": Pos::body(0, 7)}))
        .unwrap();
    s.run("insert.link", &json!({"url": b, "edit": true}))
        .unwrap();
    let (text, links) = linked(&s);
    assert_eq!(text, "See Example now", "no text is typed");
    let want: Vec<Option<String>> = (0..text.len())
        .map(|i| (4..11).contains(&i).then(|| b.to_owned()))
        .collect();
    assert_eq!(links, want, "the whole word takes the new link");

    s.run("caret.set", &json!({"pos": Pos::body(0, 7)}))
        .unwrap();
    s.run("insert.link", &json!({"url": c})).unwrap();
    assert_eq!(
        linked(&s).0,
        format!("See Exa{c}mple now"),
        "without edit the link is typed at the caret, as before"
    );

    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "abc def"})).unwrap();
    s.run(
        "select.range",
        &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)}),
    )
    .unwrap();
    s.run(
        "insert.link",
        &json!({"url": "u", "text": "xyz", "edit": true}),
    )
    .unwrap();
    let (text, links) = linked(&s);
    assert_eq!(text, "xyz def", "the changed text replaces the selection");
    assert!(
        links.iter().take(3).all(|l| l.as_deref() == Some("u"))
            && links[3..].iter().all(Option::is_none),
        "only xyz is linked: {links:?}"
    );

    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "abc def"})).unwrap();
    s.run(
        "select.range",
        &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)}),
    )
    .unwrap();
    s.run(
        "insert.link",
        &json!({"url": "u", "text": "abc", "edit": true}),
    )
    .unwrap();
    let (text, links) = linked(&s);
    assert_eq!(text, "abc def", "the same text stays");
    assert!(
        links.iter().take(3).all(|l| l.as_deref() == Some("u"))
            && links[3..].iter().all(Option::is_none),
        "abc takes the link: {links:?}"
    );
}

#[test]
fn insert_link_at_a_bare_caret_types_the_places_name_and_a_selection_keeps_its_text() {
    let slide = "ppaction://hlinksldjump?slide=257";
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Go "})).unwrap();
    s.run(
        "insert.link",
        &json!({"url": slide, "name": "Plans", "edit": true}),
    )
    .unwrap();
    let (text, links) = linked(&s);
    assert_eq!(text, "Go Plans", "the place's name is typed");
    assert!(
        links[..3].iter().all(Option::is_none)
            && links[3..].iter().all(|l| l.as_deref() == Some(slide)),
        "only the name is linked: {links:?}"
    );

    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "abc def"})).unwrap();
    s.run(
        "select.range",
        &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)}),
    )
    .unwrap();
    s.run(
        "insert.link",
        &json!({"url": slide, "name": "Plans", "edit": true}),
    )
    .unwrap();
    let (text, links) = linked(&s);
    assert_eq!(text, "abc def", "a selection keeps its text");
    assert!(
        links.iter().take(3).all(|l| l.as_deref() == Some(slide)),
        "abc takes the link: {links:?}"
    );
}
