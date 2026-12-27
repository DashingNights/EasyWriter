use super::{Deserialize, Serialize};

/// How a floating object is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Wrap {
    /// In line with text (not floating).
    #[default]
    Inline,
    Square,
    Tight,
    Through,
    TopAndBottom,
    BehindText,
    InFrontOfText,
}

/// Which sides of a Square, Tight or Through object text may flow on (`@wrapText`, ECMA-376
/// Part 1, §20.4.3.7 `ST_WrapText`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum WrapText {
    /// Both sides of the object.
    #[default]
    BothSides,
    /// Only the left side: the band to the object's right stays empty.
    Left,
    /// Only the right side.
    Right,
    /// Only whichever side has more room, decided per line.
    Largest,
}

impl WrapText {
    /// From the OOXML value (`bothSides`, `left`, `right`, `largest`).
    pub fn from_ooxml(v: &str) -> Option<WrapText> {
        let v = v.trim();
        if v.eq_ignore_ascii_case("bothSides") || v.eq_ignore_ascii_case("both") {
            Some(WrapText::BothSides)
        } else if v.eq_ignore_ascii_case("left") {
            Some(WrapText::Left)
        } else if v.eq_ignore_ascii_case("right") {
            Some(WrapText::Right)
        } else if v.eq_ignore_ascii_case("largest") {
            Some(WrapText::Largest)
        } else {
            None
        }
    }

    /// The OOXML value.
    pub fn ooxml(self) -> &'static str {
        match self {
            WrapText::BothSides => "bothSides",
            WrapText::Left => "left",
            WrapText::Right => "right",
            WrapText::Largest => "largest",
        }
    }

    pub fn is_both(&self) -> bool {
        *self == WrapText::BothSides
    }
}

/// What a floating object's offset is relative to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    #[default]
    Column,
    Margin,
    Page,
    Paragraph,
    /// The page's left margin area (from the page's left edge to the text).
    LeftMargin,
    /// The page's right margin area (from the text to the page's right edge).
    RightMargin,
    /// The page's top margin area (from the page's top edge to the text).
    TopMargin,
    /// The page's bottom margin area (from the text to the page's bottom edge).
    BottomMargin,
    /// The inside margin (left on odd pages, right on even pages when mirrored).
    InsideMargin,
    /// The outside margin.
    OutsideMargin,
    /// The anchor character (horizontal only).
    Character,
    /// The anchor line (vertical only).
    Line,
}

/// Alignment of a floating object within its [`Anchor`] area, instead of an offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FloatAlign {
    /// Left or top.
    Start,
    Center,
    /// Right or bottom.
    End,
    Inside,
    Outside,
}

impl FloatAlign {
    /// From an OOXML alignment (`wp:align`, `w:tblpXSpec`, `w:tblpYSpec`).
    pub fn from_ooxml(v: &str) -> Option<FloatAlign> {
        match v {
            "left" | "top" => Some(FloatAlign::Start),
            "center" => Some(FloatAlign::Center),
            "right" | "bottom" => Some(FloatAlign::End),
            "inside" => Some(FloatAlign::Inside),
            "outside" => Some(FloatAlign::Outside),
            _ => None,
        }
    }

    /// The OOXML name on the horizontal (`left`, `right`) or vertical (`top`, `bottom`) axis.
    pub fn ooxml(self, horizontal: bool) -> &'static str {
        match (self, horizontal) {
            (FloatAlign::Start, true) => "left",
            (FloatAlign::Start, false) => "top",
            (FloatAlign::Center, _) => "center",
            (FloatAlign::End, true) => "right",
            (FloatAlign::End, false) => "bottom",
            (FloatAlign::Inside, _) => "inside",
            (FloatAlign::Outside, _) => "outside",
        }
    }
}

/// Floating placement (ignored when `wrap` is `Inline`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Float {
    pub wrap: Wrap,
    /// The sides text wraps on (Square, Tight and Through).
    #[serde(skip_serializing_if = "WrapText::is_both")]
    pub wrap_text: WrapText,
    pub h_rel: Anchor,
    pub v_rel: Anchor,
    /// Offsets, points (used when the matching alignment is `None`).
    pub x: f32,
    pub y: f32,
    /// Alignments within the anchor area; they take precedence over the offsets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h_align: Option<FloatAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_align: Option<FloatAlign>,
    /// Distance from surrounding text at the left and right (points).
    pub dist: f32,
    /// Distance from surrounding text above and below (points).
    pub dist_top: f32,
    pub dist_bottom: f32,
    /// Room around the object for effects such as shadows (left, top, right, bottom, points),
    /// inline or floating: lines and surrounding text keep clear of it. Rotation's own overhang
    /// is not in here: it follows from [`Float::rot`] (see [`Float::spin_pad`]).
    pub effect: [f32; 4],
    /// Rotation clockwise about the object's centre, degrees (DrawingML `a:xfrm/@rot`). Offsets
    /// and the size stay those of the unrotated frame, as in Word; see [`Float::spin`].
    #[serde(skip_serializing_if = "is_zero")]
    pub rot: f32,
    /// Mirrored left to right / top to bottom (`a:xfrm/@flipH`, `@flipV`).
    #[serde(skip_serializing_if = "is_false")]
    pub flip_h: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub flip_v: bool,
    /// The outline Tight and Through wrapping follow (`wp:wrapPolygon`), in the object's own
    /// (unrotated) frame; `None` = derived from the object (see [`crate::wrap`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap_polygon: Option<std::sync::Arc<crate::wrap::WrapPolygon>>,
    /// What the drawing is, for screen readers and exports (`wp:docPr` `@descr`, `@title` and the
    /// decorative mark). See [`InlineObject::alt_text`].
    #[serde(skip_serializing_if = "AltText::is_empty")]
    pub alt: AltText,
    /// Hidden (`wp:docPr/@hidden`, VML `visibility:hidden`): kept and saved, but neither drawn nor
    /// laid out, as Word for Windows does (Word for Mac draws hidden VML shapes).
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Anchored in a table cell but placed on the page, not in the cell (`wp:anchor/@layoutInCell`
    /// off, any VML shape in a header or footer): a picture watermark in a header that starts with a table.
    #[serde(skip_serializing_if = "is_false")]
    pub outside_cell: bool,
    /// Stacking order among floating objects (`wp:anchor/@relativeHeight`): higher is drawn on
    /// top. 0 = unknown, drawn in document order (objects inserted here, or from other formats).
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub z: u32,
    /// EasyWriter: a picture cropped to a shape (Picture Format › Crop › Crop to Shape); `None` for a rectangle and
    /// for anything but a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop_shape: Option<std::sync::Arc<CropShape>>,
    /// EasyWriter engine-gaps-pictures: a picture's outline (Picture Format › Picture Border, `pic:spPr/a:ln`); `None` for no
    /// outline and for anything but a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<crate::line_dash::Outline>,
    /// EasyWriter engine-gaps-pictures: a picture's effects (Picture Format › Picture Effects: `pic:spPr`'s a:effectLst,
    /// a:scene3d and a:sp3d), drawn over the picture and its outline; empty for anything but a picture.
    #[serde(skip_serializing_if = "crate::effects::ShapeEffects::is_empty")]
    pub fx: crate::effects::ShapeEffects,
    /// What a drawing's file wrote that the model does not hold, kept as the file wrote it ([`KeptLook`]): its 3-D
    /// format and properties' extensions, the local DPI mark of its picture's or picture fill's blip, and a shape's
    /// style references. A save writes each back, the mark only into a blip the drawing still has; a typed rotation or
    /// top bevel the person changed is written in place of the file's camera or top bevel, and the rest of the 3-D
    /// format stays. `None` for a drawing no file gave them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_look: Option<std::sync::Arc<KeptLook>>,
    /// EasyWriter: the drawing's stable id (schema version 2, `ids.rs`); 0 on a group's members, which frames do not report.
    #[serde(skip_serializing_if = "crate::Id::is_unset")]
    pub id: crate::Id,
    /// EasyWriter: this drawing is one of EasyWriter's own objects (viewport-design.md section 5.3), and the drawing is its
    /// fallback: the engine places and paints the drawing, and the object's component draws the object over it.
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub r#box: Option<std::sync::Arc<ObjectBox>>,
    /// EasyWriter engine-fidelity-3: a width or height relative to a page area (`wp14:sizeRelH`, `wp14:sizeRelV`): the
    /// area (Margin, Page, or one of the margins) and the fraction of its width or height. The layout sizes the drawing
    /// from it on each page; the stored size stays the one the file gave.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rel_w: Option<(Anchor, f32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rel_h: Option<(Anchor, f32)>,
    /// EasyWriter engine-fidelity-4: the file a linked picture reads (`a:blip r:link`, VML `r:href`, or an external `r:id`),
    /// as the file gave it. The picture's stored data, when the file kept one, is what is drawn; a picture linked only (Word's
    /// `INCLUDEPICTURE \d`) has none and draws as a frame of its size. `None` for anything but a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The drawing's own link (`a:hlinkClick` in its frame's `wp:docPr`): `#name` for a place in the document, as a run's
    /// link holds one, else the address as the file gave it. `None` when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hyperlink: Option<String>,
    /// EasyWriter engine-gaps-shapes: the objects an Ungroup split share a number (the highest is the last ungrouped), so
    /// Layout › Group › Regroup can put them back together; 0 for any other object. Not saved to Word files.
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub regroup: u32,
    // A picture's colour and corrections and the pictures it is drawn from follow these fields in its stored `float`
    // ([`super::PictureFloat`]).
}

/// What a drawing's `spPr` held after its effects that the model does not write: `a:scene3d`, `a:sp3d` and `a:extLst`,
/// each as the file wrote it, with the 3-D rotation and top bevel read from them; and the `a:blip` extension holding
/// Word's `a14:useLocalDpi` of a picture or of a shape's picture fill; and a shape's style references (`wps:style`).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KeptLook {
    /// Each element as the docx reader's `El::to_xml` gives it, in file order.
    pub xml: Vec<String>,
    /// The drawing's own typed rotation and bevel when it was read: a typed value that differs from these is the person's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<crate::effects::Rotation3d>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bevel: Option<crate::effects::Bevel>,
}

/// The most bytes of [`KeptLook::xml`] the docx reader keeps from a file; a stored record or an op is not held to it.
pub const MAX_KEPT_LOOK: usize = 64 * 1024;

/// EasyWriter: one of EasyWriter's own objects inside a document (a smart canvas, a plan chart, a video or GIF): its kind
/// ("canvas", "planChart", "media") and its data, an opaque JSON string that only the kind's own code reads. The drawing that
/// holds it is its fallback, which `box.set` replaces with a picture of the object at each commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ObjectBox {
    pub kind: String,
    pub data: String,
    /// A media object's file (docs/plans/engine/stage3-forum.md section 2): the data URL of a video or GIF, or the https
    /// address of one still to be downloaded. Empty for every other kind.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file: String,
}

/// EasyWriter: the shape a picture is cropped to (`pic:spPr/a:prstGeom` other than `rect`): the preset's name and
/// adjust values, saved back as they came, and its outline, a freeform stretched over the picture's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CropShape {
    pub preset: String,
    pub adj: Vec<(String, i64)>,
    pub outline: crate::freeform::Freeform,
}

/// Longest alternative text kept (characters): hostile files and commands are capped.
pub const MAX_ALT_TEXT: usize = 10_000;

/// A drawing's alternative text (Picture/Shape Format › Accessibility › Alt Text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AltText {
    /// The description of a shape, text box or group. Pictures and charts keep theirs in their
    /// own `alt`; read it with [`InlineObject::alt_text`], which knows where it is.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The short title (`wp:docPr/@title`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Decorative: it adds nothing to the content, so screen readers skip it and the
    /// accessibility checker doesn't ask for a description.
    #[serde(skip_serializing_if = "is_false")]
    pub decorative: bool,
}

impl AltText {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.title.is_empty() && !self.decorative
    }
}

/// `s` cut to [`MAX_ALT_TEXT`] characters.
pub fn cap_alt(s: &str) -> String {
    s.chars().take(MAX_ALT_TEXT).collect()
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl Float {
    /// The rotation and flips, the angle normalised to `0..360` (a NaN angle is no rotation).
    pub fn spin(&self) -> ew_geom::Spin {
        ew_geom::Spin::new(self.rot, self.flip_h, self.flip_v)
    }
    /// Set the rotation and flips (the angle normalised).
    pub fn set_spin(&mut self, s: ew_geom::Spin) {
        self.rot = ew_geom::normalize_degrees(s.deg);
        self.flip_h = s.flip_h;
        self.flip_v = s.flip_v;
    }
    /// How far a `w` × `h` frame's rotated bounds reach past it on each side (x, y): the room a
    /// rotated object takes beyond its frame (zero unrotated; negative where the turned object
    /// is narrower than its frame, as a wide picture turned 90° is).
    pub fn spin_pad(&self, w: f32, h: f32) -> (f32, f32) {
        let (w, h) = (
            ew_geom::finite(w).clamp(0.0, 4000.0),
            ew_geom::finite(h).clamp(0.0, 4000.0),
        );
        let (bw, bh) = self.spin().extent(w, h);
        ((bw - w) / 2.0, (bh - h) / 2.0)
    }
    /// The effect extents, finite and clamped (left, top, right, bottom).
    pub fn effect_extent(&self) -> [f32; 4] {
        self.effect.map(|v| {
            if v.is_finite() {
                v.clamp(0.0, 1584.0)
            } else {
                0.0
            }
        })
    }
}
