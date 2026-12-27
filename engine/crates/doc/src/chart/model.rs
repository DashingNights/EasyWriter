//! What a chart is: its kind, its data as plain values and the parts it shows. A host binds the data to its own cells (a sheet's
//! ranges); nothing here knows where the values came from.
//!
//! A document stores this model as it is and a document op carries it, so a change to its fields, variants or serde names is a
//! change to a document's stored form, whichever editor makes it: it raises `SCHEMA_VERSION` (doc/src/schema.rs, with the
//! samples) and the document wire `VERSION` (collab/src/doc/mod.rs). `the_stored_form_of_a_chart_is_pinned` fails on one.

use serde::{Deserialize, Serialize};

/// A chart in Super's own model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Chart {
    pub kind: Kind,
    /// The series in the order they are drawn, stacked and listed.
    pub series: Vec<Series>,
    /// The category names, one for each value of a series (a scatter's points have none).
    pub categories: Vec<String>,
    pub title: Option<String>,
    /// The muted line under the title (Excel keeps it as the chart frame's alt text).
    pub description: Option<String>,
    pub legend: Legend,
    pub axes: Axes,
    /// The lines across the plot at each axis's steps (Add Chart Element > Gridlines).
    pub gridlines: Gridlines,
    pub labels: Labels,
    pub palette: Palette,
    /// How a blank value is drawn (Select Data > Hidden and Empty Cells, `c:dispBlanksAs` in the file).
    pub blanks: Blanks,
    /// Whether the host reads the cells of hidden rows and columns too (Show data in hidden rows and columns; `c:plotVisOnly` off).
    /// It says where the data come from, so the drawing does not read it.
    pub hidden_cells: bool,
    /// Settings Excel's chart parts cannot hold.
    pub extras: Vec<Extra>,
}

/// How a blank value is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Blanks {
    /// Nothing at a blank: a line breaks there (Excel's Gaps, a new chart's).
    #[default]
    Gap,
    /// A blank is drawn as 0.
    Zero,
    /// A line joins the points on each side of a blank (Excel's Connect data points with line).
    Span,
}

impl Blanks {
    /// `c:dispBlanksAs`'s value as Super draws it, for a workbook's chart part and a Word one. A part with none draws a blank as
    /// a gap, as a new chart does (not probed: what Excel draws for a part without the element).
    #[must_use]
    pub fn of_xml(val: Option<&str>) -> Blanks {
        match val {
            Some("zero") => Blanks::Zero,
            Some("span") => Blanks::Span,
            _ => Blanks::Gap,
        }
    }
}

/// A chart kind with its variant: one of the boilerplates in [`Kind::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Vertical bars.
    Column(Grouping),
    /// Horizontal bars.
    Bar(Grouping),
    Line(Markers),
    Area(Grouping),
    Pie,
    Doughnut,
    Scatter,
    Radar,
}

impl Default for Kind {
    /// The clustered column, Excel's default chart (Alt+F1).
    fn default() -> Kind {
        Kind::Column(Grouping::Standard)
    }
}

/// How the series of a column, bar or area chart share a category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Grouping {
    /// Side by side (columns and bars, Excel's "clustered") or over each other (areas, Excel's "standard").
    Standard,
    /// Each on top of the ones before it.
    Stacked,
    /// Stacked, each category's total made 100%.
    Percent,
}

/// Whether a line chart marks its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Markers {
    Hidden,
    Shown,
}

impl Kind {
    /// Every boilerplate, in the order a gallery lists them (Excel's Insert Chart order).
    pub const ALL: [Kind; 15] = [
        Kind::Column(Grouping::Standard),
        Kind::Column(Grouping::Stacked),
        Kind::Column(Grouping::Percent),
        Kind::Bar(Grouping::Standard),
        Kind::Bar(Grouping::Stacked),
        Kind::Bar(Grouping::Percent),
        Kind::Line(Markers::Hidden),
        Kind::Line(Markers::Shown),
        Kind::Area(Grouping::Standard),
        Kind::Area(Grouping::Stacked),
        Kind::Area(Grouping::Percent),
        Kind::Pie,
        Kind::Doughnut,
        Kind::Scatter,
        Kind::Radar,
    ];

    /// The kind's id in a command's arguments: one word in camel case, the variant first (`stackedColumn`).
    pub fn id(self) -> &'static str {
        match self {
            Kind::Column(Grouping::Standard) => "column",
            Kind::Column(Grouping::Stacked) => "stackedColumn",
            Kind::Column(Grouping::Percent) => "percentColumn",
            Kind::Bar(Grouping::Standard) => "bar",
            Kind::Bar(Grouping::Stacked) => "stackedBar",
            Kind::Bar(Grouping::Percent) => "percentBar",
            Kind::Line(Markers::Hidden) => "line",
            Kind::Line(Markers::Shown) => "lineMarkers",
            Kind::Area(Grouping::Standard) => "area",
            Kind::Area(Grouping::Stacked) => "stackedArea",
            Kind::Area(Grouping::Percent) => "percentArea",
            Kind::Pie => "pie",
            Kind::Doughnut => "doughnut",
            Kind::Scatter => "scatter",
            Kind::Radar => "radar",
        }
    }

    /// Whether the kind has axes: a pie and a doughnut have none.
    pub fn has_axes(self) -> bool {
        !matches!(self, Kind::Pie | Kind::Doughnut)
    }

    /// Whether the value axis runs across, as a bar chart's does: then Excel's "horizontal" axis, axis title and gridlines are the
    /// value axis's and its "vertical" ones the category axis's; for every other kind with axes it is the other way.
    pub fn values_across(self) -> bool {
        matches!(self, Kind::Bar(_))
    }

    /// The kind whose [`Kind::id`] is `id`.
    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// The kind's name as a gallery shows it (Excel's names).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Column(Grouping::Standard) => "Clustered Column",
            Kind::Column(Grouping::Stacked) => "Stacked Column",
            Kind::Column(Grouping::Percent) => "100% Stacked Column",
            Kind::Bar(Grouping::Standard) => "Clustered Bar",
            Kind::Bar(Grouping::Stacked) => "Stacked Bar",
            Kind::Bar(Grouping::Percent) => "100% Stacked Bar",
            Kind::Line(Markers::Hidden) => "Line",
            Kind::Line(Markers::Shown) => "Line with Markers",
            Kind::Area(Grouping::Standard) => "Area",
            Kind::Area(Grouping::Stacked) => "Stacked Area",
            Kind::Area(Grouping::Percent) => "100% Stacked Area",
            Kind::Pie => "Pie",
            Kind::Doughnut => "Doughnut",
            Kind::Scatter => "Scatter",
            Kind::Radar => "Filled Radar",
        }
    }
}

/// One series: its name, its values (a blank is `None`) and, for a scatter, its x values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Series {
    pub name: String,
    pub values: Vec<Option<f64>>,
    /// A scatter's x values, one for each value. Without them a scatter plots its points at 1, 2, 3 and so on, as Excel does
    /// when the x range is text. Other kinds ignore them.
    pub x_values: Option<Vec<Option<f64>>>,
    /// The palette colour this series takes; `None` takes the series' own position.
    pub color: Option<usize>,
}

/// Where the legend sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Legend {
    Hidden,
    Top,
    /// Excel's default for a new chart (the probe's `legendPos` "b").
    #[default]
    Bottom,
    Left,
    Right,
}

/// The two axes of a chart with axes. A scatter's category axis is its horizontal value axis.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Axes {
    pub category: Axis,
    pub value: Axis,
}

/// One axis: its title, whether its labels show, and their number format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Axis {
    pub title: Option<String>,
    /// Whether the axis's labels show (Add Chart Element > Axes, `c:delete` in the file). An axis that does not show keeps its
    /// title and its gridlines, as Excel's does.
    pub shown: bool,
    /// The labels' number format as chosen (Excel's `c:numFmt` with `sourceLinked="0"`); None is linked to the source, which
    /// shows `source_format`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The number format of the axis's first source cell, which a host reads with the values (the value axis: the first value
    /// cell's; a scatter's horizontal axis: the first x cell's). Data, like the series: a host that keeps a chart without its data
    /// keeps it without this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_format: Option<String>,
}

impl Default for Axis {
    fn default() -> Axis {
        Axis {
            title: None,
            shown: true,
            format: None,
            source_format: None,
        }
    }
}

impl Axis {
    /// The format the labels are written in: the chosen one, else the source's; None writes them as the chart writes numbers.
    pub fn label_format(&self) -> Option<&str> {
        self.format
            .as_deref()
            .or(self.source_format.as_deref())
            .filter(|f| !f.trim().is_empty() && !f.eq_ignore_ascii_case("general"))
    }
}

/// Which gridlines an axis draws: at its major steps, at its minor steps (a fifth of a major step, Excel's minor unit), or both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Grid {
    pub major: bool,
    pub minor: bool,
}

/// The gridlines of the two axes. A new chart has the value axis's major gridlines only, as Excel's has (excel-charts.xlsx: every
/// kind's `c:valAx` has `c:majorGridlines` and no `c:catAx` has any), and as shadcn's charts draw them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Gridlines {
    pub category: Grid,
    pub value: Grid,
}

impl Default for Gridlines {
    fn default() -> Gridlines {
        Gridlines {
            category: Grid::default(),
            value: Grid {
                major: true,
                minor: false,
            },
        }
    }
}

/// What each point's label shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Labels {
    #[default]
    Hidden,
    Values,
}

/// The colour set the series are drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Palette {
    /// The theme's five chart colours, cycled.
    #[default]
    Theme,
    /// Shades of one of the theme's chart colours (its index, 0 to 4; larger indices wrap).
    Monochrome(usize),
}

/// A setting Excel's chart parts cannot hold, by name. Nothing Super makes has one yet: each feature beyond Excel will.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Extra {
    pub name: String,
}

/// One thing a chart has that Excel's chart parts cannot express, named for the export's question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beyond {
    /// An entry of [`Chart::extras`].
    Extra { name: String },
}

impl std::fmt::Display for Beyond {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Beyond::Extra { name } => f.write_str(name),
        }
    }
}

impl Chart {
    /// Whether Excel's chart parts can hold this chart: `Ok`, or everything they cannot, by name. The one place that answers
    /// it; a feature beyond Excel adds its own line here.
    pub fn excel_can_hold(&self) -> Result<(), Vec<Beyond>> {
        let beyond: Vec<Beyond> = self
            .extras
            .iter()
            .map(|e| Beyond::Extra {
                name: e.name.clone(),
            })
            .collect();
        if beyond.is_empty() {
            Ok(())
        } else {
            Err(beyond)
        }
    }

    /// The number of points along the category axis: the longest of the categories and the series.
    pub fn points(&self) -> usize {
        self.series
            .iter()
            .map(|s| s.values.len())
            .chain([self.categories.len()])
            .max()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant of the model's enums: a new one stops this compiling, and goes into the pin below.
    fn listed(
        kind: Kind,
        grouping: Grouping,
        markers: Markers,
        legend: Legend,
        labels: Labels,
        palette: Palette,
        blanks: Blanks,
    ) -> [&'static str; 7] {
        [
            match kind {
                Kind::Column(_) => "column",
                Kind::Bar(_) => "bar",
                Kind::Line(_) => "line",
                Kind::Area(_) => "area",
                Kind::Pie => "pie",
                Kind::Doughnut => "doughnut",
                Kind::Scatter => "scatter",
                Kind::Radar => "radar",
            },
            match grouping {
                Grouping::Standard => "standard",
                Grouping::Stacked => "stacked",
                Grouping::Percent => "percent",
            },
            match markers {
                Markers::Hidden => "hidden",
                Markers::Shown => "shown",
            },
            match legend {
                Legend::Hidden => "hidden",
                Legend::Top => "top",
                Legend::Bottom => "bottom",
                Legend::Left => "left",
                Legend::Right => "right",
            },
            match labels {
                Labels::Hidden => "hidden",
                Labels::Values => "values",
            },
            match palette {
                Palette::Theme => "theme",
                Palette::Monochrome(_) => "monochrome",
            },
            match blanks {
                Blanks::Gap => "gap",
                Blanks::Zero => "zero",
                Blanks::Span => "span",
            },
        ]
    }

    /// A document stores a chart in this form and a document op carries it: a change to a field, a variant or a serde name of
    /// the model fails here, and is a change to the stored form that raises `SCHEMA_VERSION` (doc/src/schema.rs, with the
    /// samples) and the document wire `VERSION` (collab/src/doc/mod.rs).
    #[test]
    fn the_stored_form_of_a_chart_is_pinned() {
        let chart = Chart {
            kind: Kind::Line(Markers::Shown),
            series: vec![Series {
                name: "Desktop".to_string(),
                values: vec![Some(186.0), None],
                x_values: Some(vec![Some(1.0), None]),
                color: Some(3),
            }],
            categories: vec!["January".to_string(), "February".to_string()],
            title: Some("Visitors".to_string()),
            description: None,
            legend: Legend::Right,
            axes: Axes {
                category: Axis {
                    title: Some("Month".to_string()),
                    shown: false,
                    format: Some("mmm".to_string()),
                    source_format: Some("m/d/yyyy".to_string()),
                },
                value: Axis {
                    title: None,
                    shown: true,
                    format: None,
                    source_format: None,
                },
            },
            gridlines: Gridlines {
                category: Grid {
                    major: true,
                    minor: false,
                },
                value: Grid {
                    major: false,
                    minor: true,
                },
            },
            labels: Labels::Values,
            palette: Palette::Monochrome(2),
            blanks: Blanks::Span,
            hidden_cells: true,
            extras: vec![Extra {
                name: "Glow".to_string(),
            }],
        };
        assert_eq!(
            serde_json::to_string(&chart).expect("a chart serializes"),
            concat!(
                r#"{"kind":{"line":"shown"},"#,
                r#""series":[{"name":"Desktop","values":[186.0,null],"xValues":[1.0,null],"color":3}],"#,
                r#""categories":["January","February"],"title":"Visitors","description":null,"legend":"right","#,
                r#""axes":{"category":{"title":"Month","shown":false,"format":"mmm","sourceFormat":"m/d/yyyy"},"#,
                r#""value":{"title":null,"shown":true}},"#,
                r#""gridlines":{"category":{"major":true,"minor":false},"value":{"major":false,"minor":true}},"#,
                r#""labels":"values","palette":{"monochrome":2},"blanks":"span","hiddenCells":true,"extras":[{"name":"Glow"}]}"#,
            )
        );

        let every: Vec<String> = [
            serde_json::to_value(Kind::ALL),
            serde_json::to_value([
                Legend::Hidden,
                Legend::Top,
                Legend::Bottom,
                Legend::Left,
                Legend::Right,
            ]),
            serde_json::to_value([Labels::Hidden, Labels::Values]),
            serde_json::to_value([Palette::Theme, Palette::Monochrome(0)]),
            serde_json::to_value([Blanks::Gap, Blanks::Zero, Blanks::Span]),
        ]
        .into_iter()
        .map(|v| v.expect("serializes").to_string())
        .collect();
        assert_eq!(
            every,
            [
                concat!(
                    r#"[{"column":"standard"},{"column":"stacked"},{"column":"percent"},{"bar":"standard"},{"bar":"stacked"},"#,
                    r#"{"bar":"percent"},{"line":"hidden"},{"line":"shown"},{"area":"standard"},{"area":"stacked"},"#,
                    r#"{"area":"percent"},"pie","doughnut","scatter","radar"]"#,
                ),
                r#"["hidden","top","bottom","left","right"]"#,
                r#"["hidden","values"]"#,
                r#"["theme",{"monochrome":0}]"#,
                r#"["gap","zero","span"]"#,
            ]
        );
        assert_eq!(
            listed(
                chart.kind,
                Grouping::Standard,
                Markers::Shown,
                chart.legend,
                chart.labels,
                chart.palette,
                chart.blanks
            ),
            [
                "line",
                "standard",
                "shown",
                "right",
                "values",
                "monochrome",
                "span"
            ]
        );
    }
}
