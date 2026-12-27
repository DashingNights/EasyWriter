//! EasyWriter's 2D renderer (ew-scene, docs/plans/engine/viewport-design.md section 3): it paints a display list of vector
//! primitives with vello_cpu, to a whole surface, a tile, a thumbnail or a preview, and answers geometry about it (bounds,
//! damage, hit testing on outlines). It knows no product types: Documents' pages, slides and a designer's frames all reach
//! it as a [`DisplayList`] with a [`Media`] lookup for their pictures, and it never takes a document. Started from
//! EasyWriter's page rasteriser.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use ew_doc::ThemeScope;
use ew_doc::para::ShapeKind;
use ew_doc::props::Rgb;
use ew_fonts::FontDb;
use ew_metafile::{Item, Picture, PlacedItem, Seg};
use vello_cpu::kurbo::{Affine, BezPath, Point, Shape};
use vello_cpu::{Pixmap, RenderContext, Resources, peniko};

pub mod art;
mod draw;
mod effects;
mod hit;
mod list;
mod media;
mod picture;
pub mod shape;
mod svg;
mod tile;
mod vector;

pub use canvas::Canvas;
pub use draw::{
    Blend, Cap, Draw, Effect, FillRule, Group, Isolation, Join, Paint, Pen, SharedGroup, Stroke,
    VectorPath, seg_path, silhouette,
};
pub use effects::{layer_draws, reach};
pub use hit::{Hit, Part, bounds};
pub use list::{DisplayList, Layer, ListCache, ListKey, tiled_side};
#[cfg(test)]
use media::{
    CACHE_BYTES, MediaCache, OVERSIZED_GLYPHS_NOTED, cacheable, decode_pixmap_within,
    note_oversized_glyphs, shrink,
};
pub use media::{Media, NoMedia, decode_pixmap, image_size, metafile_size, vector_picture};
use media::{draw_vector, lock, pixmap_for, premul_pixmap, vector_for};
pub use picture::picture_look;
pub use svg::{
    Lost, MAX_IMPORT_LAYERS, SvgImport, SvgKind, SvgLayer, SvgMask, SvgMasked, SvgOptions, SvgPart,
    SvgRefusal, SvgShape, SvgText, SvgWritten, is_svg, read_svg, svg_png, svg_shapes, svg_size,
    write_svg,
};
pub use tile::{Before, TILE, Tile, TileFrame, paint_tile, repaint_tile, tile_frame};
pub use vello_cpu::kurbo;

mod color_glyph;
pub mod icon_lib;

/// Worker threads for rasterising (0 on the web, where there are no threads).
pub fn default_threads() -> u16 {
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::available_parallelism()
            .map(|n| (n.get().saturating_sub(1)).clamp(1, 8) as u16)
            .unwrap_or(2)
    }
}

mod canvas;
mod context_pool;

/// Largest raster side vello_cpu handles comfortably.
pub const MAX_SIDE: u32 = 16_000;

/// Most pixels one raster holds (`ew_geom::MAX_RASTER_PIXELS`), re-exported so a caller that sizes pictures reads the engine's own limit.
pub use ew_geom::MAX_RASTER_PIXELS;

/// A rendered image (premultiplied RGBA8, row-major).
#[derive(Clone, Default)]
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rendered {
    pub fn to_straight(&self) -> Vec<u8> {
        let mut out = self.pixels.clone();
        for px in out.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a != 0 && a != 255 {
                for c in px.iter_mut().take(3) {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }
    /// Whether the pixels are exactly `width`×`height` RGBA, within a page raster's budget
    /// ([`ew_geom::MAX_RASTER_PIXELS`]): the fields are public, so an encoder is never asked
    /// to pad a short buffer out to a huge claimed size (or, for JPEG, to assert on a mismatch).
    fn encodable(&self) -> bool {
        let budget = ew_geom::MAX_RASTER_PIXELS.saturating_mul(4);
        ew_geom::rgba_fits(self.width, self.height, budget)
            && ew_geom::rgba_bytes(self.width, self.height)
                .is_some_and(|b| b == self.pixels.len() as u64)
    }
    /// PNG bytes (empty on failure, logged).
    pub fn to_png(&self) -> Vec<u8> {
        if !self.encodable() {
            log::error!(
                "PNG encode: {} bytes for {}×{} pixels",
                self.pixels.len(),
                self.width,
                self.height
            );
            return Vec::new();
        }
        let Some(img) = image::RgbaImage::from_raw(self.width, self.height, self.to_straight())
        else {
            log::error!("PNG encode: bad size {}×{}", self.width, self.height);
            return Vec::new();
        };
        // As a DynamicImage, so the PNG encoder is ew_geom::picture's one compiled copy (the same bytes).
        match ew_geom::picture::png(&image::DynamicImage::ImageRgba8(img)) {
            Ok(buf) => buf,
            Err(e) => {
                log::error!("PNG encode: {e}");
                Vec::new()
            }
        }
    }
    /// JPEG bytes on white (empty on failure, logged).
    pub fn to_jpeg(&self, quality: u8) -> Vec<u8> {
        if !self.encodable() {
            log::error!(
                "JPEG encode: {} bytes for {}×{} pixels",
                self.pixels.len(),
                self.width,
                self.height
            );
            return Vec::new();
        }
        let rgba = self.to_straight();
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = p[3] as u32;
                let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                [mix(p[0]), mix(p[1]), mix(p[2])]
            })
            .collect();
        ew_geom::picture::jpeg(&rgb, self.width, self.height, quality.clamp(1, 100))
            .unwrap_or_default()
    }
    /// Straight RGBA at (x, y) (transparent outside).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let i = ((y as usize * self.width as usize) + x as usize) * 4;
        let Some(p) = self.pixels.get(i..i + 4) else {
            return [0; 4];
        };
        let a = p[3] as u32;
        if a == 0 {
            return [0; 4];
        }
        let un = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
        [un(p[0]), un(p[1]), un(p[2]), p[3]]
    }
}

/// Paint `p` as the context's paint (gradients in page points, under the view transform; pictures and patterns through
/// the paint transform, which the caller resets after its fill).
fn set_paint(ctx: &mut dyn Canvas, p: &Paint, fr: &Frame) {
    match p {
        Paint::Image { .. } | Paint::Pattern { .. } => vector::set_picture_paint(ctx, p, fr),
        _ => set_paint_inked(ctx, p, |c| fr.opts.ink(c)),
    }
}

/// [`set_paint`] with each colour passed through `ink` (a dark page's text inking, #1252). A picture or pattern paints
/// nothing here: only [`set_paint`] has the media and view they need.
fn set_paint_inked(ctx: &mut dyn Canvas, p: &Paint, ink: impl Fn(Rgb) -> Rgb) {
    let stops = |stops: &[(f32, Rgb, f32)]| -> Vec<peniko::ColorStop> {
        stops
            .iter()
            .map(|(o, c, a)| peniko::ColorStop::from((o.clamp(0.0, 1.0), color(ink(*c), *a))))
            .collect()
    };
    match p {
        Paint::Solid(c, a) => ctx.set_paint(color(ink(*c), *a).into()),
        Paint::Linear { p0, p1, stops: s } => {
            // A picture paint before may have left its paint transform (identity for everything else).
            ctx.reset_paint_transform();
            ctx.set_paint(
                peniko::Gradient::new_linear(
                    (f64::from(p0.0), f64::from(p0.1)),
                    (f64::from(p1.0), f64::from(p1.1)),
                )
                .with_stops(stops(s).as_slice())
                .into(),
            )
        }
        Paint::Radial { c, r, stops: s } => {
            ctx.reset_paint_transform();
            ctx.set_paint(
                peniko::Gradient::new_radial((f64::from(c.0), f64::from(c.1)), *r)
                    .with_stops(stops(s).as_slice())
                    .into(),
            )
        }
        Paint::Sweep { c, start, stops: s } => {
            ctx.reset_paint_transform();
            // vello_cpu 0.2.0 takes a point's angle in [0, 2π) less `start` over the turn, then the extend
            // (src/fine/common/gradient/sweep.rs 30 to 34, mod.rs 230 to 235): `Pad`, peniko's default, would give every
            // point at an angle below `start` the first stop, and `Repeat` wraps it round.
            ctx.set_paint(
                peniko::Gradient::new_sweep(
                    (f64::from(c.0), f64::from(c.1)),
                    *start,
                    start + std::f32::consts::TAU,
                )
                .with_extend(peniko::Extend::Repeat)
                .with_stops(stops(s).as_slice())
                .into(),
            )
        }
        Paint::Image { .. } | Paint::Pattern { .. } => ctx.set_paint(color(Rgb::WHITE, 0.0).into()),
    }
}

fn color(c: Rgb, alpha: f32) -> peniko::Color {
    peniko::Color::from_rgba8(c.0, c.1, c.2, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// How a display list is painted on screen. The defaults paint it exactly as it is, as exports want.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintOptions {
    /// Colour for formatting marks.
    pub mark_color: Rgb,
    /// Thicken glyphs slightly the way macOS draws text on screen ("font smoothing"), so pages
    /// look like they do in other Mac apps. For on-screen rasters only: exports stay exact.
    pub text_darkening: bool,
    /// Dark page (View › Switch Modes): every colour but pictures has its lightness inverted, so
    /// white paper turns black and black text white while hues stay the same. Screen only.
    pub dark: bool,
    /// The grey that black becomes on a dark page (white paper turns this, not pure black).
    pub dark_paper: u8,
    /// Read Mode's Page Color: paper drawn instead of the surface's own paper and its backdrop layers (a page's colour and
    /// picture). `None` shows the surface's own. Screen only.
    pub read_paper: Option<Rgb>,
    /// Greeking: a glyph run smaller than this many device pixels on screen is drawn as a grey bar on its line, so a view
    /// of many pages at a low zoom paints without glyph outlines (section 4.3; tiles use 3). 0 draws every glyph.
    pub greek_below_px: f32,
    /// Forced colours (Windows High Contrast, viewport-design.md section 7): the system's text and paper colours, `(text,
    /// paper)`. Text takes the first, paper and text backgrounds the second, and every other colour lands between the two by
    /// its lightness (dark towards the text colour), as the DOM editor's pages follow the theme. Pictures keep their own
    /// pixels. Screen only; it wins over [`PaintOptions::dark`].
    pub forced: Option<(Rgb, Rgb)>,
    /// Exact colour swaps for a themed view, a forum post's light theme (`ew_doc::post::LIGHT`): a document colour equal to
    /// the first of a pair paints as the second, in fills, strokes, text and the surface's paper alike. Empty paints the
    /// document's own colours. Screen only.
    pub remap: &'static [(Rgb, Rgb)],
}

/// Default grey for a dark page's paper.
pub const DARK_PAPER: u8 = 0x33;

/// Read Mode's Sepia paper: Word's RGB (112, 66, 20) at 80% transparency over white.
pub const SEPIA_PAPER: Rgb = Rgb(0xe2, 0xd9, 0xd0);

impl PaintOptions {
    /// The on-screen colour of `list`'s paper: [`PaintOptions::read_paper`], else the list's own; `None` for a
    /// transparent surface (a reading paper does not cover one).
    pub fn paper_for(&self, list: &DisplayList) -> Option<Rgb> {
        if let Some((_, paper)) = self.forced {
            return list.paper.map(|_| paper);
        }
        list.paper.map(|p| self.ink(self.read_paper.unwrap_or(p)))
    }

    /// The on-screen colour for a document colour (see [`PaintOptions::dark`], [`PaintOptions::remap`]).
    pub fn ink(&self, c: Rgb) -> Rgb {
        let c = self.swapped(c);
        if let Some((text, paper)) = self.forced {
            let t = c.luma() / 255.0;
            let mix = |a: u8, b: u8| {
                (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            return Rgb(
                mix(text.0, paper.0),
                mix(text.1, paper.1),
                mix(text.2, paper.2),
            );
        }
        if !self.dark {
            return c;
        }
        // Invert, then lift the blacks to the paper grey so the page isn't a black hole.
        let Rgb(r, g, b) = invert_lightness(c);
        let p = self.dark_paper as u32;
        let lift = |v: u8| (p + v as u32 * (255 - p) / 255).min(255) as u8;
        Rgb(lift(r), lift(g), lift(b))
    }

    /// The on-screen colour for a text background (highlight, character shading). A dark page
    /// dims it toward black, keeping its hue, instead of inverting it: inverting leaves bright
    /// hues such as yellow bright, so the white text on them can't be read (#1252). Every
    /// colour lands dark enough for white text (WCAG contrast ≥ 4.5); yellow turns a dim olive.
    pub fn ink_bg(&self, c: Rgb) -> Rgb {
        if let Some((_, paper)) = self.forced {
            return paper;
        }
        let c = self.swapped(c);
        if !self.dark {
            return c;
        }
        let f = |v: u8| {
            (DARK_TEXT_BG_FLOOR as u32 + v as u32 * DARK_TEXT_BG_SPAN as u32 / 255).min(255) as u8
        };
        Rgb(f(c.0), f(c.1), f(c.2))
    }

    /// `c` as [`PaintOptions::remap`] paints it, or itself.
    fn swapped(&self, c: Rgb) -> Rgb {
        self.remap
            .iter()
            .find(|(from, _)| *from == c)
            .map_or(c, |&(_, to)| to)
    }

    /// The on-screen colour for text (or its underline) drawn on the text background `bg`, if
    /// any. A dark page dims those backgrounds ([`PaintOptions::ink_bg`]), so the text takes the
    /// lighter of its colour and its inverted colour (black, explicit or Automatic, turns white;
    /// Automatic white on a dark highlight stays white), and white if that still falls short of
    /// 4.5:1 against the dimmed background (pure blue or red on a dim olive). White always
    /// reaches it: no dimmed background is lighter than #4A4A4A.
    pub fn ink_text(&self, c: Rgb, bg: Option<Rgb>) -> Rgb {
        if let Some((text, _)) = self.forced {
            return text;
        }
        let inked = self.ink(c);
        let Some(bg) = bg.filter(|_| self.dark) else {
            return inked;
        };
        let lighter = if c.luma() > inked.luma() { c } else { inked };
        if contrast(lighter, self.ink_bg(bg)) >= 4.5 {
            lighter
        } else {
            Rgb::WHITE
        }
    }
}

// The dim assumes the default dark paper grey (`DARK_PAPER`; the app never sets another
// `dark_paper`): the backgrounds stay close to it and under #4A4A4A, so white text on them
// reaches 4.5:1. Revisit both if the paper grey becomes configurable.
/// Darkest channel of a text background on a dark page ([`PaintOptions::ink_bg`]).
const DARK_TEXT_BG_FLOOR: u8 = 0x10;
/// How far a full channel lifts a dark page's text background above the floor.
const DARK_TEXT_BG_SPAN: u8 = 0x3a;

/// WCAG 2 contrast ratio between two sRGB colours (1 to 21).
fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Invert HSL lightness, keeping hue and saturation: shifting every channel by
/// `255 - max - min` maps the lightest channel to `255 - min` and the darkest to `255 - max`.
pub fn invert_lightness(c: Rgb) -> Rgb {
    let (r, g, b) = (c.0 as i32, c.1 as i32, c.2 as i32);
    let d = 255 - r.max(g).max(b) - r.min(g).min(b);
    let f = |v: i32| (v + d).clamp(0, 255) as u8;
    Rgb(f(r), f(g), f(b))
}

impl Default for PaintOptions {
    fn default() -> Self {
        PaintOptions {
            mark_color: Rgb(0x2b, 0x57, 0x9a),
            text_darkening: false,
            dark: false,
            dark_paper: DARK_PAPER,
            read_paper: None,
            greek_below_px: 0.0,
            forced: None,
            remap: &[],
        }
    }
}

/// Paint `list` whole at `scale` pixels per point.
pub fn render_list(
    list: &DisplayList,
    media: &dyn Media,
    scale: f32,
    opts: &PaintOptions,
) -> Rendered {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (w, h) = list.pixels(scale);
    render_list_region(list, media, w, h, Affine::scale(scale as f64), opts)
}

/// Paint `list` into a `w`×`h` raster with `view` (surface points → pixels).
pub fn render_list_region(
    list: &DisplayList,
    media: &dyn Media,
    w: u32,
    h: u32,
    view: Affine,
    opts: &PaintOptions,
) -> Rendered {
    render_region_capped(list, media, w, h, view, opts, ew_geom::MAX_RASTER_PIXELS)
}

/// [`render_list_region`] with an explicit pixel cap (a small one in tests).
fn render_region_capped(
    list: &DisplayList,
    media: &dyn Media,
    w: u32,
    h: u32,
    view: Affine,
    opts: &PaintOptions,
    max_pixels: u64,
) -> Rendered {
    let (w, h) = (w.clamp(1, MAX_SIDE), h.clamp(1, MAX_SIDE));
    let (cw, ch) = ew_geom::fit_pixels(w, h, max_pixels);
    // Over the cap the whole picture is drawn smaller, not cropped.
    let view = if (cw, ch) == (w, h) {
        view
    } else {
        Affine::scale_non_uniform(cw as f64 / w as f64, ch as f64 / h as f64) * view
    };
    let (w16, h16) = (cw as u16, ch as u16);
    let mut ctx = context_pool::CONTEXTS.take(w16, h16);
    paint_list(
        &mut ctx,
        list,
        media,
        view,
        opts,
        kurbo::Rect::new(0.0, 0.0, f64::from(w16), f64::from(h16)),
    );
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    context_pool::CONTEXTS.give_back(ctx);
    Rendered {
        width: w16 as u32,
        height: h16 as u32,
        pixels,
    }
}

/// Paints `list` onto `ctx`: every draw of the CPU and the GPU path goes through here.
/// Paint `list` on `ctx` with `view` for raster pixels `area` (whole pixels; the rest of the raster is left as it comes out): the
/// paper over it, then each layer's items that may reach it, a faded or blended layer composited as one picture so its
/// overlaps don't darken. Backdrop layers are left out under a reading paper.
pub fn paint_list(
    ctx: &mut dyn Canvas,
    list: &DisplayList,
    media: &dyn Media,
    view: Affine,
    opts: &PaintOptions,
    area: kurbo::Rect,
) {
    effects::new_raster();
    ctx.set_transform(Affine::IDENTITY);
    if let Some(paper) = opts.paper_for(list) {
        ctx.set_paint(color(paper, 1.0).into());
        ctx.fill_rect(&area);
    }
    let visible = view.inverse().transform_rect_bbox(area).inflate(40.0, 40.0);
    for layer in list.layers() {
        if layer.backdrop && opts.read_paper.is_some() {
            continue;
        }
        let faded = layer.opacity < 1.0 && !layer.items.is_empty();
        let blended = layer.blend != Blend::Normal && !layer.items.is_empty();
        if blended {
            ctx.push_layer(
                None,
                Some(vector::blend_mode(layer.blend)),
                Some(layer.opacity.clamp(0.0, 1.0)),
            );
        } else if faded {
            ctx.push_opacity_layer(layer.opacity);
        }
        for it in &layer.items {
            draw(ctx, media, it, view, &visible, opts);
        }
        if faded || blended {
            ctx.pop_layer();
        }
    }
}

/// The on-screen colour behind surface point (`x`, `y`): the paper, then any shading,
/// highlight or filled shape drawn over that point, blended in drawing order. Text,
/// pictures and turned or rotated content are left out. The caret takes its colour from this
/// so it shows against whatever lies behind it (#299).
pub fn background_at(list: &DisplayList, opts: &PaintOptions, x: f32, y: f32) -> Rgb {
    let paper = opts.paper_for(list).unwrap_or(Rgb::WHITE);
    if !(x.is_finite() && y.is_finite()) {
        return paper;
    }
    let mut bg = [paper.0 as f32, paper.1 as f32, paper.2 as f32];
    for layer in list.layers().iter().filter(|l| !l.backdrop) {
        // A faded layer: its own colour there, blended in at its opacity.
        let mut over = bg;
        blend_backgrounds(&layer.items, ew_geom::Point::new(x, y), opts, &mut over, 0);
        for (v, n) in bg.iter_mut().zip(over) {
            *v += (n - *v) * layer.opacity;
        }
    }
    let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    Rgb(c(bg[0]), c(bg[1]), c(bg[2]))
}

fn blend_backgrounds(
    items: &[Draw],
    p: ew_geom::Point,
    opts: &PaintOptions,
    bg: &mut [f32; 3],
    depth: u32,
) {
    if depth > 16 {
        return;
    }
    for it in items {
        let (color, alpha) = match it {
            Draw::Fill {
                rect, color, alpha, ..
            } if rect.contains(p) => (*color, *alpha),
            // The shape's own outline (an ellipse's corners are not inside it), in its fill's
            // colour and opacity there (#1500: gradients and transparency).
            Draw::Shape {
                rect,
                kind,
                fill: Some(fill),
                corner,
                ..
            } if *kind != ShapeKind::Line && rect.contains(p) && {
                let r = kurbo::Rect::new(
                    rect.x as f64,
                    rect.y as f64,
                    rect.right() as f64,
                    rect.bottom() as f64,
                );
                kurbo::Shape::contains(
                    &shape_path(*kind, r, *corner),
                    kurbo::Point::new(p.x as f64, p.y as f64),
                )
            } =>
            {
                fill.at(p.x, p.y)
            }
            Draw::Clip { rect, items, .. } if rect.contains(p) => {
                blend_backgrounds(items, p, opts, bg, depth + 1);
                continue;
            }
            Draw::Figure { draws, .. } => {
                blend_backgrounds(draws, p, opts, bg, depth + 1);
                continue;
            }
            _ => continue,
        };
        let a = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let c = opts.ink(color);
        for (v, n) in bg.iter_mut().zip([c.0, c.1, c.2]) {
            *v += (n as f32 - *v) * a;
        }
    }
}

/// One line of `text` in `face` at `size` points, black on white, in a `w`×`h` point raster at
/// `scale` pixels per point, starting `margin` points in with the capitals centred in `h`: a font
/// list entry. Not the face's ascent: a font with a tall one (Amiri Quran's is 1.8 em) put the
/// name below the row (#2570). Outlines come straight from the face, not the shared outline
/// cache, so a face read just for the preview leaves nothing behind once dropped (#848).
pub fn render_text_line(
    face: &ew_fonts::FontFace,
    text: &str,
    size: f32,
    w: f32,
    h: f32,
    margin: f32,
    scale: f32,
) -> Rendered {
    let fin = |v: f32, d: f32| if v.is_finite() && v >= 0.0 { v } else { d };
    let (size, w, h, margin) = (
        fin(size, 12.0).min(1000.0) as f64,
        fin(w, 1.0),
        fin(h, 1.0),
        fin(margin, 0.0).min(1000.0) as f64,
    );
    let scale = if scale.is_finite() && scale > 0.0 {
        scale.min(16.0)
    } else {
        1.0
    };
    let (pw, ph) = (
        ((w * scale).ceil() as u32).clamp(1, MAX_SIDE),
        ((h * scale).ceil() as u32).clamp(1, MAX_SIDE),
    );
    let (cw, ch) = ew_geom::fit_pixels(pw, ph, ew_geom::MAX_RASTER_PIXELS);
    let (w16, h16) = (cw as u16, ch as u16);
    let mut ctx = RenderContext::new_with(
        w16,
        h16,
        vello_cpu::RenderSettings {
            num_threads: 0,
            ..Default::default()
        },
    );
    ctx.set_transform(Affine::IDENTITY);
    ctx.set_paint(color(Rgb(255, 255, 255), 1.0));
    ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64));
    ctx.set_paint(color(Rgb(0, 0, 0), 1.0));
    let upem = if face.upem.is_finite() && face.upem > 0.0 {
        face.upem
    } else {
        1000.0
    };
    let k = size / upem;
    let view = Affine::scale_non_uniform(cw as f64 / pw as f64, ch as f64 / ph as f64)
        * Affine::scale(scale as f64);
    let cap = if face.cap_height.is_finite() {
        face.cap_height.clamp(upem * 0.3, upem)
    } else {
        upem * 0.7
    };
    let baseline = (h as f64 + cap * k) / 2.0;
    let mut x = margin;
    let colour = face.has_color_glyphs();
    for g in ew_fonts::shape(face, text, &[], |c| c) {
        let at = view
            * Affine::translate((x + g.x_offset as f64 * k, baseline - g.y_offset as f64 * k))
            * Affine::scale(k);
        if colour && let Some(d) = color_glyph::drawable(face, g.gid, size * scale as f64, false) {
            color_glyph::draw(&mut ctx, &d, at, upem, color(Rgb(0, 0, 0), 1.0), 1.0);
            ctx.set_paint(color(Rgb(0, 0, 0), 1.0));
        } else {
            ctx.set_transform(at);
            ctx.fill_path(&face.glyph_outline(g.gid));
        }
        x += g.x_advance as f64 * k;
        if x > w as f64 {
            break;
        }
    }
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    Rendered {
        width: w16 as u32,
        height: h16 as u32,
        pixels,
    }
}

/// How far, in device pixels, macOS-style font smoothing pushes each side of a glyph outline out
/// at `ppem` device pixels per em. Values from Pathfinder (MIT/Apache-2.0), which measured them
/// against macOS: 1.21% of the pixel size horizontally and 1.25 times that vertically, each
/// capped at 0.3 px, and no darkening past 72 px per em. We stroke the outline, which grows it
/// evenly, so this is the mean of the two.
pub fn stem_darkening(ppem: f64) -> f64 {
    const FACTOR: [f64; 2] = [0.0121, 0.0121 * 1.25];
    const MAX_PX: f64 = 0.3;
    const MAX_PPEM: f64 = 72.0;
    if !ppem.is_finite() || ppem <= 0.0 || ppem > MAX_PPEM {
        return 0.0;
    }
    FACTOR.iter().map(|f| (ppem * f).min(MAX_PX)).sum::<f64>() / 2.0
}

/// A wavy line from `(x0, y0)` to `(x1, y1)`; at most 20 000 units long, so a huge extent can't make it endless.
fn wave_path(x0: f64, y0: f64, x1: f64, y1: f64, amp: f64) -> BezPath {
    let mut p = BezPath::new();
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt();
    if !len.is_finite() || len < 1e-3 {
        return p;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let step = amp * 2.0;
    p.move_to((x0, y0));
    // Past about 1e16 a step no longer changes coordinates: stop instead of pushing curves forever.
    if x0 + ux * step == x0 && y0 + uy * step == y0 {
        return p;
    }
    let mut t = 0.0;
    let mut up = true;
    while t < len && t < 20_000.0 {
        let nt = (t + step).min(len);
        if nt <= t {
            break;
        }
        let mid_t = (t + nt) / 2.0;
        let sign = if up { -1.0 } else { 1.0 };
        let cx = x0 + ux * mid_t + nx * amp * sign;
        let cy = y0 + uy * mid_t + ny * amp * sign;
        let ex = x0 + ux * nt;
        let ey = y0 + uy * nt;
        p.quad_to((cx, cy), (ex, ey));
        t = nt;
        up = !up;
    }
    p
}

/// Most pieces one dashed stroke may be cut into; past it the stroke is drawn solid. kurbo's dash
/// iterator makes no progress along a segment when a dash is too small next to it (it never ends),
/// and every piece is more stroke to build.
const MAX_DASH_PIECES: f64 = 100_000.0;

/// `dashes` to stroke a path at most `len` long with, or none (solid) when they can't be drawn: a
/// negative or non-finite length, a pattern that adds up to nothing, or more than
/// [`MAX_DASH_PIECES`] pieces along the path.
fn safe_dashes(dashes: impl IntoIterator<Item = f64>, len: f64) -> Vec<f64> {
    let d: Vec<f64> = dashes
        .into_iter()
        .take(MAX_DASH_PIECES as usize + 1)
        .collect();
    let period: f64 = d.iter().sum();
    let ok = d.iter().all(|v| v.is_finite() && *v >= 0.0)
        && period > 0.0
        && period.is_finite()
        && len.is_finite();
    // Each repeat of the pattern is up to `d.len()` pieces; a partial repeat at each end counts too.
    if ok && (len / period + 2.0) * d.len() as f64 <= MAX_DASH_PIECES {
        d
    } else {
        Vec::new()
    }
}

/// An upper bound on `path`'s length: its control polygon's (a curve is no longer than it).
fn path_len_bound(path: &BezPath) -> f64 {
    let (mut len, mut at, mut start) = (0.0, kurbo::Point::ZERO, kurbo::Point::ZERO);
    for el in path.elements() {
        let pts: &[kurbo::Point] = match el {
            kurbo::PathEl::MoveTo(p) => {
                (at, start) = (*p, *p);
                continue;
            }
            kurbo::PathEl::LineTo(p) => std::slice::from_ref(p),
            kurbo::PathEl::QuadTo(a, b) => &[*a, *b],
            kurbo::PathEl::CurveTo(a, b, c) => &[*a, *b, *c],
            kurbo::PathEl::ClosePath => std::slice::from_ref(&start),
        };
        for p in pts {
            len += at.distance(*p);
            at = *p;
        }
    }
    len
}

/// Where and how a display item is rasterized: `view` maps its current point coordinates to
/// pixels, and `visible` is a culling area in those point coordinates.
struct Frame<'a> {
    media: &'a dyn Media,
    opts: &'a PaintOptions,
    view: Affine,
    visible: &'a kurbo::Rect,
}

/// The rectangle in kurbo's terms.
fn kurbo_rect(rect: &ew_geom::Rect) -> kurbo::Rect {
    kurbo::Rect::new(
        rect.x as f64,
        rect.y as f64,
        rect.right() as f64,
        rect.bottom() as f64,
    )
}

/// Rasterize one display item with `view` mapping its current point coordinates to pixels.
/// `visible` is a culling area in those point coordinates; nested clips intersect it and turns
/// transform it into the child's coordinates. Shape and path strokes apply their stored caps,
/// while ink uses its tool's round ends and joins.
fn draw(
    ctx: &mut dyn Canvas,
    media: &dyn Media,
    it: &Draw,
    view: Affine,
    visible: &kurbo::Rect,
    opts: &PaintOptions,
) {
    let fr = Frame {
        media,
        opts,
        view,
        visible,
    };
    match it {
        Draw::Figure { draws, .. } => {
            for d in draws {
                draw(ctx, media, d, view, visible, opts);
            }
        }
        Draw::Fill { .. } => draw_fill(ctx, &fr, it),
        Draw::Line { .. } => draw_line(ctx, &fr, it),
        Draw::Glyphs { .. } => draw_glyphs(ctx, &fr, it),
        Draw::Mark { .. } => draw_mark(ctx, &fr, it),
        Draw::MarkText { .. } => draw_mark_text(ctx, &fr, it),
        Draw::Image { .. } => draw_image(ctx, &fr, it),
        Draw::Path { .. } => draw_path(ctx, &fr, it),
        Draw::Art { .. } => draw_art(ctx, &fr, it),
        Draw::Ink { .. } => draw_ink(ctx, &fr, it),
        Draw::Shape { .. } => draw_shape(ctx, &fr, it),
        Draw::Vector(v) => vector::draw_vector_path(ctx, &fr, v),
        Draw::Group(g) => vector::draw_group(ctx, &fr, g),
        Draw::Clip { rect, items, path } => {
            let r = kurbo_rect(rect);
            if !r.is_finite() || !r.overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            // EasyWriter: a picture cropped to a shape clips to its outline, which lies inside `rect`.
            ctx.push_clip_layer(&if path.is_empty() {
                r.to_path(0.1)
            } else {
                seg_path(path)
            });
            let local = r.intersect(*visible);
            for it in items {
                draw(ctx, media, it, view, &local, opts);
            }
            ctx.pop_layer();
        }
        Draw::Turned { x, y, turn, items } => {
            let m = Affine::new(Draw::turn_matrix(*turn, *x, *y).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                draw(ctx, media, it, view * m, &local, opts);
            }
        }
        Draw::Rotated {
            cx,
            cy,
            spin,
            items,
        } => {
            let m = Affine::new(spin.matrix(*cx, *cy).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                draw(ctx, media, it, view * m, &local, opts);
            }
        }
    }
}

fn draw_fill(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Fill {
        rect,
        color: c,
        alpha,
        text_bg,
    } = it
    else {
        return;
    };
    let r = kurbo_rect(rect);
    if !r.overlaps(*fr.visible) {
        return;
    }
    ctx.set_transform(fr.view);
    ctx.set_paint(
        color(
            if *text_bg {
                fr.opts.ink_bg(*c)
            } else {
                fr.opts.ink(*c)
            },
            *alpha,
        )
        .into(),
    );
    ctx.fill_rect(&r);
}

fn draw_line(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Line {
        x0,
        y0,
        x1,
        y1,
        width,
        color: c,
        stroke,
        alpha,
        text_bg,
    } = it
    else {
        return;
    };
    ctx.set_paint(color(fr.opts.ink_text(*c, *text_bg), *alpha).into());
    let w = f64::from(*width);
    let (a, b) = (
        Point::new(f64::from(*x0), f64::from(*y0)),
        Point::new(f64::from(*x1), f64::from(*y1)),
    );
    let (a, b) = if *stroke == Stroke::ScreenDashed {
        ctx.set_transform(Affine::IDENTITY);
        on_device_pixels(fr.view, a, b)
    } else {
        ctx.set_transform(fr.view);
        (a, b)
    };
    let (x0, y0, x1, y1) = (a.x, a.y, b.x, b.y);
    // Flat ends, like the PDF export and Word: a round cap sticks half the width out past
    // every end, blobbing over the neighbouring border at a table's corners (#2892). Wavy
    // underlines keep round ends, as the PDF draws them.
    let mut st = kurbo::Stroke::new(w).with_caps(kurbo::Cap::Butt);
    if let Some(d) = stroke.dashes() {
        st = st.with_dashes(
            0.0,
            safe_dashes(
                d.iter().map(|k| f64::from(*k) * w),
                (x1 - x0).hypot(y1 - y0),
            ),
        );
    }
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt().max(1e-3);
    match *stroke {
        Stroke::Wave => {
            let amp = (w * 1.2).max(0.8);
            ctx.set_stroke(kurbo::Stroke::new(w * 0.8));
            ctx.stroke_path(&wave_path(x0, y0, x1, y1, amp));
        }
        // Three thin lines, spaced as a double's, across the line's direction (so a vertical
        // border's lines stand side by side).
        Stroke::Triple => {
            let (nx, ny) = (-dy / len * w * 1.8, dx / len * w * 1.8);
            ctx.set_stroke(kurbo::Stroke::new(w * 0.6));
            for k in [-1.0, 0.0, 1.0] {
                stroke_segment(ctx, (x0, y0, x1, y1), (nx * k, ny * k));
            }
        }
        Stroke::Double => {
            let (nx, ny) = (-dy / len * w * 0.9, dx / len * w * 0.9);
            ctx.set_stroke(kurbo::Stroke::new(w * 0.6).with_caps(kurbo::Cap::Butt));
            stroke_segment(ctx, (x0, y0, x1, y1), (nx, ny));
            stroke_segment(ctx, (x0, y0, x1, y1), (-nx, -ny));
        }
        _ => {
            ctx.set_stroke(st);
            stroke_segment(ctx, (x0, y0, x1, y1), (0.0, 0.0));
        }
    }
}

/// The line from `a` to `b` in device pixels under `view`. A line along a pixel row or column moves onto the pixels on the right
/// of its direction of travel, beside the pixel edge nearest it, its ends onto pixel edges, so a one pixel line is one sharp row
/// that lies just inside a frame whose sides run clockwise.
fn on_device_pixels(view: Affine, a: Point, b: Point) -> (Point, Point) {
    /// Less than this far off a pixel row or column, in device px, a line runs along it.
    const ALONG: f64 = 1e-3;
    let (a, b) = (view * a, view * b);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dy.abs() < ALONG {
        let y = a.y.round() + 0.5 * dx.signum();
        (Point::new(a.x.round(), y), Point::new(b.x.round(), y))
    } else if dx.abs() < ALONG {
        let x = a.x.round() - 0.5 * dy.signum();
        (Point::new(x, a.y.round()), Point::new(x, b.y.round()))
    } else {
        (a, b)
    }
}

/// Stroke the line from (`x0`, `y0`) to (`x1`, `y1`), moved by (`ox`, `oy`).
fn stroke_segment(
    ctx: &mut dyn Canvas,
    (x0, y0, x1, y1): (f64, f64, f64, f64),
    (ox, oy): (f64, f64),
) {
    let mut p = BezPath::new();
    p.move_to((x0 + ox, y0 + oy));
    p.line_to((x1 + ox, y1 + oy));
    ctx.stroke_path(&p);
}

fn draw_glyphs(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Glyphs {
        face,
        size,
        glyphs,
        color: c,
        alpha,
        synth_bold,
        synth_italic,
        text_bg,
        x_scale,
        ..
    } = it
    else {
        return;
    };
    // Invisible glyphs (WordArt letters are drawn from their outlines) carry text only.
    if *alpha <= 0.0 {
        return;
    }
    let (view, visible, opts) = (fr.view, fr.visible, fr.opts);
    let db = FontDb::global();
    let k = *size as f64 / face.upem.max(1.0);
    ctx.set_paint(color(opts.ink_text(*c, *text_bg), *alpha).into());
    let skew = if *synth_italic {
        Affine::new([1.0, 0.0, -0.21, 1.0, 0.0, 0.0])
    } else {
        Affine::IDENTITY
    };
    // Scaled letters (`w:w`): each glyph stretched across from its pen position.
    let sx = if x_scale.is_finite() && *x_scale > 0.0 {
        f64::from(*x_scale)
    } else {
        1.0
    };
    let skew = Affine::scale_non_uniform(sx, 1.0) * skew;
    // Outline strokes, in font units: synthetic bold, then on-screen stem darkening (a
    // stroke grows the outline by half its width on each side). Darkening is skipped for
    // translucent text, where the stroke overlapping the fill would show as a darker rim.
    let px_per_pt = view.determinant().abs().sqrt();
    if f64::from(*size) * px_per_pt < f64::from(opts.greek_below_px) {
        greek(ctx, fr, it);
        return;
    }
    let darken_px = if opts.text_darkening && *alpha >= 1.0 {
        stem_darkening(*size as f64 * px_per_pt)
    } else {
        0.0
    };
    let darken = if darken_px > 0.0 && k * px_per_pt > 0.0 {
        2.0 * darken_px / (k * px_per_pt)
    } else {
        0.0
    };
    let outline_stroke = if *synth_bold { face.upem * 0.03 } else { 0.0 } + darken;
    if outline_stroke > 0.0 {
        let join = if darken > 0.0 {
            kurbo::Join::Round
        } else {
            kurbo::Join::Miter
        };
        ctx.set_stroke(kurbo::Stroke::new(outline_stroke).with_join(join));
    }
    // Emoji and other colour glyphs (#1269) are drawn from the font's colour data.
    let colour = face.has_color_glyphs();
    let ppem = *size as f64 * px_per_pt;
    let reach = 3.0 * f64::from(*size) * sx.max(1.0);
    for (gid, x, y) in glyphs {
        let (gx, gy) = (*x as f64, *y as f64);
        // Written so a NaN position is skipped too. The reach grows with the size, so a tile shows the part of a large
        // glyph whose pen or baseline lies outside it (a tile's area is far smaller than a page's). Up and down it is the
        // reach `bounds` gives a run (3 sizes over the baseline, 2 under), which damage already counts on: the 200 pt floor
        // below, kept from whole-page culling, had a band of a few rows (tile.rs `repaint_tile`) flatten 15 lines of glyphs
        // under it for nothing (engine-paint-damage).
        let near = gx >= visible.x0 - reach.max(100.0)
            && gx <= visible.x1 + reach
            && gy >= visible.y0 - reach
            && gy <= visible.y1 + reach;
        if !near {
            continue;
        }
        let view = snapped(view, gy);
        if colour && let Some(d) = color_glyph::drawable(face, *gid, ppem, true) {
            let at = view * Affine::translate((gx, gy)) * skew * Affine::scale(k);
            color_glyph::draw(ctx, &d, at, face.upem, color(opts.ink(*c), 1.0), *alpha);
            ctx.set_paint(color(opts.ink(*c), *alpha).into());
            continue;
        }
        let o = db.outline(face, *gid);
        if o.elements().is_empty() {
            continue;
        }
        ctx.set_transform(view * Affine::translate((gx, gy)) * skew * Affine::scale(k));
        ctx.fill_path(&o);
        if outline_stroke > 0.0 {
            ctx.stroke_path(&o);
        }
    }
}

/// `view` moved up or down by under half a device pixel so that a baseline at `y` (item points) lies on a whole device row, when
/// the view keeps rows level. A glyph's pixels then depend on its row and not on the fraction of a pixel its line sits at,
/// so a line that moved by a whole number of rows is its old pixels moved (list.rs `moves`, engine-paint-damage). Every tile
/// rounds the same row: a tile's origin is a whole number of pixels.
fn snapped(view: Affine, y: f64) -> Affine {
    let [_, b, _, d, _, f] = view.as_coeffs();
    let row = d * y + f;
    if b != 0.0 || !row.is_finite() {
        view
    } else {
        Affine::translate((0.0, row.round() - row)) * view
    }
}

/// A glyph run too small to read on screen, as a bar on its line: from its first pen position to past its last, over the
/// x-height, in its colour at a third of its opacity (it reads as grey).
fn greek(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Glyphs {
        size,
        glyphs,
        color: c,
        alpha,
        text_bg,
        x_scale,
        ..
    } = it
    else {
        return;
    };
    let ok = |v: f32| v.is_finite() && v.abs() < 1e7;
    let (Some(first), Some(last)) = (
        glyphs.iter().find(|g| ok(g.1) && ok(g.2)),
        glyphs.iter().rev().find(|g| ok(g.1) && ok(g.2)),
    ) else {
        return;
    };
    let s = f64::from(*size);
    let end = f64::from(last.1)
        + s * 0.5
            * f64::from(if x_scale.is_finite() && *x_scale > 0.0 {
                *x_scale
            } else {
                1.0
            });
    let bar = kurbo::Rect::new(
        f64::from(first.1),
        f64::from(first.2) - s * 0.45,
        end,
        f64::from(first.2),
    );
    if !bar.overlaps(*fr.visible) {
        return;
    }
    ctx.set_transform(snapped(fr.view, f64::from(first.2)));
    ctx.set_paint(color(fr.opts.ink_text(*c, *text_bg), alpha / 3.0).into());
    ctx.fill_rect(&bar);
}

fn draw_mark(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Mark {
        x,
        baseline,
        size,
        ch,
        color: mark,
    } = it
    else {
        return;
    };
    let face = ew_fonts::word::resolve("Source Sans 3", false, false).face;
    let gid = face.glyph_for(*ch);
    let face = if gid == 0 {
        match FontDb::global().fallback_for(*ch, face.id()) {
            Some(f) => ew_fonts::FaceRef::of(&f),
            None => return,
        }
    } else {
        face
    };
    let gid = face.glyph_for(*ch);
    let o = FontDb::global().outline(&face, gid);
    let k = *size as f64 / face.upem.max(1.0);
    ctx.set_paint(color(fr.opts.ink(mark.unwrap_or(fr.opts.mark_color)), 0.9).into());
    ctx.set_transform(
        fr.view * Affine::translate((*x as f64, *baseline as f64)) * Affine::scale(k),
    );
    ctx.fill_path(&o);
}

fn draw_mark_text(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::MarkText {
        x,
        baseline,
        size,
        text,
    } = it
    else {
        return;
    };
    let base_face = ew_fonts::word::resolve("Source Sans 3", false, false).face;
    ctx.set_paint(color(fr.opts.ink(fr.opts.mark_color), 0.9).into());
    let mut gx = *x as f64;
    for ch in text.chars() {
        let mut face = base_face;
        if face.glyph_for(ch) == 0
            && let Some(f) = FontDb::global().fallback_for(ch, face.id())
        {
            face = ew_fonts::FaceRef::of(&f);
        }
        let gid = face.glyph_for(ch);
        let k = *size as f64 / face.upem.max(1.0);
        let o = FontDb::global().outline(&face, gid);
        ctx.set_transform(fr.view * Affine::translate((gx, *baseline as f64)) * Affine::scale(k));
        ctx.fill_path(&o);
        gx += face.advance(gid) * k;
    }
}

fn draw_image(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Image {
        rect,
        media: key,
        crop,
        alpha,
        ..
    } = it
    else {
        return;
    };
    let (media, view) = (fr.media, fr.view);
    let r = kurbo_rect(rect);
    if !r.overlaps(*fr.visible) {
        return;
    }
    if let Some(v) = vector_for(media, key) {
        draw_vector(ctx, &v, &r, crop, *alpha, view);
        return;
    }
    let Some(pm) = pixmap_for(media, key) else {
        ctx.set_transform(view);
        ctx.set_paint(color(fr.opts.ink(Rgb(0xd0, 0xd0, 0xd0)), 1.0).into());
        ctx.fill_rect(&r);
        return;
    };
    let (pw, ph) = (pm.width().max(1) as f64, pm.height().max(1) as f64);
    let [cl, ct, vis_w, vis_h] = ew_metafile::crop_window(*crop);
    let sx = r.width() / (pw * vis_w);
    let sy = r.height() / (ph * vis_h);
    ctx.set_transform(view);
    // vello_cpu panics on image paints with sampler alpha != 1, so fade through a layer.
    let alpha = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let faded = alpha < 1.0;
    if faded {
        ctx.push_opacity_layer(alpha);
    }
    let image = ctx.image_source(&pm);
    ctx.set_paint(
        vello_cpu::Image {
            image,
            sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium),
        }
        .into(),
    );
    ctx.set_paint_transform(
        Affine::translate((r.x0 - cl * pw * sx, r.y0 - ct * ph * sy))
            * Affine::scale_non_uniform(sx, sy),
    );
    ctx.fill_rect(&r);
    ctx.reset_paint_transform();
    if faded {
        ctx.pop_layer();
    }
}

fn draw_path(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Path {
        segs,
        fill,
        stroke,
        stroke_width,
        dash,
        cap,
    } = it
    else {
        return;
    };
    let path = seg_path(segs);
    if path.elements().is_empty() {
        return;
    }
    ctx.set_transform(fr.view);
    if let Some(f) = fill {
        set_paint(ctx, f, fr);
        ctx.fill_path(&path);
    }
    if let Some(s) = stroke {
        // Width 0 (or none) is a hairline.
        let w = if stroke_width.is_finite() && *stroke_width > 0.0 {
            stroke_width.clamp(0.25, 200.0)
        } else {
            0.75
        };
        ctx.set_paint(color(fr.opts.ink(*s), 1.0).into());
        ctx.set_stroke(
            kurbo::Stroke::new(w as f64)
                .with_caps(screen_cap(*cap))
                .with_dashes(
                    0.0,
                    safe_dashes(dash.iter().map(|v| f64::from(*v)), path_len_bound(&path)),
                ),
        );
        ctx.stroke_path(&path);
    }
}

fn draw_art(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Art {
        path,
        fx,
        color: c,
        alpha,
        text_bg,
    } = it
    else {
        return;
    };
    let Some(b) = art::path_box(path) else { return };
    if !b.inflate(200.0, 200.0).overlaps(*fr.visible) {
        return;
    }
    ctx.set_transform(fr.view);
    // The context's own pixels: a tile's, or the whole page's.
    let pixels = kurbo::Rect::new(0.0, 0.0, f64::from(ctx.width()), f64::from(ctx.height()));
    for l in art::art_layers(path, fx, *c, *alpha) {
        // Each layer culled by its own reach (a stroke's round joins and caps add half its width) against the pixels, not the
        // item's 200 pt test round the 40 pt margin: stroking a glow's dozen bands of a heading for every tile in that reach
        // made a page of text effects cost several times its tiles' share (engine-view's 200 % scroll).
        let reach = l
            .stroke
            .map_or(0.0, |w| f64::from(w.clamp(0.1, 400.0)) / 2.0)
            + 1.0;
        if !fr
            .view
            .transform_rect_bbox(l.path.bounding_box().inflate(reach, reach))
            .overlaps(pixels)
        {
            continue;
        }
        // The letters read against their highlight like plain text (#1252); shadows don't.
        let ink = |c: Rgb| {
            if l.letters {
                fr.opts.ink_text(c, *text_bg)
            } else {
                fr.opts.ink(c)
            }
        };
        set_paint_inked(ctx, &l.paint, ink);
        match l.stroke {
            Some(w) => {
                ctx.set_stroke(
                    kurbo::Stroke::new(f64::from(w.clamp(0.1, 400.0)))
                        .with_join(kurbo::Join::Round),
                );
                ctx.stroke_path(&l.path);
            }
            None => ctx.fill_path(&l.path),
        }
    }
}

fn draw_ink(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Ink {
        pts,
        color: c,
        width,
        alpha,
    } = it
    else {
        return;
    };
    let Some(path) = ink_path(pts) else { return };
    if !path
        .bounding_box()
        .inflate(*width as f64, *width as f64)
        .overlaps(*fr.visible)
    {
        return;
    }
    ctx.set_transform(fr.view);
    ctx.set_paint(color(fr.opts.ink(*c), *alpha).into());
    let w = if width.is_finite() {
        width.clamp(0.25, 200.0)
    } else {
        1.0
    };
    ctx.set_stroke(
        kurbo::Stroke::new(w as f64)
            .with_caps(kurbo::Cap::Round)
            .with_join(kurbo::Join::Round),
    );
    ctx.stroke_path(&path);
}

/// A shape's outline and how it is painted, for its shadow, glow and soft edges. `reach`: how far its outline reaches
/// outside its path, `None` when it has none.
struct ShapeGeom {
    r: kurbo::Rect,
    kind: ShapeKind,
    corner: Option<u32>,
    can_fill: bool,
    reach: Option<f64>,
}

/// A shape's shadow and glow, behind it: bands of its silhouette grown by `g` points and moved
/// by `d`, in the current paint. An unfilled shape's band is its outline, `2 × reach` wide, grown by `2g`.
fn shape_shadow_and_glow(
    ctx: &mut dyn Canvas,
    fr: &Frame,
    geom: &ShapeGeom,
    fx: &ew_doc::effects::ShapeEffects,
) {
    let r = geom.r;
    let reach = geom.reach.unwrap_or(0.0);
    let silhouette = |ctx: &mut dyn Canvas, g: f32, d: kurbo::Vec2| {
        let g = g as f64;
        if geom.can_fill {
            let grow = g + reach;
            let rr = r.inflate(grow, grow) + d;
            if rr.width() > 0.0 && rr.height() > 0.0 {
                ctx.fill_path(&shape_path(geom.kind, rr, geom.corner));
            }
        } else if 2.0 * (reach + g) > 0.05 {
            ctx.set_stroke(kurbo::Stroke::new(2.0 * (reach + g)));
            ctx.stroke_path(&shape_path(geom.kind, r + d, geom.corner));
        }
    };
    if let Some(sh) = fx.shadow {
        let (dx, dy) = sh.offset();
        for (g, a) in ew_doc::effects::bands(-sh.blur / 2.0, sh.blur / 2.0, sh.opacity()) {
            ctx.set_paint(color(fr.opts.ink(sh.color.resolved(ThemeScope::OFFICE)), a).into());
            silhouette(ctx, g, kurbo::Vec2::new(dx as f64, dy as f64));
        }
    }
    if let Some(gl) = fx.glow {
        for (g, a) in ew_doc::effects::bands(0.0, gl.size, gl.opacity()) {
            ctx.set_paint(color(fr.opts.ink(gl.color.resolved(ThemeScope::OFFICE)), a).into());
            silhouette(ctx, g, kurbo::Vec2::ZERO);
        }
    }
}

/// Soft edges: the fill fades out toward the outline (which fades with it).
fn shape_soft_edges(ctx: &mut dyn Canvas, fr: &Frame, geom: &ShapeGeom, (rad, f): (f32, &Paint)) {
    for (g, a) in ew_doc::effects::bands(-rad, 0.0, 1.0) {
        let rr = geom.r.inflate(g as f64, g as f64);
        if rr.width() > 0.0 && rr.height() > 0.0 {
            set_paint(ctx, &f.faded(a), fr);
            ctx.fill_path(&shape_path(geom.kind, rr, geom.corner));
        }
    }
}

fn draw_shape(ctx: &mut dyn Canvas, fr: &Frame, it: &Draw) {
    let Draw::Shape {
        rect,
        kind,
        fill,
        stroke,
        stroke_width,
        effects,
        corner,
        dash,
        cap,
        join,
        miter,
        outline_reach,
    } = it
    else {
        return;
    };
    let r = kurbo_rect(rect);
    let path = shape_path(*kind, r, *corner);
    ctx.set_transform(fr.view);
    let fx = effects.sanitized();
    let width = if stroke_width.is_finite() {
        stroke_width.clamp(0.25, 200.0)
    } else {
        0.75
    };
    let geom = ShapeGeom {
        r,
        kind: *kind,
        corner: *corner,
        can_fill: *kind != ShapeKind::Line && fill.is_some(),
        reach: match (outline_reach, stroke) {
            (Some(reach), _) => Some(f64::from(*reach)),
            (None, Some(_)) => Some(f64::from(width) / 2.0),
            (None, None) => None,
        },
    };
    if !fx.is_empty() && (geom.can_fill || geom.reach.is_some()) {
        shape_shadow_and_glow(ctx, fr, &geom, &fx);
    }
    if let (Some(rad), Some(f), true) = (fx.soft_edge, fill, geom.can_fill) {
        shape_soft_edges(
            ctx,
            fr,
            &geom,
            (rad.min(rect.w.min(rect.h) / 2.0).max(0.0), f),
        );
        return;
    }
    if let Some(f) = fill {
        set_paint(ctx, f, fr);
        ctx.fill_path(&path);
    }
    if let Some(s) = stroke {
        ctx.set_paint(color(fr.opts.ink(*s), 1.0).into());
        ctx.set_stroke(
            kurbo::Stroke::new(if stroke_width.is_nan() {
                0.25
            } else {
                stroke_width.clamp(0.25, 200.0)
            } as f64)
            .with_join(screen_join(*join))
            .with_miter_limit(if miter.is_finite() {
                f64::from(miter.clamp(1.0, 100.0))
            } else {
                4.0
            })
            .with_caps(screen_cap(*cap))
            .with_dashes(
                0.0,
                safe_dashes(dash.iter().map(|v| f64::from(*v)), path_len_bound(&path)),
            ),
        );
        ctx.stroke_path(&path);
    }
}

/// The line through an ink stroke's points (finite ones only); a single point is a dot.
fn ink_path(pts: &[(f32, f32)]) -> Option<BezPath> {
    let mut p = BezPath::new();
    let mut last = None;
    for &(x, y) in pts
        .iter()
        .filter(|(x, y)| x.is_finite() && y.is_finite() && x.abs() < 1e6 && y.abs() < 1e6)
    {
        let pt = (x as f64, y as f64);
        if last.is_none() {
            p.move_to(pt);
        } else {
            p.line_to(pt);
        }
        last = Some(pt);
    }
    // Only sanitized points reach the path: a tap is drawn at the one usable point.
    let only = last?;
    if p.elements().len() == 1 {
        // A tap: a zero-length line, which round caps draw as a dot.
        p.line_to(only);
    }
    Some(p)
}

/// The scene's join as the raster backend's, as a [`Pen`]'s is drawn.
fn screen_join(join: Join) -> kurbo::Join {
    match join {
        Join::Miter => kurbo::Join::Miter,
        Join::Round => kurbo::Join::Round,
        Join::Bevel => kurbo::Join::Bevel,
    }
}

/// Map the document cap to the raster backend without changing ink-tool stroke styles.
fn screen_cap(cap: ew_doc::connector::LineCap) -> kurbo::Cap {
    match cap {
        ew_doc::connector::LineCap::Flat => kurbo::Cap::Butt,
        ew_doc::connector::LineCap::Square => kurbo::Cap::Square,
        ew_doc::connector::LineCap::Round => kurbo::Cap::Round,
    }
}

/// The figure native `kind` is drawn as in `r`, its preset's definition (`ew_shape::kind_path`); `corner` is a rounded
/// rectangle's ([`ew_doc::connector::ShapeExtra::corner`]).
pub fn shape_path(kind: ShapeKind, r: kurbo::Rect, corner: Option<u32>) -> BezPath {
    ew_shape::kind_path(kind, r, corner)
}

/// Largest side of a group's picture for an output with no filters of its own (see [`render_group`]), pixels.
const MAX_GROUP_PX: f32 = 4096.0;

/// EasyWriter engine-gaps-pictures: group `g` painted with its effects at up to `scale` pixels a point (less when its picture
/// would pass [`MAX_GROUP_PX`] a side), for an output that has no filters of its own, such as a PDF: the picture and the area
/// it covers, in the points of the group's parent. None when it covers nothing.
pub fn render_group(
    g: &Group,
    media: &dyn Media,
    scale: f32,
    opts: &PaintOptions,
) -> Option<(Rendered, ew_geom::Rect)> {
    let b = hit::group_bounds(g)?;
    let (w, h) = (b.width() as f32, b.height() as f32);
    if !(w >= 0.5 && h >= 0.5 && w.is_finite() && h.is_finite()) {
        return None;
    }
    let scale = scale.min(MAX_GROUP_PX / w.max(h));
    let area = ew_geom::Rect::new(b.x0 as f32, b.y0 as f32, w, h);
    let list = DisplayList::new(
        b.x1 as f32,
        b.y1 as f32,
        None,
        vec![Layer::of(vec![Draw::Group(g.clone().into())])],
    );
    Some((render_list_area(&list, media, area, scale, opts), area))
}

/// Paint the surface `area` (points) of `list` at `scale` px/pt: previews and thumbnails.
pub fn render_list_area(
    list: &DisplayList,
    media: &dyn Media,
    area: ew_geom::Rect,
    scale: f32,
    opts: &PaintOptions,
) -> Rendered {
    let ew_geom::Rect { x, y, w, h } = area;
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let pw = ((w * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let ph = ((h * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let view = Affine::scale(scale as f64) * Affine::translate((-x as f64, -y as f64));
    render_list_region(list, media, pw, ph, view, opts)
}

/// Draw `items` (surface points) alone, on nothing, over the `area` (points) at `scale` px/pt:
/// no paper. A dragged object's preview.
pub fn render_items(
    items: &[Draw],
    media: &dyn Media,
    area: ew_geom::Rect,
    scale: f32,
    opts: &PaintOptions,
) -> Rendered {
    let ew_geom::Rect { x, y, w, h } = area;
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (pw, ph) = (
        ((w * scale).ceil() as u32).clamp(1, MAX_SIDE),
        ((h * scale).ceil() as u32).clamp(1, MAX_SIDE),
    );
    let (cw, ch) = ew_geom::fit_pixels(pw, ph, ew_geom::MAX_RASTER_PIXELS);
    let (w16, h16) = (cw as u16, ch as u16);
    let view = Affine::scale_non_uniform(cw as f64 / pw as f64, ch as f64 / ph as f64)
        * Affine::scale(scale as f64)
        * Affine::translate((-x as f64, -y as f64));
    let mut ctx = RenderContext::new_with(
        w16,
        h16,
        vello_cpu::RenderSettings {
            num_threads: 0,
            ..Default::default()
        },
    );
    let visible = view
        .inverse()
        .transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64))
        .inflate(40.0, 40.0);
    effects::new_raster();
    for it in items {
        draw(&mut ctx, media, it, view, &visible, opts);
    }
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    Rendered {
        width: w16 as u32,
        height: h16 as u32,
        pixels,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cache_tests;

#[cfg(test)]
mod scene_tests;

#[cfg(test)]
mod compose_tests;

#[cfg(test)]
mod svg_io_tests;
