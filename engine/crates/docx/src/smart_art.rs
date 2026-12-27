//! SmartArt graphics EasyWriter makes ([`SmartArtSpec`]) as diagram parts (ECMA-376 Part 1 §21.4)
//! and back.
//!
//! EasyWriter lays a graphic out with its own algorithms ([`layout`]: blocks, steps with arrows,
//! a cycle, a tree, a pyramid, a radial, a matrix, overlapping circles) and writes two parts:
//! - the data model ([`data_xml`], `dgm:dataModel`): the document point, which names the layout,
//!   quick style and colours by the identifiers of Word's built-in ones, a node point per item
//!   with its text, and connections that give each item its parent; for a picture layout also Word's
//!   tree of presentation points, each picture on its item's placeholder. No layout, quick style or
//!   colour part is written, so Word lays the graphic out with its own definitions of those;
//! - the drawing ([`drawing_xml`], `dsp:drawing`): every shape already placed, so any reader
//!   shows the graphic as EasyWriter laid it out. EasyWriter draws its own graphics from that same
//!   drawing ([`smart_art_items`]).
//!
//! [`spec_of`] turns a data part back into the model only when writing that model again gives
//! the same markup: a diagram another program made or changed stays read-only.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use ew_doc::graphic::GraphicItem;
use ew_doc::props::Rgb;
use ew_doc::smart_art::{
    ItemLook, MAX_ITEMS, SmartArtColors, SmartArtHang, SmartArtItem, SmartArtLayout, SmartArtSpec,
    SmartArtStyle,
};

use crate::read::diagram::{text_width, wrap};
use crate::xml::{self, El, MAX_DEPTH, Node, W};

const NS_DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const NS_DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// `a:graphicData` URI of a diagram.
pub(crate) const DIAGRAM_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
/// Content types of the two parts.
pub(crate) const DATA_CT: &str =
    "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml";
pub(crate) const DRAWING_CT: &str = "application/vnd.ms-office.drawingml.diagramDrawing+xml";
/// The extension a data model names its drawing in (ECMA-376 extension list, `dsp:dataModelExt`).
const DRAWING_EXT_URI: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
/// The extension Office marks Recolor Pictures with, after the drawing's (`dgm14:recolorImg`).
const RECOLOR_EXT_URI: &str = "{C62137D5-CB1D-491B-B009-E17868A290BF}";
const NS_DGM14: &str = "http://schemas.microsoft.com/office/drawing/2010/diagram";
const EMU_PT: f32 = 12_700.0;
/// Line height as a multiple of the font size (as the drawing reader stacks lines).
const LINE: f32 = 1.2;
/// Largest and smallest text size a graphic is given, points.
const MAX_SIZE: f32 = 24.0;
const MIN_SIZE: f32 = 5.0;
/// A sub-item's text size against its item's.
const CHILD: f32 = 0.8;
/// Model ids of the data model's presentation points start here, between the items' points and the drawing's shapes.
const PRES_IDS: usize = 0x8000;
/// Model ids of a picture layout's tree of presentation points and its connections start here, after the items' own picture
/// points.
const TREE_IDS: usize = PRES_IDS + MAX_ITEMS;
/// Model ids of the drawing's shapes start here (the data model's points are below).
const SHAPE_IDS: usize = 0x10000;

/// The layout's identifier and its gallery category.
fn layout_id(l: SmartArtLayout) -> (&'static str, &'static str) {
    match l {
        SmartArtLayout::BasicList => (
            "urn:microsoft.com/office/officeart/2005/8/layout/default",
            "list",
        ),
        SmartArtLayout::Process => (
            "urn:microsoft.com/office/officeart/2005/8/layout/process1",
            "process",
        ),
        SmartArtLayout::Cycle => (
            "urn:microsoft.com/office/officeart/2005/8/layout/cycle2",
            "cycle",
        ),
        SmartArtLayout::Hierarchy => (
            "urn:microsoft.com/office/officeart/2005/8/layout/hierarchy1",
            "hierarchy",
        ),
        SmartArtLayout::OrgChart => (
            "urn:microsoft.com/office/officeart/2005/8/layout/orgChart1",
            "hierarchy",
        ),
        SmartArtLayout::Pyramid => (
            "urn:microsoft.com/office/officeart/2005/8/layout/pyramid1",
            "pyramid",
        ),
        SmartArtLayout::Radial => (
            "urn:microsoft.com/office/officeart/2005/8/layout/radial1",
            "cycle",
        ),
        SmartArtLayout::Matrix => (
            "urn:microsoft.com/office/officeart/2005/8/layout/matrix3",
            "matrix",
        ),
        SmartArtLayout::Venn => (
            "urn:microsoft.com/office/officeart/2005/8/layout/venn1",
            "relationship",
        ),
        SmartArtLayout::PictureGrid => (
            "urn:microsoft.com/office/officeart/2008/layout/PictureGrid",
            "picture",
        ),
        SmartArtLayout::AlternatingPictureBlocks => (
            "urn:microsoft.com/office/officeart/2008/layout/AlternatingPictureBlocks",
            "picture",
        ),
        SmartArtLayout::SnapshotPictureList => (
            "urn:microsoft.com/office/officeart/2009/3/layout/SnapshotPictureList",
            "picture",
        ),
        SmartArtLayout::CaptionedPictures => (
            "urn:microsoft.com/office/officeart/2008/layout/CaptionedPictures",
            "picture",
        ),
        SmartArtLayout::BendingPictureCaption => (
            "urn:microsoft.com/office/officeart/2008/layout/BendingPictureCaption",
            "picture",
        ),
    }
}

/// The colour definition's identifier and category.
fn colors_id(c: SmartArtColors) -> (String, String) {
    match c {
        SmartArtColors::Colorful => (
            "urn:microsoft.com/office/officeart/2005/8/colors/colorful1".into(),
            "colorful".into(),
        ),
        _ => {
            let n = c.accent(0);
            (
                format!("urn:microsoft.com/office/officeart/2005/8/colors/accent{n}_2"),
                format!("accent{n}"),
            )
        }
    }
}

/// The quick style's identifier: Word's five flat styles, `simple1` to `simple5`.
fn quick_style_id(s: SmartArtStyle) -> &'static str {
    match s {
        SmartArtStyle::SimpleFill => "urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1",
        SmartArtStyle::WhiteOutline => {
            "urn:microsoft.com/office/officeart/2005/8/quickstyle/simple2"
        }
        SmartArtStyle::SubtleEffect => {
            "urn:microsoft.com/office/officeart/2005/8/quickstyle/simple3"
        }
        SmartArtStyle::ModerateEffect => {
            "urn:microsoft.com/office/officeart/2005/8/quickstyle/simple4"
        }
        SmartArtStyle::IntenseEffect => {
            "urn:microsoft.com/office/officeart/2005/8/quickstyle/simple5"
        }
    }
}

/// The theme references (`a:lnRef`, `a:fillRef`, `a:effectRef`) Word's quick style gives a node in the style: indexes into
/// the theme's line, fill and effect styles, 0 for none.
fn style_refs(s: SmartArtStyle) -> [&'static str; 3] {
    match s {
        SmartArtStyle::SimpleFill => ["2", "1", "0"],
        SmartArtStyle::WhiteOutline => ["3", "1", "1"],
        SmartArtStyle::SubtleEffect => ["0", "2", "1"],
        SmartArtStyle::ModerateEffect => ["0", "3", "2"],
        SmartArtStyle::IntenseEffect => ["0", "3", "3"],
    }
}

/// The theme references of a connector, and of any shape that draws no item, in every style.
const PLAIN_REFS: [&str; 3] = ["2", "1", "0"];

/// A branch layout's `dgm:hierBranch` value: none for Standard.
fn hier_branch(h: SmartArtHang) -> Option<&'static str> {
    match h {
        SmartArtHang::Standard => None,
        SmartArtHang::Both => Some("hang"),
        SmartArtHang::Left => Some("l"),
        SmartArtHang::Right => Some("r"),
    }
}

/// Model id number `n` as the GUID form ECMA-376 model ids take.
fn model_id(n: usize) -> String {
    format!("{{5743A57A-0000-4000-8000-{n:012X}}}")
}

// ---- layout ----

/// What a shape is filled or outlined with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Paint {
    None,
    /// Theme accent `n` (1–6), lightened to `tint` (thousandths of a percent kept) when set.
    Accent(usize, Option<u32>),
    /// The theme's light background colour.
    Light,
    /// A fixed colour.
    Rgb(Rgb),
}

/// One shape of a laid-out graphic, in points from the graphic's top-left corner.
#[derive(Clone, Debug)]
struct Sh {
    prst: Cow<'static, str>,
    b: [f32; 4],
    /// Clockwise turn, degrees.
    rot: f32,
    flip_h: bool,
    /// The preset's `adj` value, when not its default.
    adj: Option<i64>,
    fill: Paint,
    /// Fill opacity (thousandths of a percent) for readers that blend.
    alpha: Option<u32>,
    line: Paint,
    line_w: f32,
    /// Paragraphs: text and whether it's a sub-item (smaller, bulleted, left-aligned).
    text: Vec<(String, bool)>,
    /// Where the text goes.
    tb: [f32; 4],
    dark_text: bool,
    /// The item this shape draws, when it draws one.
    item: Option<usize>,
    /// The item's own text colour.
    text_rgb: Option<Rgb>,
    /// The picture (a `Document::media` key) that fills the shape in place of its fill.
    picture: Option<String>,
}

impl Sh {
    /// A filled node shape with a thin light outline.
    fn node(prst: &'static str, b: [f32; 4], accent: usize) -> Sh {
        Sh {
            prst: Cow::Borrowed(prst),
            b,
            rot: 0.0,
            flip_h: false,
            adj: None,
            fill: Paint::Accent(accent, None),
            alpha: None,
            line: Paint::Light,
            line_w: 1.0,
            text: Vec::new(),
            tb: inset(b, 0.06),
            dark_text: false,
            item: None,
            text_rgb: None,
            picture: None,
        }
    }

    /// A straight connector from (`x0`, `y0`) to (`x1`, `y1`).
    fn line(x0: f32, y0: f32, x1: f32, y1: f32, accent: usize) -> Sh {
        let b = [x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()];
        Sh {
            prst: Cow::Borrowed("line"),
            b,
            rot: 0.0,
            flip_h: (x1 - x0) * (y1 - y0) < 0.0,
            adj: None,
            fill: Paint::None,
            alpha: None,
            line: Paint::Accent(accent, Some(60_000)),
            line_w: 1.5,
            text: Vec::new(),
            tb: b,
            dark_text: false,
            item: None,
            text_rgb: None,
            picture: None,
        }
    }

    fn item(mut self, spec: &SmartArtSpec, i: usize, with_children: bool) -> Sh {
        self.text = paras(spec, i, with_children);
        self.item = Some(i);
        self
    }

    fn text_box(mut self, tb: [f32; 4]) -> Sh {
        self.tb = tb;
        self
    }
}

/// `b` shrunk by `f` of its width and height on every side.
fn inset(b: [f32; 4], f: f32) -> [f32; 4] {
    [
        b[0] + b[2] * f,
        b[1] + b[3] * f,
        b[2] * (1.0 - 2.0 * f),
        b[3] * (1.0 - 2.0 * f),
    ]
}

/// The inscribed square's share of a circle's box to leave on each side.
const ROUND_INSET: f32 = 0.15;

/// The text of item `i`: its own line, then the items under it as bulleted sub-items.
fn paras(spec: &SmartArtSpec, i: usize, with_children: bool) -> Vec<(String, bool)> {
    let mut out = vec![(
        spec.items
            .get(i)
            .map(|it| it.text.clone())
            .unwrap_or_default(),
        false,
    )];
    if with_children {
        for j in spec.descendants(i) {
            if let Some(it) = spec.items.get(j) {
                out.push((format!("• {}", it.text), true));
            }
        }
    }
    out
}

/// The top-level items.
fn tops(spec: &SmartArtSpec) -> Vec<usize> {
    spec.items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.level == 0)
        .map(|(i, _)| i)
        .collect()
}

/// The shapes of `spec` laid out in a `w` × `h` points box, back to front.
fn layout(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let ok = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 20_000.0)
        } else {
            0.0
        }
    };
    let (w, h) = (ok(w), ok(h));
    if spec.items.is_empty() || w < 1.0 || h < 1.0 {
        return Vec::new();
    }
    let mut out = match spec.layout {
        SmartArtLayout::BasicList => basic_list(spec, w, h),
        SmartArtLayout::Process => process(spec, w, h),
        SmartArtLayout::Cycle => cycle(spec, w, h),
        SmartArtLayout::Hierarchy => hierarchy(spec, w, h),
        SmartArtLayout::OrgChart => org_chart(spec, w, h),
        SmartArtLayout::Pyramid => pyramid(spec, w, h),
        SmartArtLayout::Radial => radial(spec, w, h),
        SmartArtLayout::Matrix => matrix(spec, w, h),
        SmartArtLayout::Venn => venn(spec, w, h),
        SmartArtLayout::PictureGrid => picture_grid(spec, w, h),
        SmartArtLayout::AlternatingPictureBlocks => alternating_picture_blocks(spec, w, h),
        SmartArtLayout::SnapshotPictureList => snapshot_picture_list(spec, w, h),
        SmartArtLayout::CaptionedPictures => captioned_pictures(spec, w, h),
        SmartArtLayout::BendingPictureCaption => bending_picture_caption(spec, w, h),
    };
    apply_style(spec, &mut out);
    dress(spec, &mut out);
    if spec.rtl {
        mirror(&mut out, w);
    }
    out
}

fn grow(b: [f32; 4], k: f32) -> [f32; 4] {
    [
        b[0] - b[2] * (k - 1.0) / 2.0,
        b[1] - b[3] * (k - 1.0) / 2.0,
        b[2] * k,
        b[3] * k,
    ]
}

/// Gives every outlined item shape the outline Word's style draws with its default theme: line style 2 (1 pt) for Simple
/// Fill, line style 3 (1.5 pt) for White Outline, and none for the Effect styles. An item whose own look sets a line colour
/// or width keeps the layout's outline under an Effect style, for [`dress`] to draw its line on.
fn apply_style(spec: &SmartArtSpec, shapes: &mut [Sh]) {
    for sh in shapes.iter_mut().filter(|sh| sh.line != Paint::None) {
        let Some(it) = sh.item.and_then(|i| spec.items.get(i)) else {
            continue;
        };
        match spec.style {
            SmartArtStyle::SimpleFill => {}
            SmartArtStyle::WhiteOutline => sh.line_w = 1.5,
            SmartArtStyle::SubtleEffect
            | SmartArtStyle::ModerateEffect
            | SmartArtStyle::IntenseEffect => {
                let own = it.look.as_deref().map(ItemLook::parse);
                if !own.is_some_and(|l| l.line.is_some() || l.line_width.is_some()) {
                    sh.line = Paint::None;
                }
            }
        }
    }
}

/// Applies each item's own look. A fill goes only on a shape the layout filled and a line on one it outlined, so a Venn
/// item's look reaches its circle and leaves its plain text box alone.
fn dress(spec: &SmartArtSpec, shapes: &mut [Sh]) {
    for sh in shapes.iter_mut() {
        let Some(i) = sh.item else { continue };
        let Some(it) = spec.items.get(i) else {
            continue;
        };
        let Some(t) = it.look.as_deref() else {
            continue;
        };
        let l = ItemLook::parse(t);
        if let Some(pct) = l.scale {
            let k = f32::from(pct) / 100.0;
            sh.b = grow(sh.b, k);
            sh.tb = grow(sh.tb, k);
        }
        let drawn = sh.fill != Paint::None || sh.line != Paint::None;
        if drawn && let Some(p) = l.shape {
            sh.prst = Cow::Owned(p);
            sh.adj = None;
        }
        if sh.fill != Paint::None {
            if l.no_fill {
                sh.fill = Paint::None;
            } else if let Some(c) = l.fill {
                sh.fill = Paint::Rgb(c);
                sh.alpha = None;
            }
        }
        if sh.line != Paint::None {
            if let Some(v) = l.line_width {
                sh.line_w = f32::from(v) / 100.0;
            }
            if l.no_line {
                sh.line = Paint::None;
            } else if let Some(c) = l.line {
                sh.line = Paint::Rgb(c);
            }
        }
        if !sh.text.is_empty() {
            sh.text_rgb = l.text_color;
        }
    }
}

/// Mirrors the whole graphic left to right. Text keeps reading the same way: only the boxes move.
fn mirror(shapes: &mut [Sh], w: f32) {
    for sh in shapes.iter_mut() {
        sh.b[0] = w - sh.b[0] - sh.b[2];
        sh.tb[0] = w - sh.tb[0] - sh.tb[2];
        sh.flip_h = !sh.flip_h;
        sh.rot = -sh.rot;
    }
}

/// Each item's shape once, as (item index, [x, y, w, h] in points from the graphic's top-left corner).
pub fn smart_art_boxes(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<(usize, [f32; 4])> {
    let mut out: Vec<(usize, [f32; 4])> = Vec::new();
    let mut seen = [false; MAX_ITEMS];
    for sh in layout(spec, w, h) {
        if let Some(i) = sh.item
            && i < MAX_ITEMS
            && !seen[i]
        {
            seen[i] = true;
            out.push((i, sh.b));
        }
    }
    out
}

/// Blocks of 3:2 in rows, as large as fit; the last row centred.
fn basic_list(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let tops = tops(spec);
    let n = tops.len().max(1);
    let size = |c: usize| {
        let r = n.div_ceil(c);
        let bw = (w / c as f32 * 0.9).min(h / r as f32 * 0.9 * 1.5);
        (bw, bw / 1.5)
    };
    let cols = (1..=n)
        .max_by(|a, b| (size(*a).0).total_cmp(&size(*b).0))
        .unwrap_or(1);
    let rows = n.div_ceil(cols);
    let (bw, bh) = size(cols);
    let (gx, gy) = (bw * 0.1, bh * 0.1);
    let y0 = (h - (rows as f32 * bh + (rows - 1) as f32 * gy)) / 2.0;
    let mut out = Vec::new();
    for (k, &i) in tops.iter().enumerate() {
        let (r, c) = (k / cols, k % cols);
        let in_row = if r + 1 == rows { n - r * cols } else { cols };
        let x0 = (w - (in_row as f32 * bw + (in_row - 1) as f32 * gx)) / 2.0;
        let b = [x0 + c as f32 * (bw + gx), y0 + r as f32 * (bh + gy), bw, bh];
        out.push(Sh::node("rect", b, spec.colors.accent(k)).item(spec, i, true));
    }
    out
}

/// Pictures in a grid, each under its caption, Word's Picture Grid. In picture sides s a cell is 1 wide and 1.18 high (a
/// caption of 0.15, a gap of 0.03, the square picture) and cells are 0.1 apart across and down; the column count is the first
/// that gives the largest picture, and the grid and a last row that is not full are centred.
fn picture_grid(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    const CAPTION: f32 = 0.15;
    const ABOVE: f32 = 0.03;
    const GAP: f32 = 0.1;
    const CELL_H: f32 = 1.0 + CAPTION + ABOVE;
    let tops = tops(spec);
    let n = tops.len().max(1);
    let side = |cols: usize| {
        let (c, r) = (cols as f32, n.div_ceil(cols) as f32);
        (w / (c + GAP * (c - 1.0))).min(h / (CELL_H * r + GAP * (r - 1.0)))
    };
    let cols = (2..=n).fold(1, |best, c| if side(c) > side(best) { c } else { best });
    let rows = n.div_ceil(cols);
    let s = side(cols);
    let y0 = (h - s * (rows as f32 * CELL_H + (rows - 1) as f32 * GAP)) / 2.0;
    let mut out = Vec::new();
    for (k, &i) in tops.iter().enumerate() {
        let (r, c) = (k / cols, k % cols);
        let in_row = if r + 1 == rows { n - r * cols } else { cols };
        let x0 = (w - s * (in_row as f32 + (in_row - 1) as f32 * GAP)) / 2.0;
        let (x, y) = (
            x0 + c as f32 * s * (1.0 + GAP),
            y0 + r as f32 * s * (CELL_H + GAP),
        );
        let accent = spec.colors.accent(k);
        let mut picture = Sh::node("rect", [x, y + (CAPTION + ABOVE) * s, s, s], accent);
        picture.item = Some(i);
        picture.fill = Paint::Accent(accent, Some(50_000));
        picture.picture = spec.items.get(i).and_then(|it| it.picture.clone());
        let mut caption = Sh::node("rect", [x, y, s, CAPTION * s], accent).item(spec, i, true);
        caption.fill = Paint::None;
        caption.line = Paint::None;
        caption.dark_text = true;
        out.push(picture);
        out.push(caption);
    }
    out
}

/// How a picture layout places its cells, one per top-level item, each sized as Word sized it at 432 by 252 pt with four items.
struct Cells {
    /// A cell's width over its height.
    aspect: f32,
    /// The gaps between columns and between rows, in cell widths.
    gap_x: f32,
    gap_y: f32,
    /// The share of the frame the cells fill on the side that limits them: Word leaves part of it free, by an amount not
    /// worked out beyond this one size.
    fill: f32,
    /// One column, in place of the column count that gives the largest cells.
    one_column: bool,
    /// Items run down the columns in place of across the rows, a last column that is not full starting at the top; a last
    /// row that is not full is centred.
    down: bool,
}

/// The cell of each of `n` items in a `w` × `h` frame, in item order: the column count is the one that gives the largest
/// cells, the most columns among equals, and the cells are centred in the frame.
fn cells(c: &Cells, n: usize, w: f32, h: f32) -> Vec<[f32; 4]> {
    let n = n.max(1);
    let width = |cols: usize| {
        let rows = n.div_ceil(cols) as f32;
        let cols = cols as f32;
        (w / (cols + c.gap_x * (cols - 1.0))).min(h / (rows / c.aspect + c.gap_y * (rows - 1.0)))
    };
    let cols = if c.one_column {
        1
    } else {
        (2..=n).fold(1, |best, cols| {
            if width(cols) >= width(best) {
                cols
            } else {
                best
            }
        })
    };
    let rows = n.div_ceil(cols);
    let cw = width(cols) * c.fill;
    let ch = cw / c.aspect;
    let span = |k: usize, gap: f32, size: f32| k as f32 * size + (k.max(1) - 1) as f32 * gap * cw;
    let y0 = (h - span(rows, c.gap_y, ch)) / 2.0;
    (0..n)
        .map(|k| {
            let (r, col, in_row) = if c.down {
                (k % rows, k / rows, cols)
            } else {
                let r = k / cols;
                (r, k % cols, if r + 1 == rows { n - r * cols } else { cols })
            };
            let x0 = (w - span(in_row, c.gap_x, cw)) / 2.0;
            [
                x0 + col as f32 * cw * (1.0 + c.gap_x),
                y0 + r as f32 * (ch + c.gap_y * cw),
                cw,
                ch,
            ]
        })
        .collect()
}

/// The box at `f` (x, y, width and height in shares of the cell) of `cell`.
fn at(cell: [f32; 4], f: [f32; 4]) -> [f32; 4] {
    [
        cell[0] + f[0] * cell[2],
        cell[1] + f[1] * cell[3],
        f[2] * cell[2],
        f[3] * cell[3],
    ]
}

/// Item `i`'s picture placeholder at `b`: the theme accent at a 50 % tint until it holds the item's picture.
fn placeholder(spec: &SmartArtSpec, i: usize, b: [f32; 4], accent: usize) -> Sh {
    let mut sh = Sh::node("rect", b, accent);
    sh.item = Some(i);
    sh.fill = Paint::Accent(accent, Some(50_000));
    sh.picture = spec.items.get(i).and_then(|it| it.picture.clone());
    sh
}

/// Text at `b` in the theme's text colour on no fill, as Word draws a caption.
fn caption(b: [f32; 4], accent: usize) -> Sh {
    let mut sh = Sh::node("rect", b, accent);
    sh.fill = Paint::None;
    sh.line = Paint::None;
    sh.dark_text = true;
    sh
}

/// A block per item, down one column, each beside its picture, the pictures alternating left and right: Word's
/// Alternating Picture Blocks. A block is 3.3 times as wide as high, 0.3 of it the picture and 0.67 the text, 0.05 of its width
/// between blocks.
fn alternating_picture_blocks(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    const CELLS: Cells = Cells {
        aspect: 3.3,
        gap_x: 0.0,
        gap_y: 0.05,
        fill: 1.0,
        one_column: true,
        down: false,
    };
    let tops = tops(spec);
    let mut out = Vec::new();
    for (k, (&i, cell)) in tops.iter().zip(cells(&CELLS, tops.len(), w, h)).enumerate() {
        let accent = spec.colors.accent(k);
        let (picture, text) = if k % 2 == 0 {
            ([0.0, 0.0, 0.3, 1.0], [0.33, 0.0, 0.67, 1.0])
        } else {
            ([0.7, 0.0, 0.3, 1.0], [0.0, 0.0, 0.67, 1.0])
        };
        out.push(placeholder(spec, i, at(cell, picture), accent));
        out.push(Sh::node("rect", at(cell, text), accent).item(spec, i, true));
    }
    out
}

/// Pictures as snapshots in columns, each over a tinted card with its caption at the card's foot and its sub-items in a
/// column beside it: Word's Snapshot Picture List. Items run down the columns.
fn snapshot_picture_list(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    const CELLS: Cells = Cells {
        aspect: 2.0273,
        gap_x: 0.0493,
        gap_y: 0.0583,
        fill: 0.9946,
        one_column: false,
        down: true,
    };
    let tops = tops(spec);
    let mut out = Vec::new();
    for (k, (&i, cell)) in tops.iter().zip(cells(&CELLS, tops.len(), w, h)).enumerate() {
        let accent = spec.colors.accent(k);
        let card = |f: [f32; 4]| {
            let mut sh = Sh::node("rect", at(cell, f), accent);
            sh.fill = Paint::Accent(accent, Some(50_000));
            sh.alpha = Some(40_000);
            sh.line = Paint::None;
            sh
        };
        out.push(card([0.0238, 0.107, 0.619, 0.893]));
        let subs: Vec<(String, bool)> = paras(spec, i, true).into_iter().skip(1).collect();
        if !subs.is_empty() {
            out.push(card([0.9762, 0.107, 0.0238, 0.893]));
        }
        out.push(placeholder(
            spec,
            i,
            at(cell, [0.0, 0.0, 0.5952, 0.8447]),
            accent,
        ));
        out.push(caption(at(cell, [0.048, 0.845, 0.571, 0.106]), accent).item(spec, i, false));
        if !subs.is_empty() {
            let mut column = caption(at(cell, [0.668, 0.107, 0.283, 0.893]), accent);
            column.item = Some(i);
            column.text = subs;
            out.push(column);
        }
    }
    out
}

/// Pictures in rows on light cards, each with its caption under it and its sub-items in a block under the caption: Word's
/// Captioned Pictures. A last row that is not full is centred.
fn captioned_pictures(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    const CELLS: Cells = Cells {
        aspect: 0.85,
        gap_x: 0.2017,
        gap_y: 0.1,
        fill: 0.96,
        one_column: false,
        down: false,
    };
    let tops = tops(spec);
    let mut out = Vec::new();
    for (k, (&i, cell)) in tops.iter().zip(cells(&CELLS, tops.len(), w, h)).enumerate() {
        let accent = spec.colors.accent(k);
        let mut card = Sh::node("rect", cell, accent);
        card.fill = Paint::Light;
        card.alpha = Some(40_000);
        card.line = Paint::Accent(accent, None);
        card.line_w = 0.5;
        out.push(card);
        out.push(placeholder(
            spec,
            i,
            at(cell, [0.05, 0.04, 0.9, 0.65]),
            accent,
        ));
        let subs: Vec<(String, bool)> = paras(spec, i, true).into_iter().skip(1).collect();
        if subs.is_empty() {
            out.push(caption(at(cell, [0.05, 0.69, 0.9, 0.27]), accent).item(spec, i, false));
        } else {
            out.push(caption(at(cell, [0.05, 0.69, 0.9, 0.1]), accent).item(spec, i, false));
            let mut block = Sh::node("rect", at(cell, [0.05, 0.79, 0.9, 0.17]), accent);
            block.item = Some(i);
            block.text = subs;
            out.push(block);
        }
    }
    out
}

/// Large pictures in a grid, each with its text in a block across its lower right corner: Word's Bending Picture Caption.
fn bending_picture_caption(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    const CELLS: Cells = Cells {
        aspect: 1.31,
        gap_x: 0.1309,
        gap_y: 0.1,
        fill: 0.9812,
        one_column: false,
        down: false,
    };
    let tops = tops(spec);
    let mut out = Vec::new();
    for (k, (&i, cell)) in tops.iter().zip(cells(&CELLS, tops.len(), w, h)).enumerate() {
        let accent = spec.colors.accent(k);
        out.push(placeholder(
            spec,
            i,
            at(cell, [0.0, 0.0, 0.94, 0.91]),
            accent,
        ));
        out.push(
            Sh::node("rect", at(cell, [0.19, 0.745, 0.81, 0.255]), accent).item(spec, i, true),
        );
    }
    out
}

/// The theme accent of item `i`'s picture: that of its top-level item's place among the top-level items, as [`picture_grid`]
/// colours the item.
fn picture_accent(spec: &SmartArtSpec, i: usize) -> usize {
    let k = spec
        .items
        .iter()
        .take(i + 1)
        .filter(|it| it.level == 0)
        .count();
    spec.colors.accent(k.saturating_sub(1))
}

/// Steps left to right with an arrow in each gap.
fn process(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let tops = tops(spec);
    let n = tops.len().max(1) as f32;
    const GAP: f32 = 0.45;
    let nw = w / (n + (n - 1.0) * GAP);
    let nh = (nw * 0.6).min(h * 0.9);
    let y = (h - nh) / 2.0;
    let gap = nw * GAP;
    let mut out = Vec::new();
    for (k, _) in tops.iter().enumerate().skip(1) {
        let gx = k as f32 * (nw + gap) - gap;
        let (aw, ah) = (gap * 0.62, (nh * 0.35).min(gap * 0.7));
        let mut a = Sh::node(
            "rightArrow",
            [gx + (gap - aw) / 2.0, h / 2.0 - ah / 2.0, aw, ah],
            spec.colors.accent(k - 1),
        );
        a.fill = Paint::Accent(spec.colors.accent(k - 1), Some(60_000));
        a.line = Paint::None;
        out.push(a);
    }
    for (k, &i) in tops.iter().enumerate() {
        let b = [k as f32 * (nw + gap), y, nw, nh];
        out.push(Sh::node("roundRect", b, spec.colors.accent(k)).item(spec, i, true));
    }
    out
}

/// The angle (degrees, clockwise from three o'clock) of place `k` of `n` round a circle, the
/// first at twelve o'clock.
fn angle(k: usize, n: usize) -> f32 {
    -90.0 + 360.0 * k as f32 / n.max(1) as f32
}

/// The point at `r` from (`cx`, `cy`) at `deg`.
fn polar(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let (s, c) = deg.to_radians().sin_cos();
    (cx + r * c, cy + r * s)
}

/// Circles round a circle, clockwise from the top, with a curved-path arrow between each.
fn cycle(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let tops = tops(spec);
    let n = tops.len().max(1);
    let m = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let step = (std::f32::consts::PI / n as f32).sin();
    let mut d = m * 0.32;
    for _ in 0..4 {
        let r = (m - d) / 2.0;
        d = if n == 1 {
            m * 0.5
        } else {
            (m * 0.32).min(2.0 * r * step * 0.62)
        };
    }
    let r = (m - d) / 2.0;
    let mut out = Vec::new();
    if n > 1 {
        let chord = 2.0 * r * step;
        let len = (chord - d) * 0.6;
        if len > 2.0 {
            let thick = (len * 0.6).min(d * 0.25);
            for k in 0..n {
                let mid = angle(k, n) + 180.0 / n as f32;
                let (x, y) = polar(cx, cy, r, mid);
                let mut a = Sh::node(
                    "rightArrow",
                    [x - len / 2.0, y - thick / 2.0, len, thick],
                    spec.colors.accent(k),
                );
                a.rot = (mid + 90.0).rem_euclid(360.0);
                a.fill = Paint::Accent(spec.colors.accent(k), Some(60_000));
                a.line = Paint::None;
                out.push(a);
            }
        }
    }
    for (k, &i) in tops.iter().enumerate() {
        let (x, y) = if n == 1 {
            (cx, cy)
        } else {
            polar(cx, cy, r, angle(k, n))
        };
        let b = [x - d / 2.0, y - d / 2.0, d, d];
        out.push(
            Sh::node("ellipse", b, spec.colors.accent(k))
                .item(spec, i, true)
                .text_box(inset(b, ROUND_INSET)),
        );
    }
    out
}

/// A tree, a row per level: each item centred over the items under it, joined by elbow lines.
fn hierarchy(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let n = spec.items.len();
    let parents = spec.parents();
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots = Vec::new();
    for (i, p) in parents.iter().enumerate() {
        match p.and_then(|p| kids.get_mut(p)) {
            Some(k) => k.push(i),
            None => roots.push(i),
        }
    }
    // Leaves under each item (children come after their parent, so from the end).
    let mut leaves = vec![1usize; n];
    for i in (0..n).rev() {
        let sum: usize = kids.get(i).map_or(0, |k| {
            k.iter().map(|&c| leaves.get(c).copied().unwrap_or(1)).sum()
        });
        if sum > 0
            && let Some(l) = leaves.get_mut(i)
        {
            *l = sum;
        }
    }
    let depth = spec
        .items
        .iter()
        .map(|it| usize::from(it.level))
        .max()
        .unwrap_or(0)
        + 1;
    let total: usize = roots
        .iter()
        .map(|&r| leaves.get(r).copied().unwrap_or(1))
        .sum::<usize>()
        .max(1);
    let unit = w / total as f32;
    let rh = h / depth as f32;
    let nw = (unit * 0.88).min(rh * 0.62 * 1.8);
    let nh = (rh * 0.62).min(nw * 0.8);
    let mut start = vec![0.0f32; n];
    let mut at = 0.0;
    for &r in &roots {
        if let Some(s) = start.get_mut(r) {
            *s = at;
        }
        at += leaves.get(r).copied().unwrap_or(1) as f32 * unit;
    }
    for i in 0..n {
        let mut at = start.get(i).copied().unwrap_or(0.0);
        for &k in kids.get(i).map(Vec::as_slice).unwrap_or(&[]) {
            if let Some(s) = start.get_mut(k) {
                *s = at;
            }
            at += leaves.get(k).copied().unwrap_or(1) as f32 * unit;
        }
    }
    let cx = |i: usize| {
        start.get(i).copied().unwrap_or(0.0)
            + leaves.get(i).copied().unwrap_or(1) as f32 * unit / 2.0
    };
    let top = |i: usize| {
        spec.items
            .get(i)
            .map_or(0.0, |it| f32::from(it.level) * rh + (rh - nh) / 2.0)
    };
    let mut out = Vec::new();
    for i in 0..n {
        let Some(ks) = kids.get(i).filter(|k| !k.is_empty()) else {
            continue;
        };
        let accent = spec.colors.accent(i);
        let (px, pb) = (cx(i), top(i) + nh);
        let ct = ks.first().map_or(pb, |&k| top(k));
        let mid = (pb + ct) / 2.0;
        out.push(Sh::line(px, pb, px, mid, accent));
        let xs: Vec<f32> = ks.iter().map(|&k| cx(k)).collect();
        let (lo, hi) = xs
            .iter()
            .fold((px, px), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        if hi - lo > 0.5 {
            out.push(Sh::line(lo, mid, hi, mid, accent));
        }
        for x in xs {
            out.push(Sh::line(x, mid, x, ct, accent));
        }
    }
    for i in 0..n {
        let b = [cx(i) - nw / 2.0, top(i), nw, nh];
        out.push(Sh::node("roundRect", b, spec.colors.accent(i)).item(spec, i, false));
    }
    out
}

/// The gap between organisation chart boxes side by side and between its rows, in box widths (a box is 1 wide and
/// [`ORG_BOX_H`] high).
const ORG_GAP: f32 = 0.2;
/// An organisation chart box's height, in box widths.
const ORG_BOX_H: f32 = 0.5;

/// Where an organisation chart item's subtree sits against its own box: how far it reaches left and right of the item's
/// centre line and how many rows it takes, and where each item under it goes (its centre line from the item's, and its
/// row from the item's), all in box widths.
struct OrgTree {
    left: f32,
    right: f32,
    rows: usize,
    places: Vec<OrgPlace>,
}

/// An item under another: its index, its centre line from its parent's, its row from its parent's, and whether it hangs
/// beside its parent's line (an assistant, or a child of a Both, Left or Right branch) rather than in a Standard row.
struct OrgPlace {
    item: usize,
    dx: f32,
    row: usize,
    beside: bool,
}

impl OrgTree {
    fn leaf() -> OrgTree {
        OrgTree {
            left: 0.5,
            right: 0.5,
            rows: 1,
            places: Vec::new(),
        }
    }

    fn put(&mut self, item: usize, dx: f32, sub: &OrgTree, beside: bool) {
        self.left = self.left.max(sub.left - dx);
        self.right = self.right.max(dx + sub.right);
        self.places.push(OrgPlace {
            item,
            dx,
            row: self.rows,
            beside,
        });
    }

    /// `items`' subtrees two to a band, the first of each pair left of the line and the second right of it.
    fn pairs(&mut self, items: &[usize], trees: &[OrgTree]) {
        for pair in items.chunks(2) {
            let mut band = 0;
            for (k, &c) in pair.iter().enumerate() {
                let Some(sub) = trees.get(c) else { continue };
                let dx = if k == 0 {
                    -ORG_GAP / 2.0 - sub.right
                } else {
                    ORG_GAP / 2.0 + sub.left
                };
                self.put(c, dx, sub, true);
                band = band.max(sub.rows);
            }
            self.rows += band;
        }
    }

    /// `items`' subtrees one per band, each on the side `left` names.
    fn column(&mut self, items: &[usize], trees: &[OrgTree], left: bool) {
        for &c in items {
            let Some(sub) = trees.get(c) else { continue };
            let dx = if left {
                -ORG_GAP / 2.0 - sub.right
            } else {
                ORG_GAP / 2.0 + sub.left
            };
            self.put(c, dx, sub, true);
            self.rows += sub.rows;
        }
    }

    /// `items`' subtrees side by side in one band, the span of their extents centred on the line.
    fn row(&mut self, items: &[usize], trees: &[OrgTree]) {
        let subs: Vec<(usize, &OrgTree)> = items
            .iter()
            .filter_map(|&c| trees.get(c).map(|sub| (c, sub)))
            .collect();
        if subs.is_empty() {
            return;
        }
        let span: f32 = subs
            .iter()
            .map(|(_, sub)| sub.left + sub.right)
            .sum::<f32>()
            + ORG_GAP * (subs.len() - 1) as f32;
        let mut at = -span / 2.0;
        let mut band = 0;
        for (c, sub) in subs {
            self.put(c, at + sub.left, sub, false);
            at += sub.left + sub.right + ORG_GAP;
            band = band.max(sub.rows);
        }
        self.rows += band;
    }
}

/// An organisation chart: each item's box over its assistants, two to a row either side of its line, then its children as
/// its branch layout hangs them (Word's Standard, Both, Left Hanging and Right Hanging). Every box is the same 2:1
/// rectangle, scaled to fit the frame and centred in it.
fn org_chart(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let n = spec.items.len();
    let parents = spec.parents();
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut aides: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots = Vec::new();
    for (i, p) in parents.iter().enumerate() {
        let under = match p {
            Some(p) if spec.items.get(i).is_some_and(|it| it.assistant) => aides.get_mut(*p),
            Some(p) => kids.get_mut(*p),
            None => None,
        };
        match under {
            Some(list) => list.push(i),
            None => roots.push(i),
        }
    }
    // An item's subtree needs those of the items under it, which come after it in the outline.
    let mut trees: Vec<OrgTree> = (0..n).map(|_| OrgTree::leaf()).collect();
    for i in (0..n).rev() {
        let mut tree = OrgTree::leaf();
        let none: &[usize] = &[];
        tree.pairs(aides.get(i).map_or(none, Vec::as_slice), &trees);
        let children = kids.get(i).map_or(none, Vec::as_slice);
        match spec.items.get(i).and_then(|it| it.hang) {
            None | Some(SmartArtHang::Standard) => tree.row(children, &trees),
            Some(SmartArtHang::Both) => tree.pairs(children, &trees),
            Some(SmartArtHang::Left) => tree.column(children, &trees, true),
            Some(SmartArtHang::Right) => tree.column(children, &trees, false),
        }
        if let Some(t) = trees.get_mut(i) {
            *t = tree;
        }
    }
    let mut width = 0.0;
    let mut rows = 1;
    // Each item's centre line (box widths from the drawing's left) and row.
    let mut at: Vec<(f32, usize)> = vec![(0.0, 0); n];
    for (k, &r) in roots.iter().enumerate() {
        let Some(tree) = trees.get(r) else { continue };
        if k > 0 {
            width += ORG_GAP;
        }
        if let Some(a) = at.get_mut(r) {
            *a = (width + tree.left, 0);
        }
        width += tree.left + tree.right;
        rows = rows.max(tree.rows);
    }
    for i in 0..n {
        let (cx, row) = at.get(i).copied().unwrap_or_default();
        for place in trees.get(i).map_or(&[][..], |t| t.places.as_slice()) {
            if let Some(a) = at.get_mut(place.item) {
                *a = (cx + place.dx, row + place.row);
            }
        }
    }
    let height = rows as f32 * (ORG_BOX_H + ORG_GAP) - ORG_GAP;
    let k = (w / width.max(1.0)).min(h / height.max(ORG_BOX_H));
    let (ox, oy) = ((w - width * k) / 2.0, (h - height * k) / 2.0);
    let rect = |i: usize| {
        let (cx, row) = at.get(i).copied().unwrap_or_default();
        [
            ox + (cx - 0.5) * k,
            oy + row as f32 * (ORG_BOX_H + ORG_GAP) * k,
            k,
            ORG_BOX_H * k,
        ]
    };
    let mut out = Vec::new();
    for i in 0..n {
        let places = trees.get(i).map_or(&[][..], |t| t.places.as_slice());
        if places.is_empty() {
            continue;
        }
        let accent = spec.colors.accent(i);
        let b = rect(i);
        let (px, pb) = (b[0] + b[2] / 2.0, b[1] + b[3]);
        let mut lowest = pb;
        let mut joins = Vec::new();
        let mut row_xs: Vec<f32> = Vec::new();
        let mut row_mid = pb;
        for place in places {
            let c = rect(place.item);
            let cx = c[0] + c[2] / 2.0;
            if place.beside {
                let mid = c[1] + c[3] / 2.0;
                let side = if cx < px { c[0] + c[2] } else { c[0] };
                joins.push(Sh::line(px, mid, side, mid, accent));
                lowest = lowest.max(mid);
            } else {
                row_mid = c[1] - ORG_GAP * k / 2.0;
                row_xs.push(cx);
                joins.push(Sh::line(cx, row_mid, cx, c[1], accent));
            }
        }
        if !row_xs.is_empty() {
            let (lo, hi) = row_xs
                .iter()
                .fold((px, px), |(lo, hi), &x| (lo.min(x), hi.max(x)));
            if hi - lo > 0.5 {
                joins.push(Sh::line(lo, row_mid, hi, row_mid, accent));
            }
            lowest = lowest.max(row_mid);
        }
        out.push(Sh::line(px, pb, px, lowest, accent));
        out.extend(joins);
    }
    for i in 0..n {
        out.push(Sh::node("rect", rect(i), spec.colors.accent(i)).item(spec, i, false));
    }
    out
}

/// Bands stacked into a triangle: the first item at the narrow top.
fn pyramid(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let tops = tops(spec);
    let n = tops.len().max(1) as f32;
    let tw = w.min(h * 1.3);
    let x0 = (w - tw) / 2.0;
    let bh = h / n;
    let mut out = Vec::new();
    for (k, &i) in tops.iter().enumerate() {
        let (top_w, bot_w) = (tw * k as f32 / n, tw * (k as f32 + 1.0) / n);
        let b = [x0 + (tw - bot_w) / 2.0, k as f32 * bh, bot_w, bh];
        let accent = spec.colors.accent(k);
        let sh = if k == 0 {
            let tb = [
                b[0] + bot_w * 0.22,
                b[1] + bh * 0.4,
                bot_w * 0.56,
                bh * 0.56,
            ];
            Sh::node("triangle", b, accent).text_box(tb)
        } else {
            let inset_x = (bot_w - top_w) / 2.0;
            let ss = bot_w.min(bh).max(0.01);
            let mut s = Sh::node("trapezoid", b, accent);
            s.adj = Some((inset_x / ss * 100_000.0).round().clamp(0.0, 10_000_000.0) as i64);
            let mid_w = (top_w + bot_w) / 2.0 * 0.8;
            s.text_box([w / 2.0 - mid_w / 2.0, b[1] + bh * 0.08, mid_w, bh * 0.84])
        };
        out.push(sh.item(spec, i, true));
    }
    out
}

/// The first item in the middle; the items under it (and any later top-level items) around it,
/// each joined to the middle by a line.
fn radial(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let n_items = spec.items.len();
    let parents = spec.parents();
    let spokes: Vec<usize> = (1..n_items)
        .filter(|&i| matches!(parents.get(i), Some(Some(0)) | Some(None)))
        .collect();
    let n = spokes.len();
    let m = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let mut out = Vec::new();
    if n == 0 {
        let d = m * 0.5;
        let b = [cx - d / 2.0, cy - d / 2.0, d, d];
        out.push(
            Sh::node("ellipse", b, spec.colors.accent(0))
                .item(spec, 0, false)
                .text_box(inset(b, ROUND_INSET)),
        );
        return out;
    }
    let step = if n == 1 {
        1.0
    } else {
        (std::f32::consts::PI / n as f32).sin()
    };
    let mut ds = m * 0.24;
    for _ in 0..4 {
        let r = (m - ds) / 2.0;
        ds = (m * 0.24).min(2.0 * r * step * 0.85);
    }
    let r = (m - ds) / 2.0;
    let dc = (m * 0.36)
        .min(2.0 * (r - ds / 2.0 - m * 0.03))
        .max(m * 0.05);
    let at = |k: usize| polar(cx, cy, r, angle(k, n));
    for k in 0..n {
        let (x, y) = at(k);
        out.push(Sh::line(cx, cy, x, y, spec.colors.accent(0)));
    }
    let bc = [cx - dc / 2.0, cy - dc / 2.0, dc, dc];
    out.push(
        Sh::node("ellipse", bc, spec.colors.accent(0))
            .item(spec, 0, false)
            .text_box(inset(bc, ROUND_INSET)),
    );
    for (k, &i) in spokes.iter().enumerate() {
        let (x, y) = at(k);
        let b = [x - ds / 2.0, y - ds / 2.0, ds, ds];
        out.push(
            Sh::node("ellipse", b, spec.colors.accent(k + 1))
                .item(spec, i, true)
                .text_box(inset(b, ROUND_INSET)),
        );
    }
    out
}

/// Quadrants of a square (more items: a larger grid).
fn matrix(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let tops = tops(spec);
    let n = tops.len().max(1);
    let cols = (1..=n).find(|c| c * c >= n).unwrap_or(n).max(1);
    let rows = n.div_ceil(cols);
    let cell = (w / cols as f32).min(h / rows as f32);
    let gap = cell * 0.04;
    let (x0, y0) = (
        (w - cols as f32 * cell) / 2.0,
        (h - rows as f32 * cell) / 2.0,
    );
    let mut out = Vec::new();
    for (k, &i) in tops.iter().enumerate() {
        let (r, c) = (k / cols, k % cols);
        let b = [
            x0 + c as f32 * cell + gap / 2.0,
            y0 + r as f32 * cell + gap / 2.0,
            cell - gap,
            cell - gap,
        ];
        out.push(
            Sh::node("roundRect", b, spec.colors.accent(k))
                .item(spec, i, true)
                .text_box(inset(b, 0.1)),
        );
    }
    out
}

/// Overlapping circles round the middle; each one's text on its outer side.
fn venn(spec: &SmartArtSpec, w: f32, h: f32) -> Vec<Sh> {
    let tops = tops(spec);
    let n = tops.len().max(1);
    let m = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    // Ring radius against circle radius: neighbours' centres 1.5 radii apart.
    let k = if n == 1 {
        0.0
    } else {
        (0.75 / (std::f32::consts::PI / n as f32).sin()).max(0.6)
    };
    let r = m / (2.0 * (k + 1.0));
    let start = if n == 2 { 180.0 } else { -90.0 };
    let place = |j: usize| -> (f32, f32, f32) {
        let deg = start + 360.0 * j as f32 / n as f32;
        let (x, y) = polar(cx, cy, r * k, deg);
        (x, y, deg)
    };
    let mut out = Vec::new();
    for (j, &i) in tops.iter().enumerate() {
        let (x, y, _) = place(j);
        let mut s = Sh::node(
            "ellipse",
            [x - r, y - r, 2.0 * r, 2.0 * r],
            spec.colors.accent(j),
        );
        s.fill = Paint::Accent(spec.colors.accent(j), Some(40_000));
        s.alpha = Some(60_000);
        s.line = Paint::None;
        s.item = Some(i);
        out.push(s);
    }
    // Every outline over every fill, so each circle shows whole.
    for (j, &i) in tops.iter().enumerate() {
        let (x, y, _) = place(j);
        let mut s = Sh::node(
            "ellipse",
            [x - r, y - r, 2.0 * r, 2.0 * r],
            spec.colors.accent(j),
        );
        s.fill = Paint::None;
        s.line = Paint::Accent(spec.colors.accent(j), None);
        s.line_w = 1.5;
        s.item = Some(i);
        out.push(s);
    }
    for (j, &i) in tops.iter().enumerate() {
        let (x, y, deg) = place(j);
        let (tx, ty) = if n == 1 {
            (x, y)
        } else {
            polar(x, y, r * 0.35, deg)
        };
        let (bw, bh) = (r * 1.1, r * 0.8);
        let b = [tx - bw / 2.0, ty - bh / 2.0, bw, bh];
        let mut s = Sh::node("rect", b, spec.colors.accent(j))
            .item(spec, i, true)
            .text_box(b);
        s.fill = Paint::None;
        s.line = Paint::None;
        s.dark_text = true;
        out.push(s);
    }
    out
}

// ---- text ----

/// Whether `paras` fit a `w` × `h` text box at `size` points (sub-items at [`CHILD`] of it).
fn fits(paras: &[(String, bool)], size: f32, w: f32, h: f32) -> bool {
    let mut total = 0.0;
    for (t, child) in paras {
        let s = if *child { child_size(size) } else { size };
        if t.split_whitespace().any(|word| text_width(word, s) > w) {
            return false;
        }
        let lines = wrap(t, s, w, 10_000).len().max(1);
        total += lines as f32 * s * LINE;
    }
    total <= h
}

fn child_size(size: f32) -> f32 {
    (size * CHILD * 2.0).round() / 2.0
}

/// The largest text size (half points, [`MIN_SIZE`]–[`MAX_SIZE`]) at which every shape's text fits.
fn text_size(shapes: &[Sh]) -> f32 {
    let mut size = MAX_SIZE;
    while size > MIN_SIZE
        && !shapes
            .iter()
            .filter(|s| !s.text.is_empty())
            .all(|s| fits(&s.text, size, s.tb[2], s.tb[3]))
    {
        size -= 0.5;
    }
    size
}

// ---- parts ----

/// A length in points as EMU text, bounded.
fn emu(pt: f32) -> String {
    let v = if pt.is_finite() {
        (pt * EMU_PT).round()
    } else {
        0.0
    };
    format!("{}", v.clamp(-1.0e9, 1.0e9) as i64)
}

fn paint(w: &mut W, p: Paint, alpha: Option<u32>) {
    match p {
        Paint::None => w.empty("a:noFill", &[]),
        Paint::Light => {
            w.open("a:solidFill", &[]);
            w.empty("a:schemeClr", &[("val", "lt1")]);
            w.close("a:solidFill");
        }
        Paint::Accent(n, tint) => {
            w.open("a:solidFill", &[]);
            let val = format!("accent{}", n.clamp(1, 6));
            if tint.is_none() && alpha.is_none() {
                w.empty("a:schemeClr", &[("val", &val)]);
            } else {
                w.open("a:schemeClr", &[("val", &val)]);
                if let Some(t) = tint {
                    w.empty("a:tint", &[("val", &t.to_string())]);
                }
                if let Some(a) = alpha {
                    w.empty("a:alpha", &[("val", &a.to_string())]);
                }
                w.close("a:schemeClr");
            }
            w.close("a:solidFill");
        }
        Paint::Rgb(c) => {
            w.open("a:solidFill", &[]);
            w.empty("a:srgbClr", &[("val", &c.hex())]);
            w.close("a:solidFill");
        }
    }
}

/// A picture as a diagram part names it: its relationship id and its size in pixels, when known.
pub struct PictureRef {
    pub rel: String,
    pub size: Option<(u32, u32)>,
}

/// `Recolor Pictures`' two tones of accent `n` as Word writes them: a dark shade and a light tint. Word also writes `a:hueOff`,
/// `a:satOff`, `a:lumOff` and `a:alphaOff` at 0 in each colour, which change nothing and are left out.
fn duotone_xml(w: &mut W, accent: usize) {
    let val = format!("accent{}", accent.clamp(1, 6));
    w.open("a:duotone", &[]);
    for (tone, amount, sat) in [
        ("a:shade", "20000", "200000"),
        ("a:tint", "12000", "190000"),
    ] {
        w.open("a:schemeClr", &[("val", &val)]);
        w.empty(tone, &[("val", amount)]);
        w.empty("a:satMod", &[("val", sat)]);
        w.close("a:schemeClr");
    }
    w.close("a:duotone");
}

/// An `a:blip` of the part's relationship `rel`, in two tones of accent `duotone` when set.
fn blip_xml(w: &mut W, rel: &str, duotone: Option<usize>) {
    let attrs = [("xmlns:r", NS_R), ("r:embed", rel)];
    match duotone {
        Some(accent) => {
            w.open("a:blip", &attrs);
            duotone_xml(w, accent);
            w.close("a:blip");
        }
        None => w.empty("a:blip", &attrs),
    }
}

/// The `a:fillRect` insets that fill a frame of box `b` with a picture of `size` pixels and keep the picture's shape: the two
/// sides that stand out past the frame, each in thousandths of a percent of the frame, negative. None for equal shapes or an
/// unknown size.
fn fill_insets(b: [f32; 4], size: Option<(u32, u32)>) -> Vec<(&'static str, String)> {
    let Some((pw, ph)) = size.filter(|(pw, ph)| *pw > 0 && *ph > 0) else {
        return Vec::new();
    };
    if !(b[2] > 0.0 && b[3] > 0.0) {
        return Vec::new();
    }
    let frame = f64::from(b[2]) / f64::from(b[3]);
    let picture = f64::from(pw) / f64::from(ph);
    let out = |k: f64| (-(100_000.0 * (k - 1.0) / 2.0).round() as i64).to_string();
    if picture > frame {
        let v = out(picture / frame);
        vec![("l", v.clone()), ("r", v)]
    } else if picture < frame {
        let v = out(frame / picture);
        vec![("t", v.clone()), ("b", v)]
    } else {
        Vec::new()
    }
}

/// The `dsp:drawing` of `spec` laid out `w` × `h` points: its shapes, back to front. `pictures` names each item picture the
/// drawing part relates.
pub fn drawing_xml(
    spec: &SmartArtSpec,
    w: f32,
    h: f32,
    pictures: &dyn Fn(&str) -> Option<PictureRef>,
) -> String {
    let shapes = layout(spec, w, h);
    let size = text_size(&shapes);
    let mut x = W::new();
    x.open(
        "dsp:drawing",
        &[
            ("xmlns:dgm", NS_DGM),
            ("xmlns:dsp", NS_DSP),
            ("xmlns:a", NS_A),
        ],
    );
    x.open("dsp:spTree", &[]);
    x.open("dsp:nvGrpSpPr", &[]);
    x.empty("dsp:cNvPr", &[("id", "0"), ("name", "")]);
    x.empty("dsp:cNvGrpSpPr", &[]);
    x.close("dsp:nvGrpSpPr");
    x.empty("dsp:grpSpPr", &[]);
    for (k, sh) in shapes.iter().enumerate() {
        let picture = sh.picture.as_deref().and_then(pictures).map(|p| {
            let duotone = sh
                .item
                .filter(|_| spec.recolor_pictures)
                .map(|i| picture_accent(spec, i));
            (p, duotone)
        });
        shape_xml(
            &mut x,
            sh,
            &model_id(SHAPE_IDS + k),
            size,
            spec.style,
            picture.as_ref(),
        );
    }
    x.close("dsp:spTree");
    x.close("dsp:drawing");
    x.s
}

fn shape_xml(
    x: &mut W,
    sh: &Sh,
    id: &str,
    size: f32,
    style: SmartArtStyle,
    picture: Option<&(PictureRef, Option<usize>)>,
) {
    x.open("dsp:sp", &[("modelId", id)]);
    x.open("dsp:nvSpPr", &[]);
    x.empty("dsp:cNvPr", &[("id", "0"), ("name", "")]);
    x.empty("dsp:cNvSpPr", &[]);
    x.close("dsp:nvSpPr");
    x.open("dsp:spPr", &[]);
    let rot = ((sh.rot.rem_euclid(360.0) * 60_000.0).round() as i64).to_string();
    let mut attrs: Vec<(&str, &str)> = Vec::new();
    if sh.rot != 0.0 {
        attrs.push(("rot", &rot));
    }
    if sh.flip_h {
        attrs.push(("flipH", "1"));
    }
    x.open("a:xfrm", &attrs);
    x.empty("a:off", &[("x", &emu(sh.b[0])), ("y", &emu(sh.b[1]))]);
    x.empty(
        "a:ext",
        &[
            ("cx", &emu(sh.b[2].max(0.0))),
            ("cy", &emu(sh.b[3].max(0.0))),
        ],
    );
    x.close("a:xfrm");
    x.open("a:prstGeom", &[("prst", &*sh.prst)]);
    match sh.adj {
        Some(v) => {
            x.open("a:avLst", &[]);
            x.empty("a:gd", &[("name", "adj"), ("fmla", &format!("val {v}"))]);
            x.close("a:avLst");
        }
        None => x.empty("a:avLst", &[]),
    }
    x.close("a:prstGeom");
    match picture {
        Some((p, duotone)) => {
            x.open("a:blipFill", &[]);
            blip_xml(x, &p.rel, *duotone);
            x.empty("a:srcRect", &[]);
            x.open("a:stretch", &[]);
            let insets = fill_insets(sh.b, p.size);
            let attrs: Vec<(&str, &str)> = insets.iter().map(|(k, v)| (*k, v.as_str())).collect();
            x.empty("a:fillRect", &attrs);
            x.close("a:stretch");
            x.close("a:blipFill");
        }
        None => paint(x, sh.fill, sh.alpha),
    }
    if sh.line != Paint::None && sh.line_w > 0.0 {
        x.open("a:ln", &[("w", &emu(sh.line_w))]);
        paint(x, sh.line, None);
        x.close("a:ln");
    } else {
        x.open("a:ln", &[]);
        x.empty("a:noFill", &[]);
        x.close("a:ln");
    }
    x.close("dsp:spPr");
    let text_clr = if sh.dark_text { "tx1" } else { "lt1" };
    x.open("dsp:style", &[]);
    let refs = if sh.item.is_some() {
        style_refs(style)
    } else {
        PLAIN_REFS
    };
    for (name, idx) in ["a:lnRef", "a:fillRef", "a:effectRef"]
        .into_iter()
        .zip(refs)
    {
        x.open(name, &[("idx", idx)]);
        x.empty("a:scrgbClr", &[("r", "0"), ("g", "0"), ("b", "0")]);
        x.close(name);
    }
    x.open("a:fontRef", &[("idx", "minor")]);
    x.empty("a:schemeClr", &[("val", text_clr)]);
    x.close("a:fontRef");
    x.close("dsp:style");
    if !sh.text.is_empty() {
        x.open("dsp:txBody", &[]);
        x.open(
            "a:bodyPr",
            &[
                ("spcFirstLastPara", "0"),
                ("vert", "horz"),
                ("wrap", "square"),
                ("lIns", "0"),
                ("tIns", "0"),
                ("rIns", "0"),
                ("bIns", "0"),
                ("numCol", "1"),
                ("spcCol", "0"),
                ("anchor", "ctr"),
                ("anchorCtr", "0"),
            ],
        );
        x.empty("a:noAutofit", &[]);
        x.close("a:bodyPr");
        x.empty("a:lstStyle", &[]);
        for (t, child) in &sh.text {
            let s = if *child { child_size(size) } else { size };
            x.open("a:p", &[]);
            x.open(
                "a:pPr",
                &[
                    ("lvl", if *child { "1" } else { "0" }),
                    ("algn", if *child { "l" } else { "ctr" }),
                ],
            );
            x.empty("a:buNone", &[]);
            x.close("a:pPr");
            if t.is_empty() {
                x.empty(
                    "a:endParaRPr",
                    &[
                        ("lang", "en-US"),
                        ("sz", &((s * 100.0).round() as i64).to_string()),
                    ],
                );
            } else {
                x.open("a:r", &[]);
                x.open(
                    "a:rPr",
                    &[
                        ("lang", "en-US"),
                        ("sz", &((s * 100.0).round() as i64).to_string()),
                    ],
                );
                x.open("a:solidFill", &[]);
                match sh.text_rgb {
                    Some(c) => x.empty("a:srgbClr", &[("val", &c.hex())]),
                    None => x.empty("a:schemeClr", &[("val", text_clr)]),
                }
                x.close("a:solidFill");
                x.close("a:rPr");
                x.leaf("a:t", &[], t);
                x.close("a:r");
            }
            x.close("a:p");
        }
        x.close("dsp:txBody");
        x.open("dsp:txXfrm", &[]);
        x.empty("a:off", &[("x", &emu(sh.tb[0])), ("y", &emu(sh.tb[1]))]);
        x.empty(
            "a:ext",
            &[
                ("cx", &emu(sh.tb[2].max(0.0))),
                ("cy", &emu(sh.tb[3].max(0.0))),
            ],
        );
        x.close("dsp:txXfrm");
    }
    x.close("dsp:sp");
}

/// What `spec` draws as, `w` × `h` points, in the colours of `theme` with the pictures of `media`: its drawing part, read the
/// way SmartArt drawings from files are.
pub fn smart_art_items(
    spec: &SmartArtSpec,
    theme: &[Rgb],
    media: &BTreeMap<String, Arc<Vec<u8>>>,
    w: f32,
    h: f32,
) -> Vec<GraphicItem> {
    let pictures = |key: &str| {
        media.get(key).map(|bytes| PictureRef {
            rel: key.to_owned(),
            size: ew_geom::picture::dimensions(bytes),
        })
    };
    match xml::parse(drawing_xml(spec, w, h, &pictures).as_bytes()) {
        Ok(d) => crate::read::diagram::diagram_items(&d, theme, w, h, &mut |key| {
            media.contains_key(key).then(|| key.to_owned())
        }),
        Err(_) => Vec::new(),
    }
}

/// Ids of the points and connections of item `i`: (node, connection, parent transition, sibling
/// transition).
fn item_ids(i: usize) -> (String, String, String, String) {
    let b = 1 + 4 * i;
    (
        model_id(b),
        model_id(b + 1),
        model_id(b + 2),
        model_id(b + 3),
    )
}

/// An empty point text body.
fn empty_t(w: &mut W) {
    w.open("dgm:t", &[]);
    w.empty("a:bodyPr", &[]);
    w.empty("a:lstStyle", &[]);
    w.open("a:p", &[]);
    w.empty("a:endParaRPr", &[("lang", "en-US")]);
    w.close("a:p");
    w.close("dgm:t");
}

/// A node's `dgm:spPr`: the item's own geometry, fill and outline.
fn look_xml(w: &mut W, look: Option<&ItemLook>) {
    let l = look.filter(|l| {
        l.shape.is_some()
            || l.fill.is_some()
            || l.no_fill
            || l.line.is_some()
            || l.no_line
            || l.line_width.is_some()
    });
    let Some(l) = l else {
        return w.empty("dgm:spPr", &[]);
    };
    w.open("dgm:spPr", &[]);
    if let Some(p) = &l.shape {
        w.open("a:prstGeom", &[("prst", p)]);
        w.empty("a:avLst", &[]);
        w.close("a:prstGeom");
    }
    if l.no_fill {
        w.empty("a:noFill", &[]);
    } else if let Some(c) = l.fill {
        paint(w, Paint::Rgb(c), None);
    }
    if l.no_line || l.line.is_some() || l.line_width.is_some() {
        let width = l.line_width.map(|v| (u32::from(v) * 127).to_string());
        match &width {
            Some(v) => w.open("a:ln", &[("w", v)]),
            None => w.open("a:ln", &[]),
        }
        if l.no_line {
            w.empty("a:noFill", &[]);
        } else if let Some(c) = l.line {
            paint(w, Paint::Rgb(c), None);
        }
        w.close("a:ln");
    }
    w.close("dgm:spPr");
}

/// A layout variable of a presentation point (in `dgm:presLayoutVars`): its element and attributes.
type LayoutVar = (&'static str, &'static [(&'static str, &'static str)]);

/// A presentation point (`type="pres"`): its `dgm:prSet` attributes `pr` and layout variables `vars`, and the picture it holds
/// (the part's relationship id, with the accent of its two tones when recoloured).
fn pres_xml(
    w: &mut W,
    id: &str,
    pr: &[(&str, &str)],
    vars: &[LayoutVar],
    picture: Option<(String, Option<usize>)>,
) {
    w.open("dgm:pt", &[("modelId", id), ("type", "pres")]);
    if vars.is_empty() {
        w.empty("dgm:prSet", pr);
    } else {
        w.open("dgm:prSet", pr);
        w.open("dgm:presLayoutVars", &[]);
        for (name, attrs) in vars {
            w.empty(name, attrs);
        }
        w.close("dgm:presLayoutVars");
        w.close("dgm:prSet");
    }
    match picture {
        Some((rel, duotone)) => {
            w.open("dgm:spPr", &[]);
            w.open("a:blipFill", &[]);
            blip_xml(w, &rel, duotone);
            w.open("a:stretch", &[]);
            w.empty("a:fillRect", &[]);
            w.close("a:stretch");
            w.close("a:blipFill");
            w.close("dgm:spPr");
        }
        None => w.empty("dgm:spPr", &[]),
    }
    w.close("dgm:pt");
}

/// Which points of a style label Word counts: a point is counted only when it is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Drawn {
    Always,
    WithSubItems,
}

/// One presentation point of a top-level item in Word's tree of a picture layout.
struct TreePoint {
    name: &'static str,
    /// Its style label and when it is drawn. Word numbers a label's drawn points in order (`presStyleIdx`) and gives each
    /// point of the label their count (`presStyleCnt`); a point that is not drawn takes the number of the one before it.
    label: Option<(&'static str, Drawn)>,
    vars: &'static [LayoutVar],
    /// The point of the same item it sits in, by its place in [`PictureTree::item`]; none for the diagram's own point.
    parent: Option<usize>,
}

/// Word's tree of presentation points for a picture layout, without which Word drops the pictures: the diagram's own point,
/// then each top-level item's points and the `sibTrans` gap before the next item.
struct PictureTree {
    /// The diagram's own point: its name and layout variables, `dgm:dir` taking `rev` when the diagram is mirrored.
    root: &'static str,
    root_vars: &'static [LayoutVar],
    item: &'static [TreePoint],
    /// The item's points, by their place in `item`, that hold its picture, show its text and show its sub-items' texts.
    picture: usize,
    text: usize,
    sub_items: usize,
}

const DIR: LayoutVar = ("dgm:dir", &[]);
const BULLETS: LayoutVar = ("dgm:bulletEnabled", &[("val", "1")]);
const NO_CHILDREN: [LayoutVar; 2] = [
    ("dgm:chMax", &[("val", "0")]),
    ("dgm:chPref", &[("val", "0")]),
];

/// A point that only groups the item's other points.
const fn group(name: &'static str, parent: Option<usize>) -> TreePoint {
    TreePoint {
        name,
        label: None,
        vars: &[],
        parent,
    }
}

/// A point drawn for every item, inside point `parent` of the item.
const fn shown(
    name: &'static str,
    label: &'static str,
    vars: &'static [LayoutVar],
    parent: usize,
) -> TreePoint {
    TreePoint {
        name,
        label: Some((label, Drawn::Always)),
        vars,
        parent: Some(parent),
    }
}

/// Word's trees of the picture layouts, read from Word's saved copies of `word_probe_of_smart_art_layouts`' files.
fn picture_tree(l: SmartArtLayout) -> Option<&'static PictureTree> {
    const PICTURE_GRID: PictureTree = PictureTree {
        root: "Name0",
        root_vars: &[DIR],
        item: &[
            group("composite", None),
            shown("rect2", "revTx", &[BULLETS], 0),
            shown("rect1", "alignImgPlace1", &[], 0),
        ],
        picture: 2,
        text: 1,
        sub_items: 1,
    };
    const ALTERNATING_PICTURE_BLOCKS: PictureTree = PictureTree {
        root: "linearFlow",
        root_vars: &[DIR, ("dgm:resizeHandles", &[("val", "exact")])],
        item: &[
            group("comp", None),
            shown("rect2", "node1", &[BULLETS], 0),
            shown("rect1", "lnNode1", &[], 0),
        ],
        picture: 2,
        text: 1,
        sub_items: 1,
    };
    const SNAPSHOT_PICTURE_LIST: PictureTree = PictureTree {
        root: "Name0",
        root_vars: &[
            ("dgm:chMax", &[]),
            ("dgm:chPref", &[]),
            DIR,
            ("dgm:animLvl", &[("val", "lvl")]),
        ],
        item: &[
            group("composite", None),
            shown("ParentAccentShape", "trBgShp", &[], 0),
            shown(
                "ParentText",
                "revTx",
                &[
                    ("dgm:chMax", &[("val", "1")]),
                    ("dgm:chPref", &[("val", "1")]),
                    BULLETS,
                ],
                0,
            ),
            shown("ChildText", "revTx", &NO_CHILDREN, 0),
            TreePoint {
                name: "ChildAccentShape",
                label: Some(("trBgShp", Drawn::WithSubItems)),
                vars: &[],
                parent: Some(0),
            },
            shown("Image", "alignImgPlace1", &[], 0),
        ],
        picture: 5,
        text: 2,
        sub_items: 3,
    };
    const CAPTIONED_PICTURES: PictureTree = PictureTree {
        root: "Name0",
        root_vars: &[("dgm:chMax", &[]), ("dgm:chPref", &[]), DIR],
        item: &[
            TreePoint {
                name: "composite",
                label: None,
                vars: &[
                    ("dgm:chMax", &[("val", "1")]),
                    ("dgm:chPref", &[("val", "1")]),
                ],
                parent: None,
            },
            shown("Accent", "trAlignAcc1", &NO_CHILDREN, 0),
            shown("Image", "alignImgPlace1", &NO_CHILDREN, 0),
            group("ChildComposite", Some(0)),
            TreePoint {
                name: "Child",
                label: Some(("node1", Drawn::WithSubItems)),
                vars: &[NO_CHILDREN[0], NO_CHILDREN[1], BULLETS],
                parent: Some(3),
            },
            shown(
                "Parent",
                "revTx",
                &[
                    ("dgm:chMax", &[("val", "1")]),
                    ("dgm:chPref", &[("val", "0")]),
                    BULLETS,
                ],
                3,
            ),
        ],
        picture: 2,
        text: 5,
        sub_items: 4,
    };
    const BENDING_PICTURE_CAPTION: PictureTree = PictureTree {
        root: "diagram",
        root_vars: &[DIR],
        item: &[
            group("composite", None),
            shown("Image", "bgShp", &[], 0),
            shown("Parent", "node0", &[BULLETS], 0),
        ],
        picture: 1,
        text: 2,
        sub_items: 2,
    };
    match l {
        SmartArtLayout::PictureGrid => Some(&PICTURE_GRID),
        SmartArtLayout::AlternatingPictureBlocks => Some(&ALTERNATING_PICTURE_BLOCKS),
        SmartArtLayout::SnapshotPictureList => Some(&SNAPSHOT_PICTURE_LIST),
        SmartArtLayout::CaptionedPictures => Some(&CAPTIONED_PICTURES),
        SmartArtLayout::BendingPictureCaption => Some(&BENDING_PICTURE_CAPTION),
        SmartArtLayout::BasicList
        | SmartArtLayout::Process
        | SmartArtLayout::Cycle
        | SmartArtLayout::Hierarchy
        | SmartArtLayout::OrgChart
        | SmartArtLayout::Pyramid
        | SmartArtLayout::Radial
        | SmartArtLayout::Matrix
        | SmartArtLayout::Venn => None,
    }
}

impl PictureTree {
    /// Model id of point `j` of top-level item `k`: the item's points in order, then its `sibTrans` gap. The diagram's own
    /// point is `TREE_IDS`.
    fn id(&self, k: usize, j: usize) -> String {
        model_id(TREE_IDS + 1 + (self.item.len() + 1) * k + j)
    }

    /// Each item point's `presStyleIdx` and `presStyleCnt` for the top-level items `tops` of `spec`, by item and point.
    fn style_counts(
        &self,
        spec: &SmartArtSpec,
        tops: &[usize],
    ) -> Vec<Vec<Option<(usize, usize)>>> {
        let drawn =
            |i: usize, when: Drawn| when == Drawn::Always || !spec.descendants(i).is_empty();
        let mut total: BTreeMap<&str, usize> = BTreeMap::new();
        for &i in tops {
            for (label, when) in self.item.iter().filter_map(|p| p.label) {
                *total.entry(label).or_default() += usize::from(drawn(i, when));
            }
        }
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        tops.iter()
            .map(|&i| {
                self.item
                    .iter()
                    .map(|p| {
                        let (label, when) = p.label?;
                        let n = seen.entry(label).or_default();
                        let idx = if drawn(i, when) {
                            *n += 1;
                            *n - 1
                        } else {
                            n.saturating_sub(1)
                        };
                        Some((idx, total.get(label).copied().unwrap_or(0)))
                    })
                    .collect()
            })
            .collect()
    }

    /// The tree's points: the diagram's own, then for each top-level item its points, the placeholder holding its picture, and
    /// the `sibTrans` gap before the next item. A sub-item has no point of its own, as Word shows it in a point of its item.
    fn points(
        &self,
        w: &mut W,
        spec: &SmartArtSpec,
        doc: &str,
        picture: &dyn Fn(usize) -> Option<(String, Option<usize>)>,
    ) {
        let tops = tops(spec);
        let dir: LayoutVar = ("dgm:dir", if spec.rtl { &[("val", "rev")] } else { &[] });
        let root_vars: Vec<LayoutVar> = self
            .root_vars
            .iter()
            .map(|v| if v.0 == DIR.0 { dir } else { *v })
            .collect();
        pres_xml(
            w,
            &model_id(TREE_IDS),
            &[
                ("presAssocID", doc),
                ("presName", self.root),
                ("presStyleCnt", "0"),
            ],
            &root_vars,
            None,
        );
        let counts = self.style_counts(spec, &tops);
        for (k, (&i, counts)) in tops.iter().zip(&counts).enumerate() {
            let (node, _, _, sib) = item_ids(i);
            for (j, (p, count)) in self.item.iter().zip(counts).enumerate() {
                let (idx, cnt) = count
                    .map(|(idx, cnt)| (idx.to_string(), cnt.to_string()))
                    .unzip();
                let mut pr: Vec<(&str, &str)> = vec![("presAssocID", &node), ("presName", p.name)];
                match (p.label, &idx, &cnt) {
                    (Some((label, _)), Some(idx), Some(cnt)) => {
                        pr.extend([
                            ("presStyleLbl", label),
                            ("presStyleIdx", idx),
                            ("presStyleCnt", cnt),
                        ]);
                    }
                    _ => pr.push(("presStyleCnt", "0")),
                }
                let held = if j == self.picture { picture(i) } else { None };
                pres_xml(w, &self.id(k, j), &pr, p.vars, held);
            }
            if k + 1 < tops.len() {
                pres_xml(
                    w,
                    &self.id(k, self.item.len()),
                    &[
                        ("presAssocID", &sib),
                        ("presName", "sibTrans"),
                        ("presStyleCnt", "0"),
                    ],
                    &[],
                    None,
                );
            }
        }
    }

    /// The tree's connections under layout `lo`: the diagram's text to its own point, each item's text to its top-level
    /// item's text point and each sub-item's to its top-level item's sub-item point, in outline order (`presOf`), and each point
    /// to the point it sits in (`presParOf`).
    fn connections(&self, w: &mut W, spec: &SmartArtSpec, doc: &str, lo: &str) {
        let tops = tops(spec);
        let mut next = TREE_IDS + 1 + (self.item.len() + 1) * tops.len();
        let mut cxn = |ty: &str, src: &str, dest: &str, src_ord: usize, dest_ord: usize| {
            w.empty(
                "dgm:cxn",
                &[
                    ("modelId", &model_id(next)),
                    ("type", ty),
                    ("srcId", src),
                    ("destId", dest),
                    ("srcOrd", &src_ord.to_string()),
                    ("destOrd", &dest_ord.to_string()),
                    ("presId", lo),
                ],
            );
            next += 1;
        };
        let root = model_id(TREE_IDS);
        cxn("presOf", doc, &root, 0, 0);
        for i in 0..spec.items.len() {
            let k = tops.partition_point(|&t| t <= i).saturating_sub(1);
            let top = tops.get(k).copied().unwrap_or(0);
            let (dest, ord) = match i - top {
                0 => (self.text, 0),
                n if self.sub_items == self.text => (self.text, n),
                n => (self.sub_items, n - 1),
            };
            cxn("presOf", &item_ids(i).0, &self.id(k, dest), 0, ord);
        }
        let mut root_ord = 0;
        for k in 0..tops.len() {
            for (j, p) in self.item.iter().enumerate() {
                match p.parent {
                    Some(q) => {
                        let ord = self.item[..j]
                            .iter()
                            .filter(|e| e.parent == Some(q))
                            .count();
                        cxn("presParOf", &self.id(k, q), &self.id(k, j), ord, 0);
                    }
                    None => {
                        cxn("presParOf", &root, &self.id(k, j), root_ord, 0);
                        root_ord += 1;
                    }
                }
            }
            if k + 1 < tops.len() {
                cxn(
                    "presParOf",
                    &root,
                    &self.id(k, self.item.len()),
                    root_ord,
                    0,
                );
                root_ord += 1;
            }
        }
    }
}

/// The data part (`dgm:dataModel`) of `spec`; its drawing is the story part's relationship
/// `drawing_rel`, and `pictures` gives the data part's own relationship id of each item picture it relates.
pub fn data_xml(
    spec: &SmartArtSpec,
    drawing_rel: &str,
    pictures: &dyn Fn(&str) -> Option<String>,
) -> String {
    let (lo, lo_cat) = layout_id(spec.layout);
    let tree = picture_tree(spec.layout);
    let picture = |i: usize| {
        let rel = spec.items.get(i)?.picture.as_deref().and_then(pictures)?;
        Some((rel, spec.recolor_pictures.then(|| picture_accent(spec, i))))
    };
    let (cs, cs_cat) = colors_id(spec.colors);
    let doc = model_id(0);
    let mut w = W::new();
    w.open("dgm:dataModel", &[("xmlns:dgm", NS_DGM), ("xmlns:a", NS_A)]);
    w.open("dgm:ptLst", &[]);
    w.open("dgm:pt", &[("modelId", &doc), ("type", "doc")]);
    let doc_pr = &[
        ("loTypeId", lo),
        ("loCatId", lo_cat),
        ("qsTypeId", quick_style_id(spec.style)),
        ("qsCatId", "simple"),
        ("csTypeId", &cs),
        ("csCatId", &cs_cat),
    ];
    if spec.rtl {
        w.open("dgm:prSet", doc_pr);
        w.open("dgm:presLayoutVars", &[]);
        w.empty("dgm:dir", &[("val", "rev")]);
        w.close("dgm:presLayoutVars");
        w.close("dgm:prSet");
    } else {
        w.empty("dgm:prSet", doc_pr);
    }
    w.empty("dgm:spPr", &[]);
    empty_t(&mut w);
    w.close("dgm:pt");
    // Only an organisation chart says which items are assistants and how branches hang.
    let org = spec.layout == SmartArtLayout::OrgChart;
    for (i, it) in spec.items.iter().enumerate() {
        let (node, cxn, par, sib) = item_ids(i);
        if org && it.assistant {
            w.open("dgm:pt", &[("modelId", &node), ("type", "asst")]);
        } else {
            w.open("dgm:pt", &[("modelId", &node)]);
        }
        let look = it.look.as_deref().map(ItemLook::parse);
        let scale = look
            .as_ref()
            .and_then(|l| l.scale)
            .map(|pct| (u32::from(pct) * 1000).to_string());
        let pr: Vec<(&str, &str)> = match &scale {
            Some(k) => vec![("custScaleX", k), ("custScaleY", k)],
            None => Vec::new(),
        };
        match it.hang.filter(|_| org) {
            Some(hang) => {
                w.open("dgm:prSet", &pr);
                w.open("dgm:presLayoutVars", &[]);
                match hier_branch(hang) {
                    Some(val) => w.empty("dgm:hierBranch", &[("val", val)]),
                    None => w.empty("dgm:hierBranch", &[]),
                }
                w.close("dgm:presLayoutVars");
                w.close("dgm:prSet");
            }
            None => w.empty("dgm:prSet", &pr),
        }
        look_xml(&mut w, look.as_ref());
        w.open("dgm:t", &[]);
        w.empty("a:bodyPr", &[]);
        w.empty("a:lstStyle", &[]);
        w.open("a:p", &[]);
        w.open("a:r", &[]);
        match look.as_ref().and_then(|l| l.text_color) {
            Some(c) => {
                w.open("a:rPr", &[("lang", "en-US")]);
                w.open("a:solidFill", &[]);
                w.empty("a:srgbClr", &[("val", &c.hex())]);
                w.close("a:solidFill");
                w.close("a:rPr");
            }
            None => w.empty("a:rPr", &[("lang", "en-US")]),
        }
        w.leaf("a:t", &[], &it.text);
        w.close("a:r");
        w.close("a:p");
        w.close("dgm:t");
        w.close("dgm:pt");
        for (id, ty) in [(&par, "parTrans"), (&sib, "sibTrans")] {
            w.open("dgm:pt", &[("modelId", id), ("type", ty), ("cxnId", &cxn)]);
            w.empty("dgm:prSet", &[]);
            w.empty("dgm:spPr", &[]);
            empty_t(&mut w);
            w.close("dgm:pt");
        }
        // A picture no placeholder of the layout draws is kept on a presentation point of the item's own.
        if !(tree.is_some() && it.level == 0)
            && let Some(p) = picture(i)
        {
            pres_xml(
                &mut w,
                &model_id(PRES_IDS + i),
                &[
                    ("presAssocID", &node),
                    ("presName", "picture"),
                    ("presStyleLbl", "alignImgPlace1"),
                ],
                &[],
                Some(p),
            );
        }
    }
    if let Some(tree) = tree {
        tree.points(&mut w, spec, &doc, &picture);
    }
    w.close("dgm:ptLst");
    w.open("dgm:cxnLst", &[]);
    let parents = spec.parents();
    let mut order = vec![0usize; spec.items.len() + 1];
    for (i, p) in parents.iter().enumerate() {
        let (node, cxn, par, sib) = item_ids(i);
        let src = p.map_or_else(|| doc.clone(), |p| item_ids(p).0);
        let slot = p.map_or(0, |p| p + 1);
        let ord = order.get(slot).copied().unwrap_or(0);
        if let Some(o) = order.get_mut(slot) {
            *o += 1;
        }
        w.empty(
            "dgm:cxn",
            &[
                ("modelId", &cxn),
                ("srcId", &src),
                ("destId", &node),
                ("srcOrd", &ord.to_string()),
                ("destOrd", "0"),
                ("parTransId", &par),
                ("sibTransId", &sib),
            ],
        );
    }
    if let Some(tree) = tree {
        tree.connections(&mut w, spec, &doc, lo);
    }
    w.close("dgm:cxnLst");
    w.empty("dgm:bg", &[]);
    w.empty("dgm:whole", &[]);
    w.open("dgm:extLst", &[]);
    w.open("a:ext", &[("uri", DRAWING_EXT_URI)]);
    w.empty(
        "dsp:dataModelExt",
        &[
            ("xmlns:dsp", NS_DSP),
            ("relId", drawing_rel),
            (
                "minVer",
                "http://schemas.openxmlformats.org/drawingml/2006/diagram",
            ),
        ],
    );
    w.close("a:ext");
    if spec.recolor_pictures {
        w.open("a:ext", &[("uri", RECOLOR_EXT_URI)]);
        w.empty(
            "dgm14:recolorImg",
            &[("xmlns:dgm14", NS_DGM14), ("val", "1")],
        );
        w.close("a:ext");
    }
    w.close("dgm:extLst");
    w.close("dgm:dataModel");
    w.s
}

// ---- reading back ----

/// An item's own look from its node point ([`look_xml`] and the run's colour).
fn look_of(p: &El) -> ItemLook {
    let mut l = ItemLook::default();
    if let Some(v) = p
        .child("dgm:prSet")
        .and_then(|pr| pr.attr("custScaleX"))
        .and_then(|v| v.parse::<u32>().ok())
    {
        l.scale = u16::try_from(v / 1000).ok();
    }
    let rgb = |e: Option<&El>| {
        e.and_then(|f| f.child("a:srgbClr"))
            .and_then(|c| c.attr("val"))
            .and_then(Rgb::parse)
    };
    if let Some(sp) = p.child("dgm:spPr") {
        l.shape = sp
            .child("a:prstGeom")
            .and_then(|g| g.attr("prst"))
            .map(str::to_string);
        l.fill = rgb(sp.child("a:solidFill"));
        l.no_fill = sp.child("a:noFill").is_some();
        if let Some(ln) = sp.child("a:ln") {
            l.line = rgb(ln.child("a:solidFill"));
            l.no_line = ln.child("a:noFill").is_some();
            l.line_width = ln
                .attr("w")
                .and_then(|v| v.parse::<u32>().ok())
                .map(|v| u16::try_from(v / 127).unwrap_or(u16::MAX));
        }
    }
    l.text_color = rgb(p
        .child("dgm:t")
        .and_then(|t| t.child("a:p"))
        .and_then(|p| p.child("a:r"))
        .and_then(|r| r.child("a:rPr"))
        .and_then(|r| r.child("a:solidFill")));
    l
}

/// The graphic a data part holds, when the part is exactly what [`data_xml`] writes for it (so
/// editing and saving it loses nothing). `None` for any other diagram. `image` turns a relationship id of the data part into a
/// `Document::media` key.
pub(crate) fn spec_of(
    data: &El,
    image: &mut dyn FnMut(&str) -> Option<String>,
) -> Option<SmartArtSpec> {
    let pts = data.child("dgm:ptLst")?;
    let doc = pts
        .children("dgm:pt")
        .find(|p| p.attr("type") == Some("doc"))?;
    let pr = doc.child("dgm:prSet")?;
    let lo = pr.attr("loTypeId")?;
    let layout = SmartArtLayout::ALL
        .into_iter()
        .find(|l| layout_id(*l).0 == lo)?;
    let qs = pr.attr("qsTypeId")?;
    let style = SmartArtStyle::ALL
        .into_iter()
        .find(|s| quick_style_id(*s) == qs)?;
    let cs = pr.attr("csTypeId")?;
    let colors = SmartArtColors::ALL
        .into_iter()
        .find(|c| colors_id(*c).0 == cs)?;
    let rtl = pr
        .child("dgm:presLayoutVars")
        .and_then(|v| v.child("dgm:dir"))
        .and_then(|d| d.attr("val"))
        == Some("rev");
    let rel = data.find("dsp:dataModelExt")?.attr("relId")?.to_string();
    // Items are node points (no type, or an assistant's) in order; more than the model holds can't be ours.
    let nodes: Vec<&El> = pts
        .children("dgm:pt")
        .filter(|p| matches!(p.attr("type"), None | Some("asst")))
        .take(MAX_ITEMS + 1)
        .collect();
    if nodes.len() > MAX_ITEMS {
        return None;
    }
    let doc_id = doc.attr("modelId")?;
    let index: Vec<&str> = nodes.iter().filter_map(|p| p.attr("modelId")).collect();
    let mut levels: Vec<Option<u8>> = vec![None; nodes.len()];
    // The outline is the parent connections (no type is the schema's `parOf`); a presentation connection is left to `same`.
    for c in data
        .child("dgm:cxnLst")?
        .children("dgm:cxn")
        .filter(|c| matches!(c.attr("type"), None | Some("parOf")))
        .take(MAX_ITEMS + 1)
    {
        let dest = index.iter().position(|id| Some(*id) == c.attr("destId"))?;
        let src = c.attr("srcId")?;
        let level = if src == doc_id {
            0
        } else {
            let p = index.iter().position(|id| *id == src)?;
            levels.get(p).copied().flatten()?.checked_add(1)?
        };
        *levels.get_mut(dest)? = Some(level);
    }
    let mut items = nodes
        .iter()
        .zip(&levels)
        .map(|(p, l)| {
            let text: String = p
                .child("dgm:t")?
                .child("a:p")?
                .children("a:r")
                .filter_map(|r| r.child("a:t"))
                .map(|t| t.text())
                .collect();
            let look = look_of(p);
            let hang = match p
                .child("dgm:prSet")
                .and_then(|pr| pr.child("dgm:presLayoutVars"))
                .and_then(|v| v.child("dgm:hierBranch"))
            {
                Some(b) => Some(
                    SmartArtHang::ALL
                        .into_iter()
                        .find(|h| hier_branch(*h) == b.attr("val"))?,
                ),
                None => None,
            };
            Some(SmartArtItem {
                text,
                level: (*l)?,
                look: if look.is_empty() {
                    None
                } else {
                    Some(look.text())
                },
                assistant: p.attr("type") == Some("asst"),
                hang,
                picture: None,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    // An item's picture is the blip on a presentation point of the item; `same` checks every presentation point.
    let mut embeds: Vec<(String, String)> = Vec::new();
    for (p, blip) in pts
        .children("dgm:pt")
        .filter(|p| p.attr("type") == Some("pres"))
        .filter_map(|p| Some((p, p.find("a:blip")?)))
    {
        let of = p.child("dgm:prSet")?.attr("presAssocID")?;
        let at = index.iter().position(|id| *id == of)?;
        let item = items.get_mut(at).filter(|it| it.picture.is_none())?;
        let embed = blip.attr("r:embed")?;
        let key = image(embed)?;
        embeds.push((key.clone(), embed.to_owned()));
        item.picture = Some(key);
    }
    let recolor_pictures = data.child("dgm:extLst").is_some_and(|list| {
        list.children("a:ext").any(|e| {
            e.attr("uri") == Some(RECOLOR_EXT_URI)
                && e.els()
                    .any(|m| m.local() == "recolorImg" && m.attr("val") == Some("1"))
        })
    });
    let spec = SmartArtSpec {
        layout,
        items,
        colors,
        rtl,
        style,
        recolor_pictures,
    }
    .sanitized();
    // Editable only when nothing would be lost: writing the model again gives the same part.
    let embed_of = |key: &str| {
        embeds
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, embed)| embed.clone())
    };
    let again = xml::parse(data_xml(&spec, &rel, &embed_of).as_bytes()).ok()?;
    same(data, &again, 0).then_some(spec)
}

/// Whether two elements are the same markup: names, attributes (in any order), child elements in
/// order and text (whitespace-only text between elements ignored).
fn same(a: &El, b: &El, depth: usize) -> bool {
    if depth > MAX_DEPTH || a.name != b.name || a.attrs.len() != b.attrs.len() {
        return false;
    }
    if !a.attrs.iter().all(|(k, v)| b.attr(k) == Some(v.as_str())) {
        return false;
    }
    let text = |e: &El| -> String {
        e.kids
            .iter()
            .filter_map(|n| match n {
                Node::Text(t) if !t.trim().is_empty() => Some(t.as_str()),
                _ => None,
            })
            .collect()
    };
    if text(a) != text(b) {
        return false;
    }
    let (mut x, mut y) = (a.els(), b.els());
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) if same(p, q, depth + 1) => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ew_doc::THEME_COLORS;

    use crate::read::diagram::tests::ends;

    fn parse(s: &str) -> El {
        xml::parse(s.as_bytes()).unwrap()
    }

    fn names(e: &El) -> Vec<&str> {
        e.els().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn every_layout_reads_back_and_draws_inside_its_frame() {
        for layout in SmartArtLayout::ALL {
            for colors in [SmartArtColors::Accent3, SmartArtColors::Colorful] {
                let mut spec = SmartArtSpec::sample(layout);
                spec.colors = colors;
                spec.items.push(SmartArtItem::new("Under <last> & more", 1));
                let spec = spec.sanitized();
                assert_eq!(
                    spec_of(&parse(&data_xml(&spec, "rId9", &|_| None)), &mut |_| None).as_ref(),
                    Some(&spec),
                    "{layout:?}"
                );
                let items = smart_art_items(&spec, &THEME_COLORS, &BTreeMap::new(), 400.0, 250.0);
                assert!(
                    items.iter().any(|i| matches!(i, GraphicItem::Text { .. })),
                    "{layout:?} has text"
                );
                for it in &items {
                    let corners = match it {
                        GraphicItem::Shape { rect, .. } => {
                            vec![(rect[0], rect[1]), (rect[0] + rect[2], rect[1] + rect[3])]
                        }
                        GraphicItem::Path { segs, .. } => ends(segs),
                        _ => Vec::new(),
                    };
                    for (x, y) in corners {
                        assert!(
                            (-0.5..=400.5).contains(&x) && (-0.5..=250.5).contains(&y),
                            "{layout:?}: {it:?}"
                        );
                    }
                }
            }
        }
    }

    /// The organisation chart sample with a hang on the top (Left) and on a child (Standard) and the Intense Effect style.
    fn styled_org_chart() -> SmartArtSpec {
        let mut spec = SmartArtSpec::sample(SmartArtLayout::OrgChart);
        spec.items[0].hang = Some(SmartArtHang::Left);
        spec.items[2].hang = Some(SmartArtHang::Standard);
        spec.style = SmartArtStyle::IntenseEffect;
        spec.sanitized()
    }

    /// Word's data part names the layout, the quick style, each assistant (`type="asst"`) and each branch layout
    /// (`dgm:hierBranch`, no `val` for Standard and `l` for Left Hanging), and Super reads them back.
    #[test]
    fn an_org_chart_s_assistants_hangs_and_style_read_back() {
        let spec = styled_org_chart();
        let data = data_xml(&spec, "rId9", &|_| None);
        for (want, count) in [
            (
                r#"loTypeId="urn:microsoft.com/office/officeart/2005/8/layout/orgChart1""#,
                1,
            ),
            (
                r#"qsTypeId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple5""#,
                1,
            ),
            (r#"type="asst""#, 1),
            (r#"<dgm:hierBranch val="l"/>"#, 1),
            ("<dgm:hierBranch/>", 1),
        ] {
            assert_eq!(data.matches(want).count(), count, "{want} in {data}");
        }
        assert_eq!(
            spec_of(&parse(&data), &mut |_| None).as_ref(),
            Some(&spec),
            "the part reads back to the chart"
        );
        assert_eq!(
            spec_of(
                &parse(&data.replace(r#"val="l""#, r#"val="init""#)),
                &mut |_| None
            ),
            None,
            "a branch layout nobody set is Word's, not EasyWriter's"
        );
    }

    /// The data part of the Basic List sample, which a diagram with no picture writes unchanged.
    const BASIC_LIST_DATA: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000000}" type="doc"><dgm:prSet loTypeId="urn:microsoft.com/office/officeart/2005/8/layout/default" loCatId="list" qsTypeId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1" qsCatId="simple" csTypeId="urn:microsoft.com/office/officeart/2005/8/colors/accent1_2" csCatId="accent1"/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000001}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Ideas</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000003}" type="parTrans" cxnId="{5743A57A-0000-4000-8000-000000000002}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000004}" type="sibTrans" cxnId="{5743A57A-0000-4000-8000-000000000002}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000005}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Notes</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000007}" type="parTrans" cxnId="{5743A57A-0000-4000-8000-000000000006}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000008}" type="sibTrans" cxnId="{5743A57A-0000-4000-8000-000000000006}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000009}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Drafts</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-00000000000B}" type="parTrans" cxnId="{5743A57A-0000-4000-8000-00000000000A}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-00000000000C}" type="sibTrans" cxnId="{5743A57A-0000-4000-8000-00000000000A}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-00000000000D}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Edits</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-00000000000F}" type="parTrans" cxnId="{5743A57A-0000-4000-8000-00000000000E}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000010}" type="sibTrans" cxnId="{5743A57A-0000-4000-8000-00000000000E}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000011}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Final</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000013}" type="parTrans" cxnId="{5743A57A-0000-4000-8000-000000000012}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt><dgm:pt modelId="{5743A57A-0000-4000-8000-000000000014}" type="sibTrans" cxnId="{5743A57A-0000-4000-8000-000000000012}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="{5743A57A-0000-4000-8000-000000000002}" srcId="{5743A57A-0000-4000-8000-000000000000}" destId="{5743A57A-0000-4000-8000-000000000001}" srcOrd="0" destOrd="0" parTransId="{5743A57A-0000-4000-8000-000000000003}" sibTransId="{5743A57A-0000-4000-8000-000000000004}"/><dgm:cxn modelId="{5743A57A-0000-4000-8000-000000000006}" srcId="{5743A57A-0000-4000-8000-000000000000}" destId="{5743A57A-0000-4000-8000-000000000005}" srcOrd="1" destOrd="0" parTransId="{5743A57A-0000-4000-8000-000000000007}" sibTransId="{5743A57A-0000-4000-8000-000000000008}"/><dgm:cxn modelId="{5743A57A-0000-4000-8000-00000000000A}" srcId="{5743A57A-0000-4000-8000-000000000000}" destId="{5743A57A-0000-4000-8000-000000000009}" srcOrd="2" destOrd="0" parTransId="{5743A57A-0000-4000-8000-00000000000B}" sibTransId="{5743A57A-0000-4000-8000-00000000000C}"/><dgm:cxn modelId="{5743A57A-0000-4000-8000-00000000000E}" srcId="{5743A57A-0000-4000-8000-000000000000}" destId="{5743A57A-0000-4000-8000-00000000000D}" srcOrd="3" destOrd="0" parTransId="{5743A57A-0000-4000-8000-00000000000F}" sibTransId="{5743A57A-0000-4000-8000-000000000010}"/><dgm:cxn modelId="{5743A57A-0000-4000-8000-000000000012}" srcId="{5743A57A-0000-4000-8000-000000000000}" destId="{5743A57A-0000-4000-8000-000000000011}" srcOrd="4" destOrd="0" parTransId="{5743A57A-0000-4000-8000-000000000013}" sibTransId="{5743A57A-0000-4000-8000-000000000014}"/></dgm:cxnLst><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="rId9" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#;

    /// The Picture Grid sample with Recolor Pictures on and a picture in its first item.
    fn grid_with_a_picture() -> SmartArtSpec {
        let mut spec = SmartArtSpec::sample(SmartArtLayout::PictureGrid);
        spec.recolor_pictures = true;
        spec.items[0].picture = Some("image1.png".into());
        spec.sanitized()
    }

    /// Word names Picture Grid by its urn in the picture category, keeps a picture in a placeholder only with its whole tree of
    /// presentation points in the data part, the picture on the placeholder's point (`rect1`, `alignImgPlace1`) related through
    /// the part's own relationships, and marks Recolor Pictures with the `recolorImg` extension and a duotone in the picture. Word's tree for the four
    /// items: `Name0`, then per item `composite`, `rect2` and `rect1`, and `sibTrans` between items, joined by 5 `presOf` and 15
    /// `presParOf` connections (Word's saved copy of `word_probe_of_smart_art_layouts`' smartart-pictureGrid.docx).
    #[test]
    fn a_picture_grid_s_pictures_and_recolour_read_back() {
        let spec = grid_with_a_picture();
        let data = data_xml(&spec, "rId9", &|k| {
            (k == "image1.png").then(|| "rId1".to_string())
        });
        for (want, count) in [
            (
                r#"loTypeId="urn:microsoft.com/office/officeart/2008/layout/PictureGrid""#,
                1,
            ),
            (r#"loCatId="picture""#, 1),
            (r#"type="pres""#, 16),
            (r#"presName="Name0""#, 1),
            (r#"presName="composite""#, 4),
            (r#"presName="rect2" presStyleLbl="revTx""#, 4),
            (r#"presName="rect1" presStyleLbl="alignImgPlace1""#, 4),
            (r#"presName="sibTrans""#, 3),
            (r#"type="presOf""#, 5),
            (r#"type="presParOf""#, 15),
            (
                r#"presId="urn:microsoft.com/office/officeart/2008/layout/PictureGrid""#,
                20,
            ),
            (r#"r:embed="rId1""#, 1),
            ("<a:duotone>", 1),
            (r#"uri="{C62137D5-CB1D-491B-B009-E17868A290BF}""#, 1),
        ] {
            assert_eq!(data.matches(want).count(), count, "{want} in {data}");
        }
        let x = parse(&data);
        let holder = x
            .child("dgm:ptLst")
            .and_then(|l| l.children("dgm:pt").find(|p| p.find("a:blip").is_some()))
            .and_then(|p| p.child("dgm:prSet"))
            .expect("a point holds the picture");
        assert_eq!(
            (holder.attr("presName"), holder.attr("presAssocID")),
            (
                Some("rect1"),
                Some("{5743A57A-0000-4000-8000-000000000001}")
            ),
            "the picture is on the placeholder of item 0's node"
        );
        let image = |id: &str| (id == "rId1").then(|| "image1.png".to_string());
        assert_eq!(
            spec_of(&x, &mut |id| image(id)).as_ref(),
            Some(&spec),
            "the part reads back to the grid with its picture and recolour"
        );
        assert_eq!(
            spec_of(
                &parse(&data.replacen(r#"presName="rect1""#, r#"presName="photo""#, 1)),
                &mut |id| image(id)
            ),
            None,
            "a picture on a point Word's tree does not name is not EasyWriter's"
        );
        assert_eq!(
            data_xml(
                &SmartArtSpec::sample(SmartArtLayout::BasicList),
                "rId9",
                &|_| None
            ),
            BASIC_LIST_DATA,
            "a diagram with no picture writes the data part it wrote before"
        );
    }

    /// A grid of as many items as the model holds still reads its outline once Word's tree adds its own connections.
    #[test]
    fn a_picture_grid_reads_its_connections_past_the_tree() {
        let mut spec = SmartArtSpec {
            layout: SmartArtLayout::PictureGrid,
            items: (0..MAX_ITEMS)
                .map(|i| SmartArtItem::new(format!("Item {i}"), 0))
                .collect(),
            ..Default::default()
        };
        spec.items[MAX_ITEMS - 1].picture = Some("image1.png".into());
        let spec = spec.sanitized();
        let data = data_xml(&spec, "rId9", &|k| {
            (k == "image1.png").then(|| "rId1".to_string())
        });
        assert_eq!(
            data.matches(r#"type="presParOf""#).count(),
            4 * MAX_ITEMS - 1,
            "the part holds Word's tree"
        );
        assert_eq!(
            spec_of(&parse(&data), &mut |id| (id == "rId1")
                .then(|| "image1.png".to_string()))
            .as_ref(),
            Some(&spec),
            "the part reads back to the grid with its last item's picture"
        );
    }

    /// Word gives a sub-item no presentation point of its own: its text joins its top-level item's caption (`rect2`) by a
    /// `presOf` connection after the item's own (`destOrd` 1), and the captions and placeholders still count the top-level
    /// items. Word saves a mirror on `Name0` (Word's saved copies of `word_probe_of_smart_art_layouts`'
    /// smartart-pictureGrid-pictures.docx and smartart-process-rtl.docx).
    #[test]
    fn a_picture_grid_s_sub_item_and_mirror_are_where_word_writes_them() {
        let mut spec = SmartArtSpec::sample(SmartArtLayout::PictureGrid);
        spec.items.insert(2, SmartArtItem::new("Lunch", 1));
        spec.rtl = true;
        let spec = spec.sanitized();
        let data = data_xml(&spec, "rId9", &|_| None);
        for (want, count) in [
            (r#"type="pres""#, 16),
            (r#"type="presOf""#, 6),
            (r#"type="presParOf""#, 15),
            (r#"presStyleCnt="4""#, 8),
            (r#"presAssocID="{5743A57A-0000-4000-8000-000000000009}""#, 0),
            (r#"<dgm:dir val="rev"/>"#, 2),
        ] {
            assert_eq!(data.matches(want).count(), count, "{want} in {data}");
        }
        let x = parse(&data);
        let noon_caption = x
            .child("dgm:ptLst")
            .and_then(|l| {
                l.children("dgm:pt").find(|p| {
                    p.child("dgm:prSet").is_some_and(|pr| {
                        pr.attr("presName") == Some("rect2")
                            && pr.attr("presAssocID")
                                == Some("{5743A57A-0000-4000-8000-000000000005}")
                    })
                })
            })
            .and_then(|p| p.attr("modelId"))
            .expect("Noon has a caption");
        let lunch = x
            .child("dgm:cxnLst")
            .and_then(|l| {
                l.children("dgm:cxn").find(|c| {
                    c.attr("type") == Some("presOf")
                        && c.attr("srcId") == Some("{5743A57A-0000-4000-8000-000000000009}")
                })
            })
            .expect("Lunch's text has a presentation connection");
        assert_eq!(
            (
                lunch.attr("destId"),
                lunch.attr("srcOrd"),
                lunch.attr("destOrd")
            ),
            (Some(noon_caption), Some("0"), Some("1")),
            "Lunch's text joins Noon's caption after Noon's own"
        );
        assert_eq!(
            spec_of(&x, &mut |_| None).as_ref(),
            Some(&spec),
            "the part reads back to the mirrored grid with its sub-item"
        );
    }

    /// Super's Picture Grid keeps the relations of Word's in a 432 by 252 pt frame: two columns and two rows of squares 0.1 of
    /// their side apart, each under its caption, centred with the captions. Word's squares are 100.6 pt and centred at
    /// y 135.05 = 126 + 0.09 × 100.6; Super's gaps of 0.1 give 102.4. A 3 by 2 px picture fills its square and keeps its shape, a sixth of
    /// its width off each side ("A picture in a placeholder").
    #[test]
    fn a_picture_grid_draws_where_word_does() {
        let spec = grid_with_a_picture();
        let mut boxes = smart_art_boxes(&spec, 432.0, 252.0);
        boxes.sort_by_key(|(i, _)| *i);
        assert_eq!(
            boxes.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            [0, 1, 2, 3],
            "each item's square once"
        );
        let b: Vec<[f32; 4]> = boxes.into_iter().map(|(_, b)| b).collect();
        let side = b[0][2];
        for s in &b {
            assert!(
                (s[2] - s[3]).abs() < 0.01 && (s[2] - side).abs() < 0.01,
                "square and alike: {b:?}"
            );
        }
        assert!(
            (side - 102.4).abs() < 0.5,
            "the side the 0.1 gaps give: {side}"
        );
        assert!((side - 100.6).abs() < 2.5, "near Word's 100.6: {side}");
        assert!(
            same_at(b[0][1], b[1][1])
                && same_at(b[2][1], b[3][1])
                && same_at(b[0][0], b[2][0])
                && same_at(b[1][0], b[3][0])
                && b[1][0] > b[0][0]
                && b[2][1] > b[0][1],
            "two columns and two rows in outline order: {b:?}"
        );
        assert!(
            (b[1][0] - right(b[0]) - 0.1 * side).abs() < 0.5,
            "the columns 0.1 of the side apart: {b:?}"
        );
        for (k, s) in b.iter().enumerate() {
            assert!(
                s[0] >= -0.01 && s[1] >= -0.01 && right(*s) <= 432.01 && bottom(*s) <= 252.01,
                "inside the frame: {s:?}"
            );
            for t in &b[k + 1..] {
                assert!(
                    right(*s) <= t[0] + 0.01
                        || right(*t) <= s[0] + 0.01
                        || bottom(*s) <= t[1] + 0.01
                        || bottom(*t) <= s[1] + 0.01,
                    "no two overlap: {s:?} {t:?}"
                );
            }
        }
        let (x0, y0) = (b[0][0], b[0][1]);
        let (x1, y1) = (right(b[3]), bottom(b[3]));
        assert!(
            ((x0 + x1) / 2.0 - 216.0).abs() < 0.5,
            "centred across: {b:?}"
        );
        assert!(
            ((y0 + y1) / 2.0 - (126.0 + 0.09 * side)).abs() < 0.5,
            "centred down with the captions: {b:?}"
        );
        let drawing = drawing_xml(&spec, 432.0, 252.0, &|k| {
            (k == "image1.png").then(|| PictureRef {
                rel: "rId1".into(),
                size: Some((3, 2)),
            })
        });
        let tree = parse(&drawing);
        let shapes: Vec<(&El, [f32; 4])> = tree
            .child("dsp:spTree")
            .expect("the shapes")
            .children("dsp:sp")
            .map(|sp| {
                let x = sp
                    .child("dsp:spPr")
                    .and_then(|p| p.child("a:xfrm"))
                    .expect("placed");
                let n = |e: &str, a: &str| {
                    x.child(e)
                        .and_then(|v| v.attr(a))
                        .and_then(|v| v.parse::<f32>().ok())
                        .expect("a length")
                        / EMU_PT
                };
                (
                    sp,
                    [
                        n("a:off", "x"),
                        n("a:off", "y"),
                        n("a:ext", "cx"),
                        n("a:ext", "cy"),
                    ],
                )
            })
            .collect();
        assert_eq!(shapes.len(), 8, "a picture and a caption per item");
        for pair in shapes.chunks(2) {
            let [(picture, p), (caption, c)] = pair else {
                panic!("pairs")
            };
            assert!(
                picture.child("dsp:txBody").is_none() && caption.child("dsp:txBody").is_some(),
                "the picture first, then its caption"
            );
            assert!(
                (c[0] - p[0]).abs() < 0.01 && (c[2] - p[2]).abs() < 0.01,
                "the caption is as wide as its picture and over it: {c:?} {p:?}"
            );
            assert!(
                (p[1] - bottom(*c) - 0.03 * side).abs() < 0.5,
                "the caption ends 0.03 of the side above the picture: {c:?} {p:?}"
            );
        }
        assert_eq!(
            drawing
                .matches(r#"<a:fillRect l="-25000" r="-25000"/>"#)
                .count(),
            1,
            "item 0's picture fills its square and keeps its shape: {drawing}"
        );
    }

    /// Super draws the picture of a grid's item from its own drawing, cropped to the square as Word crops it and in two tones.
    #[test]
    fn a_picture_grid_s_items_hold_its_cropped_picture() {
        use ew_doc::adjust::Recolor;
        let png: Vec<u8> = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x02, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x12, 0x16, 0xf1, 0x4d, 0x00, 0x00, 0x00, 0x10, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x38, 0x21, 0x27, 0x07, 0x41, 0x0c, 0x70, 0x16, 0x00, 0x41, 0x00, 0x06,
            0x19, 0x3c, 0x45, 0x41, 0x96, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
            0x42, 0x60, 0x82,
        ];
        let media = BTreeMap::from([("image1.png".to_string(), Arc::new(png))]);
        let items = smart_art_items(&grid_with_a_picture(), &THEME_COLORS, &media, 432.0, 252.0);
        let pictures: Vec<&GraphicItem> = items
            .iter()
            .filter(|it| matches!(it, GraphicItem::Image { .. }))
            .collect();
        let [
            GraphicItem::Image {
                media,
                crop,
                recolor,
                ..
            },
        ] = pictures[..]
        else {
            panic!("one picture: {pictures:?}")
        };
        assert_eq!(media, "image1.png", "the item's picture");
        let want = [1.0 / 6.0, 0.0, 1.0 / 6.0, 0.0];
        assert!(
            crop.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4),
            "a sixth off each side: {crop:?}"
        );
        assert!(
            matches!(recolor, Some(Recolor::Duotone(..))),
            "in two tones: {recolor:?}"
        );
    }

    /// The four picture layouts beside Picture Grid with their sample items at 432 by 252 pt: each item's picture and text in
    /// Super's drawing are within 3 pt of Word's on every edge, every box inside the frame and no two pictures overlapping.
    /// Word's boxes are its own drawing of `word_probe_of_smart_art_layouts`' smartart-<id>.docx, in points.
    #[test]
    fn the_picture_layouts_draw_where_word_does() {
        type Boxes = [([f32; 4], [f32; 4]); 4];
        let word: [(SmartArtLayout, Boxes); 4] = [
            (
                SmartArtLayout::AlternatingPictureBlocks,
                [
                    ([123.5, 0.0, 55.5, 56.1], [184.6, 0.0, 123.9, 56.1]),
                    ([253.0, 65.3, 55.5, 56.1], [123.5, 65.3, 123.9, 56.1]),
                    ([123.5, 130.6, 55.5, 56.1], [184.6, 130.6, 123.9, 56.1]),
                    ([253.0, 195.9, 55.5, 56.1], [123.5, 195.9, 123.9, 56.1]),
                ],
            ),
            (
                SmartArtLayout::SnapshotPictureList,
                [
                    ([1.2, 16.5, 124.8, 87.4], [11.2, 103.9, 119.7, 11.0]),
                    ([1.2, 132.1, 124.8, 87.4], [11.2, 219.5, 119.7, 11.0]),
                    ([221.2, 16.5, 124.8, 87.4], [231.2, 103.9, 119.7, 11.0]),
                    ([221.2, 132.1, 124.8, 87.4], [231.2, 219.5, 119.7, 11.0]),
                ],
            ),
            (
                SmartArtLayout::CaptionedPictures,
                [
                    ([53.1, 9.7, 88.8, 75.4], [53.1, 85.1, 88.8, 31.3]),
                    ([171.6, 9.7, 88.8, 75.4], [171.6, 85.1, 88.8, 31.3]),
                    ([290.1, 9.7, 88.8, 75.4], [290.1, 85.1, 88.8, 31.3]),
                    ([171.6, 135.6, 88.8, 75.4], [171.6, 211.0, 88.8, 31.3]),
                ],
            ),
            (
                SmartArtLayout::BendingPictureCaption,
                [
                    ([54.1, 2.4, 142.9, 105.6], [82.9, 88.8, 123.1, 29.6]),
                    ([225.9, 2.4, 142.9, 105.6], [254.8, 88.8, 123.1, 29.6]),
                    ([54.1, 133.6, 142.9, 105.6], [82.9, 220.0, 123.1, 29.6]),
                    ([225.9, 133.6, 142.9, 105.6], [254.8, 220.0, 123.1, 29.6]),
                ],
            ),
        ];
        let edges = |b: [f32; 4]| [b[0], b[1], right(b), bottom(b)];
        for (layout, boxes) in word {
            let spec = SmartArtSpec::sample(layout);
            let shapes = super::layout(&spec, 432.0, 252.0);
            for (i, (picture, text)) in boxes.into_iter().enumerate() {
                let drawn = |text_box: bool| {
                    shapes
                        .iter()
                        .find(|sh| {
                            sh.item == Some(i)
                                && if text_box {
                                    sh.text.first().is_some_and(|(t, child)| {
                                        !child && *t == spec.items[i].text
                                    })
                                } else {
                                    sh.text.is_empty()
                                }
                        })
                        .map(|sh| sh.b)
                        .unwrap_or_else(|| panic!("{layout:?} draws item {i}'s box"))
                };
                for (want, got) in [(picture, drawn(false)), (text, drawn(true))] {
                    assert!(
                        edges(want)
                            .iter()
                            .zip(edges(got))
                            .all(|(a, b)| (a - b).abs() <= 3.0),
                        "{layout:?} item {i}: Word {want:?}, EasyWriter {got:?}"
                    );
                    assert!(
                        got[0] >= -0.01
                            && got[1] >= -0.01
                            && right(got) <= 432.01
                            && bottom(got) <= 252.01,
                        "{layout:?} item {i} inside the frame: {got:?}"
                    );
                }
            }
            let pictures: Vec<[f32; 4]> = smart_art_boxes(&spec, 432.0, 252.0)
                .into_iter()
                .map(|(_, b)| b)
                .collect();
            for (k, s) in pictures.iter().enumerate() {
                for t in &pictures[k + 1..] {
                    assert!(
                        right(*s) <= t[0] + 0.01
                            || right(*t) <= s[0] + 0.01
                            || bottom(*s) <= t[1] + 0.01
                            || bottom(*t) <= s[1] + 0.01,
                        "{layout:?}: no two pictures overlap: {s:?} {t:?}"
                    );
                }
            }
        }
    }

    /// Each of the four picture layouts beside Picture Grid writes Word's tree for Picture Grid's five probe items: as many
    /// presentation points and `presOf` and `presParOf` connections as Word's saved copy of the probe's
    /// smartart-<id>-pictures.docx holds, every connection under the layout's urn, and each picture on its own item's
    /// placeholder; the part reads back to the diagram. A layout has a tree exactly when it holds pictures.
    #[test]
    fn every_picture_layout_writes_word_s_tree_and_reads_back() {
        for layout in SmartArtLayout::ALL {
            assert_eq!(
                picture_tree(layout).is_some(),
                layout.holds_pictures(),
                "{layout:?} has Word's tree exactly when it holds pictures"
            );
        }
        for (layout, placeholder, points, of, par_of) in [
            (SmartArtLayout::AlternatingPictureBlocks, "rect1", 16, 6, 15),
            (SmartArtLayout::SnapshotPictureList, "Image", 28, 6, 27),
            (SmartArtLayout::CaptionedPictures, "Image", 28, 6, 27),
            (SmartArtLayout::BendingPictureCaption, "Image", 16, 6, 15),
        ] {
            let mut spec = SmartArtSpec {
                layout,
                items: ["Morning", "Noon", "Lunch", "Evening", "Night"]
                    .into_iter()
                    .zip([0, 0, 1, 0, 0])
                    .map(|(text, level)| SmartArtItem::new(text, level))
                    .collect(),
                ..Default::default()
            };
            spec.items[0].picture = Some("image1.png".into());
            spec.items[3].picture = Some("image2.png".into());
            let spec = spec.sanitized();
            let rel = |k: &str| match k {
                "image1.png" => Some("rId1".to_string()),
                "image2.png" => Some("rId2".to_string()),
                _ => None,
            };
            let data = data_xml(&spec, "rId9", &rel);
            let urn = format!(r#"presId="{}""#, layout_id(layout).0);
            for (want, count) in [
                (r#"type="pres""#.to_string(), points),
                (r#"type="presOf""#.to_string(), of),
                (r#"type="presParOf""#.to_string(), par_of),
                (urn, of + par_of),
            ] {
                assert_eq!(
                    data.matches(&want).count(),
                    count,
                    "{layout:?}: {want} in {data}"
                );
            }
            let x = parse(&data);
            let holders: Vec<(Option<&str>, Option<&str>, Option<&str>)> = x
                .child("dgm:ptLst")
                .expect("the points")
                .children("dgm:pt")
                .filter_map(|p| {
                    let blip = p.find("a:blip")?;
                    let pr = p.child("dgm:prSet")?;
                    Some((
                        pr.attr("presName"),
                        pr.attr("presAssocID"),
                        blip.attr("r:embed"),
                    ))
                })
                .collect();
            assert_eq!(
                holders,
                [
                    (
                        Some(placeholder),
                        Some("{5743A57A-0000-4000-8000-000000000001}"),
                        Some("rId1")
                    ),
                    (
                        Some(placeholder),
                        Some("{5743A57A-0000-4000-8000-00000000000D}"),
                        Some("rId2")
                    ),
                ],
                "{layout:?}: each picture on its own item's placeholder"
            );
            let image = |id: &str| match id {
                "rId1" => Some("image1.png".to_string()),
                "rId2" => Some("image2.png".to_string()),
                _ => None,
            };
            assert_eq!(
                spec_of(&x, &mut |id| image(id)).as_ref(),
                Some(&spec),
                "{layout:?} reads back with its pictures"
            );
        }
    }

    /// A picture layout's tree at as many items as the model holds keeps its model ids below the drawing's.
    #[test]
    fn a_picture_layout_s_tree_fits_below_the_drawing_s_ids() {
        for layout in SmartArtLayout::ALL
            .into_iter()
            .filter(|l| l.holds_pictures())
        {
            let spec = SmartArtSpec {
                layout,
                items: (0..MAX_ITEMS)
                    .map(|i| SmartArtItem::new(format!("Item {i}"), 0))
                    .collect(),
                ..Default::default()
            };
            let data = data_xml(&spec.sanitized(), "rId9", &|_| None);
            let highest = data
                .match_indices(r#"modelId="{5743A57A-0000-4000-8000-"#)
                .filter_map(|(at, m)| {
                    usize::from_str_radix(data.get(at + m.len()..at + m.len() + 12)?, 16).ok()
                })
                .max()
                .expect("model ids");
            assert!(
                highest < SHAPE_IDS,
                "{layout:?}: {highest:#x} below {SHAPE_IDS:#x}"
            );
        }
    }

    /// The style sets the outline Super draws as Word's theme line styles give it: line style 2 is 1 pt (12700 EMU), line
    /// style 3 is 1.5 pt (19050 EMU), and the Effect styles reference no line.
    #[test]
    fn a_style_sets_the_outline_word_s_style_draws() {
        let shapes_of = |style: SmartArtStyle| {
            let spec = SmartArtSpec {
                style,
                ..SmartArtSpec::sample(SmartArtLayout::Process)
            };
            let drawing = parse(&drawing_xml(&spec, 400.0, 250.0, &|_| None));
            let tree = drawing.child("dsp:spTree").expect("a shape tree");
            let mut items = Vec::new();
            let mut joins = Vec::new();
            for sp in tree.children("dsp:sp") {
                let ln = sp
                    .child("dsp:spPr")
                    .and_then(|p| p.child("a:ln"))
                    .expect("an outline");
                let line = (
                    ln.attr("w").map(str::to_owned),
                    ln.child("a:noFill").is_some(),
                );
                if sp.child("dsp:txBody").is_some() {
                    items.push(line);
                } else {
                    joins.push(line);
                }
            }
            (items, joins)
        };
        let (_, plain_joins) = shapes_of(SmartArtStyle::SimpleFill);
        for (style, want) in [
            (SmartArtStyle::SimpleFill, (Some("12700".to_owned()), false)),
            (
                SmartArtStyle::WhiteOutline,
                (Some("19050".to_owned()), false),
            ),
            (SmartArtStyle::SubtleEffect, (None, true)),
            (SmartArtStyle::ModerateEffect, (None, true)),
            (SmartArtStyle::IntenseEffect, (None, true)),
        ] {
            let (items, joins) = shapes_of(style);
            assert_eq!(items.len(), 4, "{style:?}: the four steps");
            assert!(
                items.iter().all(|line| *line == want),
                "{style:?}: every step's outline is {want:?}: {items:?}"
            );
            assert_eq!(joins, plain_joins, "{style:?}: the arrows are the same");
        }
        // An item's own outline colour draws under every style: on the style's outline, or on the layout's 1 pt outline
        // where the style draws none.
        let red = Rgb(255, 0, 0);
        for (style, want) in [
            (SmartArtStyle::SimpleFill, 1.0),
            (SmartArtStyle::WhiteOutline, 1.5),
            (SmartArtStyle::SubtleEffect, 1.0),
            (SmartArtStyle::ModerateEffect, 1.0),
            (SmartArtStyle::IntenseEffect, 1.0),
        ] {
            let mut spec = SmartArtSpec {
                style,
                ..SmartArtSpec::sample(SmartArtLayout::Process)
            };
            spec.items[1].look = Some(
                ItemLook {
                    line: Some(red),
                    ..ItemLook::default()
                }
                .text(),
            );
            let red_lines: Vec<f32> =
                smart_art_items(&spec, &THEME_COLORS, &BTreeMap::new(), 400.0, 250.0)
                    .into_iter()
                    .filter_map(|it| match it {
                        GraphicItem::Shape {
                            stroke,
                            stroke_width,
                            ..
                        }
                        | GraphicItem::Path {
                            stroke,
                            stroke_width,
                            ..
                        } => (stroke == Some(red)).then_some(stroke_width),
                        _ => None,
                    })
                    .collect();
            assert_eq!(
                red_lines,
                [want],
                "{style:?}: the second step's own red outline draws once"
            );
        }
    }

    /// The boxes of `spec` in Word's default 432 by 252 pt frame, by item.
    fn org_boxes(spec: &SmartArtSpec) -> Vec<[f32; 4]> {
        let mut boxes = smart_art_boxes(spec, 432.0, 252.0);
        boxes.sort_by_key(|(i, _)| *i);
        assert_eq!(boxes.len(), spec.items.len(), "every item drawn once");
        boxes.into_iter().map(|(_, b)| b).collect()
    }

    fn right(b: [f32; 4]) -> f32 {
        b[0] + b[2]
    }

    fn bottom(b: [f32; 4]) -> f32 {
        b[1] + b[3]
    }

    fn centre(b: [f32; 4]) -> f32 {
        b[0] + b[2] / 2.0
    }

    /// Two lengths the same within a hundredth of a point.
    fn same_at(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// Super's organisation chart keeps the relations of Word's drawings in a 432 by 252 pt frame.
    #[test]
    fn an_org_chart_draws_where_word_does() {
        let sample = SmartArtSpec::sample(SmartArtLayout::OrgChart);
        let b = org_boxes(&sample);
        for x in &b {
            assert!(
                (x[2] - b[0][2]).abs() < 0.01 && (x[3] - b[0][3]).abs() < 0.01,
                "every box the same size: {b:?}"
            );
            assert!(
                (x[2] - 2.0 * x[3]).abs() < 0.01,
                "twice as wide as tall: {x:?}"
            );
            assert!(
                x[0] >= -0.01 && x[1] >= -0.01 && right(*x) <= 432.01 && bottom(*x) <= 252.01,
                "inside the frame: {x:?}"
            );
        }
        assert!(
            (centre(b[0]) - 216.0).abs() < 0.5,
            "the top is centred: {b:?}"
        );
        let line = centre(b[0]);
        assert!(
            b[1][1] > bottom(b[0]) && bottom(b[1]) < b[2][1],
            "the assistant is between the top and the children: {b:?}"
        );
        assert!(
            right(b[1]) < line,
            "the assistant is left of the line: {b:?}"
        );
        assert!(
            same_at(b[2][1], b[3][1]) && same_at(b[3][1], b[4][1]),
            "the children share a row: {b:?}"
        );
        assert!(
            right(b[2]) < b[3][0] && right(b[3]) < b[4][0],
            "the children go left to right in outline order: {b:?}"
        );
        assert!(
            (centre(b[3]) - 216.0).abs() < 0.5,
            "the middle child is under the top: {b:?}"
        );
        for i in 0..b.len() {
            for j in i + 1..b.len() {
                let (p, q) = (b[i], b[j]);
                let apart =
                    right(p) <= q[0] || right(q) <= p[0] || bottom(p) <= q[1] || bottom(q) <= p[1];
                assert!(apart, "boxes {i} and {j} do not overlap: {b:?}");
            }
        }

        let mut two = SmartArtSpec::sample(SmartArtLayout::OrgChart);
        two.items.insert(
            2,
            SmartArtItem {
                assistant: true,
                ..SmartArtItem::new("Second", 1)
            },
        );
        let b = org_boxes(&two);
        let line = centre(b[0]);
        assert!(
            same_at(b[1][1], b[2][1]),
            "the assistants share a row: {b:?}"
        );
        assert!(
            right(b[1]) < line && b[2][0] > line,
            "one either side of the line: {b:?}"
        );

        let mut both = SmartArtSpec::sample(SmartArtLayout::OrgChart);
        both.items[0].hang = Some(SmartArtHang::Both);
        let b = org_boxes(&both);
        let line = centre(b[0]);
        assert!(
            same_at(b[2][1], b[3][1]),
            "children 2 and 3 share a row: {b:?}"
        );
        assert!(
            right(b[2]) < line && b[3][0] > line,
            "2 left and 3 right of the line: {b:?}"
        );
        assert!(
            right(b[4]) < line && b[4][1] > b[2][1],
            "4 left on a lower row: {b:?}"
        );
        assert!(
            bottom(b[1]) < b[2][1],
            "the assistant is above the children: {b:?}"
        );

        let mut left = SmartArtSpec::sample(SmartArtLayout::OrgChart);
        left.items[0].hang = Some(SmartArtHang::Left);
        let b = org_boxes(&left);
        let line = centre(b[0]);
        assert!(
            [2, 3, 4].iter().all(|&i| right(b[i]) < line),
            "left of the line: {b:?}"
        );
        assert!(
            same_at(b[2][0], b[3][0]) && same_at(b[3][0], b[4][0]),
            "one x: {b:?}"
        );
        let (s1, s2) = (b[3][1] - b[2][1], b[4][1] - b[3][1]);
        assert!(
            s1 > 0.0 && (s1 - s2).abs() < 0.5,
            "down in outline order at equal steps: {b:?}"
        );

        let mut right_hang = SmartArtSpec::sample(SmartArtLayout::OrgChart);
        right_hang.items[0].hang = Some(SmartArtHang::Right);
        let b = org_boxes(&right_hang);
        let line = centre(b[0]);
        assert!(
            [2, 3, 4].iter().all(|&i| b[i][0] > line),
            "right of the line: {b:?}"
        );
        assert!(
            same_at(b[2][0], b[3][0]) && same_at(b[3][0], b[4][0]),
            "one x: {b:?}"
        );
        let (s1, s2) = (b[3][1] - b[2][1], b[4][1] - b[3][1]);
        assert!(
            s1 > 0.0 && (s1 - s2).abs() < 0.5,
            "down in outline order at equal steps: {b:?}"
        );
    }

    #[test]
    fn a_box_that_names_cloud_reads_back_and_draws_the_cloud() {
        let mut spec = SmartArtSpec::sample(SmartArtLayout::Process);
        spec.items[1].look = Some(
            ItemLook {
                shape: Some("cloud".into()),
                ..ItemLook::default()
            }
            .text(),
        );
        let spec = spec.sanitized();
        let back =
            spec_of(&parse(&data_xml(&spec, "rId3", &|_| None)), &mut |_| None).expect("ours");
        assert_eq!(
            back.items[1]
                .look
                .as_deref()
                .and_then(|t| ItemLook::parse(t).shape),
            Some("cloud".to_string())
        );
        let (_, [bx, by, bw, bh]) = smart_art_boxes(&spec, 400.0, 250.0)
            .into_iter()
            .find(|(i, _)| *i == 1)
            .unwrap();
        let inside = |(x, y): (f32, f32)| {
            x >= bx - 0.5 && x <= bx + bw + 0.5 && y >= by - 0.5 && y <= by + bh + 0.5
        };
        let paths: Vec<(Option<Rgb>, Option<Rgb>, Vec<(f32, f32)>)> =
            smart_art_items(&spec, &THEME_COLORS, &BTreeMap::new(), 400.0, 250.0)
                .into_iter()
                .filter_map(|it| match it {
                    GraphicItem::Path {
                        segs, fill, stroke, ..
                    } => Some((fill, stroke, ends(&segs))),
                    _ => None,
                })
                .filter(|(.., pts)| pts.first().is_some_and(|p| inside(*p)))
                .collect();
        // The cloud's definition: a filled outline from (3900, 14370) of 43200, then its unfilled inner arcs.
        assert_eq!(paths.len(), 2, "{paths:?}");
        assert!(
            paths.iter().all(|(.., pts)| pts.iter().all(|p| inside(*p))),
            "{paths:?}"
        );
        let (x, y) = paths[0].2[0];
        assert!(
            (x - (bx + bw * 3900.0 / 43200.0)).abs() < 0.01
                && (y - (by + bh * 14370.0 / 43200.0)).abs() < 0.01,
            "{paths:?}"
        );
        assert!(
            paths[0].0.is_some() && paths[1].0.is_none() && paths[1].1.is_some(),
            "{paths:?}"
        );
    }

    #[test]
    fn an_items_look_and_a_mirror_read_back() {
        let mut spec = SmartArtSpec::sample(SmartArtLayout::Process);
        spec.items[0].look = Some(
            ItemLook {
                fill: Some(Rgb(192, 0, 0)),
                no_line: true,
                line_width: Some(150),
                text_color: Some(Rgb::WHITE),
                shape: Some("hexagon".into()),
                scale: Some(120),
                ..ItemLook::default()
            }
            .text(),
        );
        spec.rtl = true;
        let spec = spec.sanitized();
        assert_eq!(
            spec_of(&parse(&data_xml(&spec, "rId3", &|_| None)), &mut |_| None).as_ref(),
            Some(&spec)
        );
        let boxes = smart_art_boxes(&spec, 400.0, 250.0);
        assert_eq!(boxes.len(), 4, "each item once");
        assert!(
            boxes
                .iter()
                .all(|(i, b)| spec.items.get(*i).is_some() && b.iter().all(|v| v.is_finite()))
        );
    }

    #[test]
    fn a_diagram_with_more_than_the_model_stays_read_only() {
        let spec = SmartArtSpec::sample(SmartArtLayout::Process);
        let x = data_xml(&spec, "rId4", &|_| None);
        assert_eq!(
            spec_of(
                &parse(&x.replace("<dgm:bg/>", "<dgm:bg><a:noFill/></dgm:bg>")),
                &mut |_| None
            ),
            None
        );
        assert_eq!(
            spec_of(
                &parse(&x.replace("layout/process1", "layout/process9")),
                &mut |_| None
            ),
            None
        );
        // A run split in two (as another program might save it) isn't ours either.
        let split = x.replace(
            "<a:r><a:rPr lang=\"en-US\"/><a:t>Plan</a:t></a:r>",
            "<a:r><a:rPr lang=\"en-US\"/><a:t>Pl</a:t></a:r><a:r><a:rPr lang=\"en-US\"/><a:t>an</a:t></a:r>",
        );
        assert_ne!(split, x);
        assert_eq!(spec_of(&parse(&split), &mut |_| None), None);
    }

    #[test]
    fn parts_come_in_schema_order() {
        let spec = SmartArtSpec::sample(SmartArtLayout::Hierarchy);
        let data = parse(&data_xml(&spec, "rId1", &|_| None));
        assert_eq!(
            names(&data),
            [
                "dgm:ptLst",
                "dgm:cxnLst",
                "dgm:bg",
                "dgm:whole",
                "dgm:extLst"
            ]
        );
        let pt = data.child("dgm:ptLst").unwrap().els().nth(1).unwrap();
        assert_eq!(names(pt), ["dgm:prSet", "dgm:spPr", "dgm:t"]);
        // Each item's connection names its parent: Design (item 1) under Lead (item 0).
        let cx = data.child("dgm:cxnLst").unwrap().els().nth(1).unwrap();
        assert_eq!(cx.attr("srcId"), Some(model_id(1).as_str()));
        let drawing = parse(&drawing_xml(&spec, 300.0, 200.0, &|_| None));
        let tree = drawing.child("dsp:spTree").unwrap();
        assert_eq!(names(tree).first(), Some(&"dsp:nvGrpSpPr"));
        let sp = tree.children("dsp:sp").last().unwrap();
        assert_eq!(
            names(sp),
            [
                "dsp:nvSpPr",
                "dsp:spPr",
                "dsp:style",
                "dsp:txBody",
                "dsp:txXfrm"
            ]
        );
        assert_eq!(
            names(sp.child("dsp:spPr").unwrap()),
            ["a:xfrm", "a:prstGeom", "a:solidFill", "a:ln"]
        );
    }

    #[test]
    fn hostile_sizes_and_many_items_stay_finite() {
        let spec = SmartArtSpec {
            items: (0..MAX_ITEMS)
                .map(|i| SmartArtItem::new("word ".repeat(50), (i % 9) as u8))
                .collect(),
            ..Default::default()
        }
        .sanitized();
        for layout in SmartArtLayout::ALL {
            let spec = SmartArtSpec {
                layout,
                ..spec.clone()
            };
            for (w, h) in [(f32::NAN, 10.0), (0.0, 0.0), (1.0e30, 5.0), (300.0, 200.0)] {
                for it in smart_art_items(&spec, &THEME_COLORS, &BTreeMap::new(), w, h) {
                    if let GraphicItem::Shape { rect, .. } | GraphicItem::Text { rect, .. } = it {
                        assert!(rect.iter().all(|v| v.is_finite()), "{layout:?} {w} {h}");
                    }
                }
            }
        }
    }
}
