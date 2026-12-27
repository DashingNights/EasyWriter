//! Super's own extension in a chart part (`c:chartSpace`'s `c:extLst`), which keeps what Office's elements cannot hold. A workbook's
//! chart part and a document's or a deck's carry the same one.

use serde::{Deserialize, Serialize};

use super::model::Chart;

/// The uri of the extension that Super writes into a chart part.
pub const SUPER_EXT_URI: &str = "{5D1F3C2A-7B4E-4C8A-9E21-53757065722E}";
/// The namespace of the extension's `s:spec` element.
pub const SUPER_EXT_NS: &str = "https://superamazing.app/2026/chart";

/// What Super's extension in a chart part holds, as JSON: the chart without its data, and each series' colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileSpec {
    pub chart: Chart,
    #[serde(default)]
    pub colors: Vec<Option<usize>>,
}

impl FileSpec {
    /// `chart` with its series, categories and both source formats emptied, and each series' colour.
    #[must_use]
    pub fn of(chart: &Chart) -> FileSpec {
        let mut axes = chart.axes.clone();
        axes.category.source_format = None;
        axes.value.source_format = None;
        FileSpec {
            chart: Chart {
                kind: chart.kind,
                series: Vec::new(),
                categories: Vec::new(),
                title: chart.title.clone(),
                description: chart.description.clone(),
                legend: chart.legend,
                axes,
                gridlines: chart.gridlines,
                labels: chart.labels,
                palette: chart.palette,
                blanks: chart.blanks,
                hidden_cells: chart.hidden_cells,
                extras: chart.extras.clone(),
            },
            colors: chart.series.iter().map(|s| s.color).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Grouping, Kind};

    #[test]
    fn a_file_spec_holds_the_chart_without_its_data() {
        let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
        chart.series[1].color = Some(4);
        chart.axes.category.source_format = Some("m/d/yyyy".to_string());
        chart.axes.value.source_format = Some("#,##0".to_string());
        chart.axes.value.format = Some("0.0".to_string());
        let spec = FileSpec::of(&chart);
        assert_eq!(spec.colors, [None, Some(4)]);
        assert!(spec.chart.series.is_empty() && spec.chart.categories.is_empty());
        assert_eq!(spec.chart.axes.category.source_format, None);
        assert_eq!(spec.chart.axes.value.source_format, None);
        assert_eq!(spec.chart.axes.value.format.as_deref(), Some("0.0"));
        assert_eq!(spec.chart.kind, chart.kind);
    }
}
