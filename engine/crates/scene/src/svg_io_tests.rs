//! `read_svg` and `write_svg` on hand-written files and display lists. Expected values come from each case's geometry (a CSS
//! pixel is 0.75 pt, a point 4/3 of a CSS pixel), never from a run of this code.
#![expect(
    clippy::panic,
    clippy::expect_used,
    reason = "a test fails by panicking"
)]

use std::io::Cursor;
use std::sync::Arc;

use base64::Engine as _;
use ew_doc::connector::LineCap;
use ew_doc::fill::{Fill, Fit, Gradient, GradientFlip, GradientKind, PathShape};
use ew_doc::line_dash::LineDash;
use ew_doc::shape as model;
use ew_doc::wordart::GradStop;
use kurbo::BezPath;

use crate::*;

/// How far a coordinate may be from its expected value, points.
const NEAR: f32 = 0.01;

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn assert_frame(l: &SvgLayer, want: [f32; 4], tol: f32) {
    assert!(
        l.frame.iter().zip(want).all(|(a, b)| close(*a, b, tol)),
        "{}: frame {:?}, expected {want:?}",
        l.name,
        l.frame
    );
}

fn shape_of(l: &SvgLayer) -> &model::Shape {
    match &l.kind {
        SvgKind::Shape(s) => s,
        k => panic!("{} is no shape: {k:?}", l.name),
    }
}

fn solid(l: &model::Layer) -> (Rgb, f32) {
    match &l.paint {
        Fill::Solid {
            color,
            transparency,
        } => (color.resolved(ThemeScope::OFFICE), *transparency),
        p => panic!("a solid paint, not {p:?}"),
    }
}

fn gradient(l: &model::Layer) -> &ew_doc::fill::Gradient {
    match &l.paint {
        Fill::Gradient(g) => g,
        p => panic!("a gradient, not {p:?}"),
    }
}

const SHAPES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200" viewBox="0 0 400 200">
<rect id="Card" x="20" y="40" width="100" height="60" rx="8" fill="#ff0000"/>
<circle cx="200" cy="100" r="40" fill="#00ff00"/>
<path d="M 0 0 C 40 0 40 40 80 40" stroke="#000" fill="none" transform="translate(240 20)"/>
<polygon points="300,180 340,180 320,140" fill="#0000ff"/>
<rect x="0" y="0" width="40" height="20" transform="rotate(30)"/>
</svg>"##;

#[test]
fn read_keeps_rects_ellipses_curves_and_lines() {
    let doc = read_svg(SHAPES.as_bytes()).expect("a drawing");
    assert_eq!(doc.size, [300.0, 150.0], "400 by 200 CSS pixels");
    let [card, circle, path, polygon, turned] = &doc.layers[..] else {
        panic!("five layers, not {:?}", doc.layers)
    };

    assert_eq!(card.name, "Card", "named by its id");
    assert_frame(card, [15.0, 30.0, 75.0, 45.0], NEAR);
    let s = shape_of(card);
    assert_eq!(s.geometry, model::Geometry::Rect, "a rectangle stays one");
    assert!(close(s.corners.radius, 6.0, NEAR), "rx 8 px is 6 pt");
    assert_eq!(s.fills.len(), 1, "one fill");
    assert_eq!(solid(&s.fills[0]), (Rgb(255, 0, 0), 0.0), "opaque red");
    assert!(s.stroke.paints.is_empty(), "no stroke");

    assert_eq!(
        circle.name, "Ellipse",
        "a circle is named as Figma names it"
    );
    assert_frame(circle, [120.0, 45.0, 60.0, 60.0], NEAR);
    assert_eq!(
        shape_of(circle).geometry,
        model::Geometry::Ellipse(model::Sweep::WHOLE),
        "a whole ellipse"
    );

    assert_eq!(path.name, "Vector", "a path is a vector");
    assert_frame(path, [180.0, 15.0, 60.0, 30.0], NEAR);
    let s = shape_of(path);
    let model::Geometry::Network(n) = &s.geometry else {
        panic!("a curve stays a network: {:?}", s.geometry)
    };
    assert_eq!(n.segments.len(), 1, "one segment");
    assert!(
        n.segments[0].ta != [0.0; 2] || n.segments[0].tb != [0.0; 2],
        "the segment keeps its curve"
    );
    assert!(s.fills.is_empty(), "fill none");
    assert_eq!(s.stroke.paints.len(), 1, "one stroke paint");
    assert_eq!(solid(&s.stroke.paints[0]).0, Rgb(0, 0, 0), "a black stroke");
    assert!(close(s.stroke.width as f32, 0.75, 1e-4), "1 px is 0.75 pt");
    assert_eq!(s.stroke.cap, LineCap::Flat, "SVG's butt cap");
    assert_eq!(s.stroke.join, model::Join::Miter, "SVG's miter join");
    assert!(close(s.stroke.miter, 4.0, 1e-6), "SVG's mitre limit");

    assert_eq!(polygon.name, "Vector", "a polygon is a vector");
    assert_frame(polygon, [225.0, 105.0, 30.0, 30.0], NEAR);
    let s = shape_of(polygon);
    assert_eq!(solid(&s.fills[0]).0, Rgb(0, 0, 255), "blue");
    let pts: Vec<[f32; 2]> = ew_shape::flatten(&ew_shape::outline(s, 30.0, 30.0), 0.01)
        .into_iter()
        .flat_map(|(p, _)| p)
        .collect();
    for want in [[0.0, 30.0], [30.0, 30.0], [15.0, 0.0]] {
        assert!(
            pts.iter()
                .any(|p| close(p[0], want[0], NEAR) && close(p[1], want[1], NEAR)),
            "the outline passes {want:?}: {pts:?}"
        );
    }

    assert_ne!(
        shape_of(turned).geometry,
        model::Geometry::Rect,
        "a turned rectangle is its outline"
    );
    // The corners (0, 0), (40, 0), (0, 20) and (40, 20) turned 30 degrees, times 0.75.
    assert_frame(turned, [-7.5, 0.0, 33.481, 27.990], NEAR);
    assert!(doc.lost.is_empty(), "nothing lost: {:?}", doc.lost);
}

const PAINTS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
<defs>
<linearGradient id="g" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff" stop-opacity="0.5"/></linearGradient>
<radialGradient id="r"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></radialGradient>
</defs>
<rect x="0" y="0" width="100" height="100" fill="url(#g)" fill-opacity="0.5" stroke="#ff0000" stroke-width="4" stroke-linecap="round" stroke-linejoin="bevel" stroke-miterlimit="8" stroke-dasharray="8 4" opacity="0.25" style="mix-blend-mode: multiply"/>
<circle cx="50" cy="50" r="50" fill="url(#r)"/>
</svg>"##;

#[test]
fn read_maps_paints_strokes_and_gradients() {
    let doc = read_svg(PAINTS.as_bytes()).expect("a drawing");
    let [rect, circle] = &doc.layers[..] else {
        panic!("two layers, not {:?}", doc.layers)
    };

    assert_frame(rect, [0.0, 0.0, 75.0, 75.0], NEAR);
    assert!(close(rect.opacity, 0.25, 1e-6), "the element's opacity");
    assert_eq!(rect.blend, model::Blend::Multiply, "mix-blend-mode");
    let s = shape_of(rect);
    assert_eq!(s.fills.len(), 1, "one fill");
    assert!(close(s.fills[0].opacity, 0.5, 1e-6), "fill-opacity");
    let g = gradient(&s.fills[0]);
    // x1 0 to x2 1 of the box runs left to right, across the whole frame.
    let GradientKind::Linear { angle, scaled } = g.kind else {
        panic!("a linear gradient: {:?}", g.kind)
    };
    assert!(close(angle, 0.0, NEAR) && !scaled, "left to right: {angle}");
    let stops: Vec<(f32, Rgb, f32)> = g
        .stops
        .iter()
        .map(|s| (s.pos, s.color.resolved(ThemeScope::OFFICE), s.transparency))
        .collect();
    assert_eq!(stops.len(), 2, "two stops: {stops:?}");
    assert!(
        close(stops[0].0, 0.0, NEAR) && stops[0].1 == Rgb(0, 0, 0) && close(stops[0].2, 0.0, NEAR),
        "black at the left edge: {stops:?}"
    );
    assert!(
        close(stops[1].0, 100.0, NEAR)
            && stops[1].1 == Rgb(255, 255, 255)
            && close(stops[1].2, 50.0, NEAR),
        "half see-through white at the right edge: {stops:?}"
    );
    assert_eq!(s.stroke.paints.len(), 1, "one stroke paint");
    assert_eq!(solid(&s.stroke.paints[0]).0, Rgb(255, 0, 0), "red");
    assert!(close(s.stroke.width as f32, 3.0, 1e-4), "4 px is 3 pt");
    assert_eq!(s.stroke.cap, LineCap::Round, "round cap");
    assert_eq!(s.stroke.join, model::Join::Bevel, "bevel join");
    assert!(close(s.stroke.miter, 8.0, 1e-6), "mitre limit 8");
    // 8 and 4 px over a 4 px stroke: 2 and 1 widths.
    assert_eq!(
        s.stroke.dash,
        LineDash::Custom(vec![(200_000, 100_000)]),
        "dashes in widths"
    );

    assert_frame(circle, [0.0, 0.0, 75.0, 75.0], NEAR);
    let g = gradient(&shape_of(circle).fills[0]);
    let GradientKind::Path { shape, focus } = g.kind else {
        panic!("a path gradient: {:?}", g.kind)
    };
    assert_eq!(shape, PathShape::Circle, "round");
    assert!(
        focus.iter().all(|v| close(*v, 50.0, NEAR)),
        "centred: {focus:?}"
    );
    // The radius is 37.5 pt and the farthest corner 37.5 x sqrt 2 = 53.033 pt from the centre.
    let pos: Vec<f32> = g.stops.iter().map(|s| s.pos).collect();
    assert!(
        pos.len() == 2 && close(pos[0], 0.0, NEAR) && close(pos[1], 70.71, NEAR),
        "the last stop on the circle: {pos:?}"
    );
    assert!(doc.lost.is_empty(), "nothing lost: {:?}", doc.lost);
}

const GROUPS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
<defs>
<clipPath id="c"><rect width="50" height="50"/></clipPath>
<mask id="m"><rect width="100" height="100" fill="#fff"/></mask>
<path id="tri" d="M0 0 L10 0 L10 10 Z"/>
</defs>
<g id="Icon" opacity="0.5" clip-path="url(#c)"><rect x="10" y="10" width="80" height="80"/><use href="#tri" x="20" y="20"/></g>
<rect id="Masked" width="20" height="20" mask="url(#m)"/>
</svg>"##;

#[test]
fn read_groups_uses_clips_masks_and_names() {
    let doc = read_svg(GROUPS.as_bytes()).expect("a drawing");
    let [icon, masked] = &doc.layers[..] else {
        panic!("two layers, not {:?}", doc.layers)
    };

    assert_eq!(icon.name, "Icon", "named by its id");
    assert!(close(icon.opacity, 0.5, 1e-6), "the group's opacity");
    let SvgKind::Group { layers, mask } = &icon.kind else {
        panic!("a group: {:?}", icon.kind)
    };
    let [rect, tri] = &layers[..] else {
        panic!("two layers in the group: {layers:?}")
    };
    assert_eq!(rect.name, "Rectangle", "a rect with no id");
    assert_frame(rect, [7.5, 7.5, 60.0, 60.0], NEAR);
    assert_eq!(tri.name, "tri", "a use takes its target's id");
    assert_frame(tri, [15.0, 15.0, 7.5, 7.5], NEAR);
    let mask = mask.as_ref().expect("the clip path");
    assert_eq!(mask.kind, SvgMask::Clip, "a clip");
    let [clip] = &mask.layers[..] else {
        panic!("one clip layer: {:?}", mask.layers)
    };
    assert_frame(clip, [0.0, 0.0, 37.5, 37.5], NEAR);
    let fills = &shape_of(clip).fills;
    assert!(
        fills.len() == 1 && solid(&fills[0]) == (Rgb::BLACK, 0.0) && fills[0].opacity == 1.0,
        "one opaque black fill: {fills:?}"
    );

    assert_eq!(
        masked.name, "Masked",
        "the wrapper takes the element's name"
    );
    let SvgKind::Group { layers, mask } = &masked.kind else {
        panic!("a masked element is wrapped in a group: {:?}", masked.kind)
    };
    assert_eq!(
        mask.as_ref().map(|m| m.kind),
        Some(SvgMask::Luminance),
        "SVG's mask is a luminance mask"
    );
    let [inner] = &layers[..] else {
        panic!("the element alone: {layers:?}")
    };
    assert_eq!(inner.name, "Masked", "the element keeps its name");
    assert_frame(inner, [0.0, 0.0, 15.0, 15.0], NEAR);
}

/// A 1 x 1 PNG.
fn tiny_png() -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(1, 1))
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("a PNG encodes");
    out
}

#[test]
fn read_counts_what_it_leaves_out_and_keeps_pictures() {
    let png = tiny_png();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200">
<defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter><pattern id="p" width="4" height="4"><rect width="2" height="2"/></pattern><marker id="a"><path d="M0 0 L4 2 L0 4 Z"/></marker></defs>
<rect width="10" height="10" filter="url(#f)"/>
<rect x="20" width="10" height="10" fill="url(#p)"/>
<line x1="0" y1="50" x2="100" y2="50" stroke="#000" marker-end="url(#a)"/>
<foreignObject width="10" height="10"><div xmlns="http://www.w3.org/1999/xhtml">hi</div></foreignObject>
<image href="http://example.com/a.png" width="10" height="10"/>
<image x="40" href="data:image/png;base64,{b64}" width="10" height="10"/>
<animate attributeName="x" from="0" to="10" dur="1s"/>
<text x="0" y="100" dx="2">Hi</text>
</svg>"##
    );
    let doc = read_svg(svg.as_bytes()).expect("a drawing");
    assert_eq!(
        doc.lost,
        [
            (Lost::Filter, 1),
            (Lost::Pattern, 1),
            (Lost::Marker, 1),
            (Lost::TextLayout, 1),
            (Lost::Picture, 1),
            (Lost::Embedded, 1),
            (Lost::Animation, 1),
        ],
        "each kind once, in Lost's order"
    );
    assert_eq!(
        doc.media,
        [("svg-image-1".to_string(), png)],
        "the embedded picture's bytes"
    );
    let picture = doc
        .layers
        .iter()
        .find(|l| l.name == "Image")
        .expect("the embedded picture's layer");
    let fills = &shape_of(picture).fills;
    let Some(Fill::Picture(p)) = fills.first().map(|l| &l.paint) else {
        panic!("a picture fill: {fills:?}")
    };
    assert_eq!(
        (p.media.as_str(), p.fit),
        ("svg-image-1", Fit::Fit),
        "the picture's key, fitted as xMidYMid meet"
    );
}

#[test]
fn read_refuses_what_is_no_drawing() {
    assert_eq!(read_svg(b"\x89PNG"), Err(SvgRefusal::NotSvg), "a PNG");
    assert_eq!(
        read_svg(br#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="10"/>"#),
        Err(SvgRefusal::NoSize),
        "a root of no width"
    );
    assert_eq!(
        read_svg(br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><g/></svg>"#),
        Err(SvgRefusal::Nothing),
        "an empty group"
    );
    let deep = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}<rect width="5" height="5"/>{}</svg>"#,
        "<g>".repeat(200),
        "</g>".repeat(200)
    );
    assert!(
        read_svg(deep.as_bytes()).is_ok() || read_svg(deep.as_bytes()) == Err(SvgRefusal::Nothing),
        "200 nested groups read without a panic"
    );
}

/// Every shape and text layer under `layers`, groups opened, in order.
fn leaves(layers: &[SvgLayer]) -> Vec<&SvgLayer> {
    layers
        .iter()
        .flat_map(|l| match &l.kind {
            SvgKind::Group { layers, .. } => leaves(layers),
            _ => vec![l],
        })
        .collect()
}

/// `shape`'s outline made at `frame`'s size and moved to its place, flattened at 0.01, each closed path ending on its
/// first point.
fn polylines(shape: &model::Shape, [x, y, w, h]: [f32; 4]) -> Vec<Vec<[f32; 2]>> {
    ew_shape::flatten(&ew_shape::outline(shape, w, h), 0.01)
        .into_iter()
        .map(|(pts, closed)| {
            let mut pts: Vec<[f32; 2]> = pts.into_iter().map(|[px, py]| [px + x, py + y]).collect();
            if closed && let Some(first) = pts.first().copied() {
                pts.push(first);
            }
            pts
        })
        .collect()
}

/// How far `p` lies from the nearest segment of `lines`.
fn distance(p: [f32; 2], lines: &[Vec<[f32; 2]>]) -> f32 {
    let to_segment = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
    };
    lines
        .iter()
        .flat_map(|l| l.windows(2).map(|w| to_segment(w[0], w[1])))
        .fold(f32::INFINITY, f32::min)
}

/// Whether every point of `a` lies within `tol` of `b`, and the reverse.
fn same_outline(a: &[Vec<[f32; 2]>], b: &[Vec<[f32; 2]>], tol: f32) -> bool {
    let within = |from: &[Vec<[f32; 2]>], to: &[Vec<[f32; 2]>]| {
        from.iter().flatten().all(|p| distance(*p, to) <= tol)
    };
    within(a, b) && within(b, a)
}

fn solid_shape(geometry: model::Geometry, fill: model::Layer) -> model::Shape {
    model::Shape {
        geometry,
        fills: vec![fill],
        ..model::Shape::default()
    }
}

#[test]
fn written_shapes_read_back_with_the_same_outlines_and_paints() {
    let blue = Rgb(51, 102, 204);
    let card = model::Shape {
        stroke: model::Stroke {
            paints: vec![model::Layer::of(Fill::solid(Rgb::BLACK))],
            width: 1.5,
            ..model::Stroke::default()
        },
        corners: model::Corners {
            radius: 6.0,
            ..model::Corners::default()
        },
        ..solid_shape(model::Geometry::Rect, model::Layer::of(Fill::solid(blue)))
    };
    let (red, deep) = (Rgb(255, 0, 0), Rgb(0, 0, 255));
    let stop = |pos: f32, color: Rgb| GradStop {
        pos,
        color: color.into(),
        transparency: 0.0,
    };
    let ramp = Fill::Gradient(Arc::new(Gradient {
        stops: vec![stop(0.0, red), stop(100.0, deep)],
        kind: GradientKind::Linear {
            angle: 0.0,
            scaled: false,
        },
        tile: None,
        rot_with_shape: true,
        flip: GradientFlip::None,
    }));
    let star = solid_shape(
        model::Geometry::Star {
            points: 5,
            inner: 0.38196,
        },
        model::Layer::of(ramp.clone()),
    );
    let green = Rgb(0, 128, 0);
    let see_through = Fill::Solid {
        color: green.into(),
        transparency: 25.0,
    };
    let ellipse = solid_shape(
        model::Geometry::Ellipse(model::Sweep::WHOLE),
        model::Layer::of(see_through),
    );
    let whole = solid_shape(
        model::Geometry::Ellipse(model::Sweep::WHOLE),
        model::Layer::of(Fill::solid(green)),
    );
    let net = solid_shape(
        model::Geometry::Network(Arc::new(ew_shape::lift(&whole, 60.0, 40.0))),
        model::Layer::of(Fill::solid(green)),
    );
    let placed = [
        (&card, [10.0, 10.0, 80.0, 40.0]),
        (&star, [100.0, 10.0, 60.0, 60.0]),
        (&ellipse, [180.0, 10.0, 50.0, 30.0]),
        (&net, [100.0, 80.0, 60.0, 40.0]),
    ];
    let mut items = Vec::new();
    for (s, [x, y, w, h]) in placed {
        let d = shape::ShapeDraw {
            shape: s,
            rect: ew_geom::Rect::new(x, y, w, h),
            hide_ink: false,
        };
        shape::draws(&d, &mut items);
    }
    let part = SvgPart {
        name: "Shapes",
        items: &items,
    };
    let area = ew_geom::Rect::new(0.0, 0.0, 300.0, 200.0);
    let written = write_svg(&[part], area, &NoMedia, SvgOptions::default());
    assert!(
        written.lost.is_empty(),
        "nothing drawn as a picture: {:?}",
        written.lost
    );
    let doc = read_svg(written.text.as_bytes()).expect("the written file reads");
    assert!(doc.lost.is_empty(), "nothing lost reading: {:?}", doc.lost);
    assert!(
        close(doc.size[0], 300.0, NEAR) && close(doc.size[1], 200.0, NEAR),
        "the area's size in points: {:?}",
        doc.size
    );
    let read = leaves(&doc.layers);
    assert_eq!(
        read.len(),
        written.text.matches("<path").count(),
        "one layer per path: {}",
        written.text
    );

    let mut matched = Vec::new();
    for (s, [x, y, w, h]) in placed {
        let b = ew_shape::bounds(&ew_shape::outline(s, w, h));
        let want = [
            b.x0 as f32 + x,
            b.y0 as f32 + y,
            b.width() as f32,
            b.height() as f32,
        ];
        let near = |l: &&&SvgLayer| l.frame.iter().zip(want).all(|(a, b)| close(*a, b, 0.05));
        let l = *read.iter().find(near).unwrap_or_else(|| {
            panic!(
                "a layer at {want:?}: {:?}",
                read.iter().map(|l| l.frame).collect::<Vec<_>>()
            )
        });
        let source = polylines(s, [x, y, w, h]);
        let back = polylines(shape_of(l), l.frame);
        assert!(
            same_outline(&source, &back, 0.05),
            "{}: the outline at {want:?} comes back within 0.05",
            l.name
        );
        matched.push(shape_of(l));
    }
    let [card_back, star_back, ellipse_back, _] = matched[..] else {
        panic!("four shapes")
    };

    assert_eq!(solid(&card_back.fills[0]).0, blue, "the card's fill");
    assert_eq!(
        solid(&card_back.stroke.paints[0]).0,
        Rgb::BLACK,
        "its stroke"
    );
    assert!(
        close(card_back.stroke.width as f32, 1.5, 0.01),
        "1.5 pt wide"
    );

    // The source gradient runs across the 60 pt box, and the star's outline reaches 30 × (1 − cos 18°) = 1.468 pt short
    // of each side of it: the read gradient over the outline's box ends in the colours the source paints there.
    let g = gradient(&star_back.fills[0]);
    let [fx, fy, fw, fh] = read
        .iter()
        .find(|l| std::ptr::eq(shape_of(l), star_back))
        .map(|l| l.frame)
        .expect("the star's layer");
    let source = shape::paint_for(&ramp, ew_geom::Rect::new(100.0, 10.0, 60.0, 60.0))
        .expect("a gradient paint");
    let ends = [
        source.at(fx, fy + fh / 2.0).0,
        source.at(fx + fw, fy + fh / 2.0).0,
    ];
    let found: Vec<Rgb> = g
        .stops
        .iter()
        .map(|s| s.color.resolved(ThemeScope::OFFICE))
        .collect();
    let near = |a: Rgb, b: Rgb| {
        [(a.0, b.0), (a.1, b.1), (a.2, b.2)]
            .iter()
            .all(|(x, y)| x.abs_diff(*y) <= 1)
    };
    assert!(
        matches!(g.kind, GradientKind::Linear { angle, .. } if close(angle, 0.0, NEAR))
            && found.len() == 2
            && near(found[0], ends[0])
            && near(found[1], ends[1]),
        "a left to right gradient ending in {ends:?}, found {:?} {found:?}",
        g.kind
    );

    let fill = &ellipse_back.fills[0];
    let alpha = fill.opacity * (1.0 - solid(fill).1 / 100.0);
    assert!(
        close(alpha, 0.75, 0.005),
        "the ellipse draws at 0.75: {alpha}"
    );
}

fn rect_item(x: f64, color: Rgb) -> Draw {
    Draw::Vector(Box::new(VectorPath {
        path: kurbo::Rect::new(x, 10.0, x + 40.0, 50.0).to_path(0.1),
        rule: FillRule::NonZero,
        fill: Some(Paint::solid(color)),
        pen: None,
    }))
}

fn run(text: &str, at: (f32, f32)) -> Draw {
    let face = ew_fonts::word::resolve("Source Sans 3", false, false).face;
    let glyphs = text
        .chars()
        .enumerate()
        .map(|(i, c)| (face.glyph_for(c), at.0 + i as f32 * 8.0, at.1))
        .collect();
    Draw::Glyphs {
        face,
        size: 20.0,
        glyphs,
        color: Rgb::BLACK,
        alpha: 1.0,
        synth_bold: false,
        synth_italic: false,
        text: text.to_string(),
        link: None,
        ranges: Vec::new(),
        text_bg: None,
        x_scale: 1.0,
    }
}

#[test]
fn the_writer_writes_groups_effects_text_and_ids() {
    let blurred = [Draw::Group(
        Group {
            opacity: 0.5,
            blend: Blend::Multiply,
            effects: vec![Effect::Blur { radius: 2.0 }],
            ..Group::of(vec![rect_item(10.0, Rgb(200, 0, 0))])
        }
        .into(),
    )];
    let hi = [run("Hi", (70.0, 40.0))];
    let glow = [Draw::Group(
        Group {
            effects: vec![Effect::Glow {
                radius: 4.0,
                color: Rgb(255, 200, 0),
                alpha: 1.0,
            }],
            ..Group::of(vec![rect_item(120.0, Rgb(0, 0, 200))])
        }
        .into(),
    )];
    let parts = [
        SvgPart {
            name: "Title & co",
            items: &blurred,
        },
        SvgPart {
            name: "Title & co",
            items: &hi,
        },
        SvgPart {
            name: "Glow",
            items: &glow,
        },
    ];
    let area = ew_geom::Rect::new(0.0, 0.0, 200.0, 100.0);
    let opts = SvgOptions {
        layer_ids: true,
        outline_text: false,
    };
    let written = write_svg(&parts, area, &NoMedia, opts);
    let text = &written.text;
    let face = ew_fonts::word::resolve("Source Sans 3", false, false).face;
    for want in [
        "<g id=\"Title___co\"".to_string(),
        "<g id=\"Title___co-2\"".to_string(),
        "mix-blend-mode:multiply".to_string(),
        "opacity=\"0.5\"".to_string(),
        "stdDeviation=\"2\"".to_string(),
        format!("font-family=\"{}\"", face.family),
        ">Hi</text>".to_string(),
    ] {
        assert!(text.contains(&want), "the file holds {want}: {text}");
    }
    assert_eq!(
        text.matches("data:image/png;base64,").count(),
        1,
        "the glow is one picture"
    );
    assert_eq!(written.lost, [(Lost::DrawnAsPicture, 1)], "and counted");
    assert!(
        is_svg(text.as_bytes()) && svg::parse_xml(text).is_some(),
        "an SVG file whose root reads"
    );

    let outlined = write_svg(&parts, area, &NoMedia, SvgOptions::default());
    assert!(!outlined.text.contains("<text"), "letters as outlines");
    assert_eq!(
        outlined.text.matches("<path").count(),
        text.matches("<path").count() + 1,
        "the run is one more path"
    );
}

#[test]
fn the_writer_escapes_names_and_skips_what_is_not_finite() {
    let mut broken = BezPath::new();
    broken.move_to((0.0, 0.0));
    broken.line_to((f64::NAN, 5.0));
    broken.line_to((5.0, 5.0));
    let nan = Draw::Vector(Box::new(VectorPath {
        path: broken,
        rule: FillRule::NonZero,
        fill: Some(Paint::solid(Rgb::BLACK)),
        pen: None,
    }));
    let items = [nan, run("<&>", (10.0, 40.0))];
    let part = SvgPart {
        name: "a\"<b>",
        items: &items,
    };
    let opts = SvgOptions {
        layer_ids: true,
        outline_text: false,
    };
    let area = ew_geom::Rect::new(0.0, 0.0, 100.0, 100.0);
    let text = write_svg(&[part], area, &NoMedia, opts).text;
    assert!(text.contains("id=\"a__b_\""), "the id: {text}");
    assert!(
        text.contains("&lt;&amp;&gt;"),
        "the run's text escaped: {text}"
    );
    assert!(
        !text.contains("<path"),
        "the path with a NaN point is left out: {text}"
    );
    assert!(
        !text.contains("NaN") && !text.contains("inf"),
        "no number that is not finite: {text}"
    );
}
