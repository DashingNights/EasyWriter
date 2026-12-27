//! A group's effects: the group is drawn alone into a picture of its own (device pixels, single-threaded), the effects are
//! worked out on that picture's pixels, and the result is composited where the group stands. vello_cpu's own filters are
//! experimental and panic in its multi-threaded contexts, which native rendering uses, so the effects are done here, the
//! same in the worker and natively. Blurs are three box blurs (close to a Gaussian).

use std::cell::Cell;
use std::collections::VecDeque;

use vello_cpu::color::PremulRgba8;
use vello_cpu::kurbo::{self, Affine};
use vello_cpu::{Pixmap, RenderContext, peniko};

use crate::vector::{blend_mode, draw_cut, fill_rule, layered, render_pixmap};
use crate::{Blend, Canvas, Draw, Effect, Frame, Group, PaintOptions, draw};

/// Largest side of a group's offscreen picture; a larger one is drawn smaller and stretched.
const MAX_SIDE_PX: f64 = 4096.0;

/// Most bytes the effects pictures of one raster hold together: one picture `MAX_SIDE_PX` a side.
const RASTER_BYTES: u64 = 64 << 20;

/// The red channel's weight in [`Effect::Luma`]'s brightness (ITU-R BT.601's luma weights).
const LUMA_R: f64 = 0.299;
/// The green channel's weight in [`Effect::Luma`]'s brightness.
const LUMA_G: f64 = 0.587;
/// The blue channel's weight in [`Effect::Luma`]'s brightness.
const LUMA_B: f64 = 0.114;

thread_local! {
    /// The bytes of the effects pictures made so far for the raster this thread paints.
    static HELD: Cell<u64> = const { Cell::new(0) };
}

/// A raster starts on this thread: its effects pictures hold nothing yet.
pub(crate) fn new_raster() {
    HELD.set(0);
}

/// The bytes of the effects pictures made for the raster this thread painted last.
#[cfg(test)]
pub(crate) fn held() -> u64 {
    HELD.get()
}

/// A layer's draws with its design effects, bottom to top: each drop shadow ([`Effect::Shadow`]) as an effects-only
/// group of its own that holds `silhouette` and mixes by the blend beside it, `content` as given, each inner shadow
/// ([`Effect::InnerShadow`]) the same way over it, and `over` (a clipping container's strokes, which lie over its inner
/// shadows). Any other effect (a layer blur) goes on one group round all of that, and the blend beside it is not read.
/// So a shadow makes no picture of the layer, and a blend in `content` still mixes with what lies under it.
pub fn layer_draws(
    content: Vec<Draw>,
    over: Vec<Draw>,
    silhouette: Vec<Draw>,
    effects: &[(Effect, Blend)],
) -> Vec<Draw> {
    let silhouette = Draw::Group(Group::of(silhouette).into());
    let alone = |effect: Effect, blend: Blend| {
        Draw::Group(
            Group {
                blend,
                effects: vec![effect],
                effects_only: true,
                ..Group::of(vec![silhouette.clone()])
            }
            .into(),
        )
    };
    let (mut out, mut inner, mut whole) = (Vec::new(), Vec::new(), Vec::new());
    for &(effect, blend) in effects {
        match effect {
            Effect::Shadow { .. } => out.push(alone(effect, blend)),
            Effect::InnerShadow { .. } => inner.push(alone(effect, blend)),
            _ => whole.push(effect),
        }
    }
    out.extend(content);
    out.extend(inner);
    out.extend(over);
    if whole.is_empty() {
        return out;
    }
    vec![Draw::Group(
        Group {
            effects: whole,
            ..Group::of(out)
        }
        .into(),
    )]
}

/// One device pixel's size in points under `view`, inverted: device pixels a point (the mean axis scale).
pub(crate) fn px_per_pt(view: Affine) -> f64 {
    let c = view.as_coeffs();
    let s = (c[0].hypot(c[1]) + c[2].hypot(c[3])) / 2.0;
    if s.is_finite() && s > 1e-9 { s } else { 1.0 }
}

/// How far the effects reach past the group's content, in points, for content `h` points tall.
pub fn reach(effects: &[Effect], h: f64) -> f64 {
    let fin = |v: f32| {
        if v.is_finite() {
            f64::from(v).abs().min(1e4)
        } else {
            0.0
        }
    };
    effects
        .iter()
        .map(|e| match *e {
            Effect::Shadow {
                dx,
                dy,
                blur,
                spread,
                ..
            } => fin(dx).max(fin(dy)) + 3.0 * fin(blur) + fin(spread),
            Effect::Glow { radius, .. } => 3.0 * fin(radius),
            Effect::SoftEdge { .. } => 0.0,
            Effect::Blur { radius } => 3.0 * fin(radius),
            Effect::Reflection {
                gap, size, blur, ..
            } => fin(gap) + h * fin(size).min(1.0) + 3.0 * fin(blur),
            // Nothing outside, but the silhouette's surroundings are what it casts in from.
            Effect::InnerShadow {
                dx,
                dy,
                blur,
                spread,
                ..
            } => fin(dx).max(fin(dy)) + 3.0 * fin(blur) + fin(spread),
            Effect::Adjust(_) | Effect::Luma => 0.0,
        })
        .fold(0.0, f64::max)
}

/// Whether every effect lies under the group (shadow, glow, reflection), so the group can be drawn over them apart.
fn all_under(effects: &[Effect]) -> bool {
    effects.iter().all(|e| {
        matches!(
            e,
            Effect::Shadow { .. } | Effect::Glow { .. } | Effect::Reflection { .. }
        )
    })
}

/// `k` on the 1/512 grid, so the pictures of neighbouring tiles (512 device pixels apart) sample at the same phase.
fn on_grid(k: f64) -> f64 {
    (k * 512.0).floor().max(1.0) / 512.0
}

/// The resolution of a group's offscreen picture, in its pixels a device pixel, at `px` device pixels a point with the
/// effects reaching `far` device pixels round a raster `side` pixels a side (a tile's). Below 1 here only when every
/// effect lies under the group, which is then drawn over them at full resolution: when the effects are blurred wider
/// than 8 pixels (a coarser picture loses nothing a blur keeps) or reach so far that the picture would hold more than
/// four rasters' worth of pixels. Without it a tile's picture grew with the zoom squared: at 500 % a 100 pt blur made
/// every tile of its page render a 4,096 px square, about 3.7 s and 400 MB of wasm memory each (engine-zoom-tiles).
fn resolution(effects: &[Effect], px: f64, far: f64, side: f64) -> f64 {
    if !all_under(effects) {
        return 1.0;
    }
    let mut sigma = f64::INFINITY;
    for e in effects {
        let v = match *e {
            Effect::Shadow { blur, .. } | Effect::Reflection { blur, .. } => blur,
            Effect::Glow { radius, .. } => radius,
            _ => continue,
        };
        sigma = sigma.min(if v.is_finite() {
            (f64::from(v).abs() * px).min(1000.0) / 2.0
        } else {
            0.0
        });
    }
    on_grid((2.0 * side / (side + 2.0 * far)).min(8.0 / sigma).min(1.0))
}

/// `effects` with each shadow's offset, in the points of the frame `view` draws in, taken to the device's directions, still
/// in points at `px` device pixels a point: a group's shadow lies in its parent's frame, turned and mirrored with it, as a
/// [`crate::Draw::Shape`]'s does.
fn on_device(effects: &[Effect], view: Affine, px: f64) -> Vec<Effect> {
    let [a, b, c, d, _, _] = view.as_coeffs();
    effects
        .iter()
        .map(|e| match *e {
            Effect::Shadow {
                dx,
                dy,
                blur,
                color,
                alpha,
                spread,
                knock_out,
            } => {
                let (x, y) = (f64::from(dx), f64::from(dy));
                Effect::Shadow {
                    dx: ((a * x + c * y) / px) as f32,
                    dy: ((b * x + d * y) / px) as f32,
                    blur,
                    color,
                    alpha,
                    spread,
                    knock_out,
                }
            }
            other => other,
        })
        .collect()
}

pub(crate) fn draw_group_offscreen(ctx: &mut dyn Canvas, fr: &Frame, g: &Group) {
    let Some(content) = crate::hit::content_bounds(g) else {
        return;
    };
    let px = px_per_pt(fr.view);
    let effects = on_device(&g.effects, fr.view, px);
    let far = reach(&effects, content.height()) * px;
    let device = fr.view.transform_rect_bbox(content).inflate(far, far);
    // What this raster can show, plus what can cast an effect into it.
    let (cw, ch) = (f64::from(ctx.width()), f64::from(ctx.height()));
    let shown = kurbo::Rect::new(0.0, 0.0, cw, ch).inflate(far, far);
    let full = device.intersect(shown);
    if !(full.width() >= 1.0 && full.height() >= 1.0) {
        return;
    }
    let k = resolution(&g.effects, px, far, cw.max(ch).max(f64::from(crate::TILE)))
        // `expand` below adds up to a pixel at each end.
        .min((MAX_SIDE_PX - 2.0) / full.width().max(full.height()));
    let bytes = |k: f64| (full.width() * k + 2.0) * (full.height() * k + 2.0) * 4.0;
    let left = RASTER_BYTES.saturating_sub(HELD.get()) as f64;
    let fit = if bytes(k) > left {
        k * (left / bytes(k)).sqrt()
    } else {
        k
    };
    if fit < k / 16.0 {
        if !g.effects_only {
            crate::vector::draw_clipped(ctx, fr, g, true);
        }
        return;
    }
    let k = on_grid(fit);
    let area = kurbo::Rect::new(full.x0 * k, full.y0 * k, full.x1 * k, full.y1 * k).expand();
    let (w, h) = (area.width() as u16, area.height() as u16);
    HELD.set(HELD.get() + u64::from(w) * u64::from(h) * 4);
    let mut sub = RenderContext::new_with(
        w,
        h,
        vello_cpu::RenderSettings {
            num_threads: 0,
            ..Default::default()
        },
    );
    let view = Affine::translate((-area.x0, -area.y0)) * Affine::scale(k) * fr.view * g.transform;
    let visible = view
        .inverse()
        .transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, f64::from(w), f64::from(h)))
        .inflate(40.0, 40.0);
    let own_colours;
    let opts = if g.effects.contains(&Effect::Luma) {
        own_colours = PaintOptions {
            forced: None,
            dark: false,
            remap: &[],
            ..fr.opts.clone()
        };
        &own_colours
    } else {
        fr.opts
    };
    if let Some((clip, rule)) = &g.clip {
        sub.set_transform(view);
        sub.set_fill_rule(fill_rule(*rule));
        sub.push_clip_layer(clip);
        sub.set_fill_rule(peniko::Fill::NonZero);
    }
    match &g.mask {
        Some(mask) => {
            let inside = Frame {
                media: fr.media,
                opts,
                view,
                visible: &visible,
            };
            draw_cut(
                &mut sub,
                &inside,
                g,
                mask,
                view,
                visible,
                blend_mode(Blend::Normal),
                None,
            );
        }
        None => {
            for it in &g.items {
                draw(&mut sub, fr.media, it, view, &visible, opts);
            }
        }
    }
    if g.clip.is_some() {
        sub.pop_layer();
    }
    // A coarser picture of effects that lie under the group holds only them; the group goes over them at the tile's
    // resolution.
    let sharp = k < 1.0 && all_under(&g.effects);
    let mut pic = Picture::of(&render_pixmap(&mut sub));
    pic.apply(&effects, px * k, |c| opts.ink(c), !sharp && !g.effects_only);
    ctx.set_transform(Affine::scale(1.0 / k));
    let composite = layered(g);
    if composite {
        ctx.push_layer(None, Some(blend_mode(g.blend)), Some(g.opacity.min(1.0)));
    }
    let quality = if k < 1.0 {
        peniko::ImageQuality::Medium
    } else {
        peniko::ImageQuality::Low
    };
    let pic_px = std::sync::Arc::new(pic.pixmap());
    let image = ctx.image_source(&pic_px);
    ctx.set_paint(
        vello_cpu::Image {
            image,
            sampler: peniko::ImageSampler::default().with_quality(quality),
        }
        .into(),
    );
    ctx.set_paint_transform(Affine::translate((area.x0, area.y0)));
    ctx.fill_rect(&area);
    ctx.reset_paint_transform();
    if sharp && !g.effects_only {
        crate::vector::draw_clipped(ctx, fr, g, false);
    }
    if composite {
        ctx.pop_layer();
    }
}

/// A premultiplied RGBA picture, row by row.
pub(crate) struct Picture {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) px: Vec<[u8; 4]>,
}

impl Picture {
    fn of(pm: &Pixmap) -> Picture {
        let px = pm.data().iter().map(|p| [p.r, p.g, p.b, p.a]).collect();
        Picture {
            w: usize::from(pm.width()),
            h: usize::from(pm.height()),
            px,
        }
    }

    fn pixmap(&self) -> Pixmap {
        let data = self
            .px
            .iter()
            .map(|&[r, g, b, a]| PremulRgba8 { r, g, b, a })
            .collect();
        Pixmap::from_parts(data, self.w as u16, self.h as u16)
    }

    fn alpha(&self) -> Vec<u8> {
        self.px.iter().map(|p| p[3]).collect()
    }

    /// The effects at `px` device pixels a point. Behind the picture, back to front: reflection, shadow, glow. The
    /// picture itself first takes its colour settings and its brightness, then loses its edges (soft edge) and is
    /// blurred. `ink` maps an effect's colour to the screen's.
    /// Without `content`, the picture keeps only what lies under it (the group is drawn over that apart).
    pub(crate) fn apply(
        &mut self,
        effects: &[Effect],
        px: f64,
        ink: impl Fn(ew_doc::props::Rgb) -> ew_doc::props::Rgb,
        content: bool,
    ) {
        let size = |v: f32| {
            if v.is_finite() {
                (f64::from(v).abs() * px).min(1000.0)
            } else {
                0.0
            }
        };
        // A picture's colour settings first: the effects below take the picture as it is shown.
        for e in effects {
            if let Effect::Adjust(live) = e {
                for p in &mut self.px {
                    *p = adjusted(live, *p);
                }
            }
        }
        for e in effects {
            if *e == Effect::Luma {
                for p in &mut self.px {
                    *p = luma(*p);
                }
            }
        }
        for e in effects {
            match *e {
                Effect::SoftEdge { radius } => {
                    let b = blur_channel(&self.alpha(), self.w, self.h, size(radius) / 2.0);
                    for (p, m) in self.px.iter_mut().zip(b) {
                        let keep = u32::from(m).saturating_mul(2).saturating_sub(255).min(255);
                        *p = p.map(|c| (u32::from(c) * keep / 255) as u8);
                    }
                }
                Effect::Blur { radius } => {
                    let px = std::mem::take(&mut self.px);
                    self.px = self.blurred(px, size(radius));
                }
                _ => {}
            }
        }
        // Inner shadows and a bevel's light and shade, inside the picture's silhouette, in the order given. Without
        // `content` they are kept apart, to go over what lies under the picture.
        let mut inside: Option<Vec<[u8; 4]>> = None;
        for e in effects {
            if let Effect::InnerShadow {
                dx,
                dy,
                blur,
                color,
                alpha,
                spread,
            } = *e
            {
                let a = self.alpha();
                let outside: Vec<u8> = a.iter().map(|v| 255 - v).collect();
                let outside = spread_channel(&outside, self.w, self.h, shift(spread, px));
                // Word's probe (engine-gaps-pictures): the shadow lies along the edges its direction points to, so what lies
                // outside is moved the other way, over those edges.
                let cast = blur_channel(
                    &self.moved_with(&outside, -shift(dx, px), -shift(dy, px), 255),
                    self.w,
                    self.h,
                    size(blur) / 2.0,
                );
                let layer = self.tinted(&cast, ink(color), alpha);
                if content {
                    for (p, l) in self.px.iter_mut().zip(layer) {
                        *p = atop(l, *p);
                    }
                } else {
                    let kept = inside.get_or_insert_with(|| vec![[0; 4]; self.px.len()]);
                    for ((k, l), a) in kept.iter_mut().zip(layer).zip(a) {
                        *k = over(
                            l.map(|c| ((u32::from(c) * u32::from(a) + 127) / 255) as u8),
                            *k,
                        );
                    }
                }
            }
        }
        let mut under = vec![[0u8; 4]; self.px.len()];
        for e in effects {
            let layer: Option<Vec<[u8; 4]>> = match *e {
                Effect::Reflection {
                    gap,
                    size: frac,
                    alpha,
                    blur,
                } => Some(self.blurred(self.reflection(size(gap), frac, alpha), size(blur) / 2.0)),
                Effect::Shadow {
                    dx,
                    dy,
                    blur,
                    color,
                    alpha,
                    spread,
                    knock_out,
                } => {
                    let silhouette = self.alpha();
                    let grown = spread_channel(&silhouette, self.w, self.h, shift(spread, px));
                    let a = blur_channel(&grown, self.w, self.h, size(blur) / 2.0);
                    let mut a = self.moved(&a, shift(dx, px), shift(dy, px));
                    if knock_out {
                        for (v, s) in a.iter_mut().zip(silhouette) {
                            *v = ((u32::from(*v) * (255 - u32::from(s)) + 127) / 255) as u8;
                        }
                    }
                    Some(self.tinted(&a, ink(color), alpha))
                }
                Effect::Glow {
                    radius,
                    color,
                    alpha,
                } => {
                    // The silhouette grown by about the radius: blurred, then doubled.
                    let a: Vec<u8> =
                        blur_channel(&self.alpha(), self.w, self.h, size(radius) / 2.0)
                            .iter()
                            .map(|v| (u32::from(*v) * 2).min(255) as u8)
                            .collect();
                    Some(self.tinted(&a, ink(color), alpha))
                }
                Effect::SoftEdge { .. }
                | Effect::Blur { .. }
                | Effect::InnerShadow { .. }
                | Effect::Adjust(_)
                | Effect::Luma => None,
            };
            if let Some(l) = layer {
                for (u, l) in under.iter_mut().zip(l) {
                    *u = over(l, *u);
                }
            }
        }
        match (content, inside) {
            (true, _) => {
                for (p, u) in self.px.iter_mut().zip(under) {
                    *p = over(*p, u);
                }
            }
            (false, Some(kept)) => {
                for ((p, u), k) in self.px.iter_mut().zip(under).zip(kept) {
                    *p = over(k, u);
                }
            }
            (false, None) => self.px = under,
        }
    }

    /// The picture mirrored about its bottom edge onto the rows `gap` pixels below it, fading from `alpha` to nothing over
    /// `frac` of its height.
    fn reflection(&self, gap: f64, frac: f32, alpha: f32) -> Vec<[u8; 4]> {
        let mut out = vec![[0u8; 4]; self.px.len()];
        let top = self
            .px
            .chunks(self.w)
            .position(|r| r.iter().any(|p| p[3] > 0))
            .unwrap_or(self.h) as f64;
        let height = (bottom_of(self) - top).max(1.0);
        let fade_rows = (height * f64::from(frac.clamp(0.0, 1.0))).max(1.0);
        let a = f64::from(alpha.clamp(0.0, 1.0));
        let src_bottom = bottom_of(self);
        let at = src_bottom + gap;
        for y in 0..self.h {
            let d = y as f64 - at;
            if d < 0.0 || d >= fade_rows {
                continue;
            }
            let sy = src_bottom - 1.0 - d;
            if sy < 0.0 {
                continue;
            }
            let k = a * (1.0 - d / fade_rows);
            let (row, src) = (y * self.w, sy as usize * self.w);
            for x in 0..self.w {
                out[row + x] = self.px[src + x].map(|c| (f64::from(c) * k) as u8);
            }
        }
        out
    }

    /// A premultiplied layer blurred by `sigma` pixels, each channel alike (the picture for `Effect::Blur`, a reflection).
    fn blurred(&self, layer: Vec<[u8; 4]>, sigma: f64) -> Vec<[u8; 4]> {
        let chans: Vec<Vec<u8>> = (0..4)
            .map(|k| {
                blur_channel(
                    &layer.iter().map(|p| p[k]).collect::<Vec<_>>(),
                    self.w,
                    self.h,
                    sigma,
                )
            })
            .collect();
        (0..layer.len())
            .map(|i| [chans[0][i], chans[1][i], chans[2][i], chans[3][i]])
            .collect()
    }

    /// `a` moved by (`dx`, `dy`) whole pixels.
    fn moved(&self, a: &[u8], dx: i64, dy: i64) -> Vec<u8> {
        self.moved_with(a, dx, dy, 0)
    }

    /// `a` moved by (`dx`, `dy`) whole pixels, `edge` where it moves in from past the picture's sides.
    fn moved_with(&self, a: &[u8], dx: i64, dy: i64, edge: u8) -> Vec<u8> {
        let (w, h) = (self.w as i64, self.h as i64);
        let mut out = vec![edge; a.len()];
        for y in 0..h {
            let sy = y - dy;
            if sy < 0 || sy >= h {
                continue;
            }
            for x in 0..w {
                let sx = x - dx;
                if sx >= 0 && sx < w {
                    out[(y * w + x) as usize] = a[(sy * w + sx) as usize];
                }
            }
        }
        out
    }

    /// Coverage `a` in colour `c` at opacity `alpha`, premultiplied.
    fn tinted(&self, a: &[u8], c: ew_doc::props::Rgb, alpha: f32) -> Vec<[u8; 4]> {
        let k = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        a.iter()
            .map(|v| {
                let a = f32::from(*v) * k;
                let ch = |c: u8| (f32::from(c) * a / 255.0).round() as u8;
                [ch(c.0), ch(c.1), ch(c.2), a.round() as u8]
            })
            .collect()
    }
}

/// Premultiplied pixel `p` with `live` drawn on it.
fn adjusted(live: &ew_doc::adjust::Live, p: [u8; 4]) -> [u8; 4] {
    let a = u32::from(p[3]);
    if a == 0 {
        return p;
    }
    let straight = [0, 1, 2].map(|i| ((u32::from(p[i]) * 255 + a / 2) / a).min(255) as u8);
    let [r, g, b, na] = live.apply([straight[0], straight[1], straight[2], p[3]]);
    let k = u32::from(na);
    let m = |c: u8| ((u32::from(c) * k + 127) / 255) as u8;
    [m(r), m(g), m(b), na]
}

/// Premultiplied pixel `p` as its brightness times its alpha, in the alpha alone ([`Effect::Luma`]).
fn luma([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let unit = |c: u8| f64::from(c) / 255.0;
    let l = (LUMA_R * unit(r).powi(2) + LUMA_G * unit(g).powi(2) + LUMA_B * unit(b).powi(2)).sqrt();
    [0, 0, 0, (255.0 * l * unit(a)).round() as u8]
}

/// The row under the picture's last row with ink.
fn bottom_of(p: &Picture) -> f64 {
    p.px.chunks(p.w.max(1))
        .rposition(|r| r.iter().any(|q| q[3] > 0))
        .map_or(0.0, |y| y as f64 + 1.0)
}

fn shift(v: f32, px: f64) -> i64 {
    if v.is_finite() {
        (f64::from(v) * px).round().clamp(-1e5, 1e5) as i64
    } else {
        0
    }
}

/// `a` over `b` where `b` is, `b`'s coverage kept, premultiplied (source-atop).
fn atop(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    let (ka, kb) = (u32::from(b[3]), 255 - u32::from(a[3]));
    let c = |i: usize| ((u32::from(a[i]) * ka + u32::from(b[i]) * kb + 127) / 255).min(255) as u8;
    [c(0), c(1), c(2), b[3]]
}

/// `a` over `b`, premultiplied.
fn over(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    let k = 255 - u32::from(a[3]);
    [0, 1, 2, 3].map(|i| (u32::from(a[i]) + (u32::from(b[i]) * k + 127) / 255).min(255) as u8)
}

/// One channel grown by `r` pixels each way, shrunk for a negative `r`: each value the largest within `r` along its
/// row, then along its column.
// ponytail: a square's growth, so a round corner grows square; a disc's (a distance transform) if large spreads on
// round shapes show it.
fn spread_channel(v: &[u8], w: usize, h: usize, r: i64) -> Vec<u8> {
    if r < 0 {
        let inverse: Vec<u8> = v.iter().map(|x| 255 - x).collect();
        return spread_channel(&inverse, w, h, -r)
            .iter()
            .map(|x| 255 - x)
            .collect();
    }
    let r = r.min(w.max(h) as i64) as usize;
    if r == 0 {
        return v.to_vec();
    }
    let mut tmp = vec![0; v.len()];
    let mut out = vec![0; v.len()];
    max_pass(v, &mut tmp, w, h, r, true);
    max_pass(&tmp, &mut out, w, h, r, false);
    out
}

/// The largest value within `r` of each, along rows (`across`) or columns: a queue holds the window's falling maxima.
fn max_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, across: bool) {
    let (lines, len) = if across { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if across { line * w + i } else { i * w + line };
    let mut window: VecDeque<usize> = VecDeque::new();
    for line in 0..lines {
        window.clear();
        let mut next = 0;
        for i in 0..len {
            while next < len && next <= i + r {
                let v = src[at(line, next)];
                while window.back().is_some_and(|&b| src[at(line, b)] <= v) {
                    window.pop_back();
                }
                window.push_back(next);
                next += 1;
            }
            while window.front().is_some_and(|&f| f + r < i) {
                window.pop_front();
            }
            dst[at(line, i)] = window.front().map_or(0, |&f| src[at(line, f)]);
        }
    }
}

/// One channel blurred with standard deviation `sigma` pixels: three box blurs each way, of radius about `sigma`.
pub(crate) fn blur_channel(v: &[u8], w: usize, h: usize, sigma: f64) -> Vec<u8> {
    let r = sigma.round().clamp(0.0, 500.0) as usize;
    if r == 0 || w == 0 || h == 0 {
        return v.to_vec();
    }
    let mut a: Vec<u32> = v.iter().map(|x| u32::from(*x)).collect();
    let mut tmp = vec![0u32; a.len()];
    for _ in 0..3 {
        box_pass(&a, &mut tmp, w, h, r, true);
        box_pass(&tmp, &mut a, w, h, r, false);
    }
    a.iter().map(|x| (*x).min(255) as u8).collect()
}

/// A box blur of radius `r` along rows (`across`) or columns; past the edges counts as empty.
fn box_pass(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize, across: bool) {
    let (lines, len) = if across { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if across { line * w + i } else { i * w + line };
    let n = (2 * r + 1) as u32;
    for line in 0..lines {
        let mut sum: u32 = (0..=r.min(len - 1)).map(|i| src[at(line, i)]).sum();
        for i in 0..len {
            dst[at(line, i)] = (sum + n / 2) / n;
            if i + r + 1 < len {
                sum += src[at(line, i + r + 1)];
            }
            if i >= r {
                sum -= src[at(line, i - r)];
            }
        }
    }
}
