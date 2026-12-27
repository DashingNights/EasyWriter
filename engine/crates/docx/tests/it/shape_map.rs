//! DrawingML to and from the one shape model: presets by name, custom geometry as points, joins, an object's opacity, and
//! the stash's `shapes` map for what the DrawingML cannot give back (docs/plans/shapes/design.md, "Files"). Expected values
//! come from the design and ECMA-376 Part 1: a point is written in EMUs (12,700 a point) of its path's own space, and an
//! `a:alpha` and a `lim` in thousandths of a percent.

use std::io::{Read, Write};
use std::sync::Arc;

use ew_doc::connector::{LineCap, ShapeExtra};
use ew_doc::fill::{Fill, PictureFill};
use ew_doc::freeform::{FreePath, InkTool};
use ew_doc::para::{Float, GroupChild};
use ew_doc::props::{CharProps, Rgb};
use ew_doc::shape::{
    Bind, Corners, FillRule, Geometry, InkMark, Join, Layer, Lines, Network, Preset, PresetName,
    Shape, Stroke,
};
use ew_doc::{Block, Document, InlineObject, Paragraph, para_block};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;

const STASH: &str = "docProps/easywriter.json";

/// A package whose body is `body`, with the parts Word needs and nothing else.
fn package(body: &str) -> Vec<u8> {
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{body}</w:body></w:document>"#
    );
    let types = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
    ])
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("a zip entry");
        zw.write_all(bytes).expect("its bytes");
    }
    zw.finish().expect("a zip").into_inner()
}

/// Every part of package `bytes`, by name, in the package's order.
fn parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).expect("an entry");
            let mut out = Vec::new();
            f.read_to_end(&mut out).expect("its bytes");
            (f.name().to_string(), out)
        })
        .collect()
}

fn part(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    parts(bytes)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, b)| b)
}

fn document_xml(bytes: &[u8]) -> String {
    String::from_utf8(part(bytes, "word/document.xml").expect("a document part")).expect("text")
}

/// Each entry of the `shapes` map of the stash part of `bytes`, by its key.
fn stashed(bytes: &[u8]) -> Vec<(String, serde_json::Value)> {
    let Some(stash) = part(bytes, STASH) else {
        return Vec::new();
    };
    let v: serde_json::Value = serde_json::from_slice(&stash).expect("the stash is JSON");
    v["shapes"]
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

/// One inline drawing with drawing id `id` holding shape properties `sppr` at `cx` × `cy` EMUs.
fn drawing(id: u32, cx: u32, cy: u32, sppr: &str) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Shape {id}"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>{sppr}</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

fn read(bytes: &[u8]) -> Document {
    ew_docx::read(bytes).expect("the package reads")
}

fn write(d: &Document) -> Vec<u8> {
    ew_docx::write(d).expect("the document writes")
}

/// Every object of the body, paragraph by paragraph.
fn objects(d: &Document) -> Vec<&InlineObject> {
    d.body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| &p.objects)
        .collect()
}

/// The shape and opacity of shape object `o`.
fn look(o: &InlineObject) -> (&Shape, f32) {
    match o {
        InlineObject::Shape { shape, opacity, .. } => (shape, *opacity),
        o => panic!("not a shape: {o:?}"),
    }
}

fn shapes(d: &Document) -> Vec<(&Shape, f32)> {
    objects(d).into_iter().map(look).collect()
}

/// The shape of the body's first object, to change in place.
fn first_shape_mut(d: &mut Document) -> &mut Shape {
    let Some(Block::Para(p)) = d.body.first_mut().map(Arc::make_mut) else {
        panic!("a paragraph first")
    };
    let Some(InlineObject::Shape { shape, .. }) = p.objects.first_mut() else {
        panic!("a shape first")
    };
    Arc::make_mut(shape)
}

/// A shape object of `w` × `h` points.
fn object(w: f32, h: f32, opacity: f32, shape: Shape) -> InlineObject {
    InlineObject::Shape {
        w,
        h,
        float: Float::default(),
        opacity,
        story: None,
        shape: Arc::new(shape),
        extra: ShapeExtra::default(),
    }
}

/// A document of one paragraph for each object.
fn document(objects: Vec<InlineObject>) -> Document {
    let mut d = Document::new();
    d.body = objects
        .into_iter()
        .map(|o| {
            let mut p = Paragraph::with_text("", CharProps::default());
            p.insert_object(0, o, &CharProps::default())
                .expect("an object goes in");
            para_block(p)
        })
        .collect();
    d
}

fn solid(color: Rgb, transparency: f32) -> Layer {
    Layer::of(Fill::Solid {
        color: color.into(),
        transparency,
    })
}

/// A 1 pt outline in `color`.
fn outline(color: Rgb, transparency: f32) -> Stroke {
    Stroke {
        paints: vec![solid(color, transparency)],
        width: 1.0,
        ..Stroke::default()
    }
}

fn preset(name: &str, adjust: &[(&str, i64)]) -> Geometry {
    Geometry::Preset(Preset {
        name: PresetName::new(name).expect("a preset name"),
        adjust: adjust.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
    })
}

fn painted(geometry: Geometry) -> Shape {
    Shape {
        geometry,
        fills: vec![solid(BLUE, 0.0)],
        stroke: outline(RED, 0.0),
        ..Shape::default()
    }
}

const RED: Rgb = Rgb(0xc0, 0x20, 0x20);
const BLUE: Rgb = Rgb(0x20, 0x40, 0xc0);

/// The custom geometry of a square 100 wide with a square 50 wide in its middle, in one path; the inner one wound as the
/// outer, or the other way.
fn squares(inner_turned: bool) -> String {
    let inner = if inner_turned {
        "25,25 25,75 75,75 75,25"
    } else {
        "25,25 75,25 75,75 25,75"
    };
    let mut path = String::new();
    for ring in ["0,0 100,0 100,100 0,100", inner] {
        for (i, xy) in ring.split(' ').enumerate() {
            let (x, y) = xy.split_once(',').expect("x,y");
            let tag = if i == 0 { "a:moveTo" } else { "a:lnTo" };
            path.push_str(&format!(r#"<{tag}><a:pt x="{x}" y="{y}"/></{tag}>"#));
        }
        path.push_str("<a:close/>");
    }
    format!(
        r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="100">{path}</a:path></a:pathLst></a:custGeom>"#
    )
}

/// A custom geometry of a line, a curve and a quarter arc, closed, written as this crate writes XML back.
const CURVE_AND_ARC: &str = r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="50"/></a:moveTo><a:cubicBezTo><a:pt x="0" y="20"/><a:pt x="20" y="0"/><a:pt x="50" y="0"/></a:cubicBezTo><a:arcTo wR="50" hR="50" stAng="16200000" swAng="5400000"/><a:lnTo><a:pt x="50" y="100"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;

const PAINT: &str = r#"<a:solidFill><a:srgbClr val="2040C0"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="C02020"/></a:solidFill></a:ln>"#;

/// 100 pt in EMUs.
const PT100: u32 = 1_270_000;

fn network(geometry: &Geometry) -> &Network {
    match geometry {
        Geometry::Network(n) => n,
        g => panic!("not a network: {g:?}"),
    }
}

/// The `a:path` elements of the first custom geometry in `xml`.
fn paths_in(xml: &str) -> usize {
    let geom = &xml[xml.find("<a:custGeom>").expect("a custom geometry")..];
    let geom = &geom[..geom.find("</a:custGeom>").expect("its end")];
    geom.matches("<a:path ").count()
}

fn png() -> Vec<u8> {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 150, 100, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    png
}

fn moved_under_source() -> Document {
    let mut d = read(&package(&drawing(
        1,
        PT100,
        PT100,
        &format!("{CURVE_AND_ARC}{PAINT}"),
    )));
    let shape = first_shape_mut(&mut d);
    let Geometry::Network(n) = &mut shape.geometry else {
        panic!("a network: {:?}", shape.geometry)
    };
    Arc::make_mut(n).vertices[0].at = [10.0, 20.0];
    d
}

/// A rectangle 100 by 50 whose bottom right corner moved 10 pt left.
fn moved_corner() -> Shape {
    painted(Geometry::Lines(Arc::new(Lines {
        size: [100.0, 50.0],
        paths: vec![FreePath {
            pts: vec![[0.0, 0.0], [100.0, 0.0], [90.0, 50.0], [0.0, 50.0]],
            closed: true,
        }],
        ink: None,
    })))
}

fn two_squares() -> Shape {
    let square = |at: f32| FreePath {
        pts: vec![
            [at, at],
            [at + 30.0, at],
            [at + 30.0, at + 30.0],
            [at, at + 30.0],
        ],
        closed: true,
    };
    painted(Geometry::Lines(Arc::new(Lines {
        size: [100.0, 100.0],
        paths: vec![square(0.0), square(60.0)],
        ink: None,
    })))
}

fn rounded_triangle() -> Shape {
    Shape {
        corners: Corners {
            radius: 6.0,
            ..Corners::default()
        },
        ..painted(preset("triangle", &[]))
    }
}

/// A rectangle at half its opacity: an opaque fill and an outline 20 % transparent.
fn half_opaque() -> Document {
    let shape = Shape {
        stroke: outline(RED, 20.0),
        ..painted(Geometry::Rect)
    };
    document(vec![object(100.0, 50.0, 0.5, shape)])
}

fn picture_under_colour() -> Document {
    let png = png();
    let picture = PictureFill::of("pic.png".to_string(), &png, false);
    let shape = Shape {
        fills: vec![
            Layer::of(Fill::Picture(Arc::new(picture))),
            solid(BLUE, 0.0),
        ],
        ..painted(Geometry::Rect)
    };
    let mut d = document(vec![object(100.0, 50.0, 1.0, shape)]);
    d.media.insert("pic.png".to_string(), Arc::new(png));
    d
}

fn group() -> Document {
    let member = |x: f32, shape: Shape| GroupChild {
        x,
        y: 0.0,
        obj: object(100.0, 100.0, 1.0, shape),
    };
    let group = InlineObject::Group {
        w: 200.0,
        h: 100.0,
        float: Float::default(),
        ch_w: 200.0,
        ch_h: 100.0,
        children: vec![
            member(0.0, rounded_triangle()),
            member(100.0, painted(Geometry::Rect)),
        ],
        canvas: None,
    };
    document(vec![group])
}

fn connectors_and_line() -> Document {
    let body: String = [
        r#"<a:prstGeom prst="bentConnector2"><a:avLst/></a:prstGeom>"#,
        r#"<a:prstGeom prst="bentConnector3"><a:avLst><a:gd name="adj1" fmla="val 30000"/></a:avLst></a:prstGeom>"#,
        r#"<a:prstGeom prst="lineInv"><a:avLst/></a:prstGeom>"#,
    ]
    .iter()
    .enumerate()
    .map(|(i, g)| drawing(i as u32 + 1, PT100, PT100 / 2, &format!("{g}{PAINT}")))
    .collect();
    read(&package(&body))
}

/// Three rectangles whose lines name a mitre with a limit of 8, a bevel, and no join.
fn joins() -> Document {
    let body: String = [
        r#"<a:miter lim="800000"/>"#,
        "<a:bevel/>",
        "",
    ]
    .iter()
    .enumerate()
    .map(|(i, join)| {
        let sppr = format!(
            r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="76200"><a:solidFill><a:srgbClr val="C02020"/></a:solidFill>{join}</a:ln>"#
        );
        drawing(i as u32 + 1, PT100, PT100 / 2, &sppr)
    })
    .collect();
    read(&package(&body))
}

/// The presets the round-trip and fixture tests read, with their adjust values.
const FIXTURE_PRESETS: &[(&str, &[(&str, i64)])] = &[
    ("rect", &[]),
    ("roundRect", &[]),
    ("roundRect", &[("adj", 3565)]),
    ("roundRect", &[("adj", 30000)]),
    ("plaque", &[("adj", 20000)]),
    ("ellipse", &[]),
    ("straightConnector1", &[]),
    ("bentConnector3", &[]),
    ("wedgeRoundRectCallout", &[]),
    ("rtTriangle", &[]),
    ("rightArrow", &[]),
    ("leftArrow", &[]),
    ("line", &[]),
];

fn fixture_presets() -> Document {
    let body: String = FIXTURE_PRESETS
        .iter()
        .enumerate()
        .map(|(i, (name, adjust))| {
            let gd: String = adjust
                .iter()
                .map(|(n, v)| format!(r#"<a:gd name="{n}" fmla="val {v}"/>"#))
                .collect();
            let geom = format!(r#"<a:prstGeom prst="{name}"><a:avLst>{gd}</a:avLst></a:prstGeom>"#);
            drawing(i as u32 + 1, PT100, PT100 / 2, &format!("{geom}{PAINT}"))
        })
        .collect();
    read(&package(&body))
}

#[test]
fn a_network_moved_under_its_kept_source_saves_the_moved_outline() {
    let d = moved_under_source();
    let saved = write(&d);
    let xml = document_xml(&saved);
    assert!(
        !xml.contains(r#"<a:path w="100" h="100">"#),
        "the file's own geometry no longer gives the network: {xml}"
    );
    assert!(
        xml.contains(r#"<a:moveTo><a:pt x="127000" y="254000"/></a:moveTo>"#),
        "the moved point, 10 and 20 pt in, in EMUs: {xml}"
    );
    let back = read(&saved);
    assert_eq!(
        network(&shapes(&back)[0].0.geometry).vertices[0].at,
        [10.0, 20.0]
    );
    assert_eq!(
        shapes(&back)[0].0,
        shapes(&d)[0].0,
        "the moved network comes back whole"
    );
}

#[test]
fn a_rectangle_with_a_moved_corner_saves_lines_and_reads_back_equal_with_no_stash_entry() {
    let shape = moved_corner();
    let saved = write(&document(vec![object(100.0, 50.0, 1.0, shape.clone())]));
    let xml = document_xml(&saved);
    assert!(
        xml.contains(r#"<a:lnTo><a:pt x="1143000" y="635000"/></a:lnTo>"#)
            && !xml.contains("prstGeom"),
        "{xml}"
    );
    assert_eq!(stashed(&saved), Vec::new());
    assert_eq!(shapes(&read(&saved)), vec![(&shape, 1.0)]);
}

#[test]
fn lines_of_two_closed_paths_save_two_paths_and_read_back_as_lines() {
    let shape = two_squares();
    let saved = write(&document(vec![object(100.0, 100.0, 1.0, shape.clone())]));
    assert_eq!(paths_in(&document_xml(&saved)), 2);
    assert_eq!(stashed(&saved), Vec::new());
    assert_eq!(shapes(&read(&saved)), vec![(&shape, 1.0)]);
}

#[test]
fn a_square_inside_a_square_in_one_path_is_a_network_with_a_hole_and_saves_one_path() {
    let d = read(&package(&drawing(
        1,
        PT100,
        PT100,
        &format!("{}{PAINT}", squares(false)),
    )));
    let n = network(&shapes(&d)[0].0.geometry);
    assert_eq!((n.vertices.len(), n.segments.len()), (8, 8));
    let [region] = n.regions.as_slice() else {
        panic!("one region: {:?}", n.regions)
    };
    assert_eq!(
        (region.loops.clone(), region.rule),
        (vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]], FillRule::EvenOdd),
        "the inner loop cuts a hole"
    );
    let saved = write(&d);
    assert_eq!(paths_in(&document_xml(&saved)), 1);
    assert_eq!(stashed(&saved), Vec::new());
    assert_eq!(shapes(&read(&saved)), shapes(&d));
}

#[test]
fn an_unedited_curve_and_arc_reads_back_with_its_source_written_as_it_came() {
    let d = read(&package(&drawing(
        1,
        PT100,
        PT100,
        &format!("{CURVE_AND_ARC}{PAINT}"),
    )));
    let n = network(&shapes(&d)[0].0.geometry);
    assert_eq!(n.source.as_deref(), Some(CURVE_AND_ARC));
    assert!(
        n.segments.iter().any(|s| s.ta != [0.0, 0.0]),
        "the curve is kept as a curve: {n:?}"
    );
    let saved = write(&d);
    assert!(document_xml(&saved).contains(CURVE_AND_ARC));
    assert_eq!(stashed(&saved), Vec::new());
    assert_eq!(
        shapes(&read(&saved)),
        shapes(&d),
        "reading the kept source again gives the same points, bit for bit"
    );
}

#[test]
fn a_triangle_with_a_corner_radius_saves_a_rounded_outline_and_reads_back_from_the_stash() {
    let shape = rounded_triangle();
    let saved = write(&document(vec![object(100.0, 100.0, 1.0, shape.clone())]));
    let xml = document_xml(&saved);
    assert!(
        !xml.contains(r#"prst="triangle""#) && xml.contains("<a:cubicBezTo>"),
        "{xml}"
    );
    assert_eq!(stashed(&saved).len(), 1);
    assert_eq!(shapes(&read(&saved)), vec![(&shape, 1.0)]);
}

#[test]
fn half_opacity_halves_each_paint_written_and_reads_back_at_half_with_its_paints() {
    let d = half_opaque();
    let saved = write(&d);
    let xml = document_xml(&saved);
    assert!(
        xml.contains(r#"<a:solidFill><a:srgbClr val="2040C0"><a:alpha val="50000"/>"#),
        "the fill at half: {xml}"
    );
    assert!(
        xml.contains(r#"<a:solidFill><a:srgbClr val="C02020"><a:alpha val="40000"/>"#),
        "the outline's 80 % at half: {xml}"
    );
    assert_eq!(stashed(&saved).len(), 1);
    assert_eq!(shapes(&read(&saved)), shapes(&d));
}

#[test]
fn a_picture_under_a_colour_fill_comes_back_with_its_picture() {
    let d = picture_under_colour();
    let saved = write(&d);
    let [(_, kept)]: [(String, serde_json::Value); 1] =
        stashed(&saved).try_into().expect("one stashed shape");
    let name = kept["shape"]["fills"][0]["paint"]["media"]
        .as_str()
        .expect("the picture's name")
        .to_string();
    assert_eq!(
        part(&saved, &name),
        Some(png()),
        "the picture is a part of its own"
    );
    let back = read(&saved);
    let (shape, _) = shapes(&back)[0];
    let Fill::Picture(p) = &shape.fills[0].paint else {
        panic!("{shape:?}")
    };
    assert_eq!(back.media.get(&p.media).map(|b| b.to_vec()), Some(png()));
    assert_eq!(shape.fills[1], solid(BLUE, 0.0));
}

#[test]
fn a_group_member_that_needs_the_stash_comes_back_whole_under_its_own_id() {
    let d = group();
    let saved = write(&d);
    let xml = document_xml(&saved);
    let ids: Vec<&str> = xml
        .split(r#"<wps:cNvPr id=""#)
        .skip(1)
        .map(|s| &s[..s.find('"').expect("an id")])
        .collect();
    let keys: Vec<String> = stashed(&saved).into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        keys,
        vec![ids[0].to_string()],
        "the rounded member's own id: {xml}"
    );
    let back = read(&saved);
    let [InlineObject::Group { children, .. }] = objects(&back).as_slice() else {
        panic!("{:?}", objects(&back))
    };
    let members: Vec<(&Shape, f32)> = children.iter().map(|c| look(&c.obj)).collect();
    assert_eq!(
        members,
        vec![(&rounded_triangle(), 1.0), (&painted(Geometry::Rect), 1.0)]
    );
}

#[test]
fn an_ink_stroke_in_a_group_comes_back_as_ink() {
    let ink = Shape {
        geometry: Geometry::Lines(Arc::new(Lines {
            size: [100.0, 100.0],
            paths: vec![FreePath {
                pts: vec![[10.0, 10.0], [50.0, 90.0], [90.0, 20.0]],
                closed: false,
            }],
            ink: Some(InkMark {
                tool: InkTool::Pen,
                order: Some(3),
            }),
        })),
        stroke: Stroke {
            cap: LineCap::Round,
            ..outline(RED, 0.0)
        },
        ..Shape::default()
    };
    let group = InlineObject::Group {
        w: 100.0,
        h: 100.0,
        float: Float::default(),
        ch_w: 100.0,
        ch_h: 100.0,
        children: vec![GroupChild {
            x: 0.0,
            y: 0.0,
            obj: object(100.0, 100.0, 1.0, ink.clone()),
        }],
        canvas: None,
    };
    let saved = write(&document(vec![group]));
    assert_eq!(stashed(&saved), Vec::new());
    let back = read(&saved);
    let [InlineObject::Group { children, .. }] = objects(&back).as_slice() else {
        panic!("{:?}", objects(&back))
    };
    assert_eq!(
        look(&children[0].obj),
        (&ink, 1.0),
        "the pen and its order come back from the member's name"
    );
}

#[test]
fn a_file_changed_after_the_save_reads_what_its_xml_gives() {
    let saved = write(&half_opaque());
    let edited: Vec<(String, Vec<u8>)> = parts(&saved)
        .into_iter()
        .map(|(n, b)| {
            if n == "word/document.xml" {
                let xml = String::from_utf8(b)
                    .expect("text")
                    .replace("</w:body>", "<w:p/></w:body>");
                (n, xml.into_bytes())
            } else {
                (n, b)
            }
        })
        .collect();
    let entries: Vec<(&str, &[u8])> = edited
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let back = read(&zip(&entries));
    let (shape, opacity) = shapes(&back)[0];
    assert_eq!(opacity, 1.0);
    assert_eq!(
        shape.fills,
        vec![solid(BLUE, 50.0)],
        "the fill as the file has it"
    );
}

#[test]
fn connectors_and_line_inv_come_back_by_their_own_names() {
    let d = connectors_and_line();
    let want = vec![
        preset("bentConnector2", &[]),
        preset("bentConnector3", &[("adj1", 30000)]),
        preset("lineInv", &[]),
    ];
    let geometry = |d: &Document| -> Vec<Geometry> {
        shapes(d).iter().map(|(s, _)| s.geometry.clone()).collect()
    };
    assert_eq!(geometry(&d), want);
    let back = read(&write(&d));
    assert_eq!(geometry(&back), want);
}

#[test]
fn a_line_reads_and_writes_its_join() {
    let d = joins();
    let join = |d: &Document| -> Vec<(Join, f32)> {
        shapes(d)
            .iter()
            .map(|(s, _)| (s.stroke.join, s.stroke.miter))
            .collect()
    };
    let want = vec![(Join::Miter, 8.0), (Join::Bevel, 4.0), (Join::Round, 4.0)];
    assert_eq!(join(&d), want);
    let saved = write(&d);
    let xml = document_xml(&saved);
    assert!(
        xml.contains(r#"<a:miter lim="800000"/>"#) && xml.contains("<a:bevel/>"),
        "{xml}"
    );
    assert_eq!(join(&read(&saved)), want);
}

#[test]
fn every_preset_name_and_adjust_value_of_the_fixtures_comes_back() {
    let d = fixture_presets();
    let back = read(&write(&d));
    let geometry = |d: &Document| -> Vec<Geometry> {
        shapes(d).iter().map(|(s, _)| s.geometry.clone()).collect()
    };
    let want: Vec<Geometry> = FIXTURE_PRESETS
        .iter()
        .map(|(name, adjust)| match (*name, adjust.is_empty()) {
            ("rect", true) => Geometry::Rect,
            ("ellipse", true) => Geometry::Ellipse(ew_doc::shape::Sweep::WHOLE),
            _ => preset(name, adjust),
        })
        .collect();
    assert_eq!(geometry(&d), want);
    assert_eq!(geometry(&back), want);
}

/// The drawing changes compared with Word, a page each: a line with a mitre join and one with a bevel join, the
/// connectors by their own names, `lineInv`, and a square inside a square in one path, the inner one wound as the outer
/// and the other way; then a rounded triangle at half its opacity, which the stash gives back. Saved, it is
/// test/fixtures/word/shape-docx.docx, which the journey shape-docx-open opens.
fn word_probe() -> Document {
    let line = |join: &str| {
        format!(
            r#"<a:prstGeom prst="triangle"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="152400"><a:solidFill><a:srgbClr val="C02020"/></a:solidFill>{join}</a:ln>"#
        )
    };
    let wide = |prst: &str, gd: &str| {
        format!(
            r#"<a:prstGeom prst="{prst}"><a:avLst>{gd}</a:avLst></a:prstGeom><a:ln w="25400"><a:solidFill><a:srgbClr val="C02020"/></a:solidFill></a:ln>"#
        )
    };
    let pages = [
        drawing(1, 2 * PT100, 2 * PT100, &line(r#"<a:miter lim="800000"/>"#)),
        drawing(2, 2 * PT100, 2 * PT100, &line("<a:bevel/>")),
        drawing(3, 2 * PT100, PT100, &wide("bentConnector2", "")),
        drawing(
            4,
            2 * PT100,
            PT100,
            &wide("bentConnector3", r#"<a:gd name="adj1" fmla="val 30000"/>"#),
        ),
        drawing(5, 2 * PT100, PT100, &wide("curvedConnector4", "")),
        drawing(6, 2 * PT100, PT100, &wide("lineInv", "")),
        drawing(
            7,
            2 * PT100,
            2 * PT100,
            &format!("{}{PAINT}", squares(false)),
        ),
        drawing(
            8,
            2 * PT100,
            2 * PT100,
            &format!("{}{PAINT}", squares(true)),
        ),
    ];
    let page_break = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let mut d = read(&package(&format!("{}{page_break}", pages.join(page_break))));
    d.body
        .extend(document(vec![object(200.0, 200.0, 0.5, rounded_triangle())]).body);
    d
}

/// Prints each package these tests save, and the Word probe's, as `PROBE <name> <base64>`, and Super's outline of each
/// probe shape at its own size as `OUTLINE <page> [[x, y], ...]` a subpath, for scripts/word-ref/shape_docx.py.
///   cargo test -p ew-docx --test it shape_map::print_word_probe -- --ignored --nocapture
#[test]
#[ignore = "prints the Word probe's files"]
fn print_word_probe() {
    use base64::Engine;
    let probe = word_probe();
    for (page, o) in objects(&probe).into_iter().enumerate() {
        let InlineObject::Shape { w, h, shape, .. } = o else {
            continue;
        };
        let outline = ew_shape::outline(shape, *w, *h);
        for (pts, _) in ew_shape::flatten(&outline, 0.05) {
            let pts: Vec<[f32; 2]> = pts;
            println!("OUTLINE {} {}", page + 1, serde_json::json!(pts));
        }
    }
    let packages = [
        ("probe", write(&probe)),
        ("moved_under_source", write(&moved_under_source())),
        (
            "moved_corner",
            write(&document(vec![object(100.0, 50.0, 1.0, moved_corner())])),
        ),
        (
            "two_squares",
            write(&document(vec![object(100.0, 100.0, 1.0, two_squares())])),
        ),
        (
            "rounded_triangle",
            write(&document(vec![object(
                100.0,
                100.0,
                1.0,
                rounded_triangle(),
            )])),
        ),
        ("half_opaque", write(&half_opaque())),
        ("picture_under_colour", write(&picture_under_colour())),
        ("group", write(&group())),
        ("connectors_and_line", write(&connectors_and_line())),
        ("joins", write(&joins())),
        ("fixture_presets", write(&fixture_presets())),
    ];
    for (name, bytes) in packages {
        println!(
            "PROBE {name} {}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
    }
}

fn bind(slots: serde_json::Value) -> Bind {
    Bind::lenient(slots).expect("a binding reads")
}

#[test]
fn a_shape_with_a_binding_writes_the_same_word_file_as_without_one() {
    let plain = document(vec![object(100.0, 50.0, 1.0, painted(Geometry::Rect))]);
    let mut bound = plain.clone();
    first_shape_mut(&mut bound).fills[0].bind = bind(serde_json::json!({"color": "a1"}));
    assert_eq!(parts(&write(&bound)), parts(&write(&plain)));

    let plain = picture_under_colour();
    let mut bound = plain.clone();
    let shape = first_shape_mut(&mut bound);
    for fill in &mut shape.fills {
        fill.bind = bind(serde_json::json!({"style": "s1"}));
    }
    shape.stroke.paints[0].bind = bind(serde_json::json!({"color": "c1"}));
    let saved = write(&bound);
    assert_eq!(parts(&saved), parts(&write(&plain)));
    let [(_, kept)]: [(String, serde_json::Value); 1] =
        stashed(&saved).try_into().expect("one stashed shape");
    assert!(!kept.to_string().contains("bind"), "the stash holds {kept}");
}

// ---- the paints past linear and radial, an opacity per paint, and the picture modes ----

fn red_to_blue(kind: ew_doc::fill::GradientKind) -> Layer {
    use ew_doc::fill::{Gradient, GradientFlip};
    use ew_doc::wordart::GradStop;
    let stop = |pos: f32, color: Rgb| GradStop {
        pos,
        color: color.into(),
        transparency: 0.0,
    };
    Layer::of(Fill::Gradient(Arc::new(Gradient {
        stops: vec![stop(0.0, Rgb(255, 0, 0)), stop(100.0, Rgb(0, 0, 255))],
        kind,
        tile: None,
        rot_with_shape: true,
        flip: GradientFlip::None,
    })))
}

/// A fill of pic.png, the PNG of [`png`], as `with` sets it.
fn picture_layer(with: impl FnOnce(PictureFill) -> PictureFill) -> Layer {
    let picture = with(PictureFill::of("pic.png".to_string(), &png(), false));
    Layer::of(Fill::Picture(Arc::new(picture)))
}

/// A document of one 200 by 100 rectangle for each of `fills`, outlined, with pic.png in its media.
fn rectangles(fills: Vec<Layer>) -> Document {
    let shape = |fill: Layer| Shape {
        fills: vec![fill],
        ..painted(Geometry::Rect)
    };
    let objects = fills
        .into_iter()
        .map(|fill| object(200.0, 100.0, 1.0, shape(fill)))
        .collect();
    let mut d = document(objects);
    d.media.insert("pic.png".to_string(), Arc::new(png()));
    d
}

/// The shapes of `d` and their opacities, each picture named by its bytes, which a reopen keeps under a name of its own.
fn by_bytes(d: &Document) -> Vec<(Shape, f32)> {
    shapes(d)
        .into_iter()
        .map(|(shape, opacity)| {
            let mut shape = shape.clone();
            shape.media_mut(&mut |key| {
                *key = format!("{:?}", d.media.get(key.as_str()));
            });
            (shape, opacity)
        })
        .collect()
}

/// A 1:1 picture of own size 50 by 50 with mode `fit`.
fn square(fit: ew_doc::fill::Fit) -> Layer {
    picture_layer(|p| PictureFill {
        size: [50.0, 50.0],
        fit,
        ..p
    })
}

/// An angular and a diamond gradient, a filled and a fitted picture and a layer at half opacity have no DrawingML of their
/// own: each 200 by 100 rectangle writes Office's nearest look (ECMA-376 Part 1: `a:lin`'s `ang` in 60,000ths of a degree,
/// the rectangles' insets and `a:alpha` in thousandths of a percent) and comes back whole from the stash.
#[test]
fn each_new_paint_writes_its_nearest_look_and_reopens_equal_through_the_stash() {
    use ew_doc::fill::{Fit, GradientKind};
    let d = rectangles(vec![
        red_to_blue(GradientKind::Angular {
            angle: 30.0,
            focus: [0.0; 4],
        }),
        red_to_blue(GradientKind::Diamond {
            focus: [10.0, 20.0, 30.0, 40.0],
        }),
        square(Fit::Fill),
        square(Fit::Fit),
        Layer {
            opacity: 0.5,
            ..solid(BLUE, 0.0)
        },
    ]);
    let saved = write(&d);
    let xml = document_xml(&saved);
    for look in [
        r#"<a:lin ang="1800000"/>"#,
        r#"<a:path path="rect"><a:fillToRect l="10000" t="20000" r="30000" b="40000"/></a:path>"#,
        r#"<a:srcRect t="25000" b="25000"/><a:stretch><a:fillRect/></a:stretch>"#,
        r#"<a:srcRect/><a:stretch><a:fillRect l="25000" r="25000"/></a:stretch>"#,
        r#"<a:solidFill><a:srgbClr val="2040C0"><a:alpha val="50000"/>"#,
    ] {
        assert!(xml.contains(look), "{look} in {xml}");
    }
    assert_eq!(stashed(&saved).len(), 5, "each one is stashed");
    assert_eq!(by_bytes(&read(&saved)), by_bytes(&d));
}

/// A crop is `a:srcRect` itself: written with each inset in thousandths of a percent of the picture, it reads back as the
/// same crop with nothing in the stash.
#[test]
fn a_cropped_picture_writes_its_source_rectangle_and_reads_back_without_the_stash() {
    use ew_doc::fill::Fit;
    let d = rectangles(vec![picture_layer(|p| PictureFill {
        fit: Fit::Crop {
            rect: [10.0, 20.0, 30.0, 40.0],
        },
        ..p
    })]);
    let saved = write(&d);
    let xml = document_xml(&saved);
    assert!(
        xml.contains(r#"<a:srcRect l="10000" t="20000" r="30000" b="40000"/><a:stretch><a:fillRect/></a:stretch>"#),
        "{xml}"
    );
    assert_eq!(stashed(&saved).len(), 0);
    assert_eq!(by_bytes(&read(&saved)), by_bytes(&d));
}

/// A texture at twice its own size writes `a:tile`'s `sx` and `sy` as 200,000 (thousandths of a percent) and reads back at
/// scale 2 with nothing in the stash.
#[test]
fn a_tile_at_twice_its_size_writes_its_scale_and_reads_back_at_two() {
    let d = rectangles(vec![picture_layer(|p| PictureFill {
        tile: true,
        scale: 2.0,
        ..p
    })]);
    let saved = write(&d);
    let xml = document_xml(&saved);
    assert!(
        xml.contains(r#"<a:tile tx="0" ty="0" sx="200000" sy="200000" flip="none" algn="tl"/>"#),
        "{xml}"
    );
    assert_eq!(stashed(&saved).len(), 0);
    assert_eq!(by_bytes(&read(&saved)), by_bytes(&d));
}

/// A document takes the theme colours of a shape's DrawingML as values: a paint's as the colour it draws, an effect's as black for
/// a shadow and the default glow.
#[test]
fn a_document_shapes_theme_colours_are_read_and_written_as_values() {
    let sppr = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alpha val="40000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="bg1"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill><a:ln w="12700"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="50000"/><a:lumOff val="50000"/><a:alpha val="60000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst><a:glow rad="63500"><a:schemeClr val="accent2"><a:alpha val="40000"/></a:schemeClr></a:glow><a:outerShdw blurRad="50800" dist="38100" dir="2700000"><a:schemeClr val="accent1"><a:alpha val="40000"/></a:schemeClr></a:outerShdw></a:effectLst>"#;
    let doc = read(&package(&drawing(1, 1_270_000, 635_000, sppr)));
    assert_eq!(
        serde_json::to_value(shapes(&doc)[0].0).expect("a shape writes"),
        serde_json::json!({
            "geometry": {"type": "rect"},
            "fills": [{
                "paint": {
                    "type": "gradient",
                    "stops": [
                        {"pos": 0.0, "color": [16, 72, 98], "transparency": 60.0},
                        {"pos": 100.0, "color": [255, 255, 255], "transparency": 0.0},
                    ],
                    "kind": {"type": "linear", "angle": 90.0, "scaled": false},
                    "rotWithShape": false,
                },
                "blend": "normal",
                "hidden": false,
            }],
            "stroke": {
                "paints": [{
                    "paint": {"type": "solid", "color": [128, 128, 128], "transparency": 40.0},
                    "blend": "normal",
                    "hidden": false,
                }],
                "width": 1.0,
                "position": "center",
                "join": "round",
                "miter": 4.0,
                "cap": "flat",
                "dash": "solid",
                "start": "none",
                "end": "none",
            },
            "corners": {"radius": 0.0, "each": null, "smoothing": 0.0},
            "effects": {
                "shadow": {
                    "color": [0, 0, 0],
                    "transparency": 60.0,
                    "blur": 4.0,
                    "distance": 3.0,
                    "angle": 45.0,
                    "rotWithShape": true,
                },
                "glow": {"color": [21, 96, 130], "size": 5.0, "transparency": 60.0},
            },
        })
    );
    let xml = document_xml(&write(&doc));
    let written = &xml[xml.find("<a:gradFill").expect("a fill")..];
    let written = &written[..written.find("</wps:spPr>").expect("its end")];
    assert_eq!(
        written,
        concat!(
            r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="104862"><a:alpha val="40000"/></a:srgbClr></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
            r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="808080"><a:alpha val="60000"/></a:srgbClr></a:solidFill><a:round/></a:ln>"#,
            r#"<a:effectLst><a:glow rad="63500"><a:srgbClr val="156082"><a:alpha val="40000"/></a:srgbClr></a:glow>"#,
            r#"<a:outerShdw blurRad="50800" dist="38100" dir="2700000" algn="tl" rotWithShape="1">"#,
            r#"<a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst>"#,
        )
    );
}
