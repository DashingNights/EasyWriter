//! Charts (ECMA-376 Part 1 §21.2): the cached data of a `c:chartSpace` drawn as items in points.
//!
//! Bar and column (clustered, stacked or 100% stacked), line, area, pie, doughnut and scatter
//! charts are drawn with their values as data labels where `c:dLbls` shows them (`c:showVal`).
//! Radar charts (standard, with markers or filled) draw as spokes, concentric grid polygons and
//! one polygon per series. A chart of several types draws them all in one plot, on up to two value axes. One that holds a
//! type not drawn here (stock, bubble…), or types that cannot share a plot, draws a placeholder: its frame, its title and what
//! it is. Text widths are estimated ([`CHAR_W`] em a character), so label places are approximate.

use std::f64::consts::{FRAC_PI_2, TAU};

use ew_doc::graphic::{GraphicItem, PathSeg, TextAlign};
#[cfg(test)]
use ew_doc::numfmt::{category_text, excel_stamp};
use ew_doc::para::ShapeKind;
use ew_doc::props::Rgb;

use super::drawing_color::{fill_colour, slot};
use crate::units::{int, measure};
use crate::xml::El;

mod canvas;
mod convert;
mod model;
mod parse;
mod plot;
mod polar;

#[cfg(test)]
use canvas::SWATCH;
pub(super) use canvas::text_w;
use canvas::{Rect, clip_text, legend, text};
pub use convert::{Stays, WordChart, chart_ex_stays, chart_of_part, word_chart};
use model::{Axis, Kind, Layout, Plot, Pos, Series};
use parse::{Room, text_size, title_of};
#[cfg(test)]
use parse::{axis, labels, numbers};
#[cfg(test)]
use plot::{Scale, narrow, nice_scale};
use plot::{backdrop, cartesian};
use polar::{pie, radar};

/// Most series read from one chart.
const MAX_SERIES: usize = 256;
/// Most points read from one series.
const MAX_POINTS: usize = 10_000;
/// Most points read from one chart, all series together.
const MAX_CELLS: usize = 100_000;
/// Longest series name or category label kept.
const MAX_LABEL: usize = 200;
/// Most categories (spokes) of a radar chart.
const MAX_SPOKES: usize = 100;
/// Most series of a radar chart.
const MAX_RADAR_SERIES: usize = 50;
/// Most axis ticks drawn.
const MAX_TICKS: usize = 20;
/// Default text size, points.
const FONT: f32 = 9.0;
/// Average character width estimate, em (charts and diagrams measure text before shaping).
pub(super) const CHAR_W: f32 = 0.55;
/// Widest share of the chart a legend entry's text takes.
const LEGEND_SHARE: f32 = 0.4;
/// Most rows of a legend above or below the plot.
const MAX_LEGEND_ROWS: usize = 3;
const TITLE_SIZE: f32 = 14.0;
/// Space between the frame and the content, points.
const PAD: f32 = 6.0;
/// Line height as a multiple of the font size.
const LINE: f32 = 1.3;
/// Gap between a label and its axis, points.
const GAP: f32 = 4.0;
/// Default width of a line series, points (Word's 2.25 pt).
const LINE_W: f32 = 2.25;
const TEXT: Rgb = Rgb(0x59, 0x59, 0x59);
const GRID: Rgb = Rgb(0xd9, 0xd9, 0xd9);
const AXIS: Rgb = Rgb(0xbf, 0xbf, 0xbf);

/// Items for a chart part, sized `w` x `h` points: a placeholder when it can't be drawn whole, empty when there's nothing to
/// draw.
pub fn chart_items(space: &El, theme: &[Rgb], w: f32, h: f32) -> Vec<GraphicItem> {
    let mut out = Vec::new();
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return out;
    }
    let chart = match Chart::parse(space, theme) {
        Ok(chart) => chart,
        Err(Undrawn::Empty) => return out,
        Err(Undrawn::Unsupported(name)) => {
            placeholder(&mut out, space, theme, name, w, h);
            return out;
        }
    };
    backdrop(&mut out, space, theme, w, h);
    let mut area = Rect {
        x: PAD,
        y: PAD,
        w: (w - 2.0 * PAD).max(1.0),
        h: (h - 2.0 * PAD).max(1.0),
    };
    if let Some(t) = &chart.title {
        let a = title_block(&mut out, t, area);
        if !chart.title_overlay {
            area = a;
        }
    }
    if let Some(pos) = chart.legend {
        let vertical = matches!(pos, Pos::Left | Pos::Right);
        let mut entries = Vec::new();
        for p in &chart.plots {
            let mut own = chart.legend_entries(p);
            // Word lists bar series in the order they are drawn: reversed for clustered horizontal bars
            // and for stacked columns with a vertical legend.
            let reverse = p.kind == Kind::Bar
                && if chart.layout == Layout::Sideways {
                    !p.stacked()
                } else {
                    p.stacked() && vertical
                };
            if reverse {
                own.reverse();
            }
            entries.append(&mut own);
        }
        let a = legend(&mut out, &entries, pos, area, chart.text_size);
        if !chart.legend_overlay {
            area = a;
        }
    }
    match (chart.layout, chart.plots.as_slice()) {
        (Layout::Round, [p]) if p.kind == Kind::Radar => radar(&mut out, &chart, p, area),
        (Layout::Round, [p]) => pie(&mut out, &chart, p, area),
        _ => cartesian(&mut out, &chart, area),
    }
    // The chart's own text colour; value labels inside a bar stay white on its fill.
    if let Some(color) = chart.text_color {
        for item in &mut out {
            if let GraphicItem::Text { color: c, .. } = item {
                if *c == TEXT {
                    *c = color;
                }
            }
        }
    }
    out
}

/// The title at the top of `area`; returns the room left under it.
fn title_block(out: &mut Vec<GraphicItem>, t: &str, area: Rect) -> Rect {
    let lh = TITLE_SIZE * LINE;
    text(
        out,
        Rect {
            x: area.x,
            y: area.y,
            w: area.w,
            h: lh,
        },
        t,
        TITLE_SIZE,
        TextAlign::Center,
        true,
    );
    Rect {
        y: area.y + lh + PAD,
        h: (area.h - lh - PAD).max(1.0),
        ..area
    }
}

/// A chart that can't be drawn whole: its frame with a light border, its title and a line saying that a `name` isn't supported,
/// so it's neither blank space nor a part that passes for the whole.
fn placeholder(out: &mut Vec<GraphicItem>, space: &El, theme: &[Rgb], name: &str, w: f32, h: f32) {
    backdrop(out, space, theme, w, h);
    out.push(GraphicItem::Shape {
        rect: [0.0, 0.0, w, h],
        kind: ShapeKind::Rectangle,
        fill: None,
        stroke: Some(AXIS),
        stroke_width: 0.75,
    });
    let mut area = Rect {
        x: PAD,
        y: PAD,
        w: (w - 2.0 * PAD).max(1.0),
        h: (h - 2.0 * PAD).max(1.0),
    };
    let title = space.child("c:chart").and_then(|chart| {
        let mut room = Room::default();
        let series: Vec<Series> = chart
            .child("c:plotArea")
            .into_iter()
            .flat_map(parse::types)
            .flat_map(|ty| room.read(ty, false, theme, MAX_LABEL))
            .collect();
        title_of(chart, &series, MAX_LABEL)
    });
    if let Some(t) = title {
        area = title_block(out, &t, area);
    }
    let size = text_size(space);
    let lh = size * LINE;
    let msg = format!("{name} (not supported yet)");
    let line = Rect {
        x: area.x,
        y: area.y + ((area.h - lh) / 2.0).max(0.0),
        w: area.w,
        h: lh,
    };
    text(
        out,
        line,
        &clip_text(&msg, area.w, size),
        size,
        TextAlign::Center,
        false,
    );
}

/// What a placeholder calls a chart type element that isn't drawn.
fn unsupported_name(name: &str) -> &'static str {
    match name {
        "c:stockChart" => "Stock chart",
        "c:bubbleChart" => "Bubble chart",
        "c:surfaceChart" | "c:surface3DChart" => "Surface chart",
        "c:ofPieChart" => "Pie of pie chart",
        "c:bar3DChart" => "3-D bar chart",
        "c:line3DChart" => "3-D line chart",
        "c:area3DChart" => "3-D area chart",
        "c:pie3DChart" => "3-D pie chart",
        _ => "Chart",
    }
}

#[derive(Debug)]
enum Undrawn {
    Empty,
    /// It can't be drawn whole: what its placeholder calls it.
    Unsupported(&'static str),
}

/// A chart whose types all lay out as `layout`: one plot when that is [`Layout::Round`], else one or more.
struct Chart {
    layout: Layout,
    /// One a chart type that has a series, in file order.
    plots: Vec<Plot>,
    /// Number of categories (scatter: points per series at most).
    n: usize,
    cats: Vec<String>,
    accents: Vec<Rgb>,
    title: Option<String>,
    /// The title sits over the plot (`c:title`'s `c:overlay`).
    title_overlay: bool,
    legend: Option<Pos>,
    /// The legend sits over the plot (`c:legend`'s `c:overlay`).
    legend_overlay: bool,
    /// The plot area's fill.
    plot_fill: Option<Rgb>,
    /// The colour of the chart's text.
    text_color: Option<Rgb>,
    /// Category axis (scatter: the x axis).
    cat: Axis,
    /// The value axis of the first type.
    val: Axis,
    /// The second value axis, drawn at the opposite side. A deleted one only gives its limits.
    far: Option<Axis>,
    text_size: f32,
    /// Serial days count from 1904 (`c:date1904`), not 1900.
    date1904: bool,
    /// Outline of the plot area, when the file draws one.
    plot_border: Option<Rgb>,
}

#[cfg(test)]
mod tests;
