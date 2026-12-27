use super::{
    AltText, Anchor, Arc, Blocks, CHARTEX_URI, ConnEnd, ContentTypes, El, Embedded, Float,
    FloatAlign, Glow, Graphic, GraphicItem, GraphicKind, INK_REL, INK_URI, InlineObject,
    MAX_STORY_DEPTH, Node, PartKind, Picture, Reader, Rels, Rgb, Shadow, ShapeEffects, ShapeKind,
    StoryCtx, TextWarp, Wrap, WrapText, cap_alt, children_of_choice, int, measure, on_off_attr,
    own_fill, percent, preset_kind, rt, shape_paint, u32_of,
};

use ew_doc::connector::ShapeExtra;
use ew_doc::fill::{Fill, Fit, PictureFill};
use ew_doc::freeform::Freeform;
use ew_doc::props::Color;
use ew_doc::shape::{Geometry, InkMark, LegacyExtra, Shape};

use crate::drawingml::overridden_colors;
use crate::read::chart::chart_items;
use crate::read::drawing_color::{SchemeRead, color_alpha};
use crate::read::shape_style::ThemeFills;

impl Reader<'_> {
    // ---- drawings ----

    /// Read a `w:drawing` frame and dispatch its payload to the picture, shape or graphic reader.
    /// Frame dimensions are converted from EMUs to bounded point values; placement, alternative
    /// text and drawing ids are carried into the object. Returns `None` when the frame or payload
    /// cannot be read. Ink written by EasyWriter keeps its tool's caps rather than an outline cap.
    pub(super) fn read_drawing(
        &mut self,
        sc: &mut StoryCtx,
        d: &El,
        rels: &Rels,
    ) -> Option<InlineObject> {
        let (c, anchored) = match d.child("wp:inline") {
            Some(c) => (c, false),
            None => (d.child("wp:anchor")?, true),
        };
        let ext = c.child("wp:extent");
        let dim = |n: &str| {
            ext.and_then(|e| e.attr(n))
                .and_then(|v| measure(v, 12_700.0))
                .unwrap_or(0.0)
                .clamp(0.0, crate::units::MAX_LEN_PT)
        };
        let (w, h) = (dim("cx"), dim("cy"));
        let (alt, meta) = nv_alt(c.child("wp:docPr"));
        let mut float = if anchored {
            anchor_float(c)
        } else {
            Float::default()
        };
        float.alt = meta;
        float.hyperlink = docpr_link(c.child("wp:docPr"), rels);
        float.hidden = c
            .child("wp:docPr")
            .is_some_and(|p| on_off_attr(p, "hidden"));
        if let Some(e) = c.child("wp:effectExtent") {
            for (slot, n) in float.effect.iter_mut().zip(["l", "t", "r", "b"]) {
                // Negative for a rotated object narrower than its frame; settled below.
                *slot = e
                    .attr(n)
                    .and_then(|v| measure(v, 12_700.0))
                    .unwrap_or(0.0)
                    .clamp(-1584.0, 1584.0);
            }
        }
        let gd = c
            .child("a:graphic")
            .and_then(|g| g.child("a:graphicData"))?;
        // Checked by URI before the blip search: a diagram's data can hold a blip further down.
        let uri = gd.attr("uri").unwrap_or("");
        if uri == INK_URI {
            let content = gd.child("w14:contentPart")?;
            let part = crate::read::part_of(rels, content.attr("r:id")?, INK_REL)?;
            let pkg = self.pkg;
            if self
                .content_types
                .get_or_insert_with(|| ContentTypes::read(pkg))
                .of(&part)
                != Some("application/inkml+xml")
            {
                return None;
            }
            let source = self.keep_embedded(c.child("a:graphic")?, rels, &[])?;
            float.set_spin(xfrm_spin(content.child("w14:xfrm")));
            let (px, py) = float.spin_pad(w, h);
            for (e, p) in float.effect.iter_mut().zip([px, py, px, py]) {
                if *e != 0.0 {
                    *e = (*e - p).clamp(0.0, 1584.0);
                }
            }
            // The renderer's existing missing-picture box marks ink without a usable preview.
            // InkML stays opaque: no approximation of its strokes or conversion to freeforms.
            let items = vec![GraphicItem::Image {
                rect: [0.0, 0.0, w, h],
                media: String::new(),
                crop: [0.0; 4],
                recolor: None,
            }];
            let graphic = Arc::new(Graphic {
                kind: GraphicKind::Ink,
                items,
                w,
                h,
                source: Some(source),
                ..Default::default()
            });
            return Some(InlineObject::Graphic {
                w,
                h,
                alt,
                float,
                graphic,
            });
        }
        let graphic_kind = if uri.ends_with("/chart") {
            Some(GraphicKind::Chart)
        } else if uri.ends_with("/diagram") {
            Some(GraphicKind::Diagram)
        } else {
            None
        };
        if let Some(kind) = graphic_kind {
            // Kept so saving writes the chart or diagram back: the frame around it is written
            // from the object's (possibly moved or resized) size and position.
            let extra: Vec<String> = match kind {
                GraphicKind::Chart | GraphicKind::Ink => Vec::new(),
                GraphicKind::Diagram => self.diagram_drawing_rel(gd, rels).into_iter().collect(),
            };
            let source = c
                .child("a:graphic")
                .and_then(|g| self.keep_embedded(g, rels, &extra));
            let graphic = self.graphic(kind, gd, rels, w, h, source);
            float.effect = float.effect.map(|e| e.max(0.0));
            return Some(InlineObject::Graphic {
                w,
                h,
                alt,
                float,
                graphic,
            });
        }
        // A textbox may contain a picture; its descendant blip is not the outer payload. EasyWriter engine-gaps-shapes: a
        // shape with a picture or texture fill is a shape (Fill::Picture), not its picture.
        let direct_shape = gd.child("wps:wsp");
        let mut obj = if let Some(c) = gd.child("wpc:wpc") {
            self.read_canvas(sc, c, rels, w, h, float)
        } else if let Some(g) = gd.child("wpg:wgp") {
            self.read_group(sc, g, rels, w, h, float)?
        } else if direct_shape.is_none() && gd.find("a:blip").is_some() {
            self.read_pic(gd, rels, w, h, alt.clone(), float)?
        } else {
            let wsp = direct_shape.or_else(|| gd.find("wps:wsp"))?;
            let ink = c
                .child("wp:docPr")
                .and_then(|p| p.attr("name"))
                .and_then(crate::read::freeform::ink_mark);
            self.read_wsp(sc, wsp, rels, w, h, float, ink)
        };
        if !alt.is_empty() {
            obj.set_alt_text(&alt);
        }
        self.set_shape_id(&mut obj, c.child("wp:docPr").and_then(|p| p.attr("id")));
        // EasyWriter: the drawing EasyWriter drew for one of its own objects carries the object again (`stash.rs`).
        if let Some(b) = c
            .child("wp:docPr")
            .and_then(|p| p.attr("id"))
            .and_then(u32_of)
            .and_then(|id| self.stash.boxes.get(&id))
            && let Some(f) = obj.float_mut()
        {
            f.r#box = Some(b.clone());
        }
        // Word's effect extent also covers a rotated object's overhang; the model keeps that
        // apart (it follows from the angle), so take it back out.
        if let Some(f) = obj.float_mut() {
            let (px, py) = f.spin_pad(w, h);
            for (e, p) in f.effect.iter_mut().zip([px, py, px, py]) {
                // Zero adds no effects room when rotation contracts this axis.
                if *e != 0.0 {
                    *e = (*e - p).clamp(0.0, 1584.0);
                }
            }
        }
        Some(obj)
    }

    /// Keep the selected native-ink branch and its picture fallback as one object. Reading only
    /// the fallback flattens the ink; reading only the choice loses its preview on the next save.
    pub(super) fn read_ink_alternate(
        &mut self,
        sc: &mut StoryCtx,
        ac: &El,
        rels: &Rels,
    ) -> Option<InlineObject> {
        let choice = children_of_choice(ac).filter(|e| e.name == "mc:Choice")?;
        let drawing = choice.child("w:drawing")?;
        if drawing.find("a:graphicData")?.attr("uri") != Some(INK_URI) {
            return None;
        }
        let fallback = ac.child("mc:Fallback");
        let preview = fallback
            .and_then(|f| f.child("w:pict"))
            .and_then(|p| self.read_vml(sc, p, rels));
        let Some(mut object) = self.read_drawing(sc, drawing, rels) else {
            return preview;
        };
        if let InlineObject::Graphic { w, h, graphic, .. } = &mut object {
            let graphic = Arc::make_mut(graphic);
            if let Some(InlineObject::Image { media, .. }) = preview {
                graphic.items = vec![GraphicItem::Image {
                    rect: [0.0, 0.0, *w, *h],
                    media: media.into(),
                    crop: [0.0; 4],
                    recolor: None,
                }];
            }
            if let Some(fallback) = fallback {
                let kept = El {
                    name: "mc:AlternateContent".into(),
                    attrs: Vec::new(),
                    kids: vec![Node::El(choice.clone()), Node::El(fallback.clone())],
                };
                if let Some(source) = self.keep_embedded(&kept, rels, &[]) {
                    graphic.source = Some(source);
                }
                // A malformed or over-budget fallback must not discard a valid native part.
            }
        }
        Some(object)
    }

    /// An Office 2016 chart (`cx:chart`: waterfall, sunburst, box & whisker…) drawn from its
    /// fallback picture, keeping both branches so saving writes the chart back rather than only
    /// the picture. `None` (read the fallback alone) when it can't be kept whole.
    pub(super) fn read_chartex_alternate(
        &mut self,
        sc: &mut StoryCtx,
        ac: &El,
        rels: &Rels,
    ) -> Option<InlineObject> {
        let choice = ac.children("mc:Choice").find(|c| {
            c.child("w:drawing")
                .and_then(|d| d.find("a:graphicData"))
                .and_then(|g| g.attr("uri"))
                == Some(CHARTEX_URI)
        })?;
        // A requirement in a namespace we can't name couldn't be written back.
        let requires = choice.attr("Requires").unwrap_or("");
        if requires.split_whitespace().next().is_none()
            || requires.split_whitespace().any(|p| p == "?")
        {
            return None;
        }
        let fallback = ac.child("mc:Fallback")?;
        let kept = El {
            name: "mc:AlternateContent".into(),
            attrs: Vec::new(),
            kids: vec![Node::El(choice.clone()), Node::El(fallback.clone())],
        };
        let source = self.keep_embedded(&kept, rels, &[])?;
        let Some(InlineObject::Image {
            media,
            w,
            h,
            alt,
            float,
            ..
        }) = self.read_drawing(sc, fallback.child("w:drawing")?, rels)
        else {
            return None;
        };
        let items = vec![GraphicItem::Image {
            rect: [0.0, 0.0, w, h],
            media: media.into(),
            crop: [0.0; 4],
            recolor: None,
        }];
        let graphic = Arc::new(Graphic {
            kind: GraphicKind::Chart,
            items,
            w,
            h,
            source: Some(source),
            ..Default::default()
        });
        Some(InlineObject::Graphic {
            w,
            h,
            alt,
            float: float.place,
            graphic,
        })
    }

    /// A group or canvas member that is native ink (`content`, a `w14:contentPart`, inside
    /// `alternate` when it has a picture fallback): what to write back (the whole alternate when
    /// it can be kept, else the ink alone) and its fallback picture (a `Document::media` key).
    /// `None` when the ink's part is missing or isn't InkML.
    fn ink_member(
        &mut self,
        content: &El,
        alternate: Option<&El>,
        rels: &Rels,
    ) -> Option<(Arc<Embedded>, Option<String>)> {
        let InlineObject::Graphic { graphic, .. } = self.read_ink_content_part(content, rels)?
        else {
            return None;
        };
        let mut source = graphic.source.clone()?;
        let mut preview = None;
        let choice = alternate
            .and_then(children_of_choice)
            .filter(|c| c.name == "mc:Choice");
        if let (Some(choice), Some(fallback)) =
            (choice, alternate.and_then(|a| a.child("mc:Fallback")))
        {
            let kept = El {
                name: "mc:AlternateContent".into(),
                attrs: Vec::new(),
                kids: vec![Node::El(choice.clone()), Node::El(fallback.clone())],
            };
            // A malformed or over-budget fallback must not discard a valid native part.
            if let Some(whole) = self.keep_embedded(&kept, rels, &[]) {
                source = whole;
                preview = match fallback
                    .child("pic:pic")
                    .and_then(|p| self.read_pic(p, rels, 0.0, 0.0, String::new(), Float::default()))
                {
                    Some(InlineObject::Image { media, .. }) => Some(media.into()),
                    _ => None,
                };
            }
        }
        Some((source, preview))
    }

    pub(super) fn read_ink_content_part(
        &mut self,
        content: &El,
        rels: &Rels,
    ) -> Option<InlineObject> {
        let part = crate::read::part_of(rels, content.attr("r:id")?, INK_REL)?;
        let pkg = self.pkg;
        if self
            .content_types
            .get_or_insert_with(|| ContentTypes::read(pkg))
            .of(&part)
            != Some("application/inkml+xml")
        {
            return None;
        }
        let source = self.keep_embedded(content, rels, &[])?;
        let graphic = Arc::new(Graphic {
            kind: GraphicKind::Ink,
            source: Some(source),
            ..Default::default()
        });
        Some(InlineObject::Graphic {
            w: 0.0,
            h: 0.0,
            alt: String::new(),
            float: Float::default(),
            graphic,
        })
    }

    /// The chart or SmartArt diagram in an `a:graphicData`, as items in points from its top-left
    /// corner. Charts are drawn from their cached data, SmartArt diagrams from the drawing Word
    /// stores beside them. Built once per part and size; once the file's graphic budget is spent,
    /// later ones are empty.
    fn graphic(
        &mut self,
        kind: GraphicKind,
        gd: &El,
        rels: &Rels,
        w: f32,
        h: f32,
        source: Option<Arc<Embedded>>,
    ) -> Arc<Graphic> {
        let part = match kind {
            GraphicKind::Chart => gd
                .child("c:chart")
                .and_then(|c| c.attr("r:id"))
                .and_then(|id| crate::read::part_of(rels, id, rt::CHART)),
            GraphicKind::Diagram => self.diagram_part(gd, rels),
            GraphicKind::Ink => None,
        };
        let Some(path) = part else {
            return Arc::new(Graphic {
                kind,
                items: Vec::new(),
                w,
                h,
                source,
                chart: None,
                smart_art: None,
            });
        };
        let key = (kind, path, w.to_bits(), h.to_bits());
        if let Some(g) = self.graphics.get(&key) {
            return g.clone();
        }
        let items = if self.graphic_budget == 0 {
            Vec::new()
        } else {
            self.graphic_items(kind, &key.1, w, h)
        };
        self.graphic_budget = self.graphic_budget.saturating_sub(graphic_work(&items));
        // A SmartArt that is exactly what EasyWriter writes for its model can be edited (and is
        // written from the model); any other graphic, every chart included, stays as it was read.
        let smart_art = match kind {
            GraphicKind::Diagram if !items.is_empty() => {
                self.smart_art_spec(gd, rels).map(Arc::new)
            }
            _ => None,
        };
        let source = if smart_art.is_some() { None } else { source };
        let g = Arc::new(Graphic {
            kind,
            items,
            w,
            h,
            source,
            chart: None,
            smart_art,
        });
        self.graphics.insert(key, g.clone());
        g
    }

    /// The items of the chart part or diagram drawing part at `path`.
    fn graphic_items(&mut self, kind: GraphicKind, path: &str, w: f32, h: f32) -> Vec<GraphicItem> {
        match kind {
            GraphicKind::Chart => {
                let Some(space) = self.graphic_part(path) else {
                    return Vec::new();
                };
                let rels = self.pkg.rels(path);
                let own = rels
                    .by_type(rt::THEME_OVERRIDE)
                    .and_then(|r| self.graphic_part(&r.target));
                let theme = &self.doc.settings.theme_colors;
                let own = own.map(|root| overridden_colors(&root, theme));
                chart_items(&space, own.as_ref().unwrap_or(theme), w, h)
            }
            GraphicKind::Diagram => self.diagram_drawing(path, w, h),
            GraphicKind::Ink => Vec::new(),
        }
    }

    /// A picture: the first `a:blip` in `pic` and its crop.
    fn read_pic(
        &mut self,
        pic: &El,
        rels: &Rels,
        w: f32,
        h: f32,
        alt: String,
        mut float: Float,
    ) -> Option<InlineObject> {
        let mut p = Picture {
            w,
            h,
            alt,
            ..Default::default()
        };
        let blip = pic.find("a:blip")?;
        float.set_spin(xfrm_spin(pic.find("pic:spPr")));
        // EasyWriter engine-fidelity-4: a picture linked to a file (`r:link`) keeps the link, and its stored data when the
        // file kept one (`r:embed`); linked only, it has none.
        float.link = blip.attr("r:link").and_then(|id| Self::link_for(rels, id));
        let media = blip.attr("r:embed").and_then(|id| self.media_for(rels, id));
        // EasyWriter engine-pictures-2: an SVG picture is the SVG, its own blip the PNG copy kept for writing back (none when
        // the copy could not be drawn); its colour and corrections are settings, and Word 2010's keep the picture they were
        // drawn from.
        let media = match (
            super::picture_look::svg_rid(blip).and_then(|id| self.media_for(rels, id)),
            media,
        ) {
            (Some(svg), copy) => {
                p.fallback = copy;
                svg
            }
            (None, Some(m)) => m,
            (None, None) if float.link.is_some() => String::new(),
            (None, None) => return None,
        };
        p.adjust =
            super::picture_look::adjust(blip, SchemeRead::Value(&self.doc.settings.theme_colors));
        if p.adjust.in_pixels() {
            p.layer = super::picture_look::layer_rid(blip)
                .and_then(|id| self.media_for(rels, id))
                .filter(|l| *l != media);
            // EasyWriter engine-pictures-3: the picture Word showed over an HD Photo original, when EasyWriter wrote a later
            // change on it.
            let shown = self.doc.media.get(&media).map_or(&[][..], |b| b.as_slice());
            if p.layer.is_some()
                && let Some((id, adjust)) = super::picture_look::word_copy(blip, shown)
                && let Some(copy) = self.media_for(rels, id)
            {
                p.word_copy = Some(ew_doc::adjust::WordCopy {
                    media: copy,
                    adjust,
                });
            }
        }
        let mut crop = [0.0f32; 4];
        if let Some(sr) = pic.find("a:srcRect") {
            for (i, n) in ["l", "t", "r", "b"].iter().enumerate() {
                if let Some(v) = sr.attr(n).and_then(percent)
                    && let Some(slot) = crop.get_mut(i)
                {
                    // EasyWriter: a negative crop (blank space beside the picture) is kept, down to -1000 %.
                    *slot = (v.clamp(-1_000_000, 100_000) as f32 / 100_000.0).clamp(-10.0, 1.0);
                }
            }
        }
        // EasyWriter: Crop to Shape, a preset other than a rectangle (as a shape's preset, from its definition).
        float.crop_shape = pic
            .find("pic:spPr")
            .and_then(|s| s.child("a:prstGeom"))
            .and_then(|g| {
                let preset = g.attr("prst").filter(|p| *p != "rect")?;
                let adj = crate::read::preset_geom::adjusts(g);
                let outline = crate::read::preset_geom::preset_freeform(preset, &adj, w, h)?;
                Some(std::sync::Arc::new(ew_doc::para::CropShape {
                    preset: preset.to_string(),
                    adj,
                    outline,
                }))
            });
        // EasyWriter engine-gaps-pictures: its outline and effects.
        if let Some(sp) = pic.find("pic:spPr") {
            float.outline = super::picture_look::outline(sp, &self.doc.settings.theme_colors);
            float.fx = super::picture_look::effects(
                sp,
                SchemeRead::Value(&self.doc.settings.theme_colors),
            );
            float.kept_look = super::picture_look::kept_look(sp, Some(blip), None, &float.fx);
        }
        Some(
            Picture {
                media,
                float,
                crop,
                ..p
            }
            .build(),
        )
    }

    /// A `wpg:wgp` group (`w` × `h`): its pictures, shapes and text boxes, nested groups
    /// flattened into it. `None` when it has no member we can show.
    fn read_group(
        &mut self,
        sc: &mut StoryCtx,
        g: &El,
        rels: &Rels,
        w: f32,
        h: f32,
        mut float: Float,
    ) -> Option<InlineObject> {
        let x = group_xfrm(g.child("wpg:grpSpPr"));
        float.set_spin(xfrm_spin(g.child("wpg:grpSpPr")));
        // The members' space; without `a:chExt` it is the group's own size.
        let (ch_w, ch_h) = match x.ch_ext {
            Some((cw, ch)) if cw > 0.0 && ch > 0.0 => (cw, ch),
            _ => (w.max(1.0), h.max(1.0)),
        };
        let (cx, cy) = x.ch_off.unwrap_or((0.0, 0.0));
        let mut children = Vec::new();
        let outer = self.group_fill.take();
        self.group_fill = own_fill(
            g.child("wpg:grpSpPr"),
            SchemeRead::Value(&self.doc.settings.theme_colors),
            None,
        )
        .flatten();
        self.group_members(sc, g, rels, (-cx, -cy, 1.0, 1.0), 0, &mut children);
        self.group_fill = outer;
        if children.is_empty() {
            return None;
        }
        Some(InlineObject::Group {
            w,
            h,
            float,
            ch_w,
            ch_h,
            children,
            canvas: None,
        })
    }

    /// A `wpc:wpc` Drawing Canvas (`w` × `h`, ECMA-376 Part 1 §20.4 and the Word 2010 canvas
    /// schema): its `wpc:bg` fill, `wpc:whole` outline and members, which sit in the canvas's
    /// own space (offsets from its top-left corner, unscaled). An empty canvas is kept.
    /// The canvas schema has no `a:xfrm` of its own (nor does the anchor), so a turned or
    /// flipped canvas keeps its turn in our `wpc:extLst` extension ([`CANVAS_SPIN_EXT`]).
    fn read_canvas(
        &mut self,
        sc: &mut StoryCtx,
        c: &El,
        rels: &Rels,
        w: f32,
        h: f32,
        mut float: Float,
    ) -> InlineObject {
        let ours = |u: &str| u == crate::CANVAS_SPIN_EXT || u == crate::CANVAS_SPIN_EXT_OLD;
        let spin_ext = c.child("wpc:extLst").and_then(|l| {
            l.els()
                .find(|e| e.name == "a:ext" && e.attr("uri").is_some_and(ours))
        });
        float.set_spin(xfrm_spin(spin_ext));
        let solid = |e: Option<&El>| {
            e.and_then(|f| f.child("a:solidFill"))
                .and_then(|f| f.child("a:srgbClr"))
                .and_then(|c| c.attr("val"))
                .and_then(Rgb::parse)
        };
        let ln = c.child("wpc:whole").and_then(|e| e.child("a:ln"));
        let style = ew_doc::para::CanvasStyle {
            fill: own_fill(
                c.child("wpc:bg"),
                SchemeRead::Value(&self.doc.settings.theme_colors),
                None,
            )
            .flatten(),
            stroke: solid(ln),
            stroke_width: ln
                .and_then(|l| l.attr("w"))
                .and_then(|v| measure(v, 12_700.0))
                .unwrap_or(0.0)
                .clamp(0.0, 100.0),
        };
        let mut children = Vec::new();
        self.group_members(sc, c, rels, (0.0, 0.0, 1.0, 1.0), 0, &mut children);
        InlineObject::Group {
            w,
            h,
            float,
            ch_w: w.max(1.0),
            ch_h: h.max(1.0),
            children,
            canvas: Some(style),
        }
    }

    /// The members of group `g` into `out`, mapped into the outermost group's space by `t`
    /// (x0, y0, sx, sy: outer = x0 + inner × sx).
    fn group_members(
        &mut self,
        sc: &mut StoryCtx,
        g: &El,
        rels: &Rels,
        t: (f32, f32, f32, f32),
        depth: usize,
        out: &mut Vec<ew_doc::para::GroupChild>,
    ) {
        let (x0, y0, sx, sy) = t;
        for e in g.els() {
            if out.len() >= ew_doc::para::MAX_GROUP_CHILDREN {
                return;
            }
            // Native ink (`w14:contentPart`), alone or with a picture fallback: kept whole, in its
            // place among the members. Ink that can't be kept gives way to its fallback.
            let (e, ink) = match e.name.as_str() {
                "w14:contentPart" => (e, self.ink_member(e, None, rels)),
                "mc:AlternateContent" => {
                    let choice = children_of_choice(e);
                    match choice
                        .filter(|c| c.name == "mc:Choice")
                        .and_then(|c| c.els().next())
                        .filter(|c| c.name == "w14:contentPart")
                    {
                        Some(content) => match self.ink_member(content, Some(e), rels) {
                            Some(ink) => (content, Some(ink)),
                            None => match e.child("mc:Fallback").and_then(|f| f.els().next()) {
                                Some(c) => (c, None),
                                None => continue,
                            },
                        },
                        None => match choice.and_then(|c| c.els().next()) {
                            Some(c) => (c, None),
                            None => continue,
                        },
                    }
                }
                _ => (e, None),
            };
            let sppr = match e.name.as_str() {
                "wps:wsp" => e.child("wps:spPr"),
                "pic:pic" => e.child("pic:spPr"),
                "w14:contentPart" if ink.is_some() => Some(e),
                // A group inside a canvas is a whole `wpg:wgp`.
                "wpg:grpSp" | "wpg:wgp" => e.child("wpg:grpSpPr"),
                _ => continue,
            };
            let x = group_xfrm(sppr);
            let ((ox, oy), (ew, eh)) = (x.off, x.ext);
            if e.name == "wpg:grpSp" || e.name == "wpg:wgp" {
                if depth >= 8 {
                    continue;
                }
                // Its members' space maps onto its own box.
                let (cox, coy) = x.ch_off.unwrap_or((0.0, 0.0));
                let (cw, ch) = x
                    .ch_ext
                    .filter(|(cw, ch)| *cw > 0.0 && *ch > 0.0)
                    .unwrap_or((ew.max(1.0), eh.max(1.0)));
                let (kx, ky) = (ew / cw, eh / ch);
                let nt = (
                    x0 + (ox - cox * kx) * sx,
                    y0 + (oy - coy * ky) * sy,
                    sx * kx,
                    sy * ky,
                );
                // Its own fill, for its members' `a:grpFill` (#1500).
                // One without a fill of its own passes its group's on.
                let own = own_fill(
                    sppr,
                    SchemeRead::Value(&self.doc.settings.theme_colors),
                    self.group_fill.as_ref(),
                )
                .unwrap_or_else(|| self.group_fill.clone());
                let outer = std::mem::replace(&mut self.group_fill, own);
                self.group_members(sc, e, rels, nt, depth + 1, out);
                self.group_fill = outer;
                continue;
            }
            let max = crate::units::MAX_LEN_PT;
            let fit = |v: f32, lo: f32| ew_geom::finite(v).clamp(lo, max);
            let (w, h) = (fit(ew * sx, 0.0), fit(eh * sy, 0.0));
            let nv = match e.name.as_str() {
                "pic:pic" => e.find("pic:cNvPr"),
                "w14:contentPart" => e
                    .child("w14:nvContentPartPr")
                    .and_then(|p| p.child("w14:cNvPr")),
                _ => e.child("wps:cNvPr"),
            };
            let (alt, meta) = nv_alt(nv);
            let float = Float {
                alt: meta,
                hidden: nv.is_some_and(|p| on_off_attr(p, "hidden")),
                ..Float::default()
            };
            let obj = if let Some((source, preview)) = ink {
                let mut float = float;
                float.set_spin(xfrm_spin(e.child("w14:xfrm")));
                // As drawing-level ink: its fallback picture, else the missing-picture box.
                let items = vec![GraphicItem::Image {
                    rect: [0.0, 0.0, w, h],
                    media: preview.unwrap_or_default(),
                    crop: [0.0; 4],
                    recolor: None,
                }];
                let graphic = Arc::new(Graphic {
                    kind: GraphicKind::Ink,
                    items,
                    w,
                    h,
                    source: Some(source),
                    ..Default::default()
                });
                Some(InlineObject::Graphic {
                    w,
                    h,
                    alt: alt.clone(),
                    float,
                    graphic,
                })
            } else if e.name == "pic:pic" {
                self.read_pic(e, rels, w, h, alt.clone(), float)
            } else {
                let ink = nv
                    .and_then(|p| p.attr("name"))
                    .and_then(crate::read::freeform::ink_mark);
                let mut o = self.read_wsp(sc, e, rels, w, h, float, ink);
                self.set_shape_id(&mut o, e.child("wps:cNvPr").and_then(|p| p.attr("id")));
                Some(o)
            };
            let obj = obj.map(|mut o| {
                o.set_alt_text(&alt);
                o
            });
            if let Some(obj) = obj {
                out.push(ew_doc::para::GroupChild {
                    x: fit(x0 + ox * sx, -max),
                    y: fit(y0 + oy * sy, -max),
                    obj,
                });
            }
        }
    }

    /// EasyWriter engine-gaps-shapes: a shape's `a:blipFill` as its picture (`a:stretch`) or texture (`a:tile`) fill;
    /// `None` when its picture is missing.
    pub(crate) fn picture_fill(&mut self, b: &El, rels: &Rels) -> Option<Fill> {
        let blip = b.child("a:blip")?;
        let media = self.media_for(rels, blip.attr("r:embed")?)?;
        let bytes = self.doc.media.get(&media).cloned()?;
        blip_look(b, PictureFill::of(media, &bytes, false))
    }

    /// Read `wps:wsp` as a shape object of frame size `w` × `h` points with the caller's placement: its look
    /// ([`read_look`]), its connector ends, and a text-box story when present within the nesting limit. `ink`, from the
    /// drawing's name, marks a freeform of straight chains as ink.
    #[expect(
        clippy::too_many_arguments,
        reason = "the reader's state and the frame the caller read"
    )]
    fn read_wsp(
        &mut self,
        sc: &mut StoryCtx,
        wsp: &El,
        rels: &Rels,
        w: f32,
        h: f32,
        mut float: Float,
        ink: Option<InkMark>,
    ) -> InlineObject {
        let sppr = wsp.child("wps:spPr");
        float.set_spin(xfrm_spin(sppr));
        let prst = sppr
            .and_then(|s| s.child("a:prstGeom"))
            .and_then(|g| g.attr("prst"))
            .unwrap_or("rect");
        let txbx = wsp.child("wps:txbx").and_then(|t| t.child("w:txbxContent"));
        let is_tb = wsp
            .child("wps:cNvSpPr")
            .and_then(|c| c.attr("txBox"))
            .is_some_and(|v| v == "1" || v == "true");
        let mut text_box = is_tb || (txbx.is_some() && preset_kind(prst) == ShapeKind::Rectangle);
        let mut geometry = crate::drawingml::read_geometry(sppr, w, h);
        if let (Geometry::Lines(l), Some(ink)) = (&mut geometry, ink) {
            Arc::make_mut(l).ink = Some(ink);
        }
        let picture = sppr
            .and_then(|s| s.child("a:blipFill"))
            .filter(|_| !geometry.kind().is_open())
            .and_then(|b| self.picture_fill(b, rels));
        let fallback = Fallback {
            scheme: SchemeRead::Value(&self.doc.settings.theme_colors),
            fills: &self.theme_fills,
            group: self.group_fill.as_ref(),
        };
        let shape = read_look(sppr, wsp.child("wps:style"), &fallback, geometry, picture);
        float.kept_look = sppr.and_then(|s| {
            let fill_blip = s.child("a:blipFill").and_then(|b| b.child("a:blip"));
            super::picture_look::kept_look(s, fill_blip, wsp.child("wps:style"), &shape.effects)
        });
        let story = match txbx {
            Some(t) if sc.story_depth < MAX_STORY_DEPTH => Some(self.read_textbox(sc, t, rels)),
            _ => None,
        };
        // A box continuing another's text (Create Link): its own, empty story, linked up once the
        // whole document is read.
        let linked = wsp.child("wps:linkedTxbx").filter(|_| txbx.is_none());
        let story = match linked {
            Some(l) => {
                text_box = true;
                let id = l.attr("id").and_then(|v| v.trim().parse::<u32>().ok());
                let seq = l.attr("seq").and_then(|v| v.trim().parse::<u32>().ok());
                match (id, seq) {
                    (Some(id), Some(seq)) if seq > 0 => {
                        let part = self.doc.add_part(PartKind::TextBox, Blocks::new());
                        self.txbx_links.push((id, seq, part));
                        Some(part)
                    }
                    _ => story,
                }
            }
            None => {
                if let (Some(part), Some(id)) = (
                    story,
                    wsp.child("wps:txbx")
                        .and_then(|t| t.attr("id"))
                        .and_then(|v| v.trim().parse::<u32>().ok()),
                ) {
                    self.txbx_links.push((id, 0, part));
                }
                story
            }
        };
        // Text direction and alignment (`wps:bodyPr`).
        if let (Some(id), Some(bp)) = (story, wsp.child("wps:bodyPr"))
            && let Some(part) = self.doc.parts.get_mut(&id)
        {
            if let Some(v) = bp.attr("vert") {
                part.body.vert = ew_doc::props::TextVert::from_ooxml(v);
            }
            if let Some(a) = bp.attr("anchor") {
                part.body.anchor = ew_doc::props::valign_from_anchor(a);
            }
            // Internal margins, each defaulting to Word's (#743).
            let mut inset = ew_doc::TEXT_BOX_INSET;
            for (slot, n) in inset.iter_mut().zip(["lIns", "tIns", "rIns", "bIns"]) {
                if let Some(v) = bp.attr(n).and_then(int) {
                    *slot = u32::try_from(v.clamp(0, i64::from(ew_doc::MAX_TEXT_BOX_INSET)))
                        .unwrap_or(0);
                }
            }
            part.body.inset = (inset != ew_doc::TEXT_BOX_INSET).then_some(inset);
            part.body.auto_fit = bp.child("a:spAutoFit").is_some();
        }
        // The shape style's text colour (`a:fontRef`, often `lt1`: white on the accent fill).
        if let Some(id) = story
            && let Some(c) = wsp.child("wps:style").and_then(|s| s.child("a:fontRef"))
            && let Some(rgb) = crate::read::drawing_color::color(c, &self.doc.settings.theme_colors)
            && let Some(part) = self.doc.parts.get_mut(&id)
        {
            part.body.auto_color = Some(rgb);
        }
        if matches!(shape.geometry, Geometry::Lines(_) | Geometry::Network(_)) {
            text_box = false;
        }
        let mut extra = ShapeExtra {
            text_box,
            ..ShapeExtra::default()
        };
        // A connector's glued ends (ECMA-376 §20.1.2.2.36, §20.1.2.2.13).
        if let Some(cn) = wsp.child("wps:cNvCnPr") {
            let end = |tag: &str| {
                let e = cn.child(tag)?;
                let id = e.attr("id").and_then(u32_of).filter(|v| *v != 0)?;
                let site = e
                    .attr("idx")
                    .and_then(u32_of)
                    .unwrap_or(0)
                    .min(ew_doc::connector::MAX_SITE);
                Some(ConnEnd { id, site })
            };
            extra.start = end("a:stCxn");
            extra.end = end("a:endCxn");
            self.glued
                .extend(extra.start.iter().chain(extra.end.iter()).map(|e| e.id));
        }
        extra.warp = wsp
            .child("wps:bodyPr")
            .and_then(|b| b.child("a:prstTxWarp"))
            .and_then(text_warp);
        // EasyWriter: the text body's attributes as they came (Word writes its defaults out: rot, vert, wrap, insets,
        // anchor), so saving keeps them.
        extra.body_attrs = wsp
            .child("wps:bodyPr")
            .map(|b| b.attrs.iter().take(32).cloned().collect())
            .unwrap_or_default();
        InlineObject::Shape {
            w,
            h,
            float,
            opacity: 1.0,
            story,
            shape: Arc::new(shape),
            extra,
        }
    }

    /// Keep drawing id `id` on a shape read from a file (see [`Reader::glued`]), and give the shape the look and the
    /// opacity the stash kept under that id, each picture it names by its part's name taken from that part.
    fn set_shape_id(&mut self, obj: &mut InlineObject, id: Option<&str>) {
        let InlineObject::Shape {
            extra,
            shape,
            opacity,
            ..
        } = obj
        else {
            return;
        };
        let Some(id) = id.and_then(u32_of).filter(|v| *v != 0) else {
            return;
        };
        extra.id = id;
        self.shape_ids = true;
        let Some(kept) = self.stash.shapes.get(&id) else {
            return;
        };
        let mut look = kept.shape.clone();
        *opacity = kept.opacity;
        look.media_mut(&mut |name| {
            if name.starts_with(crate::stash::MEDIA)
                && let Some(key) = self.media_at(name)
            {
                *name = key;
            }
        });
        *shape = Arc::new(look);
    }

    pub(super) fn read_textbox(&mut self, sc: &StoryCtx, content: &El, rels: &Rels) -> u32 {
        let mut inner = StoryCtx {
            story_depth: sc.story_depth + 1,
            ..Default::default()
        };
        let mut blocks = Blocks::new();
        // Shapes in the text aren't members of a group the box may be in.
        let group = self.group_fill.take();
        self.read_blocks(&mut inner, content, rels, &mut blocks, 0);
        self.group_fill = group;
        self.flush_pending(&mut inner, &mut blocks);
        self.doc.add_part(PartKind::TextBox, blocks)
    }
}

/// The alternative text of a `wp:docPr`, `pic:cNvPr` or `wps:cNvPr` (ECMA-376
/// `CT_NonVisualDrawingProps`): the description (the title when there is none, as before), and
/// the title and decorative mark (the `adec:decorative` extension of [MS-ODRAWXML]).
fn nv_alt(p: Option<&El>) -> (String, AltText) {
    let Some(p) = p else {
        return Default::default();
    };
    let title = cap_alt(p.attr("title").unwrap_or(""));
    let descr = p
        .attr("descr")
        .filter(|s| !s.is_empty())
        .map(cap_alt)
        .unwrap_or_else(|| title.clone());
    let decorative = p
        .child("a:extLst")
        .into_iter()
        .flat_map(|l| l.children("a:ext"))
        .filter(|x| {
            x.attr("uri")
                .is_some_and(|u| u.eq_ignore_ascii_case(crate::xml::DECORATIVE_EXT))
        })
        .flat_map(|x| x.els())
        .any(|d| d.local() == "decorative" && on_off_attr(d, "val"));
    (
        descr,
        AltText {
            text: String::new(),
            title,
            decorative,
        },
    )
}

/// The link of a `wp:docPr`'s `a:hlinkClick`: the target of its relationship, trimmed, for a
/// place in the document (`#Intro`) or an external address. `None` when it has none, or when it
/// names a part.
fn docpr_link(p: Option<&El>, rels: &Rels) -> Option<String> {
    let id = p?
        .child("a:hlinkClick")?
        .attr("r:id")
        .filter(|s| !s.is_empty())?;
    let rel = rels.by_id(id)?;
    let target = rel.target.trim();
    ((rel.external || rel.is_place()) && !target.is_empty()).then(|| target.to_string())
}

fn anchor_float(c: &El) -> Float {
    // `relativeHeight`: the stacking order Word draws floating objects in (higher on top), which
    // need not be their order in the file.
    let z = c
        .attr("relativeHeight")
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let mut f = Float {
        wrap: Wrap::Square,
        z,
        ..Float::default()
    };
    let behind = on_off_attr(c, "behindDoc");
    // Word wraps a position relative to the page's size (`wp14:pctPosVOffset`) in
    // `mc:AlternateContent`; its Fallback gives the same position as an offset (#743).
    let kids = c.els().flat_map(|k| match k.name.as_str() {
        "mc:AlternateContent" => k
            .child("mc:Fallback")
            .map(|f| f.els().collect())
            .unwrap_or_default(),
        _ => vec![k],
    });
    for k in kids {
        match k.name.as_str() {
            "wp:wrapSquare" => {
                f.wrap = Wrap::Square;
                f.wrap_text = k
                    .attr("wrapText")
                    .and_then(WrapText::from_ooxml)
                    .unwrap_or_default();
            }
            "wp:wrapTight" | "wp:wrapThrough" => {
                f.wrap = if k.name == "wp:wrapTight" {
                    Wrap::Tight
                } else {
                    Wrap::Through
                };
                f.wrap_text = k
                    .attr("wrapText")
                    .and_then(WrapText::from_ooxml)
                    .unwrap_or_default();
                f.wrap_polygon = k
                    .child("wp:wrapPolygon")
                    .and_then(wrap_polygon)
                    .map(Arc::new);
            }
            // EasyWriter engine-fidelity-3: a size relative to a page area, in thousandths of a percent.
            "wp14:sizeRelH" | "wp14:sizeRelV" => {
                let horiz = k.name == "wp14:sizeRelH";
                let rel = match k.attr("relativeFrom").unwrap_or("") {
                    "page" => Anchor::Page,
                    "leftMargin" => Anchor::LeftMargin,
                    "rightMargin" => Anchor::RightMargin,
                    "topMargin" => Anchor::TopMargin,
                    "bottomMargin" => Anchor::BottomMargin,
                    "insideMargin" => Anchor::InsideMargin,
                    "outsideMargin" => Anchor::OutsideMargin,
                    _ => Anchor::Margin,
                };
                let pct = k
                    .child(if horiz {
                        "wp14:pctWidth"
                    } else {
                        "wp14:pctHeight"
                    })
                    .and_then(|p| p.text().trim().parse::<f32>().ok());
                // Word leaves a size it does not scale at 0.
                if let Some(pct) = pct.filter(|p| p.is_finite() && *p > 0.0) {
                    let v = Some((rel, (pct / 100_000.0).min(100.0)));
                    if horiz { f.rel_w = v } else { f.rel_h = v }
                }
            }
            "wp:wrapTopAndBottom" => f.wrap = Wrap::TopAndBottom,
            "wp:wrapNone" => {
                f.wrap = if behind {
                    Wrap::BehindText
                } else {
                    Wrap::InFrontOfText
                }
            }
            "wp:positionH" | "wp:positionV" => {
                let horiz = k.name == "wp:positionH";
                let rel = match (k.attr("relativeFrom").unwrap_or(""), horiz) {
                    ("page", _) => Anchor::Page,
                    ("margin", _) => Anchor::Margin,
                    ("leftMargin", true) => Anchor::LeftMargin,
                    ("rightMargin", true) => Anchor::RightMargin,
                    ("insideMargin", _) => Anchor::InsideMargin,
                    ("outsideMargin", _) => Anchor::OutsideMargin,
                    ("character", true) => Anchor::Character,
                    ("topMargin", false) => Anchor::TopMargin,
                    ("bottomMargin", false) => Anchor::BottomMargin,
                    ("line", false) => Anchor::Line,
                    ("paragraph", false) => Anchor::Paragraph,
                    (_, true) => Anchor::Column,
                    (_, false) => Anchor::Paragraph,
                };
                let align = k
                    .child("wp:align")
                    .and_then(|a| FloatAlign::from_ooxml(a.text().trim()));
                let off = k
                    .child("wp:posOffset")
                    .and_then(|o| measure(&o.text(), 12_700.0))
                    .unwrap_or(0.0);
                if horiz {
                    f.h_rel = rel;
                    f.h_align = align;
                    f.x = off;
                } else {
                    f.v_rel = rel;
                    f.v_align = align;
                    f.y = off;
                }
            }
            _ => {}
        }
    }
    let dist = |n: &str| {
        c.attr(n)
            .and_then(|v| measure(v, 12_700.0))
            .unwrap_or(0.0)
            .clamp(0.0, 1584.0)
    };
    f.dist = dist("distL").max(dist("distR"));
    f.dist_top = dist("distT");
    f.dist_bottom = dist("distB");
    // Required by the schema; a file leaving it out lays out in the cell, as before.
    f.outside_cell = !on_off_attr(c, "layoutInCell") && c.attr("layoutInCell").is_some();
    f
}

/// A `wp:wrapPolygon`: `wp:start`, then the `wp:lineTo` points (ECMA-376 Part 1, §20.4.2.16).
fn wrap_polygon(e: &El) -> Option<ew_doc::wrap::WrapPolygon> {
    let pts = e
        .els()
        .filter(|k| k.name == "wp:start" || k.name == "wp:lineTo")
        .take(ew_doc::wrap::MAX_WRAP_POINTS + 1)
        .filter_map(|k| Some((int(k.attr("x")?)?, int(k.attr("y")?)?)));
    let mut pts: Vec<(i64, i64)> = pts.collect();
    // The last point usually repeats the start to close the polygon.
    if pts.len() > 3 && pts.first() == pts.last() {
        pts.pop();
    }
    let edited = on_off_attr(e, "edited");
    // An unedited polygon round the whole frame says nothing the object doesn't (it's what we
    // write when there's no outline): keep deriving the outline.
    let s = i64::from(ew_doc::wrap::WRAP_SPACE);
    let mut corners = pts.clone();
    corners.sort_unstable();
    if !edited && corners == [(0, 0), (0, s), (s, 0), (s, s)] {
        return None;
    }
    ew_doc::wrap::WrapPolygon::new(edited, pts)
}

/// What a graphic's items cost to keep and draw: one per item, plus one per path segment.
fn graphic_work(items: &[GraphicItem]) -> usize {
    items
        .iter()
        .map(|it| {
            if let GraphicItem::Path { segs, .. } = it {
                segs.len() + 1
            } else {
                1
            }
        })
        .sum()
}

/// A preset text warp (`a:prstTxWarp`, ECMA-376 §20.1.9.19) and its adjust values
/// (`a:avLst/a:gd` with `fmla="val N"`). Unknown presets are dropped.
fn text_warp(e: &El) -> Option<TextWarp> {
    let mut w = TextWarp::new(e.attr("prst")?)?;
    for gd in e
        .child("a:avLst")
        .into_iter()
        .flat_map(|l| l.children("a:gd"))
    {
        let (Some(name), Some(f)) = (gd.attr("name"), gd.attr("fmla")) else {
            continue;
        };
        if let Some(v) = f
            .trim()
            .strip_prefix("val")
            .and_then(|v| v.trim().parse::<i64>().ok())
        {
            w.set_adj(name, v);
        }
    }
    Some(w)
}

/// Picture `p` as `a:blipFill` `b` lays it on a shape: tiled (`a:tile`, a texture) or stretched, its transparency
/// (`a:alphaModFix`), whether it turns with the shape, and its mode and tile scale ([`blip_mode`]).
pub(crate) fn blip_look(b: &El, mut p: PictureFill) -> Option<Fill> {
    let amt = b
        .child("a:blip")
        .and_then(|blip| blip.child("a:alphaModFix"))
        .and_then(|a| a.attr("amt"))
        .and_then(percent)
        .map_or(100_000.0, |v| v as f32);
    p.tile = b.child("a:tile").is_some();
    p.transparency = (100.0 - amt / 1000.0).clamp(0.0, 100.0);
    p.rot_with_shape = b
        .attr("rotWithShape")
        .is_none_or(|v| v == "1" || v == "true");
    blip_mode(b, &mut p);
    Fill::Picture(Arc::new(p)).sanitized()
}

/// Sets `p`'s mode and tile scale from `a:blipFill` `b` (ECMA-376 Part 1, insets and scales in thousandths of a
/// percent): a crop when it stretches the part of the picture its `a:srcRect` keeps, with each of `l`, `t`, `r` and `b`
/// (0 where absent) 0 or more and not all 0; stretched otherwise, a non-empty `a:fillRect` included. The scale is
/// `a:tile`'s `sx` over 100,000, and 1 with no tile or no `sx`.
pub fn blip_mode(b: &El, p: &mut PictureFill) {
    let thousandths = |el: &El, key: &str| el.attr(key).and_then(percent).map(|v| v as f32);
    let crop = b
        .child("a:stretch")
        .and(b.child("a:srcRect"))
        .map(|src| ["l", "t", "r", "b"].map(|k| thousandths(src, k).unwrap_or(0.0) / 1000.0));
    p.fit = match crop {
        Some(rect) if rect.iter().all(|v| *v >= 0.0) && rect.iter().any(|v| *v != 0.0) => {
            Fit::Crop { rect }
        }
        _ => Fit::Stretch,
    };
    p.scale = b
        .child("a:tile")
        .and_then(|t| thousandths(t, "sx"))
        .map_or(1.0, |sx| sx / 100_000.0);
}

/// How a shape's theme colours are taken, and what its own properties fall back on for the paint they leave out: the theme's
/// fill styles, and the fill of the group it is in (`a:grpFill`).
pub struct Fallback<'a> {
    pub scheme: SchemeRead<'a>,
    pub fills: &'a ThemeFills,
    pub group: Option<&'a Fill>,
}

/// The look of a shape with properties `sppr` (`wps:spPr`) and style `style` (`wps:style`) in `geometry`: its fill
/// (`picture`, the reader's picture of its `a:blipFill`, before any other; none on an open outline), its line with the
/// line's opacity, dash, cap, join, mitre limit and ends, and its effects (its own, else the theme's effect style its
/// `a:effectRef` names). The paints are the old fields' through `Shape::from_legacy`, which takes a line's opacity and
/// ink's pen from a freeform; the geometry replaces the freeform.
pub fn read_look(
    sppr: Option<&El>,
    style: Option<&El>,
    fallback: &Fallback<'_>,
    geometry: Geometry,
    picture: Option<Fill>,
) -> Shape {
    // Explicit paint, else the theme's through the style references (#611).
    let paint = shape_paint(sppr, style, fallback.scheme, fallback.fills, fallback.group);
    let fill = if geometry.kind().is_open() {
        None
    } else {
        picture.or(paint.fill)
    };
    let ln = sppr.and_then(|s| s.child("a:ln"));
    let ink = match &geometry {
        Geometry::Lines(l) => l.ink,
        _ => None,
    };
    // Arrowheads: any end type but `none` (ECMA-376 §20.1.10.33) is drawn as a triangle.
    let arrow = |tag: &str| {
        ln.and_then(|l| l.child(tag))
            .and_then(|e| e.attr("type"))
            .is_some_and(|t| t != "none")
    };
    let extra = LegacyExtra {
        dash: crate::read::shape_style::line_dash(ln),
        cap: ew_doc::connector::LineCap::from_ooxml(
            ln.and_then(|e| e.attr("cap")).unwrap_or("flat"),
        ),
        outline_fill: paint.outline_fill,
        arrow_start: arrow("a:headEnd"),
        arrow_end: arrow("a:tailEnd"),
        ..LegacyExtra::default()
    };
    let line = Freeform {
        alpha: crate::read::freeform::line_alpha(ln),
        ink: ink.map(|i| i.tool),
        order: ink.and_then(|i| i.order),
        ..Freeform::default()
    };
    let own = sppr.and_then(|s| {
        s.els()
            .find(|c| matches!(c.name.as_str(), "a:effectLst" | "a:effectDag"))
    });
    let effects = match own {
        Some(l) if l.name == "a:effectLst" => effect_list(l, fallback.scheme),
        Some(_) => ShapeEffects::default(),
        None => style_effects(style, fallback.fills, fallback.scheme),
    };
    let (mut shape, _) = Shape::from_legacy(
        ShapeKind::Freeform,
        fill.as_ref(),
        paint.stroke,
        paint.stroke_width,
        Some(&line),
        effects,
        &extra,
    );
    shape.geometry = geometry;
    (shape.stroke.join, shape.stroke.miter) = crate::drawingml::read_join(ln);
    shape.sanitized()
}

/// A shape's `a:effectLst` (ECMA-376 Part 1 §20.1.8.26): its outer shadow, glow, soft edges, inner shadow and reflection.
/// Other effects are dropped.
pub fn effect_list(l: &El, scheme: SchemeRead) -> ShapeEffects {
    effects_in(l, scheme, None)
}

/// [`effect_list`], `ph` the colour and transparency that `phClr` stands for in a theme's effect style.
fn effects_in(l: &El, scheme: SchemeRead, ph: Option<(Color, f32)>) -> ShapeEffects {
    let pt = |e: &El, n: &str| e.attr(n).and_then(|v| measure(v, 12_700.0)).unwrap_or(0.0);
    let shadow_of = |e: &El| {
        let (color, transparency) = effect_color(e, scheme, ph);
        // `dir`: 60000ths of a degree, clockwise.
        let angle = e
            .attr("dir")
            .and_then(int)
            .map(|v| (v.rem_euclid(21_600_000) as f32) / 60_000.0)
            .unwrap_or(0.0);
        // `rotWithShape` is true unless it says otherwise (ECMA-376 §20.1.8.49).
        let rot_with_shape = e
            .attr("rotWithShape")
            .is_none_or(|v| !matches!(v, "0" | "false" | "off"));
        Shadow {
            color: color.unwrap_or(Rgb::BLACK.into()),
            transparency,
            blur: pt(e, "blurRad"),
            distance: pt(e, "dist"),
            angle,
            rot_with_shape,
        }
    };
    let shadow = l.child("a:outerShdw").map(shadow_of);
    let glow = l.child("a:glow").map(|e| {
        let (color, transparency) = effect_color(e, scheme, ph);
        Glow {
            color: color.unwrap_or(Glow::default().color),
            size: pt(e, "rad"),
            transparency,
        }
    });
    let soft_edge = l.child("a:softEdge").map(|e| pt(e, "rad"));
    // EasyWriter engine-gaps-pictures: an inner shadow and a reflection (stA, endPos: 1000ths of a percent).
    let inner_shadow = l.child("a:innerShdw").map(shadow_of);
    let reflection = l.child("a:reflection").map(|e| {
        let pct = |n: &str, d: f32| {
            e.attr(n)
                .and_then(percent)
                .map_or(d, |v| v.clamp(0, 100_000) as f32 / 1000.0)
        };
        ew_doc::effects::Reflection {
            size: pct("endPos", 100.0),
            distance: pt(e, "dist"),
            transparency: 100.0 - pct("stA", 100.0),
            blur: pt(e, "blurRad"),
        }
    });
    ShapeEffects {
        shadow,
        glow,
        soft_edge,
        inner_shadow,
        reflection,
        ..Default::default()
    }
    .sanitized()
}

/// The effects a shape's style `style` (`wps:style`) gives it from the theme's effect styles `styles`: the `a:effectLst` of
/// the effect style its `a:effectRef` names; none for index 0, a style the theme lacks, or an effect style with no
/// `a:effectLst`.
pub(crate) fn style_effects(
    style: Option<&El>,
    styles: &ThemeFills,
    scheme: SchemeRead,
) -> ShapeEffects {
    style
        .and_then(|s| s.child("a:effectRef"))
        .and_then(|r| {
            let list = styles
                .effect_style(r.attr("idx").and_then(int)?)?
                .child("a:effectLst")?;
            Some(effects_in(list, scheme, color_alpha(r, scheme, None)))
        })
        .unwrap_or_default()
}

/// The colour inside an effect and its transparency, percent (from `a:alpha`, opaque when absent). A theme colour taken as a
/// value gives none.
fn effect_color(e: &El, scheme: SchemeRead, ph: Option<(Color, f32)>) -> (Option<Color>, f32) {
    if matches!(scheme, SchemeRead::Named(_))
        && let Some((color, transparency)) = color_alpha(e, scheme, ph)
    {
        return (Some(color), transparency);
    }
    let Some(c) = e.els().find(|c| {
        matches!(
            c.name.as_str(),
            "a:srgbClr" | "a:prstClr" | "a:sysClr" | "a:schemeClr" | "a:scrgbClr" | "a:hslClr"
        )
    }) else {
        return (None, 0.0);
    };
    let rgb = match c.name.as_str() {
        "a:srgbClr" => c.attr("val").and_then(Rgb::parse),
        "a:sysClr" => c.attr("lastClr").and_then(Rgb::parse),
        "a:prstClr" => match c.attr("val").unwrap_or("") {
            "black" => Some(Rgb::BLACK),
            "white" => Some(Rgb::WHITE),
            "gray" | "grey" => Some(Rgb(0x80, 0x80, 0x80)),
            _ => None,
        },
        _ => None,
    };
    // `a:alpha`: opacity in 1000ths of a percent.
    let opacity = c
        .child("a:alpha")
        .and_then(|a| a.attr("val"))
        .and_then(percent)
        .map(|v| v.clamp(0, 100_000) as f32 / 1000.0)
        .unwrap_or(100.0);
    (rgb.map(Color::Rgb), 100.0 - opacity)
}

/// A DrawingML `a:xfrm` (ECMA-376 §20.1.7.5/6) in points: offset, extent and, for a group, its
/// members' offset and extent.
struct Xfrm {
    off: (f32, f32),
    ext: (f32, f32),
    ch_off: Option<(f32, f32)>,
    ch_ext: Option<(f32, f32)>,
}

/// The rotation and flips of the `a:xfrm` in shape properties `sppr` (ECMA-376 §20.1.7.6:
/// `rot` in 60000ths of a degree, clockwise; `flipH`, `flipV`). None when missing or junk.
fn xfrm_spin(sppr: Option<&El>) -> ew_geom::Spin {
    let Some(x) = sppr.and_then(|s| {
        if matches!(s.name.as_str(), "a:xfrm" | "w14:xfrm") {
            Some(s)
        } else {
            s.child("a:xfrm")
        }
    }) else {
        return ew_geom::Spin::default();
    };
    let rot = x
        .attr("rot")
        .and_then(int)
        .map(|v| v.rem_euclid(21_600_000) as f32 / 60_000.0)
        .unwrap_or(0.0);
    ew_geom::Spin::new(rot, on_off_attr(x, "flipH"), on_off_attr(x, "flipV"))
}

/// The `a:xfrm` in shape properties `sppr` (zeros when missing).
fn group_xfrm(sppr: Option<&El>) -> Xfrm {
    // A content part (native ink) has its own `w14:xfrm`.
    let x = sppr.and_then(|s| s.child("a:xfrm").or_else(|| s.child("w14:xfrm")));
    let pair = |name: &str, a: &str, b: &str, lim: f32| {
        let e = x.and_then(|x| x.child(name))?;
        let v = |n: &str| {
            e.attr(n)
                .and_then(|v| measure(v, 12_700.0))
                .map(|v| v.clamp(-lim, lim))
                .unwrap_or(0.0)
        };
        Some((v(a), v(b)))
    };
    let max = crate::units::MAX_LEN_PT;
    let pos = |p: Option<(f32, f32)>| p.map(|(a, b)| (a.max(0.0), b.max(0.0)));
    Xfrm {
        off: pair("a:off", "x", "y", max).unwrap_or((0.0, 0.0)),
        ext: pos(pair("a:ext", "cx", "cy", max)).unwrap_or((0.0, 0.0)),
        ch_off: pair("a:chOff", "x", "y", max),
        ch_ext: pos(pair("a:chExt", "cx", "cy", max)),
    }
}
