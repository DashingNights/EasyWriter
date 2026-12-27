//! Settings a save used to drop: `word/settings.xml` is merged into the file's original, so
//! settings the model doesn't hold (compatibility options, rsids, document variables, proofing
//! state, "remove personal information"…) survive, and owned ones follow the model. Hand-written
//! fixtures (from the spec), no files produced by Word.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::Arc;

use ew_doc::effects::{Shadow, ShapeEffects};
use ew_doc::para::InlineObject;
use ew_doc::props::Rgb;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        assert!(
            out.insert(f.name().to_string(), b).is_none(),
            "duplicate part {}",
            f.name()
        );
    }
    out
}

fn text(files: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(
        files
            .get(name)
            .unwrap_or_else(|| panic!("no {name} in {:?}", files.keys()))
            .clone(),
    )
    .unwrap()
}

fn rels(list: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (id, ty, target) in list {
        s.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{ty}" Target="{target}"/>"#
        ));
    }
    s.push_str("</Relationships>");
    s.into_bytes()
}

/// A package: `body`, document relationships, root relationships after the main document's,
/// and extra parts.
fn package(
    body: &str,
    doc_rels: &[(&str, &str, &str)],
    root_rels: &[(&str, &str, &str)],
    extra: &[(&str, &str)],
) -> Vec<u8> {
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R_NS}" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:body>{body}</w:body></w:document>"#
    );
    let mut root = vec![(
        "rIdMain",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
        "word/document.xml",
    )];
    root.extend_from_slice(root_rels);
    let mut entries: Vec<(&str, Vec<u8>)> = vec![
        ("_rels/.rels", rels(&root)),
        ("word/document.xml", doc.into_bytes()),
        ("word/_rels/document.xml.rels", rels(doc_rels)),
    ];
    for (p, c) in extra {
        entries.push((p, c.as_bytes().to_vec()));
    }
    zip(&entries)
}

fn save(doc: &ew_doc::Document) -> BTreeMap<String, Vec<u8>> {
    unzip(&ew_docx::write(doc).expect("write"))
}

const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" mc:Ignorable="w14 w15"><w:zoom w:percent="120"/><w:removePersonalInformation/><w:removeDateAndTime/><w:proofState w:spelling="clean" w:grammar="clean"/><w:mailMerge><w:mainDocumentType w:val="formLetters"/><w:dataSource r:id="rId9"/></w:mailMerge><w:trackRevisions/><w:defaultTabStop w:val="708"/><w:hyphenationZone w:val="425"/><w:characterSpacingControl w:val="doNotCompress"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/><w:compatSetting w:name="overrideTableStyleFontSizeAndJustification" w:uri="http://schemas.microsoft.com/office/word" w:val="1"/><w:compatSetting w:name="enableOpenTypeFeatures" w:uri="http://schemas.microsoft.com/office/word" w:val="1"/></w:compat><w:docVars><w:docVar w:name="ClauseSet" w:val="B"/></w:docVars><w:rsids><w:rsidRoot w:val="00A1B2C3"/><w:rsid w:val="00A1B2C3"/></w:rsids><m:mathPr><m:mathFont m:val="Cambria Math"/><m:smallFrac m:val="0"/></m:mathPr><w:themeFontLang w:val="pl-PL"/><w:decimalSymbol w:val=","/><w:listSeparator w:val=";"/><w14:docId w14:val="1A2B3C4D"/></w:settings>"#;

fn with_settings(settings: &str) -> Vec<u8> {
    package(
        "<w:p><w:r><w:t>Text</w:t></w:r></w:p>",
        &[("rId1", &format!("{REL}/settings"), "settings.xml")],
        &[],
        &[("word/settings.xml", settings)],
    )
}

fn pos(s: &str, needle: &str) -> usize {
    s.find(needle)
        .unwrap_or_else(|| panic!("{needle} missing from {s}"))
}

#[test]
fn unmodelled_settings_survive_a_save_and_owned_ones_follow_the_model() {
    let mut doc = ew_docx::read(&with_settings(SETTINGS)).unwrap();
    assert!(doc.settings.track_changes);
    doc.settings.track_changes = false;
    let files = save(&doc);
    let s = text(&files, "word/settings.xml");
    // Kept byte for byte: everything the model doesn't hold, the original root and zoom.
    for kept in [
        r#"<w:zoom w:percent="120"/>"#,
        r#"<w:proofState w:spelling="clean" w:grammar="clean"/>"#,
        r#"w:name="overrideTableStyleFontSizeAndJustification""#,
        r#"w:name="enableOpenTypeFeatures""#,
        r#"<w:docVar w:name="ClauseSet" w:val="B"/>"#,
        r#"<w:rsidRoot w:val="00A1B2C3"/>"#,
        r#"<m:mathFont m:val="Cambria Math"/>"#,
        r#"<w:themeFontLang w:val="pl-PL"/>"#,
        r#"<w:decimalSymbol w:val=","/>"#,
        r#"<w:listSeparator w:val=";"/>"#,
        r#"<w14:docId w14:val="1A2B3C4D"/>"#,
        r#"mc:Ignorable="w14 w15""#,
    ] {
        assert!(s.contains(kept), "{kept} lost: {s}");
    }
    // Owned: Track Changes was turned off; one compatibility mode; the mail merge is the model's, written without its source
    // (a relationship that isn't carried) rather than left dangling.
    assert!(!s.contains("trackRevisions"), "{s}");
    assert_eq!(s.matches("compatibilityMode").count(), 1, "{s}");
    assert!(s.contains(r#"<w:mailMerge><w:mainDocumentType w:val="formLetters"/><w:dataType w:val="textFile"/></w:mailMerge>"#) && !s.contains("rId9"), "{s}");
    // The privacy options are the model's (#1062): written once each, and gone when turned off.
    assert_eq!(s.matches("removePersonalInformation").count(), 1, "{s}");
    assert_eq!(s.matches("removeDateAndTime").count(), 1, "{s}");
    // CT_Settings order holds for kept and owned children.
    assert!(pos(&s, "removePersonalInformation") < pos(&s, "defaultTabStop"));
    assert!(pos(&s, "defaultTabStop") < pos(&s, "<w:compat>"));
    assert!(pos(&s, "<w:compat>") < pos(&s, "<w:rsids>"));
    // Turning Track Changes back on inserts it at its place.
    doc.settings.track_changes = true;
    let s = text(&save(&doc), "word/settings.xml");
    assert!(
        pos(&s, "proofState") < pos(&s, "<w:trackRevisions/>")
            && pos(&s, "<w:trackRevisions/>") < pos(&s, "defaultTabStop"),
        "{s}"
    );
    let mut private = doc.clone();
    private.settings.remove_personal_info = false;
    private.settings.remove_date_time = false;
    let p = text(&save(&private), "word/settings.xml");
    assert!(
        !p.contains("removePersonalInformation") && !p.contains("removeDateAndTime"),
        "{p}"
    );
    // A second generation is identical.
    let again = ew_docx::read(&ew_docx::write(&doc).unwrap()).unwrap();
    assert_eq!(text(&save(&again), "word/settings.xml"), s);
}

/// The proofing marks and the compatibility switches the model holds are what a merged save writes: a switch turned off leaves
/// the file's part, one turned on goes in at its CT_Compat place, and the file's other compatibility settings stay.
#[test]
fn the_proofing_and_compat_switches_follow_the_model_through_a_merged_save() {
    let part = SETTINGS
        .replace(
            "<w:removeDateAndTime/>",
            "<w:removeDateAndTime/><w:hideSpellingErrors/>",
        )
        .replace("<w:compat>", "<w:compat><w:doNotExpandShiftReturn/>");
    let mut doc = ew_docx::read(&with_settings(&part)).unwrap();
    let s = &doc.settings;
    assert_eq!(
        (
            s.hide_spelling_errors,
            s.hide_grammatical_errors,
            s.do_not_expand_shift_return
        ),
        (true, false, true),
        "read from the part"
    );
    doc.settings.do_not_expand_shift_return = false;
    doc.settings.sum_paragraph_spacing = true;
    let s = text(&save(&doc), "word/settings.xml");
    assert!(
        !s.contains("doNotExpandShiftReturn"),
        "the switch the model turned off is gone: {s}"
    );
    assert_eq!(
        s.matches("<w:doNotUseHTMLParagraphAutoSpacing/>").count(),
        1,
        "the switch the model turned on is written once: {s}"
    );
    assert!(
        pos(&s, "<w:doNotUseHTMLParagraphAutoSpacing/>") < pos(&s, "<w:compatSetting"),
        "the switch comes before the compatSettings: {s}"
    );
    for kept in [
        r#"w:name="overrideTableStyleFontSizeAndJustification""#,
        r#"w:name="enableOpenTypeFeatures""#,
    ] {
        assert!(s.contains(kept), "{kept} kept: {s}");
    }
    assert_eq!(
        s.matches("compatibilityMode").count(),
        1,
        "one compatibility mode: {s}"
    );
    doc.settings.hide_spelling_errors = false;
    doc.settings.hide_grammatical_errors = true;
    let saved = ew_docx::write(&doc).expect("write");
    let s = text(&unzip(&saved), "word/settings.xml");
    assert!(
        !s.contains("hideSpellingErrors"),
        "spelling marks shown again: {s}"
    );
    assert_eq!(
        s.matches("<w:hideGrammaticalErrors/>").count(),
        1,
        "grammar marks hidden once: {s}"
    );
    assert!(
        pos(&s, "<w:hideGrammaticalErrors/>") < pos(&s, "<w:proofState"),
        "CT_Settings' order: {s}"
    );
    let back = ew_docx::read(&saved).unwrap().settings;
    assert_eq!(
        (
            back.hide_spelling_errors,
            back.hide_grammatical_errors,
            back.do_not_expand_shift_return,
            back.sum_paragraph_spacing
        ),
        (false, true, false, true),
        "read back as the test set them"
    );
    let mut new = ew_doc::Document::new();
    new.settings.hide_spelling_errors = true;
    new.settings.hide_grammatical_errors = true;
    let s = text(&save(&new), "word/settings.xml");
    assert!(
        s.contains("<w:hideSpellingErrors/><w:hideGrammaticalErrors/>"),
        "a new document writes both in order: {s}"
    );
}

#[test]
fn settings_written_by_easywriter_keep_no_original() {
    let doc = ew_doc::Document::new();
    let back = ew_docx::read(&ew_docx::write(&doc).unwrap()).unwrap();
    assert!(
        !back.passthrough.contains_key("easywriter:settings.orig"),
        "{:?}",
        back.passthrough.keys()
    );
    assert_eq!(
        text(&save(&back), "word/settings.xml"),
        text(&save(&doc), "word/settings.xml")
    );
}

/// A theme part as Word writes it (word-saved.docx's Office theme, cut to two script fonts a font and two gradient stops a
/// gradient: system colours, a format scheme of its own, line object defaults and its theme family), on one line.
const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="0E2841"/></a:dk2><a:lt2><a:srgbClr val="E8E8E8"/></a:lt2><a:accent1><a:srgbClr val="156082"/></a:accent1><a:accent2><a:srgbClr val="E97132"/></a:accent2><a:accent3><a:srgbClr val="196B24"/></a:accent3><a:accent4><a:srgbClr val="0F9ED5"/></a:accent4><a:accent5><a:srgbClr val="A02B93"/></a:accent5><a:accent6><a:srgbClr val="4EA72E"/></a:accent6><a:hlink><a:srgbClr val="467886"/></a:hlink><a:folHlink><a:srgbClr val="96607D"/></a:folHlink></a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Aptos Display" panose="02110004020202020204"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="游ゴシック Light"/><a:font script="Hans" typeface="等线 Light"/></a:majorFont><a:minorFont><a:latin typeface="Aptos" panose="02110004020202020204"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="游明朝"/><a:font script="Hans" typeface="等线"/></a:minorFont></a:fontScheme><a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="67000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:tint val="81000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="94000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:shade val="78000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill></a:fillStyleLst><a:lnStyleLst><a:ln w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln><a:ln w="19050" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln><a:ln w="25400" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst><a:outerShdw blurRad="57150" dist="19050" dir="5400000" algn="ctr" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="63000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="95000"/><a:satMod val="170000"/></a:schemeClr></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:shade val="63000"/></a:schemeClr></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults><a:lnDef><a:spPr/><a:bodyPr/><a:lstStyle/><a:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="1"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef></a:style></a:lnDef></a:objectDefaults><a:extraClrSchemeLst/><a:extLst><a:ext uri="{05A4C25C-085E-4340-85A3-A5531E510DB2}"><thm15:themeFamily xmlns:thm15="http://schemas.microsoft.com/office/thememl/2012/main" name="Office Theme" id="{2E142A2C-CD16-42D6-873A-C26D2A0506FA}" vid="{1BDDFF52-6CD6-40A5-AB3C-68EB2F1E4D0A}"/></a:ext></a:extLst></a:theme>"#;

fn with_theme(extra: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = vec![("word/theme/theme1.xml", THEME)];
    parts.extend_from_slice(extra);
    package(
        "<w:p><w:r><w:t>Text</w:t></w:r></w:p>",
        &[("rId1", &format!("{REL}/theme"), "theme/theme1.xml")],
        &[],
        &parts,
    )
}

#[test]
fn a_word_theme_part_is_written_back_as_the_file_wrote_it() {
    let doc = ew_docx::read(&with_theme(&[])).unwrap();
    let written = ew_docx::write(&doc).unwrap();
    let s = text(&unzip(&written), "word/theme/theme1.xml");
    assert_eq!(
        s, THEME,
        "a save writes the file's theme part as it was: {s}"
    );
    let again = ew_docx::read(&written).unwrap();
    let s = text(&save(&again), "word/theme/theme1.xml");
    assert_eq!(s, THEME, "a second save keeps it: {s}");
}

#[test]
fn a_theme_change_in_super_is_written_into_the_kept_theme_part() {
    let mut doc = ew_docx::read(&with_theme(&[])).unwrap();
    doc.settings.theme_name = "Mine".into();
    *doc.settings
        .theme_colors
        .get_mut(4)
        .expect("the theme has an accent 1") = Rgb(0x11, 0x22, 0x33);
    doc.settings.major_font = "Georgia".into();
    let written = ew_docx::write(&doc).unwrap();
    let s = text(&unzip(&written), "word/theme/theme1.xml");
    for (what, want) in [
        (
            "the new name",
            r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Mine">"#,
        ),
        (
            "the new accent 1",
            r#"<a:accent1><a:srgbClr val="112233"/></a:accent1>"#,
        ),
        (
            "the new heading font",
            r#"<a:majorFont><a:latin typeface="Georgia"/><a:ea typeface=""/>"#,
        ),
        (
            "the file's system colour",
            r#"<a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>"#,
        ),
        (
            "the colour scheme's own name",
            r#"<a:clrScheme name="Office">"#,
        ),
        (
            "the file's body font",
            r#"<a:latin typeface="Aptos" panose="02110004020202020204"/>"#,
        ),
        (
            "a script font",
            r#"<a:font script="Hans" typeface="等线"/>"#,
        ),
        ("the line object defaults", "<a:lnDef>"),
        ("the theme family", "<thm15:themeFamily"),
    ] {
        assert!(s.contains(want), "the saved theme part holds {what}: {s}");
    }
    let format_scheme = |t: &str| -> String {
        let start = t.find("<a:fmtScheme").expect("a format scheme");
        let end = t.find("</a:fmtScheme>").expect("its end") + "</a:fmtScheme>".len();
        t[start..end].to_string()
    };
    assert_eq!(
        format_scheme(&s),
        format_scheme(THEME),
        "the file's format scheme is kept as it was: {s}"
    );
    let back = ew_docx::read(&written).unwrap();
    assert_eq!(back.settings.theme_name, "Mine", "the name reads back: {s}");
    assert_eq!(
        back.settings.theme_colors.get(4),
        Some(&Rgb(0x11, 0x22, 0x33)),
        "accent 1 reads back: {s}"
    );
    assert_eq!(
        back.settings.major_font, "Georgia",
        "the heading font reads back: {s}"
    );
    assert_eq!(
        text(&save(&back), "word/theme/theme1.xml"),
        s,
        "a second save writes the part unchanged: {s}"
    );
}

#[test]
fn a_theme_part_with_relationships_is_not_kept() {
    let theme_rels = String::from_utf8(rels(&[(
        "rId1",
        &format!("{REL}/image"),
        "../media/image1.png",
    )]))
    .unwrap();
    let doc = ew_docx::read(&with_theme(&[(
        "word/theme/_rels/theme1.xml.rels",
        &theme_rels,
    )]))
    .unwrap();
    let keys: Vec<&String> = doc.passthrough.keys().collect();
    assert!(
        !doc.passthrough.contains_key("easywriter:theme.orig"),
        "a theme part whose relationships are not carried is not kept: {keys:?}"
    );
    let s = text(&save(&doc), "word/theme/theme1.xml");
    assert!(
        !s.contains("themeFamily"),
        "it is written from the model: {s}"
    );
}

/// A rectangle's style references as Word wrote them (all-features.docx's Rectangle 958): its fill and effect from the
/// theme's third styles, no line, text in light 1.
const STYLE: &str = r#"<wps:style><a:lnRef idx="0"><a:schemeClr val="dk1"/></a:lnRef><a:fillRef idx="3"><a:schemeClr val="dk1"/></a:fillRef><a:effectRef idx="3"><a:schemeClr val="dk1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></wps:style>"#;

/// A package with [`THEME`] and the parts `extra` whose only paragraph holds an inline rectangle with [`STYLE`], its
/// `wps:spPr` ending with `own`.
fn with_shape(own: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let body = format!(
        r#"<w:p><w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wp:inline><wp:extent cx="685800" cy="457200"/><wp:docPr id="1" name="Rectangle 1"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="685800" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{own}</wps:spPr>{STYLE}<wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    );
    let mut parts = vec![("word/theme/theme1.xml", THEME)];
    parts.extend_from_slice(extra);
    package(
        &body,
        &[("rId1", &format!("{REL}/theme"), "theme/theme1.xml")],
        &[],
        &parts,
    )
}

/// The effects of each shape in `doc`, in reading order.
fn shape_effects(doc: &ew_doc::Document) -> Vec<ShapeEffects> {
    let mut out = Vec::new();
    doc.objects_in_reading_order(&mut |o| {
        if let InlineObject::Shape { shape, .. } = o {
            out.push(shape.effects);
        }
    });
    out
}

/// The text of `xml` from its first `<wps:spPr>` to the next `</wps:spPr>`.
fn sp_pr(xml: &str) -> &str {
    let start = xml.find("<wps:spPr>").expect("a shape's properties");
    let len = xml[start..].find("</wps:spPr>").expect("their end");
    &xml[start..start + len]
}

/// The shadow of [`THEME`]'s third effect style: black at alpha 63000, blur 57150 EMU and distance 19050 EMU at 12,700 a
/// point, direction 5400000 in 60,000ths of a degree, not turning with the shape.
const THEME_SHADOW: Shadow = Shadow {
    color: ew_doc::props::Color::Rgb(Rgb::BLACK),
    transparency: 37.0,
    blur: 4.5,
    distance: 1.5,
    angle: 90.0,
    rot_with_shape: false,
};

/// `a` and `b` are the same shadow: colour and turning equal, each of the four numbers within 0.001.
fn near(a: Shadow, b: Shadow) -> bool {
    a.color == b.color
        && a.rot_with_shape == b.rot_with_shape
        && [
            (a.transparency, b.transparency),
            (a.blur, b.blur),
            (a.distance, b.distance),
            (a.angle, b.angle),
        ]
        .iter()
        .all(|(x, y)| (x - y).abs() < 0.001)
}

/// `fx` is one shape's effects, holding [`THEME_SHADOW`].
fn has_theme_shadow(fx: &[ShapeEffects]) -> bool {
    matches!(fx, [e] if e.shadow.is_some_and(|s| near(s, THEME_SHADOW)))
}

#[test]
fn a_shape_draws_the_effect_its_theme_style_names() {
    let fx = shape_effects(&ew_docx::read(&with_shape("", &[])).unwrap());
    assert!(
        has_theme_shadow(&fx),
        "a shape with no effect of its own takes the theme's effect style 3: {fx:?}"
    );
    let fx = shape_effects(&ew_docx::read(&with_shape("<a:effectLst/>", &[])).unwrap());
    assert_eq!(
        fx,
        [ShapeEffects::default()],
        "its own empty effect list wins over the theme's: {fx:?}"
    );
    let glow =
        r#"<a:effectLst><a:glow rad="63500"><a:srgbClr val="FF0000"/></a:glow></a:effectLst>"#;
    let fx = shape_effects(&ew_docx::read(&with_shape(glow, &[])).unwrap());
    assert!(
        matches!(&fx[..], [e] if e.shadow.is_none() && e.glow.is_some_and(|g| (g.size - 5.0).abs() < 0.001)),
        "its own effect list wins: {fx:?}"
    );
    let fx = shape_effects(&ew_docx::read(&with_shape("<a:effectDag/>", &[])).unwrap());
    assert_eq!(
        fx,
        [ShapeEffects::default()],
        "its own effect container wins over the theme's: {fx:?}"
    );
}

#[test]
fn a_shape_s_theme_style_is_written_back_and_its_effect_is_not_copied_into_it() {
    let doc = ew_docx::read(&with_shape("", &[])).unwrap();
    let written = ew_docx::write(&doc).unwrap();
    let xml = text(&unzip(&written), "word/document.xml");
    assert_eq!(
        xml.matches(STYLE).count(),
        1,
        "a save keeps the shape's style references as the file wrote them: {xml}"
    );
    assert!(
        xml.contains(&format!("</wps:spPr>{STYLE}<wps:bodyPr")),
        "the style sits after the shape's properties, in the schema's order: {xml}"
    );
    let sp = sp_pr(&xml);
    assert!(
        !sp.contains("effectLst"),
        "the theme's effect is not written as the shape's own: {sp}"
    );
    let back = ew_docx::read(&written).unwrap();
    let fx = shape_effects(&back);
    assert!(
        has_theme_shadow(&fx),
        "the saved shape takes the theme's shadow again: {fx:?}"
    );
    let again = text(&save(&back), "word/document.xml");
    assert_eq!(
        again.matches(STYLE).count(),
        1,
        "a second save keeps the style references: {again}"
    );
}

#[test]
fn a_shadow_changed_in_super_is_written_over_the_theme_effect() {
    let saved_with = |shadow: Option<Shadow>| {
        let mut d = ew_docx::read(&with_shape("", &[])).unwrap();
        d.objects_mut(&|o| matches!(o, InlineObject::Shape { .. }), &mut |o| {
            if let InlineObject::Shape { shape, .. } = o {
                Arc::make_mut(shape).effects.shadow = shadow;
            }
        });
        let written = ew_docx::write(&d).unwrap();
        let xml = text(&unzip(&written), "word/document.xml");
        (xml, shape_effects(&ew_docx::read(&written).unwrap()))
    };
    let (xml, fx) = saved_with(None);
    let sp = sp_pr(&xml);
    assert!(
        sp.contains("<a:effectLst/>") && sp.matches("<a:effectLst").count() == 1,
        "a shadow turned off in EasyWriter stays off over the theme's: {sp}"
    );
    assert_eq!(
        xml.matches(STYLE).count(),
        1,
        "a shadow turned off in EasyWriter keeps the style references: {xml}"
    );
    assert!(
        matches!(&fx[..], [e] if e.shadow.is_none()),
        "a shadow turned off in EasyWriter reads back off: {fx:?}"
    );
    let (xml, fx) = saved_with(Some(Shadow {
        distance: 6.0,
        ..THEME_SHADOW
    }));
    let sp = sp_pr(&xml);
    assert!(
        sp.contains(r#"dist="76200""#),
        "a shadow moved in EasyWriter is written as the shape's own: {sp}"
    );
    assert!(
        matches!(&fx[..], [e] if e.shadow.is_some_and(|s| (s.distance - 6.0).abs() < 0.001)),
        "a shadow moved in EasyWriter reads back as moved: {fx:?}"
    );
}

#[test]
fn a_theme_effect_is_written_as_the_shape_s_own_when_the_theme_part_is_rebuilt() {
    let theme_rels = String::from_utf8(rels(&[(
        "rId1",
        &format!("{REL}/image"),
        "../media/image1.png",
    )]))
    .unwrap();
    let doc = ew_docx::read(&with_shape(
        "",
        &[("word/theme/_rels/theme1.xml.rels", &theme_rels)],
    ))
    .unwrap();
    let xml = text(&save(&doc), "word/document.xml");
    let sp = sp_pr(&xml);
    assert!(
        ["<a:outerShdw", r#"blurRad="57150""#, r#"dist="19050""#]
            .iter()
            .all(|v| sp.contains(v)),
        "the effect the theme part no longer gives is written as the shape's own: {sp}"
    );
    assert_eq!(
        xml.matches(STYLE).count(),
        1,
        "the style references are still written: {xml}"
    );
}

/// Gap #5: `w:doNotTrackMoves` (ECMA-376 §17.15.1.29) turns Track moves off; it is read, written
/// back right after `w:trackRevisions` (in a merged part and a generated one), and left out
/// while moves are tracked.
#[test]
fn do_not_track_moves_round_trips() {
    let original = SETTINGS.replace(
        "<w:trackRevisions/>",
        "<w:trackRevisions/><w:doNotTrackMoves/>",
    );
    let mut doc = ew_docx::read(&with_settings(&original)).unwrap();
    assert!(!doc.settings.track_moves);
    let s = text(&save(&doc), "word/settings.xml");
    assert_eq!(s.matches("<w:doNotTrackMoves/>").count(), 1, "{s}");
    assert!(
        pos(&s, "<w:trackRevisions/>") < pos(&s, "<w:doNotTrackMoves/>")
            && pos(&s, "<w:doNotTrackMoves/>") < pos(&s, "<w:defaultTabStop")
    );
    assert!(s.contains("ClauseSet"), "a merged part: {s}");
    doc.settings.track_moves = true;
    let s = text(&save(&doc), "word/settings.xml");
    assert!(!s.contains("doNotTrackMoves"), "{s}");

    // `w:val="false"` keeps moves tracked.
    let off = SETTINGS.replace(
        "<w:trackRevisions/>",
        r#"<w:trackRevisions/><w:doNotTrackMoves w:val="false"/>"#,
    );
    assert!(
        ew_docx::read(&with_settings(&off))
            .unwrap()
            .settings
            .track_moves
    );

    // A document of our own: absent by default, written when off, and read back.
    let mut doc = ew_doc::Document::new();
    assert!(doc.settings.track_moves);
    assert!(!text(&save(&doc), "word/settings.xml").contains("doNotTrackMoves"));
    doc.settings.track_moves = false;
    let s = text(&save(&doc), "word/settings.xml");
    assert!(s.contains("<w:doNotTrackMoves/>"), "{s}");
    assert!(
        !ew_docx::read(&ew_docx::write(&doc).unwrap())
            .unwrap()
            .settings
            .track_moves
    );
}

/// stage2.md G7: `w:mailMerge` is written from the document's merge, so a merge started, changed or ended on a canvas draft
/// saves as it is now: the kind, Preview Results and the record shown come back; a normal document writes none.
#[test]
fn mail_merge_is_written_from_the_model() {
    let mut doc = ew_doc::Document::new();
    doc.settings.mail_merge = Some(ew_doc::mail_merge::MailMerge {
        kind: "labels".into(),
        preview: true,
        record: 2,
        ..Default::default()
    });
    let s = text(&save(&doc), "word/settings.xml");
    assert!(s.contains(r#"<w:mailMerge><w:mainDocumentType w:val="mailingLabels"/><w:dataType w:val="textFile"/><w:viewMergedData/><w:activeRecord w:val="3"/></w:mailMerge>"#), "{s}");
    assert!(pos(&s, "<w:mailMerge>") < pos(&s, "<w:defaultTabStop"));
    let back = ew_docx::read(&ew_docx::write(&doc).unwrap())
        .unwrap()
        .settings
        .mail_merge
        .unwrap();
    assert_eq!(
        (back.kind.as_str(), back.preview, back.record),
        ("labels", true, 2)
    );
    // With a list, the record shown is written as its number in the list, not its place among the ticked, sorted records.
    let mm = doc.settings.mail_merge.as_mut().unwrap();
    (mm.fields, mm.records) = (
        vec!["Name".into()],
        vec![
            vec!["Ana".into()],
            vec!["Ben".into()],
            vec!["Cy".into()],
            vec!["Dee".into()],
        ],
    );
    mm.excluded = vec![1];
    mm.reselect();
    assert_eq!(
        (mm.active.as_slice(), mm.record),
        ([0u32, 2, 3].as_slice(), 2)
    );
    assert!(text(&save(&doc), "word/settings.xml").contains(r#"<w:activeRecord w:val="4"/>"#));
    // A merged part: the original's merge goes when the document is a normal one again.
    let mut doc = ew_docx::read(&with_settings(SETTINGS)).unwrap();
    doc.settings.mail_merge = None;
    assert!(!text(&save(&doc), "word/settings.xml").contains("mailMerge"));
}

/// The fifteen named attributes of `w:stylePaneFormatFilter` in the order Word 16 writes them (its "Office Word 2003
/// Look.dotx"), each with the bit it clears when off.
const FILTER_BITS: [(&str, u16); 15] = [
    ("allStyles", 0x0001),
    ("customStyles", 0x0002),
    ("latentStyles", 0x0004),
    ("stylesInUse", 0x0008),
    ("headingStyles", 0x0020),
    ("numberingStyles", 0x0040),
    ("tableStyles", 0x0080),
    ("directFormattingOnRuns", 0x0100),
    ("directFormattingOnParagraphs", 0x0200),
    ("directFormattingOnNumbering", 0x0400),
    ("directFormattingOnTables", 0x0800),
    ("clearFormatting", 0x1000),
    ("top3HeadingStyles", 0x2000),
    ("visibleStyles", 0x4000),
    ("alternateStyleNames", 0x8000),
];

/// The filter element Word writes for `bits`: `w:val` in four uppercase hexadecimal digits, then every named attribute.
fn filter_element(bits: u16) -> String {
    let mut s = format!(r#"<w:stylePaneFormatFilter w:val="{bits:04X}""#);
    for (name, bit) in FILTER_BITS {
        s.push_str(&format!(r#" w:{name}="{}""#, u8::from(bits & bit != 0)));
    }
    s.push_str("/>");
    s
}

fn settings_with(children: &str) -> String {
    SETTINGS.replace(
        "<w:trackRevisions/>",
        &format!("<w:trackRevisions/>{children}"),
    )
}

/// The Multiple pages, Sheets per booklet, gutter position and Styles pane settings (ECMA-376 §17.15.1.4, .5, .6, .47,
/// .67, .85 and .86) are read, written at their CT_Settings places in a generated part and in a merged one, and kept on a
/// round trip.
#[test]
fn page_and_style_pane_settings_round_trip_in_ct_settings_order() {
    let mut doc = ew_doc::Document::new();
    doc.settings.two_on_one = true;
    doc.settings.book_fold = true;
    doc.settings.book_fold_sheets = 8;
    doc.settings.gutter_at_top = true;
    doc.settings.mirror_margins = true;
    doc.settings.style_pane_filter = Some(0x3f01);
    doc.settings.style_pane_sort = Some("0004".into());
    // The face the reader gives both theme fonts where the settings name no bidi language.
    doc.settings.major_cs = "Times New Roman".into();
    doc.settings.minor_cs = "Times New Roman".into();
    let generated = text(&save(&doc), "word/settings.xml");
    let order = [
        "<w:mirrorMargins/>",
        "<w:gutterAtTop/>",
        "<w:stylePaneFormatFilter ",
        r#"<w:stylePaneSortMethod w:val="0004"/>"#,
        "<w:defaultTabStop ",
        "<w:bookFoldPrinting/>",
        r#"<w:bookFoldPrintingSheets w:val="8"/>"#,
        "<w:characterSpacingControl ",
        "<w:printTwoOnOne/>",
    ];
    for w in order.windows(2) {
        assert!(
            pos(&generated, w[0]) < pos(&generated, w[1]),
            "{} before {}: {generated}",
            w[0],
            w[1]
        );
    }
    assert!(generated.contains(&filter_element(0x3f01)), "{generated}");
    let back = ew_docx::read(&ew_docx::write(&doc).unwrap()).unwrap();
    assert_eq!(back.settings, doc.settings);

    // A file Word wrote keeps what the model does not own, and the owned settings take their places among them.
    let file = SETTINGS
        .replace(
            "<w:mailMerge>",
            r#"<w:stylePaneFormatFilter w:val="3F01"/><w:stylePaneSortMethod w:val="0002"/><w:mailMerge>"#,
        )
        .replace(
        r#"<w:characterSpacingControl w:val="doNotCompress"/>"#,
        r#"<w:characterSpacingControl w:val="doNotCompress"/><w:printTwoOnOne/>"#,
    )
    .replace(
        r#"<w:hyphenationZone w:val="425"/>"#,
        r#"<w:hyphenationZone w:val="425"/><w:bookFoldPrinting/><w:bookFoldPrintingSheets w:val="4"/>"#,
    );
    let mut doc = ew_docx::read(&with_settings(&file)).unwrap();
    let s = &doc.settings;
    assert!(s.two_on_one && s.book_fold && !s.gutter_at_top, "{s:?}");
    assert_eq!(s.book_fold_sheets, 4);
    assert_eq!(s.style_pane_filter, Some(0x3f01));
    assert_eq!(s.style_pane_sort.as_deref(), Some("0002"));
    doc.settings.gutter_at_top = true;
    doc.settings.two_on_one = false;
    let merged = text(&save(&doc), "word/settings.xml");
    assert!(
        merged.contains("ClauseSet") && !merged.contains("printTwoOnOne"),
        "{merged}"
    );
    assert!(pos(&merged, "<w:removeDateAndTime/>") < pos(&merged, "<w:gutterAtTop/>"));
    assert!(pos(&merged, "<w:gutterAtTop/>") < pos(&merged, "<w:proofState "));
    assert!(pos(&merged, "<w:proofState ") < pos(&merged, "<w:stylePaneFormatFilter "));
    assert!(pos(&merged, "<w:stylePaneSortMethod ") < pos(&merged, "<w:mailMerge>"));
    assert!(pos(&merged, "<w:hyphenationZone ") < pos(&merged, "<w:bookFoldPrinting/>"));
    assert_eq!(
        merged.matches("<w:stylePaneFormatFilter ").count(),
        1,
        "{merged}"
    );
    assert!(merged.contains(&filter_element(0x3f01)), "{merged}");
    let again = ew_docx::read(&ew_docx::write(&doc).unwrap()).unwrap();
    assert_eq!(again.settings, doc.settings);
}

/// Values Word's own dialogs would not write are kept as the file has them.
#[test]
fn an_odd_booklet_size_and_sort_are_kept_as_they_were() {
    let file = settings_with(r#"<w:stylePaneSortMethod w:val="0009"/>"#).replace(
        r#"<w:hyphenationZone w:val="425"/>"#,
        r#"<w:hyphenationZone w:val="425"/><w:bookFoldPrintingSheets w:val="7"/>"#,
    );
    let doc = ew_docx::read(&with_settings(&file)).unwrap();
    assert_eq!(doc.settings.book_fold_sheets, 7);
    assert_eq!(doc.settings.style_pane_sort.as_deref(), Some("0009"));
    let s = text(&save(&doc), "word/settings.xml");
    assert!(
        s.contains(r#"<w:bookFoldPrintingSheets w:val="7"/>"#),
        "{s}"
    );
    assert!(
        s.contains(r#"<w:stylePaneSortMethod w:val="0009"/>"#),
        "{s}"
    );
}

/// Word reads `w:stylePaneFormatFilter`'s named attributes over its `w:val`: each one present and off clears its bit from
/// every bit but 0x0010, and only an element with none of them reads `w:val`, as hexadecimal, with 0x0010 cleared.
#[test]
fn the_style_pane_filter_reads_as_word_reads_it() {
    let read = |element: &str| {
        ew_docx::read(&with_settings(&settings_with(element)))
            .unwrap()
            .settings
            .style_pane_filter
    };
    assert_eq!(
        read(r#"<w:stylePaneFormatFilter w:val="3F01"/>"#),
        Some(16129)
    );
    assert_eq!(
        read(r#"<w:stylePaneFormatFilter w:val="3F11"/>"#),
        Some(0x3f01)
    );
    // Word 16's "Office Word 2003 Look.dotx" writes both forms; the named attributes give 0x5004, its `w:val`.
    assert_eq!(
        read(
            r#"<w:stylePaneFormatFilter w:val="5004" w:allStyles="0" w:customStyles="0" w:latentStyles="1" w:stylesInUse="0" w:headingStyles="0" w:numberingStyles="0" w:tableStyles="0" w:directFormattingOnRuns="0" w:directFormattingOnParagraphs="0" w:directFormattingOnNumbering="0" w:directFormattingOnTables="0" w:clearFormatting="1" w:top3HeadingStyles="0" w:visibleStyles="1" w:alternateStyleNames="0" />"#
        ),
        Some(0x5004)
    );
    assert_eq!(
        read(r#"<w:stylePaneFormatFilter w:latentStyles="0"/>"#),
        Some(0xffeb)
    );
    assert_eq!(
        read(r#"<w:stylePaneFormatFilter w:val="1" w:latentStyles="0"/>"#),
        Some(0xffeb)
    );
    assert_eq!(read("<w:stylePaneFormatFilter/>"), None);
    assert_eq!(read(r#"<w:stylePaneFormatFilter w:val="zz"/>"#), None);
}

/// `w:bookFoldRevPrinting` (Reverse book fold) is not the model's: it stays in a merged part while the four Multiple pages
/// settings beside it are owned.
#[test]
fn reverse_book_fold_is_kept_through_the_merge() {
    let file = SETTINGS.replace(
        r#"<w:hyphenationZone w:val="425"/>"#,
        r#"<w:hyphenationZone w:val="425"/><w:bookFoldRevPrinting/><w:bookFoldPrinting/>"#,
    );
    let mut doc = ew_docx::read(&with_settings(&file)).unwrap();
    assert!(doc.settings.book_fold);
    doc.settings.book_fold = false;
    doc.settings.two_on_one = true;
    let s = text(&save(&doc), "word/settings.xml");
    assert!(s.contains("<w:bookFoldRevPrinting/>"), "{s}");
    assert!(!s.contains("<w:bookFoldPrinting/>"), "{s}");
    assert!(
        pos(&s, "<w:bookFoldRevPrinting/>") < pos(&s, "<w:printTwoOnOne/>"),
        "{s}"
    );
}

/// A style's text frame keeps Lock anchor (`w:anchorLock`), which Word 16 writes after the frame's other attributes; a
/// frame without it writes none.
#[test]
fn a_style_frame_keeps_lock_anchor() {
    use ew_doc::props::{ParaProps, TextFrame};
    use ew_doc::styles::{Style, StyleKind};
    let framed = |id: &str, lock: bool| Style {
        id: id.into(),
        name: id.into(),
        kind: StyleKind::Paragraph,
        para: ParaProps {
            frame: Some(TextFrame {
                w: Some(144.0),
                x_align: Some("right".into()),
                h_anchor: "margin".into(),
                v_anchor: "text".into(),
                wrap: "around".into(),
                anchor_lock: lock,
                ..TextFrame::default()
            }),
            ..ParaProps::default()
        },
        ..Style::default()
    };
    let mut doc = ew_doc::Document::new();
    doc.styles_mut().upsert(framed("Locked", true));
    doc.styles_mut().upsert(framed("Loose", false));
    let s = text(&save(&doc), "word/styles.xml");
    let frame_of = |id: &str| {
        let at = pos(&s, &format!(r#"w:styleId="{id}""#));
        let from = at + pos(&s[at..], "<w:framePr ");
        s[from..from + pos(&s[from..], "/>")].to_string()
    };
    assert!(
        frame_of("Locked").ends_with(r#" w:anchorLock="1""#),
        "{}",
        frame_of("Locked")
    );
    assert!(
        !frame_of("Loose").contains("anchorLock"),
        "{}",
        frame_of("Loose")
    );
    let back = ew_docx::read(&ew_docx::write(&doc).unwrap()).unwrap();
    let frame = |id: &str| back.styles.get(id).and_then(|st| st.para.frame.clone());
    assert!(frame("Locked").is_some_and(|f| f.anchor_lock));
    assert!(frame("Loose").is_some_and(|f| !f.anchor_lock));
}

/// Word 16 saves 2 pages per sheet on portrait Letter as a page 612 by 396 pt with no `w:orient`, and on landscape Letter as
/// 396 by 612 pt with `w:orient="landscape"`: the orientation is the sheet's, and a save keeps it as Word wrote it.
#[test]
fn a_two_up_section_keeps_its_sheets_orientation() {
    for (size, landscape) in [
        (r#"<w:pgSz w:w="12240" w:h="7920"/>"#, false),
        (
            r#"<w:pgSz w:w="7920" w:h="12240" w:orient="landscape"/>"#,
            true,
        ),
    ] {
        let body = format!(
            r#"<w:p><w:r><w:t>Text</w:t></w:r></w:p><w:sectPr>{size}<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="720"/></w:sectPr>"#
        );
        let file = package(
            &body,
            &[("rId1", &format!("{REL}/settings"), "settings.xml")],
            &[],
            &[("word/settings.xml", &settings_with("<w:printTwoOnOne/>"))],
        );
        let doc = ew_docx::read(&file).unwrap();
        assert!(doc.settings.two_on_one);
        assert_eq!(doc.last_section.landscape, landscape, "{size}");
        let saved = text(&save(&doc), "word/document.xml");
        assert_eq!(
            saved.contains(r#"w:orient="landscape""#),
            landscape,
            "{saved}"
        );
    }
}
