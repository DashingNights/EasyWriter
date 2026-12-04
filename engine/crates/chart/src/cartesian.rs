//! Charts with a category axis and a value axis: columns, bars, lines, areas and scatters.

use kurbo::{BezPath, Circle, CubicBez, Point, Rect, RoundedRect, RoundedRectRadii, Shape};

use crate::layout::{Anchor, CARD_EDGE, Ink, Mark, SMALL, TextMark, Turn, centred};
use crate::scale::{Ticks, intervals_for, nice_ticks, reaches_zero};
use crate::stack::{Span, stack};
use crate::text::{ASCENT, DESCENT, Measure, Numbers, fit, tick_label, value_label};
use ew_doc::chart::{
    self as model, Blanks, Chart, Grid, Grouping, Kind, Labels, Markers, Series,
};

/// Between the axes' text and the plot (`tickMargin={10}`).
pub const TICK_MARGIN: f64 = 7.5;
/// The share of a category's band left empty on each side (`barCategoryGap` 10%) and the gap between a cluster's bars
/// (`barGap` 4 px).
pub const BAND_GAP_SHARE: f64 = 0.1;
pub const BAR_GAP: f64 = 3.0;
/// A bar's corner (`radius={4}`).
pub const BAR_RADIUS: f64 = 3.0;
/// A line's width (`strokeWidth={2}`), a marker's radius (`r` 3 px) and a scatter dot's (4 px).
pub const LINE_WIDTH: f64 = 1.5;
pub const MARKER_RADIUS: f64 = 2.25;
pub const DOT_RADIUS: f64 = 3.0;
/// An area's fill (`fillOpacity={0.4}`).
pub const AREA_ALPHA: f32 = 0.4;
/// The room beside the first and last point of a line or area (`margin={{ left: 12, right: 12 }}`).
pub const EDGE_MARGIN: f64 = 9.0;
/// Between a data label and its bar's end or point.
pub const LABEL_GAP: f64 = 4.5;
/// A minor gridline's width, half a major one's, and the minor steps in a major step (Excel's minor unit, a fifth of the major).
pub const MINOR_GRID: f64 = CARD_EDGE / 2.0;
const MINOR_PER_MAJOR: usize = 5;
/// The least room between two category labels.
const CATEGORY_GAP: f64 = 4.5;
/// The most of the room's width a bar chart's category names take.
const CATEGORY_SHARE: f64 = 0.3;

/// Where the value axis runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Orient {
    /// Values up (columns, lines, areas, scatters).
    Up,
    /// Values to the right (bars).
    Right,
}

/// The value axis's place: the plot and its ticks, mapping a value to a coordinate along the axis.
struct Axis {
    plot: Rect,
    ticks: Ticks,
    orient: Orient,
    /// The left edge of the room the axes' text may use.
    left: f64,
}

impl Axis {
    fn at(&self, v: f64) -> f64 {
        let t = self.ticks.at(v);
        match self.orient {
            Orient::Up => self.plot.y1 - t * self.plot.height(),
            Orient::Right => self.plot.x0 + t * self.plot.width(),
        }
    }
}

fn values(chart: &Chart) -> Vec<&[Option<f64>]> {
    chart.series.iter().map(|s| s.values.as_slice()).collect()
}

/// The spans of a column, bar or area chart; an area's blanks count as 0.
fn spans(chart: &Chart, grouping: Grouping) -> Vec<Vec<Option<Span>>> {
    if matches!(chart.kind, Kind::Area(_)) {
        let n = chart.points();
        let filled: Vec<Vec<Option<f64>>> = chart
            .series
            .iter()
            .map(|s| {
                (0..n)
                    .map(|j| Some(s.values.get(j).copied().flatten().unwrap_or(0.0)))
                    .collect()
            })
            .collect();
        let refs: Vec<&[Option<f64>]> = filled.iter().map(Vec::as_slice).collect();
        stack(&refs, grouping)
    } else {
        stack(&values(chart), grouping)
    }
}

/// The lowest and highest of `items`, or (0, 0) when there are none.
fn extent(items: impl Iterator<Item = f64>) -> (f64, f64) {
    items
        .filter(|v| v.is_finite())
        .fold(None, |acc: Option<(f64, f64)>, v| {
            Some(acc.map_or((v, v), |(lo, hi)| (lo.min(v), hi.max(v))))
        })
        .unwrap_or((0.0, 0.0))
}

/// The value range the data need along the value axis.
fn value_range(chart: &Chart) -> (f64, f64) {
    match chart.kind {
        Kind::Column(g) | Kind::Bar(g) | Kind::Area(g) => {
            let (lo, hi) = extent(
                spans(chart, g)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .flat_map(|s| [s.from, s.to]),
            );
            reaches_zero(lo, hi, true)
        }
        _ => {
            let (lo, hi) = extent(values(chart).into_iter().flatten().filter_map(|v| *v));
            reaches_zero(lo, hi, false)
        }
    }
}

/// A scatter series' x values: its own, or 1, 2, 3 and so on.
fn xs(s: &Series) -> Vec<Option<f64>> {
    match &s.x_values {
        Some(x) => x.clone(),
        None => (1..=s.values.len()).map(|i| Some(i as f64)).collect(),
    }
}

fn percent(chart: &Chart) -> bool {
    matches!(
        chart.kind,
        Kind::Column(Grouping::Percent)
            | Kind::Bar(Grouping::Percent)
            | Kind::Area(Grouping::Percent)
    )
}

/// A tick's label on `axis`: in the axis's number format when it has one that `numbers` writes, else as the chart writes numbers.
/// A percent chart's axis linked to its source shows percentages, as Excel links it to "0%" (excel-charts.xlsx).
fn tick_text(
    v: f64,
    step: f64,
    percent: bool,
    axis: &model::Axis,
    numbers: &dyn Numbers,
) -> String {
    let code = if percent && axis.format.is_none() {
        None
    } else {
        axis.label_format()
    };
    code.and_then(|code| numbers.format(v, code, step))
        .unwrap_or_else(|| tick_label(v, step, percent))
}

/// Lay out a chart with axes in `room`: the axis titles, the gridlines, the axes' text, the marks and their labels. An axis that
/// does not show gives its labels' room to the plot. Returns the plot and the value axis's ticks.
pub(crate) fn place(
    chart: &Chart,
    mut room: Rect,
    measure: &impl Measure,
    numbers: &dyn Numbers,
    marks: &mut Vec<Mark>,
) -> (Rect, Ticks) {
    let orient = if chart.kind.values_across() {
        Orient::Right
    } else {
        Orient::Up
    };
    // The titles: the one of the axis along the bottom under it, the other's turned up on the left.
    let (bottom_title, left_title) = match orient {
        Orient::Up => (&chart.axes.category.title, &chart.axes.value.title),
        Orient::Right => (&chart.axes.value.title, &chart.axes.category.title),
    };
    axis_titles(
        bottom_title.as_deref(),
        left_title.as_deref(),
        &mut room,
        measure,
        marks,
    );
    let (category_shown, value_shown) = (chart.axes.category.shown, chart.axes.value.shown);
    let bottom_shown = match orient {
        Orient::Up => category_shown,
        Orient::Right => value_shown,
    };
    let label_room = if bottom_shown {
        SMALL.line() + TICK_MARGIN
    } else {
        0.0
    };
    let (lo, hi) = value_range(chart);
    let in_percent = percent(chart);
    let along = match orient {
        Orient::Up => room.height() - label_room,
        Orient::Right => room.width(),
    };
    let ticks = nice_ticks(lo, hi, intervals_for(along));
    let labels: Vec<(f64, String)> = if value_shown {
        ticks
            .values()
            .into_iter()
            .map(|v| {
                let text = tick_text(v, ticks.step, in_percent, &chart.axes.value, numbers);
                (v, text)
            })
            .collect()
    } else {
        Vec::new()
    };
    let axis = match orient {
        Orient::Up => {
            let widest = labels
                .iter()
                .map(|(_, t)| measure.width(t, SMALL))
                .fold(0.0, f64::max);
            let (gap, top) = if value_shown {
                (TICK_MARGIN, SMALL.line() / 2.0)
            } else {
                (0.0, 0.0)
            };
            let mut plot = Rect::new(
                room.x0 + widest + gap,
                room.y0 + top,
                room.x1,
                room.y1 - label_room,
            );
            if chart.kind == Kind::Scatter && category_shown {
                plot.x1 -= scatter_overhang(chart, plot.width(), measure, numbers);
            }
            Axis {
                plot,
                ticks,
                orient,
                left: room.x0,
            }
        }
        Orient::Right => {
            let n = chart.points();
            let most = room.width() * CATEGORY_SHARE;
            let names = if category_shown {
                (0..n)
                    .filter_map(|j| fit(category(chart, j), most, SMALL, measure))
                    .map(|t| measure.width(&t, SMALL))
                    .fold(0.0, f64::max)
                    + TICK_MARGIN
            } else {
                0.0
            };
            let last = labels
                .last()
                .map_or(0.0, |(_, t)| measure.width(t, SMALL) / 2.0);
            let plot = Rect::new(
                room.x0 + names,
                room.y0,
                room.x1 - last,
                room.y1 - label_room,
            );
            Axis {
                plot,
                ticks,
                orient,
                left: room.x0,
            }
        }
    };
    let plot = Rect::new(
        axis.plot.x0,
        axis.plot.y0,
        axis.plot.x1.max(axis.plot.x0),
        axis.plot.y1.max(axis.plot.y0),
    );
    let axis = Axis { plot, ..axis };
    let slots = match chart.kind {
        Kind::Column(_) | Kind::Bar(_) => Some(Slots::Bands),
        Kind::Line(_) | Kind::Area(_) => Some(Slots::Edges),
        Kind::Scatter | Kind::Pie | Kind::Doughnut | Kind::Radar => None,
    };
    value_grid(&axis, chart.gridlines.value, marks);
    match slots {
        Some(slots) => category_grid(chart, &axis, slots, marks),
        None if chart.kind == Kind::Scatter => scatter_grid(chart, &axis, marks),
        None => {}
    }
    value_labels(&axis, &labels, marks);
    if let Some(slots) = slots.filter(|_| category_shown) {
        categories(chart, &axis, slots, measure, marks);
    }
    match chart.kind {
        Kind::Column(g) | Kind::Bar(g) => bars(chart, g, &axis, measure, marks),
        Kind::Line(m) => lines(chart, m, &axis, marks),
        Kind::Area(g) => areas(chart, g, &axis, marks),
        Kind::Scatter => scatter(chart, &axis, numbers, marks),
        Kind::Pie | Kind::Doughnut | Kind::Radar => {}
    }
    (axis.plot, axis.ticks)
}

/// Half the widest x label of a scatter, which its last tick's label hangs past the plot by.
fn scatter_overhang(
    chart: &Chart,
    width: f64,
    measure: &impl Measure,
    numbers: &dyn Numbers,
) -> f64 {
    let x = x_ticks(chart, width);
    x.values().last().map_or(0.0, |v| {
        let text = tick_text(*v, x.step, false, &chart.axes.category, numbers);
        measure.width(&text, SMALL) / 2.0
    })
}

fn x_ticks(chart: &Chart, width: f64) -> Ticks {
    let (lo, hi) = extent(chart.series.iter().flat_map(xs).flatten());
    let (lo, hi) = reaches_zero(lo, hi, false);
    nice_ticks(lo, hi, intervals_for(width))
}

/// The axis titles, each one line of the small text, muted, centred on its side; the room shrinks by their lines.
fn axis_titles(
    bottom: Option<&str>,
    left: Option<&str>,
    room: &mut Rect,
    measure: &impl Measure,
    marks: &mut Vec<Mark>,
) {
    let line = SMALL.line();
    let bottom = bottom.filter(|t| !t.trim().is_empty());
    let left = left.filter(|t| !t.trim().is_empty());
    if let Some(t) = left
        && let Some(shown) = fit(t, room.height(), SMALL, measure)
    {
        marks.push(Mark::Text(TextMark {
            text: shown,
            x: room.x0 + SMALL.size * ASCENT,
            baseline: room.y0 + room.height() / 2.0,
            anchor: Anchor::Middle,
            font: SMALL,
            ink: Ink::Muted,
            turn: Turn::Up,
        }));
        room.x0 += line + TICK_MARGIN;
    }
    if let Some(t) = bottom
        && let Some(shown) = fit(t, room.width(), SMALL, measure)
    {
        marks.push(Mark::text(
            shown,
            (
                room.x0 + room.width() / 2.0,
                room.y1 - line + SMALL.size * ASCENT,
            ),
            Anchor::Middle,
            SMALL,
            Ink::Muted,
        ));
        room.y1 -= line + TICK_MARGIN;
    }
}

/// A line across the plot at `at` along the value axis (values up: a horizontal line at y; values across: a vertical one at x).
fn across(axis: &Axis, at: f64, width: f64) -> Mark {
    let p = axis.plot;
    let mut line = BezPath::new();
    match axis.orient {
        Orient::Up => {
            line.move_to((p.x0, at));
            line.line_to((p.x1, at));
        }
        Orient::Right => {
            line.move_to((at, p.y0));
            line.line_to((at, p.y1));
        }
    }
    Mark::line(line, Ink::Grid, width)
}

/// A line across the plot at `at` along the category axis (values up: a vertical line at x; values across: a horizontal one at y).
fn along(axis: &Axis, at: f64, width: f64) -> Mark {
    let p = axis.plot;
    let mut line = BezPath::new();
    match axis.orient {
        Orient::Up => {
            line.move_to((at, p.y0));
            line.line_to((at, p.y1));
        }
        Orient::Right => {
            line.move_to((p.x0, at));
            line.line_to((p.x1, at));
        }
    }
    Mark::line(line, Ink::Grid, width)
}

/// The values a fifth of a step apart between `ticks`' own (Excel's minor unit is a fifth of the major unit; Microsoft's
/// documentation, not probed).
fn minor_steps(ticks: &Ticks) -> Vec<f64> {
    let major = ticks.values();
    major
        .windows(2)
        .flat_map(|w| {
            (1..MINOR_PER_MAJOR)
                .map(move |k| w[0] + (w[1] - w[0]) * k as f64 / MINOR_PER_MAJOR as f64)
        })
        .collect()
}

/// The value axis's gridlines: a line at each tick, and the minor ones between, thinner.
fn value_grid(axis: &Axis, grid: Grid, marks: &mut Vec<Mark>) {
    if grid.minor {
        for v in minor_steps(&axis.ticks) {
            marks.push(across(axis, axis.at(v), MINOR_GRID));
        }
    }
    if grid.major {
        for v in axis.ticks.values() {
            marks.push(across(axis, axis.at(v), CARD_EDGE));
        }
    }
}

/// The category axis's gridlines: on a chart of bands, a major line at each edge of a band and a minor one through its middle; on
/// a chart of points from edge to edge, a major line through each point and a minor one halfway between two.
fn category_grid(chart: &Chart, axis: &Axis, slots: Slots, marks: &mut Vec<Mark>) {
    let grid = chart.gridlines.category;
    let n = chart.points();
    if n == 0 || !(grid.major || grid.minor) {
        return;
    }
    let centres: Vec<f64> = (0..n).map(|j| slot(axis, slots, j, n).0).collect();
    let (major, minor): (Vec<f64>, Vec<f64>) = match slots {
        Slots::Bands => {
            let (_, band) = slot(axis, slots, 0, n);
            let first = centres[0] - band / 2.0;
            let edges = (0..=n).map(|j| first + band * j as f64).collect();
            (edges, centres)
        }
        Slots::Edges => {
            let halves = centres.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect();
            (centres, halves)
        }
    };
    if grid.minor {
        marks.extend(minor.into_iter().map(|at| along(axis, at, MINOR_GRID)));
    }
    if grid.major {
        marks.extend(major.into_iter().map(|at| along(axis, at, CARD_EDGE)));
    }
}

/// A scatter's horizontal axis's gridlines: vertical lines at its ticks, and the minor ones between.
fn scatter_grid(chart: &Chart, axis: &Axis, marks: &mut Vec<Mark>) {
    let grid = chart.gridlines.category;
    if !(grid.major || grid.minor) {
        return;
    }
    let p = axis.plot;
    let x = x_ticks(chart, p.width());
    let x_at = |v: f64| p.x0 + x.at(v) * p.width();
    let vertical = |at: f64, width: f64| {
        let mut line = BezPath::new();
        line.move_to((at, p.y0));
        line.line_to((at, p.y1));
        Mark::line(line, Ink::Grid, width)
    };
    if grid.minor {
        marks.extend(
            minor_steps(&x)
                .into_iter()
                .map(|v| vertical(x_at(v), MINOR_GRID)),
        );
    }
    if grid.major {
        marks.extend(x.values().into_iter().map(|v| vertical(x_at(v), CARD_EDGE)));
    }
}

/// Each tick's label beside the plot.
fn value_labels(axis: &Axis, labels: &[(f64, String)], marks: &mut Vec<Mark>) {
    let p = axis.plot;
    for (v, text) in labels {
        let at = axis.at(*v);
        let (x, baseline, anchor) = match axis.orient {
            Orient::Up => (p.x0 - TICK_MARGIN, centred(at, SMALL), Anchor::End),
            Orient::Right => (at, p.y1 + TICK_MARGIN + SMALL.size * ASCENT, Anchor::Middle),
        };
        marks.push(Mark::text(
            text.clone(),
            (x, baseline),
            anchor,
            SMALL,
            Ink::Muted,
        ));
    }
}

/// Where categories sit along the category axis: in the middle of equal bands, or from one edge to the other.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slots {
    Bands,
    Edges,
}

fn category(chart: &Chart, j: usize) -> &str {
    chart.categories.get(j).map_or("", String::as_str)
}

/// The coordinate of category `j` of `n` along the category axis (x for an upright chart, y for bars) and the band's width.
fn slot(axis: &Axis, slots: Slots, j: usize, n: usize) -> (f64, f64) {
    let (start, len) = match axis.orient {
        Orient::Up => (axis.plot.x0, axis.plot.width()),
        Orient::Right => (axis.plot.y0, axis.plot.height()),
    };
    match slots {
        Slots::Bands => {
            let band = len / n.max(1) as f64;
            (start + band * (j as f64 + 0.5), band)
        }
        Slots::Edges => {
            let inner = (len - 2.0 * EDGE_MARGIN).max(0.0);
            let step = if n > 1 { inner / (n - 1) as f64 } else { 0.0 };
            let first = if n > 1 {
                start + EDGE_MARGIN
            } else {
                start + len / 2.0
            };
            (first + step * j as f64, step)
        }
    }
}

/// The category names along the category axis, thinned to every k-th so that no two touch.
fn categories(
    chart: &Chart,
    axis: &Axis,
    slots: Slots,
    measure: &impl Measure,
    marks: &mut Vec<Mark>,
) {
    let n = chart.points();
    if n == 0 {
        return;
    }
    let p = axis.plot;
    match axis.orient {
        Orient::Up => {
            let shown: Vec<Option<String>> = (0..n)
                .map(|j| fit(category(chart, j), p.width(), SMALL, measure))
                .collect();
            let widest = shown
                .iter()
                .flatten()
                .map(|t| measure.width(t, SMALL))
                .fold(0.0, f64::max);
            let step = if n > 1 {
                slot(axis, slots, 1, n).0 - slot(axis, slots, 0, n).0
            } else {
                f64::INFINITY
            };
            let every = if step > 0.0 {
                ((widest + CATEGORY_GAP) / step).ceil().max(1.0) as usize
            } else {
                n
            };
            let baseline = p.y1 + TICK_MARGIN + SMALL.size * ASCENT;
            for (j, text) in shown.into_iter().enumerate() {
                if let Some(text) = text.filter(|_| j % every == 0) {
                    let (x, _) = slot(axis, slots, j, n);
                    marks.push(Mark::text(
                        text,
                        (x, baseline),
                        Anchor::Middle,
                        SMALL,
                        Ink::Muted,
                    ));
                }
            }
        }
        Orient::Right => {
            let room = p.x0 - TICK_MARGIN - axis.left;
            let (_, band) = slot(axis, slots, 0, n);
            let every = (SMALL.line() / band.max(1e-9)).ceil().max(1.0) as usize;
            for j in (0..n).step_by(every) {
                if let Some(text) = fit(category(chart, j), room, SMALL, measure) {
                    let (y, _) = slot(axis, slots, j, n);
                    marks.push(Mark::text(
                        text,
                        (p.x0 - TICK_MARGIN, centred(y, SMALL)),
                        Anchor::End,
                        SMALL,
                        Ink::Muted,
                    ));
                }
            }
        }
    }
}

/// The rectangle of a bar along the value axis from `from` to `to`, across the category axis from `lo` to `hi`.
fn bar_rect(axis: &Axis, (lo, hi): (f64, f64), span: Span) -> Rect {
    let (a, b) = (axis.at(span.from), axis.at(span.to));
    match axis.orient {
        Orient::Up => Rect::new(lo, a.min(b), hi, a.max(b)),
        Orient::Right => Rect::new(a.min(b), lo, a.max(b), hi),
    }
}

/// The corners of a bar that are rounded: those at its `from` end, its `to` end, or both.
fn radii(axis: &Axis, span: Span, round_from: bool, round_to: bool) -> RoundedRectRadii {
    let r = BAR_RADIUS;
    // Which end of the rectangle (top or left, as against bottom or right) the `to` end is.
    let to_is_low = match axis.orient {
        Orient::Up => span.to >= span.from,
        Orient::Right => span.to < span.from,
    };
    let (low, high) = if to_is_low {
        (round_to, round_from)
    } else {
        (round_from, round_to)
    };
    let (low, high) = (if low { r } else { 0.0 }, if high { r } else { 0.0 });
    match axis.orient {
        // Low is the top: top-left and top-right.
        Orient::Up => RoundedRectRadii::new(low, low, high, high),
        // Low is the left: top-left and bottom-left.
        Orient::Right => RoundedRectRadii::new(low, high, high, low),
    }
}

/// Columns or bars: side by side in each band, or stacked with only the stack's two ends rounded.
fn bars(
    chart: &Chart,
    grouping: Grouping,
    axis: &Axis,
    measure: &impl Measure,
    marks: &mut Vec<Mark>,
) {
    let n = chart.points();
    let k = chart.series.len();
    if n == 0 || k == 0 {
        return;
    }
    let spans = spans(chart, grouping);
    let mut labels = Vec::new();
    for j in 0..n {
        let (centre, band) = slot(axis, Slots::Bands, j, n);
        let group = band * (1.0 - 2.0 * BAND_GAP_SHARE);
        let start = centre - group / 2.0;
        // The series with a span here, and of a stack the first and last on each side of zero.
        let here: Vec<(usize, Span)> = (0..k)
            .filter_map(|i| Some((i, spans[i].get(j).copied().flatten()?)))
            .collect();
        let ends = |positive: bool| {
            let side: Vec<usize> = here
                .iter()
                .filter(|(_, s)| (s.to >= s.from) == positive)
                .map(|(i, _)| *i)
                .collect();
            (side.first().copied(), side.last().copied())
        };
        let (up, down) = (ends(true), ends(false));
        for &(i, span) in &here {
            let color = Ink::Color(chart.series[i].color.unwrap_or(i));
            let (lo, hi, round_from, round_to) = if grouping == Grouping::Standard {
                let gap = if BAR_GAP * (k - 1) as f64 <= group / 2.0 {
                    BAR_GAP
                } else {
                    0.0
                };
                let w = (group - gap * (k - 1) as f64) / k as f64;
                let lo = start + i as f64 * (w + gap);
                (lo, lo + w, true, true)
            } else {
                let (first, last) = if span.to >= span.from { up } else { down };
                (start, start + group, first == Some(i), last == Some(i))
            };
            let rect = bar_rect(axis, (lo, hi), span);
            let shape = RoundedRect::from_rect(rect, radii(axis, span, round_from, round_to));
            marks.push(Mark::fill(shape.to_path(0.1), color, 1.0));
            if chart.labels == Labels::Values
                && let Some(v) = chart.series[i].values.get(j).copied().flatten()
            {
                labels.extend(bar_label(
                    axis,
                    rect,
                    span,
                    value_label(v),
                    grouping,
                    measure,
                ));
            }
        }
    }
    marks.extend(labels);
}

/// A bar's data label: past its end, or inside a stacked segment in the card colour when it fits there.
fn bar_label(
    axis: &Axis,
    rect: Rect,
    span: Span,
    text: String,
    grouping: Grouping,
    measure: &impl Measure,
) -> Option<Mark> {
    let w = measure.width(&text, SMALL);
    if grouping != Grouping::Standard {
        let c = rect.center();
        let fits = w + 2.0 <= rect.width() && SMALL.line() <= rect.height();
        return fits.then(|| {
            Mark::text(
                text,
                (c.x, centred(c.y, SMALL)),
                Anchor::Middle,
                SMALL,
                Ink::Card,
            )
        });
    }
    let up = span.to >= span.from;
    let mark = match (axis.orient, up) {
        (Orient::Up, true) => Mark::text(
            text,
            (rect.center().x, rect.y0 - LABEL_GAP - SMALL.size * DESCENT),
            Anchor::Middle,
            SMALL,
            Ink::Text,
        ),
        (Orient::Up, false) => Mark::text(
            text,
            (rect.center().x, rect.y1 + LABEL_GAP + SMALL.size * ASCENT),
            Anchor::Middle,
            SMALL,
            Ink::Text,
        ),
        (Orient::Right, true) => Mark::text(
            text,
            (rect.x1 + LABEL_GAP, centred(rect.center().y, SMALL)),
            Anchor::Start,
            SMALL,
            Ink::Text,
        ),
        (Orient::Right, false) => Mark::text(
            text,
            (rect.x0 - LABEL_GAP, centred(rect.center().y, SMALL)),
            Anchor::End,
            SMALL,
            Ink::Text,
        ),
    };
    Some(mark)
}

/// A label above a point (a line's, an area's or a scatter's).
fn point_label(at: Point, above: f64, v: f64) -> Mark {
    Mark::text(
        value_label(v),
        (at.x, at.y - above - LABEL_GAP - SMALL.size * DESCENT),
        Anchor::Middle,
        SMALL,
        Ink::Text,
    )
}

/// The segments of a monotone cubic through `points` (sorted by x), as d3's `curveMonotoneX` (Fritsch and Carlson): it
/// passes through each point and never goes above or below its two neighbours.
pub(crate) fn monotone(points: &[Point]) -> Vec<CubicBez> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let slope = |k: usize| {
        let dx = points[k + 1].x - points[k].x;
        if dx.abs() < 1e-12 {
            0.0
        } else {
            (points[k + 1].y - points[k].y) / dx
        }
    };
    let d: Vec<f64> = (0..n - 1).map(slope).collect();
    let mut m: Vec<f64> = (0..n)
        .map(|k| match k {
            0 => d[0],
            _ if k == n - 1 => d[n - 2],
            _ if d[k - 1] * d[k] <= 0.0 => 0.0,
            _ => (d[k - 1] + d[k]) / 2.0,
        })
        .collect();
    for k in 0..n - 1 {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
            continue;
        }
        let (a, b) = (m[k] / d[k], m[k + 1] / d[k]);
        let s = a * a + b * b;
        if s > 9.0 {
            let t = 3.0 / s.sqrt();
            m[k] = t * a * d[k];
            m[k + 1] = t * b * d[k];
        }
    }
    (0..n - 1)
        .map(|k| {
            let (p0, p1) = (points[k], points[k + 1]);
            let h = (p1.x - p0.x) / 3.0;
            CubicBez::new(
                p0,
                Point::new(p0.x + h, p0.y + m[k] * h),
                Point::new(p1.x - h, p1.y - m[k + 1] * h),
                p1,
            )
        })
        .collect()
}

/// A path through `points` along the monotone curve, starting with a move (or a line to the first point when `join`).
fn curve_path(path: &mut BezPath, points: &[Point], join: bool) {
    let Some(first) = points.first() else {
        return;
    };
    if join {
        path.line_to(*first);
    } else {
        path.move_to(*first);
    }
    for c in monotone(points) {
        path.curve_to(c.p1, c.p2, c.p3);
    }
}

/// The runs of points of a series not broken by a blank; with `span` a blank breaks none, and the line joins the points beside it.
fn runs(axis: &Axis, values: &[Option<f64>], n: usize, span: bool) -> Vec<Vec<(Point, f64)>> {
    let mut runs: Vec<Vec<(Point, f64)>> = vec![Vec::new()];
    for j in 0..n {
        match values.get(j).copied().flatten() {
            Some(v) => {
                let (x, _) = slot(axis, Slots::Edges, j, n);
                if let Some(run) = runs.last_mut() {
                    run.push((Point::new(x, axis.at(v)), v));
                }
            }
            None if span => {}
            None => runs.push(Vec::new()),
        }
    }
    runs.retain(|r| !r.is_empty());
    runs
}

fn lines(chart: &Chart, markers: Markers, axis: &Axis, marks: &mut Vec<Mark>) {
    let n = chart.points();
    let mut labels = Vec::new();
    for (i, s) in chart.series.iter().enumerate() {
        let color = Ink::Color(s.color.unwrap_or(i));
        for run in runs(axis, &s.values, n, chart.blanks == Blanks::Span) {
            let points: Vec<Point> = run.iter().map(|(p, _)| *p).collect();
            if points.len() > 1 {
                let mut path = BezPath::new();
                curve_path(&mut path, &points, false);
                marks.push(Mark::line(path, color, LINE_WIDTH));
            }
            let lone = points.len() == 1;
            for (p, v) in &run {
                if markers == Markers::Shown || lone {
                    marks.push(Mark::fill(
                        Circle::new(*p, MARKER_RADIUS).to_path(0.1),
                        color,
                        1.0,
                    ));
                }
                if chart.labels == Labels::Values {
                    labels.push(point_label(*p, MARKER_RADIUS, *v));
                }
            }
        }
    }
    marks.extend(labels);
}

fn areas(chart: &Chart, grouping: Grouping, axis: &Axis, marks: &mut Vec<Mark>) {
    let n = chart.points();
    if n == 0 {
        return;
    }
    let spans = spans(chart, grouping);
    let mut labels = Vec::new();
    for (i, s) in chart.series.iter().enumerate() {
        let color = Ink::Color(s.color.unwrap_or(i));
        let along = |pick: fn(&Span) -> f64| -> Vec<Point> {
            (0..n)
                .map(|j| {
                    let v = spans[i]
                        .get(j)
                        .copied()
                        .flatten()
                        .as_ref()
                        .map_or(0.0, pick);
                    Point::new(slot(axis, Slots::Edges, j, n).0, axis.at(v))
                })
                .collect()
        };
        let top = along(|s| s.to);
        let mut base = along(|s| s.from);
        base.reverse();
        let mut fill = BezPath::new();
        curve_path(&mut fill, &top, false);
        curve_path(&mut fill, &base, true);
        fill.close_path();
        marks.push(Mark::fill(fill, color, AREA_ALPHA));
        let mut edge = BezPath::new();
        curve_path(&mut edge, &top, false);
        marks.push(Mark::line(edge, color, LINE_WIDTH));
        if chart.labels == Labels::Values {
            for (j, p) in top.iter().enumerate() {
                if let Some(v) = s.values.get(j).copied().flatten() {
                    labels.push(point_label(*p, 0.0, v));
                }
            }
        }
    }
    marks.extend(labels);
}

/// A scatter: the x axis's labels under the plot (when it shows), then each series' dots.
fn scatter(chart: &Chart, axis: &Axis, numbers: &dyn Numbers, marks: &mut Vec<Mark>) {
    let p = axis.plot;
    let x = x_ticks(chart, p.width());
    let x_at = |v: f64| p.x0 + x.at(v) * p.width();
    let baseline = p.y1 + TICK_MARGIN + SMALL.size * ASCENT;
    if chart.axes.category.shown {
        for v in x.values() {
            marks.push(Mark::text(
                tick_text(v, x.step, false, &chart.axes.category, numbers),
                (x_at(v), baseline),
                Anchor::Middle,
                SMALL,
                Ink::Muted,
            ));
        }
    }
    let mut labels = Vec::new();
    for (i, s) in chart.series.iter().enumerate() {
        let color = Ink::Color(s.color.unwrap_or(i));
        for (xv, yv) in xs(s).into_iter().zip(&s.values) {
            let (Some(xv), Some(yv)) = (xv, *yv) else {
                continue;
            };
            let at = Point::new(x_at(xv), axis.at(yv));
            marks.push(Mark::fill(
                Circle::new(at, DOT_RADIUS).to_path(0.1),
                color,
                1.0,
            ));
            if chart.labels == Labels::Values {
                labels.push(point_label(at, DOT_RADIUS, yv));
            }
        }
    }
    marks.extend(labels);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_passes_through_each_point_and_never_overshoots_one() {
        let points = [
            Point::new(0.0, 10.0),
            Point::new(10.0, 20.0),
            Point::new(20.0, 20.0),
            Point::new(30.0, 5.0),
            Point::new(40.0, 6.0),
        ];
        let curve = monotone(&points);
        assert_eq!(curve.len(), 4, "a segment between each two points");
        for (c, pair) in curve.iter().zip(points.windows(2)) {
            assert_eq!((c.p0, c.p3), (pair[0], pair[1]), "through the points");
            let (lo, hi) = (pair[0].y.min(pair[1].y), pair[0].y.max(pair[1].y));
            for y in [c.p1.y, c.p2.y] {
                assert!((lo..=hi).contains(&y), "{y} within {lo}..{hi}");
            }
        }
        // A peak or a plateau is flat at its point: the plateau from 10 to 20 stays at 20.
        assert_eq!((curve[1].p1.y, curve[1].p2.y), (20.0, 20.0));
        assert!(monotone(&points[..1]).is_empty(), "one point is no curve");
    }
}
