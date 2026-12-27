//! A display list written as an SVG file: each item as the SVG that draws what the painter draws, and an item SVG cannot
//! say as a PNG picture of it alone, counted.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ew_doc::connector::LineCap;
use ew_doc::effects::ShapeEffects;
use ew_doc::props::Rgb;
use kurbo::{Affine, BezPath, PathEl, Point, Rect};

use super::is_svg;
use super::read::Lost;
use crate::{
    Blend, Cap, Draw, Effect, FillRule, Group, Isolation, Join, Media, Paint, PaintOptions, Pen,
    Stroke, art, bounds, render_items, seg_path,
};

/// CSS pixels in a point.
const PX_PER_PT: f64 = 4.0 / 3.0;
/// Pixels a point in the picture of an item: twice a CSS pixel's, as `svg_png` draws.
const PICTURE_SCALE: f32 = 8.0 / 3.0;

/// How [`write_svg`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgOptions {
    /// Letters as their outlines. Default true.
    pub outline_text: bool,
    /// An `id` on each part's group, from its name. Default false.
    pub layer_ids: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        SvgOptions {
            outline_text: true,
            layer_ids: false,
        }
    }
}

/// One part of a written file: its name and its items.
pub struct SvgPart<'a> {
    pub name: &'a str,
    pub items: &'a [Draw],
}

/// A written file, and what it drew as pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgWritten {
    pub text: String,
    pub lost: Vec<(Lost, u32)>,
}

/// `parts`, bottom first, in surface points, over `area` as an SVG file whose user unit is a CSS pixel (4/3 of a point).
pub fn write_svg(
    parts: &[SvgPart<'_>],
    area: ew_geom::Rect,
    media: &dyn Media,
    opts: SvgOptions,
) -> SvgWritten {
    let mut w = Writer {
        media,
        opts,
        body: String::new(),
        defs: String::new(),
        defined: [0; 5],
        pictures: 0,
        bad: false,
    };
    let mut ids: Vec<String> = Vec::new();
    for part in parts {
        if !opts.layer_ids {
            w.items(part.items);
            continue;
        }
        let id = layer_id(part.name, &ids);
        w.body.push_str(&format!("<g id=\"{}\">", escape(&id)));
        ids.push(id);
        w.items(part.items);
        w.body.push_str("</g>");
    }
    let k = PX_PER_PT;
    let side = |v: f32| num(f64::from(v) * k).unwrap_or_else(|| "0".to_string());
    let (width, height) = (side(area.w), side(area.h));
    let shift = [
        k,
        0.0,
        0.0,
        k,
        -f64::from(area.x) * k,
        -f64::from(area.y) * k,
    ];
    let mut text = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    );
    if !w.defs.is_empty() {
        text.push_str("<defs>");
        text.push_str(&w.defs);
        text.push_str("</defs>");
    }
    text.push_str(&Tag::new("g").matrix("transform", shift).s);
    text.push('>');
    text.push_str(&w.body);
    text.push_str("</g></svg>");
    let lost = if w.pictures > 0 {
        vec![(Lost::DrawnAsPicture, w.pictures)]
    } else {
        Vec::new()
    };
    SvgWritten { text, lost }
}

/// An element's start tag as it is written; `bad` once a number in it is not finite.
struct Tag {
    s: String,
    bad: bool,
}

impl Tag {
    fn new(name: &str) -> Tag {
        Tag {
            s: format!("<{name}"),
            bad: false,
        }
    }

    fn attr(mut self, k: &str, v: &str) -> Tag {
        self.s.push_str(&format!(" {k}=\"{}\"", escape(v)));
        self
    }

    fn num(self, k: &str, v: impl Into<f64>) -> Tag {
        self.nums(k, &[v.into()])
    }

    fn nums(mut self, k: &str, vs: &[f64]) -> Tag {
        let text: Option<Vec<String>> = vs.iter().map(|v| num(*v)).collect();
        self.bad |= text.is_none();
        self.attr(k, &text.unwrap_or_default().join(" "))
    }

    fn matrix(mut self, k: &str, m: [f64; 6]) -> Tag {
        let text: Option<Vec<String>> = m.iter().map(|v| num(*v)).collect();
        self.bad |= text.is_none();
        self.attr(
            k,
            &format!("matrix({})", text.unwrap_or_default().join(" ")),
        )
    }

    /// Opacity `v` as `k`, when it is under 1.
    fn opacity(self, k: &str, v: f32) -> Tag {
        if v.is_nan() {
            self.num(k, v)
        } else if v < 1.0 {
            self.num(k, v.max(0.0))
        } else {
            self
        }
    }

    fn path(mut self, p: &BezPath) -> Tag {
        let d = data(p);
        self.bad |= d.is_none();
        self.attr("d", &d.unwrap_or_default())
    }

    fn rect(self, r: Rect) -> Tag {
        self.num("x", r.x0)
            .num("y", r.y0)
            .num("width", r.width())
            .num("height", r.height())
    }

    /// Whether the tag holds no attribute.
    fn is_bare(&self) -> bool {
        !self.s.contains(' ')
    }
}

/// The kinds of definition, each numbered on its own.
#[derive(Clone, Copy)]
enum Def {
    Gradient,
    Pattern,
    Clip,
    Mask,
    Filter,
}

impl Def {
    fn prefix(self) -> &'static str {
        match self {
            Def::Gradient => "g",
            Def::Pattern => "p",
            Def::Clip => "c",
            Def::Mask => "m",
            Def::Filter => "f",
        }
    }
}

/// How far the text had got, so an item can be taken back.
#[derive(Clone, Copy)]
struct Mark {
    body: usize,
    defs: usize,
    defined: [u32; 5],
    pictures: u32,
}

/// What an item SVG cannot say: it is drawn as a picture.
struct AsPicture;

type Said = Result<(), AsPicture>;

/// How a path is stroked, as the painter strokes it.
struct Line {
    width: f32,
    join: Join,
    cap: Cap,
    miter: f32,
    dash: Vec<f64>,
    offset: f32,
}

struct Writer<'a> {
    media: &'a dyn Media,
    opts: SvgOptions,
    body: String,
    defs: String,
    /// How many of each kind of definition are written.
    defined: [u32; 5],
    pictures: u32,
    /// A number written in the current item is not finite.
    bad: bool,
}

impl Writer<'_> {
    fn mark(&self) -> Mark {
        Mark {
            body: self.body.len(),
            defs: self.defs.len(),
            defined: self.defined,
            pictures: self.pictures,
        }
    }

    fn reset(&mut self, m: Mark) {
        self.body.truncate(m.body);
        self.defs.truncate(m.defs);
        self.defined = m.defined;
        self.pictures = m.pictures;
    }

    /// Keeps what an item wrote, takes it back when a number in it was not finite, and says whether it is to be drawn
    /// as a picture instead.
    fn settle(&mut self, m: Mark, said: Said) -> bool {
        let bad = std::mem::take(&mut self.bad);
        match said {
            Ok(()) if !bad => false,
            Ok(()) => {
                self.reset(m);
                false
            }
            Err(AsPicture) => {
                self.reset(m);
                true
            }
        }
    }

    fn put(&mut self, t: Tag, end: &str) {
        self.bad |= t.bad;
        self.body.push_str(&t.s);
        self.body.push_str(end);
    }

    fn define(&mut self, kind: Def) -> String {
        let n = &mut self.defined[kind as usize];
        *n += 1;
        format!("{}{n}", kind.prefix())
    }

    /// Definition `t` named `name` holding `inner`.
    fn def(&mut self, t: Tag, inner: &str, name: &str) {
        self.bad |= t.bad;
        self.defs.push_str(&t.s);
        self.defs.push('>');
        self.defs.push_str(inner);
        self.defs.push_str(&format!("</{name}>"));
    }

    fn items(&mut self, items: &[Draw]) {
        let mut rest = items;
        while let Some((d, tail)) = rest.split_first() {
            if let (Draw::Vector(a), Some(Draw::Vector(b))) = (d, tail.first())
                && a.path == b.path
                && a.rule == b.rule
                && a.fill.is_some()
                && a.pen.is_none()
                && b.fill.is_none()
                && b.pen.is_some()
            {
                let outer = std::mem::take(&mut self.bad);
                let m = self.mark();
                let said = self.vector(&a.path, a.rule, a.fill.as_ref(), b.pen.as_ref());
                let picture = self.settle(m, said);
                self.bad = outer;
                if !picture {
                    rest = &tail[1..];
                    continue;
                }
            }
            self.item(d);
            rest = tail;
        }
    }

    fn item(&mut self, d: &Draw) {
        let outer = std::mem::take(&mut self.bad);
        let m = self.mark();
        let said = self.say(d);
        if self.settle(m, said) {
            self.picture(d);
        }
        self.bad = outer;
    }

    fn say(&mut self, d: &Draw) -> Said {
        match d {
            Draw::Vector(v) => self.vector(&v.path, v.rule, v.fill.as_ref(), v.pen.as_ref()),
            Draw::Shape { .. } => self.shape(d),
            Draw::Path { .. } => self.path(d),
            Draw::Fill {
                rect, color, alpha, ..
            } => {
                let t = Tag::new("rect")
                    .rect(crate::kurbo_rect(rect))
                    .attr("fill", &hex(*color))
                    .opacity("fill-opacity", *alpha);
                self.put(t, "/>");
                Ok(())
            }
            Draw::Ink {
                pts,
                color,
                width,
                alpha,
            } => {
                self.ink(pts, *color, *width, *alpha);
                Ok(())
            }
            Draw::Line { .. } => self.line(d),
            Draw::Image {
                rect,
                media,
                crop,
                alpha,
                ..
            } => self.image(crate::kurbo_rect(rect), media, *crop, *alpha),
            Draw::Glyphs { .. } => {
                self.glyphs(d);
                Ok(())
            }
            Draw::Figure { draws, .. } => {
                self.body.push_str("<g>");
                self.items(draws);
                self.body.push_str("</g>");
                Ok(())
            }
            Draw::Turned { x, y, turn, items } => {
                self.turned(Draw::turn_matrix(*turn, *x, *y), items);
                Ok(())
            }
            Draw::Rotated {
                cx,
                cy,
                spin,
                items,
            } => {
                self.turned(spin.matrix(*cx, *cy), items);
                Ok(())
            }
            Draw::Clip { rect, items, path } => {
                self.clip(crate::kurbo_rect(rect), items, path);
                Ok(())
            }
            Draw::Mark { .. } | Draw::MarkText { .. } => Ok(()),
            Draw::Art { .. } => Err(AsPicture),
            Draw::Group(g) => self.group(g),
        }
    }

    /// The value a fill or stroke attribute takes for `p`, and the opacity that goes with it.
    fn paint(&mut self, p: &Paint) -> Result<(String, f32), AsPicture> {
        match p {
            Paint::Solid(c, a) => Ok((hex(*c), *a)),
            Paint::Linear { p0, p1, stops } => {
                let at = [("x1", p0.0), ("y1", p0.1), ("x2", p1.0), ("y2", p1.1)];
                Ok((self.gradient("linearGradient", &at, stops), 1.0))
            }
            Paint::Radial { c, r, stops } => {
                let at = [("cx", c.0), ("cy", c.1), ("r", *r)];
                Ok((self.gradient("radialGradient", &at, stops), 1.0))
            }
            Paint::Image { media, rect, .. } => Ok((self.picture_paint(media, *rect)?, 1.0)),
            Paint::Sweep { .. } | Paint::Pattern { .. } => Err(AsPicture),
        }
    }

    fn gradient(&mut self, name: &str, at: &[(&str, f32)], stops: &[(f32, Rgb, f32)]) -> String {
        let id = self.define(Def::Gradient);
        let mut t = Tag::new(name)
            .attr("id", &id)
            .attr("gradientUnits", "userSpaceOnUse");
        for (k, v) in at {
            t = t.num(k, *v);
        }
        let mut inner = String::new();
        for (o, c, a) in stops {
            let s = Tag::new("stop")
                .num("offset", o.clamp(0.0, 1.0))
                .attr("stop-color", &hex(*c))
                .opacity("stop-opacity", *a);
            t.bad |= s.bad;
            inner.push_str(&s.s);
            inner.push_str("/>");
        }
        self.def(t, &inner, name);
        format!("url(#{id})")
    }

    /// A pattern of picture `key` stretched over `rect`; none without bytes.
    // ponytail: a picture that is not repeated is written as a pattern too, so past its rectangle it repeats where the
    // painter pads with its edge pixels; a clip to the rectangle and an edge would need the item's own outline here.
    fn picture_paint(&mut self, key: &str, [x, y, w, h]: [f32; 4]) -> Result<String, AsPicture> {
        let Some(href) = self.href(key)? else {
            return Ok("none".to_string());
        };
        let id = self.define(Def::Pattern);
        let mut t = Tag::new("pattern")
            .attr("id", &id)
            .attr("patternUnits", "userSpaceOnUse")
            .num("x", x)
            .num("y", y)
            .num("width", w)
            .num("height", h);
        let image = Tag::new("image")
            .num("width", w)
            .num("height", h)
            .attr("preserveAspectRatio", "none")
            .attr("href", &href);
        t.bad |= image.bad;
        self.def(t, &format!("{}/>", image.s), "pattern");
        Ok(format!("url(#{id})"))
    }

    /// A `data:` URL of picture `key`'s bytes: none without bytes, a picture when they are neither SVG nor a format
    /// `image` names.
    fn href(&self, key: &str) -> Result<Option<String>, AsPicture> {
        let Some(bytes) = self.media.bytes(key) else {
            return Ok(None);
        };
        let mime = if is_svg(bytes) {
            "image/svg+xml"
        } else {
            image::guess_format(bytes)
                .map_err(|_| AsPicture)?
                .to_mime_type()
        };
        Ok(Some(format!(
            "data:{mime};base64,{}",
            STANDARD.encode(bytes.as_slice())
        )))
    }

    fn filled(&mut self, t: Tag, fill: Option<&Paint>, rule: FillRule) -> Result<Tag, AsPicture> {
        let t = match fill {
            None => t.attr("fill", "none"),
            Some(p) => {
                let (v, a) = self.paint(p)?;
                t.attr("fill", &v).opacity("fill-opacity", a)
            }
        };
        Ok(match rule {
            FillRule::EvenOdd => t.attr("fill-rule", "evenodd"),
            FillRule::NonZero => t,
        })
    }

    fn stroked(&mut self, t: Tag, paint: &Paint, line: &Line) -> Result<Tag, AsPicture> {
        let (v, a) = self.paint(paint)?;
        let mut t = t
            .attr("stroke", &v)
            .opacity("stroke-opacity", a)
            .num("stroke-width", line.width)
            .attr("stroke-linejoin", join_name(line.join))
            .attr("stroke-linecap", cap_name(line.cap));
        if line.join == Join::Miter {
            t = t.num("stroke-miterlimit", line.miter);
        }
        if !line.dash.is_empty() {
            t = t.nums("stroke-dasharray", &line.dash);
            if line.offset != 0.0 {
                t = t.num("stroke-dashoffset", line.offset);
            }
        }
        Ok(t)
    }

    fn vector(
        &mut self,
        path: &BezPath,
        rule: FillRule,
        fill: Option<&Paint>,
        pen: Option<&Pen>,
    ) -> Said {
        if path.elements().is_empty() {
            return Ok(());
        }
        let t = self.filled(Tag::new("path").path(path), fill, rule)?;
        let t = match pen {
            Some(pen) => {
                let line = Line {
                    width: if pen.width.is_finite() && pen.width > 0.0 {
                        pen.width.min(2000.0)
                    } else {
                        0.75
                    },
                    join: pen.join,
                    cap: pen.cap,
                    miter: miter(pen.miter),
                    dash: dashes(&pen.dash, path),
                    offset: if pen.dash_offset.is_finite() {
                        pen.dash_offset
                    } else {
                        0.0
                    },
                };
                self.stroked(t, &pen.paint, &line)?
            }
            None => t,
        };
        self.put(t, "/>");
        Ok(())
    }

    fn shape(&mut self, d: &Draw) -> Said {
        let Draw::Shape {
            rect,
            kind,
            fill,
            stroke,
            stroke_width,
            dash,
            cap,
            effects,
            corner,
            join,
            miter: limit,
            ..
        } = d
        else {
            return Ok(());
        };
        if *effects != ShapeEffects::default() {
            return Err(AsPicture);
        }
        let path = crate::shape_path(*kind, crate::kurbo_rect(rect), *corner);
        let t = self.filled(
            Tag::new("path").path(&path),
            fill.as_ref(),
            FillRule::NonZero,
        )?;
        let t = match stroke {
            Some(c) => {
                let line = Line {
                    width: if stroke_width.is_nan() {
                        0.25
                    } else {
                        stroke_width.clamp(0.25, 200.0)
                    },
                    join: *join,
                    cap: cap_of(*cap),
                    miter: miter(*limit),
                    dash: dashes(dash, &path),
                    offset: 0.0,
                };
                self.stroked(t, &Paint::solid(*c), &line)?
            }
            None => t,
        };
        self.put(t, "/>");
        Ok(())
    }

    fn path(&mut self, d: &Draw) -> Said {
        let Draw::Path {
            segs,
            fill,
            stroke,
            stroke_width,
            dash,
            cap,
        } = d
        else {
            return Ok(());
        };
        let path = seg_path(segs);
        if path.elements().is_empty() {
            return Ok(());
        }
        let t = self.filled(
            Tag::new("path").path(&path),
            fill.as_ref(),
            FillRule::NonZero,
        )?;
        let t = match stroke {
            Some(c) => {
                let line = Line {
                    width: if stroke_width.is_finite() && *stroke_width > 0.0 {
                        stroke_width.clamp(0.25, 200.0)
                    } else {
                        0.75
                    },
                    join: Join::Round,
                    cap: cap_of(*cap),
                    miter: 4.0,
                    dash: dashes(dash, &path),
                    offset: 0.0,
                };
                self.stroked(t, &Paint::solid(*c), &line)?
            }
            None => t,
        };
        self.put(t, "/>");
        Ok(())
    }

    /// An ink stroke through its finite points, a lone point as a dot.
    fn ink(&mut self, pts: &[(f32, f32)], color: Rgb, width: f32, alpha: f32) {
        let usable = |v: f32| v.is_finite() && v.abs() < 1e6;
        let mut points: Vec<f64> = pts
            .iter()
            .filter(|(x, y)| usable(*x) && usable(*y))
            .flat_map(|(x, y)| [f64::from(*x), f64::from(*y)])
            .collect();
        match points.len() {
            0 => return,
            2 => points.extend_from_within(..),
            _ => {}
        }
        let width = if width.is_finite() {
            width.clamp(0.25, 200.0)
        } else {
            1.0
        };
        let t = Tag::new("polyline")
            .nums("points", &points)
            .attr("fill", "none")
            .attr("stroke", &hex(color))
            .opacity("stroke-opacity", alpha)
            .num("stroke-width", width)
            .attr("stroke-linecap", "round")
            .attr("stroke-linejoin", "round");
        self.put(t, "/>");
    }

    fn line(&mut self, d: &Draw) -> Said {
        let Draw::Line {
            x0,
            y0,
            x1,
            y1,
            width,
            color,
            stroke,
            alpha,
            ..
        } = d
        else {
            return Ok(());
        };
        if matches!(stroke, Stroke::Double | Stroke::Triple | Stroke::Wave) {
            return Err(AsPicture);
        }
        let w = f64::from(*width);
        let mut t = Tag::new("line")
            .num("x1", *x0)
            .num("y1", *y0)
            .num("x2", *x1)
            .num("y2", *y1)
            .attr("stroke", &hex(*color))
            .num("stroke-width", w)
            .attr("stroke-linecap", "butt");
        if let Some(d) = stroke.dashes() {
            let len = f64::from(x1 - x0).hypot(f64::from(y1 - y0));
            let d = crate::safe_dashes(d.iter().map(|k| f64::from(*k) * w), len);
            if !d.is_empty() {
                t = t.nums("stroke-dasharray", &d);
            }
        }
        self.put(t.opacity("stroke-opacity", *alpha), "/>");
        Ok(())
    }

    /// A picture at `rect`, the part `crop` keeps shown as a nested viewport over a source of 1 × 1.
    fn image(&mut self, rect: Rect, key: &str, crop: [f32; 4], alpha: f32) -> Said {
        let Some(href) = self.href(key)? else {
            return Ok(());
        };
        let alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let t = Tag::new("svg")
            .rect(rect)
            .nums("viewBox", &ew_metafile::crop_window(crop))
            .attr("preserveAspectRatio", "none")
            .opacity("opacity", alpha);
        self.put(t, ">");
        let image = Tag::new("image")
            .num("width", 1.0)
            .num("height", 1.0)
            .attr("preserveAspectRatio", "none")
            .attr("href", &href);
        self.put(image, "/></svg>");
        Ok(())
    }

    /// A glyph run as its outlines, filled (and stroked for a synthetic bold, as the painter strokes it), or as a `text`
    /// at its first pen point in its face's family.
    fn glyphs(&mut self, d: &Draw) {
        let Draw::Glyphs {
            face,
            size,
            glyphs,
            color,
            alpha,
            synth_bold,
            synth_italic,
            text,
            x_scale,
            ..
        } = d
        else {
            return;
        };
        if *alpha <= 0.0 {
            return;
        }
        if !size.is_finite() || glyphs.iter().any(|g| !g.1.is_finite() || !g.2.is_finite()) {
            self.bad = true;
            return;
        }
        if !self.opts.outline_text {
            let Some(&(_, x, y)) = glyphs.first() else {
                return;
            };
            let mut t = Tag::new("text")
                .num("x", x)
                .num("y", y)
                .attr("font-family", &face.family)
                .num("font-size", *size)
                .attr("fill", &hex(*color))
                .opacity("fill-opacity", *alpha);
            if *synth_bold {
                t = t.attr("font-weight", "bold");
            }
            if *synth_italic {
                t = t.attr("font-style", "italic");
            }
            self.put(t.attr("xml:space", "preserve"), ">");
            self.body.push_str(&escape(text));
            self.body.push_str("</text>");
            return;
        }
        let stretch = if x_scale.is_finite() && *x_scale > 0.0 {
            f64::from(*x_scale)
        } else {
            1.0
        };
        let path = if stretch == 1.0 {
            art::glyph_path(face, *size, glyphs, *synth_italic)
        } else {
            let mut path = BezPath::new();
            for &(gid, x, y) in glyphs {
                let one = art::glyph_path(face, *size, &[(gid, 0.0, 0.0)], *synth_italic);
                let at = Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale_non_uniform(stretch, 1.0);
                path.extend((at * one).elements().iter().copied());
            }
            path
        };
        if path.elements().is_empty() {
            return;
        }
        let mut t = Tag::new("path")
            .path(&path)
            .attr("fill", &hex(*color))
            .opacity("fill-opacity", *alpha);
        if *synth_bold {
            t = t
                .attr("stroke", &hex(*color))
                .opacity("stroke-opacity", *alpha)
                .num("stroke-width", size * 0.03)
                .attr("stroke-linejoin", "miter");
        }
        self.put(t, "/>");
    }

    fn turned(&mut self, m: [f32; 6], items: &[Draw]) {
        self.put(Tag::new("g").matrix("transform", m.map(f64::from)), ">");
        self.items(items);
        self.body.push_str("</g>");
    }

    /// A clip path of `shape` (a `rect` or a `path` tag, closed here), named.
    fn clip_def(&mut self, shape: Tag) -> String {
        let id = self.define(Def::Clip);
        let mut t = Tag::new("clipPath").attr("id", &id);
        t.bad |= shape.bad;
        self.def(t, &format!("{}/>", shape.s), "clipPath");
        id
    }

    /// `items` clipped to `rect`, and to `path` as well when it is not empty.
    fn clip(&mut self, rect: Rect, items: &[Draw], path: &[ew_doc::graphic::PathSeg]) {
        let outer = self.clip_def(Tag::new("rect").rect(rect));
        self.body
            .push_str(&format!("<g clip-path=\"url(#{outer})\">"));
        let inner =
            (!path.is_empty()).then(|| self.clip_def(Tag::new("path").path(&seg_path(path))));
        if let Some(inner) = &inner {
            self.body
                .push_str(&format!("<g clip-path=\"url(#{inner})\">"));
        }
        self.items(items);
        if inner.is_some() {
            self.body.push_str("</g>");
        }
        self.body.push_str("</g>");
    }

    /// A group as up to three nested `g`: its filter, mask, opacity and blend outside, in its parent's points, as its
    /// effects are; its transform; and its clip, in its own frame, innermost, so the clip comes before the effects.
    fn group(&mut self, g: &Group) -> Said {
        let drawn = !g.items.is_empty()
            && !(g.effects_only && g.effects.is_empty())
            && g.opacity > 0.0
            && g.transform.is_finite()
            && g.transform.determinant().abs() >= 1e-12;
        let Some(area) = crate::hit::group_bounds(g).filter(|_| drawn) else {
            return Ok(());
        };
        let said = g.effects.iter().all(|e| match *e {
            Effect::Blur { .. } => true,
            Effect::Shadow { spread, .. } => spread == 0.0,
            _ => false,
        });
        let shadows = g.effects.iter().all(|e| matches!(e, Effect::Shadow { .. }));
        if !said || (g.effects_only && !shadows) {
            return Err(AsPicture);
        }
        let mut outer = Tag::new("g");
        if !g.effects.is_empty() {
            outer = outer.attr("filter", &format!("url(#{})", self.filter(g, area)));
        }
        if let Some(m) = &g.mask {
            outer = outer.attr("mask", &format!("url(#{})", self.mask(g, m)));
        }
        outer = outer.opacity("opacity", g.opacity.min(1.0));
        let style: Vec<String> = [
            blend_name(g.blend).map(|b| format!("mix-blend-mode:{b}")),
            (g.isolation == Isolation::Isolated).then(|| "isolation:isolate".to_string()),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !style.is_empty() {
            outer = outer.attr("style", &style.join(";"));
        }
        let transform = (g.transform != Affine::IDENTITY)
            .then(|| Tag::new("g").matrix("transform", g.transform.as_coeffs()));
        let clip = g.clip.as_ref().map(|(p, rule)| {
            let t = Tag::new("path").path(p);
            let t = match rule {
                FillRule::EvenOdd => t.attr("clip-rule", "evenodd"),
                FillRule::NonZero => t,
            };
            self.clip_def(t)
        });
        let mut ends = 0;
        for t in [Some(outer).filter(|t| !t.is_bare()), transform]
            .into_iter()
            .flatten()
        {
            self.put(t, ">");
            ends += 1;
        }
        if let Some(c) = clip {
            self.body.push_str(&format!("<g clip-path=\"url(#{c})\">"));
            ends += 1;
        }
        self.items(&g.items);
        for _ in 0..ends {
            self.body.push_str("</g>");
        }
        Ok(())
    }

    /// The filter of a group whose effects are layer blurs and shadows of no spread, over `area`: the blurs in turn, then
    /// each shadow cast from the alpha of the blurred picture (or of the picture itself), merged under the picture in
    /// the effects' order.
    fn filter(&mut self, g: &Group, area: Rect) -> String {
        let id = self.define(Def::Filter);
        let mut t = Tag::new("filter")
            .attr("id", &id)
            .attr("filterUnits", "userSpaceOnUse")
            .attr("color-interpolation-filters", "sRGB")
            .rect(area);
        let mut steps: Vec<Tag> = Vec::new();
        let mut content = "SourceGraphic".to_string();
        for (i, e) in g.effects.iter().enumerate() {
            if let Effect::Blur { radius } = e {
                let result = format!("b{i}");
                steps.push(
                    Tag::new("feGaussianBlur")
                        .attr("in", &content)
                        .num("stdDeviation", radius.abs())
                        .attr("result", &result),
                );
                content = result;
            }
        }
        let source = if content == "SourceGraphic" {
            "SourceAlpha"
        } else {
            content.as_str()
        };
        let mut merged: Vec<String> = Vec::new();
        for (i, e) in g.effects.iter().enumerate() {
            let Effect::Shadow {
                dx,
                dy,
                blur,
                color,
                alpha,
                ..
            } = *e
            else {
                continue;
            };
            let s = format!("s{i}");
            steps.push(
                Tag::new("feGaussianBlur")
                    .attr("in", source)
                    .num("stdDeviation", blur.abs() / 2.0)
                    .attr("result", &format!("{s}b")),
            );
            steps.push(
                Tag::new("feOffset")
                    .attr("in", &format!("{s}b"))
                    .num("dx", dx)
                    .num("dy", dy)
                    .attr("result", &format!("{s}o")),
            );
            steps.push(
                Tag::new("feFlood")
                    .attr("flood-color", &hex(color))
                    .opacity("flood-opacity", alpha)
                    .attr("result", &format!("{s}f")),
            );
            steps.push(
                Tag::new("feComposite")
                    .attr("in", &format!("{s}f"))
                    .attr("in2", &format!("{s}o"))
                    .attr("operator", "in")
                    .attr("result", &s),
            );
            merged.push(s);
        }
        let mut inner = String::new();
        for step in steps {
            t.bad |= step.bad;
            inner.push_str(&step.s);
            inner.push_str("/>");
        }
        if !merged.is_empty() {
            if !g.effects_only {
                merged.push(content.clone());
            }
            inner.push_str("<feMerge>");
            for m in merged {
                inner.push_str(&Tag::new("feMergeNode").attr("in", &m).s);
                inner.push_str("/>");
            }
            inner.push_str("</feMerge>");
        }
        self.def(t, &inner, "filter");
        id
    }

    /// The mask of group `g`, over its items' and its mask's bounds in the parent's points; the mask's items in the
    /// group's own frame, its brightness the cut when it holds `Luma` and its alpha otherwise.
    fn mask(&mut self, g: &Group, m: &Group) -> String {
        let id = self.define(Def::Mask);
        let luma = m.effects.contains(&Effect::Luma);
        let content = Group {
            effects: m
                .effects
                .iter()
                .copied()
                .filter(|e| *e != Effect::Luma)
                .collect(),
            ..m.clone()
        };
        let reach = g
            .items
            .iter()
            .filter_map(bounds)
            .chain(crate::hit::group_bounds(m))
            .reduce(|a, b| a.union(b))
            .map(|b| g.transform.transform_rect_bbox(b));
        let mut t = Tag::new("mask")
            .attr("id", &id)
            .attr("maskUnits", "userSpaceOnUse");
        if let Some(r) = reach {
            t = t.rect(r);
        }
        let t = t.attr(
            "style",
            if luma {
                "mask-type:luminance"
            } else {
                "mask-type:alpha"
            },
        );
        let saved = std::mem::take(&mut self.body);
        let framed = g.transform != Affine::IDENTITY;
        if framed {
            self.put(
                Tag::new("g").matrix("transform", g.transform.as_coeffs()),
                ">",
            );
        }
        self.item(&Draw::Group(content.into()));
        if framed {
            self.body.push_str("</g>");
        }
        let inner = std::mem::replace(&mut self.body, saved);
        self.def(t, &inner, "mask");
        id
    }

    /// Item `d` alone as a PNG picture over its bounds, grown by a shape's shadow and glow.
    fn picture(&mut self, d: &Draw) {
        let Some(b) = bounds(d) else {
            return;
        };
        let grow = match d {
            Draw::Shape { effects, .. } => {
                let fx = effects.sanitized();
                let blur = fx.shadow.map_or(0.0, |s| s.blur) + fx.glow.map_or(0.0, |g| g.size);
                2.0 * f64::from(blur.abs())
            }
            _ => 0.0,
        };
        let b = b.inflate(grow, grow);
        let area = ew_geom::Rect::new(
            b.x0 as f32,
            b.y0 as f32,
            b.width() as f32,
            b.height() as f32,
        );
        let sides = [area.x, area.y, area.w, area.h];
        if !sides.iter().all(|v| v.is_finite()) || area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let opts = PaintOptions::default();
        let png = render_items(
            std::slice::from_ref(d),
            self.media,
            area,
            PICTURE_SCALE,
            &opts,
        )
        .to_png();
        if png.is_empty() {
            return;
        }
        let href = format!("data:image/png;base64,{}", STANDARD.encode(&png));
        let t = Tag::new("image")
            .rect(b)
            .attr("preserveAspectRatio", "none")
            .attr("href", &href);
        self.put(t, "/>");
        self.pictures += 1;
    }
}

/// A number with at most 4 decimals, no trailing zeros and no "-0"; none when it is not finite.
fn num(v: f64) -> Option<String> {
    if !v.is_finite() {
        return None;
    }
    let mut s = format!("{v:.4}");
    if s.contains('.') {
        let kept = s.trim_end_matches('0').trim_end_matches('.').len();
        s.truncate(kept);
    }
    if s == "-0" {
        s = "0".to_string();
    }
    Some(s)
}

/// `p` as path data (M, L, Q, C and Z); none when a number is not finite.
fn data(p: &BezPath) -> Option<String> {
    let pt = |p: Point| Some(format!("{} {}", num(p.x)?, num(p.y)?));
    let mut out = Vec::with_capacity(p.elements().len());
    for el in p.elements() {
        out.push(match *el {
            PathEl::MoveTo(a) => format!("M{}", pt(a)?),
            PathEl::LineTo(a) => format!("L{}", pt(a)?),
            PathEl::QuadTo(a, b) => format!("Q{} {}", pt(a)?, pt(b)?),
            PathEl::CurveTo(a, b, c) => format!("C{} {} {}", pt(a)?, pt(b)?, pt(c)?),
            PathEl::ClosePath => "Z".to_string(),
        });
    }
    Some(out.join(" "))
}

/// `s` as XML text: the five markup characters escaped and the control characters XML refuses left out.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Part name `name` as an id no part before it has: every character outside A to Z, a to z, 0 to 9, `_`, `-` and `.` as
/// `_`, a `_` first when it is empty or starts with a digit, and `-2`, `-3` and on after a repeat.
fn layer_id(name: &str, taken: &[String]) -> String {
    let mut id: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()) {
        id.insert(0, '_');
    }
    if !taken.contains(&id) {
        return id;
    }
    (2u64..)
        .map(|n| format!("{id}-{n}"))
        .find(|c| !taken.contains(c))
        .unwrap_or(id)
}

/// The dashes the painter strokes `path` with, in points: none when they cannot be drawn.
fn dashes(dash: &[f32], path: &BezPath) -> Vec<f64> {
    crate::safe_dashes(
        dash.iter().map(|v| f64::from(*v)),
        crate::path_len_bound(path),
    )
}

/// The mitre limit the painter strokes with.
fn miter(m: f32) -> f32 {
    if m.is_finite() {
        m.clamp(1.0, 100.0)
    } else {
        4.0
    }
}

fn cap_of(c: LineCap) -> Cap {
    match c {
        LineCap::Flat => Cap::Butt,
        LineCap::Square => Cap::Square,
        LineCap::Round => Cap::Round,
    }
}

fn join_name(j: Join) -> &'static str {
    match j {
        Join::Miter => "miter",
        Join::Round => "round",
        Join::Bevel => "bevel",
    }
}

fn cap_name(c: Cap) -> &'static str {
    match c {
        Cap::Butt => "butt",
        Cap::Round => "round",
        Cap::Square => "square",
    }
}

/// CSS's name for blend `b`; none for Normal.
fn blend_name(b: Blend) -> Option<&'static str> {
    Some(match b {
        Blend::Normal => return None,
        Blend::Multiply => "multiply",
        Blend::Screen => "screen",
        Blend::Overlay => "overlay",
        Blend::Darken => "darken",
        Blend::Lighten => "lighten",
        Blend::ColorDodge => "color-dodge",
        Blend::ColorBurn => "color-burn",
        Blend::HardLight => "hard-light",
        Blend::SoftLight => "soft-light",
        Blend::Difference => "difference",
        Blend::Exclusion => "exclusion",
        Blend::Hue => "hue",
        Blend::Saturation => "saturation",
        Blend::Color => "color",
        Blend::Luminosity => "luminosity",
    })
}
