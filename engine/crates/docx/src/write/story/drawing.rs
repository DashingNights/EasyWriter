use super::object::ink_name;
use super::{
    Anchor, Fill, Float, GradientFlip, GradientKind, InlineObject, PartRels, PathShape,
    ShapeEffects, W, Wrap, Writer, emu, n, rt,
};
use crate::read::drawing_color::SchemeRead;
use ew_doc::fill::PictureFill;
use ew_doc::freeform::FreePath;
use ew_doc::props::{Color, ColorMod, ModOp, ThemeScope};
use ew_doc::shape::{Corners, Geometry, InkMark, Join, LineEnd, Shape, Stroke, Sweep, top_layer};
use ew_shape::kurbo::{PathEl, Point, QuadBez};
use ew_shape::{Outline, PartFill};

pub(super) struct DrawingInfo<'a> {
    pub float: &'a Float,
    pub size: (f32, f32),
    pub docpr: &'a str,
    pub name: &'a str,
    pub alt: &'a str,
    /// The id of the frame's link relationship ([`frame_link`]).
    pub link: Option<String>,
}

/// The relationship of a drawing's own link, added to `rels`: internal for a place in the document
/// (`#Intro`), external for an address. `None` when the drawing has no link.
pub(super) fn frame_link(rels: &mut PartRels, float: &Float) -> Option<String> {
    let link = float.hyperlink.as_deref().filter(|l| !l.is_empty())?;
    Some(rels.add(rt::HYPERLINK, link, !link.starts_with('#')))
}

/// How a writer writes the theme colours of a look.
#[derive(Clone, Copy, Debug)]
pub enum SchemeWrite<'a> {
    /// As `a:srgbClr`, with the value each has under this scope.
    Value(ThemeScope<'a>),
    /// As `a:schemeClr` with its transforms in order.
    Named,
}

/// `m` in DrawingML's transforms: Word's tint and shade as the luminance transforms that draw the same, any other as it is.
pub fn drawing_transforms(m: ColorMod) -> impl Iterator<Item = ColorMod> {
    let share = (f64::from(m.val.clamp(0, 255)) / 255.0 * 100_000.0).round() as i32;
    let lum = |op, val| ColorMod { op, val };
    let (first, second) = match m.op {
        ModOp::WordTint => (
            lum(ModOp::LumMod, share),
            Some(lum(ModOp::LumOff, 100_000 - share)),
        ),
        ModOp::WordShade => (lum(ModOp::LumMod, share), None),
        _ => (m, None),
    };
    std::iter::once(first).chain(second)
}

/// The name DrawingML spells a theme colour or a transform with, which is how the model writes it.
fn spelling(name: impl serde::Serialize) -> String {
    match serde_json::to_value(name) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

/// `c` as its DrawingML element, with its opacity `alpha` (thousandths of a percent) where its holder gives one.
pub fn color(w: &mut W, c: Color, alpha: Option<i64>, scheme: SchemeWrite) {
    let (tag, val, mods) = match (c, scheme) {
        (Color::Theme(t), SchemeWrite::Named) => (
            "a:schemeClr",
            spelling(t.slot),
            t.mods.iter().flat_map(drawing_transforms).collect(),
        ),
        (Color::Theme(t), SchemeWrite::Value(scope)) => {
            ("a:srgbClr", t.resolve(scope).hex(), Vec::new())
        }
        (Color::Rgb(c), _) => ("a:srgbClr", c.hex(), Vec::new()),
    };
    if mods.is_empty() && alpha.is_none() {
        return w.empty(tag, &[("val", &val)]);
    }
    w.open(tag, &[("val", &val)]);
    for m in mods {
        let name = format!("a:{}", spelling(m.op));
        match m.op {
            ModOp::Comp | ModOp::Gamma | ModOp::Gray | ModOp::Inv | ModOp::InvGamma => {
                w.empty(&name, &[]);
            }
            _ => w.empty(&name, &[("val", &n(m.val.into()))]),
        }
    }
    if let Some(alpha) = alpha {
        w.empty("a:alpha", &[("val", &n(alpha))]);
    }
    w.close(tag);
}

impl Writer<'_> {
    /// A picture's `pic:pic` (the image in `media/{file}`), at `off` in its group (or 0, 0).
    pub(super) fn pic(
        &mut self,
        w: &mut W,
        o: &InlineObject,
        file: &str,
        off: (f32, f32),
        rels: &mut PartRels,
    ) {
        let InlineObject::Image {
            media,
            w: iw,
            h: ih,
            alt,
            crop,
            float,
            ..
        } = o
        else {
            return;
        };
        // EasyWriter engine-fidelity-4: a picture linked to a file keeps the link (`r:link`, an external relationship) and,
        // when it has one, its stored data (`r:embed`); linked only, it has no data and no file name.
        let rid = (!file.is_empty()).then(|| rels.add(rt::IMAGE, &format!("media/{file}"), false));
        let link = float.link.as_deref().map(|l| rels.add(rt::IMAGE, l, true));
        if rid.is_some() {
            self.used_media.insert(media.to_string());
        }
        w.open("pic:pic", &[]);
        w.open("pic:nvPicPr", &[]);
        nv_props(w, "pic:cNvPr", "0", file, alt, float, None);
        w.open("pic:cNvPicPr", &[]);
        w.empty(
            "a:picLocks",
            &[("noChangeAspect", "1"), ("noChangeArrowheads", "1")],
        );
        w.close("pic:cNvPicPr");
        w.close("pic:nvPicPr");
        w.open("pic:blipFill", &[]);
        // EasyWriter engine-pictures-2: an SVG picture goes out as Word writes it, its PNG copy in a:blip and the SVG beside it
        // (asvg:svgBlip); and the picture Word 2010's corrections were drawn from beside the picture (a14:imgLayer).
        let mut part = |key: Option<&str>, rel: &str| {
            let key = key?;
            let file = self.media_files.get(key)?.clone();
            self.used_media.insert(key.to_string());
            Some(rels.add(rel, &format!("media/{file}"), false))
        };
        let svg = rid.is_some() && file.to_ascii_lowercase().ends_with(".svg");
        let fallback = if svg {
            part(float.fallback(), rt::IMAGE)
        } else {
            None
        };
        let layer = if float.adjust().in_pixels() {
            part(float.layer(), super::picture_look::HDPHOTO)
        } else {
            None
        };
        // EasyWriter engine-pictures-3: the picture Word showed over an HD Photo original, when the picture shows a later change
        // drawn on it, so a reload draws the next change from it.
        let copy = float
            .word_copy()
            .filter(|c| layer.is_some() && *media != c.media)
            .and_then(|c| Some((part(Some(&c.media), rt::IMAGE)?, &c.adjust)));
        let shown = self
            .doc
            .media
            .get(media.as_str())
            .map_or(&[][..], |b| b.as_slice());
        let (main, svg_rid) = match (svg, fallback) {
            (true, Some(png)) => (Some(png), rid.clone()),
            // No PNG copy (the SVG could not be drawn): a blip with no picture, as a reader without SVG must not get the SVG.
            (true, None) => (None, rid.clone()),
            _ => (rid.clone(), None),
        };
        let blip: Vec<(&str, &str)> = [("r:embed", main.as_deref()), ("r:link", link.as_deref())]
            .into_iter()
            .filter_map(|(k, v)| Some((k, v?)))
            .collect();
        let copy = copy.as_ref().map(|(rid, a)| (rid.as_str(), *a, shown));
        super::picture_look::blip(
            w,
            &blip,
            float.adjust(),
            layer.as_deref(),
            svg_rid.as_deref(),
            copy,
            float.kept_look.as_deref(),
        );
        if crop.iter().any(|c| *c != 0.0) {
            // EasyWriter: negative crops (blank space beside the picture) are written back too.
            let c = |v: f32| n((ew_geom::finite(v).clamp(-10.0, 1.0) * 100_000.0).round() as i64);
            w.empty(
                "a:srcRect",
                &[
                    ("l", &c(crop[0])),
                    ("t", &c(crop[1])),
                    ("r", &c(crop[2])),
                    ("b", &c(crop[3])),
                ],
            );
        }
        w.open("a:stretch", &[]);
        w.empty("a:fillRect", &[]);
        w.close("a:stretch");
        w.close("pic:blipFill");
        w.open("pic:spPr", &[("bwMode", "auto")]);
        xfrm(w, off, *iw, *ih, float.spin());
        // EasyWriter: a picture cropped to a shape keeps its preset.
        match &float.crop_shape {
            Some(s) => {
                w.open("a:prstGeom", &[("prst", s.preset.as_str())]);
                w.open("a:avLst", &[]);
                for (n, v) in &s.adj {
                    w.empty(
                        "a:gd",
                        &[("name", n.as_str()), ("fmla", &format!("val {v}"))],
                    );
                }
                w.close("a:avLst");
            }
            None => {
                w.open("a:prstGeom", &[("prst", "rect")]);
                w.empty("a:avLst", &[]);
            }
        }
        w.close("a:prstGeom");
        // EasyWriter engine-gaps-pictures: its outline and effects.
        super::picture_look::picture_look(
            w,
            float.outline.as_ref(),
            &float.fx,
            float.kept_look.as_deref(),
            self.doc.settings.theme_scope(),
        );
        w.close("pic:spPr");
        w.close("pic:pic");
    }

    /// A shape's or text box's `wps:wsp` with drawing id `id`, at `off` in its group, where it carries its own
    /// `wps:cNvPr`; `off` is None for a shape that is a drawing of its own (its `wp:docPr` holds the id). A shape its
    /// DrawingML does not give back goes into the stash under that id as well.
    pub(super) fn wsp(
        &mut self,
        w: &mut W,
        o: &InlineObject,
        id: &str,
        off: Option<(f32, f32)>,
        rels: &mut PartRels,
        depth: usize,
    ) {
        let InlineObject::Shape {
            w: sw,
            h: sh,
            story,
            float,
            opacity,
            shape,
            extra,
        } = o
        else {
            return;
        };
        let unbound = shape.unbound();
        let shape: &Shape = &unbound;
        let kind = shape.geometry.kind();
        let ink = ink_of(shape);
        w.open("wps:wsp", &[]);
        if off.is_some() {
            let name = shape_name(ink, id);
            nv_props(w, "wps:cNvPr", id, &name, &float.alt.text, float, None);
        }
        if kind.is_connector() {
            // A connector's glued ends (ECMA-376 §20.1.2.2.8 `cNvCxnSpPr`).
            let ends = [("a:stCxn", extra.start), ("a:endCxn", extra.end)];
            if ends.iter().any(|(_, e)| e.is_some()) {
                w.open("wps:cNvCnPr", &[]);
                for (tag, e) in ends {
                    if let Some(e) = e {
                        w.empty(
                            tag,
                            &[("id", &e.id.to_string()), ("idx", &e.site.to_string())],
                        );
                    }
                }
                w.close("wps:cNvCnPr");
            } else {
                w.empty("wps:cNvCnPr", &[]);
            }
        } else if extra.text_box {
            w.empty("wps:cNvSpPr", &[("txBox", "1")]);
        } else {
            w.empty("wps:cNvSpPr", &[]);
        }
        let style = float
            .kept_look
            .as_deref()
            .and_then(super::picture_look::kept_style);
        let themed = style.as_ref().map(|s| {
            let scheme = SchemeRead::Value(&self.doc.settings.theme_colors);
            crate::read::story::drawing::style_effects(Some(s), &self.theme_styles, scheme)
        });
        let own = ShapeEffects {
            bevel: None,
            rotation: None,
            ..shape.effects.sanitized()
        };
        // Word draws the effect a kept style reference names when the shape has no effect list of its own.
        let bare;
        let drawn = if themed == Some(own) && !own.is_empty() {
            bare = Shape {
                effects: ShapeEffects::default(),
                ..shape.clone()
            };
            &bare
        } else {
            shape
        };
        let dpi = super::picture_look::kept_local_dpi(float.kept_look.as_deref());
        w.open("wps:spPr", &[]);
        xfrm(w, off.unwrap_or_default(), *sw, *sh, float.spin());
        let scheme = SchemeWrite::Value(self.doc.settings.theme_scope());
        look(
            w,
            drawn,
            *opacity,
            [*sw, *sh],
            &mut |w, fill, opacity| {
                self.shape_fill(w, fill, opacity, rels, [*sw, *sh], dpi.as_ref())
            },
            scheme,
        );
        // An own empty list in front of the reference: the theme's effect, turned off.
        if themed.is_some_and(|t| !t.is_empty()) && own.is_empty() {
            w.empty("a:effectLst", &[]);
        }
        super::picture_look::solid(w, &shape.effects, float.kept_look.as_deref());
        w.close("wps:spPr");
        if let Some(s) = &style {
            w.raw(&s.to_xml());
        }
        if !crate::drawingml::states(shape, *opacity, [*sw, *sh], scheme) {
            self.stash_shape(id, shape, *opacity);
        }
        // Its text, within the same bounds layout shows boxes inside boxes with. A box linked
        // from another (Create Link) shows the rest of that box's text: it names the chain and
        // its place in it instead.
        let part = (*story).and_then(|id| {
            self.doc
                .parts
                .get(&id)
                .filter(|p| p.kind == ew_doc::PartKind::TextBox)
                .map(|p| (id, p))
        });
        let link = part.and_then(|(id, _)| self.txbx_links.get(&id).copied());
        if let Some((n, seq)) = link.filter(|(_, seq)| *seq > 0) {
            w.empty(
                "wps:linkedTxbx",
                &[("id", &n.to_string()), ("seq", &seq.to_string())],
            );
        } else if let Some((id, part)) = part
            && self.boxes.enter(id)
        {
            match link {
                Some((n, _)) => w.open("wps:txbx", &[("id", &n.to_string())]),
                None => w.open("wps:txbx", &[]),
            }
            w.open("w:txbxContent", &[]);
            if self.written_boxes.insert(id) {
                let blocks = part.blocks.clone();
                self.blocks(w, &blocks, rels, false, depth + 1);
            } else {
                w.empty("w:p", &[]);
            }
            w.close("w:txbxContent");
            w.close("wps:txbx");
            self.boxes.leave();
        }
        // Text direction and alignment, when not the defaults.
        let body = part.map(|(_, p)| p.body).unwrap_or_default();
        let mut attrs: Vec<(&str, &str)> = Vec::new();
        if body.vert != ew_doc::props::TextVert::Horz {
            attrs.push(("vert", body.vert.ooxml()));
        }
        if body.anchor != ew_doc::props::VAlign::Top {
            attrs.push(("anchor", ew_doc::props::anchor_ooxml(body.anchor)));
        }
        // Internal margins, when the box has its own.
        let inset = body
            .inset
            .map(|i| i.map(|v| v.min(ew_doc::MAX_TEXT_BOX_INSET).to_string()));
        if let Some(inset) = &inset {
            for (n, v) in ["lIns", "tIns", "rIns", "bIns"].into_iter().zip(inset) {
                attrs.push((n, v));
            }
        }
        // EasyWriter: the attributes the file had, before the model's. With a text body the model owns direction,
        // anchor and insets (it may have changed them) and writes them when they differ from the defaults; the file's own
        // copy of a default stays when the model left that default as it was.
        let defaults = [
            ("vert", "horz"),
            ("anchor", "t"),
            ("lIns", "91440"),
            ("tIns", "45720"),
            ("rIns", "91440"),
            ("bIns", "45720"),
        ];
        let owned_default = |k: &str, v: &str| match defaults.iter().find(|(d, _)| *d == k) {
            Some((_, dv)) => part.is_none() || v == *dv,
            None => true,
        };
        let kept: Vec<(&str, &str)> = extra
            .body_attrs
            .iter()
            .filter(|(k, v)| !attrs.iter().any(|(a, _)| a == k) && owned_default(k, v))
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let attrs: Vec<(&str, &str)> = kept.into_iter().chain(attrs.iter().copied()).collect();
        let warp = extra.warp.as_ref().and_then(|t| t.sanitized());
        if warp.is_none() && !body.auto_fit {
            w.empty("wps:bodyPr", &attrs);
        } else {
            w.open("wps:bodyPr", &attrs);
            if let Some(warp) = &warp {
                text_warp(w, warp);
            }
            if body.auto_fit {
                w.empty("a:spAutoFit", &[]);
            }
            w.close("wps:bodyPr");
        }
        w.close("wps:wsp");
    }

    /// A `w:drawing` holding `graphic` (an `a:graphic`) in a frame of the object's size and place.
    pub(super) fn graphic_frame(
        &mut self,
        w: &mut W,
        info: DrawingInfo<'_>,
        graphic: &crate::xml::El,
    ) {
        let float = info.float;
        w.open("w:drawing", &[]);
        self.drawing_open(w, info);
        w.empty("wp:cNvGraphicFramePr", &[]);
        w.raw(&graphic.to_xml());
        drawing_close(w, float);
        w.close("w:drawing");
    }

    pub(super) fn drawing_open(&mut self, w: &mut W, info: DrawingInfo<'_>) {
        let DrawingInfo {
            float,
            size: (iw, ih),
            docpr,
            name,
            alt,
            link,
        } = info;
        let (cx, cy) = (emu(iw.max(0.0)), emu(ih.max(0.0)));
        if float.wrap == Wrap::Inline {
            w.open(
                "wp:inline",
                &[
                    ("distT", "0"),
                    ("distB", "0"),
                    ("distL", "0"),
                    ("distR", "0"),
                ],
            );
        } else {
            let d = emu(float.dist.clamp(0.0, 1584.0));
            let (dt, db) = (
                emu(float.dist_top.clamp(0.0, 1584.0)),
                emu(float.dist_bottom.clamp(0.0, 1584.0)),
            );
            // The stacking order read from the file is kept; objects without one stack in
            // document order above it.
            self.z = if float.z > 0 {
                float.z
            } else {
                self.z.saturating_add(1)
            };
            let behind = if float.wrap == Wrap::BehindText {
                "1"
            } else {
                "0"
            };
            w.open(
                "wp:anchor",
                &[
                    ("distT", &dt),
                    ("distB", &db),
                    ("distL", &d),
                    ("distR", &d),
                    ("simplePos", "0"),
                    ("relativeHeight", &self.z.to_string()),
                    ("behindDoc", behind),
                    ("locked", "0"),
                    ("layoutInCell", if float.outside_cell { "0" } else { "1" }),
                    ("allowOverlap", "1"),
                ],
            );
            w.empty("wp:simplePos", &[("x", "0"), ("y", "0")]);
            let rel = |a: Anchor, horiz: bool| match (a, horiz) {
                (Anchor::Margin, _) => "margin",
                (Anchor::Page, _) => "page",
                (Anchor::InsideMargin, _) => "insideMargin",
                (Anchor::OutsideMargin, _) => "outsideMargin",
                (Anchor::LeftMargin, true) => "leftMargin",
                (Anchor::RightMargin, true) => "rightMargin",
                (Anchor::Character, true) => "character",
                (Anchor::TopMargin, false) => "topMargin",
                (Anchor::BottomMargin, false) => "bottomMargin",
                (Anchor::Line, false) => "line",
                (_, true) => "column",
                (_, false) => "paragraph",
            };
            for (tag, horiz, a, rf, off) in [
                ("wp:positionH", true, float.h_align, float.h_rel, float.x),
                ("wp:positionV", false, float.v_align, float.v_rel, float.y),
            ] {
                w.open(tag, &[("relativeFrom", rel(rf, horiz))]);
                match a {
                    Some(a) => w.leaf("wp:align", &[], a.ooxml(horiz)),
                    None => w.leaf("wp:posOffset", &[], &emu(off)),
                }
                w.close(tag);
            }
        }
        w.empty("wp:extent", &[("cx", &cx), ("cy", &cy)]);
        // Word's effect extent also covers a rotated object's overhang (its rotated bounds).
        let (px, py) = float.spin_pad(iw, ih);
        let [el, et, er, eb] = float.effect_extent();
        let [el, et, er, eb] = [el + px, et + py, er + px, eb + py].map(emu);
        w.empty(
            "wp:effectExtent",
            &[("l", &el), ("t", &et), ("r", &er), ("b", &eb)],
        );
        match float.wrap {
            Wrap::Inline => {}
            Wrap::Square => w.empty("wp:wrapSquare", &[("wrapText", float.wrap_text.ooxml())]),
            Wrap::Tight | Wrap::Through => {
                let tag = if float.wrap == Wrap::Tight {
                    "wp:wrapTight"
                } else {
                    "wp:wrapThrough"
                };
                w.open(tag, &[("wrapText", float.wrap_text.ooxml())]);
                // The object's own polygon, or its rectangle (the schema requires one).
                let s = ew_doc::wrap::WRAP_SPACE;
                let (edited, pts) = match float.wrap_polygon.as_deref() {
                    Some(p) if p.points.len() >= 3 => (p.edited, p.points.clone()),
                    _ => (false, vec![[0, 0], [0, s], [s, s], [s, 0]]),
                };
                w.open(
                    "wp:wrapPolygon",
                    &[("edited", if edited { "1" } else { "0" })],
                );
                // Closed: back to the start.
                for (i, [x, y]) in pts.iter().chain(pts.first()).enumerate() {
                    w.empty(
                        if i == 0 { "wp:start" } else { "wp:lineTo" },
                        &[("x", &x.to_string()), ("y", &y.to_string())],
                    );
                }
                w.close("wp:wrapPolygon");
                w.close(tag);
            }
            Wrap::TopAndBottom => w.empty("wp:wrapTopAndBottom", &[]),
            Wrap::BehindText | Wrap::InFrontOfText => w.empty("wp:wrapNone", &[]),
        }
        nv_props(w, "wp:docPr", docpr, name, alt, float, link.as_deref());
        if let Some(b) = &float.r#box {
            self.stash.push((docpr.to_string(), b.clone()));
        }
    }
}

/// Closes a drawing's `wp:inline` or `wp:anchor`, after its relative sizes (EasyWriter engine-fidelity-3), which come last.
pub(super) fn drawing_close(w: &mut W, float: &Float) {
    if float.wrap == Wrap::Inline {
        w.close("wp:inline");
        return;
    }
    let area = |a: Anchor| match a {
        Anchor::Page => "page",
        Anchor::LeftMargin => "leftMargin",
        Anchor::RightMargin => "rightMargin",
        Anchor::TopMargin => "topMargin",
        Anchor::BottomMargin => "bottomMargin",
        Anchor::InsideMargin => "insideMargin",
        Anchor::OutsideMargin => "outsideMargin",
        _ => "margin",
    };
    for (tag, pct, rel) in [
        ("wp14:sizeRelH", "wp14:pctWidth", float.rel_w),
        ("wp14:sizeRelV", "wp14:pctHeight", float.rel_h),
    ] {
        if let Some((a, f)) = rel {
            w.open(tag, &[("relativeFrom", area(a))]);
            w.leaf(pct, &[], &((f * 100_000.0).round() as i64).to_string());
            w.close(tag);
        }
    }
    w.close("wp:anchor");
}

/// A shape's `cNvPr`/`docPr` name: ink is "Ink <pen> <id>" (and "#<order>" when its drawing
/// order is known), which reading looks for.
pub(super) fn shape_name(ink: Option<InkMark>, id: &str) -> String {
    match ink {
        // The drawing order rides along for Ink Replay: `Ink Pen 3 #12`.
        Some(InkMark {
            tool,
            order: Some(n),
        }) => format!("Ink {} {id} #{n}", ink_name(tool)),
        Some(InkMark { tool, order: None }) => format!("Ink {} {id}", ink_name(tool)),
        None => format!("Shape {id}"),
    }
}

/// The ink mark of a shape drawn with a pen or read as ink.
pub(super) fn ink_of(shape: &Shape) -> Option<InkMark> {
    match &shape.geometry {
        Geometry::Lines(l) => l.ink,
        _ => None,
    }
}

/// A shape's look inside its `spPr`, after `a:xfrm`: its geometry at its own size `sw` × `sh` points, its topmost fill
/// through `fill` (none on ink or an open outline), its line and its effects. An object `opacity` below 1, times the
/// opacity of the layer each paint is on, multiplies the alpha of each paint written, `fill`'s included.
pub(crate) fn look(
    w: &mut W,
    shape: &Shape,
    opacity: f32,
    [sw, sh]: [f32; 2],
    fill: &mut dyn FnMut(&mut W, Option<&Fill>, f32),
    scheme: SchemeWrite,
) {
    geometry(w, shape, sw, sh);
    shape_fill(w, shape, opacity, fill);
    line(w, &shape.stroke, ink_of(shape).is_some(), opacity, scheme);
    effect_list(w, &shape.effects, scheme);
}

/// A shape's topmost fill through `fill`, none on ink or an open outline, its alpha multiplied by `opacity` and its layer's.
pub(crate) fn shape_fill(
    w: &mut W,
    shape: &Shape,
    opacity: f32,
    fill: &mut dyn FnMut(&mut W, Option<&Fill>, f32),
) {
    let ink = ink_of(shape).is_some();
    let open = shape.geometry.kind().is_open();
    let top = top_layer(&shape.fills).filter(|_| !ink && !open);
    fill(
        w,
        top.map(|l| &l.paint),
        opacity * top.map_or(1.0, |l| l.opacity),
    );
}

/// A shape's outline as `look` writes it (`a:ln`).
pub(crate) fn shape_line(w: &mut W, shape: &Shape, scheme: SchemeWrite) {
    line(w, &shape.stroke, ink_of(shape).is_some(), 1.0, scheme);
}

/// A shape's outline (`a:ln`): its topmost paint, or `a:noFill`, with its width, cap, dash, join and ends. Ink's ends
/// are round while it has a paint.
fn line(w: &mut W, stroke: &Stroke, ink: bool, opacity: f32, scheme: SchemeWrite) {
    let top = top_layer(&stroke.paints);
    let cap = if ink {
        top.map(|_| "rnd")
    } else {
        (!stroke.cap.is_flat()).then(|| stroke.cap.ooxml())
    };
    let width = emu((stroke.width as f32).clamp(0.0, 100.0));
    let mut ln: Vec<(&str, &str)> = Vec::new();
    if top.is_some() || stroke.width > 0.0 {
        ln.push(("w", &width));
    }
    ln.extend(cap.map(|cap| ("cap", cap)));
    w.open("a:ln", &ln);
    match top {
        Some(l) => paint(w, Some(&l.paint), opacity * l.opacity, scheme),
        None => w.empty("a:noFill", &[]),
    }
    line_dash(w, &stroke.dash);
    join(w, stroke);
    arrow_ends(w, stroke);
    w.close("a:ln");
}

/// A line's join (`a:round`, `a:bevel`, or `a:miter` with its limit in thousandths of a percent of the line's width,
/// ECMA-376 Part 1 §20.1.8.52).
fn join(w: &mut W, stroke: &Stroke) {
    match stroke.join {
        Join::Round => w.empty("a:round", &[]),
        Join::Bevel => w.empty("a:bevel", &[]),
        Join::Miter => {
            let lim = (f64::from(stroke.miter) * 100_000.0)
                .round()
                .clamp(0.0, f64::from(i32::MAX)) as i64;
            w.empty("a:miter", &[("lim", &n(lim))]);
        }
    }
}

/// A shape's geometry at its own size `sw` × `sh` points. By name where DrawingML has one for the figure: a preset with
/// no corners of its own, a polygon or star that is a preset's figure, a plain or evenly rounded rectangle, a whole
/// ellipse. Otherwise as custom geometry: chains of points as they are, a network as the file's own `a:custGeom` while
/// reading it gives the network back, and any other figure as its outline, corners rounded.
pub(crate) fn geometry(w: &mut W, shape: &Shape, sw: f32, sh: f32) {
    let corners = &shape.corners;
    let plain = *corners == Corners::default();
    let even = corners.each.is_none() && corners.smoothing == 0.0;
    let named = match &shape.geometry {
        Geometry::Preset(p) if plain && ew_shape::is_preset(p.name.as_str()) => Some(p.clone()),
        Geometry::Polygon { .. } | Geometry::Star { .. } if plain => {
            ew_shape::as_preset(&shape.geometry)
        }
        _ => None,
    };
    if let Some(p) = named {
        return prst_geom(w, p.name.as_str(), &p.adjust);
    }
    let source = match &shape.geometry {
        Geometry::Network(n) if plain => n
            .source
            .as_deref()
            .and_then(|s| crate::drawingml::source_back(s, n, [sw, sh])),
        _ => None,
    };
    if let Some(el) = source {
        return w.raw(&el.to_xml());
    }
    match &shape.geometry {
        Geometry::Rect if even && corners.radius <= 0.0 => prst_geom(w, "rect", &[]),
        Geometry::Rect if even => {
            let side = ew_geom::finite(sw).min(ew_geom::finite(sh)).max(0.0);
            let adj = if side > 0.0 {
                (f64::from(corners.radius) / f64::from(side) * 100_000.0).round() as i64
            } else {
                0
            };
            let adj = adj.clamp(0, i64::from(ew_doc::connector::MAX_CORNER));
            prst_geom(w, "roundRect", &[("adj".to_string(), adj)])
        }
        Geometry::Ellipse(s) if *s == Sweep::WHOLE => prst_geom(w, "ellipse", &[]),
        Geometry::Lines(l) if plain => path_geom(w, l.size, &l.paths, l.ink.is_some(), sw, sh),
        _ => outline_geom(w, &ew_shape::outline(shape, sw, sh), sw, sh),
    }
}

/// An outline as custom geometry in its own `sw` × `sh` points: one `a:path` per part holding its subpaths, its curves
/// as `a:cubicBezTo`, `fill="none"` on a part with no fill and `stroke="0"` on one with no outline. A part with no
/// segment is left out.
fn outline_geom(w: &mut W, outline: &Outline, sw: f32, sh: f32) {
    let size = [("w", emu(sw.max(0.0))), ("h", emu(sh.max(0.0)))];
    cust_geom_open(w);
    for part in outline.parts.iter().filter(|p| p.path.elements().len() > 1) {
        let mut attrs: Vec<(&str, &str)> = size.iter().map(|(k, v)| (*k, v.as_str())).collect();
        if part.fill == PartFill::None {
            attrs.push(("fill", "none"));
        }
        if !part.stroked {
            attrs.push(("stroke", "0"));
        }
        w.open("a:path", &attrs);
        let mut at = Point::ZERO;
        for el in part.path.elements() {
            match *el {
                PathEl::MoveTo(p) => path_points(w, "a:moveTo", &[p]),
                PathEl::LineTo(p) => path_points(w, "a:lnTo", &[p]),
                PathEl::QuadTo(q, p) => {
                    let c = QuadBez::new(at, q, p).raise();
                    path_points(w, "a:cubicBezTo", &[c.p1, c.p2, c.p3]);
                }
                PathEl::CurveTo(a, b, p) => path_points(w, "a:cubicBezTo", &[a, b, p]),
                PathEl::ClosePath => w.empty("a:close", &[]),
            }
            if let Some(end) = el.end_point() {
                at = end;
            }
        }
        w.close("a:path");
    }
    cust_geom_close(w);
}

/// A path command `tag` holding `pts` (points) in EMUs.
fn path_points(w: &mut W, tag: &str, pts: &[Point]) {
    w.open(tag, &[]);
    for p in pts {
        w.empty("a:pt", &[("x", &emu(p.x as f32)), ("y", &emu(p.y as f32))]);
    }
    w.close(tag);
}

/// Opens custom geometry (`a:custGeom`) up to its path list, with no guides, handles or sites and the whole shape as its
/// text rectangle.
fn cust_geom_open(w: &mut W) {
    w.open("a:custGeom", &[]);
    w.empty("a:avLst", &[]);
    w.empty("a:gdLst", &[]);
    w.empty("a:ahLst", &[]);
    w.empty("a:cxnLst", &[]);
    w.empty("a:rect", &[("l", "0"), ("t", "0"), ("r", "r"), ("b", "b")]);
    w.open("a:pathLst", &[]);
}

fn cust_geom_close(w: &mut W) {
    w.close("a:pathLst");
    w.close("a:custGeom");
}

/// A preset geometry (`a:prstGeom`) with its adjust values.
fn prst_geom(w: &mut W, name: &str, adjust: &[(String, i64)]) {
    w.open("a:prstGeom", &[("prst", name)]);
    if adjust.is_empty() {
        w.empty("a:avLst", &[]);
    } else {
        w.open("a:avLst", &[]);
        for (guide, v) in adjust {
            w.empty(
                "a:gd",
                &[("name", guide.as_str()), ("fmla", &format!("val {v}"))],
            );
        }
        w.close("a:avLst");
    }
    w.close("a:prstGeom");
}

/// A freeform's geometry as DrawingML custom geometry (`a:custGeom`): each path in EMUs of its
/// own coordinate space (the shape's size when it has none), from `a:moveTo` along `a:lnTo`.
pub fn cust_geom(w: &mut W, f: &ew_doc::freeform::Freeform, sw: f32, sh: f32) {
    path_geom(w, [f.w, f.h], &f.paths, f.is_ink(), sw, sh)
}

/// Chains of points as DrawingML custom geometry (`a:custGeom`): each path in EMUs of the space `size` (the shape's
/// `sw` × `sh` where it has none), from `a:moveTo` along `a:lnTo`. Ink and open paths are not filled.
fn path_geom(w: &mut W, size: [f32; 2], paths: &[FreePath], ink: bool, sw: f32, sh: f32) {
    let (pw, ph) = (
        if size[0] > 0.0 { size[0] } else { sw.max(0.0) },
        if size[1] > 0.0 { size[1] } else { sh.max(0.0) },
    );
    cust_geom_open(w);
    let pt = |w: &mut W, tag: &str, [x, y]: [f32; 2]| {
        w.open(tag, &[]);
        w.empty("a:pt", &[("x", &emu(x)), ("y", &emu(y))]);
        w.close(tag);
    };
    for p in paths.iter().take(ew_doc::freeform::MAX_PATHS) {
        let mut attrs = vec![("w", emu(pw)), ("h", emu(ph))];
        if !p.closed || ink {
            attrs.push(("fill", "none".to_string()));
        }
        let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        w.open("a:path", &attrs);
        for (i, xy) in p.pts.iter().take(ew_doc::freeform::MAX_POINTS).enumerate() {
            pt(w, if i == 0 { "a:moveTo" } else { "a:lnTo" }, *xy);
        }
        // A tap: a zero-length line, so it shows as a dot.
        if let (1, Some(xy)) = (p.pts.len(), p.pts.first()) {
            pt(w, "a:lnTo", *xy);
        }
        if p.closed {
            w.empty("a:close", &[]);
        }
        w.close("a:path");
    }
    cust_geom_close(w);
}

/// Explicit DrawingML outline dashes, before joins and arrowheads.
pub fn line_dash(w: &mut W, dash: &ew_doc::line_dash::LineDash) {
    use ew_doc::line_dash::{LineDash, MAX_DASH_STOPS};
    if dash.is_solid() {
        return;
    }
    if let Some(preset) = dash.ooxml() {
        w.empty("a:prstDash", &[("val", preset)]);
        return;
    }
    if let LineDash::Custom(stops) = dash {
        if stops.is_empty() {
            return;
        }
        w.open("a:custDash", &[]);
        for (d, sp) in stops.iter().take(MAX_DASH_STOPS) {
            w.empty("a:ds", &[("d", &d.to_string()), ("sp", &sp.to_string())]);
        }
        w.close("a:custDash");
    }
}

/// A shape's `a:effectLst` (ECMA-376 Part 1 §20.1.8.26), children in schema order.
/// A line's arrowheads (`a:headEnd`, `a:tailEnd`, ECMA-376 §20.1.8.38 / §20.1.8.57).
fn arrow_ends(w: &mut W, stroke: &Stroke) {
    if stroke.start == LineEnd::Arrow {
        w.empty("a:headEnd", &[("type", "triangle")]);
    }
    if stroke.end == LineEnd::Arrow {
        w.empty("a:tailEnd", &[("type", "triangle")]);
    }
}

/// A preset text warp (`a:prstTxWarp`, ECMA-376 §20.1.9.19) with its adjust values.
fn text_warp(w: &mut W, warp: &ew_doc::wordart::TextWarp) {
    w.open("a:prstTxWarp", &[("prst", &warp.preset)]);
    if warp.adj.is_empty() {
        w.empty("a:avLst", &[]);
    } else {
        w.open("a:avLst", &[]);
        for (name, v) in &warp.adj {
            w.empty("a:gd", &[("name", name), ("fmla", &format!("val {v}"))]);
        }
        w.close("a:avLst");
    }
    w.close("a:prstTxWarp");
}

/// Whether `effect_list` writes a list for `effects`.
pub(crate) fn has_effect_list(effects: &ShapeEffects) -> bool {
    let fx = effects.sanitized();
    fx.shadow.is_some()
        || fx.glow.is_some()
        || fx.soft_edge.is_some()
        || fx.inner_shadow.is_some()
        || fx.reflection.is_some()
}

/// `a:effectLst` of `effects`, or nothing for none ([`has_effect_list`]).
pub fn effect_list(w: &mut W, effects: &ShapeEffects, scheme: SchemeWrite) {
    if !has_effect_list(effects) {
        return;
    }
    let fx = effects.sanitized();
    let color = |w: &mut W, c: Color, transparency: f32| {
        let alpha = ((100.0 - transparency.clamp(0.0, 100.0)) * 1000.0).round() as i64;
        color(w, c, Some(alpha), scheme);
    };
    w.open("a:effectLst", &[]);
    if let Some(g) = fx.glow {
        w.open("a:glow", &[("rad", &emu(g.size))]);
        color(w, g.color, g.transparency);
        w.close("a:glow");
    }
    // EasyWriter engine-gaps-pictures: an inner shadow (after the glow, in the schema's order).
    if let Some(s) = fx.inner_shadow {
        let dir = n((s.angle * 60_000.0).round() as i64);
        w.open(
            "a:innerShdw",
            &[
                ("blurRad", &emu(s.blur)),
                ("dist", &emu(s.distance)),
                ("dir", &dir),
            ],
        );
        color(w, s.color, s.transparency);
        w.close("a:innerShdw");
    }
    if let Some(s) = fx.shadow {
        let dir = n((s.angle * 60_000.0).round() as i64);
        // Anchor scaling at the corner the shadow falls away from (no scaling is written, so
        // this only matters to editors that resize it).
        let (dx, dy) = s.offset();
        let algn = match (dy > 0.01, dy < -0.01, dx > 0.01, dx < -0.01) {
            (true, _, true, _) => "tl",
            (true, _, _, true) => "tr",
            (true, _, _, _) => "t",
            (_, true, true, _) => "bl",
            (_, true, _, true) => "br",
            (_, true, _, _) => "b",
            (_, _, true, _) => "l",
            (_, _, _, true) => "r",
            _ => "ctr",
        };
        w.open(
            "a:outerShdw",
            &[
                ("blurRad", &emu(s.blur)),
                ("dist", &emu(s.distance)),
                ("dir", &dir),
                ("algn", algn),
                ("rotWithShape", if s.rot_with_shape { "1" } else { "0" }),
            ],
        );
        color(w, s.color, s.transparency);
        w.close("a:outerShdw");
    }
    // EasyWriter engine-gaps-pictures: a reflection under the object, as Word writes its presets (straight down, mirrored).
    if let Some(r) = fx.reflection {
        let pct = |v: f32| n((v.clamp(0.0, 100.0) * 1000.0).round() as i64);
        w.empty(
            "a:reflection",
            &[
                ("blurRad", &emu(r.blur)),
                ("stA", &pct(100.0 - r.transparency)),
                ("endA", "300"),
                ("endPos", &pct(r.size)),
                ("dist", &emu(r.distance)),
                ("dir", "5400000"),
                ("sy", "-100000"),
                ("algn", "bl"),
                ("rotWithShape", "0"),
            ],
        );
    }
    if let Some(r) = fx.soft_edge {
        w.empty("a:softEdge", &[("rad", &emu(r))]);
    }
    w.close("a:effectLst");
}

fn xfrm(w: &mut W, (x, y): (f32, f32), cw: f32, ch: f32, spin: ew_geom::Spin) {
    w.open(
        "a:xfrm",
        &spin_attrs(spin)
            .iter()
            .map(|(k, v)| (*k, v.as_str()))
            .collect::<Vec<_>>(),
    );
    w.empty("a:off", &[("x", &emu(x)), ("y", &emu(y))]);
    w.empty(
        "a:ext",
        &[("cx", &emu(cw.max(0.0))), ("cy", &emu(ch.max(0.0)))],
    );
    w.close("a:xfrm");
}

/// An `a:xfrm` holding only a rotation and flips.
pub(super) fn xfrm_spin_only(w: &mut W, spin: ew_geom::Spin) {
    w.empty(
        "a:xfrm",
        &spin_attrs(spin)
            .iter()
            .map(|(k, v)| (*k, v.as_str()))
            .collect::<Vec<_>>(),
    );
}

/// The `a:xfrm` attributes of a rotation and flips (ECMA-376 §20.1.7.6: `rot` in 60000ths of a
/// degree, clockwise), none for an unturned object.
pub(in super::super) fn spin_attrs(spin: ew_geom::Spin) -> Vec<(&'static str, String)> {
    let mut a = Vec::new();
    let rot = (ew_geom::normalize_degrees(spin.deg) as f64 * 60_000.0).round() as i64 % 21_600_000;
    if rot != 0 {
        a.push(("rot", rot.to_string()));
    }
    if spin.flip_h {
        a.push(("flipH", "1".to_string()));
    }
    if spin.flip_v {
        a.push(("flipV", "1".to_string()));
    }
    a
}

/// A drawing's `wp:docPr` (or a group member's `pic:cNvPr`/`wps:cNvPr`, ECMA-376
/// `CT_NonVisualDrawingProps`) with its alt text `descr`, its title, its link (`a:hlinkClick`
/// naming relationship `link`), and the decorative mark as the `adec:decorative` extension
/// ([MS-ODRAWXML]). A description that is only the title (read from a file with no description)
/// is not written twice.
pub(in super::super) fn nv_props(
    w: &mut W,
    tag: &str,
    id: &str,
    name: &str,
    descr: &str,
    float: &Float,
    link: Option<&str>,
) {
    let alt = &float.alt;
    let mut attrs = vec![("id", id), ("name", name)];
    if descr != alt.title || descr.is_empty() {
        attrs.push(("descr", descr));
    }
    if !alt.title.is_empty() {
        attrs.push(("title", alt.title.as_str()));
    }
    if float.hidden {
        attrs.push(("hidden", "1"));
    }
    if link.is_none() && !alt.decorative {
        w.empty(tag, &attrs);
        return;
    }
    w.open(tag, &attrs);
    // The schema's order: `hlinkClick`, `hlinkHover`, `extLst`.
    if let Some(id) = link {
        w.empty("a:hlinkClick", &[("r:id", id)]);
    }
    if alt.decorative {
        w.open("a:extLst", &[]);
        w.open("a:ext", &[("uri", crate::xml::DECORATIVE_EXT)]);
        w.empty(
            "adec:decorative",
            &[("xmlns:adec", crate::xml::DECORATIVE_NS), ("val", "1")],
        );
        w.close("a:ext");
        w.close("a:extLst");
    }
    w.close(tag);
}

impl Writer<'_> {
    /// EasyWriter engine-gaps-shapes: [`write_fill`] with a picture or texture fill's picture added to the part's
    /// relationships (`a:blipFill`), laid in a frame of size `frame` (points), with the local DPI mark `dpi` in the
    /// picture's blip; a picture the document lacks writes no fill. `opacity` multiplies the paint's alpha.
    pub(super) fn shape_fill(
        &mut self,
        w: &mut W,
        f: Option<&Fill>,
        opacity: f32,
        rels: &mut PartRels,
        frame: [f32; 2],
        dpi: Option<&crate::xml::El>,
    ) {
        let scheme = SchemeWrite::Value(self.doc.settings.theme_scope());
        let Some(Fill::Picture(p)) = f.and_then(Fill::sanitized) else {
            return paint(w, f, opacity, scheme);
        };
        let Some(file) = self
            .media_files
            .get(&p.media)
            .filter(|_| self.doc.media.contains_key(&p.media))
        else {
            return write_fill(w, None, scheme);
        };
        let rid = rels.add(rt::IMAGE, &format!("media/{file}"), false);
        self.used_media.insert(p.media.clone());
        blip_fill(w, &rid, &p, opacity, frame, dpi);
    }

    /// Keeps `shape`, at `opacity`, in the stash under drawing id `id`, each picture it names by the part it is written
    /// to (`word/media/…`, written as a part whether its drawing names it or not).
    fn stash_shape(&mut self, id: &str, shape: &Shape, opacity: f32) {
        let mut kept = shape.clone();
        kept.media_mut(&mut |key| {
            if let Some(file) = self
                .media_files
                .get(key.as_str())
                .filter(|_| self.doc.media.contains_key(key.as_str()))
            {
                self.used_media.insert(key.clone());
                *key = format!("{}{file}", crate::stash::MEDIA);
            }
        });
        self.stash_shapes.push((id.to_string(), kept, opacity));
    }
}

/// A picture or texture fill (`a:blipFill`) of the picture relationship `rid`, its alpha multiplied by `opacity`, laid in
/// a frame of size `frame` (points): the part of the picture kept (`a:srcRect`) and where it sits in the frame
/// (`a:fillRect`), or a tile at its scale; `dpi`, the local DPI mark the file gave the fill's blip, goes last in that
/// blip.
pub(crate) fn blip_fill(
    w: &mut W,
    rid: &str,
    p: &PictureFill,
    opacity: f32,
    frame: [f32; 2],
    dpi: Option<&crate::xml::El>,
) {
    let attrs: &[(&str, &str)] = if p.rot_with_shape {
        &[("dpi", "0"), ("rotWithShape", "1")]
    } else {
        &[("dpi", "0")]
    };
    w.open("a:blipFill", attrs);
    let transparency = faded(p.transparency, opacity);
    if transparency > 0.0 || dpi.is_some() {
        w.open("a:blip", &[("r:embed", rid)]);
        if transparency > 0.0 {
            w.empty(
                "a:alphaModFix",
                &[("amt", &n(((100.0 - transparency) * 1000.0).round() as i64))],
            );
        }
        if let Some(d) = dpi {
            w.open("a:extLst", &[]);
            w.raw(&d.to_xml());
            w.close("a:extLst");
        }
        w.close("a:blip");
    } else {
        w.empty("a:blip", &[("r:embed", rid)]);
    }
    let (src, fill) = p.blip_rects(frame);
    inset_rect(w, "a:srcRect", src);
    if p.tile {
        let scale = n((p.scale * 100_000.0).round() as i64);
        w.empty(
            "a:tile",
            &[
                ("tx", "0"),
                ("ty", "0"),
                ("sx", &scale),
                ("sy", &scale),
                ("flip", "none"),
                ("algn", "tl"),
            ],
        );
    } else {
        w.open("a:stretch", &[]);
        inset_rect(w, "a:fillRect", fill);
        w.close("a:stretch");
    }
    w.close("a:blipFill");
}

/// An `a:srcRect` or `a:fillRect` element `tag` of insets `r` (left, top, right, bottom, percent), each in thousandths of
/// a percent (ECMA-376 Part 1, `ST_Percentage`) and left out where it rounds to 0.
pub fn inset_rect(w: &mut W, tag: &str, r: [f32; 4]) {
    let attrs: Vec<(&str, String)> = ["l", "t", "r", "b"]
        .into_iter()
        .zip(r)
        .map(|(k, v)| (k, (v * 1000.0).round() as i64))
        .filter(|(_, v)| *v != 0)
        .map(|(k, v)| (k, n(v)))
        .collect();
    let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    w.empty(tag, &attrs);
}

/// A transparency in percent with an object `opacity` (0 to 1) laid over it.
fn faded(transparency: f32, opacity: f32) -> f32 {
    if opacity >= 1.0 {
        return transparency;
    }
    100.0 - (100.0 - transparency) * opacity.max(0.0)
}

/// A shape's fill: `a:solidFill` (with `a:alpha` when transparent), `a:gradFill` with everything
/// read from the file, `a:pattFill`, or `a:noFill` (also for a picture fill, which needs the part's relationships:
/// [`Writer::shape_fill`]).
pub fn write_fill(w: &mut W, f: Option<&Fill>, scheme: SchemeWrite) {
    paint(w, f, 1.0, scheme);
}

/// [`write_fill`] with each colour's alpha multiplied by `opacity`.
pub fn paint(w: &mut W, f: Option<&Fill>, opacity: f32, scheme: SchemeWrite) {
    let thousandths = |v: f32| (v * 1000.0).round() as i64;
    let pct = |v: f32| n(thousandths(v));
    let color = |w: &mut W, c: Color, transparency: f32| {
        let transparency = faded(transparency, opacity);
        let alpha = (transparency > 0.0).then(|| thousandths(100.0 - transparency));
        color(w, c, alpha, scheme);
    };
    let rect = |r: [f32; 4]| {
        [
            ("l", pct(r[0])),
            ("t", pct(r[1])),
            ("r", pct(r[2])),
            ("b", pct(r[3])),
        ]
    };
    match f.and_then(Fill::sanitized) {
        None | Some(Fill::Picture(_)) => w.empty("a:noFill", &[]),
        Some(Fill::Pattern(p)) => {
            w.open("a:pattFill", &[("prst", p.preset.as_str())]);
            for (tag, c) in [("a:fgClr", p.fg), ("a:bgClr", p.bg)] {
                w.open(tag, &[]);
                color(w, c, 0.0);
                w.close(tag);
            }
            w.close("a:pattFill");
        }
        Some(Fill::Solid {
            color: c,
            transparency,
        }) => {
            w.open("a:solidFill", &[]);
            color(w, c, transparency);
            w.close("a:solidFill");
        }
        Some(Fill::Gradient(g)) => {
            // `rotWithShape` and `scaled` are written only when set: an absent one reads back off.
            let mut attrs = if g.rot_with_shape {
                vec![("rotWithShape", "1")]
            } else {
                vec![]
            };
            match g.flip {
                GradientFlip::None => {}
                GradientFlip::X => attrs.insert(0, ("flip", "x")),
                GradientFlip::Y => attrs.insert(0, ("flip", "y")),
                GradientFlip::Xy => attrs.insert(0, ("flip", "xy")),
            }
            w.open("a:gradFill", &attrs);
            w.open("a:gsLst", &[]);
            for s in &g.stops {
                w.open("a:gs", &[("pos", &pct(s.pos))]);
                color(w, s.color, s.transparency);
                w.close("a:gs");
            }
            w.close("a:gsLst");
            let linear = |w: &mut W, angle: f32, scaled: bool| {
                let ang = n((angle * 60_000.0).round() as i64);
                let attrs: &[(&str, &str)] = if scaled {
                    &[("ang", &ang), ("scaled", "1")]
                } else {
                    &[("ang", &ang)]
                };
                w.empty("a:lin", attrs)
            };
            let path = |w: &mut W, shape: PathShape, focus: [f32; 4]| {
                let path = match shape {
                    PathShape::Circle => "circle",
                    PathShape::Rect => "rect",
                    PathShape::Shape => "shape",
                };
                w.open("a:path", &[("path", path)]);
                let r = rect(focus);
                w.empty(
                    "a:fillToRect",
                    &r.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>(),
                );
                w.close("a:path");
            };
            // DrawingML has only `a:lin` and `a:path` (ECMA-376 Part 1, `a:gradFill`): an angular or a diamond gradient
            // is written as the nearer of the two.
            match g.kind {
                GradientKind::Linear { angle, scaled } => linear(w, angle, scaled),
                GradientKind::Angular { angle, .. } => linear(w, angle, false),
                GradientKind::Path { shape, focus } => path(w, shape, focus),
                GradientKind::Diamond { focus } => path(w, PathShape::Rect, focus),
            }
            if let Some(t) = g.tile {
                let r = rect(t);
                w.empty(
                    "a:tileRect",
                    &r.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>(),
                );
            }
            w.close("a:gradFill");
        }
    }
}
