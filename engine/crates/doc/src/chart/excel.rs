//! What each kind is in Excel: the XlChartType COM reports and the plot element Excel writes in a chart part. From
//! scripts/sheets/probe-charts.ps1 (test/fixtures/sheets/excel-charts-core.json), which engine/crates/chart/tests/it/excel.rs
//! checks against.

use super::model::{Grouping, Kind, Markers};

/// The plot element of a chart part (`c:plotArea`'s child) with the attributes that make a kind, in the XML's own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExcelPlot {
    /// `barChart`, `lineChart`, `areaChart`, `pieChart`, `doughnutChart`, `scatterChart` or `radarChart`.
    pub element: &'static str,
    /// `c:barDir`: `col` or `bar`.
    pub bar_dir: Option<&'static str>,
    /// `c:grouping`: `clustered`, `standard`, `stacked` or `percentStacked`.
    pub grouping: Option<&'static str>,
    /// `c:varyColors`: each point in its own colour.
    pub vary_colors: bool,
    /// `c:scatterStyle` or `c:radarStyle`.
    pub style: Option<&'static str>,
    /// The chart-level `c:marker` of a line chart.
    pub marker: Option<bool>,
}

impl Kind {
    /// The XlChartType Excel's COM gives this kind (`Chart.ChartType`).
    pub fn excel_chart_type(self) -> i32 {
        match self {
            Kind::Column(Grouping::Standard) => 51,
            Kind::Column(Grouping::Stacked) => 52,
            Kind::Column(Grouping::Percent) => 53,
            Kind::Bar(Grouping::Standard) => 57,
            Kind::Bar(Grouping::Stacked) => 58,
            Kind::Bar(Grouping::Percent) => 59,
            Kind::Line(Markers::Hidden) => 4,
            Kind::Line(Markers::Shown) => 65,
            Kind::Area(Grouping::Standard) => 1,
            Kind::Area(Grouping::Stacked) => 76,
            Kind::Area(Grouping::Percent) => 77,
            Kind::Pie => 5,
            Kind::Doughnut => -4120,
            Kind::Scatter => -4169,
            Kind::Radar => 82,
        }
    }

    /// The plot element Excel writes for this kind.
    pub fn excel_plot(self) -> ExcelPlot {
        let plot = |element| ExcelPlot {
            element,
            bar_dir: None,
            grouping: None,
            vary_colors: false,
            style: None,
            marker: None,
        };
        let grouping = |g: Grouping, standard| match g {
            Grouping::Standard => standard,
            Grouping::Stacked => "stacked",
            Grouping::Percent => "percentStacked",
        };
        match self {
            Kind::Column(g) | Kind::Bar(g) => ExcelPlot {
                bar_dir: Some(if matches!(self, Kind::Column(_)) {
                    "col"
                } else {
                    "bar"
                }),
                grouping: Some(grouping(g, "clustered")),
                ..plot("barChart")
            },
            Kind::Line(m) => ExcelPlot {
                grouping: Some("standard"),
                marker: (m == Markers::Shown).then_some(true),
                ..plot("lineChart")
            },
            Kind::Area(g) => ExcelPlot {
                grouping: Some(grouping(g, "standard")),
                ..plot("areaChart")
            },
            Kind::Pie => ExcelPlot {
                vary_colors: true,
                ..plot("pieChart")
            },
            Kind::Doughnut => ExcelPlot {
                vary_colors: true,
                ..plot("doughnutChart")
            },
            Kind::Scatter => ExcelPlot {
                style: Some("lineMarker"),
                ..plot("scatterChart")
            },
            Kind::Radar => ExcelPlot {
                style: Some("filled"),
                ..plot("radarChart")
            },
        }
    }
}
