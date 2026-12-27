//! Super's chart model, for documents and sheets alike (docs/plans/charts/one-model.md): [`Chart`] and its parts, what Excel's
//! chart parts can hold ([`ExcelPlot`]), the sample a new chart starts from, the Chart Design tab's patch ([`ChartLook`]) and the
//! rule that names a chart part's plot as a [`Kind`]. ew-chart lays it out and draws it.
//!
//! A document's chart is a Super chart that owns its table ([`crate::graphic::Graphic::chart`]): layout draws it from the model,
//! and a .docx export writes it as a picture. A chart read from a file stays a Word chart, drawn from its items and written back
//! from its source.

mod excel;
mod file_spec;
mod look;
mod model;
mod sample;
pub(crate) mod stored;
mod table;

pub use excel::ExcelPlot;
pub use file_spec::{FileSpec, SUPER_EXT_NS, SUPER_EXT_URI};
pub use look::{AxisLook, ChartLook};
pub use model::{
    Axes, Axis, Beyond, Blanks, Chart, Extra, Grid, Gridlines, Grouping, Kind, Labels, Legend,
    Markers, Palette, Series,
};
pub use sample::{DESKTOP, MOBILE, MONTHS};
pub use table::{MAX_CELLS, MAX_POINTS, MAX_SERIES, MAX_TEXT};

/// A chart part's plot in the file's words, the input of the one kind rule ([`Kind::of_plot`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlotWords<'a> {
    /// `barChart`, `lineChart`, ... with no prefix.
    pub element: &'a str,
    pub bar_dir: Option<&'a str>,
    pub grouping: Option<&'a str>,
    /// `c:scatterStyle` or `c:radarStyle`.
    pub style: Option<&'a str>,
    /// Every series' `c:symbol` is "none"; in a plot with no series, the plot's own `c:marker` is off or absent.
    pub markers_hidden: bool,
    /// A series draws a line between its points.
    pub lines: bool,
}

impl Kind {
    /// The kind a chart part's plot is, when Super has a boilerplate for it. A variant Super has none for (a stacked line, a
    /// scatter with lines, a radar that is not filled) reads as none, so it is kept as the file has it.
    #[must_use]
    pub fn of_plot(p: &PlotWords<'_>) -> Option<Kind> {
        let grouping = |standard: &[&str]| match p.grouping {
            None => Some(Grouping::Standard),
            Some(g) if standard.contains(&g) => Some(Grouping::Standard),
            Some("stacked") => Some(Grouping::Stacked),
            Some("percentStacked") => Some(Grouping::Percent),
            Some(_) => None,
        };
        match p.element {
            "barChart" => {
                let g = grouping(&["clustered", "standard"])?;
                Some(if p.bar_dir == Some("bar") {
                    Kind::Bar(g)
                } else {
                    Kind::Column(g)
                })
            }
            // Excel's plain line writes "none" as each series' marker; its line with markers writes none.
            "lineChart" if grouping(&["standard"])? == Grouping::Standard => {
                Some(Kind::Line(if p.markers_hidden {
                    Markers::Hidden
                } else {
                    Markers::Shown
                }))
            }
            "areaChart" => grouping(&["standard"]).map(Kind::Area),
            "pieChart" => Some(Kind::Pie),
            "doughnutChart" => Some(Kind::Doughnut),
            // Super's scatter is dots and its radar is filled: Excel's scatter with lines and its line radar have no boilerplate, so
            // they are kept as they are (a save would otherwise write the dots and the filled radar over them).
            "scatterChart" if !p.lines => Some(Kind::Scatter),
            "radarChart" if matches!(p.style, None | Some("filled")) => Some(Kind::Radar),
            _ => None,
        }
    }
}

/// A kind Super does not draw, in Excel's words for it.
#[must_use]
pub fn kept_kind_name(kind: &str) -> &'static str {
    if kind.contains('+') {
        return "Combo";
    }
    match kind {
        "bubbleChart" => "Bubble",
        "stockChart" => "Stock",
        "surfaceChart" | "surface3DChart" => "Surface",
        "bar3DChart" => "3-D Column",
        "line3DChart" => "3-D Line",
        "area3DChart" => "3-D Area",
        "pie3DChart" => "3-D Pie",
        "ofPieChart" => "Pie of Pie",
        // Kinds Super draws, kept for a variant it has no boilerplate for (a stacked line) or a series it cannot follow.
        "barChart" => "Column",
        "lineChart" => "Line",
        "areaChart" => "Area",
        "pieChart" => "Pie",
        "doughnutChart" => "Doughnut",
        "scatterChart" => "Scatter",
        "radarChart" => "Radar",
        "waterfall" => "Waterfall",
        "sunburst" => "Sunburst",
        "treemap" => "Treemap",
        "boxWhisker" => "Box and Whisker",
        "clusteredColumn" => "Histogram",
        "paretoLine" => "Pareto",
        "funnel" => "Funnel",
        "regionMap" => "Map",
        _ => "Other",
    }
}

/// A JSON value read for another crate (a post's stored JSON): the engine's one reader for a JSON value, so serde_json's reader
/// is compiled into the .wasm once rather than once for each crate that parses JSON.
#[inline(never)]
pub fn read_value(text: &str) -> std::result::Result<serde_json::Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

/// `s` as chart text: control characters as spaces, ends trimmed, at most [`MAX_TEXT`] characters.
pub fn clean_text(s: &str) -> String {
    let s: String = s
        .chars()
        .take(MAX_TEXT * 4)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    s.trim()
        .chars()
        .take(MAX_TEXT)
        .collect::<String>()
        .trim_end()
        .to_string()
}
