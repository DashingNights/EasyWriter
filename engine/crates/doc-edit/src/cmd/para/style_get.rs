//! `styles.get` and Word's latent built-in styles (docs/plans/engine/stage2.md G10).
//!
//! A latent style is one Word knows by name though the document does not define it yet: Manage
//! Styles and the style lists show it, and applying it adds its built-in definition to the
//! document first, as Word does.

use ew_doc::CharProps;
use ew_doc::numbering::ListKind;
use ew_doc::props::{LineSpacing, NumRef, ParaProps};
use ew_doc::styles::{HEADING_FONT, Style, StyleKind, StyleSheet, TableStyleParts};
use serde_json::{Value, json};

use super::style_def::shown;
use crate::{CmdError, CmdResult, Session, p};

/// The latent built-in styles, by id (stage2.md G10).
const LATENT: [&str; 10] = [
    "Strong",
    "Emphasis",
    "Heading4",
    "Heading5",
    "Heading6",
    "Heading7",
    "Heading8",
    "Heading9",
    "ListBullet",
    "BodyText",
];

/// Latent style `name_or_id`'s built-in definition for a document whose styles are `sheet`, naming the theme where `sheet` does,
/// or None when it is neither one of LATENT nor a level style.
pub(super) fn latent_def(name_or_id: &str, sheet: &StyleSheet) -> Option<Style> {
    let mut st = built_in_def(name_or_id, sheet)?;
    if sheet.theme_named {
        st.name_theme(None);
    }
    Some(st)
}

fn built_in_def(name_or_id: &str, sheet: &StyleSheet) -> Option<Style> {
    let key: String = name_or_id.chars().filter(|c| !c.is_whitespace()).collect();
    let step = sheet
        .char_props_in(Some("Normal"), None, &CharProps::default())
        .size
        .unwrap_or(ew_doc::props::DEFAULT_FONT_SIZE)
        .clamp(1.0, 1638.0);
    if let Some(st) = level_def(&key, step) {
        return Some(st);
    }
    let id = LATENT.iter().find(|id| id.eq_ignore_ascii_case(&key))?;
    if *id == "ListBullet" {
        // Word's List Bullet: Normal with a bullet list, its paragraphs held together by contextual spacing. The list itself
        // is made when the style is added (`ensure_style`).
        return Some(Style {
            id: "ListBullet".into(),
            name: "List Bullet".into(),
            kind: StyleKind::Paragraph,
            based_on: Some("Normal".into()),
            para: ParaProps {
                contextual_spacing: Some(true),
                ..ParaProps::default()
            },
            priority: Some(99),
            builtin: true,
            ..Style::default()
        });
    }
    if *id == "BodyText" {
        // Word's Body Text: Normal with 120 twips (6 points) after (WWLIB's BIS_BodyText).
        return Some(Style {
            id: "BodyText".into(),
            name: "Body Text".into(),
            kind: StyleKind::Paragraph,
            based_on: Some("Normal".into()),
            para: ParaProps {
                space_after: Some(6.0),
                ..ParaProps::default()
            },
            priority: Some(99),
            builtin: true,
            ..Style::default()
        });
    }
    StyleSheet::builtin().get(id).cloned()
}

/// The level styles of the tables and indexes (`key` is a name or id without its spaces), which the Style dialog of Table of
/// Contents, Index, Table of Figures and Table of Authorities lists, though a document has none of them until it uses one. They are
/// Word's, from test/fixtures/word/refs/level-styles.json (scripts/word-refs/level-styles.ps1), and Word steps their indents by
/// `step`, the Normal style's text size in points, as its code does when it makes one. They stay out of LATENT, so the style
/// lists do not grow by 22 entries.
fn level_def(key: &str, step: f32) -> Option<Style> {
    let level = |prefix: &str| {
        let (head, digit) = key.split_at_checked(prefix.len())?;
        let n = digit
            .parse::<u8>()
            .ok()
            .filter(|n| digit.len() == 1 && *n >= 1)?;
        head.eq_ignore_ascii_case(prefix).then_some(n)
    };
    if let Some(n) = level("TOC") {
        let mut st = StyleSheet::builtin().get(&format!("TOC{n}")).cloned()?;
        st.para.indent_left = (n > 1).then(|| step * f32::from(n - 1));
        return Some(st);
    }
    let style = |id: &str, name: &str, para: ParaProps, chr: CharProps| Style {
        id: id.into(),
        name: name.into(),
        kind: StyleKind::Paragraph,
        based_on: Some("Normal".into()),
        next: Some("Normal".into()),
        para,
        chr,
        priority: Some(99),
        builtin: true,
        ..Style::default()
    };
    // `steps` steps in from the left with the first line back out one: `w:ind w:left="220" w:hanging="220"` for one in 11 pt text.
    let hanging = |steps: u8| ParaProps {
        space_after: Some(0.0),
        indent_left: Some(step * f32::from(steps)),
        indent_first: Some(-step),
        ..ParaProps::default()
    };
    if let Some(n) = level("Index") {
        let para = ParaProps {
            line_spacing: Some(LineSpacing::Multiple(1.0)),
            ..hanging(n)
        };
        return Some(style(
            &format!("Index{n}"),
            &format!("Index {n}"),
            para,
            CharProps::default(),
        ));
    }
    match key.to_ascii_lowercase().as_str() {
        "tableoffigures" => Some(style(
            "TableofFigures",
            "Table of Figures",
            ParaProps {
                space_after: Some(0.0),
                ..ParaProps::default()
            },
            CharProps::default(),
        )),
        "tableofauthorities" => Some(style(
            "TableofAuthorities",
            "Table of Authorities",
            hanging(1),
            CharProps::default(),
        )),
        "toaheading" => Some(style(
            "TOAHeading",
            "TOA Heading",
            ParaProps {
                space_before: Some(6.0),
                ..ParaProps::default()
            },
            // The theme's major font, which Heading 1 takes too.
            CharProps {
                font: Some(HEADING_FONT.into()),
                bold: Some(true),
                bold_cs: Some(true),
                size: Some(12.0),
                size_cs: Some(12.0),
                ..CharProps::default()
            },
        )),
        _ => None,
    }
}

/// The latent styles the document does not define yet, none of them in the Styles gallery until the document has it.
pub(super) fn latent_missing(sheet: &StyleSheet) -> Vec<Style> {
    LATENT
        .iter()
        .filter(|id| sheet.get(id).is_none())
        .filter_map(|id| latent_def(id, sheet))
        .filter(|st| sheet.find(&st.name).is_none())
        .map(|st| Style { quick: false, ..st })
        .collect()
}

/// The id of style `name` (its name or id), adding a latent built-in style to the document first when it lacks it.
pub(crate) fn ensure_style(s: &mut Session, name: &str) -> Result<String, CmdError> {
    if let Some(st) = s.doc.styles.find(name) {
        return Ok(st.id.clone());
    }
    let mut st = latent_def(name, &s.doc.styles)
        .ok_or_else(|| CmdError::Params(format!("no style `{name}`")))?;
    if st.id == "ListBullet" {
        let num = s.doc.numbering_mut().add_list(ListKind::Bullet);
        st.para.numbering = Some(NumRef { num, level: 0 });
    }
    let id = st.id.clone();
    s.doc.styles_mut().upsert(st);
    Ok(id)
}

/// One entry of styles.list for latent style `st`.
pub(super) fn latent_entry(st: &Style) -> Value {
    json!({"id": st.id, "name": st.name, "kind": st.kind, "quick": false, "basedOn": st.based_on, "latent": true})
}

/// `styles.get {style}`: style `style` (name, alias or id) → {id, name, aliases, type, basedOn, next, linked, builtIn, latent, hidden,
/// inGallery, priority, para, chr (its own properties, the engine's serde names), shown (`style_def::shown` of chr), resolved
/// {para, chr} (with its based-on chain and the document defaults), table (a table style's own parts, as drawn) and tableResolved
/// (its parts with the chain merged)}.
pub(super) fn get(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "style")?;
    let sheet: &StyleSheet = &s.doc.styles;
    let (st, latent) = match sheet.find(name) {
        Some(st) => (st.clone(), false),
        None => (
            latent_def(name, sheet)
                .ok_or_else(|| CmdError::Params(format!("no style `{name}`")))?,
            true,
        ),
    };
    // A latent style resolves against a copy of the sheet that holds it.
    let mut with;
    let sheet = if latent {
        with = sheet.clone();
        with.upsert(st.clone());
        &with
    } else {
        sheet
    };
    let ty = match st.kind {
        StyleKind::Paragraph if st.linked.is_some() => "linked",
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
        StyleKind::Table => "table",
        StyleKind::Numbering => "numbering",
    };
    let scope = s.doc.settings.theme_scope();
    let resolved = match st.kind {
        StyleKind::Character => {
            json!({"chr": sheet.resolve_char(scope, None, &CharProps { style: Some(st.id.clone()), ..CharProps::default() })})
        }
        StyleKind::Table => {
            let t = sheet.table_style(&st.id).unwrap_or_default();
            json!({"para": sheet.resolve_para_in(&ParaProps::default(), Some(&t.para)), "chr": sheet.resolve_char_in(scope, None, Some(&t.chr), &CharProps::default())})
        }
        _ => json!({
            "para": sheet.resolve_para(&ParaProps { style: Some(st.id.clone()), ..ParaProps::default() }),
            "chr": sheet.resolve_char(scope, Some(&st.id), &CharProps::default()),
        }),
    };
    let drawn = |mut parts: TableStyleParts| {
        parts.fix_theme(scope);
        parts
    };
    let table_resolved = (st.kind == StyleKind::Table)
        .then(|| sheet.table_style(&st.id).map(|t| drawn(t.parts)))
        .flatten();
    let mut out = json!({
        "id": st.id,
        "name": st.name,
        "aliases": st.aliases,
        "type": ty,
        "basedOn": st.based_on,
        "next": st.next,
        "linked": st.linked,
        "builtIn": st.builtin,
        "latent": latent,
        "hidden": st.hidden,
        "inGallery": !latent && st.quick && !st.hidden && st.kind != StyleKind::Table,
        "priority": st.priority,
        "para": st.para,
        "chr": st.chr,
        "resolved": resolved,
        "table": st.table.clone().map(drawn),
        "tableResolved": table_resolved,
    });
    if let Some(shown) = shown(&st.chr, scope) {
        out["shown"] = shown;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use ew_doc::props::{FontName, Ink, Rgb, TextColor, ThemeFont};
    use ew_doc::styles::{Style, StyleSheet};
    use serde_json::json;

    use crate::Session;

    /// A document as a file brings it: Normal and Table Grid only, so the latent styles are missing.
    fn bare() -> Session {
        let mut s = Session::new(ew_doc::Document::from_text("Some text"));
        let builtin = StyleSheet::builtin();
        let mut sheet = StyleSheet::empty();
        for id in ["Normal", "DefaultParagraphFont", "TableNormal", "TableGrid"] {
            sheet.upsert(builtin.get(id).cloned().unwrap());
        }
        s.doc.styles = sheet.into();
        s
    }

    /// A paragraph style's own and resolved properties; a table style's parts.
    #[test]
    fn gets_definition_resolved_and_table_parts() {
        let mut s = Session::new(ew_doc::Document::from_text("Some text"));
        let h = s.run("styles.get", &json!({"style": "Heading 1"})).unwrap();
        assert_eq!(h["id"], json!("Heading1"));
        assert_eq!(h["basedOn"], json!("Normal"));
        assert_eq!(h["chr"]["size"], json!(20.0), "its own size: {h}");
        assert_eq!(h["resolved"]["chr"]["size"], json!(20.0));
        assert_eq!(h["resolved"]["para"]["keepNext"], json!(true), "{h}");
        assert!(
            h["resolved"]["chr"]["font"].is_string(),
            "fonts resolve through the chain: {h}"
        );
        let t = s.run("styles.get", &json!({"style": "TableGrid"})).unwrap();
        assert_eq!(t["type"], json!("table"));
        assert!(t["table"]["borders"].is_object(), "{t}");
        assert!(t["tableResolved"]["borders"].is_object(), "{t}");
        assert!(
            s.run("styles.get", &json!({"style": "No Such Style"}))
                .is_err()
        );
        assert!(
            s.registry.get("styles.get").is_some_and(|c| !c.mutates),
            "a query"
        );
    }

    /// Word's built-in Body Text is Normal with 6 points after; the first use adds it to the document.
    #[test]
    fn body_text_is_added_on_first_use_as_normal_with_six_points_after() {
        let mut s = bare();
        let id = crate::cmd::para::ensure_style(&mut s, "Body Text").expect("Body Text");
        let st: &Style = s.doc.styles.get(&id).expect("added to the document");
        assert_eq!(
            (st.name.as_str(), st.based_on.as_deref()),
            ("Body Text", Some("Normal")),
            "{st:?}"
        );
        assert_eq!(st.para.space_after, Some(6.0), "6 points after");
        assert_eq!(
            crate::cmd::para::ensure_style(&mut s, "BodyText").as_deref(),
            Ok(id.as_str()),
            "the second use finds it"
        );
    }

    /// A built-in style that comes into a document whose styles name the theme takes the theme's font and its darkened accent, by
    /// each way in; in any other document it comes with the built-in values.
    #[test]
    fn a_built_in_style_added_to_a_named_document_names_the_theme() {
        for named in [false, true] {
            let mut s = bare();
            if named {
                let theme = json!({"heading": "Georgia", "body": "Verdana"});
                s.run("design.themeFonts", &theme).expect("the fonts");
            }
            let heading4 = s.run("styles.get", &json!({"style": "Heading 4"})).unwrap();
            assert_eq!(heading4["latent"], json!(true));
            let id = crate::cmd::para::ensure_style(&mut s, "Heading 4").expect("Heading 4");
            assert_eq!(id, "Heading4");
            assert_eq!(
                crate::cmd::para::ensure_heading_style(&mut s, 1),
                "Heading1"
            );
            crate::cmd::para::ensure_style(&mut s, "TOA Heading").expect("TOA Heading");
            let scope = s.doc.settings.theme_scope();
            for (id, face, font) in [
                ("Heading4", "Aptos", ThemeFont::Minor),
                ("Heading1", "Aptos Display", ThemeFont::Major),
                ("TOAHeading", "Aptos Display", ThemeFont::Major),
            ] {
                let chr = &s.doc.styles.get(id).expect("in the document").chr;
                let font = if named {
                    FontName::Theme(font)
                } else {
                    face.into()
                };
                assert_eq!(chr.font, Some(font), "{id}");
                let ink = chr
                    .color
                    .map(|c| (matches!(c, TextColor::Theme(_)), c.ink(scope)));
                let drawn = if named {
                    Rgb(0x10, 0x48, 0x61)
                } else {
                    Rgb(0x0f, 0x47, 0x61)
                };
                let expected = (id != "TOAHeading").then_some((named, Ink::Rgb(drawn)));
                assert_eq!(ink, expected, "{id}");
            }
        }
    }

    /// Strong, Emphasis, Heading 4 to 9 and List Bullet show in Manage Styles and the style list while the document lacks them;
    /// styles.get reads one, and applying one adds it to the document.
    #[test]
    fn latent_styles_list_get_and_apply() {
        let mut s = bare();
        let manage = s.run("styles.manage", &json!({})).unwrap();
        let ids: Vec<&str> = manage
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_str().unwrap())
            .collect();
        for id in ["Strong", "Emphasis", "Heading4", "Heading9", "ListBullet"] {
            assert!(ids.contains(&id), "{id} in Manage Styles: {ids:?}");
        }
        let latent = manage
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == json!("Strong"))
            .unwrap();
        assert_eq!(latent["latent"], json!(true));
        assert_eq!(
            latent["inGallery"],
            json!(false),
            "not in the Styles gallery until the document has it"
        );
        let list = s.run("styles.list", &json!({})).unwrap();
        assert!(
            list.as_array()
                .unwrap()
                .iter()
                .any(|x| x["id"] == json!("ListBullet") && x["latent"] == json!(true)),
            "{list}"
        );
        let g = s.run("styles.get", &json!({"style": "Heading 5"})).unwrap();
        assert_eq!(g["latent"], json!(true));
        assert!(
            s.doc.styles.get("Heading5").is_none(),
            "reading adds nothing"
        );

        s.run("para.style", &json!({"style": "ListBullet"}))
            .unwrap();
        let st: &Style = s
            .doc
            .styles
            .get("ListBullet")
            .expect("applying adds the style");
        let num = st.para.numbering.expect("List Bullet brings a bullet list");
        assert_ne!(num.num, 0);
        s.run("select.all", &json!({})).unwrap();
        s.run("format.charStyle", &json!({"style": "Strong"}))
            .unwrap();
        assert!(s.doc.styles.get("Strong").is_some());
        let again = s.run("styles.manage", &json!({})).unwrap();
        let strong = again
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == json!("Strong"))
            .unwrap();
        assert!(
            strong.get("latent").is_none_or(|l| l == &json!(false)),
            "defined now: {strong}"
        );
    }
}
