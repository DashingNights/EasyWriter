//! DrawingML colours shared by charts, SmartArt, shapes and decks: a colour element with its modifiers, as a value or as the
//! theme colour it names, and the paint of a fill or line (solid, the first stop of a gradient, a pattern's foreground).

use std::sync::Arc;

use ew_doc::THEME_COLORS;
use ew_doc::fill::{Fill, Gradient, GradientFlip, GradientKind, PathShape};
use ew_doc::props::{
    Color, ColorMap, ColorMod, ColorMods, ModOp, Rgb, ThemeColor, ThemeFaces, ThemeScope, ThemeSlot,
};
use ew_doc::wordart::{GradStop, MAX_STOPS};

use crate::units::{int, percent};
use crate::xml::El;

/// How a reader takes the theme colours (`a:schemeClr`) of a file.
#[derive(Clone, Copy, Debug)]
pub enum SchemeRead<'a> {
    /// As the value each has in these theme colours, `bg1` as `lt1` and `tx1` as `dk1`.
    Value(&'a [Rgb]),
    /// As the reference it is, its transforms in file order. One with more transforms than a [`ColorMods`] holds is the value
    /// it has under the scope.
    Named(ThemeScope<'a>),
}

impl<'a> SchemeRead<'a> {
    pub(crate) fn scope(self) -> ThemeScope<'a> {
        match self {
            SchemeRead::Value(theme) => scope_of(theme),
            SchemeRead::Named(scope) => scope,
        }
    }
}

/// The theme colours `theme` as a scope, under the default colour map and with no faces.
pub(crate) fn scope_of(theme: &[Rgb]) -> ThemeScope<'_> {
    ThemeScope {
        colors: theme,
        map: &ColorMap::DEFAULT,
        major: ThemeFaces::NONE,
        minor: ThemeFaces::NONE,
    }
}

/// Theme colour `i` (0 dk1, 1 lt1, 2 dk2, 3 lt2, 4..9 accent1..6, 10 hlink, 11 folHlink), falling
/// back to the default theme.
pub(crate) fn slot(theme: &[Rgb], i: usize) -> Rgb {
    theme
        .get(i)
        .or_else(|| THEME_COLORS.get(i))
        .copied()
        .unwrap_or(Rgb::BLACK)
}

/// The colour of a fill or line element: a solid colour, the first stop of a gradient, or the
/// foreground of a pattern. `None` for no fill and picture fills.
pub(crate) fn paint(e: &El, theme: &[Rgb]) -> Option<Rgb> {
    paint_color(e, SchemeRead::Value(theme)).map(|c| c.resolved(scope_of(theme)))
}

/// [`paint`]'s colour as `scheme` takes it, for a holder with a transparency of its own beside it.
pub(crate) fn paint_color(e: &El, scheme: SchemeRead) -> Option<Color> {
    let own = |e: &El| color_alpha(e, scheme, None).map(|(c, _)| c);
    match e.name.as_str() {
        "a:gradFill" => e
            .child("a:gsLst")
            .and_then(|l| l.child("a:gs"))
            .and_then(own),
        "a:pattFill" => e.child("a:fgClr").and_then(own),
        "a:noFill" | "a:blipFill" => None,
        _ => own(e),
    }
}

/// The first solid, gradient or pattern fill in a `…Pr` or `a:ln` element.
pub(crate) fn stated_fill(e: &El) -> Option<&El> {
    e.els()
        .find(|c| matches!(c.name.as_str(), "a:solidFill" | "a:gradFill" | "a:pattFill"))
}

/// The fill of a `…Pr` or `a:ln` element (its first solid, gradient or pattern fill), as [`paint`].
pub(crate) fn fill_colour(e: &El, theme: &[Rgb]) -> Option<Rgb> {
    paint(stated_fill(e)?, theme)
}

fn is_color(e: &El) -> bool {
    matches!(
        e.name.as_str(),
        "a:srgbClr" | "a:schemeClr" | "a:sysClr" | "a:prstClr" | "a:scrgbClr" | "a:hslClr"
    )
}

/// A colour element (`a:srgbClr`, `a:schemeClr`, `a:sysClr`), or the one inside `e`, with its
/// `lumMod` / `lumOff` / `tint` / `shade` / `satMod` applied in document order.
pub fn color(e: &El, theme: &[Rgb]) -> Option<Rgb> {
    color_in(e, SchemeRead::Value(theme)).map(|c| c.resolved(scope_of(theme)))
}

/// The colour element that is `e` or stands inside it, for a holder with no transparency: a theme colour taken by name keeps
/// its alpha transforms.
pub fn color_in(e: &El, scheme: SchemeRead) -> Option<Color> {
    read_color(e, scheme, None, false).map(|(c, _)| c)
}

/// The colour element that is `e` or stands inside it, and its transparency, percent (`a:alpha` is opacity, so 30% opaque is
/// 70% transparent), which a theme colour taken by name does not hold as well. `ph` is the colour and transparency `phClr`
/// stands for (in a theme's fill styles: the colour of the shape's style reference).
pub fn color_alpha(e: &El, scheme: SchemeRead, ph: Option<(Color, f32)>) -> Option<(Color, f32)> {
    read_color(e, scheme, ph, true)
}

/// The theme colour name or colour transform that DrawingML spells `name`, which is how the model writes it.
fn spelled<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    use serde::de::IntoDeserializer;
    use serde::de::value::Error;
    T::deserialize(IntoDeserializer::<Error>::into_deserializer(name)).ok()
}

/// [`color_alpha`]; with `alpha_apart` false the alpha transforms stay in a theme colour's list too.
fn read_color(
    e: &El,
    scheme: SchemeRead,
    ph: Option<(Color, f32)>,
    alpha_apart: bool,
) -> Option<(Color, f32)> {
    let c = if is_color(e) {
        e
    } else {
        e.els().find(|c| is_color(c))?
    };
    let mut opacity = 100.0;
    let mut named = None;
    let base = match c.name.as_str() {
        "a:srgbClr" => Rgb::parse(c.attr("val")?)?,
        "a:schemeClr" if c.attr("val") == Some("phClr") => {
            let (color, t) = ph?;
            opacity -= t;
            if let Color::Theme(t) = color {
                named = Some(t);
            }
            color.resolved(scheme.scope())
        }
        "a:schemeClr" => match scheme {
            SchemeRead::Value(theme) => *theme.get(scheme_slot(c.attr("val")?)?)?,
            SchemeRead::Named(scope) => {
                let reference = ThemeColor {
                    slot: spelled::<ThemeSlot>(c.attr("val")?)?,
                    mods: ColorMods::default(),
                };
                named = Some(reference);
                reference.resolve(scope)
            }
        },
        "a:sysClr" => match c.attr("lastClr").and_then(Rgb::parse) {
            Some(rgb) => rgb,
            None => sys_color(c.attr("val")?)?,
        },
        "a:prstClr" => preset_color(c.attr("val")?)?,
        "a:scrgbClr" => {
            // Linear 0–100 000 per channel, to sRGB.
            let ch = |n: &str| -> u8 {
                let l = c
                    .attr(n)
                    .and_then(percent)
                    .map_or(0.0, |v| (v as f64 / 100_000.0).clamp(0.0, 1.0));
                let s = if l <= 0.003_130_8 {
                    l * 12.92
                } else {
                    1.055 * l.powf(1.0 / 2.4) - 0.055
                };
                (s * 255.0).round().clamp(0.0, 255.0) as u8
            };
            Rgb(ch("r"), ch("g"), ch("b"))
        }
        "a:hslClr" => {
            let hue = c.attr("hue").and_then(int).unwrap_or(0) as f64;
            let share = |n: &str| {
                let v = c.attr(n).and_then(percent).unwrap_or(0) as f64;
                (v / 100_000.0).clamp(0.0, 1.0)
            };
            Rgb::from_hsl(
                (hue / 60_000.0).rem_euclid(360.0) / 360.0,
                share("sat"),
                share("lum"),
            )
        }
        _ => return None,
    };
    let units = |m: &El| m.attr("val").and_then(percent).unwrap_or(0);
    let val = |m: &El| (units(m) as f64 / 100_000.0).clamp(-10.0, 10.0);
    let mut rgb = base;
    for m in c.els() {
        let is_alpha = matches!(m.name.as_str(), "a:alpha" | "a:alphaMod" | "a:alphaOff");
        if !(is_alpha && alpha_apart) {
            named = named.and_then(|reference| with_transform(reference, m, units(m)));
        }
        rgb = match m.name.as_str() {
            n @ ("a:lumMod" | "a:lumOff" | "a:tint" | "a:shade" | "a:satMod") => {
                modified(rgb, n.trim_start_matches("a:"), val(m))
            }
            "a:alpha" => {
                opacity = val(m) as f32 * 100.0;
                rgb
            }
            "a:alphaMod" => {
                opacity *= val(m) as f32;
                rgb
            }
            "a:alphaOff" => {
                opacity += val(m) as f32 * 100.0;
                rgb
            }
            _ => rgb,
        };
    }
    let color = named.map_or(Color::Rgb(rgb), Color::Theme);
    Some((color, (100.0 - opacity).clamp(0.0, 100.0)))
}

/// `reference` with the transform that element `m` of value `val` is; an element that is no transform changes nothing. `None`
/// when its list is full.
fn with_transform(mut reference: ThemeColor, m: &El, val: i64) -> Option<ThemeColor> {
    let op = m.name.strip_prefix("a:").and_then(spelled::<ModOp>);
    match op {
        // Word's own two, which no DrawingML element is.
        None | Some(ModOp::WordTint | ModOp::WordShade) => {}
        Some(op) => reference.mods.push(ColorMod {
            op,
            val: val.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
        })?,
    }
    Some(reference)
}

/// Fill element `e` (`a:solidFill`, `a:gradFill`, `a:pattFill`) as a shape's fill; `None` for no fill, picture and
/// group fills. `ph` as in [`color_alpha`].
pub(crate) fn fill(e: &El, scheme: SchemeRead, ph: Option<(Color, f32)>) -> Option<Fill> {
    let solid = |c: Option<&El>| {
        c.and_then(|c| color_alpha(c, scheme, ph))
            .map(|(color, transparency)| Fill::Solid {
                color,
                transparency,
            })
    };
    match e.name.as_str() {
        "a:solidFill" => solid(Some(e)),
        // EasyWriter engine-gaps-shapes: the pattern in its two colours (a theme's `phClr` ones too).
        "a:pattFill" => {
            let preset = e
                .attr("prst")
                .and_then(ew_doc::fill::pattern_named)
                .unwrap_or("pct5");
            let ink = |name: &str, default: Rgb| {
                e.child(name)
                    .and_then(|c| read_color(c, scheme, ph, false))
                    .map_or(default.into(), |(c, _)| c)
            };
            Some(Fill::Pattern(ew_doc::fill::PatternFill {
                preset: preset.into(),
                fg: ink("a:fgClr", Rgb::BLACK),
                bg: ink("a:bgClr", Rgb::WHITE),
            }))
        }
        "a:gradFill" => {
            let pct = |v: Option<&str>| {
                v.and_then(percent)
                    .map_or(0.0, |v| v.clamp(-100_000_000, 100_000_000) as f32 / 1000.0)
            };
            let rect = |r: Option<&El>| {
                r.map_or([0.0; 4], |r| ["l", "t", "r", "b"].map(|k| pct(r.attr(k))))
            };
            let stops = e
                .child("a:gsLst")
                .into_iter()
                .flat_map(|l| l.children("a:gs"))
                .take(MAX_STOPS * 4)
                .filter_map(|g| {
                    color_alpha(g, scheme, ph).map(|(color, transparency)| GradStop {
                        pos: pct(g.attr("pos")),
                        color,
                        transparency,
                    })
                })
                .collect();
            let on = |v: Option<&str>| v.is_some_and(|v| v == "1" || v == "true");
            let kind = match (e.child("a:path"), e.child("a:lin")) {
                (Some(p), _) => {
                    let shape = match p.attr("path") {
                        Some("rect") => PathShape::Rect,
                        Some("shape") => PathShape::Shape,
                        _ => PathShape::Circle,
                    };
                    GradientKind::Path {
                        shape,
                        focus: rect(p.child("a:fillToRect")),
                    }
                }
                (None, l) => GradientKind::Linear {
                    angle: l
                        .and_then(|l| l.attr("ang"))
                        .and_then(int)
                        .map_or(0.0, |a| (a % 21_600_000) as f32 / 60_000.0),
                    scaled: on(l.and_then(|l| l.attr("scaled"))),
                },
            };
            let flip = match e.attr("flip") {
                Some("x") => GradientFlip::X,
                Some("y") => GradientFlip::Y,
                Some("xy") => GradientFlip::Xy,
                _ => GradientFlip::None,
            };
            let tile = e.child("a:tileRect").map(|r| rect(Some(r)));
            Fill::Gradient(Arc::new(Gradient {
                stops,
                kind,
                tile,
                rot_with_shape: on(e.attr("rotWithShape")),
                flip,
            }))
            .sanitized()
        }
        _ => None,
    }
}

/// A preset colour (`a:prstClr/@val`, ECMA-376 Part 1 §20.1.10.48): the common ones; others are
/// unknown (`None`).
pub(crate) fn preset_color(name: &str) -> Option<Rgb> {
    let lower = name.to_ascii_lowercase();
    Some(match lower.as_str() {
        "black" => Rgb(0, 0, 0),
        "white" => Rgb(0xff, 0xff, 0xff),
        "red" => Rgb(0xff, 0, 0),
        "green" => Rgb(0, 0x80, 0),
        "lime" => Rgb(0, 0xff, 0),
        "blue" => Rgb(0, 0, 0xff),
        "yellow" => Rgb(0xff, 0xff, 0),
        "cyan" | "aqua" => Rgb(0, 0xff, 0xff),
        "magenta" | "fuchsia" => Rgb(0xff, 0, 0xff),
        "gray" | "grey" => Rgb(0x80, 0x80, 0x80),
        "silver" => Rgb(0xc0, 0xc0, 0xc0),
        "ltgray" | "ltgrey" | "lightgray" | "lightgrey" => Rgb(0xd3, 0xd3, 0xd3),
        "dkgray" | "dkgrey" | "darkgray" | "darkgrey" => Rgb(0xa9, 0xa9, 0xa9),
        "maroon" => Rgb(0x80, 0, 0),
        "navy" => Rgb(0, 0, 0x80),
        "olive" => Rgb(0x80, 0x80, 0),
        "purple" => Rgb(0x80, 0, 0x80),
        "teal" => Rgb(0, 0x80, 0x80),
        "orange" => Rgb(0xff, 0xa5, 0),
        "brown" => Rgb(0xa5, 0x2a, 0x2a),
        "pink" => Rgb(0xff, 0xc0, 0xcb),
        "gold" => Rgb(0xff, 0xd7, 0),
        "darkblue" | "dkblue" => Rgb(0, 0, 0x8b),
        "darkred" | "dkred" => Rgb(0x8b, 0, 0),
        "darkgreen" | "dkgreen" => Rgb(0, 0x64, 0),
        "lightblue" | "ltblue" => Rgb(0xad, 0xd8, 0xe6),
        "coral" => Rgb(0xff, 0x7f, 0x50),
        "salmon" => Rgb(0xfa, 0x80, 0x72),
        "tomato" => Rgb(0xff, 0x63, 0x47),
        "violet" => Rgb(0xee, 0x82, 0xee),
        "indigo" => Rgb(0x4b, 0, 0x82),
        "beige" => Rgb(0xf5, 0xf5, 0xdc),
        "ivory" => Rgb(0xff, 0xff, 0xf0),
        _ => return None,
    })
}

/// A system colour without its `lastClr`: the usual light-theme values of the common ones.
fn sys_color(name: &str) -> Option<Rgb> {
    Some(match name {
        "windowText" | "btnText" | "menuText" | "captionText" | "infoText" => Rgb(0, 0, 0),
        "window" | "menu" | "highlightText" => Rgb(0xff, 0xff, 0xff),
        "btnFace" | "3dLight" => Rgb(0xf0, 0xf0, 0xf0),
        "grayText" | "btnShadow" => Rgb(0xa0, 0xa0, 0xa0),
        "highlight" => Rgb(0x00, 0x78, 0xd7),
        _ => return None,
    })
}

/// Index into `Document::settings.theme_colors` (dk1, lt1, dk2, lt2, accent1..6, hlink, folHlink).
fn scheme_slot(name: &str) -> Option<usize> {
    Some(match name {
        "dk1" | "tx1" => 0,
        "lt1" | "bg1" => 1,
        "dk2" | "tx2" => 2,
        "lt2" | "bg2" => 3,
        "accent1" => 4,
        "accent2" => 5,
        "accent3" => 6,
        "accent4" => 7,
        "accent5" => 8,
        "accent6" => 9,
        "hlink" => 10,
        "folHlink" => 11,
        _ => return None,
    })
}

/// Theme colour `name` (`accent1`, `tx1`…) of `theme`.
pub(crate) fn scheme(name: &str, theme: &[Rgb]) -> Option<Rgb> {
    scheme_slot(name).map(|i| slot(theme, i))
}

/// `c` with its luminance changed by `f`.
pub(crate) fn lum(c: Rgb, f: impl Fn(f64) -> f64) -> Rgb {
    adjust_lum(c, f)
}

/// `c` with the DrawingML colour modifier `name` at `v` (see [`Rgb::modified`]).
fn modified(c: Rgb, name: &str, v: f64) -> Rgb {
    c.modified(name, v)
}

/// `c` with its HSL luminance changed by `f`.
pub(crate) fn adjust_lum(c: Rgb, f: impl Fn(f64) -> f64) -> Rgb {
    c.with_lum(f)
}

#[cfg(test)]
mod tests {
    use ew_doc::THEME_COLORS;

    use super::*;

    const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

    /// The element `name` with `attrs` and `body`, parsed.
    fn el(name: &str, attrs: &str, body: &str) -> El {
        crate::xml::parse(format!(r#"<{name} {NS} {attrs}>{body}</{name}>"#).as_bytes()).unwrap()
    }

    #[test]
    fn gradient_and_pattern_fills_take_their_first_colour() {
        let theme = THEME_COLORS.to_vec();
        let grad = el(
            "a:gradFill",
            "",
            r#"<a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs></a:gsLst>"#,
        );
        assert_eq!(paint(&grad, &theme), Some(Rgb(255, 0, 0)));
        let patt = el(
            "a:pattFill",
            r#"prst="dkDnDiag""#,
            r#"<a:fgClr><a:srgbClr val="00FF00"/></a:fgClr><a:bgClr><a:srgbClr val="0000FF"/></a:bgClr>"#,
        );
        assert_eq!(paint(&patt, &theme), Some(Rgb(0, 255, 0)));
        let ln = el(
            "a:ln",
            "",
            r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs></a:gsLst></a:gradFill>"#,
        );
        assert_eq!(fill_colour(&ln, &theme), Some(Rgb(255, 0, 0)));
        assert_eq!(fill_colour(&el("a:ln", "", "<a:noFill/>"), &theme), None);
    }

    #[test]
    fn tint_and_shade_move_towards_white_and_black() {
        let theme = THEME_COLORS.to_vec();
        let near = |c: Option<Rgb>| {
            c.is_some_and(|Rgb(r, g, b)| [r, g, b].iter().all(|x| x.abs_diff(128) <= 1))
        };
        assert!(near(color(
            &el("a:srgbClr", r#"val="000000""#, r#"<a:tint val="50000"/>"#),
            &theme
        )));
        assert!(near(color(
            &el("a:srgbClr", r#"val="FFFFFF""#, r#"<a:shade val="50000"/>"#),
            &theme
        )));
    }

    #[test]
    fn modifiers_apply_in_the_order_written() {
        let theme = THEME_COLORS.to_vec();
        let a = el(
            "a:srgbClr",
            r#"val="808080""#,
            r#"<a:lumMod val="50000"/><a:lumOff val="50000"/>"#,
        );
        let b = el(
            "a:srgbClr",
            r#"val="808080""#,
            r#"<a:lumOff val="50000"/><a:lumMod val="50000"/>"#,
        );
        assert_ne!(color(&a, &theme), color(&b, &theme));
    }

    #[test]
    fn a_share_reads_the_same_as_thousandths_and_as_a_percentage() {
        let scheme = SchemeRead::Value(&THEME_COLORS);
        let mut differ = Vec::new();
        for (thousandths, percentage) in [("40000", "40%"), ("37500", "37.5%")] {
            for name in ["lumMod", "lumOff", "tint", "shade", "satMod", "alpha"] {
                let read = |share: &str| {
                    let body = format!(r#"<a:{name} val="{share}"/>"#);
                    color_alpha(&el("a:srgbClr", r#"val="336699""#, &body), scheme, None)
                };
                if read(thousandths) != read(percentage) {
                    differ.push(format!("{name} {percentage}: {:?}", read(percentage)));
                }
            }
            for (name, attrs) in [
                ("scrgbClr", r#"r="SHARE" g="SHARE" b="SHARE""#),
                ("hslClr", r#"hue="7200000" sat="SHARE" lum="SHARE""#),
            ] {
                let read = |share: &str| {
                    let attrs = attrs.replace("SHARE", share);
                    color_alpha(&el(&format!("a:{name}"), &attrs, ""), scheme, None)
                };
                if read(thousandths) != read(percentage) {
                    differ.push(format!("{name} {percentage}: {:?}", read(percentage)));
                }
            }
        }
        let gradient = |stop: &str, inset: &str| {
            let body = format!(
                r#"<a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="{stop}"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="{inset}" t="{inset}" r="{inset}" b="{inset}"/></a:path>"#
            );
            fill(&el("a:gradFill", "", &body), scheme, None)
        };
        for (what, percentage) in [
            ("stop", gradient("60%", "50000")),
            ("rectangle", gradient("60000", "50%")),
        ] {
            if percentage != gradient("60000", "50000") {
                differ.push(format!("gradient {what}: {percentage:?}"));
            }
        }
        assert!(differ.is_empty(), "read differently: {differ:#?}");
    }

    #[test]
    fn a_strict_theme_colour_is_the_same_reference_with_the_same_modifiers() {
        let read = |lum_mod: &str, lum_off: &str| {
            let body = format!(r#"<a:lumMod val="{lum_mod}"/><a:lumOff val="{lum_off}"/>"#);
            let scheme = SchemeRead::Named(scope_of(&THEME_COLORS));
            color_in(&el("a:schemeClr", r#"val="accent1""#, &body), scheme)
        };
        let ordinary = read("37500", "62500");
        let Some(Color::Theme(reference)) = ordinary else {
            panic!("a theme colour taken by name is a reference: {ordinary:?}");
        };
        let shares: Vec<_> = reference.mods.iter().map(|m| (m.op, m.val)).collect();
        assert_eq!(shares, [(ModOp::LumMod, 37_500), (ModOp::LumOff, 62_500)]);
        assert_eq!(read("37.5%", "62.5%"), ordinary);
    }

    #[test]
    fn preset_colors_are_case_insensitive_and_include_common_names() {
        assert_eq!(preset_color("red"), Some(Rgb(255, 0, 0)));
        assert_eq!(preset_color("Red"), Some(Rgb(255, 0, 0)));
        assert_eq!(preset_color("darkBlue"), Some(Rgb(0, 0, 0x8b)));
        assert_eq!(preset_color("dkBlue"), Some(Rgb(0, 0, 0x8b)));
        assert_eq!(preset_color("lightGray"), Some(Rgb(0xd3, 0xd3, 0xd3)));
        assert_eq!(preset_color("ltGray"), Some(Rgb(0xd3, 0xd3, 0xd3)));
        assert_eq!(preset_color("gold"), Some(Rgb(0xff, 0xd7, 0)));
        assert_eq!(preset_color("unknownColor"), None);
    }
}
