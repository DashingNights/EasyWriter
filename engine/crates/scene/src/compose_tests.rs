//! What a board composes with, on hand-made lists: a group's isolation, the shared group, the effects picture's size
//! rule and budget, a shadow's spread and knock-out, the effects builder's order, and tiles past 16,000 px. Expected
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
