use super::*;

/// A blank Letter page's list (612 × 792 points on white), as a document's first page.
fn letter(layers: Vec<Layer>) -> DisplayList {
    DisplayList::new(612.0, 792.0, Some(Rgb::WHITE), layers)
}

/// The first and last pixel rows with ink in a black-on-white [`render_text_line`] raster.
fn ink_rows(img: &Rendered) -> Option<(usize, usize)> {
    let w = img.width as usize * 4;
    let rows: Vec<usize> = img
        .pixels
        .chunks(w)
        .enumerate()
        .filter(|(_, r)| r.chunks(4).any(|p| p[0] < 128))
        .map(|(i, _)| i)
        .collect();
    Some((*rows.first()?, *rows.last()?))
}

/// #2570: a font with a very tall ascent (Amiri Quran's is 1.8 em, for stacked marks) put its
/// font list entry's baseline below the row, so the name was cut in half, and every tall-ascent
/// font sat lower than its neighbours. The entry's capitals are now centred in the row,
/// whatever the ascent.
#[test]
fn a_tall_ascent_font_list_entry_sits_where_the_others_do() {
    // Source Sans 3 renamed (same length) with its ascent set to Amiri Quran's 1815/1000 em.
    let mut data = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceSans3-Regular.ttf"
    ))
    .unwrap();
    let utf16 = |s: &str| {
        s.encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<u8>>()
    };
    for (from, to) in [
        (utf16("Source Sans 3"), utf16("Talled Sans 3")),
        (b"Source Sans 3".to_vec(), b"Talled Sans 3".to_vec()),
    ] {
        let mut i = 0;
        while let Some(at) = data[i..].windows(from.len()).position(|w| w == from) {
            data[i + at..i + at + to.len()].copy_from_slice(&to);
            i += at + to.len();
        }
    }
    let table = |data: &[u8], tag: &[u8; 4]| {
        let n = u16::from_be_bytes([data[4], data[5]]) as usize;
        (0..n)
            .map(|k| 12 + k * 16)
            .find(|&r| &data[r..r + 4] == tag)
            .map(|r| u32::from_be_bytes(data[r + 8..r + 12].try_into().unwrap()) as usize)
            .unwrap()
    };
    let upem =
        u16::from_be_bytes(data[table(&data, b"head") + 18..][..2].try_into().unwrap()) as f64;
    let tall = ((upem * 1.815) as i16).to_be_bytes();
    let (hhea, os2) = (table(&data, b"hhea"), table(&data, b"OS/2"));
    for at in [hhea + 4, os2 + 68, os2 + 74] {
        data[at..at + 2].copy_from_slice(&tall);
    }
    assert!(ew_fonts::FontDb::global().add_font(data) > 0);
    let db = ew_fonts::FontDb::global();
    let tall_face = db.face("Talled Sans 3", "Regular");
    let normal = db.face(ew_fonts::FALLBACK_FAMILY, "Regular");
    assert_eq!(tall_face.family, "Talled Sans 3");
    assert!(
        tall_face.ascent > normal.ascent * 1.5,
        "patched ascent {} vs {}",
        tall_face.ascent,
        normal.ascent
    );
    // The font list's entry: 13 pt text in a 244×22 pt row, 2 pt in.
    let entry = |f: &ew_fonts::FontFace| {
        ink_rows(&render_text_line(
            f,
            "Amiri Quran",
            13.0,
            244.0,
            22.0,
            2.0,
            2.0,
        ))
    };
    let (top, bottom) = entry(&normal).unwrap();
    let (tall_top, tall_bottom) = entry(&tall_face).unwrap();
    assert_eq!(
        (tall_top, tall_bottom),
        (top, bottom),
        "same glyphs, same place in the row"
    );
    assert!(
        top > 0 && bottom < 43,
        "the name isn't clipped: ink rows {top}..={bottom} of 44"
    );
    // Centred: as much room above the capitals as below the descender, within a few pixels.
    let (above, below) = (top as i32, 43 - bottom as i32);
    assert!(
        (above - below).abs() <= 6,
        "rows above {above}, below {below}"
    );
}

/// #299: a filled shape colours the caret's background only inside its outline: an
/// ellipse's corner shows what lies beneath, its centre the fill.
#[test]
fn background_follows_a_shapes_outline_not_its_box() {
    let opts = PaintOptions::default();
    let ellipse = Draw::Shape {
        rect: ew_geom::Rect::new(100.0, 100.0, 200.0, 100.0),
        kind: ShapeKind::Ellipse,
        fill: Some(Paint::solid(Rgb::BLACK)),
        stroke: None,
        stroke_width: 0.0,
        effects: Default::default(),
        corner: None,
        dash: Vec::new(),
        cap: Default::default(),
        join: crate::Join::Round,
        miter: 4.0,
        outline_reach: None,
    };
    let at = |x: f32, y: f32| {
        let mut bg = [255.0; 3];
        blend_backgrounds(
            std::slice::from_ref(&ellipse),
            ew_geom::Point::new(x, y),
            &opts,
            &mut bg,
            0,
        );
        bg
    };
    assert_eq!(at(200.0, 150.0), [0.0; 3], "the centre is the fill");
    assert_eq!(
        at(103.0, 103.0),
        [255.0; 3],
        "the box's corner is outside the ellipse"
    );
    assert_eq!(at(350.0, 150.0), [255.0; 3], "outside the box");
}

#[test]
fn stem_darkening_follows_the_macos_curve() {
    assert_eq!(stem_darkening(0.0), 0.0);
    assert_eq!(stem_darkening(f64::NAN), 0.0);
    assert_eq!(stem_darkening(-5.0), 0.0);
    // Small text grows in proportion to its pixel size...
    assert!((stem_darkening(10.0) - 10.0 * 0.0121 * 2.25 / 2.0).abs() < 1e-9);
    // ...body text on a Retina screen hits the 0.3 px cap...
    assert_eq!(stem_darkening(30.0), 0.3);
    assert_eq!(stem_darkening(72.0), 0.3);
    // ...and display sizes aren't darkened at all.
    assert_eq!(stem_darkening(72.5), 0.0);
}

/// A PNG signature, an IHDR declaring `w`×`h` 8-bit RGBA and a short IDAT (all CRCs valid, so
/// the header parses), with no real pixel data.
fn ihdr_only_png(w: u32, h: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        let mut crc = 0xffff_ffffu32;
        for b in &body {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &[0x78, 0x9c, 0, 0]);
    out
}

#[test]
fn decode_budget_is_checked_from_the_header() {
    let mut buf = Vec::new();
    let img = image::RgbaImage::from_fn(16, 8, |x, y| image::Rgba([x as u8, y as u8, 9, 255]));
    img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .unwrap();
    // Decode, the RGBA conversion and the premultiplied copy are charged: two buffers at peak.
    assert!(decode_pixmap_within(&buf, 1024).is_some());
    assert!(decode_pixmap_within(&buf, 1023).is_none());
    // 16-bit RGBA decodes to 8 bytes a pixel, alive with its RGBA8 copy: 12 bytes a pixel.
    let mut wide = Vec::new();
    let img16 = image::ImageBuffer::<image::Rgba<u16>, _>::from_fn(16, 8, |x, y| {
        image::Rgba([x as u16 * 999, y as u16, 9, 65535])
    });
    image::DynamicImage::ImageRgba16(img16)
        .write_to(
            &mut std::io::Cursor::new(&mut wide),
            image::ImageFormat::Png,
        )
        .unwrap();
    assert!(
        decode_pixmap_within(&wide, 1024).is_none(),
        "two RGBA8 buffers' worth is not enough for RGBA16"
    );
    assert!(decode_pixmap_within(&wide, 1536).is_some());
    // A header (valid CRC) claiming 60000x60000 with no pixel data reads fine, then the budget refuses it.
    let hdr = ihdr_only_png(60_000, 60_000);
    assert_eq!(image_size(&hdr), Some((60_000, 60_000)));
    assert!(decode_pixmap(&hdr).is_none());
}

/// A `Rendered` whose pixels don't match its claimed size isn't padded out to that size: a
/// 60000×60000 claim over no pixels would allocate 14 GB. It, and any mismatch, encodes to
/// nothing (JPEG used to assert on the length).
#[test]
fn encoders_refuse_pixels_that_dont_match_the_size() {
    let huge = Rendered {
        width: 60_000,
        height: 60_000,
        pixels: Vec::new(),
    };
    assert!(huge.to_png().is_empty());
    assert!(huge.to_jpeg(80).is_empty());
    let short = Rendered {
        width: 2,
        height: 2,
        pixels: vec![255; 4],
    };
    assert!(short.to_png().is_empty());
    assert!(short.to_jpeg(80).is_empty());
    let long = Rendered {
        width: 1,
        height: 1,
        pixels: vec![255; 8],
    };
    assert!(long.to_png().is_empty());
    let ok = Rendered {
        width: 2,
        height: 2,
        pixels: vec![255; 16],
    };
    assert!(!ok.to_png().is_empty());
    assert!(!ok.to_jpeg(80).is_empty());
}

#[test]
fn page_raster_is_capped_by_total_pixels() {
    let page = letter(Vec::new());
    let opts = PaintOptions::default();
    let big = render_region_capped(
        &page,
        &NoMedia,
        3000,
        2000,
        Affine::scale(4.0),
        &opts,
        100_000,
    );
    assert!(
        big.width as u64 * big.height as u64 <= 100_000,
        "{}x{}",
        big.width,
        big.height
    );
    assert!(big.width > 300 && big.height > 200);
    assert_eq!(
        big.pixels.len() as u64,
        big.width as u64 * big.height as u64 * 4
    );
    let ok = render_region_capped(&page, &NoMedia, 300, 200, Affine::IDENTITY, &opts, 100_000);
    assert_eq!((ok.width, ok.height), (300, 200));
}

#[test]
fn hostile_scale_is_clamped() {
    let page = letter(Vec::new());
    let img = render_list(&page, &NoMedia, f32::NAN, &PaintOptions::default());
    assert_eq!(img.width, 612);
    let big = render_list(&page, &NoMedia, 1e9, &PaintOptions::default());
    assert!(big.width <= MAX_SIDE);
    assert!(decode_pixmap(b"not an image").is_none());
}

/// A JPEG whose headers say progressive (SOF2, a DC-only first scan) and `w` × `h`, its three
/// components unsubsampled, with no pixel data that size.
fn progressive_jpeg_header(w: u16, h: u16) -> Vec<u8> {
    let mut jpeg = Vec::new();
    image::RgbImage::new(16, 16)
        .write_to(
            &mut std::io::Cursor::new(&mut jpeg),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    let sof = jpeg.windows(2).position(|m| m == [0xff, 0xc0]).unwrap();
    jpeg[sof + 1] = 0xc2;
    jpeg[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
    jpeg[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
    for c in 0..3 {
        jpeg[sof + 11 + 3 * c] = 0x11;
    }
    let sos = jpeg.windows(2).position(|m| m == [0xff, 0xda]).unwrap();
    let n = usize::from(jpeg[sos + 4]);
    jpeg[sos + 6 + 2 * n] = 0;
    jpeg
}

#[test]
fn progressive_jpeg_coefficients_count_toward_the_decode_budget() {
    // Two RGBA buffers of 7900 × 7900 fit 512 MB, but RGB output beside three full-size
    // coefficient planes (9 bytes a pixel) doesn't (#3644).
    let jpeg = progressive_jpeg_header(7900, 7900);
    assert!(ew_geom::decode_fits(7900, 7900, ew_geom::MAX_DECODED_BYTES));
    assert!(decode_pixmap(&jpeg).is_none());
    let mut baseline = Vec::new();
    image::RgbImage::new(64, 64)
        .write_to(
            &mut std::io::Cursor::new(&mut baseline),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    assert!(decode_pixmap(&baseline).is_some(), "other JPEGs still draw");
}

/// #3665: a picture too large for the whole cache is kept at half of it, so it is cached
/// instead of decoded again on every render.
#[test]
fn pictures_too_large_for_the_cache_are_kept_smaller() {
    let px = vello_cpu::color::PremulRgba8 {
        r: 40,
        g: 80,
        b: 120,
        a: 200,
    };
    // 6000 × 6000 is 144 MB of RGBA, past the 128 MB cache.
    let big = Pixmap::from_parts(vec![px; 6000 * 6000], 6000, 6000);
    let small = cacheable(big);
    let bytes = small.width() as usize * small.height() as usize * 4;
    assert!(
        bytes <= CACHE_BYTES / 2,
        "{} x {}",
        small.width(),
        small.height()
    );
    assert!(
        small.width() >= 3000 && small.width() == small.height(),
        "aspect kept"
    );
    assert!(
        small
            .data()
            .iter()
            .all(|p| (p.r, p.g, p.b, p.a) == (40, 80, 120, 200)),
        "flat stays flat"
    );
    let mut cache = MediaCache {
        map: HashMap::new(),
        bytes: 0,
    };
    // A source file larger than the whole cache (an uncompressed BMP, say) doesn't count against it.
    let src = Arc::new(vec![0u8; CACHE_BYTES + 1]);
    cache.insert("big", &src, Some(Arc::new(small)), bytes);
    assert!(cache.get("big", &src).is_some(), "cached");
    // Pictures the cache holds as they are keep their size.
    assert_eq!(
        cacheable(Pixmap::from_parts(vec![px; 100 * 50], 100, 50)).width(),
        100
    );
}

#[test]
fn shrinking_averages_premultiplied_pixels() {
    let p = |v: u8| vello_cpu::color::PremulRgba8 {
        r: v,
        g: v,
        b: v,
        a: 255,
    };
    let pm = Pixmap::from_parts(vec![p(0), p(100), p(200), p(40)], 4, 1);
    let out = shrink(&pm, 2).unwrap();
    assert_eq!((out.width(), out.height()), (2, 1));
    assert_eq!(
        out.data().iter().map(|q| q.r).collect::<Vec<_>>(),
        [50, 120]
    );
    assert!(shrink(&pm, 4).is_none() && shrink(&pm, 0).is_none());
}

/// #1252: on a dark page every highlight colour is dimmed so the text drawn on it reads
/// (Automatic and explicit black text both draw white); a light page is the identity.
#[test]
fn dark_page_text_backgrounds_keep_text_readable() {
    use ew_doc::props::Highlight;
    let dark = PaintOptions {
        dark: true,
        ..Default::default()
    };
    let light = PaintOptions::default();
    let colours: Vec<Rgb> = Highlight::ALL.iter().filter_map(|h| h.rgb()).collect();
    assert_eq!(colours.len(), 16);
    for c in colours {
        let bg = dark.ink_bg(c);
        // Automatic text resolves to black or white (doc-layout's `text_color`).
        for (what, tc) in [("white", Rgb::WHITE), ("black", Rgb::BLACK)] {
            let fg = dark.ink_text(tc, Some(c));
            assert_eq!(fg, Rgb::WHITE, "{what} text on {c:?} draws white");
            let k = contrast(fg, bg);
            assert!(
                k >= 4.5,
                "{what} text on {c:?}: {fg:?} on {bg:?} has contrast {k:.2}"
            );
        }
        assert_eq!(light.ink_bg(c), c, "light page keeps {c:?}");
        assert_eq!(light.ink_text(c, Some(c)), c, "light page keeps text {c:?}");
    }
    // Yellow turns a dim olive (~#4a4a10), still yellow in hue.
    let Rgb(r, g, b) = dark.ink_bg(Rgb(255, 255, 0));
    assert!(
        r.abs_diff(0x4a) <= 8 && g.abs_diff(0x4a) <= 8 && b.abs_diff(0x10) <= 8,
        "yellow → {:?}",
        (r, g, b)
    );
    assert!(r == g && g > b);
    // Text off a highlight keeps the plain inversion.
    assert_eq!(dark.ink_text(Rgb::WHITE, None), dark.ink(Rgb::WHITE));
}

/// Explicit coloured text (pure blue, red, every highlight colour) on every
/// dimmed highlight still reaches 4.5:1 on a dark page.
#[test]
fn dark_page_coloured_text_on_highlights_reads() {
    use ew_doc::props::Highlight;
    let dark = PaintOptions {
        dark: true,
        ..Default::default()
    };
    let colours: Vec<Rgb> = Highlight::ALL.iter().filter_map(|h| h.rgb()).collect();
    let texts: Vec<Rgb> = [Rgb(0, 0, 255), Rgb(255, 0, 0)]
        .into_iter()
        .chain(colours.iter().copied())
        .collect();
    for &h in &colours {
        let bg = dark.ink_bg(h);
        for &tc in &texts {
            let fg = dark.ink_text(tc, Some(h));
            let k = contrast(fg, bg);
            assert!(
                k >= 4.5,
                "text {tc:?} on {h:?}: {fg:?} on {bg:?} has contrast {k:.2}"
            );
        }
    }
}

/// One EMF record: type, size, payload (a multiple of 4 bytes).
fn emf_rec(typ: u32, payload: &[u8]) -> Vec<u8> {
    let mut v = typ.to_le_bytes().to_vec();
    v.extend(((8 + payload.len()) as u32).to_le_bytes());
    v.extend(payload);
    v
}

fn le32(vals: &[i32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A 25 mm square EMF (device units 0.04 per 0.01 mm, so 100 device units) with a red rectangle over
/// its right half.
fn red_right_half_emf() -> Vec<u8> {
    let mut h = vec![0u8; 88];
    h[0..4].copy_from_slice(&1u32.to_le_bytes());
    h[4..8].copy_from_slice(&88u32.to_le_bytes());
    h[8..24].copy_from_slice(&le32(&[0, 0, 100, 100]));
    h[24..40].copy_from_slice(&le32(&[0, 0, 2500, 2500]));
    h[40..44].copy_from_slice(&0x464d_4520u32.to_le_bytes());
    h[72..88].copy_from_slice(&le32(&[1000, 1000, 250, 250]));
    let brush = emf_rec(39, &le32(&[1, 0, 0x0000_00ff, 0]));
    let select = emf_rec(37, &le32(&[1]));
    let rect = emf_rec(43, &le32(&[50, 0, 100, 100]));
    let eof = emf_rec(14, &[0; 12]);
    [h, brush, select, rect, eof].concat()
}

/// An EMF text run whose anchor sits inside the picture but whose font is billions of units
/// tall: each glyph's curves would span billions of device pixels, which the rasteriser
/// subdivides for ever. Glyphs that big (or off the raster) are left out; the page renders.
#[test]
fn metafile_text_with_a_huge_font_is_left_out() {
    let mut font = emf_rec(82, &le32(&[1, -2_000_000_000, 0, 0, 0, 400, 0, 0]));
    let mut name: Vec<u8> = "Arial"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    name.resize(64, 0);
    font.extend(name);
    font[4..8].copy_from_slice(&104u32.to_le_bytes());
    let mut text = emf_rec(
        84,
        &le32(&[0, 0, 100, 100, 1, 0, 0, 5, 40, 4, 76, 0, 0, 0, 0, 0, 0]),
    );
    text.extend("WOWS".encode_utf16().flat_map(|u| u.to_le_bytes()));
    text[4..8].copy_from_slice(&84u32.to_le_bytes());
    let mut emf = red_right_half_emf()[..88].to_vec();
    emf.extend(
        [
            font,
            emf_rec(37, &le32(&[1])),
            emf_rec(24, &le32(&[0])),
            text,
            emf_rec(14, &[0; 12]),
        ]
        .concat(),
    );
    let media: HashMap<String, Arc<Vec<u8>>> = HashMap::from([("emf".to_string(), Arc::new(emf))]);
    let rect = ew_geom::Rect::new(72.0, 72.0, 70.0, 70.0);
    let pic = Draw::Image {
        rect,
        media: "emf".into(),
        crop: [0.0; 4],
        alpha: 1.0,
        alt: String::new(),
        decorative: false,
    };
    let start = std::time::Instant::now();
    let img = render_list(
        &letter(vec![Layer::of(vec![pic])]),
        &media,
        1.0,
        &PaintOptions::default(),
    );
    // About 20 ms without the huge glyphs; drawing them ran past 4 minutes without finishing.
    assert!(
        start.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(img.width, 612);
    // Leaving them out is logged (once a run, so it may have been by another test already).
    assert!(
        OVERSIZED_GLYPHS_NOTED.load(std::sync::atomic::Ordering::Relaxed),
        "the left-out glyphs are logged"
    );
}

/// Glyphs left out for their size are logged the first time only: a page is drawn on every
/// repaint. A run with none left out logs nothing and doesn't use up the warning.
#[test]
fn oversized_glyphs_are_logged_once_a_run() {
    let noted = std::sync::atomic::AtomicBool::new(false);
    assert!(
        !note_oversized_glyphs(&noted, 0),
        "nothing left out, nothing logged"
    );
    assert!(!noted.load(std::sync::atomic::Ordering::Relaxed));
    assert!(
        note_oversized_glyphs(&noted, 4),
        "the first glyphs left out are logged"
    );
    assert!(!note_oversized_glyphs(&noted, 2), "later ones aren't");
}

#[test]
fn shapes_have_paths() {
    let r = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0);
    for k in [
        ShapeKind::Rectangle,
        ShapeKind::Ellipse,
        ShapeKind::FlowchartOr,
        ShapeKind::Star,
        ShapeKind::Heart,
        ShapeKind::Arrow,
        ShapeKind::ArrowLeft,
        ShapeKind::ArrowUp,
        ShapeKind::ArrowDown,
        ShapeKind::Line,
    ] {
        assert!(!shape_path(k, r, None).elements().is_empty());
    }
}

/// Dash lengths too small to cut the path make kurbo's dash iterator spin without moving along
/// it (and every piece is more stroke to build): such a pattern is drawn solid, as are negative
/// and non-finite ones. A normal dash pattern still dashes.
#[test]
fn hostile_dash_patterns_draw_solid_and_finish() {
    use ew_doc::graphic::PathSeg;
    let line = |dash: Vec<f32>| Draw::Path {
        segs: vec![PathSeg::Move(10.0, 20.0), PathSeg::Line(90.0, 20.0)],
        fill: None,
        stroke: Some(Rgb(0, 0, 0)),
        stroke_width: 2.0,
        dash,
        cap: Default::default(),
    };
    let start = std::time::Instant::now();
    for dash in [
        vec![1e-30, 1e-30],
        vec![1e-30],
        vec![-1.0, 2.0],
        vec![f32::NAN, 1.0],
        vec![f32::INFINITY, 1.0],
        vec![0.0, 0.0],
    ] {
        let img = render_items(
            &[line(dash.clone())],
            &NoMedia,
            ew_geom::Rect::new(0.0, 0.0, 100.0, 40.0),
            1.0,
            &PaintOptions::default(),
        );
        assert!(img.pixel(50, 20)[3] > 200, "{dash:?} draws solid");
    }
    // Milliseconds drawn solid; drawn as dashes they ran past 4 minutes without finishing.
    assert!(
        start.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
    let dashed = render_items(
        &[line(vec![10.0, 10.0])],
        &NoMedia,
        ew_geom::Rect::new(0.0, 0.0, 100.0, 40.0),
        1.0,
        &PaintOptions::default(),
    );
    assert!(
        dashed.pixel(15, 20)[3] > 200 && dashed.pixel(25, 20)[3] == 0,
        "a normal pattern dashes"
    );
    assert!(safe_dashes([3.0, 1.0], 1000.0).len() == 2);
    assert!(
        safe_dashes([1e-3, 1e-3], 1000.0).is_empty(),
        "a million pieces"
    );
    assert!(
        safe_dashes(std::iter::repeat_n(1.0, 200_000), 1.0).is_empty(),
        "too many entries"
    );
}

#[test]
fn flowchart_or_spokes() {
    let r = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0);
    let path = shape_path(ShapeKind::FlowchartOr, r, None);
    let elements = path.elements();
    for pair in [
        [
            kurbo::PathEl::MoveTo((0.0, 5.0).into()),
            kurbo::PathEl::LineTo((10.0, 5.0).into()),
        ],
        [
            kurbo::PathEl::MoveTo((5.0, 0.0).into()),
            kurbo::PathEl::LineTo((5.0, 10.0).into()),
        ],
    ] {
        assert!(
            elements.windows(2).any(|w| w == pair),
            "missing spoke {pair:?}"
        );
    }
}

/// A rounded rectangle's corner is its file's (`roundRect`'s `adj`), not always 16%.
#[test]
fn rounded_rectangle_corners_follow_their_radius() {
    use kurbo::Shape;
    let r = kurbo::Rect::new(0.0, 0.0, 200.0, 100.0);
    let inside = |corner, pt: (f64, f64)| {
        shape_path(ShapeKind::RoundedRectangle, r, corner).contains(pt.into())
    };
    // Two points inside the top-left corner: 1 pt and 4 pt in from both edges.
    let (tip, near) = ((1.0, 1.0), (4.0, 4.0));
    assert!(inside(Some(0), tip), "square corner");
    assert!(
        !inside(Some(3_565), tip) && inside(Some(3_565), near),
        "3.565 pt corner"
    );
    assert!(!inside(None, near), "16 pt corner by default");
    assert!(
        !inside(Some(u32::MAX), (14.0, 14.0)) && inside(Some(u32::MAX), (100.0, 1.0)),
        "round ends"
    );
}

/// #611: a line runs as DrawingML's `line` preset does, top-left to bottom-right (Word's
/// files flip it for the other diagonal), not bottom-left to top-right.
#[test]
fn a_line_runs_from_top_left_to_bottom_right() {
    let p = shape_path(
        ShapeKind::Line,
        kurbo::Rect::new(10.0, 20.0, 30.0, 60.0),
        None,
    );
    assert_eq!(
        p.elements(),
        &[
            kurbo::PathEl::MoveTo((10.0, 20.0).into()),
            kurbo::PathEl::LineTo((30.0, 60.0).into())
        ]
    );
}

/// `line` from (`x0`, `y0`) to (`x1`, `y1`) as an empty placeholder's outline draws it, black on an 80 by 40 point white surface,
/// painted at `scale` device px a point.
fn screen_dashed(x0: f32, y0: f32, x1: f32, y1: f32, scale: f32) -> Rendered {
    let line = Draw::Line {
        x0,
        y0,
        x1,
        y1,
        width: 1.0,
        color: Rgb(0, 0, 0),
        stroke: Stroke::ScreenDashed,
        alpha: 1.0,
        text_bg: None,
    };
    let list = DisplayList::new(80.0, 40.0, Some(Rgb::WHITE), vec![Layer::of(vec![line])]);
    render_list(&list, &NoMedia, scale, &PaintOptions::default())
}

/// Every inked pixel of a black-on-white raster: its x, its y and how much ink it has (255 is full).
fn inked(img: &Rendered) -> Vec<(usize, usize, u8)> {
    let w = img.width as usize;
    img.pixels
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, p)| p[0] < 255)
        .map(|(i, p)| (i % w, i / w, 255 - p[0]))
        .collect()
}

/// A screen-dashed line is 1 device px wide and dashed 3.25 px on and 3.25 off at every scale, as an editor's outline of an empty
/// frame is: the slide view's zoom thickens and stretches nothing. Off the pixel grid it keeps one sharp row of full ink, as a
/// selection frame does, rather than two lighter ones.
#[test]
fn a_screen_dashed_line_is_one_sharp_device_pixel_row_dashed_at_every_scale() {
    // 10.3 points down is 10.3 device px at scale 1 and 15.45 at 1.5: nearest the pixel edges 10 and 15, so rows 10 and 15.
    for (scale, row) in [(1.0, 10), (1.5, 15)] {
        let ink = inked(&screen_dashed(0.0, 10.3, 50.0, 10.3, scale));
        let column = |x: usize| {
            ink.iter()
                .filter(|p| p.0 == x)
                .map(|p| (p.1, p.2))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            column(1),
            vec![(row, 255)],
            "one device px of full ink at {scale}"
        );
        // The first dash covers px 0 to 3.25, its gap 3.25 to 6.5 and the next dash 6.5 to 9.75, in device px.
        assert!(column(5).is_empty(), "a gap at px 5 at {scale}");
        assert_eq!(
            column(8),
            vec![(row, 255)],
            "the second dash at px 8 at {scale}"
        );
    }
}

/// An outline's sides run clockwise, and each lies on the device pixels just inside the frame: the row or column on the right of
/// its direction of travel, beside the pixel edge nearest the frame's edge.
#[test]
fn a_frames_screen_dashed_sides_lie_on_the_device_pixels_just_inside_it() {
    // The frame 10.3 to 70.6 across and 5.3 to 30.7 down. At scale 1 its edges are nearest the pixel edges 5 (top), 71 (right),
    // 31 (bottom) and 10 (left); at 1.5 (7.95, 105.9, 46.05 and 15.45 device px) nearest 8, 106, 46 and 15.
    let (left, top, right, bottom) = (10.3, 5.3, 70.6, 30.7);
    let sides = [
        (left, top, right, top),
        (right, top, right, bottom),
        (right, bottom, left, bottom),
        (left, bottom, left, top),
    ];
    for (scale, inside) in [(1.0, [5, 70, 30, 10]), (1.5, [8, 105, 45, 15])] {
        for ((x0, y0, x1, y1), at) in sides.into_iter().zip(inside) {
            let ink = inked(&screen_dashed(x0, y0, x1, y1, scale));
            let across: Vec<usize> = ink
                .iter()
                .map(|p| if y0 == y1 { p.1 } else { p.0 })
                .collect();
            assert!(
                !across.is_empty() && across.iter().all(|&a| a == at),
                "the side from {x0}, {y0} at {scale} on {at} only: {:?}",
                across.iter().find(|&&a| a != at)
            );
            assert!(ink.iter().any(|p| p.2 == 255), "full ink at {scale}");
        }
    }
}

// ---- shapes through `shape::draws` ----

fn solid_layer(c: Rgb) -> ew_doc::shape::Layer {
    ew_doc::shape::Layer::of(ew_doc::fill::Fill::Solid {
        color: c.into(),
        transparency: 0.0,
    })
}

fn preset_geometry(name: &str) -> ew_doc::shape::Geometry {
    ew_doc::shape::Geometry::Preset(ew_doc::shape::Preset {
        name: ew_doc::shape::PresetName::new(name).expect("a preset name"),
        adjust: Vec::new(),
    })
}

fn shape_items(shape: &ew_doc::shape::Shape, rect: ew_geom::Rect) -> Vec<Draw> {
    let mut out = Vec::new();
    shape::draws(
        &shape::ShapeDraw {
            shape,
            rect,
            hide_ink: false,
        },
        &mut out,
    );
    out
}

/// How far apart two paths lie as figures: the furthest a point of either, flattened, lies from the other.
fn figures_apart(a: &BezPath, b: &BezPath) -> f64 {
    use kurbo::{ParamCurveNearest, PathEl};
    let points = |p: &BezPath| {
        let mut out = Vec::new();
        kurbo::flatten(p.iter(), 0.001, |el| match el {
            PathEl::MoveTo(q) | PathEl::LineTo(q) => out.push(q),
            _ => {}
        });
        out
    };
    let reach = |from: &BezPath, to: &BezPath| {
        points(from)
            .into_iter()
            .map(|p| {
                to.segments()
                    .map(|s| s.nearest(p, 1e-9).distance_sq)
                    .fold(f64::INFINITY, f64::min)
                    .sqrt()
            })
            .fold(0.0, f64::max)
    };
    reach(a, b).max(reach(b, a))
}

/// A line arrow and the network `lift` makes of it draw their head at the same tip, pointing the same way.
#[test]
fn a_lifted_line_arrow_draws_its_head_at_the_same_tip() {
    use ew_doc::shape::{Geometry, LineEnd, Shape, Stroke};
    let rect = ew_geom::Rect::new(10.0, 20.0, 300.0, 80.0);
    let line = Shape {
        geometry: preset_geometry("line"),
        stroke: Stroke {
            paints: vec![solid_layer(Rgb::BLACK)],
            width: 2.0,
            end: LineEnd::Arrow,
            ..Stroke::default()
        },
        ..Shape::default()
    };
    let lifted = Shape {
        geometry: Geometry::Network(std::sync::Arc::new(ew_shape::lift(&line, rect.w, rect.h))),
        ..line.clone()
    }
    .sanitized();
    // A head is a filled triangle with no outline, a path on the plain route and a vector item on the others.
    let head = |s: &Shape| -> Vec<kurbo::Point> {
        shape_items(s, rect)
            .into_iter()
            .filter_map(|d| match d {
                Draw::Path {
                    segs,
                    fill: Some(_),
                    stroke: None,
                    ..
                } => Some(seg_path(&segs)),
                Draw::Vector(v) if v.pen.is_none() && v.fill.is_some() => Some(v.path),
                _ => None,
            })
            .flat_map(|p| {
                p.elements()
                    .iter()
                    .filter_map(|el| el.end_point())
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let (drawn, lifted) = (head(&line), head(&lifted));
    assert_eq!(drawn.len(), 3, "one head: {drawn:?}");
    assert_eq!(
        drawn[0],
        kurbo::Point::new(310.0, 100.0),
        "its tip at the line's end"
    );
    assert!(
        drawn.len() == lifted.len()
            && drawn
                .iter()
                .zip(&lifted)
                .all(|(a, b)| a.distance(*b) < 1e-3),
        "{drawn:?} and {lifted:?}"
    );
}

/// A five-point star with a 0.1 pt corner radius is drawn from its outline and keeps the star's figure: its rounded points
/// lie about r / sin 17° - r, 0.24 pt, inside the sharp ones.
#[test]
fn a_star_with_a_tenth_of_a_point_corner_keeps_the_stars_figure() {
    use ew_doc::shape::{Corners, Shape};
    let rect = ew_geom::Rect::new(0.0, 0.0, 200.0, 200.0);
    let star = Shape {
        geometry: preset_geometry("star5"),
        fills: vec![solid_layer(Rgb::BLACK)],
        corners: Corners {
            radius: 0.1,
            ..Corners::default()
        },
        ..Shape::default()
    };
    let items = shape_items(&star, rect);
    let [Draw::Vector(v)] = items.as_slice() else {
        panic!("one filled outline: {items:?}");
    };
    let sharp = shape_path(ShapeKind::Star, kurbo_rect(&rect), None);
    let apart = figures_apart(&v.path, &sharp);
    assert!(apart <= 0.3, "{apart} pt from the star");
}

/// A filled rectangle whose 10 pt outline lies inside it throws its shadow from the rectangle itself, ungrown: the shadow
/// moved 20 pt right covers up to 20 pt past the rectangle's right side and no further.
#[test]
fn a_filled_rect_with_an_inside_stroke_keeps_its_shadow_ungrown() {
    use ew_doc::effects::{Shadow, ShapeEffects};
    use ew_doc::shape::{Geometry, Shape, Stroke, StrokePosition};
    let rect = ew_geom::Rect::new(20.0, 20.0, 100.0, 60.0);
    let shape = Shape {
        geometry: Geometry::Rect,
        fills: vec![solid_layer(Rgb(255, 0, 0))],
        stroke: Stroke {
            paints: vec![solid_layer(Rgb(0, 0, 255))],
            width: 10.0,
            position: StrokePosition::Inside,
            ..Stroke::default()
        },
        effects: ShapeEffects {
            shadow: Some(Shadow {
                color: Rgb::BLACK.into(),
                transparency: 0.0,
                blur: 0.0,
                distance: 20.0,
                angle: 0.0,
                rot_with_shape: false,
            }),
            ..ShapeEffects::default()
        },
        ..Shape::default()
    };
    let items = shape_items(&shape, rect);
    let img = render_items(
        &items,
        &NoMedia,
        ew_geom::Rect::new(0.0, 0.0, 200.0, 120.0),
        1.0,
        &PaintOptions::default(),
    );
    assert_eq!(
        img.pixel(135, 50),
        [0, 0, 0, 255],
        "the shadow past the rectangle"
    );
    assert_eq!(
        img.pixel(142, 50)[3],
        0,
        "nothing past the shadow: {items:?}"
    );
}

/// A 0.1 pt line is drawn as wide on the general route as on the plain one: a rectangle with one corner rounded by a
/// thousandth of a point, which no kind draws, and a plain rectangle ink the middle of their top side alike.
#[test]
fn a_tenth_of_a_point_line_draws_the_same_width_on_every_route() {
    use ew_doc::shape::{Corners, Geometry, Shape, Stroke};
    let rect = ew_geom::Rect::new(10.0, 10.0, 100.0, 60.0);
    let plain = Shape {
        geometry: Geometry::Rect,
        stroke: Stroke {
            paints: vec![solid_layer(Rgb::BLACK)],
            width: 0.1,
            ..Stroke::default()
        },
        ..Shape::default()
    };
    let general = Shape {
        corners: Corners {
            each: Some([0.0, 0.0, 0.0, 0.001]),
            ..Corners::default()
        },
        ..plain.clone()
    };
    let ink = |s: &Shape| {
        let items = shape_items(s, rect);
        let img = render_items(
            &items,
            &NoMedia,
            ew_geom::Rect::new(0.0, 0.0, 120.0, 80.0),
            4.0,
            &PaintOptions::default(),
        );
        (0..8)
            .map(|dy| img.pixel(240, 36 + dy)[3] as u32)
            .sum::<u32>()
    };
    let (a, b) = (ink(&plain), ink(&general));
    assert!(a > 0 && a.abs_diff(b) <= 8, "plain {a}, general {b}");
}

fn shadowed() -> ew_doc::effects::ShapeEffects {
    ew_doc::effects::ShapeEffects {
        shadow: Some(ew_doc::effects::Shadow::default()),
        ..Default::default()
    }
}

fn outlined(width: f64) -> ew_doc::shape::Stroke {
    ew_doc::shape::Stroke {
        paints: vec![solid_layer(Rgb::BLACK)],
        width,
        ..ew_doc::shape::Stroke::default()
    }
}

/// A shadowed hexagon, an arc with a tail end and an elbow connector with both heads each draw an effects-only group that
/// casts the shadow from a copy of their own items, heads included, and then those items.
#[test]
fn a_shadowed_outline_casts_its_shadow_from_a_copy_of_its_items_heads_included() {
    use ew_doc::shape::{LineEnd, Shape, Stroke};
    let rect = ew_geom::Rect::new(10.0, 10.0, 200.0, 100.0);
    let shape = |name: &str, filled: bool, start: LineEnd, end: LineEnd| Shape {
        geometry: preset_geometry(name),
        fills: if filled {
            vec![solid_layer(Rgb(0x44, 0x72, 0xc4))]
        } else {
            Vec::new()
        },
        stroke: Stroke {
            start,
            end,
            ..outlined(2.0)
        },
        effects: shadowed(),
        ..Shape::default()
    };
    for (s, heads) in [
        (shape("hexagon", true, LineEnd::None, LineEnd::None), 0),
        (shape("arc", false, LineEnd::None, LineEnd::Arrow), 1),
        (
            shape("bentConnector3", false, LineEnd::Arrow, LineEnd::Arrow),
            2,
        ),
    ] {
        let items = shape_items(&s, rect);
        let Some((Draw::Group(g), own)) = items.split_first() else {
            panic!("a group first: {items:?}");
        };
        assert!(
            g.effects_only && matches!(g.effects.as_slice(), [Effect::Shadow { .. }]),
            "an effects-only shadow: {g:?}"
        );
        assert_eq!(g.items, own, "the copy is the shape's own items");
        let drawn_heads = own
            .iter()
            .filter(
                |d| matches!(d, Draw::Vector(v) if v.pen.is_none() && v.path.elements().len() == 4),
            )
            .count();
        assert_eq!(drawn_heads, heads, "{items:?}");
    }
}

/// An ink stroke and an open chain that is not ink cast a shadow from their outline, and with no effect draw as a
/// [`Draw::Ink`] and a [`Draw::Path`] as before.
#[test]
fn a_shadowed_ink_stroke_and_open_chain_cast_their_shadow() {
    use ew_doc::connector::LineCap;
    use ew_doc::freeform::{FreePath, InkTool};
    use ew_doc::shape::{Geometry, InkMark, Lines, Shape, Stroke};
    let chain = |ink: bool, cap: LineCap| Shape {
        geometry: Geometry::Lines(std::sync::Arc::new(Lines {
            size: [100.0, 100.0],
            paths: vec![FreePath {
                pts: vec![[0.0, 0.0], [30.0, 100.0], [60.0, 0.0], [100.0, 100.0]],
                closed: false,
            }],
            ink: ink.then_some(InkMark {
                tool: InkTool::Pen,
                order: None,
            }),
        })),
        stroke: Stroke {
            cap,
            ..outlined(2.0)
        },
        ..Shape::default()
    };
    let rect = ew_geom::Rect::new(10.0, 10.0, 100.0, 100.0);
    for plain in [chain(true, LineCap::Round), chain(false, LineCap::Flat)] {
        let items = shape_items(&plain, rect);
        assert!(
            matches!(items.as_slice(), [Draw::Ink { .. }] | [Draw::Path { .. }]),
            "{items:?}"
        );
        let cast = Shape {
            effects: shadowed(),
            ..plain
        };
        let items = shape_items(&cast, rect);
        assert!(
            matches!(
                items.as_slice(),
                [Draw::Group(g), Draw::Vector(_)]
                    if g.effects_only && matches!(g.effects.as_slice(), [Effect::Shadow { .. }])
            ),
            "{items:?}"
        );
    }
}

/// A rounded rectangle and a right arrow drawn in a 200 by 100 pt rectangle, with a second fill added on top by `apply`,
/// leave the native kind and keep its figure at that rectangle (the corner and the head follow the shorter side), and an
/// effects-only group under them carries the shadow.
#[test]
fn a_stretched_round_rect_and_right_arrow_with_a_second_fill_keep_their_figure_and_shadow() {
    use ew_doc::shape::Shape;
    use ew_shape::{ShapeEdit, apply};
    let rect = ew_geom::Rect::new(10.0, 10.0, 200.0, 100.0);
    for (name, kind) in [
        ("roundRect", ShapeKind::RoundedRectangle),
        ("rightArrow", ShapeKind::Arrow),
    ] {
        let one = Shape {
            geometry: preset_geometry(name),
            fills: vec![solid_layer(Rgb(0x44, 0x72, 0xc4))],
            stroke: outlined(2.0),
            effects: shadowed(),
            ..Shape::default()
        };
        let second = ShapeEdit::Fill {
            at: 1,
            layer: Some(solid_layer(Rgb(0xff, 0xc0, 0x00))),
        };
        let two = apply(&one, rect.w, rect.h, &second)
            .expect("a fill goes on top")
            .shape;
        assert_eq!(two.fills.len(), 2, "{name}");
        let items = shape_items(&two, rect);
        let [Draw::Group(g), own @ ..] = items.as_slice() else {
            panic!("{name}: a group first: {items:?}");
        };
        assert!(
            g.effects_only && matches!(g.effects.as_slice(), [Effect::Shadow { .. }]),
            "{name}: an effects-only shadow: {g:?}"
        );
        let figure = own
            .iter()
            .find_map(|d| match d {
                Draw::Vector(v) if v.fill.is_some() => Some(&v.path),
                _ => None,
            })
            .expect("a fill");
        let apart = figures_apart(figure, &shape_path(kind, kurbo_rect(&rect), None));
        assert!(apart <= 0.1, "{name}: {apart} pt from the kind's figure");
    }
}

/// A filled rectangle whose one outline paint is hidden, lying outside its path, is a plain shape: nothing grows by an
/// outline that paints nothing.
#[test]
fn a_filled_rect_whose_outside_outline_paints_nothing_does_not_grow_by_it() {
    use ew_doc::shape::{Geometry, Layer, Shape, Stroke, StrokePosition};
    let shape = Shape {
        geometry: Geometry::Rect,
        fills: vec![solid_layer(Rgb(255, 0, 0))],
        stroke: Stroke {
            paints: vec![Layer {
                hidden: true,
                ..solid_layer(Rgb::BLACK)
            }],
            width: 10.0,
            position: StrokePosition::Outside,
            ..Stroke::default()
        },
        ..Shape::default()
    };
    let items = shape_items(&shape, ew_geom::Rect::new(20.0, 20.0, 100.0, 60.0));
    assert!(
        matches!(
            items.as_slice(),
            [Draw::Shape {
                stroke: None,
                outline_reach: None,
                ..
            }]
        ),
        "{items:?}"
    );
}

/// A filled, outlined hexagon with a soft edge fades its fill in one soft edge group, the radius held to half the shorter
/// side, and draws no outline, as a native kind with a soft edge draws none.
#[test]
fn a_soft_edged_hexagon_fades_its_fill_and_draws_no_outline() {
    use ew_doc::effects::ShapeEffects;
    use ew_doc::shape::Shape;
    let rect = ew_geom::Rect::new(10.0, 10.0, 200.0, 100.0);
    for (radius, held) in [(5.0, 5.0), (80.0, 50.0)] {
        let hexagon = Shape {
            geometry: preset_geometry("hexagon"),
            fills: vec![solid_layer(Rgb(0x44, 0x72, 0xc4))],
            stroke: outlined(2.0),
            effects: ShapeEffects {
                soft_edge: Some(radius),
                ..ShapeEffects::default()
            },
            ..Shape::default()
        };
        let items = shape_items(&hexagon, rect);
        let [Draw::Group(g)] = items.as_slice() else {
            panic!("one group: {items:?}");
        };
        assert_eq!(
            g.effects,
            vec![Effect::SoftEdge { radius: held }],
            "{radius}"
        );
        assert!(
            matches!(g.items.as_slice(), [Draw::Vector(v)] if v.fill.is_some() && v.pen.is_none()),
            "the fill alone: {:?}",
            g.items
        );
    }
}

// ---- the paints past linear and radial, an opacity per paint, and the picture modes ----

/// A paint of red (255, 0, 0) at 0 % and blue (0, 0, 255) at 100 %, running as `kind` says.
fn red_to_blue(kind: ew_doc::fill::GradientKind) -> ew_doc::shape::Layer {
    use ew_doc::fill::{Fill, Gradient, GradientFlip};
    use ew_doc::wordart::GradStop;
    let stop = |pos: f32, color: Rgb| GradStop {
        pos,
        color: color.into(),
        transparency: 0.0,
    };
    ew_doc::shape::Layer::of(Fill::Gradient(std::sync::Arc::new(Gradient {
        stops: vec![stop(0.0, Rgb(255, 0, 0)), stop(100.0, Rgb(0, 0, 255))],
        kind,
        tile: None,
        rot_with_shape: true,
        flip: GradientFlip::None,
    })))
}

/// A 100 by 100 rectangle at (0, 0) filled with `fill` over `under`, drawn over (0, 0, 100, 100) at scale 1.
fn drawn_square(fill: ew_doc::shape::Layer, under: Vec<Draw>) -> Rendered {
    use ew_doc::shape::{Geometry, Shape};
    let rect = ew_geom::Rect::new(0.0, 0.0, 100.0, 100.0);
    let shape = Shape {
        geometry: Geometry::Rect,
        fills: vec![fill],
        ..Shape::default()
    };
    let mut items = under;
    items.extend(shape_items(&shape, rect));
    render_items(&items, &NoMedia, rect, 1.0, &PaintOptions::default())
}

/// Pixel (`x`, `y`) of `img` is `want`, each channel within `within`, and opaque.
fn assert_rgb(img: &Rendered, (x, y): (u32, u32), want: [u8; 3], within: u8) {
    let got = img.pixel(x, y);
    assert!(
        got[3] == 255 && (0..3).all(|i| got[i].abs_diff(want[i]) <= within),
        "pixel ({x}, {y}) is {got:?}, not {want:?}"
    );
}

/// An angular gradient at 0° round the square's centre: the colour just below the ray to the right is the first stop's,
/// just above it the last stop's, a quarter of the turn on is straight down and three quarters straight up. So the sweep
/// runs clockwise on screen and wraps where it starts.
#[test]
fn an_angular_gradient_turns_clockwise_from_its_angle_and_wraps_there() {
    use ew_doc::fill::GradientKind;
    let img = drawn_square(
        red_to_blue(GradientKind::Angular {
            angle: 0.0,
            focus: [0.0; 4],
        }),
        Vec::new(),
    );
    for (at, want) in [
        ((75, 51), [253, 0, 2]),
        ((75, 48), [2, 0, 253]),
        ((50, 75), [192, 0, 63]),
        ((50, 25), [63, 0, 192]),
    ] {
        assert_rgb(&img, at, want, 3);
    }
}

/// A diamond's value is |x - cx| / hw + |y - cy| / hh: half way at a quarter of the side from the centre, the last stop at
/// the middle of the farthest edge, and with the centre moved 20 % right the half widths are the farther edges' distances.
#[test]
fn a_diamond_gradient_reaches_its_last_stop_at_the_farthest_edges() {
    use ew_doc::fill::GradientKind;
    let centred = drawn_square(
        red_to_blue(GradientKind::Diamond { focus: [0.0; 4] }),
        Vec::new(),
    );
    for (at, want) in [
        ((74, 49), [128, 0, 128]),
        ((49, 74), [128, 0, 128]),
        ((99, 49), [0, 0, 255]),
        ((49, 99), [0, 0, 255]),
    ] {
        assert_rgb(&centred, at, want, 3);
    }
    let moved = drawn_square(
        red_to_blue(GradientKind::Diamond {
            focus: [20.0, 0.0, 0.0, 0.0],
        }),
        Vec::new(),
    );
    assert_rgb(&moved, (29, 49), [123, 0, 132], 3);
    assert_rgb(&moved, (89, 49), [127, 0, 128], 3);
}

/// A red layer at opacity 0.5 over white lets half of the white through.
#[test]
fn a_layer_at_half_opacity_shows_half_of_what_lies_under_it() {
    let white = Draw::Fill {
        rect: ew_geom::Rect::new(0.0, 0.0, 100.0, 100.0),
        color: Rgb::WHITE,
        alpha: 1.0,
        text_bg: false,
    };
    let half = ew_doc::shape::Layer {
        opacity: 0.5,
        ..solid_layer(Rgb(255, 0, 0))
    };
    assert_rgb(
        &drawn_square(half, vec![white]),
        (50, 50),
        [255, 128, 128],
        2,
    );
}

/// The boxes of the pictures `items` paint with, groups opened, each with the clip of the group it lies in.
fn picture_boxes(
    items: &[Draw],
    clip: Option<kurbo::Rect>,
) -> Vec<([f32; 4], Option<kurbo::Rect>)> {
    let mut out = Vec::new();
    for d in items {
        match d {
            Draw::Shape {
                fill: Some(Paint::Image { rect, .. }),
                ..
            } => out.push((*rect, clip)),
            Draw::Vector(v) => {
                if let Some(Paint::Image { rect, .. }) = &v.fill {
                    out.push((*rect, clip));
                }
            }
            Draw::Group(g) => {
                let inner = g.clip.as_ref().map(|(p, _)| p.bounding_box()).or(clip);
                out.extend(picture_boxes(&g.items, inner));
            }
            _ => {}
        }
    }
    out
}

/// A 1:1 picture of own size 50 by 50 in a 200 by 100 frame. Filled, it covers the frame at its ratio and is cut top and
/// bottom; fitted, it lies in the frame's middle at its ratio in a group clipped to its own box.
#[test]
fn a_filled_and_a_fitted_picture_keep_the_pictures_ratio() {
    use ew_doc::fill::{Fill, Fit, PictureFill};
    use ew_doc::shape::{Geometry, Layer, Shape};
    let rect = ew_geom::Rect::new(0.0, 0.0, 200.0, 100.0);
    let drawn = |fit: Fit| {
        let shape = Shape {
            geometry: Geometry::Rect,
            fills: vec![Layer::of(Fill::Picture(std::sync::Arc::new(PictureFill {
                media: "m".into(),
                size: [50.0, 50.0],
                fit,
                ..PictureFill::default()
            })))],
            ..Shape::default()
        };
        let items = shape_items(&shape, rect);
        (picture_boxes(&items, None), items)
    };
    let (filled, items) = drawn(Fit::Fill);
    assert_eq!(filled, [([0.0, -50.0, 200.0, 200.0], None)], "{items:?}");
    let (fitted, items) = drawn(Fit::Fit);
    assert_eq!(
        fitted,
        [(
            [50.0, 0.0, 100.0, 100.0],
            Some(kurbo::Rect::new(50.0, 0.0, 150.0, 100.0))
        )],
        "{items:?}"
    );
}

/// An adjusted picture is drawn in a group whose one effect is its adjustments, at the layer's own alpha; the same picture
/// without them is the bare path it was.
#[test]
fn an_adjusted_picture_fill_draws_in_a_group_with_its_adjustments_and_a_plain_one_as_before() {
    use ew_doc::adjust::{Live, PaintAdjust};
    use ew_doc::fill::{Fill, Fit, PictureFill};
    use ew_doc::shape::{Geometry, Layer, Shape};
    let drawn = |adjust: PaintAdjust, opacity: f32| {
        let shape = Shape {
            geometry: Geometry::Rect,
            fills: vec![Layer {
                opacity,
                ..Layer::of(Fill::Picture(std::sync::Arc::new(PictureFill {
                    media: "m".into(),
                    size: [50.0, 50.0],
                    fit: Fit::Fill,
                    adjust,
                    ..PictureFill::default()
                })))
            }],
            ..Shape::default()
        };
        shape_items(&shape, ew_geom::Rect::new(0.0, 0.0, 200.0, 100.0))
    };
    let adjust = PaintAdjust {
        exposure: 0.5,
        ..PaintAdjust::default()
    };
    let plain = drawn(PaintAdjust::default(), 1.0);
    let [Draw::Shape { .. } | Draw::Vector(_)] = plain.as_slice() else {
        panic!("one bare item: {plain:?}");
    };
    for opacity in [1.0, 0.5] {
        let items = drawn(adjust, opacity);
        let [Draw::Group(g)] = items.as_slice() else {
            panic!("one group: {items:?}");
        };
        assert_eq!(
            g.effects,
            [Effect::Adjust(Live {
                paint: adjust,
                ..Live::default()
            })]
        );
        assert_eq!(g.opacity, opacity);
        assert!(g.clip.is_none(), "{items:?}");
        assert_eq!(
            picture_boxes(&g.items, None),
            picture_boxes(&plain, None),
            "the picture lies where the plain one does"
        );
    }
}

/// A picture fill 40 % see-through on a layer at opacity 0.5 is drawn in one group at 0.6 times 0.5.
#[test]
fn a_see_through_picture_on_a_half_layer_draws_at_their_product() {
    use ew_doc::fill::{Fill, PictureFill};
    use ew_doc::shape::{Geometry, Layer, Shape};
    let shape = Shape {
        geometry: Geometry::Rect,
        fills: vec![Layer {
            opacity: 0.5,
            ..Layer::of(Fill::Picture(std::sync::Arc::new(PictureFill {
                media: "m".into(),
                transparency: 40.0,
                ..PictureFill::default()
            })))
        }],
        ..Shape::default()
    };
    let items = shape_items(&shape, ew_geom::Rect::new(0.0, 0.0, 100.0, 100.0));
    let [Draw::Group(g)] = items.as_slice() else {
        panic!("one group: {items:?}");
    };
    assert!((g.opacity - 0.3).abs() < 1e-6, "{}", g.opacity);
    assert_eq!(picture_boxes(&g.items, None).len(), 1, "{items:?}");
}
