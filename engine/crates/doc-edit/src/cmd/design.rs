//! Design tab: themes, style sets, colours, fonts, paragraph spacing, watermark, page colour, borders.

use std::collections::HashSet;
use std::sync::Arc;

use ew_doc::numbering::{Num, Numbering};
use ew_doc::props::{Border, BorderStyle, Borders, CharProps, LineSpacing, Rgb, TextColor};
use ew_doc::styles::Style;
use ew_doc::{Document, StyleSheet, Watermark, styles};
use serde_json::{Value, json};

use super::sel_result;
use super::templates::{apply_template_styles, copy_styles};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Our own themes: (name, heading font, body font, accent colours).
pub const THEMES: &[(&str, &str, &str, [Rgb; 6])] = &[
    (
        "Craft",
        styles::HEADING_FONT,
        styles::BODY_FONT,
        [
            Rgb(0x15, 0x60, 0x82),
            Rgb(0xe9, 0x71, 0x32),
            Rgb(0x19, 0x6b, 0x24),
            Rgb(0x0f, 0x9e, 0xd5),
            Rgb(0xa0, 0x2b, 0x93),
            Rgb(0x4e, 0xa7, 0x2e),
        ],
    ),
    (
        "Studio",
        "Georgia",
        "Georgia",
        [
            Rgb(0x8c, 0x2f, 0x39),
            Rgb(0xc9, 0x8b, 0x2e),
            Rgb(0x3e, 0x5c, 0x76),
            Rgb(0x6b, 0x8f, 0x71),
            Rgb(0x9a, 0x6f, 0xb0),
            Rgb(0x4a, 0x4a, 0x4a),
        ],
    ),
    (
        "Gallery",
        "Helvetica Neue",
        "Helvetica Neue",
        [
            Rgb(0x22, 0x22, 0x22),
            Rgb(0xe6, 0x39, 0x46),
            Rgb(0x45, 0x7b, 0x9d),
            Rgb(0x1d, 0x35, 0x57),
            Rgb(0xa8, 0xda, 0xdc),
            Rgb(0xf4, 0xa2, 0x61),
        ],
    ),
    (
        "Atelier",
        "Palatino",
        "Palatino",
        [
            Rgb(0x6d, 0x59, 0x7a),
            Rgb(0xb5, 0x65, 0x76),
            Rgb(0xe5, 0x6b, 0x6f),
            Rgb(0xea, 0xac, 0x8b),
            Rgb(0x35, 0x50, 0x70),
            Rgb(0x8e, 0x9a, 0xaf),
        ],
    ),
    (
        "Darkroom",
        "Futura",
        "Avenir Next",
        [
            Rgb(0x26, 0x46, 0x53),
            Rgb(0x2a, 0x9d, 0x8f),
            Rgb(0xe9, 0xc4, 0x6a),
            Rgb(0xf4, 0xa2, 0x61),
            Rgb(0xe7, 0x6f, 0x51),
            Rgb(0x5e, 0x54, 0x8e),
        ],
    ),
    (
        "Sketchbook",
        "Gill Sans",
        "Gill Sans",
        [
            Rgb(0x58, 0x81, 0x57),
            Rgb(0x3a, 0x5a, 0x40),
            Rgb(0xa3, 0xb1, 0x8a),
            Rgb(0xda, 0xd7, 0xcd),
            Rgb(0x34, 0x4e, 0x41),
            Rgb(0xbc, 0x6c, 0x25),
        ],
    ),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("design.theme", "Themes", "Design › Document Formatting", theme)
            .params(r#"{"name": string, "colors"?: ["RRGGBB" × 12: dk1, lt1, dk2, lt2, accent1-6, hlink, folHlink], "major"?: font, "minor"?: font} (with colors: an explicit theme under any name, the app's own catalogue; without: one of design.themes)"#)
            .state(|s| (Value::Null, json!(s.doc.settings.theme_name))),
        CommandSpec::new("design.themeFile", "Browse for Themes", "Design › Document Formatting", theme_file)
            .params(r#"{"data": base64 (a .thmx, .docx or .dotx file's bytes)} (the theme in the file, applied as design.theme applies an explicit theme)"#),
        CommandSpec::new("design.themeFonts", "Fonts", "Design › Document Formatting", |s, v| {
            let heading = p::req_str(v, "heading")?.to_string();
            let body = p::str(v, "body").unwrap_or(&heading).to_string();
            set_fonts(s, &heading, &body);
            sel_result(s)
        })
        .params(r#"{"heading": string, "body"?: string}"#)
        .state(|s| (Value::Null, json!({"heading": s.doc.settings.major_font, "body": s.doc.settings.minor_font}))),
        CommandSpec::new("design.themeColors", "Colors", "Design › Document Formatting", |s, v| {
            if let Some(list) = v.get("colors") {
                set_colors(s, &theme_colors(list)?);
                return sel_result(s);
            }
            let name = p::req_str(v, "name")?;
            let t = THEMES.iter().find(|t| t.0.eq_ignore_ascii_case(name)).ok_or_else(|| CmdError::Params(format!("unknown colours `{name}`")))?;
            set_accent(s, t.3[0]);
            sel_result(s)
        })
        .params(r#"{"name": string} | {"colors": ["RRGGBB" × 12]} (explicit: the theme's twelve colours in the engine's order)"#)
        .state(|s| (Value::Null, json!(s.doc.settings.theme_colors.iter().map(|c| c.hex()).collect::<Vec<_>>()))),
        CommandSpec::new("design.styleSet", "Style Set", "Design › Document Formatting", style_set)
            .params(r#"{"name": "default|basic|lines|shaded|casual|centered|minimalist|title"} | {"sheet": style sheet, "numbering"?: lists} (a saved style set, design.currentStyleSet's answer: its styles and document defaults go in as a template's do)"#),
        CommandSpec::new("design.currentTheme", "Save Current Theme", "Design › Document Formatting", |s, _| Ok(theme_payload(&s.doc)))
            .params(r#"{} → {"v": 1, "name", "colors": ["RRGGBB" × 12], "major": font, "minor": font} (what design.theme takes)"#)
            .pure(),
        CommandSpec::new("design.currentStyleSet", "Save as a New Style Set", "Design › Document Formatting", |s, _| {
            let mut set = style_set_payload(&s.doc);
            if let Some(o) = set.as_object_mut() {
                o.insert("v".into(), json!(1));
            }
            Ok(set)
        })
        .params(r#"{} → {"v": 1, "sheet", "numbering"} (the document's styles and defaults, with only the lists they number with: what design.styleSet takes)"#)
        .pure(),
        CommandSpec::new("design.defaultsWith", "Defaults for New Documents", "Design › Document Formatting", defaults_with)
            .params(r#"{"defaults": {"v": 1, "theme": theme|null, "styles": {"sheet", "numbering"}|null} | null, "styles"?: [name or id], "docDefaults"?: bool} → the defaults given (a blank document's styles when they hold none), with those styles of this document copied in and, with docDefaults, its document defaults taken over"#)
            .pure(),
        CommandSpec::new("design.themeFromTemplate", "Reset to Theme from Template", "Design › Document Formatting", |s, v| {
            let template = super::templates::named_template(s, v)?;
            theme(s, &theme_payload(&template))
        })
        .params(r#"{"path"?: string (default: the attached template), "data"?: base64 (the template's bytes; required for a saved template "super:template/<uuid>", as its engine form)} (the template's theme, as design.theme applies it)"#),
        CommandSpec::new("design.paragraphSpacing", "Paragraph Spacing", "Design › Document Formatting", para_spacing)
            .params(r#"{"value": "default|none|compact|tight|open|relaxed|double"}"#)
            .state(|s| (Value::Null, json!(spacing_name(s)))),
        CommandSpec::new("design.scaleFontSizes", "Scale Font Sizes", "Design › Document Formatting", scale_font_sizes)
            .params(r#"{"delta": pt (-1638..1638, not 0) | "percent": number (-99..1000, not 0; 10 = +10%)} (exactly one)"#),
        CommandSpec::new("design.watermark", "Watermark", "Design › Page Background", watermark)
            .params(r#"{"text"?: string, "remove"?: bool, "diagonal"?: bool, "color"?: "RRGGBB", "font"?: family, "semitransparent"?: bool, "size"?: pt | null (Printed Watermark's Size; null: Auto), "lang"?: BCP 47 tag (the text's language), "picture"?: {"data"?: base64 image, "scale"?: percent | null (Auto: fitted to the margins), "washout"?: bool} (a picture watermark in place of the text)}"#)
            .state(|s| {
                let w = s.doc.settings.watermark.as_ref();
                let v = w.map_or(Value::Null, |w| {
                    json!({"text": w.text, "font": w.font, "color": w.color.hex(), "diagonal": w.diagonal, "semitransparent": w.semitransparent,
                        "size": w.size.map(|b| b[1]), "lang": w.lang,
                        "picture": w.picture.as_ref().map(|p| json!({"media": p.media, "scale": p.scale, "washout": p.washout, "size": p.size}))})
                });
                (Value::Null, v)
            }),
        CommandSpec::new("design.pageColor", "Page Color", "Design › Page Background", |s, v| {
            s.doc.settings.page_color = p::str(v, "color").and_then(Rgb::parse);
            s.doc.settings.page_picture = None;
            s.doc.settings.page_fill = None; // engine-gaps-shapes: a colour replaces a fill effect, as in Word
            sel_result(s)
        })
        .params(r#"{"color": "RRGGBB" | null}"#)
        .state(|s| (Value::Null, s.doc.settings.page_color.map_or(Value::Null, |c| json!(c.hex())))),
        CommandSpec::new("design.pageBorders", "Page Borders", "Design › Page Background", page_borders)
            .params(
                r#"{"kind"?: "box|none", "width"?: pt, "color"?: "RRGGBB", "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave|<art name>", "sides"?: {"top"|"left"|"bottom"|"right": {"style"?, "width"?: pt (art 1-31), "color"?: "RRGGBB", "space"?: pt 0-31} | null} (exactly these sides, instead of `kind`), "applyTo"?: "section|document", "measureFrom"?: "text|edge", "display"?: "all|firstPage|notFirstPage", "behind"?: bool}"#,
            )
            .state(|s| (Value::Null, page_borders_state(s))),
        CommandSpec::new("design.setDefault", "Set as Default", "Design › Document Formatting", |s, _| {
            s.status = "These settings will be used for new documents.".into();
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("design.themes", "Theme List", "Design › Document Formatting", |_, _| {
            Ok(json!(THEMES.iter().map(|t| t.0).collect::<Vec<_>>()))
        })
        .pure(),
    ]
}

/// Names the theme in the document's styles where they do not name it yet, while the settings still hold the theme their values
/// came from. Every change of the theme does this first.
fn name_styles(doc: &mut Document) {
    if !doc.styles.theme_named {
        Arc::make_mut(&mut doc.styles).name_theme(doc.settings.theme_scope());
    }
}

/// Gives the top and bottom paragraph borders of the styles that take the theme's first accent the colour `accent`.
fn accent_borders(styles: &mut [Style], accent: Rgb) {
    for st in styles.iter_mut().filter(|st| st.takes_accent()) {
        if let Some(b) = st.para.borders.as_mut() {
            for e in [&mut b.top, &mut b.bottom].into_iter().flatten() {
                e.color = Some(accent);
            }
        }
    }
}

fn set_fonts(s: &mut Session, heading: &str, body: &str) {
    name_styles(&mut s.doc);
    s.doc.settings.major_font = heading.into();
    s.doc.settings.minor_font = body.into();
}

fn set_accent(s: &mut Session, accent: Rgb) {
    name_styles(&mut s.doc);
    accent_borders(&mut s.doc.styles_mut().styles, accent);
    if let Some(c) = s.doc.settings.theme_colors.get_mut(4) {
        *c = accent;
    }
}

/// Twelve theme colours from `list` (an array of "RRGGBB" in Settings.themeColors' order).
fn theme_colors(list: &Value) -> Result<Vec<Rgb>, CmdError> {
    let out: Option<Vec<Rgb>> = list.as_array().map(|a| {
        a.iter()
            .filter_map(|c| c.as_str().and_then(Rgb::parse))
            .collect()
    });
    out.filter(|c| c.len() == 12)
        .ok_or_else(|| CmdError::Params("`colors` is twelve \"RRGGBB\" colours".into()))
}

/// The theme's colours: the twelve slots, and the accent of the headings' borders.
fn set_colors(s: &mut Session, colors: &[Rgb]) {
    name_styles(&mut s.doc);
    s.doc.settings.theme_colors = colors.to_vec();
    if let Some(a) = colors.get(4) {
        set_accent(s, *a);
    }
}

/// The Paragraph Spacing preset the document defaults match, or null (custom).
fn spacing_name(s: &Session) -> Option<&'static str> {
    let d = &s.doc.styles.default_para;
    let line = match d.line_spacing {
        Some(LineSpacing::Multiple(m)) => m,
        None => 1.0,
        _ => return None,
    };
    let (b, a) = (d.space_before.unwrap_or(0.0), d.space_after.unwrap_or(0.0));
    [
        ("none", 0.0, 0.0, 1.0),
        ("compact", 0.0, 4.0, 1.0),
        ("tight", 0.0, 6.0, 1.15),
        ("open", 0.0, 10.0, 1.15),
        ("relaxed", 0.0, 6.0, 1.5),
        ("double", 0.0, 8.0, 2.0),
        ("default", 0.0, 8.0, 1.15),
    ]
    .into_iter()
    .find(|(_, pb, pa, pl)| {
        (b - pb).abs() < 0.05 && (a - pa).abs() < 0.05 && (line - pl).abs() < 0.005
    })
    .map(|(n, ..)| n)
}

fn theme(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?;
    if let Some(list) = v.get("colors") {
        let colors = theme_colors(list)?;
        let (major, minor) = (
            p::str(v, "major").map(str::to_string),
            p::str(v, "minor").map(str::to_string),
        );
        if major.is_some() || minor.is_some() {
            let heading = major.unwrap_or_else(|| s.doc.settings.major_font.clone());
            let body = minor.unwrap_or_else(|| s.doc.settings.minor_font.clone());
            set_fonts(s, &heading, &body);
        }
        set_colors(s, &colors);
        s.doc.settings.theme_name = name.chars().take(200).collect();
        return sel_result(s);
    }
    let t = THEMES
        .iter()
        .find(|t| t.0.eq_ignore_ascii_case(name))
        .ok_or_else(|| CmdError::Params(format!("unknown theme `{name}`")))?;
    set_fonts(s, t.1, t.2);
    set_accent(s, t.3[0]);
    s.doc.settings.theme_name = t.0.into();
    let mut colors = s.doc.settings.theme_colors.clone();
    for (i, c) in t.3.iter().enumerate() {
        if let Some(x) = colors.get_mut(4 + i) {
            *x = *c;
        }
    }
    s.doc.settings.theme_colors = colors;
    sel_result(s)
}

/// `design.themeFile`: the theme of an Office Theme, Word document or Word template file, applied as `design.theme` applies an
/// explicit one. A colour slot the file does not give keeps the document's.
fn theme_file(s: &mut Session, v: &Value) -> CmdResult {
    let bytes = super::insert::base64_decode(p::req_str(v, "data")?)
        .ok_or_else(|| CmdError::Params("bad base64".into()))?;
    let no_theme = || CmdError::Failed("That file has no theme.".into());
    let file = ew_docx::drawingml::theme_in_file(&bytes).ok_or_else(no_theme)?;
    let elements = file.elements.ok_or_else(no_theme)?;
    let colors = elements.colors.unwrap_or_default();
    let (major, minor) = elements
        .fonts
        .map_or((None, None), |f| (f.major.latin, f.minor.latin));
    if colors.iter().all(Option::is_none) && major.is_none() && minor.is_none() {
        return Err(no_theme());
    }
    let own = &s.doc.settings.theme_colors;
    let colors: Vec<String> = colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            c.unwrap_or_else(|| own.get(i).copied().unwrap_or(Rgb::BLACK))
                .hex()
        })
        .collect();
    let mut args = json!({"name": file.name.as_deref().unwrap_or("Custom"), "colors": colors});
    if let Some(major) = major {
        args["major"] = json!(major);
    }
    if let Some(minor) = minor {
        args["minor"] = json!(minor);
    }
    theme(s, &args)
}

/// `doc`'s theme as `design.theme` takes it.
fn theme_payload(doc: &Document) -> Value {
    let t = &doc.settings;
    let colors: Vec<String> = t.theme_colors.iter().map(|c| c.hex()).collect();
    json!({"v": 1, "name": t.theme_name, "colors": colors, "major": t.major_font, "minor": t.minor_font})
}

/// `doc`'s styles and defaults, with only the lists its styles number with and their abstract lists.
fn style_set_payload(doc: &Document) -> Value {
    let used: HashSet<u32> = doc
        .styles
        .styles
        .iter()
        .filter_map(|st| st.para.numbering)
        .map(|n| n.num)
        .collect();
    let nums: Vec<Num> = doc
        .numbering
        .nums
        .iter()
        .filter(|n| used.contains(&n.id))
        .cloned()
        .collect();
    let abstracts = doc
        .numbering
        .abstracts
        .iter()
        .filter(|a| nums.iter().any(|n| n.abstract_id == a.id))
        .cloned()
        .collect();
    json!({"sheet": &*doc.styles, "numbering": Numbering { abstracts, nums }})
}

/// The document a saved style set stands for: `{"sheet", "numbering"?}` as [`style_set_payload`]
/// gives them.
fn style_set_document(v: &Value) -> Result<Document, CmdError> {
    let sheet: StyleSheet = serde_json::from_value(v.get("sheet").cloned().unwrap_or_default())
        .map_err(|e| CmdError::Params(format!("`sheet` is not a style sheet: {e}")))?;
    let numbering: Numbering = match v.get("numbering") {
        None | Some(Value::Null) => Numbering::default(),
        Some(n) => serde_json::from_value(n.clone())
            .map_err(|e| CmdError::Params(format!("`numbering` is not a list set: {e}")))?,
    };
    let mut doc = Document::new();
    *doc.styles_mut() = sheet;
    *doc.numbering_mut() = numbering;
    Ok(doc)
}

fn defaults_with(s: &mut Session, v: &Value) -> CmdResult {
    let defaults = v.get("defaults").filter(|d| !d.is_null());
    let mut base = match defaults
        .and_then(|d| d.get("styles"))
        .filter(|x| !x.is_null())
    {
        Some(styles) => style_set_document(styles)?,
        None => Document::new(),
    };
    let names: Vec<&str> = v
        .get("styles")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut ids = Vec::with_capacity(names.len());
    for name in names {
        let st = s
            .doc
            .styles
            .find(name)
            .ok_or_else(|| CmdError::Params(format!("no style `{name}`")))?;
        ids.push(st.id.clone());
    }
    copy_styles(&mut base, &s.doc, &ids);
    if p::bool(v, "docDefaults").unwrap_or(false) {
        let sheet = base.styles_mut();
        sheet.default_chr = s.doc.styles.default_chr.clone();
        sheet.default_para = s.doc.styles.default_para.clone();
    }
    let theme = defaults
        .and_then(|d| d.get("theme"))
        .cloned()
        .unwrap_or(Value::Null);
    Ok(json!({"v": 1, "theme": theme, "styles": style_set_payload(&base)}))
}

fn style_set(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("sheet").is_some() {
        let src = style_set_document(v)?;
        apply_template_styles(&mut s.doc, &src);
        return sel_result(s);
    }
    let name = p::req_str(v, "name")?;
    let accent = s
        .doc
        .settings
        .theme_colors
        .get(4)
        .copied()
        .unwrap_or(styles::HEADING_BLUE);
    let mut fresh = StyleSheet::builtin();
    let line = Border {
        style: BorderStyle::Single,
        width: 0.75,
        color: Some(accent),
        space: 1.0,
    };
    let named = s.doc.styles.theme_named;
    for st in &mut fresh.styles {
        st.name_theme(None);
        if !named {
            // A document that does not name the theme yet takes its values: its faces, and its accent as it is.
            if let Some(TextColor::Theme(_)) = st.chr.color {
                st.chr.color = Some(TextColor::Rgb(accent));
            }
            st.chr.fix(s.doc.settings.theme_scope());
        }
        let heading = st.id.starts_with("Heading") || st.id == "Title";
        match name {
            "basic" if heading => {
                st.chr.color = Some(TextColor::Rgb(Rgb(0x26, 0x26, 0x26)));
                st.chr.bold = Some(true);
            }
            "lines" if st.id == "Heading1" || st.id == "Title" => {
                st.para.borders = Some(Borders {
                    bottom: Some(line),
                    ..Default::default()
                })
            }
            "shaded" if st.id == "Heading1" => {
                st.para.shading = Some(accent);
                st.chr.color = Some(TextColor::Rgb(Rgb::WHITE));
            }
            "casual" if heading => st.chr.italic = Some(true),
            "centered" if heading => st.para.align = Some(ew_doc::Align::Center),
            "minimalist" if heading => {
                st.chr.caps = Some(true);
                st.chr.spacing = Some(1.0);
                st.chr.color = Some(TextColor::Rgb(Rgb(0x40, 0x40, 0x40)));
            }
            "title" if st.id == "Title" => st.chr.size = Some(36.0),
            _ => {}
        }
    }
    accent_borders(&mut fresh.styles, accent);
    // Overlay the set onto the document's sheet: every other style, the latent styles and the
    // document defaults stay as they are (no set defines its own defaults).
    for mut st in fresh.styles {
        match s.doc.styles_mut().styles.iter_mut().find(|x| x.id == st.id) {
            Some(old) => {
                st.default = old.default;
                st.locked = old.locked;
                st.builtin = old.builtin;
                *old = st;
            }
            None => s.doc.styles_mut().styles.push(st),
        }
    }
    sel_result(s)
}

fn para_spacing(s: &mut Session, v: &Value) -> CmdResult {
    let (before, after, line) = match p::req_str(v, "value")? {
        "none" => (0.0, 0.0, 1.0),
        "compact" => (0.0, 4.0, 1.0),
        "tight" => (0.0, 6.0, 1.15),
        "open" => (0.0, 10.0, 1.15),
        "relaxed" => (0.0, 6.0, 1.5),
        "double" => (0.0, 8.0, 2.0),
        _ => (0.0, 8.0, 1.15),
    };
    s.doc.styles_mut().default_para.space_before = Some(before);
    s.doc.styles_mut().default_para.space_after = Some(after);
    s.doc.styles_mut().default_para.line_spacing = Some(LineSpacing::Multiple(line));
    sel_result(s)
}

/// Grow or shrink every style's font size at once. Only explicit style sizes change (including
/// table style parts); styles that inherit one (via `based_on` or the defaults) follow, and runs
/// keep their own direct formatting.
fn scale_font_sizes(s: &mut Session, v: &Value) -> CmdResult {
    let (delta, percent) = (p::f32(v, "delta"), p::f32(v, "percent"));
    // A field that is present but not a number is an error, not "absent".
    if (v.get("delta").is_some() && delta.is_none())
        || (v.get("percent").is_some() && percent.is_none())
    {
        return Err(CmdError::Params(
            "`delta` and `percent` must be numbers".into(),
        ));
    }
    if delta.is_some() == percent.is_some() {
        return Err(CmdError::Params(
            "give exactly one of `delta` (points) or `percent`".into(),
        ));
    }
    if delta.is_some_and(|d| !(-1638.0..=1638.0).contains(&d) || d == 0.0)
        || percent.is_some_and(|x| !(-99.0..=1000.0).contains(&x) || x == 0.0)
    {
        return Err(CmdError::Params(
            "`delta` must be non-zero within ±1638 pt and `percent` non-zero within -99..1000"
                .into(),
        ));
    }
    let factor = 1.0 + percent.unwrap_or(0.0) / 100.0;
    let scale =
        |size: f32| ((size * factor + delta.unwrap_or(0.0)).clamp(1.0, 1638.0) * 2.0).round() / 2.0;
    let scale_chr = |c: &mut CharProps| {
        c.size = c.size.map(scale);
        c.size_cs = c.size_cs.map(scale);
    };
    let st = s.doc.styles_mut();
    // An unset document default resolves to the fallback size; make it explicit so inheriting styles follow.
    st.default_chr.size = Some(scale(
        st.default_chr
            .size
            .unwrap_or(ew_doc::props::DEFAULT_FONT_SIZE),
    ));
    st.default_chr.size_cs = st.default_chr.size_cs.map(scale);
    for style in &mut st.styles {
        scale_chr(&mut style.chr);
        if let Some(t) = style.table.as_mut() {
            for c in [
                &mut t.header_chr,
                &mut t.band_chr,
                &mut t.first_col_chr,
                &mut t.last_col_chr,
                &mut t.total_chr,
                &mut t.col_band_chr,
            ] {
                scale_chr(c);
            }
            for part in t.regions.values_mut() {
                scale_chr(&mut part.chr);
            }
        }
    }
    sel_result(s)
}

fn watermark(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "remove").unwrap_or(false) {
        s.doc.settings.watermark = None;
        return sel_result(s);
    }
    if let Some(pv) = v.get("picture") {
        return picture_watermark(s, pv);
    }
    let mut wm = s.doc.settings.watermark.clone().unwrap_or_default();
    // EasyWriter engine-gaps-rest: a text watermark replaces a picture one; the language picks the dialog's text list.
    if p::str(v, "text").is_some() || wm.text.is_empty() {
        wm.picture = None;
        if wm.text.is_empty() {
            wm.text = ew_doc::Watermark::default().text;
        }
    }
    if let Some(l) = v.get("lang") {
        wm.lang = l
            .as_str()
            .map(str::trim)
            .filter(|l| !l.is_empty() && l.len() <= 85)
            .map(str::to_string);
    }
    if let Some(t) = p::str(v, "text") {
        wm.text = t.chars().take(200).collect();
    }
    if let Some(d) = p::bool(v, "diagonal") {
        wm.diagonal = d;
    }
    if let Some(c) = p::str(v, "color").and_then(Rgb::parse) {
        wm.color = c;
    }
    if let Some(f) = p::str(v, "font").filter(|f| !f.trim().is_empty()) {
        wm.font = f.chars().take(64).collect();
    }
    if let Some(x) = p::bool(v, "semitransparent") {
        wm.semitransparent = x;
    }
    // A size in points is the box the text fills at that size (gap G44); null is Auto. A new text or font keeps the size.
    let size = match v.get("size") {
        Some(Value::Null) => None,
        Some(x) => x
            .as_f64()
            .filter(|f| f.is_finite() && *f > 0.0)
            .map(|f| f as f32),
        None => wm.size.map(|b| b[1]),
    };
    if ["size", "text", "font"].iter().any(|k| v.get(*k).is_some()) {
        wm.size = size.map(|pt| super::page::watermark_box(&wm.font, &wm.text, pt));
    }
    s.doc.settings.watermark = Some(Watermark { ..wm });
    sel_result(s)
}

/// EasyWriter engine-gaps-rest: Printed Watermark's Picture watermark: the picture (`data`, else the one there now) at `scale`
/// percent of its own size, or fitted to the first section's margins (Auto), washed out unless `washout` is false.
fn picture_watermark(s: &mut Session, pv: &Value) -> CmdResult {
    let old = s
        .doc
        .settings
        .watermark
        .as_ref()
        .and_then(|w| w.picture.clone());
    let media = match p::str(pv, "data") {
        Some(d) => {
            let bytes = super::insert::base64_decode(d)
                .ok_or_else(|| CmdError::Params("picture.data: bad base64".into()))?;
            if bytes.len() > 200 << 20 {
                return Err(CmdError::Failed("the picture is larger than 200 MB".into()));
            }
            let bytes = ew_geom::picture::upright(&bytes).unwrap_or(bytes);
            let ext = super::insert::image_ext(&bytes);
            s.doc.add_media(bytes, ext)
        }
        None => old
            .as_ref()
            .map(|p| p.media.clone())
            .ok_or_else(|| CmdError::Params("picture.data: the picture".into()))?,
    };
    // Its own size: pixels at 96 ppi, or a metafile's frame, as Insert › Pictures takes it.
    let bytes = s.doc.media.get(&media).cloned().unwrap_or_default();
    let (nw, nh) = match ew_geom::picture::probe(&bytes) {
        Ok(pic) => (pic.width as f32 * 0.75, pic.height as f32 * 0.75),
        Err(_) => ew_scene::metafile_size(&bytes)
            .map(|(w, h, _)| (w, h))
            .ok_or_else(|| CmdError::Failed("not a supported image".into()))?,
    };
    let scale = match pv.get("scale") {
        Some(Value::Null) => None,
        Some(x) => x
            .as_f64()
            .filter(|f| f.is_finite() && *f > 0.0)
            .map(|f| (f as f32).min(5000.0)),
        None => old.as_ref().and_then(|p| p.scale),
    };
    let size = match scale {
        Some(pct) => [nw * pct / 100.0, nh * pct / 100.0],
        None => {
            let (tw, th) = s
                .doc
                .sections()
                .first()
                .map(|(_, sp)| {
                    (
                        sp.text_width(),
                        sp.page_h - sp.margin_top - sp.margin_bottom,
                    )
                })
                .unwrap_or((468.0, 648.0));
            let k = (tw / nw.max(1.0)).min(th.max(1.0) / nh.max(1.0));
            [nw * k, nh * k]
        }
    };
    let washout = p::bool(pv, "washout").unwrap_or(old.as_ref().is_none_or(|p| p.washout));
    let base = s.doc.settings.watermark.clone().unwrap_or_default();
    s.doc.settings.watermark = Some(ew_doc::Watermark {
        picture: Some(ew_doc::WatermarkPicture {
            media,
            size,
            washout,
            scale,
        }),
        text: String::new(),
        ..base
    });
    sel_result(s)
}

/// Page borders of the caret's section (or every section with `applyTo: "document"`).
fn page_borders(s: &mut Session, v: &Value) -> CmdResult {
    let borders = match v.get("sides") {
        Some(sides) => Some(page_sides(sides)?).filter(Borders::any_visible),
        None => {
            let kind = p::str(v, "kind").unwrap_or("box");
            let style = p::str(v, "style")
                .map(BorderStyle::from_ooxml)
                .unwrap_or(BorderStyle::Single);
            let width = p::f32(v, "width").unwrap_or(1.0).clamp(
                if style.is_art() { 1.0 } else { 0.25 },
                if style.is_art() { 31.0 } else { 6.0 },
            );
            let color = p::str(v, "color").and_then(Rgb::parse);
            (kind != "none").then(|| {
                Borders::box_(Border {
                    style,
                    width,
                    color,
                    space: 24.0,
                })
            })
        }
    };
    let focus = s.sel.focus.path.0.first().copied().unwrap_or(0) as usize;
    let blocks: Vec<usize> = match p::str(v, "applyTo") {
        Some("document") => s.doc.sections().iter().map(|(end, _)| *end).collect(),
        Some("section") | None => vec![focus],
        Some(x) => return Err(CmdError::Params(format!("unknown `applyTo` `{x}`"))),
    };
    // EasyWriter (engine-gaps-styles): Borders and Shading's Page Border tab places them too: measured from the text or the
    // page edge, on every page, the first page only or all but it, and in front of or behind the text (`w:pgBorders`).
    let from_text = match p::str(v, "measureFrom") {
        Some("text") => Some(true),
        Some("edge") => Some(false),
        None => None,
        Some(x) => {
            return Err(CmdError::Params(format!(
                "unknown `measureFrom` `{x}` (text|edge)"
            )));
        }
    };
    let first_page = match p::str(v, "display") {
        Some("all") => Some(None),
        Some("firstPage") => Some(Some(true)),
        Some("notFirstPage") => Some(Some(false)),
        None => None,
        Some(x) => {
            return Err(CmdError::Params(format!(
                "unknown `display` `{x}` (all|firstPage|notFirstPage)"
            )));
        }
    };
    let behind = p::bool(v, "behind");
    for block in blocks {
        let sect = s.doc.section_mut(block);
        sect.page_borders = borders;
        if let Some(f) = from_text {
            sect.page_border_place.from_text = f;
        }
        if let Some(f) = first_page {
            sect.page_border_place.first_page = f;
        }
        if let Some(b) = behind {
            sect.page_border_place.behind = b;
        }
    }
    sel_result(s)
}

/// The page border sides of `v` ({top|left|bottom|right: {style?, width?, color?, space?}}): an art border (`apples`) takes
/// Word's art widths, 1 to 31 points, and every side its distance, 0 to 31 points (24 when not given, Word's default from the
/// page edge).
fn page_sides(v: &Value) -> Result<Borders, CmdError> {
    let obj = v
        .as_object()
        .ok_or_else(|| CmdError::Params("`sides` is an object".into()))?;
    let side = |k: &str| -> Option<Border> {
        let x = obj.get(k).filter(|x| x.is_object())?;
        let style = p::str(x, "style")
            .map(BorderStyle::from_ooxml)
            .unwrap_or(BorderStyle::Single);
        let (lo, hi) = if style.is_art() {
            (1.0, 31.0)
        } else {
            (0.25, 6.0)
        };
        let width = p::f32(x, "width")
            .unwrap_or(if style.is_art() { 16.0 } else { 0.5 })
            .clamp(lo, hi);
        let space = p::f32(x, "space").unwrap_or(24.0).clamp(0.0, 31.0);
        Some(Border {
            style,
            width,
            color: p::str(x, "color").and_then(Rgb::parse),
            space,
        })
    };
    Ok(Borders {
        top: side("top"),
        left: side("left"),
        bottom: side("bottom"),
        right: side("right"),
        between: None,
        inside_v: None,
    })
}

/// The page borders of the section holding the selection and where they sit (design.pageBorders' state): {sides, measureFrom,
/// display, behind}, sides null when it has none.
fn page_borders_state(s: &Session) -> Value {
    let block = s.sel.focus.path.0.first().copied().unwrap_or(0) as usize;
    let sections = s.doc.sections();
    let Some((_, sect)) = sections
        .iter()
        .find(|(end, _)| block <= *end)
        .or(sections.last())
    else {
        return Value::Null;
    };
    let place = sect.page_border_place;
    json!({
        "sides": sect.page_borders,
        "measureFrom": if place.from_text { "text" } else { "edge" },
        "display": match place.first_page { None => "all", Some(true) => "firstPage", Some(false) => "notFirstPage" },
        "behind": place.behind,
    })
}

#[cfg(test)]
mod tests {
    use ew_doc::numbering::{Level, ListKind};
    use ew_doc::props::{
        BorderStyle, ColorMod, ColorMods, FontName, FontScript, Ink, ModOp, NumRef, Rgb, TextColor,
        ThemeColor, ThemeFont, ThemeSlot,
    };
    use ew_doc::styles::{Style, StyleKind};
    use ew_doc::{CharProps, Document};
    use serde_json::{Value, json};

    use crate::Session;

    /// A theme of the app's catalogue, which shaded by `BF` gives 173A5B.
    fn harbour() -> Value {
        json!({
            "name": "Harbour", "major": "Georgia", "minor": "Segoe UI",
            "colors": ["000000", "FFFFFF", "44546A", "E7E6E6", "1F4E79", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47", "0563C1", "954F72"],
        })
    }

    /// The colour and the face that style `id` itself gives its text.
    fn drawn(doc: &Document, id: &str) -> (String, String) {
        let scope = doc.settings.theme_scope();
        let chr = &doc.styles.get(id).unwrap_or_else(|| panic!("{id}")).chr;
        let color = match chr.color.map(|c| c.ink(scope)) {
            Some(Ink::Rgb(c)) => c.hex(),
            Some(Ink::Auto) => "auto".into(),
            None => "none".into(),
        };
        let face = chr.face(FontScript::Latin, scope).unwrap_or("none");
        (color, face.into())
    }

    /// The first accent of a new document.
    const ACCENT: Rgb = Rgb(0x15, 0x60, 0x82);

    fn looks(color: &str, face: &str) -> (String, String) {
        (color.into(), face.into())
    }

    fn accent(shade: Option<i32>) -> TextColor {
        let mut mods = ColorMods::default();
        if let Some(val) = shade {
            mods.push(ColorMod {
                op: ModOp::WordShade,
                val,
            });
        }
        TextColor::Theme(ThemeColor {
            slot: ThemeSlot::Accent1,
            mods,
        })
    }

    /// Adds the paragraph style `id` with this text to `doc`.
    fn add_style(doc: &mut Document, id: &str, chr: CharProps) {
        doc.styles_mut().upsert(Style {
            id: id.into(),
            name: id.into(),
            kind: StyleKind::Paragraph,
            chr,
            ..Style::default()
        });
    }

    fn fixed(color: Rgb, face: &str) -> CharProps {
        CharProps {
            color: Some(TextColor::Rgb(color)),
            font: Some(face.into()),
            ..CharProps::default()
        }
    }

    /// The levels of the list `num` of `doc` numbers with.
    fn levels(doc: &Document, num: u32) -> Vec<Level> {
        let n = doc
            .numbering
            .nums
            .iter()
            .find(|n| n.id == num)
            .expect("the list is in the document");
        let a = doc
            .numbering
            .abstracts
            .iter()
            .find(|a| a.id == n.abstract_id)
            .expect("its abstract list");
        a.levels.clone()
    }

    /// A document whose Heading 1 is dark red and numbered, with a bulleted list no style uses.
    fn numbered_headings() -> (Session, u32) {
        let mut s = Session::new(Document::new());
        let num = s.doc.numbering_mut().add_list(ListKind::Numbered);
        s.doc.numbering_mut().add_list(ListKind::Bullet);
        let h = s.doc.styles_mut().get_mut("Heading1").expect("Heading 1");
        h.chr.color = Some(TextColor::Rgb(Rgb(0xc0, 0, 0)));
        h.para.numbering = Some(NumRef { num, level: 0 });
        (s, num)
    }

    fn heading_list(doc: &Document) -> u32 {
        doc.styles
            .get("Heading1")
            .and_then(|h| h.para.numbering)
            .expect("Heading 1 is numbered")
            .num
    }

    /// A style set saved from a document whose Heading 1 is numbered, applied to a blank document,
    /// numbers Heading 1 with a list that document holds, with the same levels; it carries only the
    /// lists its styles number with, and applied back to the document it came from it changes nothing.
    #[test]
    fn a_saved_style_set_brings_the_lists_its_styles_number_with() {
        let (mut a, num) = numbered_headings();
        let set = a.run("design.currentStyleSet", &json!({})).unwrap();
        assert_eq!(set["v"], 1);
        assert_eq!(
            set["numbering"]["nums"].as_array().map(Vec::len),
            Some(1),
            "only Heading 1's list"
        );
        let size = set.to_string().len();
        println!("style set of a blank document with one list: {size} bytes");
        assert!(
            size < 1 << 20,
            "a style set fits the store's 1 MiB: {size} bytes"
        );
        let mut b = Session::new(Document::new());
        b.run("design.styleSet", &set).unwrap();
        assert_eq!(levels(&b.doc, heading_list(&b.doc)), levels(&a.doc, num));
        let before = a.doc.clone();
        a.run("design.styleSet", &set).unwrap();
        assert!(a.doc.same_content(&before), "applied back, nothing changes");
    }

    /// The theme a document answers applies back to it with no change and gives a blank document
    /// the same theme; Reset to Theme from Template gives the theme of the template's form.
    #[test]
    fn a_theme_payload_and_a_templates_theme_apply_as_they_read() {
        let mut a = Session::new(Document::new());
        a.run("design.theme", &json!({"name": "Studio"})).unwrap();
        let theme = a.run("design.currentTheme", &json!({})).unwrap();
        assert_eq!(
            (
                theme["name"].as_str(),
                theme["major"].as_str(),
                theme["minor"].as_str()
            ),
            (Some("Studio"), Some("Georgia"), Some("Georgia"))
        );
        assert_eq!(theme["colors"].as_array().map(Vec::len), Some(12));
        let before = a.doc.clone();
        a.run("design.theme", &theme).unwrap();
        assert!(a.doc.same_content(&before), "applied back, nothing changes");
        let mut b = Session::new(Document::new());
        b.run("design.theme", &theme).unwrap();
        assert_eq!(b.run("design.currentTheme", &json!({})).unwrap(), theme);

        let form = serde_json::to_vec(&a.doc).expect("the engine form");
        let data = crate::cmd::insert::base64_encode(&form);
        let mut c = Session::new(Document::new());
        c.run(
            "tools.attachTemplate",
            &json!({"path": "super:template/6f1c2a8e-3b4d-4c5e-9f60-718293a4b5c6"}),
        )
        .unwrap();
        assert!(
            c.run("design.themeFromTemplate", &json!({})).is_err(),
            "a saved template needs its data"
        );
        c.run("design.themeFromTemplate", &json!({"data": data}))
            .unwrap();
        assert_eq!(c.run("design.currentTheme", &json!({})).unwrap(), theme);
    }

    /// Defaults for new documents take this document's Heading 1 (with its list) and its document
    /// defaults in and keep the theme they were given; a blank document given them has that Heading
    /// 1, and asking again with what came back changes nothing.
    #[test]
    fn defaults_take_the_documents_styles_and_its_defaults() {
        let (mut a, num) = numbered_headings();
        a.doc.styles_mut().default_chr.font = Some("Georgia".into());
        let theme = json!({"v": 1, "name": "Mine"});
        let ask = |defaults: &Value| json!({"defaults": defaults, "styles": ["heading 1"], "docDefaults": true});
        let d = a
            .run(
                "design.defaultsWith",
                &ask(&json!({"v": 1, "theme": theme, "styles": null})),
            )
            .unwrap();
        assert_eq!(d["theme"], theme);
        let mut b = Session::new(Document::new());
        b.run("design.styleSet", &d["styles"]).unwrap();
        let h1 = b.doc.styles.get("Heading1").unwrap();
        assert_eq!(h1.chr.color, Some(TextColor::Rgb(Rgb(0xc0, 0, 0))));
        assert_eq!(levels(&b.doc, heading_list(&b.doc)), levels(&a.doc, num));
        assert_eq!(b.doc.styles.default_chr.font, Some("Georgia".into()));
        assert_eq!(a.run("design.defaultsWith", &ask(&d)).unwrap(), d);
        assert!(
            a.run(
                "design.defaultsWith",
                &json!({"defaults": null, "styles": ["No Such Style"]})
            )
            .is_err()
        );
    }

    /// Borders and Shading's Page Border tab: an art border measured from the text on the first page only, behind the text,
    /// and the state the dialog reads back.
    #[test]
    fn page_borders_take_art_and_placement() {
        let mut s = Session::new(ew_doc::Document::from_text("Text"));
        let side = json!({"style": "apples", "width": 20, "space": 4});
        s.run(
            "design.pageBorders",
            &json!({"sides": {"top": side, "left": side, "bottom": side, "right": side}, "measureFrom": "text", "display": "firstPage", "behind": true}),
        )
        .unwrap();
        let sect = &s.doc.last_section;
        let top = sect.page_borders.and_then(|b| b.top).unwrap();
        assert!(matches!(top.style, BorderStyle::Art(_)));
        assert_eq!((top.width, top.space), (20.0, 4.0));
        assert!(sect.page_border_place.from_text && sect.page_border_place.behind);
        assert_eq!(sect.page_border_place.first_page, Some(true));
        let (_, v) = (s
            .registry
            .get("design.pageBorders")
            .and_then(|x| x.state)
            .expect("a state reader"))(&s);
        assert_eq!(
            (
                v["measureFrom"].clone(),
                v["display"].clone(),
                v["sides"]["top"]["style"].clone()
            ),
            (json!("text"), json!("firstPage"), json!({"art": "apples"})),
            "{v}"
        );
        s.run(
            "design.pageBorders",
            &json!({"kind": "none", "display": "all"}),
        )
        .unwrap();
        assert!(
            s.doc.last_section.page_borders.is_none()
                && s.doc.last_section.page_border_place.first_page.is_none()
        );
    }
    /// A relationships part: each kind and its target.
    fn rels(list: &[(&str, &str)]) -> String {
        let list: String = list
            .iter()
            .map(|(kind, target)| format!(r#"<Relationship Id="r-{kind}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{target}"/>"#))
            .collect();
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
        )
    }

    fn package(parts: &[(&str, String)]) -> Vec<u8> {
        use std::io::Write;
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, xml) in parts {
            zw.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(xml.as_bytes()).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    /// An Office Theme file's package in the real layout: `_rels/.rels` to its theme manager, whose relationships give the theme.
    fn thmx(theme: &str) -> Vec<u8> {
        package(&[
            (
                "_rels/.rels",
                rels(&[("officeDocument", "theme/theme/themeManager.xml")]),
            ),
            (
                "theme/theme/themeManager.xml",
                "<a:themeManager/>".to_owned(),
            ),
            (
                "theme/theme/_rels/themeManager.xml.rels",
                rels(&[("theme", "theme1.xml")]),
            ),
            ("theme/theme/theme1.xml", theme.to_owned()),
        ])
    }

    /// A Word file whose Heading 1 and Lead name its theme (Cambria, Calibri and 4472C4), and whose Heading 2 has the built-in
    /// heading colour and body face as its own.
    fn themed_file() -> Document {
        const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
        let style = |id: &str, name: &str, rpr: &str| {
            format!(
                r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:rPr>{rpr}</w:rPr></w:style>"#
            )
        };
        let styles: String = [
            style("Heading1", "heading 1", r#"<w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/><w:color w:val="2F5496" w:themeColor="accent1" w:themeShade="BF"/>"#),
            style("Heading2", "heading 2", r#"<w:rFonts w:ascii="Aptos" w:hAnsi="Aptos"/><w:color w:val="0F4761"/>"#),
            style("Lead", "Lead", r#"<w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/><w:color w:val="4472C4" w:themeColor="accent1"/>"#),
        ]
        .concat();
        let bytes = package(&[
            (
                "_rels/.rels",
                rels(&[("officeDocument", "word/document.xml")]),
            ),
            (
                "word/document.xml",
                format!(
                    r#"<w:document {W}><w:body><w:p><w:r><w:t>Text</w:t></w:r></w:p></w:body></w:document>"#
                ),
            ),
            (
                "word/_rels/document.xml.rels",
                rels(&[("styles", "styles.xml"), ("theme", "theme.xml")]),
            ),
            (
                "word/styles.xml",
                format!(r#"<w:styles {W}>{styles}</w:styles>"#),
            ),
            (
                "word/theme.xml",
                r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements>
<a:clrScheme name="T"><a:accent1><a:srgbClr val="4472C4"/></a:accent1></a:clrScheme>
<a:fontScheme name="T"><a:majorFont><a:latin typeface="Cambria"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme>
</a:themeElements></a:theme>"#
                    .to_owned(),
            ),
        ]);
        ew_docx::read(&bytes).expect("the file reads")
    }

    /// A new document's built-in headings follow its first theme change as the darkened accent, and one that an earlier build
    /// gave the plain accent follows it plain. A colour and a face of the document's own stay, a refused theme changes nothing,
    /// and one undo step takes back the theme, the references and the note that the styles hold them.
    #[test]
    fn a_first_theme_change_names_the_built_in_styles_in_one_undo_step() {
        let own = fixed(Rgb(0xc0, 0, 0), "Arial");
        let mut new = Document::new();
        add_style(&mut new, "Mine", own.clone());
        let mut stored = Document::new();
        add_style(&mut stored, "Mine", own);
        let heading1 = stored.styles_mut().get_mut("Heading1");
        heading1.expect("Heading 1").chr.color = Some(TextColor::Rgb(ACCENT));
        let mut form: Value =
            serde_json::from_slice(&stored.to_json().expect("it stores")).expect("the stored form");
        form["version"] = json!(35);
        assert!(!form.to_string().contains("themeNamed"));
        let mut stored: Document = serde_json::from_value(form).expect("it reads back");
        stored.upgrade().expect("an older form opens");

        for (doc, heading1) in [(new, "173A5B"), (stored, "1F4E79")] {
            let mut s = Session::new(doc);
            assert!(
                s.run("design.theme", &json!({"name": "No Such Theme"}))
                    .is_err()
            );
            assert!(
                s.run("design.themeColors", &json!({"colors": ["1F4E79"]}))
                    .is_err()
            );
            let before = s.doc.clone();
            assert!(!before.styles.theme_named, "a refused theme names nothing");
            s.run("design.theme", &harbour()).expect("the theme");
            let look = |id: &str| drawn(&s.doc, id);
            assert_eq!(look("Heading1"), looks(heading1, "Georgia"));
            assert_eq!(look("Heading2"), looks("173A5B", "Georgia"));
            assert_eq!(look("Heading3"), looks("173A5B", "Segoe UI"));
            assert_eq!(look("Title").1, "Georgia");
            assert_eq!(look("Mine"), looks("C00000", "Arial"));
            let scope = s.doc.settings.theme_scope();
            let body = s.doc.styles.default_chr.face(FontScript::Latin, scope);
            assert_eq!(body, Some("Segoe UI"));
            assert!(s.doc.styles.theme_named);

            assert!(s.undo());
            assert!(s.doc.same_content(&before), "one step takes it all back");
            assert!(!s.doc.styles.theme_named);
        }
    }

    /// Once the styles name the theme, what the user fixes by hand stays at every later theme change, the theme's own accent and
    /// faces included.
    #[test]
    fn a_fixed_colour_or_font_stays_at_the_second_theme_change() {
        let mut s = Session::new(Document::new());
        s.run("design.theme", &harbour()).expect("the first theme");
        for (id, chr) in [
            ("Heading1", fixed(Rgb(0x1f, 0x4e, 0x79), "Georgia")),
            ("Heading2", fixed(Rgb(0x0f, 0x47, 0x61), "Aptos")),
        ] {
            s.run("styles.define", &json!({"style": id, "chr": chr}))
                .unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        s.run("design.theme", &json!({"name": "Craft"}))
            .expect("the second theme");
        assert_eq!(drawn(&s.doc, "Heading1"), looks("1F4E79", "Georgia"));
        assert_eq!(drawn(&s.doc, "Heading2"), looks("0F4761", "Aptos"));
        assert_eq!(
            drawn(&s.doc, "Heading4"),
            looks("104861", "Aptos"),
            "the rest follow"
        );
    }

    /// In a Word file whose styles name the theme, those styles follow a theme change, and a heading with a face and a colour of
    /// its own keeps them although they are the built-in ones.
    #[test]
    fn a_word_file_that_names_the_theme_keeps_its_fixed_heading_font() {
        let mut s = Session::new(themed_file());
        assert_eq!(drawn(&s.doc, "Heading1"), looks("2F5496", "Cambria"));
        assert_eq!(drawn(&s.doc, "Lead"), looks("4472C4", "Calibri"));
        let before = s.doc.clone();
        s.run("design.theme", &harbour()).expect("the theme");
        assert_eq!(drawn(&s.doc, "Heading1"), looks("173A5B", "Georgia"));
        assert_eq!(drawn(&s.doc, "Lead"), looks("1F4E79", "Segoe UI"));
        assert_eq!(drawn(&s.doc, "Heading2"), looks("0F4761", "Aptos"));
        assert!(s.undo());
        assert!(s.doc.same_content(&before), "one step takes it all back");
    }

    /// A style set's own text colours stand over the theme's, its headings take the theme as the document's styles do, by value
    /// or by reference, and a style the set does not carry keeps its reference.
    #[test]
    fn a_style_set_keeps_its_own_colours_and_the_documents_references() {
        let lead = CharProps {
            color: Some(accent(None)),
            font: Some(FontName::Theme(ThemeFont::Minor)),
            ..CharProps::default()
        };
        for named in [false, true] {
            let mut s = Session::new(Document::new());
            if named {
                s.run("design.theme", &json!({"name": "Craft"}))
                    .expect("the theme a new document has");
            }
            add_style(&mut s.doc, "Lead", lead.clone());
            s.run("design.styleSet", &json!({"name": "shaded"}))
                .expect("shaded");
            let style = |id: &str| s.doc.styles.get(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(
                style("Heading1").chr.color,
                Some(TextColor::Rgb(Rgb::WHITE))
            );
            assert_eq!(style("Heading1").para.shading, Some(ACCENT));
            let (color, font) = if named {
                (accent(Some(0xbf)), FontName::Theme(ThemeFont::Major))
            } else {
                (TextColor::Rgb(ACCENT), "Aptos Display".into())
            };
            assert_eq!(style("Heading2").chr.color, Some(color));
            assert_eq!(style("Heading2").chr.font, Some(font));
            assert_eq!(style("Lead").chr, lead);
            assert_eq!(s.doc.styles.theme_named, named);

            s.run("design.styleSet", &json!({"name": "lines"}))
                .expect("lines");
            let borders = s.doc.styles.get("Heading1").and_then(|h| h.para.borders);
            let line = borders.and_then(|b| b.bottom).expect("a line under it");
            assert_eq!(line.color, Some(ACCENT));
        }
    }

    /// A sheet that comes in whole leaves the styles naming the theme only when it names the theme itself. Without that, the next
    /// theme change would leave its fixed built-in styles as they are.
    #[test]
    fn a_whole_sheet_leaves_the_theme_named_only_when_both_sheets_name_it() {
        for (own, set) in [(false, false), (false, true), (true, false), (true, true)] {
            let new = |named: bool| {
                let mut s = Session::new(Document::new());
                if named {
                    s.run("design.theme", &json!({"name": "Craft"}))
                        .expect("the theme a new document has");
                }
                s
            };
            let set_payload = new(set)
                .run("design.currentStyleSet", &json!({}))
                .expect("the set");
            let mut s = new(own);
            s.run("design.styleSet", &set_payload).expect("it applies");
            assert_eq!(s.doc.styles.theme_named, own && set, "{own} {set}");
            s.run("design.theme", &harbour()).expect("the next theme");
            assert_eq!(drawn(&s.doc, "Heading1"), looks("173A5B", "Georgia"));
        }
    }

    #[test]
    fn a_theme_file_applies_its_name_colours_and_fonts_in_one_undo_step() {
        let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Archway"><a:themeElements>
<a:clrScheme name="A"><a:dk1><a:srgbClr val="112233"/></a:dk1></a:clrScheme>
<a:fontScheme name="A"><a:majorFont><a:latin typeface="Gill Sans MT"/></a:majorFont><a:minorFont><a:latin typeface="Gill Sans MT"/></a:minorFont></a:fontScheme>
</a:themeElements></a:theme>"#;
        let mut s = Session::new(Document::new());
        let before = s.doc.settings.clone();
        let data = crate::cmd::insert::base64_encode(&thmx(theme));
        s.run("design.themeFile", &json!({ "data": data })).unwrap();
        let t = &s.doc.settings;
        assert_eq!(t.theme_name, "Archway");
        assert_eq!(t.theme_colors[0], Rgb(0x11, 0x22, 0x33));
        assert_eq!(
            t.theme_colors[1], before.theme_colors[1],
            "a slot the file does not give keeps the document's"
        );
        assert_eq!(
            (t.major_font.as_str(), t.minor_font.as_str()),
            ("Gill Sans MT", "Gill Sans MT")
        );
        assert!(s.undo());
        assert_eq!(
            (
                s.doc.settings.theme_name.as_str(),
                s.doc.settings.theme_colors[0]
            ),
            (before.theme_name.as_str(), before.theme_colors[0]),
            "one undo step takes it all back"
        );
    }

    #[test]
    fn a_file_with_no_theme_is_refused_and_changes_nothing() {
        let mut s = Session::new(Document::new());
        let rev = s.rev();
        let empty = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Empty"><a:themeElements/></a:theme>"#;
        for bytes in [thmx(empty), b"not a zip".to_vec()] {
            let data = crate::cmd::insert::base64_encode(&bytes);
            let err = s
                .run("design.themeFile", &json!({ "data": data }))
                .expect_err("no theme");
            assert_eq!(err.to_string(), "That file has no theme.");
        }
        assert_eq!(s.rev(), rev, "nothing changed");
    }
}

#[cfg(test)]
mod watermark_tests {
    use crate::Session;
    use ew_doc::Document;
    use serde_json::json;

    fn png(w: u32, h: u32) -> String {
        let mut out = Vec::new();
        image::RgbImage::new(w, h)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        crate::cmd::insert::base64_encode(&out)
    }

    /// Picture watermarks (engine-gaps-rest): Auto fits the margins, a scale takes the picture's own size, washout is kept,
    /// and all of it reads back from .docx; a text watermark's language does too.
    #[test]
    fn picture_and_language_watermarks_round_trip() {
        let mut s = Session::new(Document::from_text("Body"));
        s.run(
            "design.watermark",
            &json!({"picture": {"data": png(96, 48)}}),
        )
        .unwrap();
        let p = s
            .doc
            .settings
            .watermark
            .as_ref()
            .and_then(|w| w.picture.clone())
            .expect("a picture watermark");
        assert!(p.washout && p.scale.is_none());
        assert!(
            (p.size[0] / p.size[1] - 2.0).abs() < 0.01 && p.size[0] > 300.0,
            "fitted to the margins: {:?}",
            p.size
        );
        s.run(
            "design.watermark",
            &json!({"picture": {"scale": 200, "washout": false}}),
        )
        .unwrap();
        let p = s
            .doc
            .settings
            .watermark
            .as_ref()
            .and_then(|w| w.picture.clone())
            .unwrap();
        assert_eq!(
            (p.size, p.washout),
            ([144.0, 72.0], false),
            "96 x 48 px at 96 ppi, doubled"
        );
        let back = ew_docx::read(&ew_docx::write(&s.doc).unwrap()).unwrap();
        let q = back
            .settings
            .watermark
            .as_ref()
            .and_then(|w| w.picture.clone())
            .expect("read back");
        assert_eq!((q.size, q.washout), (p.size, false));
        assert_eq!(
            back.media.get(&q.media).map(|b| b.len()),
            s.doc.media.get(&p.media).map(|b| b.len())
        );
        s.run(
            "design.watermark",
            &json!({"text": "CONFIDENTIAL", "lang": "zh-HK"}),
        )
        .unwrap();
        let w = s.doc.settings.watermark.clone().unwrap();
        assert!(w.picture.is_none() && w.lang.as_deref() == Some("zh-HK"));
        let back = ew_docx::read(&ew_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(
            back.settings.watermark.and_then(|w| w.lang).as_deref(),
            Some("zh-HK")
        );
    }
}
