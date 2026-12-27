//! What a board composes with, on hand-made lists: a group's isolation, the shared group, the effects picture's size
//! rule and budget, a shadow's spread and knock-out, the effects builder's order, tiles past 16,000 px, and a group's
//! mask with its bounds, its edge and `silhouette`. Expected
//! colours come from the source-over and multiply formulas, never from a run of this code; a pixel may be 1 off them a
//! channel, as the painter rounds.

use super::*;

const RED: Rgb = Rgb(255, 0, 0);
const BLUE: Rgb = Rgb(0, 0, 255);
const GREY: Rgb = Rgb(128, 128, 128);

fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    kurbo::Rect::new(x0, y0, x1, y1).to_path(0.1)
}

fn fill(x0: f64, y0: f64, x1: f64, y1: f64, c: Rgb) -> Draw {
    Draw::Vector(Box::new(VectorPath {
        path: rect_path(x0, y0, x1, y1),
        rule: FillRule::NonZero,
        fill: Some(Paint::solid(c)),
        pen: None,
    }))
}

fn group(g: Group) -> Draw {
    Draw::Group(g.into())
}

fn shadow(dx: f32, dy: f32, color: Rgb) -> Effect {
    spread_shadow(dx, dy, color, 0.0, false)
}

fn spread_shadow(dx: f32, dy: f32, color: Rgb, spread: f32, knock_out: bool) -> Effect {
    Effect::Shadow {
        dx,
        dy,
        blur: 0.0,
        color,
        alpha: 1.0,
        spread,
        knock_out,
    }
}

/// `items` on a transparent `w` × `h` point surface, painted whole at one pixel a point.
fn paint(w: f32, h: f32, items: Vec<Draw>) -> Rendered {
    let list = DisplayList::new(w, h, None, vec![Layer::of(items)]);
    render_list(&list, &NoMedia, 1.0, &PaintOptions::default())
}

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

#[track_caller]
fn assert_px(img: &Rendered, x: u32, y: u32, want: [u8; 4], what: &str) {
    let got = img.pixel(x, y);
    assert!(
        near(got, want),
        "{what} at ({x}, {y}): {got:?}, want {want:?}"
    );
}

/// A multiply grey square over a red backdrop: inside a `Through` group it darkens the red, inside an `Isolated` one it
/// mixes with the group's own empty start and shows grey. A `Through` group's clip lets it reach the red inside the
/// clip only; the same clip on an `Auto` group is a layer, so the square shows grey there.
#[test]
fn through_and_isolated_groups_give_their_pictures() {
    let backdrop = || fill(0.0, 0.0, 100.0, 100.0, RED);
    let multiply = || {
        group(Group {
            blend: Blend::Multiply,
            ..Group::of(vec![fill(20.0, 20.0, 80.0, 80.0, GREY)])
        })
    };
    let holding = |isolation: Isolation, clip: Option<BezPath>| {
        paint(
            100.0,
            100.0,
            vec![
                backdrop(),
                group(Group {
                    isolation,
                    clip: clip.map(|c| (c, FillRule::NonZero)),
                    ..Group::of(vec![multiply()])
                }),
            ],
        )
    };
    // Multiply of grey over red: (255 x 128 / 255, 0, 0).
    let darkened = [128, 0, 0, 255];
    let grey = [128, 128, 128, 255];
    let through = holding(Isolation::Through, None);
    assert_px(&through, 50, 50, darkened, "through: the red darkened");
    let isolated = holding(Isolation::Isolated, None);
    assert_px(&isolated, 50, 50, grey, "isolated: the square over nothing");
    let clip = || Some(rect_path(20.0, 20.0, 50.0, 80.0));
    let clipped = holding(Isolation::Through, clip());
    assert_px(&clipped, 35, 50, darkened, "through, inside the clip");
    assert_px(
        &clipped,
        65,
        50,
        [255, 0, 0, 255],
        "through, outside the clip",
    );
    let layered = holding(Isolation::Auto, clip());
    assert_px(&layered, 35, 50, grey, "auto: a clip is a layer");
    // A Through group that fades is one picture, as an Isolated one is.
    let faded = Group {
        isolation: Isolation::Through,
        opacity: 0.5,
        ..Group::of(vec![])
    };
    assert_eq!(faded.drawn_isolation(), Isolation::Isolated);
}

/// A group whose shadow picture would be past 4,096 px a side is drawn smaller and stretched: its shadow reaches the
/// far end of a 6,000 pt strip at one pixel a point.
#[test]
fn an_effects_picture_past_4096_px_is_drawn_whole() {
    let strip = group(Group {
        effects: vec![shadow(0.0, 40.0, BLUE)],
        ..Group::of(vec![fill(0.0, 0.0, 6000.0, 100.0, RED)])
    });
    let img = paint(6100.0, 200.0, vec![strip]);
    for x in [100, 4200, 5950] {
        assert_px(&img, x, 120, [0, 0, 255, 255], "the shadow under the strip");
    }
    assert_px(&img, 5950, 50, [255, 0, 0, 255], "the strip itself");
    assert!(
        effects::held() <= 64 << 20,
        "within the budget: {}",
        effects::held()
    );
}

/// One raster's effects pictures hold 64 MB together. On a 4,200 pt square at one pixel a point the first group's
/// picture is about 2,000 by 4,100 px and takes half the budget; the second's would be about 4,100 px a side, so it is
/// drawn smaller in what is left and still shows its shadow; the third's would be as large, and with under a sixteenth
/// of its scale left it draws without its shadow. Alone, the third has its shadow.
#[test]
fn a_rasters_effects_pictures_stay_within_the_budget() {
    let marked = |i: u32, right: f64| {
        let x = 1000.0 + 300.0 * f64::from(i);
        group(Group {
            effects: vec![shadow(0.0, 20.0, BLUE)],
            ..Group::of(vec![
                fill(0.0, 0.0, 10.0, 10.0, RED),
                fill(right - 10.0, 4090.0, right, 4100.0, RED),
                fill(x, 2000.0, x + 10.0, 2010.0, RED),
            ])
        })
    };
    let marker = |i: u32| (1005 + 300 * i, 2025);
    let three = paint(
        4200.0,
        4200.0,
        vec![marked(0, 2000.0), marked(1, 4100.0), marked(2, 4100.0)],
    );
    assert!(
        effects::held() <= 64 << 20,
        "within the budget: {}",
        effects::held()
    );
    let (x, y) = marker(0);
    assert_px(&three, x, y, [0, 0, 255, 255], "the first group's shadow");
    let (x, y) = marker(1);
    let p = three.pixel(x, y);
    assert!(
        p[3] > 200 && p[2] > 200,
        "the second's, drawn smaller: {p:?}"
    );
    let (x, y) = marker(2);
    assert_eq!(three.pixel(x, y)[3], 0, "the third group draws no shadow");
    assert_px(&three, x, 2005, [255, 0, 0, 255], "but draws itself");
    let alone = paint(4200.0, 4200.0, vec![marked(2, 4100.0)]);
    assert_px(&alone, x, y, [0, 0, 255, 255], "alone, its shadow shows");
}

/// A spread of 4 grows a shadow's silhouette 4 pt each way, and moves an inner shadow's edge 4 pt in; both reach 4 pt
/// further.
#[test]
fn a_spread_grows_the_silhouette() {
    let spread = spread_shadow(0.0, 0.0, Rgb::BLACK, 4.0, false);
    let only = |e: Effect| {
        paint(
            100.0,
            100.0,
            vec![group(Group {
                effects: vec![e],
                effects_only: true,
                ..Group::of(vec![fill(30.0, 30.0, 50.0, 50.0, RED)])
            })],
        )
    };
    let img = only(spread);
    for x in [26, 53] {
        assert_px(&img, x, 40, [0, 0, 0, 255], "inside the grown silhouette");
    }
    for x in [25, 54] {
        assert_eq!(img.pixel(x, 40)[3], 0, "past it at {x}");
    }
    let plain = shadow(0.0, 0.0, Rgb::BLACK);
    assert_eq!(
        effects::reach(&[spread], 20.0) - effects::reach(&[plain], 20.0),
        4.0
    );
    let inner = |spread: f32| Effect::InnerShadow {
        dx: 0.0,
        dy: 0.0,
        blur: 0.0,
        color: BLUE,
        alpha: 1.0,
        spread,
    };
    let img = paint(
        100.0,
        100.0,
        vec![group(Group {
            effects: vec![inner(4.0)],
            ..Group::of(vec![fill(20.0, 20.0, 80.0, 80.0, RED)])
        })],
    );
    assert_px(&img, 23, 50, [0, 0, 255, 255], "the inner shadow 4 pt in");
    assert_px(&img, 24, 50, [255, 0, 0, 255], "the picture past it");
    assert_eq!(
        effects::reach(&[inner(4.0)], 20.0) - effects::reach(&[inner(0.0)], 20.0),
        4.0
    );
}

/// Today's shadows draw under the whole silhouette, which is the knock-out flag off: a half-transparent red square
/// shows its black shadow, cast at the square's own half alpha, through it. With the flag on, an effects-only shadow is
/// cut out where the silhouette is.
#[test]
fn a_shadow_shows_behind_its_silhouette_unless_knocked_out() {
    let translucent = paint(
        100.0,
        100.0,
        vec![group(Group {
            effects: vec![shadow(0.0, 0.0, Rgb::BLACK)],
            ..Group::of(vec![Draw::Vector(Box::new(VectorPath {
                path: rect_path(30.0, 30.0, 50.0, 50.0),
                rule: FillRule::NonZero,
                fill: Some(Paint::Solid(RED, 0.5)),
                pen: None,
            }))])
        })],
    );
    // Red at 0.5 over black at 0.5: alpha 0.5 + 0.5 x 0.5 = 0.75, red 255 x 0.5 / 0.75 = 170.
    assert_px(&translucent, 40, 40, [170, 0, 0, 191], "the shadow behind");
    let cast = |knock_out: bool| {
        paint(
            100.0,
            100.0,
            vec![group(Group {
                effects: vec![spread_shadow(10.0, 0.0, Rgb::BLACK, 0.0, knock_out)],
                effects_only: true,
                ..Group::of(vec![fill(30.0, 30.0, 50.0, 50.0, RED)])
            })],
        )
    };
    let (shown, cut) = (cast(false), cast(true));
    assert_px(&shown, 45, 40, [0, 0, 0, 255], "shown under the silhouette");
    assert_eq!(cut.pixel(45, 40)[3], 0, "cut out under the silhouette");
    assert_px(&cut, 55, 40, [0, 0, 0, 255], "and kept past it");
}

/// The builder emits a multiply drop shadow and a multiply child with no layer round them, so over a light grey
/// backdrop both darken it: the yellow shadow alone, the blue child alone, and black where the two meet.
#[test]
fn the_builders_shadow_and_content_reach_the_backdrop() {
    let child = group(Group {
        blend: Blend::Multiply,
        ..Group::of(vec![fill(20.0, 20.0, 60.0, 60.0, BLUE)])
    });
    let yellow = shadow(20.0, 20.0, Rgb(255, 255, 0));
    let draws = layer_draws(
        vec![child.clone()],
        Vec::new(),
        vec![fill(20.0, 20.0, 60.0, 60.0, BLUE)],
        &[(yellow, Blend::Multiply)],
    );
    assert_eq!(draws.len(), 2, "the shadow, then the content");
    assert_eq!(draws[1], child, "the content as it was given");
    let mut items = vec![fill(0.0, 0.0, 100.0, 100.0, Rgb(200, 200, 200))];
    items.extend(draws);
    let img = paint(100.0, 100.0, items);
    assert_px(&img, 70, 70, [200, 200, 0, 255], "the shadow alone");
    assert_px(&img, 30, 30, [0, 0, 200, 255], "the child alone");
    assert_px(&img, 50, 50, [0, 0, 0, 255], "both");
    assert_px(&img, 10, 10, [200, 200, 200, 255], "the backdrop");
}

/// A clipping frame with a white fill and a 2 pt black stroke holds a green child that covers it, and casts a red inner
/// shadow down and right: the inner shadow lies over the child and the stroke over both.
#[test]
fn the_builder_puts_a_clipping_frames_stroke_over_its_children() {
    let frame = || rect_path(20.0, 20.0, 80.0, 80.0);
    let content = group(Group {
        clip: Some((frame(), FillRule::NonZero)),
        isolation: Isolation::Through,
        ..Group::of(vec![
            fill(20.0, 20.0, 80.0, 80.0, Rgb::WHITE),
            fill(10.0, 10.0, 90.0, 90.0, Rgb(0, 128, 0)),
        ])
    });
    let stroke = Draw::Vector(Box::new(VectorPath {
        path: frame(),
        rule: FillRule::NonZero,
        fill: None,
        pen: Some(Pen::solid(Rgb::BLACK, 2.0)),
    }));
    let inner = Effect::InnerShadow {
        dx: 4.0,
        dy: 4.0,
        blur: 0.0,
        color: RED,
        alpha: 1.0,
        spread: 0.0,
    };
    let draws = layer_draws(
        vec![content],
        vec![stroke],
        vec![fill(20.0, 20.0, 80.0, 80.0, Rgb::WHITE)],
        &[(inner, Blend::Normal)],
    );
    let img = paint(100.0, 100.0, draws);
    assert_px(&img, 50, 50, [0, 128, 0, 255], "the child");
    assert_px(
        &img,
        77,
        50,
        [255, 0, 0, 255],
        "the inner shadow over the child",
    );
    for (x, y) in [(20, 50), (79, 50), (50, 20)] {
        assert_px(&img, x, y, [0, 0, 0, 255], "the stroke over them");
    }
    assert_eq!(img.pixel(15, 50)[3], 0, "the child is cut to the frame");
}

/// Two lists that share 5,000 groups are equal and differ nowhere, though each group holds a NaN that makes it unequal
/// to itself by value: so every one of the 5,000 was settled by its pointer, with no descent. Copies of the same groups
/// in their own allocations are compared by value, and the NaN makes them differ.
#[test]
fn lists_that_share_groups_compare_them_by_pointer() {
    let shared: Vec<Draw> = (0..5000)
        .map(|i| {
            let x = f64::from(i % 100);
            group(Group {
                opacity: f32::NAN,
                ..Group::of(vec![fill(x, 0.0, x + 1.0, 1.0, RED)])
            })
        })
        .collect();
    let list = |items: Vec<Draw>| DisplayList::new(100.0, 100.0, None, vec![Layer::of(items)]);
    let (a, b) = (list(shared.clone()), list(shared.clone()));
    assert!(a == b, "the shared groups are equal");
    assert!(a.damage(&b).is_empty(), "and nothing is damaged");
    let copies: Vec<Draw> = shared
        .iter()
        .map(|d| match d {
            Draw::Group(g) => Draw::Group(SharedGroup::new(Group::clone(g))),
            other => other.clone(),
        })
        .collect();
    let c = list(copies);
    assert!(a != c, "copies are compared by value");
    assert!(!a.damage(&c).is_empty());
    let plain = group(Group::of(vec![fill(0.0, 0.0, 1.0, 1.0, RED)]));
    let copy = match &plain {
        Draw::Group(g) => Draw::Group(SharedGroup::new(Group::clone(g))),
        _ => unreachable!(),
    };
    assert_eq!(plain, copy, "equal copies are equal by value");
}

/// A 3,000 pt surface at 800 % on a 1.5 dpr screen (16 px a point) has tiles out to its right edge: its 94th column,
/// 384 px wide, holds the rectangle's right outline 2,995 to 2,997 pt in, at 304 to 336 px into the tile.
#[test]
fn a_surface_past_16000_px_has_tiles_to_its_right_edge() {
    let outline = Draw::Vector(Box::new(VectorPath {
        path: rect_path(4.0, 4.0, 2996.0, 96.0),
        rule: FillRule::NonZero,
        fill: None,
        pen: Some(Pen::solid(Rgb::BLACK, 2.0)),
    }));
    let list = DisplayList::new(3000.0, 100.0, None, vec![Layer::of(vec![outline])]);
    assert_eq!(list.tiled(16.0), (48_000, 1_600));
    assert_eq!(
        list.pixels(16.0),
        (MAX_SIDE, 1_600),
        "a whole raster keeps its limit"
    );
    let tile = Tile {
        scale: 16.0,
        col: 93,
        row: 1,
    };
    let opts = PaintOptions::default();
    let frame = tile_frame(&list, tile, &opts).expect("the last column is a tile");
    assert_eq!((frame.w, frame.h), (384, 512));
    let mut buf = Vec::new();
    assert_eq!(
        paint_tile(&list, &NoMedia, tile, &opts, &mut buf),
        Some((384, 512))
    );
    let at = |x: usize, y: usize| {
        let i = (y * 384 + x) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };
    assert_eq!(at(320, 100), [0, 0, 0, 255], "the outline");
    assert_eq!(at(300, 100)[3], 0, "inside it");
    assert_eq!(at(340, 100)[3], 0, "outside it");
    let past = Tile { col: 94, ..tile };
    assert!(
        tile_frame(&list, past, &opts).is_none(),
        "no tile past the edge"
    );
}

fn masked(items: Vec<Draw>, mask: Group) -> Draw {
    group(Group {
        mask: Some(mask.into()),
        ..Group::of(items)
    })
}

/// A mask of two squares at the surface's two ends: the middle tile lies inside the mask's bounds and outside its ink,
/// so it holds none of the content; the first tile shows the content inside the first square.
#[test]
fn a_tile_the_masks_ink_misses_holds_no_content() {
    let mask = Group::of(vec![
        fill(0.0, 0.0, 20.0, 100.0, Rgb::BLACK),
        fill(1516.0, 0.0, 1536.0, 100.0, Rgb::BLACK),
    ]);
    let list = DisplayList::new(
        1536.0,
        100.0,
        None,
        vec![Layer::of(vec![masked(
            vec![fill(0.0, 0.0, 1536.0, 100.0, BLUE)],
            mask,
        )])],
    );
    let opts = PaintOptions::default();
    let tile = |col| Tile {
        scale: 1.0,
        col,
        row: 0,
    };
    let mut buf = Vec::new();
    let (w, _) = paint_tile(&list, &NoMedia, tile(0), &opts, &mut buf).expect("the first tile");
    let i = (50 * w as usize + 10) * 4;
    assert_eq!(&buf[i..i + 4], [0, 0, 255, 255], "the content in the mask");
    if paint_tile(&list, &NoMedia, tile(1), &opts, &mut buf).is_some() {
        assert!(
            buf.chunks(4).all(|p| p[3] == 0),
            "the middle tile holds no content"
        );
    }
}

/// An opaque mask whose right edge stands at x 10.5 keeps half of pixel 10 and nothing of pixel 11, where the cut's
/// rectangle has its own edge.
#[test]
fn a_masks_half_pixel_edge_keeps_half_the_content_and_no_line_past_it() {
    let img = paint(
        100.0,
        100.0,
        vec![masked(
            vec![fill(0.0, 0.0, 100.0, 100.0, BLUE)],
            Group::of(vec![fill(2.0, 0.0, 10.5, 100.0, Rgb::BLACK)]),
        )],
    );
    assert_px(&img, 5, 50, [0, 0, 255, 255], "inside the mask");
    let edge = img.pixel(10, 50)[3];
    assert!(edge.abs_diff(128) <= 1, "the edge pixel at half: {edge}");
    assert_eq!(img.pixel(11, 50)[3], 0, "nothing past the edge");
}

/// A white luminance mask 3,000 pt wide at 12 px a point (800 % at 1.5 dpr) spans 71 tiles of 512 px: each shows the
/// content inside the mask, and the effects pictures of each tile's raster stay within 64 MB.
#[test]
fn a_wide_luminance_mask_draws_in_every_tile_within_the_budget() {
    let mask = Group {
        effects: vec![Effect::Luma],
        ..Group::of(vec![fill(0.0, 0.0, 3000.0, 40.0, Rgb::WHITE)])
    };
    let list = DisplayList::new(
        3000.0,
        40.0,
        None,
        vec![Layer::of(vec![masked(
            vec![fill(0.0, 0.0, 3000.0, 40.0, BLUE)],
            mask,
        )])],
    );
    let opts = PaintOptions::default();
    let mut buf = Vec::new();
    let mut tiles = 0;
    for col in 0.. {
        let tile = Tile {
            scale: 12.0,
            col,
            row: 0,
        };
        if tile_frame(&list, tile, &opts).is_none() {
            break;
        }
        let (w, h) =
            paint_tile(&list, &NoMedia, tile, &opts, &mut buf).expect("a tile the mask meets");
        let i = ((h / 2 * w + w / 2) * 4) as usize;
        let got = [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]];
        assert!(near(got, [0, 0, 255, 255]), "tile {col}: {got:?}");
        assert!(
            effects::held() <= 64 << 20,
            "tile {col} within the budget: {}",
            effects::held()
        );
        tiles += 1;
    }
    assert_eq!(tiles, 71, "36,000 px in tiles of 512");
}

/// Whether every colour and paint `d` can hold is opaque black.
fn opaque_black(d: &Draw) -> bool {
    use ew_doc::wordart::TextFill;
    let black = Paint::solid(Rgb::BLACK);
    let paint = |p: &Option<Paint>| p.as_ref().is_none_or(|p| *p == black);
    let stroke = |s: &Option<Rgb>| s.is_none_or(|c| c == Rgb::BLACK);
    match d {
        Draw::Glyphs { color, alpha, .. }
        | Draw::Fill { color, alpha, .. }
        | Draw::Line { color, alpha, .. }
        | Draw::Ink { color, alpha, .. } => *color == Rgb::BLACK && *alpha == 1.0,
        Draw::Image { .. } => false,
        Draw::Shape {
            fill, stroke: s, ..
        }
        | Draw::Path {
            fill, stroke: s, ..
        } => paint(fill) && stroke(s),
        Draw::Vector(v) => paint(&v.fill) && v.pen.as_ref().is_none_or(|p| p.paint == black),
        Draw::Mark { color, .. } => *color == Some(Rgb::BLACK),
        Draw::MarkText { .. } => true,
        Draw::Art {
            fx, color, alpha, ..
        } => {
            let fill_black = match &fx.fill {
                Some(TextFill::Solid {
                    color,
                    transparency,
                }) => *color == ew_doc::Color::Rgb(Rgb::BLACK) && *transparency == 0.0,
                Some(TextFill::Gradient { .. }) => false,
                Some(TextFill::None) | None => true,
            };
            let outline_black = fx.outline.as_ref().is_none_or(|o| {
                o.color.is_none_or(|c| c == Rgb::BLACK.into()) && o.transparency == 0.0
            });
            *color == Rgb::BLACK && *alpha == 1.0 && fill_black && outline_black
        }
        Draw::Figure { draws: items, .. }
        | Draw::Turned { items, .. }
        | Draw::Rotated { items, .. }
        | Draw::Clip { items, .. } => items.iter().all(opaque_black),
        Draw::Group(g) => g.items.iter().all(opaque_black),
    }
}

/// One draw of each of the sixteen variants, each painted in red, a gradient or a pattern, most under full opacity:
/// `silhouette` leaves no paint that is not opaque black, keeps each one's bounds, turns a picture into its box, and
/// keeps a group's opacity and mask.
#[test]
fn silhouette_makes_every_paint_opaque_black_and_keeps_the_bounds() {
    use ew_doc::graphic::PathSeg;
    use ew_doc::props::TextDirection;
    use ew_doc::wordart::{TextEffects, TextFill, TextOutline};
    let r = ew_geom::Rect::new(10.0, 10.0, 40.0, 30.0);
    let face = ew_fonts::word::resolve("Source Sans 3", false, false).face;
    let gid = face.glyph_for('H');
    let gradient = Paint::Linear {
        p0: (0.0, 0.0),
        p1: (10.0, 0.0),
        stops: vec![(0.0, RED, 0.5), (1.0, BLUE, 1.0)],
    };
    let red_box = fill(10.0, 10.0, 20.0, 20.0, RED);
    let mask: SharedGroup = Group::of(vec![red_box.clone()]).into();
    let every = vec![
        Draw::Glyphs {
            face,
            size: 10.0,
            glyphs: vec![(gid, 10.0, 50.0)],
            color: RED,
            alpha: 0.5,
            synth_bold: false,
            synth_italic: false,
            text: "H".into(),
            link: None,
            ranges: Vec::new(),
            text_bg: None,
            x_scale: 1.0,
        },
        Draw::Fill {
            rect: r,
            color: RED,
            alpha: 0.5,
            text_bg: true,
        },
        Draw::Line {
            x0: 0.0,
            y0: 0.0,
            x1: 50.0,
            y1: 0.0,
            width: 2.0,
            color: RED,
            stroke: Stroke::Dashed,
            alpha: 0.5,
            text_bg: None,
        },
        Draw::Image {
            rect: r,
            media: "picture".into(),
            crop: [0.0; 4],
            alpha: 0.5,
            alt: String::new(),
            decorative: false,
        },
        Draw::Shape {
            rect: r,
            kind: ShapeKind::Ellipse,
            fill: Some(gradient.clone()),
            stroke: Some(RED),
            stroke_width: 2.0,
            dash: Vec::new(),
            cap: Default::default(),
            effects: Default::default(),
            corner: None,
            join: Join::Round,
            miter: 4.0,
            outline_reach: None,
        },
        Draw::Ink {
            pts: vec![(0.0, 0.0), (20.0, 20.0)],
            color: RED,
            width: 3.0,
            alpha: 0.5,
        },
        Draw::Path {
            segs: vec![
                PathSeg::Move(0.0, 0.0),
                PathSeg::Line(20.0, 0.0),
                PathSeg::Line(20.0, 20.0),
                PathSeg::Close,
            ],
            fill: Some(Paint::Pattern {
                cell: [0.0, 0.0, 4.0, 4.0],
                items: vec![red_box.clone()],
            }),
            stroke: Some(RED),
            stroke_width: 1.0,
            dash: Vec::new(),
            cap: Default::default(),
        },
        Draw::Figure {
            alt: "a figure".into(),
            kind: None,
            draws: vec![red_box.clone()],
        },
        Draw::Mark {
            x: 10.0,
            baseline: 20.0,
            size: 10.0,
            ch: '\u{b6}',
            color: Some(RED),
        },
        Draw::Turned {
            x: 10.0,
            y: 10.0,
            turn: TextDirection::Down,
            items: vec![red_box.clone()],
        },
        Draw::Rotated {
            cx: 20.0,
            cy: 20.0,
            spin: ew_geom::Spin::new(30.0, false, false),
            items: vec![red_box.clone()],
        },
        Draw::Clip {
            rect: r,
            items: vec![red_box.clone()],
            path: Vec::new(),
        },
        Draw::Art {
            path: rect_path(10.0, 10.0, 40.0, 30.0),
            fx: Box::new(TextEffects {
                fill: Some(TextFill::Gradient {
                    stops: Vec::new(),
                    angle: 0.0,
                }),
                outline: Some(TextOutline {
                    color: Some(RED.into()),
                    width: 1.0,
                    transparency: 50.0,
                }),
                ..Default::default()
            }),
            color: RED,
            alpha: 0.5,
            text_bg: None,
        },
        Draw::MarkText {
            x: 10.0,
            baseline: 20.0,
            size: 10.0,
            text: "Section Break".into(),
        },
        Draw::Vector(Box::new(VectorPath {
            path: rect_path(10.0, 10.0, 40.0, 30.0),
            rule: FillRule::EvenOdd,
            fill: Some(Paint::Solid(RED, 0.5)),
            pen: Some(Pen {
                paint: gradient,
                ..Pen::solid(RED, 2.0)
            }),
        })),
        group(Group {
            opacity: 0.5,
            mask: Some(mask.clone()),
            ..Group::of(vec![red_box])
        }),
    ];
    assert_eq!(every.len(), 16, "one draw of each variant");
    for d in &every {
        let out = silhouette(std::slice::from_ref(d));
        let [s] = out.as_slice() else {
            panic!("one draw out for one in: {out:?}");
        };
        assert!(opaque_black(s), "opaque black: {s:?}");
        assert_eq!(bounds(d), bounds(s), "the bounds of {d:?}");
    }
    let picture = silhouette(&every[3..4]);
    assert!(
        matches!(picture.as_slice(), [Draw::Fill { rect, .. }] if *rect == r),
        "a picture becomes its box: {picture:?}"
    );
    let Some(Draw::Group(g)) = silhouette(&every[15..16]).pop() else {
        panic!("a group stays a group");
    };
    assert_eq!(g.opacity, 0.5, "the group's opacity stays");
    assert_eq!(g.mask, Some(mask), "the group's mask stays");
}

/// A masked group's bounds are its items' cut to its mask's, through its transform; a mask that misses the items, or
/// one with no bounds, leaves the group with none.
#[test]
fn a_masked_groups_bounds_are_cut_to_its_mask() {
    let content = || vec![fill(0.0, 0.0, 100.0, 100.0, BLUE)];
    let within = group(Group {
        transform: Affine::translate((5.0, 5.0)),
        mask: Some(Group::of(vec![fill(20.0, 30.0, 40.0, 50.0, Rgb::BLACK)]).into()),
        ..Group::of(content())
    });
    assert_eq!(
        bounds(&within),
        Some(kurbo::Rect::new(25.0, 35.0, 45.0, 55.0)),
        "the mask's box, moved with the group"
    );
    let missing = masked(
        content(),
        Group::of(vec![fill(150.0, 150.0, 160.0, 160.0, Rgb::BLACK)]),
    );
    assert_eq!(bounds(&missing), None, "a mask that misses the items");
    let empty = masked(content(), Group::of(vec![]));
    assert_eq!(bounds(&empty), None, "a mask with no bounds");
}

/// A list that holds an alpha, an outline or a luminance mask is painted on the GPU.
#[test]
fn every_kind_of_masked_group_is_gpu_safe() {
    let shape = vec![fill(20.0, 20.0, 60.0, 60.0, RED)];
    let kinds = [
        Group::of(shape.clone()),
        Group::of(silhouette(&shape)),
        Group {
            effects: vec![Effect::Luma],
            ..Group::of(shape.clone())
        },
    ];
    for mask in kinds {
        let list = DisplayList::new(
            100.0,
            100.0,
            None,
            vec![Layer::of(vec![masked(
                vec![fill(0.0, 0.0, 100.0, 100.0, BLUE)],
                mask,
            )])],
        );
        assert!(list.gpu_safe(), "gpu safe: {list:?}");
    }
}
