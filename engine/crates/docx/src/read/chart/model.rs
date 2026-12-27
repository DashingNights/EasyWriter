use super::Rgb;

/// A data label to draw once the chart is: the value at (`x`, `y`), centred there (`inside`, in
/// white on the fill) or just beside it (above, or right of a horizontal bar's end).
pub(super) struct DataLabel {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) text: String,
    pub(super) inside: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Bar,
    Line,
    Area,
    Pie,
    Doughnut,
    Scatter,
    Radar,
}

impl Kind {
    pub(super) fn of(name: &str) -> Option<Kind> {
        Some(match name {
            "c:barChart" => Kind::Bar,
            "c:lineChart" => Kind::Line,
            "c:areaChart" => Kind::Area,
            "c:pieChart" => Kind::Pie,
            "c:doughnutChart" => Kind::Doughnut,
            "c:scatterChart" => Kind::Scatter,
            "c:radarChart" => Kind::Radar,
            _ => return None,
        })
    }
}

/// How a chart type lays out its categories and values. Types that lay them out alike share a plot, but for round ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layout {
    /// Columns, lines and areas: categories along the bottom, values upward.
    Upright,
    /// Horizontal bars: categories up the side, values along the bottom.
    Sideways,
    Points,
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grouping {
    Clustered,
    Stacked,
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pos {
    Right,
    Left,
    Top,
    Bottom,
}

/// One value axis (or category axis) as the file states it.
#[derive(Default)]
pub(super) struct Axis {
    pub(super) deleted: bool,
    /// Tick labels are on (`c:tickLblPos` is not `none`).
    /// ponytail: read for the second value axis only, the other two always show theirs; use it there when a file needs it.
    pub(super) labels: bool,
    pub(super) grid: bool,
    pub(super) line: bool,
    /// The axis title (`c:title`).
    pub(super) title: Option<String>,
    /// `c:crossBetween val="midCat"`: categories sit on the tick marks, not between them.
    pub(super) mid: bool,
    pub(super) min: Option<f64>,
    pub(super) max: Option<f64>,
    /// Number format of the tick labels: none for one linked to the source data, until a chart's value axes take their series'.
    pub(super) fmt: Option<String>,
}

/// One of the at most two value axes the types of a chart stand on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ValueAxis {
    /// The axis of the first type, and of every other type on that same axis.
    First,
    /// The axis of the types that stand on another one than the first type does.
    Second,
}

/// One chart type of the plot area: its series and how they are drawn.
pub(super) struct Plot {
    pub(super) kind: Kind,
    pub(super) grouping: Grouping,
    /// Gap between groups as a fraction of a bar's width.
    pub(super) gap: f32,
    /// Overlap of clustered bars, -1..1 (1 = all on top of each other).
    pub(super) overlap: f32,
    /// Doughnut hole, fraction of the outer radius.
    pub(super) hole: f32,
    pub(super) first_angle: f64,
    /// Radar: series polygons are filled (`c:radarStyle` = `filled`).
    pub(super) radar_fill: bool,
    /// Radar: points carry markers (`c:radarStyle` = `marker`).
    pub(super) radar_marks: bool,
    pub(super) vary: bool,
    /// Where the data labels sit (`c:dLblPos` of the chart type's `c:dLbls`).
    pub(super) label_pos: Option<String>,
    pub(super) series: Vec<Series>,
    /// The place of its first series among all the chart's, which default colours and names count from.
    pub(super) first: usize,
    /// The value axis its values stand on.
    pub(super) axis: ValueAxis,
}

impl Plot {
    pub(super) fn stacked(&self) -> bool {
        self.grouping != Grouping::Clustered
    }
}

pub(super) struct Series {
    pub(super) name: String,
    pub(super) color: Option<Rgb>,
    pub(super) line_w: f32,
    /// Whether the series is drawn as a line (scatter series without one get markers).
    pub(super) line: bool,
    pub(super) values: Vec<Option<f64>>,
    /// Scatter x values (index + 1 when the file has none).
    pub(super) xs: Vec<Option<f64>>,
    /// Per-point colours from `c:dPt`.
    pub(super) points: Vec<Option<Rgb>>,
    pub(super) fmt: Option<String>,
    /// Format code of the scatter x values' cache.
    pub(super) x_fmt: Option<String>,
    /// Data labels on or off for this series (`c:dLbls` of its own), when it says.
    pub(super) labels: Option<bool>,
    /// The values as the file has them, for data labels (`values` become shares in a 100%
    /// stacked chart); empty when the series shows no labels.
    pub(super) raw: Vec<Option<f64>>,
}
