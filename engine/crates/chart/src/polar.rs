//! Round charts: pies, doughnuts and radars, their angles from twelve o'clock clockwise (Excel's `firstSliceAng` 0).

use std::f64::consts::{FRAC_PI_2, TAU};

use kurbo::{BezPath, Circle, CircleSegment, Point, Rect, Shape};

use crate::cartesian::{LINE_WIDTH, TICK_MARGIN};
use crate::layout::{Anchor, Edge, Fill, Ink, Mark, SMALL, centred};
use crate::scale::{Ticks, intervals_for, nice_ticks, reaches_zero};
use crate::text::{ASCENT, DESCENT, Measure, fit, value_label};
use ew_doc::chart::{Chart, Kind, Labels};

/// The line between slices, in the card colour.
pub const SLICE_EDGE: f64 = 1.5;
/// A doughnut's hole, a share of its radius (shadcn's `innerRadius={60}` of 100).
pub const HOLE: f64 = 0.6;
/// Where a pie's labels sit, a share of its radius.
const PIE_LABEL: f64 = 0.65;
/// A radar's fill with one series (`fillOpacity={0.6}`) and with more, each then with an edge.
pub const RADAR_ALPHA: f32 = 0.6;
pub const RADAR_MANY_ALPHA: f32 = 0.3;
/// The most of the room's width a radar's category names take on each side.
const SPOKE_LABEL_SHARE: f64 = 0.25;

/// The point at `radius` from `centre` at `angle` (radians clockwise from twelve o'clock, y down).
fn polar(centre: Point, radius: f64, angle: f64) -> Point {
    let a = angle - FRAC_PI_2;
    Point::new(centre.x + radius * a.cos(), centre.y + radius * a.sin())
}

/// A pie or a doughnut of the first series in the middle of `room`: its slices, the lines between them and their labels.
/// Returns the circle's box.
pub(crate) fn pie(
    chart: &Chart,
    room: Rect,
    measure: &impl Measure,
    marks: &mut Vec<Mark>,
) -> Rect {
    let centre = room.center();
    let outer = room.width().min(room.height()) / 2.0;
    let inner = if chart.kind == Kind::Doughnut {
        outer * HOLE
    } else {
        0.0
    };
    let plot = Rect::from_center_size(centre, (outer * 2.0, outer * 2.0));
    let Some(series) = chart.series.first() else {
        return plot;
    };
    // A slice's size is the value's magnitude; a blank is no slice.
    let sizes: Vec<f64> = series
        .values
        .iter()
        .map(|v| v.map_or(0.0, f64::abs))
        .collect();
    let total: f64 = sizes.iter().sum();
    if total <= 0.0 || outer <= 0.0 {
        return plot;
    }
    let mut start = 0.0;
    let mut labels = Vec::new();
    for (j, size) in sizes.iter().enumerate() {
        if *size <= 0.0 {
            continue;
        }
        let sweep = size / total * TAU;
        let slice = CircleSegment::new(centre, outer, inner, start - FRAC_PI_2, sweep);
        marks.push(Mark::Shape {
            path: slice.to_path(0.1),
            fill: Some(Fill {
                ink: Ink::Color(j),
                alpha: 1.0,
            }),
            edge: Some(Edge {
                ink: Ink::Card,
                width: SLICE_EDGE,
            }),
        });
        if chart.labels == Labels::Values
            && let Some(v) = series.values.get(j).copied().flatten()
        {
            let r = if inner > 0.0 {
                (inner + outer) / 2.0
            } else {
                outer * PIE_LABEL
            };
            let text = value_label(v);
            let fits =
                measure.width(&text, SMALL) + 2.0 <= r * sweep && SMALL.line() <= outer - inner;
            if fits {
                let at = polar(centre, r, start + sweep / 2.0);
                labels.push(Mark::text(
                    text,
                    (at.x, centred(at.y, SMALL)),
                    Anchor::Middle,
                    SMALL,
                    Ink::Card,
                ));
            }
        }
        start += sweep;
    }
    marks.extend(labels);
    plot
}

/// A radar in the middle of `room`: the grid's rings and spokes, the category names outside, each series filled. Returns the
/// circle's box and the radius's ticks.
pub(crate) fn radar(
    chart: &Chart,
    room: Rect,
    measure: &impl Measure,
    marks: &mut Vec<Mark>,
) -> (Rect, Ticks) {
    let n = chart.points();
    let most = room.width() * SPOKE_LABEL_SHARE;
    let shown = chart.axes.category.shown;
    let names: Vec<Option<String>> = (0..n)
        .map(|j| {
            if !shown {
                return None;
            }
            fit(
                chart.categories.get(j).map_or("", String::as_str),
                most,
                SMALL,
                measure,
            )
        })
        .collect();
    let widest = names
        .iter()
        .flatten()
        .map(|t| measure.width(t, SMALL))
        .fold(0.0, f64::max);
    let (beside, above) = if shown {
        (widest + TICK_MARGIN, SMALL.line() + TICK_MARGIN)
    } else {
        (0.0, 0.0)
    };
    let outer = (room.width() / 2.0 - beside)
        .min(room.height() / 2.0 - above)
        .max(0.0);
    let centre = room.center();
    let plot = Rect::from_center_size(centre, (outer * 2.0, outer * 2.0));
    let (lo, hi) = extent(chart);
    let (lo, hi) = reaches_zero(lo, hi, false);
    let ticks = nice_ticks(lo, hi, intervals_for(outer * 2.0));
    let angle = |j: usize| j as f64 * TAU / n.max(1) as f64;
    let radius = |v: f64| ticks.at(v).clamp(0.0, 1.0) * outer;
    // The grid: a ring at each tick past the centre (the value axis's major gridlines), a polygon through the spokes (a circle
    // when there are too few), and the spokes.
    let rings = if chart.gridlines.value.major {
        ticks.values()
    } else {
        Vec::new()
    };
    for v in rings.into_iter().skip(1) {
        let r = radius(v);
        let ring = if n >= 3 {
            polygon((0..n).map(|j| polar(centre, r, angle(j))))
        } else {
            Circle::new(centre, r).to_path(0.1)
        };
        marks.push(Mark::line(ring, Ink::Grid, crate::layout::CARD_EDGE));
    }
    for j in 0..n {
        let mut spoke = BezPath::new();
        spoke.move_to(centre);
        spoke.line_to(polar(centre, outer, angle(j)));
        marks.push(Mark::line(spoke, Ink::Grid, crate::layout::CARD_EDGE));
    }
    for (j, name) in names.into_iter().enumerate() {
        if let Some(name) = name {
            marks.push(spoke_label(
                name,
                polar(centre, outer + TICK_MARGIN, angle(j)),
                angle(j),
            ));
        }
    }
    let many = chart.series.len() > 1;
    let mut labels = Vec::new();
    for (i, s) in chart.series.iter().enumerate() {
        let color = Ink::Color(s.color.unwrap_or(i));
        let points: Vec<Point> = (0..n)
            .map(|j| {
                polar(
                    centre,
                    radius(s.values.get(j).copied().flatten().unwrap_or(ticks.min)),
                    angle(j),
                )
            })
            .collect();
        marks.push(Mark::Shape {
            path: polygon(points.iter().copied()),
            fill: Some(Fill {
                ink: color,
                alpha: if many { RADAR_MANY_ALPHA } else { RADAR_ALPHA },
            }),
            edge: many.then_some(Edge {
                ink: color,
                width: LINE_WIDTH,
            }),
        });
        if chart.labels == Labels::Values {
            for (j, p) in points.iter().enumerate() {
                if let Some(v) = s.values.get(j).copied().flatten() {
                    labels.push(Mark::text(
                        value_label(v),
                        (
                            p.x,
                            p.y - crate::cartesian::LABEL_GAP - SMALL.size * DESCENT,
                        ),
                        Anchor::Middle,
                        SMALL,
                        Ink::Text,
                    ));
                }
            }
        }
    }
    marks.extend(labels);
    (plot, ticks)
}

fn extent(chart: &Chart) -> (f64, f64) {
    chart
        .series
        .iter()
        .flat_map(|s| s.values.iter().filter_map(|v| *v))
        .filter(|v| v.is_finite())
        .fold(None, |acc: Option<(f64, f64)>, v| {
            Some(acc.map_or((v, v), |(lo, hi)| (lo.min(v), hi.max(v))))
        })
        .unwrap_or((0.0, 0.0))
}

/// A closed polygon through `points`.
fn polygon(points: impl Iterator<Item = Point>) -> BezPath {
    let mut path = BezPath::new();
    for (i, p) in points.enumerate() {
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close_path();
    path
}

/// A category name just outside its spoke's end `at`: to the right of a spoke that points right, above one that points up,
/// and so on.
fn spoke_label(name: String, at: Point, angle: f64) -> Mark {
    let (dx, dy) = ((angle - FRAC_PI_2).cos(), (angle - FRAC_PI_2).sin());
    let anchor = if dx > 0.3 {
        Anchor::Start
    } else if dx < -0.3 {
        Anchor::End
    } else {
        Anchor::Middle
    };
    let baseline = if dy < -0.3 {
        at.y - SMALL.size * DESCENT
    } else if dy > 0.3 {
        at.y + SMALL.size * ASCENT
    } else {
        centred(at.y, SMALL)
    };
    Mark::text(name, (at.x, baseline), anchor, SMALL, Ink::Muted)
}
