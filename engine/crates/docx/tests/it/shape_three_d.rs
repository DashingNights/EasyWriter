//! A Word shape's or picture's 3-D format (`a:scene3d` and `a:sp3d` in its `spPr`) survives a read and a write.

use std::io::{Read, Write};
use std::sync::Arc;

use ew_doc::Document;
use ew_doc::effects::{Bevel, BevelKind, Rotation3d, ShapeEffects};
use ew_doc::para::InlineObject;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn document_xml(bytes: &[u8]) -> String {
    part(bytes, "word/document.xml")
}

#[test]
fn a_shapes_3d_format_survives_a_save() {
    let body = r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1828800" cy="914400"/><wp:docPr id="1" name="Cube"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:scene3d><a:camera prst="isometricOffAxis1Right"/><a:lightRig rig="balanced" dir="tl"/></a:scene3d><a:sp3d extrusionH="76200" contourW="12700" prstMaterial="metal"><a:extrusionClr><a:srgbClr val="FF0000"/></a:extrusionClr></a:sp3d></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><w:body>{body}</w:body></w:document>"#
    );
    let d = ew_docx::read(&zip(&[
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
    ]))
    .unwrap();
    let xml = document_xml(&ew_docx::write(&d).unwrap());
    assert!(xml.contains("<wps:wsp"), "the shape is written back: {xml}");
    let lost: Vec<&str> = [
        r#"prst="isometricOffAxis1Right""#,
        r#"rig="balanced""#,
        r#"dir="tl""#,
        r#"extrusionH="76200""#,
        r#"contourW="12700""#,
        r#"prstMaterial="metal""#,
        r#"<a:extrusionClr><a:srgbClr val="FF0000"/>"#,
    ]
    .into_iter()
    .filter(|value| !xml.contains(value))
    .collect();
    assert!(
        lost.is_empty(),
        "a save keeps a shape's 3-D format; lost: {lost:?}"
    );
}

/// A 1 by 1 px PNG.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 255, 255, 63, 0, 5,
    254, 2, 254, 167, 53, 129, 132, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// A picture's 3-D format with a light rig, a depth, a material, a top bevel and a contour colour of its own.
const TP: &str = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="balanced" dir="tl"/></a:scene3d><a:sp3d extrusionH="38100" prstMaterial="plastic"><a:bevelT w="63500" h="25400" prst="angle"/><a:contourClr><a:srgbClr val="00B050"/></a:contourClr></a:sp3d>"#;

/// A package whose only paragraph holds a picture with [`TP`] in its `pic:spPr`.
fn picture_docx() -> Vec<u8> {
    picture_docx_with(r#"<a:blip r:embed="rId2"/>"#, TP)
}

/// A package whose only paragraph holds a picture whose `a:blip` is `blip` and whose `pic:spPr` ends with `look`.
fn picture_docx_with(blip: &str, look: &str) -> Vec<u8> {
    let drawing = format!(
        r#"<w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><wp:docPr id="2" name="Picture"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="2" name="Picture"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>{blip}<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{look}</pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#
    );
    png_docx(&drawing)
}

/// A package whose only paragraph holds `drawing`, a `w:drawing`, with `rId2` an image at `media/p.png` holding
/// [`PNG`].
fn png_docx(drawing: &str) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><w:body><w:p><w:r>{drawing}</w:r></w:p></w:body></w:document>"#
    );
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/p.png"/></Relationships>"#;
    zip(&[
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/p.png", PNG),
    ])
}

fn lost<'a>(xml: &str, want: &[&'a str]) -> Vec<&'a str> {
    want.iter().copied().filter(|v| !xml.contains(v)).collect()
}

#[test]
fn a_picture_keeps_its_own_light_rig_and_depth() {
    let d = ew_docx::read(&picture_docx()).unwrap();
    let xml = document_xml(&ew_docx::write(&d).unwrap());
    assert!(
        xml.contains("<pic:pic"),
        "the picture is written back: {xml}"
    );
    let lost = lost(
        &xml,
        &[
            r#"rig="balanced""#,
            r#"dir="tl""#,
            r#"extrusionH="38100""#,
            r#"prstMaterial="plastic""#,
            r#"prst="angle""#,
            r#"val="00B050""#,
        ],
    );
    assert!(
        lost.is_empty(),
        "a save keeps a picture's own 3-D format; lost: {lost:?}"
    );
    assert!(
        !xml.contains(r#"rig="threePt""#),
        "Word's three-point light is not written over the file's own: {xml}"
    );
}

fn picture_fx(d: &mut Document, f: impl Fn(&mut ShapeEffects)) {
    d.objects_mut(&|o| matches!(o, InlineObject::Image { .. }), &mut |o| {
        if let Some(float) = o.float_mut() {
            f(&mut float.fx);
        }
    });
}

#[test]
fn a_changed_bevel_or_rotation_is_written_over_the_kept_one() {
    let mut d = ew_docx::read(&picture_docx()).unwrap();
    picture_fx(&mut d, |fx| {
        fx.bevel = Some(Bevel {
            kind: BevelKind::Circle,
            width: 10.0,
            height: 10.0,
        })
    });
    let xml = document_xml(&ew_docx::write(&d).unwrap());
    let bevel = xml
        .split("<a:bevelT ")
        .nth(1)
        .and_then(|b| b.split("/>").next())
        .unwrap_or_default();
    assert!(
        bevel.contains(r#"prst="circle""#) && bevel.contains(r#"w="127000""#),
        "the changed bevel is written: {xml}"
    );
    assert!(
        !xml.contains(r#"prst="angle""#),
        "the file's bevel is not written beside the changed one: {xml}"
    );
    let stays = [
        r#"extrusionH="38100""#,
        r#"prstMaterial="plastic""#,
        r#"rig="balanced""#,
        r#"val="00B050""#,
    ];
    let gone = lost(&xml, &stays);
    assert!(
        gone.is_empty(),
        "a changed bevel keeps the rest; lost: {gone:?}"
    );

    let rot = Rotation3d {
        x: 20.0,
        y: 10.0,
        z: 0.0,
        fov: 0.0,
    };
    picture_fx(&mut d, |fx| fx.rotation = Some(rot));
    let xml = document_xml(&ew_docx::write(&d).unwrap());
    let mut w = ew_docx::drawingml::W::default();
    ew_docx::drawingml::write_three_d(
        &mut w,
        &ShapeEffects {
            rotation: Some(rot),
            ..Default::default()
        },
    );
    let at = w.s.find("<a:camera").expect("three_d writes a camera");
    let camera = match w.s[at..].find("</a:camera>") {
        Some(end) => &w.s[at..at + end + "</a:camera>".len()],
        None => &w.s[at..at + w.s[at..].find("/>").expect("an empty camera") + 2],
    };
    assert!(
        xml.contains(camera),
        "the changed rotation's camera {camera} is written: {xml}"
    );
    assert_eq!(
        xml.matches("<a:camera").count(),
        1,
        "the changed rotation's camera replaces the file's: {xml}"
    );
    assert!(
        xml.contains(r#"rig="balanced""#),
        "a changed rotation keeps the file's light rig: {xml}"
    );

    picture_fx(&mut d, |fx| fx.bevel = None);
    let xml = document_xml(&ew_docx::write(&d).unwrap());
    assert!(
        !xml.contains("<a:bevelT"),
        "a bevel taken off is not written: {xml}"
    );
    assert!(
        xml.contains(r#"extrusionH="38100""#),
        "taking the bevel off keeps the depth: {xml}"
    );
}

/// The shape of `a_shapes_3d_format_survives_a_save`, a cube in metal with a red extrusion, as its `a:graphic`.
const CUBE: &str = r#"<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:scene3d><a:camera prst="isometricOffAxis1Right"/><a:lightRig rig="balanced" dir="tl"/></a:scene3d><a:sp3d extrusionH="76200" contourW="12700" prstMaterial="metal"><a:extrusionClr><a:srgbClr val="FF0000"/></a:extrusionClr></a:sp3d></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic>"#;

/// A package Word opens whose only paragraph holds `drawing`, a `w:drawing`.
fn shape_docx(drawing: &str) -> Vec<u8> {
    let types = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><w:body><w:p><w:r>{drawing}</w:r></w:p></w:body></w:document>"#
    );
    zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
    ])
}

#[test]
fn kept_text_that_is_not_a_3d_element_is_left_out() {
    let inline = format!(
        r#"<w:drawing><wp:inline><wp:extent cx="1828800" cy="914400"/><wp:docPr id="1" name="Cube"/>{CUBE}</wp:inline></w:drawing>"#
    );
    let mut d = ew_docx::read(&shape_docx(&inline)).unwrap();
    d.objects_mut(&|o| matches!(o, InlineObject::Shape { .. }), &mut |o| {
        if let Some(kept) = o.float_mut().and_then(|f| f.kept_look.as_mut()) {
            Arc::make_mut(kept).xml = vec![
                "<a:scene3d><a:camera".into(),
                "<w:p/>".into(),
                r#"<a:sp3d extrusionH="76200"/>"#.into(),
            ];
        }
    });
    let written = ew_docx::write(&d).unwrap();
    let xml = document_xml(&written);
    assert_eq!(
        xml.matches(r#"extrusionH="76200""#).count(),
        1,
        "the kept a:sp3d is written once: {xml}"
    );
    let drawing = &xml[xml.find("<w:drawing>").expect("the shape is written")
        ..xml.find("</w:drawing>").expect("its drawing closes")];
    assert!(
        !drawing.contains("<w:p/>") && !drawing.contains("<a:camera"),
        "kept text that is no whole 3-D element is left out: {drawing}"
    );
    assert!(
        ew_docx::read(&written).is_ok(),
        "the written package reads back"
    );
}

/// What Word writes in a shape's `wps:spPr` for its hidden fill and hidden line: each an `a14` element in an `a:ext`,
/// declaring its own prefix.
const HIDDEN: &str = r#"<a:extLst><a:ext uri="{909E8E84-426E-40DD-AFC4-6F175D3DCCD1}"><a14:hiddenFill xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a14:hiddenFill></a:ext><a:ext uri="{91240B29-F687-4F45-9708-019B960494DF}"><a14:hiddenLine xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a14:hiddenLine></a:ext></a:extLst>"#;

#[test]
fn word_s_a14_extensions_in_a_shape_s_properties_survive_a_save() {
    let inline = format!(
        r#"<w:drawing><wp:inline><wp:extent cx="1828800" cy="914400"/><wp:docPr id="1" name="Box"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>{HIDDEN}</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing>"#
    );
    let d = ew_docx::read(&shape_docx(&inline)).unwrap();
    let written = ew_docx::write(&d).unwrap();
    let xml = document_xml(&written);
    let want = HIDDEN.replace(
        r#" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main""#,
        "",
    );
    assert_eq!(
        xml.matches(want.as_str()).count(),
        1,
        "a save keeps Word's a14 extensions in the shape's properties: {xml}"
    );
    let root = ew_docx::drawingml::parse_ns(xml.as_bytes(), &[]).unwrap();
    for name in ["a14:hiddenFill", "a14:hiddenLine"] {
        assert!(
            root.find(name).is_some(),
            "{name} is written in the a14 namespace: {xml}"
        );
    }
}

/// A shape's hidden picture fill and hidden line as Word writes them in its `wps:spPr`.
const HIDDEN_PICTURE: &str = r#"<a:extLst><a:ext uri="{909E8E84-426E-40DD-AFC4-6F175D3DCCD1}"><a14:hiddenFill xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId7"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill></a14:hiddenFill></a:ext><a:ext uri="{91240B29-F687-4F45-9708-019B960494DF}"><a14:hiddenLine xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a14:hiddenLine></a:ext></a:extLst>"#;

#[test]
fn a_kept_extension_names_no_relationship_the_saved_package_lacks() {
    let drawing = format!(
        r#"<w:drawing><wp:inline><wp:extent cx="1828800" cy="914400"/><wp:docPr id="1" name="Box"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/>{HIDDEN_PICTURE}</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing>"#
    );
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:r>{drawing}</w:r></w:p></w:body></w:document>"#
    );
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/p.png"/></Relationships>"#;
    let package = zip(&[
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/p.png", PNG),
    ]);
    let read = ew_docx::read(&package).unwrap();
    let mut stored = ew_docx::read(&package).unwrap();
    stored.objects_mut(&|o| matches!(o, InlineObject::Shape { .. }), &mut |o| {
        if let Some(kept) = o.float_mut().and_then(|f| f.kept_look.as_mut()) {
            Arc::make_mut(kept).xml = vec![HIDDEN_PICTURE.replace(
                r#" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main""#,
                "",
            )];
        }
    });
    for (case, d) in [("read", &read), ("stored", &stored)] {
        let written = ew_docx::write(d).unwrap();
        let xml = document_xml(&written);
        let rels = part(&written, "word/_rels/document.xml.rels");
        assert!(
            xml.contains("<a14:hiddenLine"),
            "{case}: the hidden line is kept: {xml}"
        );
        let mut missing = Vec::new();
        for attr in [r#" r:embed=""#, r#" r:id=""#] {
            for (at, _) in xml.match_indices(attr) {
                let value = &xml[at + attr.len()..];
                let id = &value[..value.find('"').expect("the attribute's value closes")];
                if !rels.contains(&format!(r#"Id="{id}""#)) {
                    missing.push(id);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "{case}: every relationship the saved document names is in its rels; missing {missing:?}: {xml}\n{rels}"
        );
    }
}

/// What Word writes in a picture's `a:blip`: its local DPI mark, an `a14` element in an `a:ext`, declaring its own prefix.
const LOCAL_DPI: &str = r#"<a:extLst><a:ext uri="{28A0092B-C50C-407E-A947-70E740481C1C}"><a14:useLocalDpi xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" val="0"/></a:ext></a:extLst>"#;

#[test]
fn word_s_local_dpi_mark_on_a_picture_survives_a_save() {
    let want =
        r#"<a:ext uri="{28A0092B-C50C-407E-A947-70E740481C1C}"><a14:useLocalDpi val="0"/></a:ext>"#;
    let between = |xml: &str, open: &str, close: &str| -> String {
        let start = xml
            .find(open)
            .unwrap_or_else(|| panic!("{open} missing: {xml}"));
        let end = xml
            .find(close)
            .unwrap_or_else(|| panic!("{close} missing: {xml}"))
            + close.len();
        xml[start..end].to_string()
    };
    for look in ["", TP] {
        let read = ew_docx::read(&picture_docx_with(
            &format!(r#"<a:blip r:embed="rId2">{LOCAL_DPI}</a:blip>"#),
            look,
        ))
        .unwrap();
        let written = ew_docx::write(&read).unwrap();
        let xml = document_xml(&written);
        let fill = between(&xml, "<pic:blipFill", "</pic:blipFill>");
        let sp = between(&xml, "<pic:spPr", "</pic:spPr>");
        assert_eq!(
            fill.matches(want).count(),
            1,
            "a save keeps the picture's local DPI mark in its blip (look {look:?}): {xml}"
        );
        assert!(
            !sp.contains("useLocalDpi"),
            "the mark is not written in the picture's properties: {xml}"
        );
        let root =
            ew_docx::drawingml::parse_ns(xml.as_bytes(), &[]).expect("the saved document parses");
        assert!(
            root.find("a14:useLocalDpi").is_some(),
            "the mark is written in the a14 namespace: {xml}"
        );
        let again = document_xml(&ew_docx::write(&ew_docx::read(&written).unwrap()).unwrap());
        assert_eq!(
            again.matches(want).count(),
            1,
            "a second save keeps it once: {again}"
        );
        if look == TP {
            assert!(
                xml.contains(r#"prstMaterial="plastic""#),
                "the kept 3-D format stays beside the mark: {xml}"
            );
        }
    }
}

#[test]
fn a_local_dpi_extension_that_names_a_relationship_is_not_kept() {
    let blip = r#"<a:blip r:embed="rId2"><a:extLst><a:ext uri="{28A0092B-C50C-407E-A947-70E740481C1C}"><a:blip r:embed="rId9"/></a:ext></a:extLst></a:blip>"#;
    let read = ew_docx::read(&picture_docx_with(blip, "")).unwrap();
    let xml = document_xml(&ew_docx::write(&read).unwrap());
    assert!(
        !xml.contains("{28A0092B-C50C-407E-A947-70E740481C1C}"),
        "an extension naming a relationship the saved package lacks is not written: {xml}"
    );
}

#[test]
fn word_s_local_dpi_mark_on_a_shape_s_picture_fill_survives_a_save() {
    let want =
        r#"<a:ext uri="{28A0092B-C50C-407E-A947-70E740481C1C}"><a14:useLocalDpi val="0"/></a:ext>"#;
    let drawing = format!(
        r#"<w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><wp:docPr id="1" name="Rectangle 1"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId2">{LOCAL_DPI}</a:blip><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing>"#
    );
    let written = ew_docx::write(&ew_docx::read(&png_docx(&drawing)).unwrap()).unwrap();
    let xml = document_xml(&written);
    let start = xml
        .find("<a:blipFill")
        .expect("the shape's picture fill is written");
    let len = xml[start..]
        .find("</a:blipFill>")
        .expect("the picture fill is closed");
    assert_eq!(
        xml[start..start + len].matches(want).count(),
        1,
        "a save keeps the local DPI mark in the shape's picture fill: {xml}"
    );
    assert_eq!(
        xml.matches("useLocalDpi").count(),
        1,
        "the mark is written once, in the fill's blip: {xml}"
    );
    let again = document_xml(&ew_docx::write(&ew_docx::read(&written).unwrap()).unwrap());
    assert_eq!(
        again.matches(want).count(),
        1,
        "a second save keeps it once: {again}"
    );
}

/// The Word check of what Super writes for a floating shape's 3-D format: with `SUPER_THREE_D_PROBE` naming a folder, writes
/// there `word.docx`, the shape of `a_shapes_3d_format_survives_a_save` in a `wp:anchor` (so Word lists it in `Shapes`), and
/// `super.docx`, Super's read and write of it, for scripts/word-ref/three-d.ps1 to open in Word. Run with `--ignored`.
#[test]
#[ignore = "a Word probe: writes its files for scripts/word-ref/three-d.ps1"]
fn word_probe_of_a_kept_3d_shape() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("SUPER_THREE_D_PROBE")
            .expect("SUPER_THREE_D_PROBE names the folder the probe's files go to"),
    );
    let anchor = format!(
        r#"<w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1828800" cy="914400"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/><wp:docPr id="1" name="Cube"/><wp:cNvGraphicFramePr/>{CUBE}</wp:anchor></w:drawing>"#
    );
    let word = shape_docx(&anchor);
    std::fs::write(dir.join("word.docx"), &word).unwrap();
    let d = ew_docx::read(&word).unwrap();
    std::fs::write(dir.join("super.docx"), ew_docx::write(&d).unwrap()).unwrap();
}
