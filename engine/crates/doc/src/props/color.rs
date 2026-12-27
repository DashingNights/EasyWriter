use super::{Deserialize, Serialize};

/// An sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl<'de> Deserialize<'de> for Rgb {
    /// Reads what it writes (`[r, g, b]`) and also a string [`Rgb::parse`] reads, so the colours in
    /// `CharProps` / `ParaProps` take the `RRGGBB` that `para.borders` and `table.shading` take (#865).
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, SeqAccess, Unexpected, Visitor};
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Rgb;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("`[r, g, b]`, `RRGGBB` or `#RRGGBB`")
            }
            fn visit_str<E: Error>(self, s: &str) -> Result<Rgb, E> {
                Rgb::parse(s).ok_or_else(|| E::invalid_value(Unexpected::Str(s), &self))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Rgb, A::Error> {
                let mut c = [0u8; 3];
                for (i, x) in c.iter_mut().enumerate() {
                    *x = a
                        .next_element()?
                        .ok_or_else(|| A::Error::invalid_length(i, &self))?;
                }
                if a.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(A::Error::invalid_length(4, &self));
                }
                Ok(Rgb(c[0], c[1], c[2]))
            }
        }
        d.deserialize_any(V)
    }
}

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    /// `RRGGBB` (no `#`).
    pub fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
    /// Parse `RRGGBB` or `#RRGGBB`.
    pub fn parse(s: &str) -> Option<Rgb> {
        let s = s.trim();
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let p = |i: usize| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        Some(Rgb(p(0)?, p(2)?, p(4)?))
    }
    /// This colour with the DrawingML colour modifier `name` (`lumMod`, `lumOff`, `tint`,
    /// `shade`, `satMod`, ECMA-376 §20.1.2.3) at `v` (1.0 = 100%); other names leave it
    /// unchanged.
    pub fn modified(self, name: &str, v: f64) -> Rgb {
        match name {
            "lumMod" => adjust_lum(self, |l| l * v),
            "lumOff" => adjust_lum(self, |l| l + v),
            "tint" => mix(self, 255.0, v),
            "shade" => mix(self, 0.0, v),
            "satMod" => {
                let (h, sat, l) = to_hsl(self);
                from_hsl(h, (sat * v).clamp(0.0, 1.0), l)
            }
            _ => self,
        }
    }
    /// The colour with hue `h` (0..1 of a turn), saturation `s` and lightness `l` (0..1).
    pub fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
        from_hsl(h, s, l)
    }
    /// This colour with its HSL luminance changed by `f`.
    pub fn with_lum(self, f: impl Fn(f64) -> f64) -> Rgb {
        adjust_lum(self, f)
    }
    pub fn luma(self) -> f32 {
        0.299 * self.0 as f32 + 0.587 * self.1 as f32 + 0.114 * self.2 as f32
    }
    /// WCAG 2's contrast ratio of this colour and `other`, 1 to 21: (lighter + 0.05) / (darker + 0.05) over their relative
    /// luminances.
    pub fn contrast_ratio(self, other: Rgb) -> f64 {
        let (a, b) = (relative_luminance(self), relative_luminance(other));
        let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }
}

/// WCAG 2's relative luminance of an sRGB colour, 0 for black to 1 for white.
fn relative_luminance(c: Rgb) -> f64 {
    let ch = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.0) + 0.7152 * ch(c.1) + 0.0722 * ch(c.2)
}

/// A text colour: automatic (black on light backgrounds, white on dark), a fixed colour, or one of the theme's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Default)]
pub enum TextColor {
    #[default]
    Auto,
    Rgb(Rgb),
    Theme(ThemeColor),
}

impl TextColor {
    /// The colour drawn under `scope`.
    pub fn ink(self, scope: ThemeScope) -> Ink {
        match self {
            TextColor::Auto => Ink::Auto,
            TextColor::Rgb(c) => Ink::Rgb(c),
            TextColor::Theme(t) => Ink::Rgb(t.resolve(scope)),
        }
    }
    /// `auto` or `automatic` (any case), or a colour [`Rgb::parse`] reads.
    pub fn parse(s: &str) -> Option<TextColor> {
        if s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("automatic") {
            Some(TextColor::Auto)
        } else {
            Rgb::parse(s).map(TextColor::Rgb)
        }
    }
}

impl<'de> Deserialize<'de> for TextColor {
    /// Reads what it writes (`"Auto"`, `{"Rgb": [r, g, b]}`, `{"Theme": ...}`) and also a string [`TextColor::parse`]
    /// reads, so `styles.modify` and `format.set` take the colours `format.color` takes.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, Unexpected};
        #[derive(Deserialize)]
        enum Written {
            Auto,
            Rgb(Rgb),
            Theme(ThemeColor),
        }
        match serde_json::Value::deserialize(d)? {
            serde_json::Value::String(s) => TextColor::parse(&s).ok_or_else(|| {
                D::Error::invalid_value(Unexpected::Str(&s), &"`auto`, `RRGGBB` or `#RRGGBB`")
            }),
            v => Ok(match serde_json::from_value(v).map_err(D::Error::custom)? {
                Written::Auto => TextColor::Auto,
                Written::Rgb(c) => TextColor::Rgb(c),
                Written::Theme(t) => TextColor::Theme(t),
            }),
        }
    }
}

/// A text colour after resolution. Written as [`TextColor`]'s first two variants are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Ink {
    #[default]
    Auto,
    Rgb(Rgb),
}

impl From<Ink> for TextColor {
    fn from(ink: Ink) -> TextColor {
        match ink {
            Ink::Auto => TextColor::Auto,
            Ink::Rgb(c) => TextColor::Rgb(c),
        }
    }
}

/// A colour outside text: fixed, or one of the theme's. Written, and shown by `{:?}`, as [`Rgb`] or [`ThemeColor`] is, so a
/// recorded draw list shows a fixed colour as `Rgb(r, g, b)`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Color {
    Rgb(Rgb),
    Theme(ThemeColor),
}

impl std::fmt::Debug for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Color::Rgb(c) => c.fmt(f),
            Color::Theme(t) => t.fmt(f),
        }
    }
}

impl Color {
    /// The colour drawn under `scope`.
    pub fn resolved(self, scope: ThemeScope) -> Rgb {
        match self {
            Color::Rgb(c) => c,
            Color::Theme(t) => t.resolve(scope),
        }
    }
    /// Replaces a theme colour by what it is under `scope`; whether it was one.
    pub fn fix(&mut self, scope: ThemeScope) -> bool {
        let fixed = Color::Rgb(self.resolved(scope));
        let changed = fixed != *self;
        *self = fixed;
        changed
    }
}

impl From<Rgb> for Color {
    fn from(c: Rgb) -> Color {
        Color::Rgb(c)
    }
}

/// A theme colour name in DrawingML's spelling. Dk1 to Lt2 name the theme's colours directly; the other twelve go
/// through the colour map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeSlot {
    Dk1,
    Lt1,
    Dk2,
    Lt2,
    Bg1,
    Tx1,
    Bg2,
    Tx2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Hlink,
    FolHlink,
}

impl ThemeSlot {
    /// The theme colour index this name stands for under `map`: 0 dk1, 1 lt1, 2 dk2, 3 lt2, 4 to 9 accent1 to
    /// accent6, 10 hlink, 11 folHlink.
    pub fn index(self, map: &ColorMap) -> usize {
        let mapped = |key: usize| usize::from(map.0[key]);
        match self {
            ThemeSlot::Dk1 => 0,
            ThemeSlot::Lt1 => 1,
            ThemeSlot::Dk2 => 2,
            ThemeSlot::Lt2 => 3,
            ThemeSlot::Bg1 => mapped(0),
            ThemeSlot::Tx1 => mapped(1),
            ThemeSlot::Bg2 => mapped(2),
            ThemeSlot::Tx2 => mapped(3),
            ThemeSlot::Accent1 => mapped(4),
            ThemeSlot::Accent2 => mapped(5),
            ThemeSlot::Accent3 => mapped(6),
            ThemeSlot::Accent4 => mapped(7),
            ThemeSlot::Accent5 => mapped(8),
            ThemeSlot::Accent6 => mapped(9),
            ThemeSlot::Hlink => mapped(10),
            ThemeSlot::FolHlink => mapped(11),
        }
    }
}

/// The 28 DrawingML colour transforms by element name (ECMA-376 Part 1, 20.1.2.3), whose values are in 1/100000,
/// and Word's two, `WordTint` and `WordShade`, whose value is a byte 0 to 255 (`w:themeTint`, `w:themeShade`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModOp {
    Alpha,
    AlphaMod,
    AlphaOff,
    Blue,
    BlueMod,
    BlueOff,
    Comp,
    Gamma,
    Gray,
    Green,
    GreenMod,
    GreenOff,
    Hue,
    HueMod,
    HueOff,
    Inv,
    InvGamma,
    Lum,
    LumMod,
    LumOff,
    Red,
    RedMod,
    RedOff,
    Sat,
    SatMod,
    SatOff,
    Shade,
    Tint,
    WordTint,
    WordShade,
}

/// One colour transform, written as the pair `[op, val]`; `val` is 0 for a transform that takes none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "(ModOp, i32)", into = "(ModOp, i32)")]
pub struct ColorMod {
    pub op: ModOp,
    pub val: i32,
}

impl From<(ModOp, i32)> for ColorMod {
    fn from((op, val): (ModOp, i32)) -> ColorMod {
        ColorMod { op, val }
    }
}

impl From<ColorMod> for (ModOp, i32) {
    fn from(m: ColorMod) -> (ModOp, i32) {
        (m.op, m.val)
    }
}

/// The most transforms a theme colour holds.
pub const MAX_COLOR_MODS: usize = 6;

/// At most [`MAX_COLOR_MODS`] transforms, in file order. The operations and the values are kept apart, which packs a colour
/// into fewer bytes than a list of pairs would, as a deck shape holds several inline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct ColorMods {
    ops: [Option<ModOp>; MAX_COLOR_MODS],
    vals: [i32; MAX_COLOR_MODS],
}

impl ColorMods {
    /// Appends `m`; `None` when the list is full.
    pub fn push(&mut self, m: ColorMod) -> Option<()> {
        let free = self.ops.iter().position(Option::is_none)?;
        self.ops[free] = Some(m.op);
        self.vals[free] = m.val;
        Some(())
    }
    pub fn iter(&self) -> impl Iterator<Item = ColorMod> + '_ {
        self.ops
            .iter()
            .zip(self.vals)
            .map_while(|(op, val)| op.map(|op| ColorMod { op, val }))
    }
    pub fn is_empty(&self) -> bool {
        self.ops[0].is_none()
    }
}

impl Serialize for ColorMods {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for ColorMods {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut mods = ColorMods::default();
        for m in Vec::<ColorMod>::deserialize(d)? {
            mods.push(m).ok_or_else(|| {
                D::Error::invalid_length(MAX_COLOR_MODS + 1, &"at most 6 colour transforms")
            })?;
        }
        Ok(mods)
    }
}

/// One of the theme's colours with its transforms, which apply in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThemeColor {
    pub slot: ThemeSlot,
    #[serde(default, skip_serializing_if = "ColorMods::is_empty")]
    pub mods: ColorMods,
}

impl ThemeColor {
    /// The colour under `scope`. A colour missing from the scope is the default theme's; `lumMod`, `lumOff`, `tint`,
    /// `shade` and `satMod` apply as [`Rgb::modified`] does, Word's tint and shade as the .docx reader applies
    /// `w:themeTint` and `w:themeShade`, and any other transform changes nothing.
    pub fn resolve(self, scope: ThemeScope) -> Rgb {
        let i = self.slot.index(scope.map);
        let mut c = scope
            .colors
            .get(i)
            .or_else(|| crate::THEME_COLORS.get(i))
            .copied()
            .unwrap_or(Rgb::BLACK);
        for m in self.mods.iter() {
            let drawing =
                |name| c.modified(name, (f64::from(m.val) / 100_000.0).clamp(-10.0, 10.0));
            let byte = f64::from(m.val.clamp(0, 255)) / 255.0;
            c = match m.op {
                ModOp::LumMod => drawing("lumMod"),
                ModOp::LumOff => drawing("lumOff"),
                ModOp::Tint => drawing("tint"),
                ModOp::Shade => drawing("shade"),
                ModOp::SatMod => drawing("satMod"),
                ModOp::WordTint => c.with_lum(|l| l * byte + (1.0 - byte)),
                ModOp::WordShade => c.with_lum(|l| l * byte),
                _ => c,
            };
        }
        c
    }
}

/// The names a colour map maps, in its order, and the theme colours by index, each in DrawingML's spelling.
const MAPPED: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];
const THEME_COLOR_NAMES: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// The theme colour index (0 to 11) each of bg1, tx1, bg2, tx2, accent1 to accent6, hlink and folHlink stands for.
/// Written as `p:clrMap` writes it: an object of the twelve names, each naming a theme colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColorMap([u8; 12]);

impl ColorMap {
    /// bg1 on lt1, tx1 on dk1, bg2 on lt2, tx2 on dk2, the rest on themselves.
    pub const DEFAULT: ColorMap = ColorMap([1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11]);
    /// The map from the theme colour index of each name, in the map's own order (bg1, tx1, bg2, tx2, accent1 to accent6,
    /// hlink, folHlink); `None` when an index is over 11.
    pub fn of(slots: [usize; 12]) -> Option<ColorMap> {
        slots
            .iter()
            .all(|i| *i < THEME_COLOR_NAMES.len())
            .then(|| ColorMap(slots.map(|i| i as u8)))
    }
    pub fn is_default(&self) -> bool {
        *self == ColorMap::DEFAULT
    }
}

impl Default for ColorMap {
    fn default() -> ColorMap {
        ColorMap::DEFAULT
    }
}

impl Serialize for ColorMap {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(
            MAPPED
                .iter()
                .zip(self.0)
                .map(|(key, i)| (*key, THEME_COLOR_NAMES[usize::from(i)])),
        )
    }
}

impl<'de> Deserialize<'de> for ColorMap {
    /// A name the map leaves out takes its default.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, Unexpected};
        let mut map = ColorMap::DEFAULT;
        for (key, colour) in std::collections::BTreeMap::<String, String>::deserialize(d)? {
            let Some(k) = MAPPED.iter().position(|m| *m == key) else {
                continue;
            };
            let i = THEME_COLOR_NAMES
                .iter()
                .position(|n| *n == colour)
                .ok_or_else(|| {
                    D::Error::invalid_value(Unexpected::Str(&colour), &"a theme colour name")
                })?;
            map.0[k] = i as u8;
        }
        Ok(map)
    }
}

/// The theme's heading (major) or body (minor) font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeFont {
    Major,
    Minor,
}

/// The script a font field is for: `CharProps::font` is Latin, `font_ea` East Asian, `font_cs` complex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontScript {
    Latin,
    EastAsian,
    Complex,
}

/// A font a run names: a face, or the theme's heading or body font. Written as the face's name, or as
/// `{"theme": "major"}` or `{"theme": "minor"}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FontName {
    Face(String),
    Theme(ThemeFont),
}

impl FontName {
    /// The face drawn under `scope` for text of `script`; `None` for a theme font whose face is empty.
    pub fn face<'a>(&'a self, scope: ThemeScope<'a>, script: FontScript) -> Option<&'a str> {
        match self {
            FontName::Face(f) => Some(f),
            FontName::Theme(t) => {
                let faces = match t {
                    ThemeFont::Major => scope.major,
                    ThemeFont::Minor => scope.minor,
                };
                let face = match script {
                    FontScript::Latin => faces.latin,
                    FontScript::EastAsian => faces.ea,
                    FontScript::Complex => faces.cs,
                };
                Some(face).filter(|f| !f.is_empty())
            }
        }
    }
}

impl From<String> for FontName {
    fn from(face: String) -> FontName {
        FontName::Face(face)
    }
}

impl From<&str> for FontName {
    fn from(face: &str) -> FontName {
        FontName::Face(face.to_string())
    }
}

impl Serialize for FontName {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            FontName::Face(f) => s.serialize_str(f),
            FontName::Theme(t) => {
                let mut m = s.serialize_map(Some(1))?;
                m.serialize_entry("theme", t)?;
                m.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for FontName {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Face(String),
            Theme { theme: ThemeFont },
        }
        Ok(match Written::deserialize(d)? {
            Written::Face(f) => FontName::Face(f),
            Written::Theme { theme } => FontName::Theme(theme),
        })
    }
}

/// A theme font's faces by script; an empty face is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct ThemeFaces<'a> {
    pub latin: &'a str,
    pub ea: &'a str,
    pub cs: &'a str,
}

impl ThemeFaces<'static> {
    pub const NONE: Self = ThemeFaces {
        latin: "",
        ea: "",
        cs: "",
    };
}

/// What a theme reference resolves against: the twelve theme colours, the colour map and the two fonts' faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ThemeScope<'a> {
    pub colors: &'a [Rgb],
    pub map: &'a ColorMap,
    pub major: ThemeFaces<'a>,
    pub minor: ThemeFaces<'a>,
}

impl ThemeScope<'static> {
    /// The default theme's colours and map, with no faces: for code that holds no theme.
    pub const OFFICE: Self = ThemeScope {
        colors: &crate::THEME_COLORS,
        map: &ColorMap::DEFAULT,
        major: ThemeFaces::NONE,
        minor: ThemeFaces::NONE,
    };
}

/// `tint` (towards `to` = 255) and `shade` (towards 0): `v` is the share of the original colour kept.
fn mix(c: Rgb, to: f64, v: f64) -> Rgb {
    let f = |x: u8| (x as f64 * v + to * (1.0 - v)).round().clamp(0.0, 255.0) as u8;
    Rgb(f(c.0), f(c.1), f(c.2))
}

/// `c` with its HSL luminance changed by `f`.
fn adjust_lum(c: Rgb, f: impl Fn(f64) -> f64) -> Rgb {
    let (h, s, l) = to_hsl(c);
    from_hsl(h, s, f(l).clamp(0.0, 1.0))
}

fn to_hsl(c: Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (c.0 as f64 / 255.0, c.1 as f64 / 255.0, c.2 as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    if s == 0.0 {
        return Rgb(byte(l), byte(l), byte(l));
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        byte(v)
    };
    Rgb(channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
}

#[cfg(test)]
mod tests {
    use super::{ColorMap, Rgb, ThemeSlot};

    #[test]
    fn a_colour_map_is_made_from_twelve_indices() {
        let swapped =
            ColorMap::of([0, 1, 2, 3, 9, 8, 7, 6, 5, 4, 11, 10]).expect("twelve theme colours");
        let index = |slot: ThemeSlot| slot.index(&swapped);
        assert_eq!(
            [
                ThemeSlot::Bg1,
                ThemeSlot::Tx1,
                ThemeSlot::Bg2,
                ThemeSlot::Tx2
            ]
            .map(index),
            [0, 1, 2, 3]
        );
        assert_eq!(
            [
                ThemeSlot::Accent1,
                ThemeSlot::Accent6,
                ThemeSlot::Hlink,
                ThemeSlot::FolHlink
            ]
            .map(index),
            [9, 4, 11, 10]
        );
        assert_eq!(
            [ThemeSlot::Dk1, ThemeSlot::Lt1].map(index),
            [0, 1],
            "dk1 and lt1 name their colour whatever the map says"
        );
        assert_eq!(
            ColorMap::of([1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11]),
            Some(ColorMap::DEFAULT)
        );
        assert_eq!(ColorMap::of([1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 12]), None);
    }

    #[test]
    fn contrast_ratio_matches_wcag() {
        assert!(
            (Rgb::BLACK.contrast_ratio(Rgb::WHITE) - 21.0).abs() < 0.01,
            "black on white is WCAG 2's 21 to 1"
        );
        assert!(
            (Rgb(0x77, 0x77, 0x77).contrast_ratio(Rgb::WHITE) - 4.48).abs() < 0.01,
            "777777 on white is 4.48 to 1"
        );
    }
}
