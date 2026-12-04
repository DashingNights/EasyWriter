//! Drawing state shared by the WMF and EMF readers: window/viewport mapping and the EMF world
//! transform, pen and brush selection through an object table, the DC save stack and path brackets.
//! Output is device-space items; `lib.rs` maps them into the picture frame.

use crate::dib::Rgba;
use crate::geom::{Op, P};
use crate::{MAX_BYTES, MAX_ITEMS, MAX_OBJECTS, MAX_PATH_OPS, MAX_STACK};

pub(crate) const MM_TEXT: u32 = 1;
const MM_ISOTROPIC: u32 = 7;
const MM_ANISOTROPIC: u32 = 8;
const STOCK: u32 = 0x8000_0000;
pub(crate) const PS_NULL: u32 = 5;
/// Pen style bits; the rest of the style word holds end-cap, join and type flags.
pub(crate) const PS_STYLE_MASK: u32 = 0x0f;
const BS_SOLID: u32 = 0;
pub(crate) const BS_NULL: u32 = 1;
const WINDING: u32 = 2;
/// SETROP2 mix mode that leaves the destination alone: outlines and fills draw nothing.
const R2_NOP: u32 = 11;
const PATCOPY: u32 = 0x00f0_0021;
const BLACKNESS: u32 = 0x0000_0042;
const WHITENESS: u32 = 0x00ff_0062;
/// SETTEXTALIGN: draw at and update the current point.
const TA_UPDATECP: u32 = 1;
/// LogFont lfCharSet of a symbol font, whose ANSI strings are glyph codes.
const SYMBOL_CHARSET: u8 = 2;
/// Font height (cell height, logical units) of the default font, used for a height of 0.
const DEFAULT_FONT_HEIGHT: f64 = 16.0;
/// Face used when a font names none.
const DEFAULT_FONT_FACE: &str = "Arial";
/// Device pixels per millimetre assumed for WMF (96 dpi), and for EMF files without a device size.
const DEFAULT_PX_PER_MM: f64 = 96.0 / 25.4;

/// Affine transform `[m11, m12, m21, m22, dx, dy]` in EMF XFORM order: `x' = x·m11 + y·m21 + dx`.
pub(crate) type Xform = [f64; 6];
const IDENTITY: Xform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `a` then `b` in EMF row-vector convention: the matrix product `a × b`.
pub(crate) fn mul(a: Xform, b: Xform) -> Xform {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pen {
    pub style: u32,
    /// Logical width; 0 means a cosmetic one-pixel hairline.
    pub width: f64,
    pub color: [u8; 4],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Brush {
    pub style: u32,
    pub color: [u8; 4],
}

/// A logical font (EMF LogFont, WMF Font): height in logical units (negative = character height, positive =
/// cell height, 0 = default), escapement in tenths of a degree, face name as UTF-16 (NUL-padded), and
/// the character set, which decodes WMF's ANSI strings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Font {
    pub height: i32,
    pub escapement: i32,
    pub weight: i32,
    pub italic: bool,
    pub face: [u16; 32],
    pub charset: u8,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Obj {
    Pen(Pen),
    Brush(Brush),
    Font(Font),
    /// Palettes, pattern brushes and regions: they take a table slot but draw nothing.
    Other,
}

/// Converts a COLORREF (0x00BBGGRR) to opaque RGBA.
pub(crate) fn colorref(c: u32) -> [u8; 4] {
    [
        (c & 0xff) as u8,
        ((c >> 8) & 0xff) as u8,
        ((c >> 16) & 0xff) as u8,
        255,
    ]
}

/// Millimetres per logical unit of the metric map modes (LOMETRIC, HIMETRIC, LOENGLISH, HIENGLISH, TWIPS).
fn metric_mm(mode: u32) -> Option<f64> {
    match mode {
        2 => Some(0.1),
        3 => Some(0.01),
        4 => Some(25.4 / 100.0),
        5 => Some(25.4 / 1000.0),
        6 => Some(25.4 / 1440.0),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Mapping {
    wo: P,
    we: P,
    vo: P,
    ve: P,
    mode: u32,
    world: Xform,
    /// Device pixels per millimetre on each axis (EMF: from szlDevice and szlMillimeters).
    px_mm: P,
}

impl Mapping {
    fn identity() -> Self {
        Mapping {
            wo: (0.0, 0.0),
            we: (1.0, 1.0),
            vo: (0.0, 0.0),
            ve: (1.0, 1.0),
            mode: MM_TEXT,
            world: IDENTITY,
            px_mm: (DEFAULT_PX_PER_MM, DEFAULT_PX_PER_MM),
        }
    }

    /// Logical point to device point: world transform, then window to viewport.
    pub fn device(&self, p: P) -> P {
        let w = self.world;
        let (x, y) = (
            p.0 * w[0] + p.1 * w[2] + w[4],
            p.0 * w[1] + p.1 * w[3] + w[5],
        );
        let (sx, sy) = self.ratios();
        (
            (x - self.wo.0) * sx + self.vo.0,
            (y - self.wo.1) * sy + self.vo.1,
        )
    }

    /// Window-to-viewport scale per axis. MM_TEXT fixes the scale at 1; the metric modes use a fixed
    /// scale with y up; MM_ISOTROPIC uses one scale on both axes (the smaller magnitude, each axis's
    /// sign kept); anisotropic and unknown modes use the extents as given.
    fn ratios(&self) -> (f64, f64) {
        if self.mode == MM_TEXT {
            return (1.0, 1.0);
        }
        if let Some(mm) = metric_mm(self.mode) {
            return (mm * self.px_mm.0, -mm * self.px_mm.1);
        }
        let (rx, ry) = (ratio(self.ve.0, self.we.0), ratio(self.ve.1, self.we.1));
        if self.mode == MM_ISOTROPIC {
            let s = rx.abs().min(ry.abs());
            return (if rx < 0.0 { -s } else { s }, if ry < 0.0 { -s } else { s });
        }
        (rx, ry)
    }

    /// Approximate device length per logical length, for pen widths.
    fn scale(&self) -> f64 {
        let w = self.world;
        let det = (w[0] * w[3] - w[1] * w[2]).abs().sqrt();
        let (sx, sy) = self.ratios();
        det * (sx.abs() + sy.abs()) / 2.0
    }

    /// True when the window-to-viewport extents set the scale (the isotropic and anisotropic modes).
    pub fn uses_extents(&self) -> bool {
        matches!(self.mode, MM_ISOTROPIC | MM_ANISOTROPIC)
    }

    pub fn window_ext(&self) -> P {
        self.we
    }

    pub fn viewport_ext(&self) -> P {
        self.ve
    }

    /// The window in device units as `[x, y, w, h]` with positive extents, used as the picture frame
    /// of a plain WMF.
    pub fn window_rect(&self) -> [f64; 4] {
        let a = self.device(self.wo);
        let b = self.device((self.wo.0 + self.we.0, self.wo.1 + self.we.1));
        [
            a.0.min(b.0),
            a.1.min(b.1),
            (b.0 - a.0).abs(),
            (b.1 - a.1).abs(),
        ]
    }
}

fn ratio(num: f64, den: f64) -> f64 {
    if den == 0.0 { 1.0 } else { num / den }
}

/// Output of drawing, in device units. Path points are already mapped; `lib.rs` normalises them.
pub(crate) enum Raw {
    Path {
        ops: Vec<Op>,
        fill: Option<[u8; 4]>,
        stroke: Option<([u8; 4], f64)>,
        even_odd: bool,
    },
    Bitmap {
        rect: [f64; 4],
        img: Rgba,
    },
    Text(RawText),
}

/// A text run in device units: the reference point, the font height along the text's up direction,
/// the baseline angle (radians, clockwise in y-down space) and per-character advances.
pub(crate) struct RawText {
    pub text: String,
    pub ansi: Option<crate::Ansi>,
    pub origin: P,
    pub size: f64,
    pub cell: bool,
    pub angle: f64,
    pub dx: Vec<f64>,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub color: [u8; 4],
    pub align: u32,
}

#[derive(Clone)]
struct Saved {
    map: Mapping,
    pen: Pen,
    brush: Brush,
    even_odd: bool,
    nop: bool,
    font: Option<Font>,
    text_color: [u8; 4],
    text_align: u32,
    clip: Option<[f64; 4]>,
}

pub(crate) struct Canvas {
    pub items: Vec<Raw>,
    /// The clip each item was drawn under, one per item: a device-space box `[x0, y0, x1, y1]`, or None.
    pub clips: Vec<Option<[f64; 4]>>,
    pub map: Mapping,
    /// True once SETWINDOWEXT was seen, so a plain WMF has a frame to use.
    pub window_set: bool,
    /// True once the file set the viewport extent itself (not the player, see [`Canvas::play_into`]).
    pub viewport_set: bool,
    saved: Vec<Saved>,
    /// Bytes held by the items so far (path ops and pixels), capped at [`MAX_BYTES`].
    used: usize,
    objects: Vec<Option<Obj>>,
    /// Indices below `objects.len()` that hold no object, so the WMF handle table finds its lowest
    /// free slot without scanning.
    free: std::collections::BTreeSet<usize>,
    /// Table slots examined by `add_object(None, ..)`; the tests assert it stays constant per call.
    #[cfg(test)]
    pub slot_probes: usize,
    pen: Pen,
    brush: Brush,
    even_odd: bool,
    /// The mix mode is R2_NOP: shapes draw nothing.
    nop: bool,
    /// The selected font; None is the default font.
    font: Option<Font>,
    text_color: [u8; 4],
    /// SETTEXTALIGN flags (TA_*).
    text_align: u32,
    /// The clip rectangle as a device-space box; None draws everywhere.
    clip: Option<[f64; 4]>,
    pos: P,
    in_path: bool,
    path: Vec<Op>,
    full: bool,
}

impl Canvas {
    pub fn new() -> Self {
        Canvas {
            items: Vec::new(),
            clips: Vec::new(),
            map: Mapping::identity(),
            window_set: false,
            viewport_set: false,
            saved: Vec::new(),
            used: 0,
            objects: Vec::new(),
            free: std::collections::BTreeSet::new(),
            #[cfg(test)]
            slot_probes: 0,
            pen: Pen {
                style: 0,
                width: 0.0,
                color: [0, 0, 0, 255],
            },
            brush: Brush {
                style: BS_SOLID,
                color: [255, 255, 255, 255],
            },
            even_odd: true,
            nop: false,
            font: None,
            text_color: [0, 0, 0, 255],
            text_align: 0,
            clip: None,
            pos: (0.0, 0.0),
            in_path: false,
            path: Vec::new(),
            full: false,
        }
    }

    /// True once the item cap is hit; the readers stop there and keep what they have.
    pub fn full(&self) -> bool {
        self.full
    }

    fn push(&mut self, raw: Raw) {
        let cost = match &raw {
            // What is held, capacity and all.
            Raw::Path { ops, .. } => ops.capacity().saturating_mul(std::mem::size_of::<Op>()),
            Raw::Bitmap { img, .. } => img.px.capacity(),
            Raw::Text(t) => t
                .text
                .capacity()
                .saturating_add(t.font.capacity())
                .saturating_add(t.dx.capacity().saturating_mul(std::mem::size_of::<f64>())),
        };
        if self.items.len() >= MAX_ITEMS || self.used.saturating_add(cost) > MAX_BYTES {
            self.full = true;
        } else {
            self.used += cost;
            self.items.push(raw);
            self.clips.push(self.clip);
        }
    }

    pub fn set_window_org(&mut self, p: P) {
        self.map.wo = p;
    }

    pub fn set_window_ext(&mut self, e: P) {
        self.map.we = e;
        self.window_set = true;
    }

    pub fn set_viewport_org(&mut self, p: P) {
        self.map.vo = p;
    }

    pub fn set_viewport_ext(&mut self, e: P) {
        self.map.ve = e;
        self.viewport_set = true;
    }

    /// Sets up the mapping the way a player does before it plays a WMF into a target: anisotropic,
    /// `window` (`[x, y, w, h]` in logical units) onto a viewport of `size` at the origin. The file's
    /// own window records then replace the window; the viewport stays unless the file sets one.
    /// Without a window (a plain WMF) only the viewport extent is set: the map mode and viewport
    /// origin stay the file's.
    pub fn play_into(&mut self, window: Option<[f64; 4]>, size: P) {
        if let Some([x, y, w, h]) = window {
            self.map.mode = MM_ANISOTROPIC;
            self.map.wo = (x, y);
            self.map.we = (w, h);
            self.map.vo = (0.0, 0.0);
        }
        self.map.ve = size;
    }

    pub fn set_map_mode(&mut self, mode: u32) {
        self.map.mode = mode;
    }

    /// Device pixels per millimetre (x, y) for the metric map modes. Ignored unless both are positive.
    pub fn set_device_mm(&mut self, px_mm: P) {
        if px_mm.0.is_finite() && px_mm.1.is_finite() && px_mm.0 > 0.0 && px_mm.1 > 0.0 {
            self.map.px_mm = px_mm;
        }
    }

    pub fn set_polyfill(&mut self, mode: u32) {
        self.even_odd = mode != WINDING;
    }

    /// SETROP2: only R2_NOP changes what is drawn (nothing); the other mix modes draw as copy.
    pub fn set_rop2(&mut self, mode: u32) {
        self.nop = mode == R2_NOP;
    }

    /// EMF SETWORLDTRANSFORM (`mode` 4) and MODIFYWORLDTRANSFORM (1 identity, 2 left, 3 right, 4 set).
    /// An unknown mode leaves the world transform as it was.
    pub fn modify_world(&mut self, x: Xform, mode: u32) {
        match mode {
            1 => self.map.world = IDENTITY,
            2 => self.map.world = mul(x, self.map.world),
            3 => self.map.world = mul(self.map.world, x),
            4 => self.map.world = x,
            _ => {}
        }
    }

    /// Pushes the drawing state. Past [`MAX_STACK`] levels the parse stops, since later restores
    /// could no longer match the file.
    pub fn save_dc(&mut self) {
        if self.saved.len() < MAX_STACK {
            self.saved.push(Saved {
                map: self.map,
                pen: self.pen,
                brush: self.brush,
                even_odd: self.even_odd,
                nop: self.nop,
                font: self.font,
                text_color: self.text_color,
                text_align: self.text_align,
                clip: self.clip,
            });
        } else {
            self.full = true;
        }
    }

    /// Negative `n` pops `-n` levels; positive `n` restores absolute level `n`.
    pub fn restore_dc(&mut self, n: i32) {
        let idx = if n < 0 {
            self.saved.len().checked_sub(n.unsigned_abs() as usize)
        } else {
            (n as usize).checked_sub(1)
        };
        let Some(idx) = idx else { return };
        let Some(s) = self.saved.get(idx).cloned() else {
            return;
        };
        self.saved.truncate(idx);
        self.map = s.map;
        self.pen = s.pen;
        self.brush = s.brush;
        self.even_odd = s.even_odd;
        self.nop = s.nop;
        self.font = s.font;
        self.text_color = s.text_color;
        self.text_align = s.text_align;
        self.clip = s.clip;
    }

    /// Stores an object in `slot` (EMF index), or in the lowest free slot (WMF handle table).
    pub fn add_object(&mut self, slot: Option<usize>, obj: Obj) {
        match slot {
            Some(i) if i < MAX_OBJECTS => {
                // Growing the table leaves the slots between the old end and `i` free.
                self.free.extend(self.objects.len()..i);
                if self.objects.len() <= i {
                    self.objects.resize(i + 1, None);
                }
                self.free.remove(&i);
                if let Some(s) = self.objects.get_mut(i) {
                    *s = Some(obj);
                }
            }
            Some(_) => {}
            None => match self.free.pop_first() {
                Some(i) => {
                    #[cfg(test)]
                    {
                        self.slot_probes += 1;
                    }
                    if let Some(s) = self.objects.get_mut(i) {
                        *s = Some(obj);
                    }
                }
                None if self.objects.len() < MAX_OBJECTS => self.objects.push(Some(obj)),
                None => {}
            },
        }
    }

    pub fn delete_object(&mut self, i: u32) {
        let i = i as usize;
        if let Some(s) = self.objects.get_mut(i) {
            *s = None;
            self.free.insert(i);
        }
    }

    /// Selects an object by index; indices with the high bit set are stock objects.
    pub fn select(&mut self, i: u32) {
        if i & STOCK != 0 {
            return self.select_stock(i & !STOCK);
        }
        match self.objects.get(i as usize).copied().flatten() {
            Some(Obj::Pen(p)) => self.pen = p,
            Some(Obj::Brush(b)) => self.brush = b,
            Some(Obj::Font(f)) => self.font = Some(f),
            Some(Obj::Other) | None => {}
        }
    }

    fn select_stock(&mut self, i: u32) {
        let white = [255, 255, 255, 255];
        let black = [0, 0, 0, 255];
        let gray = |v: u8| Brush {
            style: BS_SOLID,
            color: [v, v, v, 255],
        };
        match i {
            0 | 18 => {
                self.brush = Brush {
                    style: BS_SOLID,
                    color: white,
                }
            }
            1 => self.brush = gray(192),
            2 => self.brush = gray(128),
            3 => self.brush = gray(64),
            4 => {
                self.brush = Brush {
                    style: BS_SOLID,
                    color: black,
                }
            }
            5 => {
                self.brush = Brush {
                    style: BS_NULL,
                    color: black,
                }
            }
            6 => {
                self.pen = Pen {
                    style: 0,
                    width: 0.0,
                    color: white,
                }
            }
            7 | 19 => {
                self.pen = Pen {
                    style: 0,
                    width: 0.0,
                    color: black,
                }
            }
            8 => {
                self.pen = Pen {
                    style: PS_NULL,
                    width: 0.0,
                    color: black,
                }
            }
            // The stock fonts (OEM, ANSI, system, device default...): the default font.
            10..=17 => self.font = None,
            _ => {}
        }
    }

    fn map_op(&self, op: Op) -> Op {
        match op {
            Op::M(p) => Op::M(self.map.device(p)),
            Op::L(p) => Op::L(self.map.device(p)),
            Op::C(a, b, c) => Op::C(self.map.device(a), self.map.device(b), self.map.device(c)),
            Op::Z => Op::Z,
        }
    }

    fn fill_color(&self) -> Option<[u8; 4]> {
        (self.brush.style == BS_SOLID).then_some(self.brush.color)
    }

    fn stroke_pen(&self) -> Option<([u8; 4], f64)> {
        if (self.pen.style & PS_STYLE_MASK) == PS_NULL {
            return None;
        }
        // A cosmetic pen (width 0) stays 0: the renderers draw that as a hairline.
        let w = if self.pen.width == 0.0 {
            0.0
        } else {
            self.pen.width.abs() * self.map.scale()
        };
        Some((self.pen.color, w))
    }

    fn push_path_ops(&mut self, ops: impl IntoIterator<Item = Op>) {
        for op in ops {
            if self.path.len() >= MAX_PATH_OPS {
                return;
            }
            self.path.push(op);
        }
    }

    /// Draws logical-space ops with the current pen (`stroke`) and brush (`fill`), or appends them to
    /// the open path bracket, where fill and stroke wait for FILLPATH/STROKEPATH.
    pub fn shape(&mut self, mut dev: Vec<Op>, fill: bool, stroke: bool) {
        // Maps in place: the caller's vector becomes the device-space path, no second copy.
        for op in &mut dev {
            *op = self.map_op(*op);
        }
        if self.in_path {
            return self.push_path_ops(dev);
        }
        if self.nop {
            return;
        }
        let fill = if fill { self.fill_color() } else { None };
        let stroke = if stroke { self.stroke_pen() } else { None };
        if (fill.is_none() && stroke.is_none()) || dev.len() < 2 {
            return;
        }
        let even_odd = self.even_odd;
        self.push(Raw::Path {
            ops: dev,
            fill,
            stroke,
            even_odd,
        });
    }

    pub fn move_to(&mut self, p: P) {
        if self.in_path {
            self.push_path_ops([Op::M(self.map.device(p))]);
        }
        self.pos = p;
    }

    /// LINETO from the current point, then moves the current point to `p`.
    pub fn line_to(&mut self, p: P) {
        self.line_chain(&[p], false, true);
    }

    /// Lines from the current point through `pts` (POLYLINETO), or a polyline from the current point.
    pub fn line_chain(&mut self, pts: &[P], fill: bool, stroke: bool) {
        // Inside an open bracket the path already ends at the current point, so no MoveTo is needed.
        let mut ops = if self.in_path && !self.path.is_empty() {
            Vec::new()
        } else {
            vec![Op::M(self.pos)]
        };
        ops.extend(pts.iter().map(|p| Op::L(*p)));
        if let Some(last) = pts.last() {
            self.pos = *last;
        }
        self.shape(ops, fill, stroke);
    }

    /// POLYBEZIER: cubic segments that start a new figure at `from`. The current point is unchanged.
    pub fn bezier(&mut self, from: P, pts: &[P]) {
        let mut ops = vec![Op::M(from)];
        ops.extend(cubics(pts));
        self.shape(ops, false, true);
    }

    /// POLYBEZIERTO: cubic segments from the current point through groups of three control or end
    /// points; the current point moves to the last point. Inside an open bracket the path already
    /// ends at the current point, so no MoveTo is needed.
    pub fn bezier_to(&mut self, pts: &[P]) {
        let mut ops = if self.in_path && !self.path.is_empty() {
            Vec::new()
        } else {
            vec![Op::M(self.pos)]
        };
        ops.extend(cubics(pts));
        if let Some(last) = pts.last() {
            self.pos = *last;
        }
        self.shape(ops, false, true);
    }

    pub fn poly(&mut self, pts: &[P], close: bool, fill: bool, stroke: bool) {
        let Some(first) = pts.first() else { return };
        let mut ops = vec![Op::M(*first)];
        ops.extend(pts.iter().skip(1).map(|p| Op::L(*p)));
        if close {
            ops.push(Op::Z);
        }
        self.shape(ops, fill, stroke);
    }

    pub fn begin_path(&mut self) {
        self.in_path = true;
        self.path.clear();
    }

    pub fn end_path(&mut self) {
        self.in_path = false;
    }

    pub fn close_figure(&mut self) {
        if self.in_path {
            self.push_path_ops([Op::Z]);
        }
    }

    /// FILLPATH, STROKEPATH and STROKEANDFILLPATH: paints the bracketed path and empties it.
    pub fn paint_path(&mut self, fill: bool, stroke: bool) {
        let ops = std::mem::take(&mut self.path);
        if self.nop {
            return;
        }
        let fill = if fill { self.fill_color() } else { None };
        let stroke = if stroke { self.stroke_pen() } else { None };
        if ops.len() < 2 || (fill.is_none() && stroke.is_none()) {
            return;
        }
        let even_odd = self.even_odd;
        self.push(Raw::Path {
            ops,
            fill,
            stroke,
            even_odd,
        });
    }

    /// Fills a logical rectangle `[l, t, r, b]` with the current brush (nothing when it is not solid).
    pub fn fill_brush_rect(&mut self, rect: [f64; 4]) {
        if let Some(color) = self.fill_color() {
            self.fill_rect_with(rect, color);
        }
    }

    /// Fills a logical rectangle `[l, t, r, b]` with a solid colour (ROP fills such as BLACKNESS).
    pub fn fill_rect_with(&mut self, [l, t, r, b]: [f64; 4], color: [u8; 4]) {
        let dev: Vec<Op> = crate::geom::rect(l, t, r, b)
            .iter()
            .map(|o| self.map_op(*o))
            .collect();
        self.push(Raw::Path {
            ops: dev,
            fill: Some(color),
            stroke: None,
            even_odd: true,
        });
    }

    /// Whether a raster operation draws without a source bitmap (PATCOPY, BLACKNESS, WHITENESS).
    pub fn sourceless(rop: u32) -> bool {
        matches!(rop, PATCOPY | BLACKNESS | WHITENESS)
    }

    /// Fills a logical rectangle `[x, y, w, h]` for a source-less raster operation. PATCOPY uses the
    /// brush (when solid); the others fill black or white. Other operations are not handled here.
    pub fn fill_rop(&mut self, [x, y, w, h]: [f64; 4], rop: u32) {
        let rect = [x, y, x + w, y + h];
        match rop {
            PATCOPY => self.fill_brush_rect(rect),
            BLACKNESS => self.fill_rect_with(rect, [0, 0, 0, 255]),
            WHITENESS => self.fill_rect_with(rect, [255, 255, 255, 255]),
            _ => {}
        }
    }

    /// INTERSECTCLIPRECT: the clip becomes its overlap with the logical rectangle `[l, t, r, b]`, kept as
    /// the device-space bounding box of its mapped corners (under a rotated world transform, its bounds).
    pub fn intersect_clip(&mut self, [l, t, r, b]: [f64; 4]) {
        let pts = [(l, t), (r, t), (r, b), (l, b)].map(|p| self.map.device(p));
        let x = pts.map(|p| p.0);
        let y = pts.map(|p| p.1);
        let lo = |v: [f64; 4]| v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = |v: [f64; 4]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        self.intersect_device_clip([lo(x), lo(y), hi(x), hi(y)]);
    }

    /// The clip intersected with a device-space box `[x0, y0, x1, y1]` (EMF clip regions are in device
    /// units). Boxes that do not overlap leave an empty clip, which draws nothing.
    pub fn intersect_device_clip(&mut self, b: [f64; 4]) {
        if !b.iter().all(|v| v.is_finite()) {
            return;
        }
        self.clip = Some(match self.clip {
            None => b,
            Some(c) => {
                let (x0, y0) = (c[0].max(b[0]), c[1].max(b[1]));
                [x0, y0, c[2].min(b[2]).max(x0), c[3].min(b[3]).max(y0)]
            }
        });
    }

    /// Sets the clip to a device-space box, or removes it (EMF EXTSELECTCLIPRGN with RGN_COPY).
    pub fn set_clip(&mut self, b: Option<[f64; 4]>) {
        self.clip = b.filter(|b| b.iter().all(|v| v.is_finite()));
    }

    pub fn set_text_color(&mut self, c: [u8; 4]) {
        self.text_color = c;
    }

    pub fn set_text_align(&mut self, a: u32) {
        self.text_align = a;
    }

    /// Draws `text` at the logical point `at` (the current point with TA_UPDATECP) with the selected
    /// font, text colour and alignment. `dx` holds per-character logical advances (empty for the
    /// font's own); with TA_UPDATECP the current point moves past them.
    pub fn text(&mut self, at: P, text: String, dx: &[f64]) {
        self.run(at, text, None, dx);
    }

    /// [`Canvas::text`] for a run of characters (`text`) or of ANSI bytes the renderer decodes (`ansi`).
    fn run(&mut self, at: P, text: String, ansi: Option<crate::Ansi>, dx: &[f64]) {
        if (text.is_empty() && ansi.is_none()) || self.in_path {
            return;
        }
        let font = self.font.unwrap_or(Font {
            height: 0,
            escapement: 0,
            weight: 400,
            italic: false,
            face: [0; 32],
            charset: 0,
        });
        let at = if self.text_align & TA_UPDATECP != 0 {
            self.pos
        } else {
            at
        };
        if self.text_align & TA_UPDATECP != 0 {
            self.pos = (at.0 + dx.iter().sum::<f64>(), at.1);
        }
        let height = if font.height == 0 {
            DEFAULT_FONT_HEIGHT
        } else {
            f64::from(font.height)
        };
        let origin = self.map.device(at);
        let len = |v: P| {
            let d = self.map.device((at.0 + v.0, at.1 + v.1));
            (d.0 - origin.0).hypot(d.1 - origin.1)
        };
        let base = self.map.device((at.0 + 1.0, at.1));
        let escapement = f64::from(font.escapement) / 10.0;
        let angle = (base.1 - origin.1).atan2(base.0 - origin.0) - escapement.to_radians();
        let size = len((0.0, height.abs()));
        let dx = dx.iter().map(|d| len((*d, 0.0)).copysign(*d)).collect();
        let name = String::from_utf16_lossy(&font.face);
        let name = name.trim_end_matches('\0').trim();
        let raw = RawText {
            text,
            ansi,
            origin,
            size,
            cell: height > 0.0,
            angle: if angle.is_finite() { angle } else { 0.0 },
            dx,
            font: if name.is_empty() {
                DEFAULT_FONT_FACE.to_string()
            } else {
                name.to_string()
            },
            bold: font.weight >= 600,
            italic: font.italic,
            color: self.text_color,
            align: self.text_align,
        };
        if raw.origin.0.is_finite()
            && raw.origin.1.is_finite()
            && raw.size.is_finite()
            && raw.size > 0.0
        {
            self.push(Raw::Text(raw));
        }
    }

    /// Draws an ANSI string (WMF TEXTOUT and EXTTEXTOUT, EMF EXTTEXTOUTA) as [`Canvas::text`] does, by the
    /// selected font's character set: byte for byte (U+0000 to U+00FF) for a symbol font, whose glyphs sit at
    /// those codes, and Windows-1252 for the ANSI, default, OEM and unknown sets. A set with its own code page
    /// (Greek, Cyrillic, Chinese, Japanese and the rest) keeps its bytes for the renderer to decode, since
    /// this reader carries no code page tables. A NUL ends the string; trailing spaces stay, as GDI counts
    /// them in the run's extent.
    pub fn text_ansi(&mut self, at: P, bytes: &[u8], dx: &[f64]) {
        let bytes = bytes.split(|b| *b == 0).next().unwrap_or(&[]);
        if bytes.is_empty() {
            return;
        }
        let dx = dx.get(..bytes.len()).unwrap_or(&[]);
        let charset = self.font.map_or(0, |f| f.charset);
        if let Some(code_page) = code_page(charset) {
            self.run(
                at,
                String::new(),
                Some(crate::Ansi {
                    code_page,
                    bytes: bytes.to_vec(),
                }),
                dx,
            );
        } else {
            let text = bytes
                .iter()
                .map(|&b| {
                    if charset == SYMBOL_CHARSET {
                        char::from(b)
                    } else {
                        cp1252(b)
                    }
                })
                .collect();
            self.run(at, text, None, dx);
        }
    }

    /// Runs `draw` with the clip narrowed to the logical rectangle `rect` (EXTTEXTOUT with ETO_CLIPPED), then
    /// puts the clip back.
    pub fn clipped(&mut self, rect: Option<[f64; 4]>, draw: impl FnOnce(&mut Self)) {
        let saved = self.clip;
        if let Some(r) = rect {
            self.intersect_clip(r);
        }
        draw(self);
        self.clip = saved;
    }

    /// A bitmap stretched into a logical rectangle `[x, y, w, h]`. A negative extent mirrors the
    /// bitmap, as the mapping does.
    pub fn bitmap(&mut self, rect: [f64; 4], mut img: Rgba) {
        let [x, y, w, h] = rect;
        let a = self.map.device((x, y));
        let b = self.map.device((x + w, y + h));
        crate::dib::flip(&mut img, a.0 > b.0, a.1 > b.1);
        let dev = [
            a.0.min(b.0),
            a.1.min(b.1),
            (b.0 - a.0).abs(),
            (b.1 - a.1).abs(),
        ];
        self.push(Raw::Bitmap { rect: dev, img });
    }
}

/// The Windows code page of a character set (TranslateCharsetInfo) whose ANSI strings are not Windows-1252.
/// None for the ANSI, default, symbol and OEM sets and for unknown ones.
fn code_page(charset: u8) -> Option<u16> {
    Some(match charset {
        77 => 10000,
        128 => 932,
        129 => 949,
        130 => 1361,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        _ => return None,
    })
}

/// Windows-1252 to Unicode: Latin-1 except 0x80 to 0x9F, where the code page puts punctuation and a few
/// letters (its five unassigned codes stay C1 controls).
fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20ac, 0x0081, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x008d, 0x017d, 0x008f, 0x0090, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022,
        0x2013, 0x2014, 0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0x009d, 0x017e, 0x0178,
    ];
    match b {
        0x80..=0x9f => HIGH
            .get(usize::from(b - 0x80))
            .and_then(|u| char::from_u32(u32::from(*u)))
            .unwrap_or(char::REPLACEMENT_CHARACTER),
        _ => char::from(b),
    }
}

/// Cubic segments from groups of three points (control, control, end). A trailing partial group is
/// dropped.
fn cubics(pts: &[P]) -> Vec<Op> {
    let mut ops = Vec::with_capacity(pts.len() / 3);
    let mut it = pts.iter().copied();
    while let (Some(a), Some(b), Some(e)) = (it.next(), it.next(), it.next()) {
        ops.push(Op::C(a, b, e));
    }
    ops
}

#[cfg(test)]
mod object_table_tests {
    use super::*;

    fn pen(id: u32) -> Obj {
        Obj::Pen(Pen {
            style: 0,
            width: 0.0,
            color: [id as u8, (id >> 8) as u8, 0, 255],
        })
    }

    fn id_of(o: &Option<Obj>) -> Option<u32> {
        match o {
            Some(Obj::Pen(p)) => Some(u32::from(p.color[0]) | u32::from(p.color[1]) << 8),
            _ => None,
        }
    }

    /// The table as it was before the free-slot set: a scan from index 0 for every handle-table create.
    struct Naive(Vec<Option<u32>>);

    impl Naive {
        fn add(&mut self, slot: Option<usize>, id: u32) {
            match slot {
                Some(i) if i < MAX_OBJECTS => {
                    if self.0.len() <= i {
                        self.0.resize(i + 1, None);
                    }
                    self.0[i] = Some(id);
                }
                Some(_) => {}
                None => match self.0.iter().position(Option::is_none) {
                    Some(i) => self.0[i] = Some(id),
                    None if self.0.len() < MAX_OBJECTS => self.0.push(Some(id)),
                    None => {}
                },
            }
        }

        fn delete(&mut self, i: u32) {
            if let Some(s) = self.0.get_mut(i as usize) {
                *s = None;
            }
        }
    }

    #[test]
    fn handle_table_picks_the_same_slots_as_the_first_free_scan() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for round in 0..20 {
            // Small tables exercise reuse; some rounds also run past the cap and use explicit EMF slots.
            let span = if round % 2 == 0 {
                12
            } else {
                MAX_OBJECTS as u64 + 50
            };
            let (mut cv, mut naive) = (Canvas::new(), Naive(Vec::new()));
            for id in 0..20_000u32 {
                match rnd(10) {
                    0..=4 => {
                        cv.add_object(None, pen(id));
                        naive.add(None, id);
                    }
                    5 | 6 if round >= 10 => {
                        let slot = rnd(span + 20) as usize;
                        cv.add_object(Some(slot), pen(id));
                        naive.add(Some(slot), id);
                    }
                    _ => {
                        let i = rnd(span + 5) as u32;
                        cv.delete_object(i);
                        naive.delete(i);
                    }
                }
                if id % 500 == 0 || id == 19_999 {
                    let got: Vec<Option<u32>> = cv.objects.iter().map(id_of).collect();
                    assert_eq!(got, naive.0, "round {round}, step {id}");
                }
            }
        }
    }

    #[test]
    fn creating_into_a_full_table_does_not_scan_it() {
        let mut cv = Canvas::new();
        for i in 0..MAX_OBJECTS as u32 {
            cv.add_object(None, pen(i));
        }
        assert_eq!(cv.objects.len(), MAX_OBJECTS);
        let before = cv.slot_probes;
        for i in 0..10_000 {
            cv.add_object(None, pen(i));
        }
        // A scan from index 0 would examine 4096 slots per create; the free set examines none.
        assert_eq!(cv.slot_probes, before);
        cv.delete_object(7);
        cv.add_object(None, pen(99));
        assert_eq!(cv.slot_probes, before + 1);
        assert_eq!(cv.objects.get(7).map(id_of), Some(Some(99)));
    }
}
