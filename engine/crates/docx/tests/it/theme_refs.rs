//! Theme colours and fonts of a Word file: read as references that draw what Word drew, and written back as Word names them.
//! Hand-written files (from the spec), none produced by Word.

use std::io::{Read, Write};

use ew_doc::props::{
    CharProps, ColorMap, ColorMod, ColorMods, FontName, FontScript, Ink, ModOp, Rgb, TextColor,
    ThemeColor, ThemeFont, ThemeSlot,
};
use ew_doc::{Document, Paragraph, para_block};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A package with `body` and, for each of `parts` (a relationship kind such as `styles` and the part's XML), `word/<kind>.xml`.
fn docx(body: &str, parts: &[(&str, String)]) -> Vec<u8> {
    let rels = |list: String| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
        )
    };
    let rel = |kind: &str, target: &str| {
        format!(r#"<Relationship Id="r-{kind}" Type="{OFFICE_REL}/{kind}" Target="{target}"/>"#)
    };
    let mut files = vec![
        (
            "_rels/.rels".to_string(),
            rels(rel("officeDocument", "word/document.xml")),
        ),
        (
            "word/document.xml".to_string(),
            format!(r#"<w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>"#),
        ),
        (
            "word/_rels/document.xml.rels".to_string(),
            rels(
                parts
                    .iter()
                    .map(|(kind, _)| rel(kind, &format!("{kind}.xml")))
                    .collect(),
            ),
        ),
    ];
    files.extend(
        parts
            .iter()
            .map(|(kind, xml)| (format!("word/{kind}.xml"), xml.clone())),
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, xml) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("a part starts");
        zip.write_all(xml.as_bytes()).expect("a part is written");
    }
    zip.finish().expect("the package closes").into_inner()
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut text = String::new();
    zip.by_name(name)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .read_to_string(&mut text)
        .expect("a text part");
    text
}

/// The theme's fonts and, with `colors`, its colours.
fn theme(colors: bool) -> String {
    let scheme: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "44546A"),
        ("lt2", "E7E6E6"),
        ("accent1", "4472C4"),
        ("accent2", "ED7D31"),
        ("accent3", "A5A5A5"),
        ("accent4", "FFC000"),
        ("accent5", "5B9BD5"),
        ("accent6", "70AD47"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ]
    .iter()
    .map(|(slot, hex)| format!(r#"<a:{slot}><a:srgbClr val="{hex}"/></a:{slot}>"#))
    .collect();
    let scheme = if colors {
        format!(r#"<a:clrScheme name="T">{scheme}</a:clrScheme>"#)
    } else {
        String::new()
    };
    format!(
        r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements>{scheme}<a:fontScheme name="T"><a:majorFont><a:latin typeface="Georgia"/><a:ea typeface="MS Gothic"/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Verdana"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="Yu Mincho"/><a:font script="Arab" typeface="Arial"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#
    )
}

fn styles(defaults: &str, styles: &str) -> String {
    format!(
        r#"<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr>{defaults}<w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{styles}</w:styles>"#
    )
}

/// Dark 1 and light 1 trade places for the text and the background.
const SWAPPED: &str = r#"<w:clrSchemeMapping w:bg1="dark1" w:t1="light1" w:bg2="light2" w:t2="dark2" w:accent1="accent1" w:accent2="accent2" w:accent3="accent3" w:accent4="accent4" w:accent5="accent5" w:accent6="accent6" w:hyperlink="hyperlink" w:followedHyperlink="followedHyperlink"/>"#;

fn settings() -> String {
    format!(
        r#"<w:settings xmlns:w="{W}"><w:themeFontLang w:val="en-US" w:eastAsia="ja-JP" w:bidi="ar-SA"/>{SWAPPED}</w:settings>"#
    )
}

/// The theme attributes of every `w:rFonts` and `w:color` in `xml`, in document order, each element's own sorted by name.
fn theme_attributes(xml: &str) -> Vec<Vec<&str>> {
    xml.split('<')
        .filter(|e| e.starts_with("w:rFonts ") || e.starts_with("w:color "))
        .map(|e| {
            let mut named: Vec<&str> = e
                .split_whitespace()
                .filter(|a| {
                    a.split('=')
                        .next()
                        .is_some_and(|n| n.to_lowercase().contains("theme"))
                })
                .map(|a| a.trim_end_matches(['/', '>']))
                .collect();
            named.sort_unstable();
            named
        })
        .filter(|named| !named.is_empty())
        .collect()
}

fn runs(d: &Document) -> Vec<&CharProps> {
    d.body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.runs.iter().map(|r| &r.props))
        .collect()
}

#[test]
fn a_themed_word_file_keeps_its_theme_attributes_through_a_save() {
    let slots = |slot: &str| {
        format!(
            r#"<w:rFonts w:asciiTheme="{slot}HAnsi" w:eastAsiaTheme="{slot}EastAsia" w:hAnsiTheme="{slot}HAnsi" w:cstheme="{slot}Bidi"/>"#
        )
    };
    let styles = styles(
        &slots("minor"),
        &format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:qFormat/><w:rPr>{}<w:color w:val="2F5496" w:themeColor="accent1" w:themeShade="BF"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:qFormat/><w:rPr><w:rFonts w:ascii="Aptos" w:hAnsi="Aptos"/><w:color w:val="0F4761"/></w:rPr></w:style><w:style w:type="table" w:styleId="Grid"><w:name w:val="Grid"/><w:tblStylePr w:type="firstRow"><w:rPr><w:color w:val="000000" w:themeColor="background1"/></w:rPr></w:tblStylePr></w:style>"#,
            slots("major")
        ),
    );
    let numbering = format!(
        r#"<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/><w:color w:val="70AD47" w:themeColor="accent6"/></w:rPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#
    );
    let run = |color: &str| {
        format!(
            r#"<w:r><w:rPr><w:color {color}/></w:rPr><w:t>{}</w:t></w:r>"#,
            color.len()
        )
    };
    let body = format!(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>{}{}{}{}</w:p>"#,
        run(r#"w:val="8EAADB" w:themeColor="accent1" w:themeTint="99""#),
        run(r#"w:val="7F7F7F" w:themeColor="dark1" w:themeTint="33" w:themeShade="80""#),
        run(r#"w:val="FFFFFF" w:themeColor="text1""#),
        run(r#"w:val="C00000""#),
    );
    let file = docx(
        &body,
        &[
            ("styles", styles),
            ("numbering", numbering),
            ("settings", settings()),
            ("theme", theme(true)),
        ],
    );
    let d = ew_docx::read(&file).expect("the file reads");
    assert!(d.styles.theme_named, "its styles name the theme");
    let scope = d.settings.theme_scope();
    let defaults = &d.styles.default_chr;
    assert_eq!(
        [
            FontScript::Latin,
            FontScript::EastAsian,
            FontScript::Complex
        ]
        .map(|s| defaults.face(s, scope)),
        [Some("Verdana"), Some("Yu Mincho"), Some("Arial")],
        "the faces Word draws the body slots in for Japanese and Arabic"
    );
    let drawn: Vec<_> = runs(&d)
        .iter()
        .map(|c| c.color.map(|c| c.ink(scope)))
        .collect();
    assert_eq!(
        drawn[1..],
        [
            Some(Ink::Rgb(Rgb(0x66, 0x66, 0x66))),
            Some(Ink::Rgb(Rgb::WHITE)),
            Some(Ink::Rgb(Rgb(0xc0, 0, 0)))
        ],
        "the tint before the shade, text 1 through the file's map, and a fixed colour"
    );

    let saved = ew_docx::write(&d).expect("the file saves");
    for name in ["word/styles.xml", "word/numbering.xml", "word/document.xml"] {
        let (before, after) = (part(&file, name), part(&saved, name));
        assert_eq!(
            theme_attributes(&after),
            theme_attributes(&before),
            "{name}"
        );
        assert!(
            !theme_attributes(&after).is_empty(),
            "{name} names the theme"
        );
    }
    let styles = part(&saved, "word/styles.xml");
    for beside in [
        r#"w:ascii="Georgia" w:hAnsi="Georgia""#,
        r#"w:eastAsia="MS Gothic""#,
        r#"w:cs="Arial""#,
        r#"w:val="2F5496""#,
    ] {
        assert!(
            styles.contains(beside),
            "{beside} beside its reference: {styles}"
        );
    }
    let again = ew_docx::read(&saved).expect("the saved file reads");
    assert_eq!(again.styles, d.styles);
    assert_eq!(again.settings, d.settings);
    assert_eq!(runs(&again), runs(&d));

    // With no theme part of its own kept, the part Super builds gives the same faces.
    let mut built = d.clone();
    built.passthrough.remove("easywriter:theme.orig");
    let back = ew_docx::read(&ew_docx::write(&built).expect("saves")).expect("reads");
    assert_eq!(back.settings.theme_scope(), scope);
}

/// The flag follows the styles alone: a reference in the text or in a list level leaves it false.
#[test]
fn only_a_style_or_the_defaults_make_a_file_name_the_theme() {
    let accent = r#"<w:color w:val="000000" w:themeColor="accent1"/>"#;
    let file = |defaults: &str, style: &str, run: &str| {
        let body = format!("<w:p><w:r><w:rPr>{run}</w:rPr><w:t>x</w:t></w:r></w:p>");
        let parts = [("styles", styles(defaults, style)), ("theme", theme(true))];
        ew_docx::read(&docx(&body, &parts)).expect("reads")
    };
    let region = format!(
        r#"<w:style w:type="table" w:styleId="Grid"><w:name w:val="Grid"/><w:tblStylePr w:type="neCell"><w:rPr>{accent}</w:rPr></w:tblStylePr></w:style>"#
    );
    assert!(file(accent, "", "").styles.theme_named, "the defaults");
    assert!(
        file("", &region, "").styles.theme_named,
        "a table style's part"
    );
    let run_only = file("", "", accent);
    assert!(!run_only.styles.theme_named, "a run alone");
    assert!(
        matches!(runs(&run_only)[0].color, Some(TextColor::Theme(_))),
        "which is a reference all the same"
    );
}

#[test]
fn a_theme_colour_with_no_theme_colours_reads_as_its_value() {
    let body = r#"<w:p><w:r><w:rPr><w:color w:val="00FF00" w:themeColor="accent1" w:themeShade="BF"/></w:rPr><w:t>a</w:t></w:r></w:p>"#;
    let d = ew_docx::read(&docx(body, &[("theme", theme(false))])).expect("reads");
    assert_eq!(
        d.settings.major_font, "Georgia",
        "the theme part itself reads"
    );
    assert_eq!(runs(&d)[0].color, Some(TextColor::Rgb(Rgb(0, 0xff, 0))));
}

#[test]
fn a_theme_font_with_no_theme_part_draws_the_face_it_drew_before() {
    let body = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/></w:rPr><w:t>a</w:t></w:r></w:p>"#;
    let d = ew_docx::read(&docx(body, &[])).expect("reads");
    let run = runs(&d)[0];
    assert_eq!(run.font, Some(FontName::Theme(ThemeFont::Minor)));
    let drawn = d.styles.resolve_char(d.settings.theme_scope(), None, run);
    assert_eq!(drawn.font, "Aptos");
}

/// Black text under each list of transforms, with the drawn colour and the bytes worked by hand.
#[test]
fn each_transform_list_is_written_as_word_can_hold_it() {
    use ModOp::{LumMod, LumOff, SatMod, WordShade, WordTint};
    let cases: [(&[(ModOp, i32)], &str); 13] = [
        (&[], r#"w:val="000000" w:themeColor="text1""#),
        (
            &[(WordTint, 0x99)],
            r#"w:val="666666" w:themeColor="text1" w:themeTint="99""#,
        ),
        (
            &[(WordShade, 0x0a)],
            r#"w:val="000000" w:themeColor="text1" w:themeShade="0A""#,
        ),
        (
            &[(WordTint, 0x33), (WordShade, 0x80)],
            r#"w:val="666666" w:themeColor="text1" w:themeTint="33" w:themeShade="80""#,
        ),
        (
            &[(LumMod, 40_000), (LumOff, 60_000)],
            r#"w:val="999999" w:themeColor="text1" w:themeTint="66""#,
        ),
        (
            &[(LumMod, 0), (LumOff, 100_000)],
            r#"w:val="FFFFFF" w:themeColor="text1" w:themeTint="00""#,
        ),
        (
            &[(LumMod, 75_000)],
            r#"w:val="000000" w:themeColor="text1" w:themeShade="BF""#,
        ),
        (
            &[(LumMod, 50_000)],
            r#"w:val="000000" w:themeColor="text1" w:themeShade="80""#,
        ),
        // Word applies the tint first and holds no more than the two bytes.
        (&[(WordShade, 0x80), (WordTint, 0x33)], r#"w:val="CCCCCC""#),
        (&[(LumMod, 50_000), (LumOff, 40_000)], r#"w:val="666666""#),
        (&[(LumMod, 110_000)], r#"w:val="000000""#),
        (&[(LumMod, 110_000), (LumOff, -10_000)], r#"w:val="000000""#),
        (&[(SatMod, 120_000)], r#"w:val="000000""#),
    ];
    for (list, written) in cases {
        let mut mods = ColorMods::default();
        for (op, val) in list {
            mods.push(ColorMod { op: *op, val: *val })
                .expect("six at most");
        }
        let color = TextColor::Theme(ThemeColor {
            slot: ThemeSlot::Tx1,
            mods,
        });
        let mut d = Document::new();
        d.body.clear();
        d.body.push(para_block(Paragraph::with_text(
            "x",
            CharProps {
                color: Some(color),
                ..CharProps::default()
            },
        )));
        let xml = part(&ew_docx::write(&d).expect("writes"), "word/document.xml");
        assert!(
            xml.contains(&format!("<w:color {written}/>")),
            "{list:?} as {written}: {xml}"
        );
    }
}

#[test]
fn one_colour_mapping_is_written_with_and_without_a_kept_settings_part() {
    let d = ew_docx::read(&docx("<w:p/>", &[("settings", settings())])).expect("reads");
    assert_eq!(
        Some(d.settings.color_map),
        ColorMap::of([0, 1, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11]),
        "in the map's own order: background 1 first"
    );
    let mut built = d.clone();
    built.passthrough.remove("easywriter:settings.orig");
    for (doc, how) in [(&d, "the kept part's"), (&built, "a built part's")] {
        let saved = ew_docx::write(doc).expect("writes");
        let xml = part(&saved, "word/settings.xml");
        assert_eq!(
            xml.matches("<w:clrSchemeMapping").count(),
            1,
            "{how}: {xml}"
        );
        assert!(xml.contains(SWAPPED), "{how}: {xml}");
        let back = ew_docx::read(&saved).expect("reads");
        assert_eq!(back.settings.color_map, d.settings.color_map, "{how}");
    }
    let xml = part(
        &ew_docx::write(&Document::new()).expect("writes"),
        "word/settings.xml",
    );
    assert!(
        !xml.contains("clrSchemeMapping"),
        "the default map is not written: {xml}"
    );
}
