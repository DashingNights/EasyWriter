//! Marks to ew-scene items: the display list the compositor, `render_list` and `ew_pdf::export_lists` take.

use ew_doc::props::{Rgb, TextDirection};
use ew_scene::{Cap, DisplayList, Draw, FillRule, Join, Layer, Paint, Pen, VectorPath};
use kurbo::Size;

use crate::layout::{Anchor, Ink, Layout, Mark, TextMark, Turn, layout, layout_with};
use crate::text::{Inter, Numbers, shaped};
use crate::theme::ChartTheme;
use ew_doc::chart::Chart;

/// `chart` drawn in `size` points in `theme`: one display list the chart's size, with no paper (the card draws itself and its
/// rounded corners show what is under them).
pub fn draw(chart: &Chart, size: Size, theme: &ChartTheme) -> DisplayList {
    paint(&layout(chart, size, &Inter), theme)
}

/// `draw`, with the axes' labels written in their number formats by `numbers`.
pub fn draw_with(
    chart: &Chart,
    size: Size,
    theme: &ChartTheme,
    numbers: &dyn Numbers,
) -> DisplayList {
    paint(&layout_with(chart, size, &Inter, numbers), theme)
}

/// A card naming a chart Super does not draw, in `size` points in `theme` (`layout::card`).
pub fn draw_card(name: &str, note: &str, size: Size, theme: &ChartTheme) -> DisplayList {
    paint(&crate::layout::card(name, note, size, &Inter), theme)
}

/// A laid-out chart's display list in `theme`.
pub fn paint(layout: &Layout, theme: &ChartTheme) -> DisplayList {
    let items: Vec<Draw> = layout
        .marks
        .iter()
        .flat_map(|m| match m {
            Mark::Shape { path, fill, edge } => vec![Draw::Vector(Box::new(VectorPath {
                path: path.clone(),
                rule: FillRule::NonZero,
                fill: fill.map(|f| {
                    let (rgb, a) = ink(f.ink, layout, theme);
                    Paint::Solid(rgb, a * f.alpha)
                }),
                pen: edge.map(|e| {
                    let (rgb, a) = ink(e.ink, layout, theme);
                    Pen {
                        paint: Paint::Solid(rgb, a),
                        join: Join::Round,
                        cap: Cap::Round,
                        ..Pen::solid(rgb, e.width as f32)
                    }
                }),
            }))],
            Mark::Text(t) => text(t, layout, theme),
        })
        .collect();
    DisplayList::new(
        layout.size.width as f32,
        layout.size.height as f32,
        None,
        vec![Layer::of(items)],
    )
}

/// The colour and opacity of `ink`.
fn ink(ink: Ink, layout: &Layout, theme: &ChartTheme) -> (Rgb, f32) {
    match ink {
        Ink::Color(n) => (theme.color(layout.palette, n, layout.colors), 1.0),
        Ink::Card => (theme.card, 1.0),
        Ink::Border => (theme.border.rgb, theme.border.alpha),
        Ink::Grid => (theme.grid.rgb, theme.grid.alpha),
        Ink::Text => (theme.text, 1.0),
        Ink::Muted => (theme.muted, 1.0),
    }
}

/// A text mark shaped in Inter: across from its anchor, or turned up in a frame at its anchor, with an item for each face it takes.
fn text(t: &TextMark, layout: &Layout, theme: &ChartTheme) -> Vec<Draw> {
    let line = shaped(&t.text, t.font);
    let shift = match t.anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => -line.width / 2.0,
        Anchor::End => -line.width,
    };
    let (color, alpha) = ink(t.ink, layout, theme);
    let (x, y) = match t.turn {
        Turn::Across => (t.x + shift, t.baseline),
        Turn::Up => (shift, 0.0),
    };
    let runs = line.pieces.iter().map(|piece| Draw::Glyphs {
        face: piece.face,
        size: t.font.size as f32,
        glyphs: line.glyphs[piece.glyphs(&line.pens)]
            .iter()
            .map(|&(gid, gx, gy)| (gid, x as f32 + gx, y as f32 + gy))
            .collect(),
        color,
        alpha,
        synth_bold: piece.synth_bold,
        synth_italic: piece.synth_italic,
        text: t.text[piece.bytes.clone()].to_owned(),
        link: None,
        ranges: Vec::new(),
        text_bg: None,
        x_scale: 1.0,
    });
    match t.turn {
        Turn::Across => runs.collect(),
        Turn::Up => vec![Draw::Turned {
            x: t.x as f32,
            y: t.baseline as f32,
            turn: TextDirection::Up,
            items: runs.collect(),
        }],
    }
}
