//! The Chart Design tab's patch over a chart: each setting given replaces the
//! chart's own, each left out stays as it is.

use serde::{Deserialize, Serialize};

use super::model::{Axis, Blanks, Chart, Grid, Kind, Labels, Legend, Palette};

/// The Chart Design tab's settings, each left as it is when None. A title or a description of no text takes it away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChartLook {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<Legend>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Labels>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub palette: Option<Palette>,
    /// Add Chart Element's settings of the category axis (a scatter's horizontal axis) and of the value axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<AxisLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<AxisLook>,
    /// Hidden and Empty Cells: how a blank cell is drawn, and whether the cells of hidden rows and columns are plotted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blanks: Option<Blanks>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_cells: Option<bool>,
}

impl ChartLook {
    /// `chart` with these settings.
    pub fn apply(&self, chart: &mut Chart) {
        let text = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
        if let Some(kind) = self.kind {
            chart.kind = kind;
        }
        if let Some(t) = &self.title {
            chart.title = text(t);
        }
        if let Some(t) = &self.description {
            chart.description = text(t);
        }
        if let Some(legend) = self.legend {
            chart.legend = legend;
        }
        if let Some(labels) = self.labels {
            chart.labels = labels;
        }
        if let Some(palette) = self.palette {
            chart.palette = palette;
        }
        if let Some(a) = &self.category {
            a.apply(&mut chart.axes.category, &mut chart.gridlines.category);
        }
        if let Some(a) = &self.value {
            a.apply(&mut chart.axes.value, &mut chart.gridlines.value);
        }
        if let Some(blanks) = self.blanks {
            chart.blanks = blanks;
        }
        if let Some(on) = self.hidden_cells {
            chart.hidden_cells = on;
        }
    }
}

/// Add Chart Element's settings of one axis, each left as it is when None.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AxisLook {
    /// Whether the axis's labels show (Axes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<bool>,
    /// The axis title (Axis Titles); a text of nothing takes it away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The labels' number format code; a text of nothing links them to the source cells' format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The gridlines at its major and minor steps (Gridlines).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub major_gridlines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minor_gridlines: Option<bool>,
}

impl AxisLook {
    /// `axis` and its `grid` with these settings.
    fn apply(&self, axis: &mut Axis, grid: &mut Grid) {
        let text = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
        if let Some(shown) = self.shown {
            axis.shown = shown;
        }
        if let Some(t) = &self.title {
            axis.title = text(t);
        }
        if let Some(f) = &self.format {
            axis.format = text(f);
        }
        if let Some(on) = self.major_gridlines {
            grid.major = on;
        }
        if let Some(on) = self.minor_gridlines {
            grid.minor = on;
        }
    }
}
