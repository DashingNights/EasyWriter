//! `w:rPr`, `w:pPr`, table/row/cell and section property readers.

use std::collections::HashMap;

use ew_doc::para::cap_alt;
use ew_doc::props::{
    Align, Border, BorderStyle, Borders, CellProps, CharProps, ColorMap, ColorMod, ColorMods,
    CombineBrackets, EastAsianLayout, FontName, FontScript, HeightRule, Highlight, LineSpacing,
    ModOp, NumRef, ParaProps, Rgb, RowProps, TabAlign, TabLeader, TabStop, TableFloat, TableLook,
    TableProps, TextColor, TextDirection, ThemeColor, ThemeFaces, ThemeFont, ThemeScope, ThemeSlot,
    Underline, VAlign, VMerge, VertAlign,
};
use ew_doc::section::{
    Columns, DocGrid, DocGridType, LineNumberRestart, LineNumbering, MAX_CHAR_SPACE,
    MAX_GRID_PITCH, NotePos, NoteProps, NoteRestart, NumFormat, PageVAlign, SectionProps,
    SectionStart,
};

use super::drawing_color::adjust_lum;
use crate::units::{int, line_multiple, measure, on_off, tw, u32_of};

/// A text frame (`w:framePr` without a drop cap, ECMA-376 §17.3.1.11), sizes and offsets in
/// points (clamped), names kept as OOXML writes them. EasyWriter: an attribute the element leaves out is `base`'s, the frame
/// of the paragraph's style, since Word takes a paragraph's own frame over its style's one attribute at a time (the Word
/// fixture's `<w:framePr w:wrap="around"/>` on a paragraph in a style framed 144 pt wide at the right, Word page 140).
pub(crate) fn text_frame(
    k: &El,
    base: Option<&ew_doc::props::TextFrame>,
) -> ew_doc::props::TextFrame {
    let len = |name: &str| {
        tw(k, name)
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-1584.0, 1584.0))
    };
    let word = |name: &str, allowed: &[&str], default: &str, base: Option<&String>| {
        k.attr(name)
            .filter(|v| allowed.contains(v))
            .map(str::to_string)
            .or_else(|| base.cloned())
            .unwrap_or_else(|| default.to_string())
    };
    let align = |name: &str, allowed: &[&str], base: Option<&Option<String>>| match k.attr(name) {
        Some(v) => allowed.contains(&v).then(|| v.to_string()),
        None => base.cloned().flatten(),
    };
    let set = |name: &str| k.attr(name).is_some();
    ew_doc::props::TextFrame {
        w: if set("w:w") {
            len("w:w").filter(|v| *v >= 0.0)
        } else {
            base.and_then(|b| b.w)
        },
        h: if set("w:h") {
            len("w:h").map(f32::abs)
        } else {
            base.and_then(|b| b.h)
        },
        h_exact: if set("w:hRule") {
            k.attr("w:hRule") == Some("exact")
        } else {
            base.is_some_and(|b| b.h_exact)
        },
        x: len("w:x").or(base.map(|b| b.x)).unwrap_or(0.0),
        y: len("w:y").or(base.map(|b| b.y)).unwrap_or(0.0),
        x_align: align(
            "w:xAlign",
            &["left", "center", "right", "inside", "outside"],
            base.map(|b| &b.x_align),
        ),
        y_align: align(
            "w:yAlign",
            &["top", "center", "bottom", "inside", "outside"],
            base.map(|b| &b.y_align),
        ),
        h_anchor: word(
            "w:hAnchor",
            &["text", "margin", "page"],
            "page",
            base.map(|b| &b.h_anchor),
        ),
        // EasyWriter engine-fidelity-4: Word places a frame without `w:vAnchor` from the margin (the Word fixture's Word 408:
        // `w:y="1441"` puts "Frame 5" 72 pt below the top margin, where `w:vAnchor="page"` puts "Frame 4" 72 pt from the top).
        v_anchor: word(
            "w:vAnchor",
            &["text", "margin", "page"],
            "margin",
            base.map(|b| &b.v_anchor),
        ),
        wrap: word(
            "w:wrap",
            &["around", "auto", "notBeside", "none", "tight", "through"],
            "auto",
            base.map(|b| &b.wrap),
        ),
        h_space: len("w:hSpace")
            .map(|v| v.max(0.0))
            .or(base.map(|b| b.h_space))
            .unwrap_or(0.0),
        v_space: len("w:vSpace")
            .map(|v| v.max(0.0))
            .or(base.map(|b| b.v_space))
            .unwrap_or(0.0),
        anchor_lock: k
            .attr("w:anchorLock")
            .map(|v| !matches!(v.trim(), "0" | "false" | "off"))
            .or(base.map(|b| b.anchor_lock))
            .unwrap_or(false),
    }
}
use crate::xml::El;

/// Word's names for a theme colour (`w:themeColor`, `w:clrSchemeMapping`): the theme's own twelve by index, then the four that
/// stand for one of them through the colour map.
pub(crate) const WORD_COLORS: [(&str, ThemeSlot); 16] = [
    ("dark1", ThemeSlot::Dk1),
    ("light1", ThemeSlot::Lt1),
    ("dark2", ThemeSlot::Dk2),
    ("light2", ThemeSlot::Lt2),
    ("accent1", ThemeSlot::Accent1),
    ("accent2", ThemeSlot::Accent2),
    ("accent3", ThemeSlot::Accent3),
    ("accent4", ThemeSlot::Accent4),
    ("accent5", ThemeSlot::Accent5),
    ("accent6", ThemeSlot::Accent6),
    ("hyperlink", ThemeSlot::Hlink),
    ("followedHyperlink", ThemeSlot::FolHlink),
    ("text1", ThemeSlot::Tx1),
    ("background1", ThemeSlot::Bg1),
    ("text2", ThemeSlot::Tx2),
    ("background2", ThemeSlot::Bg2),
];

/// The attributes of `w:clrSchemeMapping` and the name each maps, in [`ColorMap`]'s order.
pub(crate) const MAPPING_ATTRS: [(&str, ThemeSlot); 12] = [
    ("w:bg1", ThemeSlot::Bg1),
    ("w:t1", ThemeSlot::Tx1),
    ("w:bg2", ThemeSlot::Bg2),
    ("w:t2", ThemeSlot::Tx2),
    ("w:accent1", ThemeSlot::Accent1),
    ("w:accent2", ThemeSlot::Accent2),
    ("w:accent3", ThemeSlot::Accent3),
    ("w:accent4", ThemeSlot::Accent4),
    ("w:accent5", ThemeSlot::Accent5),
    ("w:accent6", ThemeSlot::Accent6),
    ("w:hyperlink", ThemeSlot::Hlink),
    ("w:followedHyperlink", ThemeSlot::FolHlink),
];

/// Context for property reading: theme fonts and colours, and style id aliases.
#[derive(Default)]
pub struct PropCtx {
    pub major_font: String,
    pub minor_font: String,
    /// The theme's complex-script fonts (`a:cs`), which the `…Bidi` theme slots fall back on.
    pub major_cs: String,
    pub minor_cs: String,
    /// The theme's per-script fonts (`a:font script="Arab" typeface="…"`).
    pub major_scripts: Vec<(String, String)>,
    pub minor_scripts: Vec<(String, String)>,
    /// The script (ISO 15924) of `w:themeFontLang/@w:bidi`, which picks the font a `…Bidi` theme
    /// slot names. `None` = the settings name no bidi language.
    pub bidi_script: Option<&'static str>,
    /// EasyWriter: the theme's East Asian fonts (`a:ea`, often empty) and the script of `w:themeFontLang/@w:eastAsia`,
    /// which pick the font an `…EastAsia` theme slot names.
    pub major_ea: String,
    pub minor_ea: String,
    pub ea_script: Option<&'static str>,
    /// The theme's colour scheme (dk1, lt1, dk2, lt2, accent1..6, hlink, folHlink); empty when the
    /// package has none, and then `w:themeColor` falls back to the fixed colour.
    pub theme_colors: Vec<Rgb>,
    /// `w:clrSchemeMapping`.
    pub color_map: ColorMap,
    /// Style id renames (e.g. a localized default paragraph style id → `Normal`).
    pub alias: HashMap<String, String>,
    /// The theme's colours (for WordArt effects in theme colours).
    pub theme: Vec<Rgb>,
}

/// A `w:numPr` that gives a level (`w:ilvl`) and no list (`w:numId`): the list is the one the
/// paragraph's style chain uses (ECMA-376 §17.3.1.19). A placeholder while reading, never left in
/// a document (`resolve_list_levels`).
pub(crate) const LEVEL_ONLY: u32 = u32::MAX;

/// The font Word draws a `minorBidi`/`majorBidi` theme slot in when the settings name no bidi
/// language, or the theme has no font for it.
const BIDI_THEME_FALLBACK_FONT: &str = "Times New Roman";

/// The script a language tag is written in, as a theme's `a:font script` names it (ISO 15924, and
/// Office's own `Uigh` for Uyghur and `Viet` for Vietnamese): an explicit script subtag
/// (`ku-Arab`), else the language's usual script. Languages not listed are taken as Latin.
pub(crate) fn lang_script(tag: &str) -> &'static str {
    const SCRIPTS: &[&str] = &[
        "Arab", "Armn", "Beng", "Cans", "Cher", "Cyrl", "Deva", "Ethi", "Geor", "Grek", "Gujr",
        "Guru", "Hang", "Hans", "Hant", "Hebr", "Jpan", "Khmr", "Knda", "Laoo", "Latn", "Mlym",
        "Mong", "Mymr", "Orya", "Sinh", "Syrc", "Taml", "Telu", "Tfng", "Thaa", "Thai", "Tibt",
        "Uigh", "Viet", "Yiii",
    ];
    let mut parts = tag.split(['-', '_']).filter(|p| !p.is_empty());
    let lang = parts.next().unwrap_or_default().to_ascii_lowercase();
    let rest: Vec<&str> = parts.take(8).collect();
    if let Some(s) = rest
        .iter()
        .find_map(|p| SCRIPTS.iter().find(|s| s.eq_ignore_ascii_case(p)))
    {
        return s;
    }
    match lang.as_str() {
        "ar" | "fa" | "ur" | "ps" | "sd" | "ckb" | "prs" => "Arab",
        "ug" => "Uigh",
        "vi" => "Viet",
        "he" | "yi" => "Hebr",
        "syr" => "Syrc",
        "dv" => "Thaa",
        "th" => "Thai",
        "hi" | "mr" | "ne" | "sa" | "kok" => "Deva",
        "bn" | "as" => "Beng",
        // Measured in Word: Punjabi takes the Arabic-script font in Pakistan, Gurmukhi elsewhere.
        "pa" if rest.iter().any(|p| p.eq_ignore_ascii_case("pk")) => "Arab",
        "pa" => "Guru",
        "gu" => "Gujr",
        "or" => "Orya",
        "ta" => "Taml",
        "te" => "Telu",
        "kn" => "Knda",
        "ml" => "Mlym",
        "si" => "Sinh",
        "lo" => "Laoo",
        "km" => "Khmr",
        "bo" => "Tibt",
        "my" => "Mymr",
        "am" | "ti" => "Ethi",
        "chr" => "Cher",
        "iu" => "Cans",
        "ii" => "Yiii",
        "ka" => "Geor",
        "hy" => "Armn",
        "el" => "Grek",
        "ja" => "Jpan",
        "ko" => "Hang",
        "zh" if rest
            .iter()
            .any(|p| ["tw", "hk", "mo"].iter().any(|r| r.eq_ignore_ascii_case(p))) =>
        {
            "Hant"
        }
        "zh" => "Hans",
        _ => "Latn",
    }
}

/// The list a level-only `numPr` refers to: the nearest numbering in style `style`'s based-on chain
/// (its own included) that names a list. `None` when no style in the chain has one.
pub(crate) fn chain_list(sheet: &ew_doc::styles::StyleSheet, style: &str) -> Option<u32> {
    sheet
        .chain(style)
        .iter()
        .rev()
        .filter_map(|s| s.para.numbering)
        .map(|n| n.num)
        .find(|n| *n != LEVEL_ONLY)
}

/// Resolve level-only numbering in `p` against its style chain (`style` when it has none).
pub(crate) fn resolve_level_only(
    sheet: &ew_doc::styles::StyleSheet,
    p: &mut ParaProps,
    style: &str,
) {
    if let Some(n) = p.numbering.as_mut().filter(|n| n.num == LEVEL_ONLY) {
        match chain_list(sheet, p.style.as_deref().unwrap_or(style)) {
            Some(num) => n.num = num,
            None => p.numbering = None,
        }
    }
}

impl PropCtx {
    /// The theme's colours and fonts as they are read, under the file's colour map.
    pub fn scope(&self) -> ThemeScope<'_> {
        ThemeScope {
            colors: &self.theme_colors,
            map: &self.color_map,
            major: ThemeFaces {
                latin: &self.major_font,
                ea: &self.major_ea,
                cs: &self.major_cs,
            },
            minor: ThemeFaces {
                latin: &self.minor_font,
                ea: &self.minor_ea,
                cs: &self.minor_cs,
            },
        }
    }

    pub fn style_id(&self, id: &str) -> String {
        self.alias
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    }

    fn theme_font(&self, t: &str) -> Option<String> {
        let major = t.starts_with("major");
        let latin = if major {
            &self.major_font
        } else {
            &self.minor_font
        };
        if t.ends_with("Bidi") {
            return Some(self.bidi_theme_font(major));
        }
        (!latin.is_empty()).then(|| latin.clone())
    }

    /// EasyWriter: the font a `majorEastAsia`/`minorEastAsia` theme slot names: the theme's `a:ea`, else its font for the
    /// script of `w:themeFontLang/@w:eastAsia` (the Word fixture's theme leaves `a:ea` empty and names 等线, DengXian,
    /// for Hans, which Word draws its zh-CN text in). `None` leaves the font to inherit.
    pub(super) fn ea_theme_font(&self, t: &str) -> Option<String> {
        let major = t.starts_with("major");
        let (ea, scripts) = if major {
            (&self.major_ea, &self.major_scripts)
        } else {
            (&self.minor_ea, &self.minor_scripts)
        };
        if !ea.is_empty() {
            return Some(ea.clone());
        }
        let script = self.ea_script?;
        scripts
            .iter()
            .find(|(s, _)| s == script)
            .map(|(_, f)| f.clone())
    }

    /// The font a `majorBidi`/`minorBidi` theme slot names. Measured in Word for Mac: the theme's
    /// font for the script of the settings' `w:themeFontLang/@w:bidi` (its `a:latin` for a Latin
    /// language), else the theme's `a:cs`, else Times New Roman; with no bidi language there,
    /// Times New Roman whatever the theme says. The run's own `w:lang` plays no part.
    pub(super) fn bidi_theme_font(&self, major: bool) -> String {
        let (latin, cs, scripts) = if major {
            (&self.major_font, &self.major_cs, &self.major_scripts)
        } else {
            (&self.minor_font, &self.minor_cs, &self.minor_scripts)
        };
        let named = |f: &String| (!f.is_empty()).then(|| f.clone());
        let Some(script) = self.bidi_script else {
            return BIDI_THEME_FALLBACK_FONT.to_string();
        };
        let by_script = if script == "Latn" {
            named(latin)
        } else {
            scripts
                .iter()
                .find(|(s, _)| s == script)
                .and_then(|(_, f)| named(f))
        };
        by_script
            .or_else(|| named(cs))
            .unwrap_or_else(|| BIDI_THEME_FALLBACK_FONT.to_string())
    }

    /// The font a theme slot `t` of `w:rFonts` names for text of `script`: the theme's own font where `t` is that script's
    /// slot, else the face `t` stands for. `None` where the theme gives no face.
    fn slot_font(&self, t: &str, script: FontScript) -> Option<FontName> {
        let face = match script {
            FontScript::EastAsian => self.ea_theme_font(t),
            FontScript::Latin | FontScript::Complex => self.theme_font(t),
        }?;
        Some(match (script, t) {
            (FontScript::Latin, "majorAscii" | "majorHAnsi")
            | (FontScript::EastAsian, "majorEastAsia")
            | (FontScript::Complex, "majorBidi") => FontName::Theme(ThemeFont::Major),
            (FontScript::Latin, "minorAscii" | "minorHAnsi")
            | (FontScript::EastAsian, "minorEastAsia")
            | (FontScript::Complex, "minorBidi") => FontName::Theme(ThemeFont::Minor),
            _ => FontName::Face(face),
        })
    }

    /// The theme colour `e` names in `attr` (`w:themeColor`, `w:themeFill`), with its `tint` and `shade` (hex bytes). When
    /// given it supersedes the fixed colour; `None` leaves the fixed one: `attr` names no theme colour, or the theme has none.
    fn theme_ref(&self, e: &El, attr: &str, tint: &str, shade: &str) -> Option<ThemeColor> {
        let name = e.attr(attr)?;
        let (_, slot) = *WORD_COLORS.iter().find(|(n, _)| *n == name)?;
        self.theme_colors.get(slot.index(&self.color_map))?;
        let mut mods = ColorMods::default();
        for (a, op) in [(tint, ModOp::WordTint), (shade, ModOp::WordShade)] {
            if let Some(byte) = e
                .attr(a)
                .and_then(|v| u8::from_str_radix(v.trim(), 16).ok())
            {
                mods.push(ColorMod {
                    op,
                    val: byte.into(),
                })?;
            }
        }
        Some(ThemeColor { slot, mods })
    }

    /// The colour [`Self::theme_ref`] stands for in this file, its tint and shade applied to the HSL luminance as Word does.
    fn theme_color(&self, e: &El, attr: &str, tint: &str, shade: &str) -> Option<Rgb> {
        let named = self.theme_ref(e, attr, tint, shade)?;
        let mut c = *self.theme_colors.get(named.slot.index(&self.color_map))?;
        for m in named.mods.iter() {
            let byte = f64::from(m.val) / 255.0;
            let light = if m.op == ModOp::WordTint {
                1.0 - byte
            } else {
                0.0
            };
            c = adjust_lum(c, |l| l * byte + light);
        }
        Some(c)
    }

    /// `w:shd`: its fill colour (a theme fill first), or a solid pattern's colour.
    pub fn shd_fill(&self, e: &El) -> Option<Rgb> {
        if let Some(c) = self.theme_color(e, "w:themeFill", "w:themeFillTint", "w:themeFillShade") {
            return Some(c);
        }
        // A solid pattern without a fill is painted in its pattern colour, a theme one first.
        if e.attr("w:val") == Some("solid")
            && e.attr("w:fill").and_then(Rgb::parse).is_none()
            && let Some(c) = self.theme_color(e, "w:themeColor", "w:themeTint", "w:themeShade")
        {
            return Some(c);
        }
        shd_fill(e)
    }

    pub fn rpr(&self, e: &El) -> CharProps {
        let mut c = CharProps::default();
        for k in e.els() {
            match k.name.as_str() {
                "w:rStyle" => {
                    c.style = k
                        .attr("w:val")
                        .filter(|v| !v.is_empty())
                        .map(|v| self.style_id(v))
                }
                "w:rFonts" => {
                    // A theme font supersedes the fixed font beside it (`w:asciiTheme` over
                    // `w:ascii`, `w:hAnsiTheme` over `w:hAnsi`).
                    let named = |a: &str| k.attr(a).filter(|f| !f.is_empty()).map(FontName::from);
                    let themed =
                        |a: &str, script| k.attr(a).and_then(|t| self.slot_font(t, script));
                    // `w:eastAsia` and `w:cs` name fonts for other scripts and stay in `font_ea` /
                    // `font_cs`: `w:hint` only picks between them for ambiguous characters, never for
                    // Latin letters. A Normal style with only `w:eastAsia`/`w:cs` keeps the
                    // `docDefaults` font, and so does a hinted run, as in Word.
                    c.font = themed("w:asciiTheme", FontScript::Latin)
                        .or_else(|| named("w:ascii"))
                        .or_else(|| themed("w:hAnsiTheme", FontScript::Latin))
                        .or_else(|| named("w:hAnsi"));
                    // The complex-script font (Persian, Arabic, Hebrew text). EasyWriter: a `w:cstheme` font supersedes
                    // `w:cs` as the other theme fonts do theirs, through `bidi_theme_font` (the Word fixture's `minorBidi`,
                    // with `w:themeFontLang/@w:bidi` ar-SA, draws its Arabic and Hebrew text and labels in Arial).
                    c.font_cs = themed("w:cstheme", FontScript::Complex).or_else(|| {
                        k.attr("w:cs")
                            .filter(|f| !f.is_empty() && f.len() < 256)
                            .map(FontName::from)
                    });
                    // The East Asian font (Chinese, Japanese, Korean text). EasyWriter: a `w:eastAsiaTheme` font
                    // supersedes `w:eastAsia`, as the other theme fonts do theirs.
                    c.font_ea = themed("w:eastAsiaTheme", FontScript::EastAsian).or_else(|| {
                        k.attr("w:eastAsia")
                            .filter(|f| !f.is_empty() && f.len() < 256)
                            .map(FontName::from)
                    });
                }
                "w:b" => c.bold = Some(on_off(k)),
                "w:bCs" => c.bold_cs = Some(on_off(k)),
                "w:i" => c.italic = Some(on_off(k)),
                "w:iCs" => c.italic_cs = Some(on_off(k)),
                "w:cs" => c.cs = Some(on_off(k)),
                "w:caps" => c.caps = Some(on_off(k)),
                "w:smallCaps" => c.small_caps = Some(on_off(k)),
                "w:strike" => c.strike = Some(on_off(k)),
                "w:dstrike" => c.double_strike = Some(on_off(k)),
                "w:outline" => c.outline = Some(on_off(k)),
                "w:shadow" => c.shadow = Some(on_off(k)),
                "w:emboss" => c.emboss = Some(on_off(k)),
                "w:imprint" => c.engrave = Some(on_off(k)),
                "w:noProof" => c.no_proof = Some(on_off(k)),
                "w:vanish" => c.hidden = Some(on_off(k)),
                // EasyWriter: on a paragraph mark, the style separator.
                "w:specVanish" => c.spec_vanish = Some(on_off(k)),
                "w:rtl" => c.rtl = Some(on_off(k)),
                "w:color" => {
                    c.color = match (
                        self.theme_ref(k, "w:themeColor", "w:themeTint", "w:themeShade"),
                        k.attr("w:val"),
                    ) {
                        (Some(t), _) => Some(TextColor::Theme(t)),
                        (None, Some(v)) if v.eq_ignore_ascii_case("auto") => Some(TextColor::Auto),
                        (None, Some(v)) => Rgb::parse(v).map(TextColor::Rgb),
                        (None, None) => None,
                    }
                }
                "w:spacing" => c.spacing = tw(k, "w:val").map(|v| v.clamp(-1584.0, 1584.0)),
                "w:w" => {
                    c.scale = k
                        .attr("w:val")
                        .and_then(|v| measure(v.trim_end_matches('%'), 1.0))
                        .map(|v| v.clamp(1.0, 600.0))
                }
                "w:kern" => {
                    c.kern = k
                        .attr("w:val")
                        .and_then(|v| measure(v, 2.0))
                        .map(|v| v.clamp(0.0, 1638.0))
                }
                // EasyWriter: emphasis marks were dropped on reading.
                "w:em" => {
                    c.em = Some(ew_doc::props::EmphasisMark::from_ooxml(
                        k.attr("w:val").unwrap_or("none"),
                    ))
                }
                "w:position" => {
                    c.position = k
                        .attr("w:val")
                        .and_then(|v| measure(v, 2.0))
                        .map(|v| v.clamp(-1584.0, 1584.0))
                }
                "w:sz" => {
                    c.size = k
                        .attr("w:val")
                        .and_then(|v| measure(v, 2.0))
                        .filter(|v| *v > 0.0)
                        .map(|v| v.clamp(1.0, 1638.0))
                }
                "w:szCs" => {
                    c.size_cs = k
                        .attr("w:val")
                        .and_then(|v| measure(v, 2.0))
                        .filter(|v| *v > 0.0)
                        .map(|v| v.clamp(1.0, 1638.0))
                }
                "w:highlight" => c.highlight = k.attr("w:val").map(Highlight::from_ooxml),
                "w:u" => {
                    // w:val has no default in the schema: without it Word draws no underline
                    c.underline = k.attr("w:val").map(Underline::from_ooxml);
                    c.underline_color = self
                        .theme_color(k, "w:themeColor", "w:themeTint", "w:themeShade")
                        .or_else(|| k.attr("w:color").and_then(Rgb::parse));
                }
                "w:bdr" => c.border = Some(border(k)),
                "w:shd" => c.shading = self.shd_fill(k),
                "w:fitText" => {
                    c.fit_text = tw(k, "w:val").map(|width| ew_doc::props::FitText {
                        width,
                        id: k.attr("w:id").and_then(|v| v.trim().parse().ok()),
                    })
                }
                "w:vertAlign" => {
                    c.vert_align = k.attr("w:val").map(|v| match v {
                        "superscript" => VertAlign::Superscript,
                        "subscript" => VertAlign::Subscript,
                        _ => VertAlign::Baseline,
                    })
                }
                "w:eastAsianLayout" => {
                    let l = east_asian_layout(k);
                    c.east_asian_layout = (l != EastAsianLayout::default()).then_some(l);
                }
                "w:lang" => {
                    c.lang = k
                        .attr("w:val")
                        .map(str::trim)
                        .filter(|v| !v.is_empty() && v.len() < 64)
                        .map(str::to_string);
                    c.lang_bidi = k
                        .attr("w:bidi")
                        .map(str::trim)
                        .filter(|v| !v.is_empty() && v.len() < 64)
                        .map(str::to_string);
                    c.lang_ea = k
                        .attr("w:eastAsia")
                        .map(str::trim)
                        .filter(|v| !v.is_empty() && v.len() < 64)
                        .map(str::to_string);
                }
                "w14:ligatures" => {
                    c.ligatures = k
                        .attr("w14:val")
                        .and_then(ew_doc::props::Ligatures::from_ooxml)
                }
                "w14:numForm" | "w14:numSpacing" | "w14:stylisticSets" | "w14:cntxtAlts" => {
                    typography(k, &mut c)
                }
                n if n.starts_with("w14:") => {
                    let fx = c.text_effects.get_or_insert_with(Default::default);
                    super::wordart::read(k, &self.theme, fx);
                    if fx.is_empty() {
                        c.text_effects = None;
                    }
                }
                _ => {}
            }
        }
        c
    }

    /// `w:pPr` (without `w:sectPr`; `w:rPr` is the paragraph mark, returned separately).
    pub fn ppr(&self, e: &El) -> (ParaProps, CharProps) {
        // (`w:numPr` with a level and no list sets `LEVEL_ONLY`, resolved by the caller.)
        let mut p = ParaProps::default();
        let mut mark = CharProps::default();
        for k in e.els() {
            match k.name.as_str() {
                "w:pStyle" => {
                    p.style = k
                        .attr("w:val")
                        .filter(|v| !v.is_empty())
                        .map(|v| self.style_id(v))
                }
                "w:keepNext" => p.keep_next = Some(on_off(k)),
                "w:keepLines" => p.keep_lines = Some(on_off(k)),
                "w:pageBreakBefore" => p.page_break_before = Some(on_off(k)),
                "w:widowControl" => p.widow_control = Some(on_off(k)),
                "w:contextualSpacing" => p.contextual_spacing = Some(on_off(k)),
                "w:mirrorIndents" => p.mirror_indents = Some(on_off(k)),
                "w:suppressAutoHyphens" => p.suppress_hyphens = Some(on_off(k)),
                "w:suppressLineNumbers" => p.suppress_line_numbers = Some(on_off(k)),
                "w:bidi" => p.bidi = Some(on_off(k)),
                "w:kinsoku" => p.kinsoku = Some(on_off(k)),
                "w:wordWrap" => p.word_wrap = Some(on_off(k)),
                "w:overflowPunct" => p.overflow_punct = Some(on_off(k)),
                "w:topLinePunct" => p.top_line_punct = Some(on_off(k)),
                "w:autoSpaceDE" => p.auto_space_de = Some(on_off(k)),
                "w:autoSpaceDN" => p.auto_space_dn = Some(on_off(k)),
                "w:snapToGrid" => p.snap_to_grid = Some(on_off(k)),
                "w:framePr" => {
                    if let Some(kind @ ("drop" | "margin")) = k.attr("w:dropCap") {
                        p.drop_cap = Some(
                            k.attr("w:lines").and_then(u32_of).unwrap_or(3).clamp(1, 10) as u8,
                        );
                        p.drop_cap_margin = (kind == "margin").then_some(true);
                        p.drop_cap_distance = tw(k, "w:hSpace")
                            .filter(|d| d.is_finite() && *d > 0.0)
                            .map(|d| d.min(ew_doc::resolve::MAX_DROP_CAP_DISTANCE));
                    } else {
                        p.frame = Some(text_frame(k, None));
                    }
                }
                "w:numPr" => {
                    let num = k.child_val("w:numId").and_then(u32_of);
                    let ilvl = k.child_val("w:ilvl").and_then(u32_of);
                    let level = ilvl.unwrap_or(0).min(8) as u8;
                    match (num, ilvl) {
                        (Some(num), _) => p.numbering = Some(NumRef { num, level }),
                        // A level without a list: the list comes from the based-on style, as in
                        // a Heading 3 that only says "level 3" of Heading 2's list. Resolved once
                        // the styles are read (`resolve_list_levels`).
                        (None, Some(_)) => {
                            p.numbering = Some(NumRef {
                                num: LEVEL_ONLY,
                                level,
                            })
                        }
                        (None, None) => {}
                    }
                }
                "w:pBdr" => p.borders = Some(borders(k)),
                "w:shd" => p.shading = self.shd_fill(k),
                "w:tabs" => {
                    let tabs: Vec<TabStop> =
                        k.children("w:tab").take(64).filter_map(tab_stop).collect();
                    p.tabs = Some(tabs);
                }
                "w:spacing" => {
                    if let Some(v) = tw(k, "w:before") {
                        p.space_before = Some(v.max(0.0));
                    }
                    if let Some(v) = tw(k, "w:after") {
                        p.space_after = Some(v.max(0.0));
                    }
                    // HTML-style automatic spacing; "0" switches an inherited one off.
                    let auto = |name| {
                        k.attr(name)
                            .map(|v| matches!(v.trim(), "1" | "true" | "on"))
                    };
                    if let Some(a) = auto("w:beforeAutospacing") {
                        p.space_before_auto = Some(a);
                    }
                    if let Some(a) = auto("w:afterAutospacing") {
                        p.space_after_auto = Some(a);
                    }
                    if let Some(line) = k.attr("w:line") {
                        // Word reads the rule case-insensitively (`atleast` is seen in the wild).
                        let rule = k.attr("w:lineRule").unwrap_or("auto").to_ascii_lowercase();
                        p.line_spacing = match rule.as_str() {
                            "exact" => measure(line, 20.0).map(|v| LineSpacing::Exactly(v.abs())),
                            "atleast" => measure(line, 20.0).map(|v| LineSpacing::AtLeast(v.abs())),
                            // Strict OOXML writes the height with a unit (`13.90pt`, #2329).
                            _ => line_multiple(line)
                                .map(|v| LineSpacing::Multiple(v.abs().clamp(0.06, 132.0))),
                        };
                    }
                }
                "w:ind" => {
                    if let Some(v) = tw(k, "w:left").or_else(|| tw(k, "w:start")) {
                        p.indent_left = Some(v);
                    }
                    if let Some(v) = tw(k, "w:right").or_else(|| tw(k, "w:end")) {
                        p.indent_right = Some(v);
                    }
                    if let Some(v) = tw(k, "w:hanging") {
                        p.indent_first = Some(-v);
                    } else if let Some(v) = tw(k, "w:firstLine") {
                        p.indent_first = Some(v);
                    }
                    // Character units (hundredths of a character), which win when non-zero.
                    let chars = |a: &str| {
                        k.attr(a)
                            .and_then(int)
                            .map(|v| v.clamp(-158_400, 158_400) as f32 / 100.0)
                    };
                    if let Some(v) = chars("w:leftChars").or_else(|| chars("w:startChars")) {
                        p.indent_left_chars = Some(v);
                    }
                    if let Some(v) = chars("w:rightChars").or_else(|| chars("w:endChars")) {
                        p.indent_right_chars = Some(v);
                    }
                    match (chars("w:hangingChars"), chars("w:firstLineChars")) {
                        (Some(h), f) if h != 0.0 || f.is_none() => p.indent_first_chars = Some(-h),
                        (_, Some(f)) => p.indent_first_chars = Some(f),
                        _ => {}
                    }
                }
                "w:jc" => p.align = k.attr("w:val").map(align),
                "w15:collapsed" => p.collapsed = Some(on_off(k)),
                "w:outlineLvl" => {
                    p.outline_level = k.attr("w:val").and_then(u32_of).map(|v| v.min(9) as u8)
                }
                "w:rPr" => mark = self.rpr(k),
                _ => {}
            }
        }
        (p, mark)
    }
}

pub fn align(v: &str) -> Align {
    match v {
        "center" => Align::Center,
        "right" | "end" => Align::Right,
        "both" | "justify" | "lowKashida" | "mediumKashida" | "highKashida" => Align::Justify,
        "distribute" | "thaiDistribute" => Align::Distribute,
        _ => Align::Left,
    }
}

fn tab_stop(t: &El) -> Option<TabStop> {
    let pos = tw(t, "w:pos")?;
    let align = match t.attr("w:val").unwrap_or("left") {
        "center" => TabAlign::Center,
        "right" | "end" => TabAlign::Right,
        "decimal" => TabAlign::Decimal,
        "bar" => TabAlign::Bar,
        "clear" => TabAlign::Clear,
        _ => TabAlign::Left,
    };
    Some(TabStop {
        pos,
        align,
        leader: tab_leader(t.attr("w:leader").unwrap_or("none")),
    })
}

/// A tab stop's or positional tab's `w:leader` (`ST_TabTlc`, `ST_PTabLeader`).
pub(crate) fn tab_leader(v: &str) -> TabLeader {
    match v {
        "dot" => TabLeader::Dot,
        "hyphen" => TabLeader::Hyphen,
        "underscore" | "heavy" => TabLeader::Underscore,
        "middleDot" => TabLeader::MiddleDot,
        _ => TabLeader::None,
    }
}

/// `w:shd/@w:fill` (a solid fill colour; `auto` = none), ignoring theme fills ([`PropCtx::shd_fill`]).
fn shd_fill(e: &El) -> Option<Rgb> {
    let fill = e.attr("w:fill").and_then(Rgb::parse);
    if fill.is_some() {
        return fill;
    }
    // A solid pattern uses the pattern colour.
    if e.attr("w:val") == Some("solid") {
        return e.attr("w:color").and_then(Rgb::parse);
    }
    None
}

pub fn border(e: &El) -> Border {
    let style = BorderStyle::from_ooxml(e.attr("w:val").unwrap_or("single"));
    // EasyWriter: an art border's `w:sz` is in points, 1 to 31 (the Word fixture's 16 draws 16 pt pictures).
    let width = if style.is_art() {
        e.attr("w:sz")
            .and_then(|v| measure(v, 1.0))
            .unwrap_or(1.0)
            .clamp(1.0, 31.0)
    } else {
        e.attr("w:sz")
            .and_then(|v| measure(v, 8.0))
            .unwrap_or(0.5)
            .clamp(0.0, 12.0)
    };
    let color = e.attr("w:color").and_then(Rgb::parse);
    // EasyWriter: Word keeps the distance in 5 bits, so 40 pt acts as 8 and 63 as 31 (wp/border-widths' Word probe).
    let space = e
        .attr("w:space")
        .and_then(|v| measure(v, 1.0))
        .filter(|v| v.is_finite())
        .map_or(0.0, |v| (v.max(0.0).round() as u32 % 32) as f32);
    Border {
        style,
        width,
        color,
        space,
    }
}

/// `w:pBdr`, `w:tblBorders`, `w:tcBorders`, `w:pgBorders`.
pub fn borders(e: &El) -> Borders {
    let mut b = Borders::default();
    for k in e.els() {
        match k.local() {
            "top" => b.top = Some(border(k)),
            "left" | "start" => b.left = Some(border(k)),
            "bottom" => b.bottom = Some(border(k)),
            "right" | "end" => b.right = Some(border(k)),
            "between" | "insideH" => b.between = Some(border(k)),
            "insideV" => b.inside_v = Some(border(k)),
            _ => {}
        }
    }
    b
}

/// Word's default cell margins, [top, left, bottom, right]: 0.08 in left and right, none above and below.
pub(crate) const CELL_MARGINS: [f32; 4] = [0.0, 5.4, 0.0, 5.4];

/// Margins element (`w:tblCellMar`, `w:tcMar`) → [top, left, bottom, right]. EasyWriter engine-fidelity-5: a side left out is
/// Word's default, as Word lays it out: the fixture's tables that set only their 22 in bottom margin keep their 0.08 in sides,
/// so "A cell with enough words" wraps before "to" (Word 320). A table's own margins take a side left out from its style
/// first ([`fill_margins`]).
pub fn margins(e: &El) -> [f32; 4] {
    let sides = margin_sides(e);
    std::array::from_fn(|i| sides[i].unwrap_or(CELL_MARGINS[i]))
}

/// EasyWriter engine-fixes-layout: what a side a table's `w:tblCellMar` leaves out reads as, what its style gives as Word reads
/// it (`StyleSheet::table_cell_margins`). The writer leaves out the sides equal to it, so a file's partial margins stay partial.
pub(crate) fn margin_fill(styles: &ew_doc::styles::StyleSheet, t: &TableProps) -> [f32; 4] {
    styles.table_cell_margins(t.style.as_deref())
}

/// `t`'s cell margins from the `w:tblCellMar` in `pr` (a `w:tblPr` or `w:tblPrEx`), the sides it leaves out from `fill`.
pub(crate) fn fill_margins(t: &mut TableProps, pr: &El, fill: [f32; 4]) {
    if let Some(m) = pr.child("w:tblCellMar") {
        let sides = margin_sides(m);
        t.cell_margins = Some(std::array::from_fn(|i| sides[i].unwrap_or(fill[i])));
    }
}

pub(crate) fn margin_sides(e: &El) -> [Option<f32>; 4] {
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| e.child(n))
            .and_then(|c| tw(c, "w:w"))
            .map(|v| v.clamp(0.0, 1584.0))
    };
    [
        get(&["w:top"]),
        get(&["w:left", "w:start"]),
        get(&["w:bottom"]),
        get(&["w:right", "w:end"]),
    ]
}

impl PropCtx {
    pub fn tblpr(&self, e: &El) -> TableProps {
        let mut t = TableProps::default();
        for k in e.els() {
            match k.name.as_str() {
                "w:tblStyle" => {
                    t.style = k
                        .attr("w:val")
                        .filter(|v| !v.is_empty())
                        .map(|v| self.style_id(v))
                }
                "w:tblW" => {
                    let ty = k.attr("w:type").unwrap_or("dxa");
                    let w = k.attr("w:w").unwrap_or("0");
                    match ty {
                        "pct" => {
                            t.width_pct = if let Some(p) = w.strip_suffix('%') {
                                measure(p, 1.0)
                            } else {
                                measure(w, 50.0)
                            }
                            .map(|v| v.clamp(0.0, 1000.0))
                            .filter(|v| *v > 0.0)
                        }
                        "auto" | "nil" => {}
                        _ => t.width = measure(w, 20.0).filter(|v| *v > 0.0),
                    }
                }
                "w:jc" => t.align = k.attr("w:val").map(align),
                "w:tblInd" => t.indent = tw(k, "w:w"),
                "w:tblBorders" => t.borders = Some(borders(k)),
                "w:shd" => t.shading = self.shd_fill(k),
                "w:tblLayout" => t.fixed = k.attr("w:type") == Some("fixed"),
                "w:bidiVisual" => t.bidi_visual = on_off(k),
                "w:tblCellMar" => t.cell_margins = Some(margins(k)),
                "w:tblLook" => t.look = look(k),
                "w:tblpPr" => t.float = Some(table_float(k)),
                "w:tblOverlap" => {
                    if let Some(f) = t.float.as_mut() {
                        f.overlap = k.attr("w:val") != Some("never");
                    }
                }
                "w:tblCaption" => t.caption = k.attr("w:val").map(cap_alt),
                "w:tblDescription" => t.description = k.attr("w:val").map(cap_alt),
                _ => {}
            }
        }
        t
    }
}

/// `w:tblLook` in either the attribute form or the legacy hex bitmask form.
pub fn look(e: &El) -> TableLook {
    let mut l = TableLook::default();
    if let Some(v) = e.attr("w:val") {
        let bits = u32::from_str_radix(v.trim(), 16).unwrap_or(0x04a0);
        l.header_row = bits & 0x0020 != 0;
        l.total_row = bits & 0x0040 != 0;
        l.first_column = bits & 0x0080 != 0;
        l.last_column = bits & 0x0100 != 0;
        l.banded_rows = bits & 0x0200 == 0;
        l.banded_columns = bits & 0x0400 == 0;
    }
    let b = |name: &str| e.attr(name).map(|v| !matches!(v, "0" | "false" | "off"));
    if let Some(v) = b("w:firstRow") {
        l.header_row = v;
    }
    if let Some(v) = b("w:lastRow") {
        l.total_row = v;
    }
    if let Some(v) = b("w:firstColumn") {
        l.first_column = v;
    }
    if let Some(v) = b("w:lastColumn") {
        l.last_column = v;
    }
    if let Some(v) = b("w:noHBand") {
        l.banded_rows = !v;
    }
    if let Some(v) = b("w:noVBand") {
        l.banded_columns = !v;
    }
    l
}

pub fn trpr(e: &El) -> RowProps {
    let mut r = RowProps::default();
    for k in e.els() {
        match k.name.as_str() {
            "w:trHeight" => {
                r.height = tw(k, "w:val").map(|v| v.abs());
                r.height_rule = match k.attr("w:hRule").map(str::to_ascii_lowercase).as_deref() {
                    Some("exact") => HeightRule::Exact,
                    Some("auto") => HeightRule::Auto,
                    _ => HeightRule::AtLeast,
                };
            }
            "w:tblHeader" => r.header = on_off(k),
            "w:cantSplit" => r.cant_split = on_off(k),
            "w:gridBefore" => r.grid_before = k.attr("w:val").and_then(u32_of).unwrap_or(0).min(63),
            "w:gridAfter" => r.grid_after = k.attr("w:val").and_then(u32_of).unwrap_or(0).min(63),
            "w:wBefore" => r.w_before = gap_width(k),
            "w:wAfter" => r.w_after = gap_width(k),
            _ => {}
        }
    }
    r
}

/// `w:wBefore`/`w:wAfter` in points: only a width in twips (`dxa`) is kept.
fn gap_width(k: &El) -> Option<f32> {
    match k.attr("w:type") {
        None | Some("dxa") => tw(k, "w:w")
            .filter(|v| *v >= 0.0)
            .map(|v| v.min(crate::units::MAX_LEN_PT)),
        _ => None,
    }
}

/// `w:tcPr`; returns the props and whether the cell is a legacy `hMerge` continuation.
pub fn tcpr(pc: &PropCtx, e: &El) -> (CellProps, bool) {
    let mut c = CellProps {
        span: 1,
        ..Default::default()
    };
    let mut hcont = false;
    for k in e.els() {
        match k.name.as_str() {
            "w:tcW" => match k.attr("w:type") {
                None | Some("dxa") => c.width = tw(k, "w:w").filter(|v| *v > 0.0),
                Some("pct") => {
                    let w = k.attr("w:w").unwrap_or("0");
                    c.width_pct = if let Some(p) = w.strip_suffix('%') {
                        measure(p, 1.0)
                    } else {
                        measure(w, 50.0)
                    }
                    .map(|v| v.clamp(0.0, 100.0))
                    .filter(|v| *v > 0.0);
                }
                _ => {}
            },
            "w:gridSpan" => c.span = k.attr("w:val").and_then(u32_of).unwrap_or(1).clamp(1, 63),
            "w:hMerge" => hcont = k.attr("w:val") != Some("restart"),
            "w:vMerge" => {
                c.vmerge = if k.attr("w:val") == Some("restart") {
                    VMerge::Restart
                } else {
                    VMerge::Continue
                }
            }
            "w:tcBorders" => {
                let sides = borders(k);
                c.diagonal_down = k.child("w:tl2br").map(border);
                c.diagonal_up = k.child("w:tr2bl").map(border);
                let only_diagonals = sides == Borders::default()
                    && (c.diagonal_down.is_some() || c.diagonal_up.is_some());
                if !only_diagonals {
                    c.borders = Some(sides);
                }
            }
            "w:shd" => c.shading = pc.shd_fill(k),
            "w:noWrap" => c.no_wrap = on_off(k),
            "w:hideMark" => c.hide_mark = on_off(k),
            "w:tcMar" => {
                let sides = margin_sides(k);
                if sides.iter().all(Option::is_some) {
                    c.margins = Some(sides.map(|side| side.unwrap_or(0.0)));
                } else {
                    c.partial_margins = Some(sides);
                }
            }
            "w:textDirection" => {
                c.text_direction = TextDirection::cell_from_ooxml(k.attr("w:val").unwrap_or(""));
                c.text_direction_set = k.attr("w:val") == Some("lrTb");
            }
            "w:vAlign" => {
                c.valign = Some(match k.attr("w:val") {
                    Some("center") => VAlign::Center,
                    Some("bottom") => VAlign::Bottom,
                    _ => VAlign::Top,
                })
            }
            _ => {}
        }
    }
    (c, hcont)
}

/// A header/footer reference found in a `w:sectPr`: (is_footer, type, relationship id).
pub struct HfRef {
    pub footer: bool,
    pub kind: String,
    pub rid: String,
}

/// `w:sectPr` (header/footer references are returned for the caller to resolve). `two_up`: the document prints two pages a
/// sheet (2 pages per sheet or Book fold), where the page is half the sheet and the orientation the sheet's.
pub fn sectpr(e: &El, two_up: bool) -> (SectionProps, Vec<HfRef>) {
    let mut s = SectionProps::default();
    let mut refs = Vec::new();
    for k in e.els() {
        match k.name.as_str() {
            "w:headerReference" | "w:footerReference" => {
                if let Some(rid) = k.attr("r:id") {
                    refs.push(HfRef {
                        footer: k.name == "w:footerReference",
                        kind: k.attr("w:type").unwrap_or("default").to_string(),
                        rid: rid.to_string(),
                    });
                }
            }
            "w:type" => {
                s.start = match k.attr("w:val") {
                    Some("continuous") => SectionStart::Continuous,
                    Some("evenPage") => SectionStart::EvenPage,
                    Some("oddPage") => SectionStart::OddPage,
                    Some("nextColumn") => SectionStart::NextColumn,
                    _ => SectionStart::NextPage,
                }
            }
            "w:pgSz" => {
                if let Some(w) = tw(k, "w:w").filter(|v| *v >= 36.0) {
                    s.page_w = w;
                }
                if let Some(h) = tw(k, "w:h").filter(|v| *v >= 36.0) {
                    s.page_h = h;
                }
                s.landscape = match k.attr("w:orient") {
                    Some("landscape") => true,
                    Some(_) => false,
                    // Word 16 writes a portrait sheet's half page, wider than tall, with no `w:orient`.
                    None if two_up => s.page_h > s.page_w,
                    None => s.page_w > s.page_h,
                };
            }
            "w:pgMar" => {
                let m = |n: &str, d: f32| {
                    tw(k, n)
                        .map(f32::abs)
                        .unwrap_or(d)
                        .min(s.page_w.max(s.page_h))
                };
                s.margin_top = m("w:top", s.margin_top);
                s.margin_bottom = m("w:bottom", s.margin_bottom);
                s.margin_left = m("w:left", s.margin_left);
                s.margin_right = m("w:right", s.margin_right);
                s.header = m("w:header", s.header);
                s.footer = m("w:footer", s.footer);
                s.gutter = m("w:gutter", s.gutter);
            }
            "w:cols" => {
                let mut c = Columns {
                    count: k.attr("w:num").and_then(u32_of).unwrap_or(1).clamp(1, 45),
                    ..Columns::default()
                };
                if let Some(sp) = tw(k, "w:space") {
                    c.space = sp.max(0.0);
                }
                c.separator = k
                    .attr("w:sep")
                    .is_some_and(|v| !matches!(v, "0" | "false" | "off"));
                let equal = k
                    .attr("w:equalWidth")
                    .is_none_or(|v| !matches!(v, "0" | "false" | "off"));
                if !equal {
                    c.widths = k
                        .children("w:col")
                        .take(45)
                        .map(|col| {
                            (
                                tw(col, "w:w").unwrap_or(0.0).max(0.0),
                                tw(col, "w:space").unwrap_or(0.0).max(0.0),
                            )
                        })
                        .collect();
                    if !c.widths.is_empty() {
                        c.count = c.widths.len() as u32;
                    }
                }
                s.columns = c;
            }
            "w:footnotePr" => s.footnote_pr = note_pr(k, true),
            "w:endnotePr" => s.endnote_pr = note_pr(k, true),
            "w:formProt" => s.form_prot = Some(on_off(k)),
            "w:titlePg" => s.title_page = on_off(k),
            "w:bidi" => s.rtl = on_off(k),
            "w:textDirection" => {
                s.text_direction =
                    ew_doc::props::TextDirection::from_ooxml(k.attr("w:val").unwrap_or(""));
                s.text_direction_set = k.attr("w:val") == Some("lrTb");
            }
            "w:pgNumType" => {
                s.page_num_start = k.attr("w:start").and_then(u32_of);
                if let Some(f) = k.attr("w:fmt") {
                    s.page_num_format = NumFormat::from_ooxml(f);
                }
                s.page_num_set =
                    s.page_num_start.is_none() && s.page_num_format == NumFormat::Decimal;
            }
            "w:lnNumType" => {
                let mut l = LineNumbering::default();
                if let Some(v) = k.attr("w:countBy").and_then(u32_of) {
                    l.count_by = v.clamp(1, 100);
                }
                if let Some(v) = k.attr("w:start").and_then(int) {
                    l.start = (v.clamp(0, 32_767) + 1) as u32;
                }
                l.distance = tw(k, "w:distance").unwrap_or(0.0).max(0.0);
                l.restart = match k.attr("w:restart") {
                    Some("newSection") => LineNumberRestart::Section,
                    Some("continuous") => LineNumberRestart::Continuous,
                    _ => LineNumberRestart::Page,
                };
                s.line_numbers = Some(l);
            }
            "w:vAlign" => {
                s.valign = match k.attr("w:val") {
                    Some("center") => PageVAlign::Center,
                    Some("both") => PageVAlign::Justify,
                    Some("bottom") => PageVAlign::Bottom,
                    _ => PageVAlign::Top,
                }
            }
            "w:pgBorders" => {
                s.page_borders = Some(borders(k));
                // EasyWriter: kept so the borders are drawn where Word draws them and saved as they came.
                s.page_border_place = ew_doc::section::PageBorderPlace {
                    from_text: k.attr("w:offsetFrom") != Some("page"),
                    first_page: match k.attr("w:display") {
                        Some("firstPage") => Some(true),
                        Some("notFirstPage") => Some(false),
                        _ => None,
                    },
                    behind: k.attr("w:zOrder") == Some("back"),
                };
            }
            "w:docGrid" => {
                let mut g = DocGrid::default();
                if let Some(t) = k.attr("w:type").and_then(DocGridType::from_ooxml) {
                    g.kind = t;
                }
                if let Some(p) = tw(k, "w:linePitch").filter(|v| v.is_finite() && *v > 0.0) {
                    g.line_pitch = p.min(MAX_GRID_PITCH);
                }
                if let Some(c) = k.attr("w:charSpace").and_then(int) {
                    g.char_space = c.clamp(-(MAX_CHAR_SPACE as i64), MAX_CHAR_SPACE as i64) as i32;
                }
                s.doc_grid = Some(g);
            }
            _ => {}
        }
    }
    (s, refs)
}

/// `w:footnotePr` / `w:endnotePr` (ECMA-376 §17.11): placement, number format (only kept when
/// `fmt`: the document's goes to its own setting), start and restart. A start out of range is
/// clamped; unknown values are left unset.
pub fn note_pr(e: &El, fmt: bool) -> NoteProps {
    NoteProps {
        pos: e.child_val("w:pos").and_then(NotePos::from_ooxml),
        num_fmt: if fmt {
            e.child_val("w:numFmt").map(NumFormat::from_ooxml)
        } else {
            None
        },
        num_start: e
            .child_val("w:numStart")
            .and_then(int)
            .map(|v| v.clamp(1, ew_doc::section::MAX_NOTE_START as i64) as u32),
        num_restart: e
            .child_val("w:numRestart")
            .and_then(NoteRestart::from_ooxml),
    }
}

/// `w:tblpPr`: a floating table's anchors, offsets or alignments and distances from text.
fn table_float(e: &El) -> TableFloat {
    use ew_doc::para::{Anchor, FloatAlign};
    let pt = |n: &str| {
        e.attr(n)
            .and_then(|v| measure(v, 20.0))
            .map(|v| v.clamp(-31_680.0, 31_680.0))
            .unwrap_or(0.0)
    };
    let dist = |n: &str| pt(n).clamp(0.0, 1584.0);
    let rel = |n: &str, text: Anchor| match e.attr(n) {
        Some("page") => Anchor::Page,
        Some("margin") => Anchor::Margin,
        _ => text,
    };
    let align = |n: &str| e.attr(n).and_then(FloatAlign::from_ooxml);
    TableFloat {
        h_rel: rel("w:horzAnchor", Anchor::Column),
        v_rel: rel("w:vertAnchor", Anchor::Paragraph),
        x: pt("w:tblpX"),
        y: pt("w:tblpY"),
        h_align: align("w:tblpXSpec"),
        v_align: align("w:tblpYSpec"),
        dist: [
            dist("w:leftFromText"),
            dist("w:topFromText"),
            dist("w:rightFromText"),
            dist("w:bottomFromText"),
        ],
        overlap: true,
    }
}

/// `w:eastAsianLayout` (ISO/IEC 29500-1 §17.3.2.10). Attributes the schema doesn't allow (an id
/// out of `xsd:int`, an unknown bracket, an on/off that isn't one) are left unset.
/// EasyWriter (stage 2 G41): Font > Advanced's OpenType settings as Word 2010 writes them ([MS-DOCX] 2.6: `w14:numForm`,
/// `w14:numSpacing`, `w14:stylisticSets` and `w14:cntxtAlts`). A stylistic set takes the first `w14:styleSet`, as Word's
/// dialog picks one.
fn typography(k: &El, c: &mut CharProps) {
    use ew_doc::props::{MAX_STYLISTIC_SET, NumForm, NumSpacing};
    match k.name.as_str() {
        "w14:numForm" => c.num_form = k.attr("w14:val").and_then(NumForm::from_ooxml),
        "w14:numSpacing" => c.num_spacing = k.attr("w14:val").and_then(NumSpacing::from_ooxml),
        "w14:stylisticSets" => {
            c.stylistic_set = k
                .child("w14:styleSet")
                .and_then(|x| x.attr("w14:id"))
                .and_then(|v| v.trim().parse::<u8>().ok())
                .filter(|n| *n <= MAX_STYLISTIC_SET);
        }
        _ => {
            c.contextual_alternates = Some(
                k.attr("w14:val")
                    .is_none_or(|v| !matches!(v, "0" | "false" | "off")),
            )
        }
    }
}

fn east_asian_layout(e: &El) -> EastAsianLayout {
    let flag = |name: &str| {
        e.attr(name).and_then(|v| match v.trim() {
            "1" | "true" | "on" => Some(true),
            "0" | "false" | "off" => Some(false),
            _ => None,
        })
    };
    EastAsianLayout {
        id: e
            .attr("w:id")
            .and_then(int)
            .and_then(|v| i32::try_from(v).ok()),
        combine: flag("w:combine"),
        combine_brackets: e
            .attr("w:combineBrackets")
            .and_then(|v| CombineBrackets::from_ooxml(v.trim())),
        vert: flag("w:vert"),
        vert_compress: flag("w:vertCompress"),
    }
}

#[cfg(test)]
mod margin_tests {
    /// EasyWriter engine-fidelity-5: a `w:tblCellMar` that names only its bottom keeps Word's default sides (Word 320).
    #[test]
    fn margins_left_out_are_words_defaults() {
        let x = br#"<w:tblCellMar xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:bottom w:w="31680" w:type="dxa"/></w:tblCellMar>"#;
        assert_eq!(
            super::margins(&crate::xml::parse(x).unwrap()),
            [0.0, 5.4, 1584.0, 5.4]
        );
    }
}

#[cfg(test)]
mod theme_tests {
    use super::PropCtx;
    use crate::package::Package;
    use crate::read::drawing_color::{color, scope_of};
    use crate::xml::El;
    use ew_doc::THEME_COLORS;
    use ew_doc::props::{ColorMod, ModOp, Rgb, ThemeColor, ThemeSlot};

    /// A theme of twelve colours no two of which are alike, so a colour read from the wrong slot shows.
    const THEME: [Rgb; 12] = [
        Rgb(0x10, 0x20, 0x30),
        Rgb(0xf0, 0xe8, 0xd0),
        Rgb(0x40, 0x10, 0x60),
        Rgb(0xd8, 0xe0, 0xc8),
        Rgb(0x1f, 0x77, 0xb4),
        Rgb(0xff, 0x7f, 0x0e),
        Rgb(0x2c, 0xa0, 0x2c),
        Rgb(0xd6, 0x27, 0x28),
        Rgb(0x94, 0x67, 0xbd),
        Rgb(0x8c, 0x56, 0x4b),
        Rgb(0xe3, 0x77, 0xc2),
        Rgb(0x7f, 0x7f, 0x7f),
    ];

    fn each_element(e: &El, f: &mut dyn FnMut(&El)) {
        f(e);
        for c in e.els() {
            each_element(c, f);
        }
    }

    /// Every XML part of every `.pptx` and `.docx` under test/fixtures.
    fn fixture_parts() -> Vec<(String, El)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../test/fixtures");
        let mut files = Vec::new();
        let mut todo = vec![root];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).expect("a fixture folder").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                } else if path.extension().is_some_and(|x| x == "pptx" || x == "docx") {
                    files.push(path);
                }
            }
        }
        let mut parts = Vec::new();
        for path in files {
            let Ok(pkg) = Package::open(&std::fs::read(&path).expect("a fixture")) else {
                continue;
            };
            for (name, bytes) in pkg.parts() {
                if name.ends_with(".xml")
                    && let Ok(el) = crate::xml::parse(bytes)
                {
                    parts.push((format!("{}:{name}", path.display()), el));
                }
            }
        }
        parts
    }

    /// `a:schemeClr` as a theme colour: its slot and its transforms in file order, each value as the file gives it.
    fn scheme_reference(e: &El) -> Option<ThemeColor> {
        let slot: ThemeSlot = serde_json::from_value(serde_json::json!(e.attr("val")?)).ok()?;
        let mut mods = ew_doc::props::ColorMods::default();
        for m in e.els() {
            let op: ModOp =
                serde_json::from_value(serde_json::json!(m.name.trim_start_matches("a:"))).ok()?;
            let val = m.attr("val").and_then(|v| v.parse().ok()).unwrap_or(0);
            mods.push(ColorMod { op, val })?;
        }
        Some(ThemeColor { slot, mods })
    }

    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

    /// Every name `w:themeColor` takes.
    const WORD_NAMES: [&str; 16] = [
        "dark1",
        "light1",
        "dark2",
        "light2",
        "text1",
        "background1",
        "text2",
        "background2",
        "accent1",
        "accent2",
        "accent3",
        "accent4",
        "accent5",
        "accent6",
        "hyperlink",
        "followedHyperlink",
    ];

    /// `w:themeColor` and its `w:themeTint` and `w:themeShade` bytes as a theme colour.
    fn word_reference(e: &El) -> Option<ThemeColor> {
        let slot = match e.attr("w:themeColor")? {
            "dark1" => ThemeSlot::Dk1,
            "light1" => ThemeSlot::Lt1,
            "dark2" => ThemeSlot::Dk2,
            "light2" => ThemeSlot::Lt2,
            "text1" => ThemeSlot::Tx1,
            "background1" => ThemeSlot::Bg1,
            "text2" => ThemeSlot::Tx2,
            "background2" => ThemeSlot::Bg2,
            "accent1" => ThemeSlot::Accent1,
            "accent2" => ThemeSlot::Accent2,
            "accent3" => ThemeSlot::Accent3,
            "accent4" => ThemeSlot::Accent4,
            "accent5" => ThemeSlot::Accent5,
            "accent6" => ThemeSlot::Accent6,
            "hyperlink" => ThemeSlot::Hlink,
            "followedHyperlink" => ThemeSlot::FolHlink,
            _ => return None,
        };
        let mut mods = ew_doc::props::ColorMods::default();
        for (attr, op) in [
            ("w:themeTint", ModOp::WordTint),
            ("w:themeShade", ModOp::WordShade),
        ] {
            if let Some(b) = e
                .attr(attr)
                .and_then(|v| i32::from_str_radix(v.trim(), 16).ok())
            {
                mods.push(ColorMod { op, val: b })?;
            }
        }
        Some(ThemeColor { slot, mods })
    }

    #[test]
    fn a_theme_colour_resolves_as_todays_readers_do() {
        let ctx = PropCtx {
            theme_colors: THEME.to_vec(),
            ..PropCtx::default()
        };
        let mut drawing = 0;
        for (part, root) in fixture_parts() {
            each_element(&root, &mut |e| {
                if e.name == "a:schemeClr"
                    && let Some(reference) = scheme_reference(e)
                {
                    for theme in [&THEME[..], &THEME_COLORS[..]] {
                        assert_eq!(
                            Some(reference.resolve(scope_of(theme))),
                            color(e, theme),
                            "{part}: {reference:?}"
                        );
                    }
                    drawing += 1;
                }
            });
        }
        // The files that hold them stay in Super.
        assert!(
            drawing > 0 || cfg!(not(feature = "super-fixtures")),
            "the fixtures' a:schemeClr cases: {drawing}"
        );
        // Word's cases: each name with no byte, a tint, a shade and both.
        for name in WORD_NAMES {
            for bytes in [
                "",
                r#" w:themeTint="99""#,
                r#" w:themeShade="BF""#,
                r#" w:themeTint="33" w:themeShade="80""#,
            ] {
                let xml = format!(
                    r#"<w:color xmlns:w="{W}" w:val="000000" w:themeColor="{name}"{bytes}/>"#
                );
                let e = crate::xml::parse(xml.as_bytes()).expect("the element reads");
                let reference = word_reference(&e).expect("a theme colour");
                assert_eq!(
                    Some(reference.resolve(scope_of(&THEME))),
                    ctx.theme_color(&e, "w:themeColor", "w:themeTint", "w:themeShade"),
                    "{xml}"
                );
            }
        }
    }
}
